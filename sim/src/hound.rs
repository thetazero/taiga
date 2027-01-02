//! Axehandle hounds, which eat the wooden handles of tools. At night, a hungry one sneaks to those that lie on the ground, or
//! on tables and shelves, carries one off, and gnaws it up where nobody disturbs it. What's put away in crates and chests is
//! safe. Until it's done, it can be made to let go: with a hit, or by catching up with it. It also eats sticks that are thrown.
//! Once it's full, it leaves tools alone, isn't shy of players, and brings back what they throw.

use crate::animals::Animal;
use crate::climate::is_night;
use crate::drops::Drop;
use crate::paths::{self, Aim, Through};
use crate::senses::Creature;
use crate::{DAY, Item, Material, PlayerId, Point, Sound, TICK, Turn, heading};
use glam::{IVec3, Vec3};

/// How far off it smells handles, and notices what's thrown, in blocks.
const SMELLS: f32 = 32.0;
const SEES_THROWN: f32 = 20.0;
/// How near it has to be to take something, in blocks: from beside a table, also at its far side.
const TAKES_FROM: f32 = 1.5;
/// How fast it sneaks up to a tool, and trots off with it, in blocks per second.
const SNEAKS: f32 = 2.5;
const TROTS: f32 = 4.5;
/// It gnaws where no player is this close, in blocks. After so many seconds without getting there, it does so anyway.
const ALONE: f32 = 14.0;
const CARRIES: f32 = 20.0;
/// How many seconds it takes to gnaw up a handle, and how often that's heard.
const GNAWS: f32 = 15.0;
const GNAW_EVERY: f32 = 0.5;
/// For how many seconds after a hit it takes nothing.
const SHAKEN: f32 = 3.0;
/// How close it brings what was thrown, in blocks. They pick it up by themselves from there, if they have room.
const BRINGS_TO: f32 = 1.2;
/// How full each stick makes it: three are enough, and last for a day.
const STICK_FILLS: f32 = 0.35;
/// It looks for handles once it's less full than the first, until it's as full as the second.
const HUNGRY: f32 = 0.05;
const FULL: f32 = 0.95;

/// How long it has had something in its mouth.
#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub(crate) struct Mouth {
    carried: f32,
    gnawed: f32,
}

/// How many sticks of handle are on something, if it has any.
fn handle(item: Item) -> Option<u32> {
    if item == Item::Stick { Some(1) } else { item.tool().map(|tool| tool.sticks()) }
}

/// What it leaves of something: what's left of that when it's worn out, or a rock if it's of stone.
fn leaves(item: Item) -> Option<Item> {
    let is_stone = item.tool().is_some() && !matches!(item, Item::Tool(..) | Item::ToothSpear);
    item.remains().or(is_stone.then_some(Item::Rock))
}

/// Whether one that was hungry or not is now.
fn is_hungry(was: bool, food: f32) -> bool {
    food < if was { FULL } else { HUNGRY }
}

/// Something that it may take.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Find {
    /// Which of `Entities::drops`, and whether someone threw that.
    Lying(usize, bool),
    /// Which table or shelf, and the slot.
    Laid(IVec3, usize),
}

impl Animal {
    /// Where its mouth is.
    pub(crate) fn jaws(&self) -> Point {
        self.pos + heading::ahead(self.yaw) * 0.85 + Vec3::Y * 0.22
    }
}

