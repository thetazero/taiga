//! Fishing with a rod. Nothing is left to chance: a real fish has to see the bait, swim to it and bite.

use crate::animals::{Animal, Kind, is_clear};
use crate::body::GAP;
use crate::death::Hazard;
use crate::food::Batch;
use crate::heading;
use crate::players::{Person, PlayerId};
use crate::species::Food;
use crate::stats::Stat;
use crate::{CHEST_FROM, Entity, Inventory, Item, ON_CURSOR, Point, Sim, Sound, TICK, Turn, World, is_entity};
use glam::{IVec3, Vec3};
use serde::{Deserialize, Serialize};

/// How fast the float is cast, how fast it falls, in blocks per second and per second squared, and how much of the former
/// is upward, so that up close it lands where one looks.
const SPEED: f32 = 14.0;
const FALL: f32 = 10.0;
const LOB: f32 = 1.0;
/// How far out it gets, and how far away from it the player can go until it comes out, in blocks.
const CASTS: f32 = 20.0;
const LENGTH: f32 = 24.0;
/// How far a current carries it.
const DRIFTS: f32 = 23.0;
/// How far under its middle a current carries the float, in blocks.
const DRAFT: f32 = 0.1;
/// How far under the float the bait hangs, and how far over the bottom at least.
const HANGS: f32 = 1.2;
const OVER_BOTTOM: f32 = 0.4;
/// How far fish see bait, even behind them, and how near they bite: at least, and of how wide they are,
/// since big ones don't fit close to a bank.
const SEES: f32 = 9.0;
const NOTICES: f32 = 2.0;
const BITES: f32 = 0.35;
/// How grown up they are at least then, 0 to 1.
const BITES_FROM: f32 = 0.5;
const BITES_OF_WIDTH: f32 = 0.9;
/// How fast they swim to it, in blocks per second.
const COMES: f32 = 1.5;
/// Seconds from a bite until the bait is gone.
const EATS: f32 = 1.2;
/// Seconds that pulling it out takes.
const PULL: f32 = 0.45;
/// How far under the float a fish hangs then, in blocks.
const HOOKED: f32 = 0.2;

/// The line of a rod that's been cast, with a float on it.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Line {
    /// The float.
    pub entity: Entity,
    /// The bait, or the fish that was caught.
    pub on: Option<(Item, Batch)>,
    pub caught: bool,
    /// Whether it's in water.
    pub floats: bool,
    /// Seconds since a fish bit, if one has.
    pub bitten: Option<f32>,
    /// Where it's being pulled out from, if it is, and for how many seconds.
    pulled: Option<(Point, f32)>,
}

impl Kind {
    /// Whether it bites at this.
    fn takes(self, bait: Item) -> bool {
        let is_meat = matches!(bait, Item::Meat(..));
        (self.eats(Food::Bait) && bait.is_bait()) || (self.eats(Food::MeatBait) && is_meat)
    }
}

impl Sound {
    /// How far off it scares fish, in blocks.
    pub(crate) fn scares_fish(self) -> f32 {
        match self {
            Sound::Break(_) | Sound::Land(_) => 10.0,
            Sound::Dig(_) | Sound::Place(_) | Sound::Door => 8.0,
            // Cast right at it.
            Sound::Plop => 1.2,
            _ => 0.0,
        }
    }
}

is_entity!(Line);

impl Line {
    /// Where the bait is, if it's in water.
    fn bait(&self, world: &World) -> Option<(Item, Point)> {
        let (item, _) = self.on.filter(|_| self.floats && self.pulled.is_none())?;
        let cell = self.pos.floor().as_ivec3();
        let wet = |y: &i32| world.has_water(cell.with_y(*y));
        let bottom = (0..=cell.y).rev().take_while(wet).last()? as f32;
        let y = (cell.y as f32 + world.fill(cell) - HANGS).max(bottom + OVER_BOTTOM);
        Some((item, self.pos.with_y(y)))
    }