impl Turn<'_> {
    /// `feared` are all that prey fears, players too.
    pub(crate) fn tick_hound(&mut self, hound: &mut Animal, feared: &[Creature]) {
        hound.food = (hound.food - TICK / DAY as f32).max(0.0);
        hound.unsated = is_hungry(hound.unsated, hound.food);
        let held = self.entities.drops.iter().position(|d| d.held_by == Some(hound.id));
        if let Some(i) = held.filter(|_| hound.since_hit < SHAKEN) {
            self.entities.drops[i].held_by = None;
            return self.tick_prey(hound, feared);
        }
        let threats: Vec<_> = feared.iter().filter(|c| hound.unsated || c.as_player().is_none()).copied().collect();
        if hound.fear > 0.0 || hound.hears_any(&threats).is_some() {
            // It keeps what it has, but has no time to gnaw.
            return self.tick_prey(hound, &threats);
        }
        let way = match held {
            Some(i) => Some(self.has_handle(hound, i)),
            None => self.go_for_handle(hound),
        };
        let Some(way) = way else { return self.tick_prey(hound, &threats) };
        (hound.asleep, hound.doing, hound.is_idle, hound.skipped) = (false, None, false, 0);
        hound.step(&self.world, way, hound.hops);
    }

    /// The handles around it that it would take now, and where they are.
    fn handles_near(&self, hound: &Animal) -> Vec<(Point, Find)> {
        if hound.since_hit < SHAKEN {
            return Vec::new();
        }
        let steals = hound.unsated && is_night(self.time);
        let is_near = |at: Point, far: f32| at.distance(hound.pos) < far;
        let wants = |d: &Drop| {
            let is_free = d.held_by.is_none() && !d.flying && d.is_at_rest() && handle(d.item()).is_some();
            let is_thrown = d.thrown_by.is_some() && is_near(d.pos, SEES_THROWN);
            // Sticks lie around everywhere in the woods, and aren't worth the walk.
            is_free && (is_thrown || steals && d.item() != Item::Stick && is_near(d.pos, SMELLS))
        };
        let lying = self.entities.drops.iter().enumerate().filter(|(_, d)| wants(d));
        let mut all: Vec<_> = lying.map(|(i, d)| (d.pos, Find::Lying(i, d.thrown_by.is_some()))).collect();
        if steals {
            for (&p, laid) in self.tables.iter().filter(|(p, _)| is_near(paths::center(**p), SMELLS)) {
                let tools =
                    laid.0.iter().enumerate().filter(|(_, t)| t.as_ref().is_some_and(|t| t.item().tool().is_some()));
                all.extend(tools.map(|(slot, _)| (paths::center(p), Find::Laid(p, slot))));
            }
        }
        all
    }

    /// Get to a handle and take it, if there's one that it gets to: how it moves.
    fn go_for_handle(&mut self, hound: &mut Animal) -> Option<Vec3> {
        let all = self.handles_near(hound);
        let far = |at: Point| (at - hound.pos).with_y(0.0).length();
        let in_reach = all.iter().filter(|(at, _)| far(*at) < TAKES_FROM && (at.y - hound.pos.y).abs() < TAKES_FROM);
        if let Some(&(at, find)) = in_reach.min_by(|a, b| far(a.0).total_cmp(&far(b.0))) {
            hound.turn_to((at - hound.pos).with_y(0.0));
            self.take_handle(hound, find);
            return Some(Vec3::ZERO);
        }
        if all.is_empty() {
            return None;
        }
        let goals = || {
            let cells = all.iter().flat_map(|&(at, find)| match find {
                Find::Lying(..) => vec![at.floor().as_ivec3()],
                Find::Laid(table, _) => paths::beside(table).into_iter().collect(),
            });
            cells.collect()
        };
        if self.finds_way(hound, Aim::Store, (Through::Nothing, false), goals) != Some(true) {
            return None;
        }
        // It doesn't sneak up to what was thrown.
        let runs = all.iter().any(|(_, find)| matches!(find, Find::Lying(_, true)));
        Some(hound.walk(&self.world, if runs { hound.speed() } else { SNEAKS }))
    }

    /// Only one, if it's a heap.
    fn take_handle(&mut self, hound: &mut Animal, find: Find) {
        let (stack, thrown_by) = match find {
            Find::Lying(i, _) => {
                let lying = &mut self.entities.drops[i];
                let taken = (lying.stack.take(1), lying.thrown_by);
                if lying.stack.is_empty() {
                    self.entities.drops.remove(i);
                }
                taken
            }
            Find::Laid(table, slot) => match self.take_off_table(table, slot) {
                Some(stack) => (stack, None),
                None => return,
            },
        };
        let mut held = Drop::at(stack, hound.jaws());
        (held.held_by, held.thrown_by) = (Some(hound.id), thrown_by);
        self.entities.drops.push(held);
        (hound.mouth, hound.route) = (Mouth::default(), None);
        self.make_noise(Sound::PickUp(Material::Wood), hound.pos);
    }

    /// What it does with what's in its mouth: how it moves.
    fn has_handle(&mut self, hound: &mut Animal, i: usize) -> Vec3 {
        if let Some(by) = self.entities.drops[i].thrown_by.filter(|_| !hound.unsated) {
            return self.bring_back(hound, i, by);
        }
        let players = self.entities.me.those_up().map(|p| p.player.pos);
        let nearest = players.min_by(|a, b| a.distance(hound.pos).total_cmp(&b.distance(hound.pos)));
        if let Some(at) = nearest.filter(|at| at.distance(hound.pos) < ALONE)
            && hound.mouth.carried < CARRIES
        {
            hound.mouth.carried += TICK;
            return hound.flee(&self.around.world, at, TROTS, &mut self.around.animals.random);
        }
        let before = hound.mouth.gnawed;
        hound.mouth.gnawed += TICK;
        if (before / GNAW_EVERY).floor() != (hound.mouth.gnawed / GNAW_EVERY).floor() {
            self.make_noise(Sound::Dig(Material::Wood), hound.jaws());
        }
        if hound.mouth.gnawed >= GNAWS {
            let item = self.entities.drops.remove(i).item();
            hound.food = (hound.food + handle(item).unwrap_or(0) as f32 * STICK_FILLS).min(1.0);
            if let Some(left) = leaves(item) {
                self.drop_item(left, 1, hound.jaws());
            }
        }
        Vec3::ZERO
    }

    /// Bring whoever threw it what they threw. It lets go of that there, or if it doesn't get to them.
    fn bring_back(&mut self, hound: &mut Animal, i: usize, by: PlayerId) -> Vec3 {
        let to = self.entities.me.those_up().find(|p| p.id == by).map(|p| p.player.pos);
        let to = to.filter(|to| to.distance(hound.pos) >= BRINGS_TO);
        if let Some(to) = to
            && self.gets_to(hound, Aim::Player, to)
        {
            return hound.walk(&self.world, hound.speed());
        }
        let held = &mut self.entities.drops[i];
        (held.held_by, held.thrown_by) = (None, None);
        Vec3::ZERO
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animals::Kind;
    use crate::{Block, Metal, Sim, Stack, TICK_RATE, Tool, made};

    const AXE: Item = Item::Tool(Tool::Axe, Metal::Copper);

    #[test]
    fn metal_is_left_as_from_a_worn_out_tool_and_a_rock_of_one_of_stone() {
        assert_eq!([AXE, Item::Hatchet, Item::Stick].map(leaves), [AXE.remains(), Some(Item::Rock), None]);
        assert_eq!([AXE, Item::Stick, Item::Rock, Item::Bow].map(handle), [Some(2), Some(1), None, None]);
    }

    #[test]
    fn three_sticks_fill_it_for_a_day() {
        assert!(is_hungry(true, 2.0 * STICK_FILLS) && !is_hungry(true, 3.0 * STICK_FILLS));
        assert!(!is_hungry(false, 0.5) && is_hungry(false, 0.0));
    }

    /// One on level ground at midnight, and the player this far off.
    fn beside(far: f32) -> Sim {
        let mut sim = made::sim(1, 2);
        (sim.animals.spawning, sim.time) = (false, DAY);
        let top = sim.world.prepare(0, 0).floor().as_ivec3();
        for (x, z) in (-24..=24).flat_map(|x| (-8..=8).map(move |z| (x, z))) {
            sim.world.set(top + IVec3::new(x, -1, z), Block::Stone);
            (0..5).for_each(|y| sim.world.set(top + IVec3::new(x, y, z), Block::Air));
        }
        let at = Point::from(top.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
        let mut hound = Animal::at(Kind::AxehandleHound, at);
        hound.id = 7;
        sim.entities.animals = vec![hound].into();
        sim.entities.me.player.pos = at + Vec3::X * far;
        sim.entities.drops.clear();
        sim
    }

    fn lay(sim: &mut Sim, item: Item, x: f32) {
        let at = sim.entities.animals[0].pos + Vec3::X * x;
        sim.entities.drops.push(Drop::at(Stack::new(item, 1), at));
    }

    fn ticks(sim: &mut Sim, seconds: f32, mut until: impl FnMut(&Sim) -> bool) -> bool {
        (0..(seconds * TICK_RATE as f32) as u32).any(|_| {
            sim.ticks += 1;
            sim.entities.animals.iter_mut().for_each(|a| a.previous_pos = a.pos);
            sim.tick_animals();
            sim.tick_drops();
            until(sim)
        })
    }

    fn holds(sim: &Sim) -> Option<Item> {
        sim.entities.drops.iter().find(|d| d.held_by.is_some()).map(Drop::item)
    }

    fn lies(sim: &Sim, item: Item) -> bool {
        sim.entities.drops.iter().any(|d| d.held_by.is_none() && d.item() == item)
    }

    #[test]
    fn it_gnaws_up_a_handle_at_night_and_only_leaves_the_metal() {
        let mut sim = beside(20.0);
        lay(&mut sim, AXE, -4.0);
        lay(&mut sim, Item::Stick, -1.0);
        assert!(ticks(&mut sim, 6.0, |sim| holds(sim) == Some(AXE)));
        assert!(ticks(&mut sim, GNAWS + 2.0, |sim| lies(sim, Item::Ingot(Metal::Copper))));
        assert!(!lies(&sim, AXE) && lies(&sim, Item::Stick));
    }

    #[test]
    fn by_day_or_once_it_is_full_it_steals_nothing() {
        for (day, food) in [(0.5, 0.0), (0.0, 1.0)] {
            let mut sim = beside(20.0);
            (sim.time, sim.entities.animals[0].food) = (sim.time + day * DAY, food);
            lay(&mut sim, AXE, 2.0);
            assert!(!ticks(&mut sim, 4.0, |sim| holds(sim).is_some()), "{day} {food}");
        }
    }

    #[test]
    fn it_takes_tools_off_tables_and_lets_go_when_hit() {
        let mut sim = beside(20.0);
        let table = sim.entities.animals[0].pos.floor().as_ivec3() - IVec3::X * 3;
        sim.world.set(table, Block::Table);
        assert!(sim.lay_on_table(table, 0, Stack::new(AXE, 1)));
        assert!(ticks(&mut sim, 6.0, |sim| holds(sim) == Some(AXE)));
        assert!(sim.tables.is_empty());
        let at = sim.entities.me.player.pos;
        sim.entities.animals[0].blame(None, at);
        ticks(&mut sim, 0.5, |_| false);
        assert!(holds(&sim).is_none() && lies(&sim, AXE));
    }

    #[test]
    fn who_catches_up_with_it_gets_the_tool_back() {
        let mut sim = beside(20.0);
        lay(&mut sim, AXE, -3.0);
        assert!(ticks(&mut sim, 6.0, |sim| holds(sim).is_some()));
        let has = |sim: &Sim| sim.entities.me.inventory.count(AXE);
        assert_eq!(has(&sim), 0);
        // Not in the moment that it takes it.
        ticks(&mut sim, 1.0, |_| false);
        assert!(holds(&sim).is_some());
        sim.entities.me.player.pos = sim.entities.animals[0].jaws();
        assert!(ticks(&mut sim, 1.0, |sim| has(sim) == 1));
    }

    #[test]
    fn a_hungry_one_eats_a_thrown_stick_and_a_full_one_brings_it_back() {
        for (food, comes_back) in [(0.0, false), (1.0, true)] {
            let mut sim = beside(9.0);
            sim.entities.animals[0].food = food;
            lay(&mut sim, Item::Stick, -3.0);
            sim.entities.drops[0].thrown_by = Some(sim.entities.me.id);
            let before = sim.entities.me.inventory.count(Item::Stick);
            assert!(ticks(&mut sim, 6.0, |sim| holds(sim).is_some()), "{food}");
            let back = ticks(&mut sim, 8.0, |sim| sim.entities.me.inventory.count(Item::Stick) > before);
            assert_eq!(back, comes_back);
        }
    }
}