    /// Have a fish that isn't scared go for this bait, or bite. Returns which way it swims then.
    fn tempt(&mut self, world: &World, who: PlayerId, fish: &mut Animal, middle: Point) -> Option<Vec3> {
        // The smallest leave it alone.
        let big = fish.life.grown_up() > BITES_FROM;
        let (_, at) = self.bait(world).filter(|(item, _)| big && fish.kind.takes(*item))?;
        let to = at - middle;
        // A current may carry the bait along.
        let drift = self.moved().with_y(0.0) / TICK;
        if fish.bites.is_some() {
            return Some(to * 3.0 + drift);
        }
        let ahead = heading::ahead(fish.yaw);
        let seen = to.length() < NOTICES || (to.length() < SEES && to.dot(ahead) > 0.0);
        if self.bitten.is_some() || !seen || !is_clear(world, middle, at) {
            return None;
        }
        if to.length() < BITES.max(fish.size().0 * BITES_OF_WIDTH) {
            fish.bites = Some(who);
            self.bitten = Some(0.0);
        }
        Some((to * 3.0).clamp_length_max(COMES) + drift)
    }

    /// Fly, float or lie there for a tick. Returns whether it just fell into water.
    fn step(&mut self, world: &World, eye: Point) -> bool {
        let cell = self.pos.floor().as_ivec3();
        let Some(block) = world.at(cell) else { return false };
        // Ice formed, or something was put there.
        if let Some(top) = world.top_of_item_holder(self.pos) {
            self.pos.y = top + GAP;
            (self.velocity, self.floats) = (Vec3::ZERO, false);
            return false;
        }
        let deep = world.has_water(cell + IVec3::Y);
        // A block may hold it up over the water that's around that.
        let surface = self.pos.with_y(cell.y as f32 + world.fill(cell));
        let is_held = world.is_soaked_with(cell, block) && !deep && world.top_of_item_holder(surface).is_some();
        if world.has_water(cell) && !is_held {
            let up = if deep { 1.0 } else { cell.y as f32 + world.fill(cell) - self.pos.y };
            self.pos.y += up * (8.0 * TICK);
            self.velocity = world.current(self.pos + Vec3::NEG_Y * DRAFT);
            for axis in [0, 2] {
                let mut to = self.pos;
                to.go(axis, self.velocity[axis] * TICK);
                // At the end of the line, it stays there.
                let held = to.distance(eye) > DRIFTS.max(self.pos.distance(eye));
                if !held && world.top_of_item_holder(to).is_none() {
                    self.pos = to;
                }
            }
            return !std::mem::replace(&mut self.floats, true);
        }
        self.floats = false;
        self.velocity.y -= FALL * TICK;
        if (self.pos - eye).with_y(0.0).length() > CASTS {
            (self.velocity.x, self.velocity.z) = (0.0, 0.0);
        }
        // Less than a block each tick.
        self.velocity = self.velocity.clamp_length_max(40.0);
        for axis in [1, 0, 2] {
            let mut to = self.pos;
            to.go(axis, self.velocity[axis] * TICK);
            match world.top_of_item_holder(to) {
                None => self.pos = to,
                // It landed.
                Some(_) if axis == 1 && self.velocity.y < 0.0 => self.velocity = Vec3::ZERO,
                Some(_) => self.velocity[axis] = 0.0,
            }
        }
        false
    }
}

/// Bait on fishing rods.
impl Inventory {
    /// What's on the rod in a slot, if there's one, which can be in the open chest.
    pub fn bait(&self, slot: usize) -> Option<(Item, Batch)> {
        match slot.checked_sub(CHEST_FROM) {
            Some(i) => self.chest()?.bait[i],
            None => self.bait[slot],
        }
    }

    pub(crate) fn set_bait(&mut self, slot: usize, bait: Option<(Item, Batch)>) {
        match (slot.checked_sub(CHEST_FROM), &mut self.chest) {
            (None, _) => self.bait[slot] = bait,
            (Some(i), Some(chest)) => chest.bait[i] = bait,
            (Some(_), None) => {}
        }
    }

    pub(crate) fn take_bait(&mut self, slot: usize) -> Option<(Item, Batch)> {
        let bait = self.bait(slot);
        self.set_bait(slot, None);
        bait
    }

    pub(crate) fn take_all_bait(&mut self) -> Vec<(Item, Batch)> {
        self.bait.iter_mut().filter_map(Option::take).collect()
    }

    pub(crate) fn bait_weight(&self, slot: usize) -> f32 {
        self.bait(slot).map_or(0.0, |(item, batch)| item.weight() * batch.count as f32)
    }

    /// The weight that still fits in the open chest.
    pub(crate) fn weight_left_in_chest(&self) -> f32 {
        // Not too little for rounding.
        self.chest().map_or(0.0, |chest| chest.holds - chest.weight() + 0.001)
    }

    /// One of the bait on the rod in a slot.
    fn take_one_bait(&mut self, slot: usize) -> Option<(Item, Batch)> {
        let (item, batch) = self.bait(slot)?;
        self.set_bait(slot, (batch.count > 1).then_some((item, Batch { count: batch.count - 1, ..batch })));
        Some((item, Batch { count: 1, ..batch }))
    }

    /// Put bait that the cursor holds on the rod in a slot, or only one of it. It's exchanged for all of another kind that's
    /// on it. Returns whether it's bait, and a rod.
    pub(crate) fn put_bait(&mut self, slot: usize, one: bool) -> bool {
        let Some((item, held)) = self.on_cursor().filter(|s| s.0.is_bait()) else { return false };
        if self.at(slot).is_none_or(|s| s.0 != Item::FishingRod) {
            return false;
        }
        let before = self.bait(slot);
        let other = before.filter(|b| b.0 != item);
        let mut count = if one && other.is_none() { 1 } else { held };
        if slot >= CHEST_FROM {
            let freed = if other.is_some() { self.bait_weight(slot) } else { 0.0 };
            let room = ((self.weight_left_in_chest() + freed) / item.weight()).max(0.0) as u32;
            if other.is_some() && count > room {
                return true;
            }
            count = count.min(room);
        }
        let Some((_, batches, _)) = self.take_from(ON_CURSOR, count) else { return true };
        let mut on = before.filter(|b| b.0 == item);
        for batch in batches {
            match &mut on {
                Some((_, all)) => all.merge(batch),
                None => on = Some((item, batch)),
            }
        }
        self.set_bait(slot, on);
        if let Some((item, batch)) = other {
            self.add_to(ON_CURSOR, item, vec![batch], 0);
        }
        true
    }

    /// Take the bait off the rod in a slot, on the empty cursor. Returns whether there was any.
    pub(crate) fn lift_bait(&mut self, slot: usize) -> bool {
        let bait = self.take_bait(slot);
        if let Some((item, batch)) = bait {
            self.add_to(ON_CURSOR, item, vec![batch], 0);
        }
        bait.is_some()
    }

    /// Have what's on a line: bait goes on the rod it's from, if that has no other.
    pub(crate) fn take_off_line(&mut self, line: &Line) {
        let Some((item, batch)) = line.on else { return };
        let rod = self.in_use(Item::FishingRod);
        match rod.map(|rod| &mut self.bait[rod]) {
            Some(bait @ None) => *bait = Some((item, batch)),
            Some(Some((other, all))) if *other == item => all.merge(batch),
            _ => self.add_food(item, batch),
        }
    }

    /// Have what was on rods that are gone.
    pub(crate) fn keep_bait(&mut self) {
        for i in 0..self.bait.len() {
            if self.at(i).is_none_or(|s| s.0 != Item::FishingRod)
                && let Some((item, batch)) = self.bait[i].take()
            {
                self.add_food(item, batch);
            }
        }
    }

    /// Let it go bad for a while. Then it comes off.
    pub(crate) fn spoil_bait(&mut self, temperature: f32, dt: f32) {
        for i in 0..self.bait.len() {
            let Some((item, batch)) = &mut self.bait[i] else { continue };
            batch.spoil(*item, temperature, dt);
            let count = batch.count;
            if batch.rot >= 1.0 {
                self.bait[i] = None;
                self.add(Item::Rotten, count);
            }
        }
    }
}

impl Sim {
    /// Whether they have a line out, with the rod still in hand. The server takes the line in once it isn't, which a client hears
    /// of a bit later.
    pub(crate) fn is_fishing(&self) -> bool {
        self.entities.me.line.is_some() && self.entities.me.inventory.held() == Some(Item::FishingRod)
    }

    /// Cast the rod that's in hand, with one of the bait on it, if there's any.
    pub(crate) fn cast(&mut self) {
        let selected = self.entities.me.inventory.selected();
        let on = self.entities.me.inventory.take_one_bait(selected);
        let (eye, look) = (self.entities.me.player.eye(1.0), self.entities.me.player.look_direction());
        self.entities.me.line = Some(Line {
            entity: Entity { velocity: look * SPEED + Vec3::Y * LOB * look.with_y(0.0).length(), ..Entity::at(eye) },
            on,
            caught: false,
            floats: false,
            bitten: None,
            pulled: None,
        });
        self.entities.me.hands.swing = Some(0.0);
        self.make_noise(Sound::Throw, eye);
    }
}

impl Turn<'_> {
    /// Have a fish that isn't scared go for the player's bait, or bite. Returns which way it swims then.
    pub(crate) fn tempt(&mut self, fish: &mut Animal, middle: Point) -> Option<Vec3> {
        let id = self.entities.me.id;
        self.entities.me.line.as_mut()?.tempt(&self.around.world, id, fish, middle)
    }
}

impl Sim {
    /// Pull out the line, with the fish that's biting, if one is.
    pub(crate) fn pull_line(&mut self) {
        let Person { id, line, stats, .. } = &mut *self.entities.me;
        let Some(line) = line.as_mut().filter(|line| line.pulled.is_none()) else { return };
        line.pulled = Some((line.pos, 0.0));
        let (at, floats) = (line.pos, line.floats);
        if line.bitten.take().is_some()
            && let Some(i) = self.entities.animals.iter().position(|a| a.bites == Some(*id) && !a.is_dead())
        {
            // It took the bait, and hangs there instead.
            stats.add_of(Stat::Caught, self.entities.animals[i].kind.name(), 1.0);
            (line.on, line.caught) = (None, true);
            let (fish, mut turn) = self.turn_of(i);
            turn.drain(Hazard::Hook, fish, fish.health);
        }
        self.entities.me.hands.swing = Some(0.0);
        if floats {
            self.make_noise(Sound::Plop, at);
        }
    }
}

impl Turn<'_> {
    /// Have the line back, with what's on it. Bait goes back on the rod.
    pub(crate) fn take_in_line(&mut self) {
        let Some(line) = self.entities.me.line.take() else { return };
        self.entities.me.inventory.take_off_line(&line);
        if line.caught {
            // The fish falls at their feet.
            let catch =
                self.entities.animals.iter_with(None).filter(|a| a.bites == Some(self.entities.me.id) && a.is_dead());
            catch.for_each(|fish| fish.bites = None);
            self.wear_tool(Item::FishingRod, 1);
        }
    }

    /// Whether it's a fish on a line that's being pulled in.
    pub(crate) fn hangs(&self, animal: &Animal) -> bool {
        let who = animal.bites.and_then(|id| self.entities.me.someone(id));
        who.and_then(|who| who.line).is_some_and(|line| line.caught)
    }
}

impl Sim {
    pub(crate) fn tick_fishing(&mut self) {
        let eye = self.entities.me.player.eye(1.0);
        let holds_rod = self.entities.me.inventory.held() == Some(Item::FishingRod) && self.entities.me.sleep.is_none();
        let id = self.entities.me.id;
        let Some(line) = &mut self.entities.me.line else { return };
        line.hold_still();
        if !holds_rod || line.pos.distance(eye) > LENGTH {
            return self.turn().take_in_line();
        }
        if let Some((from, time)) = &mut line.pulled {
            *time += TICK;
            let along = *time / PULL;
            if along >= 1.0 {
                return self.turn().take_in_line();
            }
            let hand = eye + Vec3::NEG_Y * 0.5;
            line.pos = from.lerp(hand, along) + Vec3::Y * 4.0 * along * (1.0 - along);
            if line.caught {
                let catch = self.entities.animals.iter_mut().filter(|a| a.bites == Some(id) && a.is_dead());
                for fish in catch {
                    fish.hold_still();
                    fish.velocity = Vec3::ZERO;
                    fish.pos = line.pos + Vec3::NEG_Y * (HOOKED + fish.size().1);
                }
            }
            return;
        }
        let fell_in = line.step(&self.around.world, eye);
        let at = line.pos;
        // It may have let go, or been speared.
        let biter = self.entities.animals.iter_mut().find(|a| a.bites == Some(id) && !a.is_dead());
        if biter.is_none() || !line.floats {
            line.bitten = None;
        }
        let mut dips = false;
        if let Some(time) = &mut line.bitten {
            dips = *time == 0.0;
            *time += TICK;
            if *time >= EATS {
                line.bitten = None;
                if let Some(fish) = biter {
                    fish.eats(line.eat_bait());
                }
            }
        }
        if fell_in {
            self.make_noise(Sound::Plop, at);
        }
        if dips {
            self.make_noise(Sound::Dip, at);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Berry, Block, Cure, DAY, Keeps, Meat, Piece};

    const BERRIES: Item = Item::Berries(Berry::Blueberry);

    /// With five berries on a rod, in the first slot.
    fn with_bait() -> Inventory {
        let mut inventory = Inventory::default();
        inventory.add(Item::FishingRod, 1);
        inventory.set_bait(0, Some((BERRIES, Batch { rot: 0.0, count: 5 })));
        inventory
    }

    #[test]
    fn pike_only_take_meat() {
        let baits = [Item::Meat(Meat::Game(Piece::Small), Cure::Raw), BERRIES, Item::DriedBerries(Berry::Blueberry)];
        assert_eq!(baits.map(|bait| Kind::Pike.takes(bait)), [true, false, false]);
    }

    #[test]
    fn bait_is_kept_when_the_rod_is_gone() {
        let wear_out = |i: &mut Inventory| i.wear(Item::FishingRod, 1000);
        let throw = |i: &mut Inventory| assert!(i.take_from(0, 1).is_some());
        for lose in [wear_out, throw] {
            let mut inventory = with_bait();
            lose(&mut inventory);
            assert_eq!((inventory.count(Item::FishingRod), inventory.count(BERRIES)), (0, 5));
            assert_eq!(inventory.ages(BERRIES).iter().map(|b| b.count).sum::<u32>(), 5);
        }
    }

    #[test]
    fn bait_goes_bad_on_the_rod() {
        let mut inventory = with_bait();
        let Some(Keeps::Days(days)) = BERRIES.keeps() else { panic!("berries go bad") };
        let keeps = days * DAY as f32;
        inventory.spoil(15.0, keeps * 0.5);
        assert!((0.4..0.6).contains(&inventory.bait(0).unwrap().1.rot));
        inventory.spoil(15.0, keeps);
        assert!(inventory.bait(0).is_none() && inventory.count(Item::Rotten) == 5);
    }

    #[test]
    fn rods_keep_their_bait_in_chests() {
        let mut inventory = with_bait();
        let weight = inventory.weight();
        let mut chest = Inventory::of_chest();
        chest.holds = 10.0;
        inventory.chest = Some(Box::new(chest));
        let on_rod = |i: &Inventory, slot| i.bait(slot).map(|b| b.1.count);
        inventory.send_across(0);
        assert_eq!(on_rod(&inventory, CHEST_FROM), Some(5));
        assert!((inventory.chest().unwrap().weight() - weight).abs() < 0.001 && inventory.weight() == 0.0);
        // Out again, by trading places.
        inventory.swap(CHEST_FROM, 3);
        assert_eq!((on_rod(&inventory, 3), inventory.count(Item::FishingRod)), (Some(5), 1));
        // It's put on there too, as much as the chest can hold.
        inventory.send_across(3);
        inventory.add(BERRIES, 1000);
        inventory.lift(0, false);
        inventory.put_down(CHEST_FROM, false);
        assert!((9.9..10.01).contains(&inventory.chest().unwrap().weight()));
        assert_eq!(on_rod(&inventory, CHEST_FROM).unwrap() + inventory.count(BERRIES), 1005);
        // It comes off again.
        inventory.put_down(0, false);
        inventory.lift(CHEST_FROM, true);
        assert!(inventory.bait(CHEST_FROM).is_none());
        assert_eq!(inventory.on_cursor().unwrap().1 + inventory.slots()[0].unwrap().1, 1005);
    }

    #[test]
    fn a_line_floats_over_a_slab_and_lies_on_one_with_little_water_at_its_foot() {
        for (fill, floats) in [(14, true), (4, false)] {
            let mut world = crate::made::world(1, 1);
            let p = IVec3::Y * (crate::made::GROUND + 20);
            world.prepare(0, 0);
            world.set_soaked(p, Block::Slab, Some(fill));
            let pos = Point::from(p.as_vec3() + Vec3::new(0.5, 1.5, 0.5));
            let (on, bitten, pulled) = (None, None, None);
            let mut line = Line { entity: Entity::at(pos), on, caught: false, floats: false, bitten, pulled };
            let plops = (0..200).filter(|_| line.step(&world, pos)).count();
            assert_eq!((plops, line.floats), (usize::from(floats), floats));
            let up = line.pos.y - p.y as f32;
            assert!((up - if floats { 0.875 } else { 0.5 }).abs() < 0.02, "{up}");
        }
    }

    #[test]
    fn floats_scare_fish_but_leaping_salmon_dont() {
        assert!(Sound::Plop.scares_fish() > 0.0);
        assert_eq!(Sound::Leap.scares_fish(), 0.0);
    }
}
