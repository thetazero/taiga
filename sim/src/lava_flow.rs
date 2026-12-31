//! Lava creeps. The heart of a volcano makes a few blocks of it a second, for as long as there's room for more: each goes to the
//! lowest place that the lava it's in touches. So it runs downhill, falls over edges, fills what's hollow, and stops at walls. It
//! never gets higher than the heart, which so is never buried.
//!
//! So far out from the heart, it's rock: what would flow on lands there as basalt, and builds up until it keeps the rest in.
//!
//! Lava that no heart feeds makes no more. It only runs down where there's room for it below.
//!
//! A campfire that lava touches burns without any fuel or smoke, as hot as if the strongest bellows blew on it.
//!
//! What the lava of a heart touches is only looked up while it flows. Once it's full, it rests until something changes near it.

use crate::hash::HashSet;
use crate::noise::place_hash01;
use crate::places::{PlaceSet, Places};
use crate::torus::off;
use crate::{Block, FADES, Sim, World};
use glam::{IVec3, Vec3Swizzles};
use taiga_matter::SIDES;
use taiga_matter::lava::REACH;

/// How many blocks of it a heart makes each time, which is once a second. A player with a wall to build is faster.
const MAKES: usize = 3;
/// How much lava without a heart moves each time.
const RUNS: usize = 60;
/// How far down it runs from the heart.
const DEEPEST: i32 = 60;
/// What's looked at of a heart's lava. There's room for less within its reach, but for deep holes that players dig.
const MOST: usize = 40_000;

const LEVEL: [IVec3; 4] = [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z];

/// How the lava of a world flows.
#[derive(Default)]
pub(crate) struct LavaFlow {
    /// What each heart feeds.
    fed: Places<IVec3, Fed>,
    /// Lava that something changed next to.
    stirred: PlaceSet<IVec3>,
    /// Campfires that it may have got to.
    fires: PlaceSet<IVec3>,
}

#[derive(Default)]
struct Fed {
    lava: PlaceSet<IVec3>,
    /// Whether there was no room for more, and nothing changed since.
    rests: bool,
}

/// What a heart's lava touches.
struct Flood {
    lava: PlaceSet<IVec3>,
    /// Where there's room for more, so that the heart isn't too far away or too low.
    room: Vec<IVec3>,
    /// Whether it goes on into land that isn't loaded.
    goes_on: bool,
}

/// Whether lava is rock there, by how far it is from its heart.
fn freezes(from_heart: IVec3) -> bool {
    from_heart.xz().as_vec2().length() > REACH
}

/// Where more lava goes first, of all places there's room at: the lowest, and by luck among those.
fn lowest(mut room: Vec<IVec3>, count: usize, luck: impl Fn(IVec3) -> f32) -> Vec<IVec3> {
    let Some(low) = room.iter().map(|p| p.y).min() else { return Vec::new() };
    room.retain(|p| p.y == low);
    room.sort_by(|a, b| luck(*a).total_cmp(&luck(*b)).then_with(|| a.to_array().cmp(&b.to_array())));
    room.truncate(count);
    room
}

impl World {
    /// Something changed there, so lava may flow on.
    pub(crate) fn stir_lava(&mut self, p: IVec3) {
        for (heart, fed) in self.lava.fed.iter_mut().filter(|(_, fed)| fed.rests) {
            let by = off(p, *heart);
            fed.rests = by.y > 1 || by.xz().as_vec2().length() > REACH + 2.0;
        }
        for p in [IVec3::ZERO].into_iter().chain(SIDES).map(|by| p + by) {
            match self.at(p) {
                Some(Block::Lava) => _ = self.lava.stirred.insert(p),
                Some(block) if block.is_campfire() => _ = self.lava.fires.insert(p),
                _ => {}
            }
        }
    }

    /// Whether lava touches a cell.
    pub(crate) fn is_by_lava(&self, p: IVec3) -> bool {
        SIDES.iter().any(|&side| self.at(p + side) == Some(Block::Lava))
    }

    fn lava_fits(&self, p: IVec3) -> bool {
        self.at(p).is_some_and(Block::lets_lava_in)
    }

    fn flood(&self, heart: IVec3) -> Flood {
        let mut flood = Flood { lava: PlaceSet::default(), room: Vec::new(), goes_on: false };
        let mut seen = HashSet::from_iter([heart]);
        let mut next = vec![heart];
        while let Some(p) = next.pop() {
            for side in SIDES.map(|side| p + side) {
                let is_in = (heart.y - DEEPEST..=heart.y).contains(&side.y);
                if !is_in || flood.lava.len() > MOST || !seen.insert(side) {
                    continue;
                }
                match self.at(side) {
                    Some(Block::Lava) => {
                        flood.lava.insert(side);
                        next.push(side);
                    }
                    Some(b) if b.lets_lava_in() => flood.room.push(side),
                    Some(_) => {}
                    None => flood.goes_on = true,
                }
            }
        }
        flood
    }

    /// Where rock ends up that forms there: on the ground under it, if that isn't too far down.
    fn rock_lands(&self, p: IVec3) -> Option<IVec3> {
        let holds = |y: i32| self.at(p.with_y(y - 1)).is_some_and(|b| !b.lets_lava_in());
        (p.y - DEEPEST..=p.y).rev().map(|y| (y, holds(y))).find(|(_, holds)| *holds).map(|(y, _)| p.with_y(y))
    }

    /// Where lava that nothing feeds runs to, if anywhere: down, or over an edge beside it.
    fn runs_to(&self, p: IVec3) -> Option<IVec3> {
        let under = p - IVec3::Y;
        let over_edge = || LEVEL.into_iter().find(|&s| self.lava_fits(p + s) && self.lava_fits(under + s));
        if self.lava_fits(under) { Some(under) } else { over_edge().map(|s| p + s) }
    }

    /// Have what's left of loose lava in a chunk that was just loaded run on.
    pub(crate) fn find_loose_lava(&mut self, lava: Vec<IVec3>) {
        let loose: Vec<_> = lava.into_iter().filter(|&p| self.lava_fits(p - IVec3::Y)).collect();
        self.lava.stirred.extend(loose);
    }

    fn put_lava(&mut self, p: IVec3, is_rock: bool) {
        let rock = if self.at(p).is_some_and(Block::quenches) { Block::Obsidian } else { Block::Basalt };
        self.set(p, if is_rock || rock == Block::Obsidian { rock } else { Block::Lava });
    }
}

impl Sim {
    pub(crate) fn flow_lava(&mut self) {
        let mut hearts = self.world.hearts_of(true);
        hearts.sort_unstable_by_key(|p| p.to_array());
        self.world.lava.fed.retain(|p, _| hearts.contains(p));
        for heart in hearts {
            self.feed_lava(heart);
        }
        self.run_down();
        for p in std::mem::take(&mut self.world.lava.fires) {
            if self.world.is_by_lava(p) && self.world.at(p) == Some(Block::Campfire) {
                self.fires.insert(p, 2.0 * FADES);
                self.world.set(p, Block::of_fire(2.0 * FADES));
            }
        }
    }

    /// Have a heart make more.
    fn feed_lava(&mut self, heart: IVec3) {
        if self.world.lava.fed.get(&heart).is_some_and(|fed| fed.rests) {
            return;
        }
        let Flood { mut lava, room, goes_on } = self.world.flood(heart);
        let mut places = HashSet::default();
        // It goes on once more land is loaded, or once whoever is in the way has left.
        let mut waits = goes_on;
        for p in room {
            let place = if freezes(p - heart) { self.world.rock_lands(p) } else { Some(p) };
            let Some(p) = place else { continue };
            if self.is_walled_in_by(p, freezes(p - heart)) { waits = true } else { _ = places.insert(p) }
        }
        let seed = self.world.seed() ^ self.ticks;
        // Some of it comes to rest near the heart, so that one sees where it comes from.
        let rests = |p: &&IVec3| !self.world.lava_fits(**p - IVec3::Y);
        let away = |p: &&IVec3| ((**p - heart).length_squared(), p.to_array());
        let beside = places.iter().filter(rests).min_by_key(away).copied();
        beside.iter().for_each(|p| _ = places.remove(p));
        let mut more = lowest(places.into_iter().collect(), MAKES - 1, |p| place_hash01(seed, p.x, p.z));
        more.extend(beside);
        let rests = more.is_empty() && !waits;
        for p in more {
            self.world.put_lava(p, freezes(p - heart));
            if self.world.at(p) == Some(Block::Lava) {
                lava.insert(p);
            }
        }
        self.world.lava.fed.insert(heart, Fed { lava, rests });
    }

    /// Whether someone is where lava would be rock at once.
    fn is_walled_in_by(&self, p: IVec3, is_rock: bool) -> bool {
        let is_wet = || self.world.at(p).is_some_and(Block::quenches) || self.world.cools_lava(p);
        (is_rock || is_wet()) && self.someone_overlaps(p)
    }

    /// Have lava that no heart feeds run down.
    fn run_down(&mut self) {
        let mut stirred: Vec<_> = std::mem::take(&mut self.world.lava.stirred).into_iter().collect();
        stirred.sort_unstable_by_key(|p| p.to_array());
        let later = stirred.split_off(stirred.len().min(RUNS));
        self.world.lava.stirred.extend(later);
        let is_fed = |sim: &Self, p: &IVec3| sim.world.lava.fed.values().any(|fed| fed.lava.contains(p));
        for p in stirred {
            if self.world.at(p) == Some(Block::Lava)
                && !is_fed(self, &p)
                && let Some(to) = self.world.runs_to(p)
            {
                let is_out = |heart: &IVec3| freezes(off(to, *heart)) && !freezes(off(p, *heart));
                let is_rock = self.world.lava.fed.keys().any(is_out);
                let Some(to) = (if is_rock { self.world.rock_lands(to) } else { Some(to) }) else { continue };
                if self.is_walled_in_by(to, is_rock) {
                    self.world.lava.stirred.insert(p);
                    continue;
                }
                self.world.set(p, Block::Air);
                self.world.put_lava(to, is_rock);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Input, Metal, Point, TICK, made};
    use glam::Vec3;

    const FLOOR: i32 = made::GROUND + 10;

    /// A heart on a big floor of stone in the air, this much higher than that, with these walls around: how high at each place.
    fn on_floor(up: i32, wall: impl Fn(i32, i32) -> i32) -> (Sim, IVec3) {
        let mut sim = made::sim(1, 3);
        sim.world.prepare(0, 0);
        let heart = IVec3::Y * (FLOOR + up);
        for (x, z) in (-34..=34).flat_map(|x| (-34..=34).map(move |z| (x, z))) {
            // Trees may stand there.
            for y in 0..=8 {
                let block = if y <= wall(x, z) { Block::Stone } else { Block::Air };
                sim.world.put(IVec3::new(x, FLOOR + y, z), block);
            }
        }
        (1..up).for_each(|y| sim.world.put(IVec3::Y * (FLOOR + y), Block::Stone));
        sim.world.put(heart, Block::LavaHeart);
        (sim, heart)
    }

    fn all(sim: &Sim, block: Block) -> Vec<IVec3> {
        let level = |y: i32| (-40..=40).flat_map(move |x| (-40..=40).map(move |z| IVec3::new(x, y, z)));
        (FLOOR - 9..FLOOR + 9).flat_map(level).filter(|&p| sim.world.at(p) == Some(block)).collect()
    }

    fn ring(size: i32, high: i32) -> impl Fn(i32, i32) -> i32 {
        move |x, z| if x.abs().max(z.abs()) == size { high } else { 0 }
    }

    #[test]
    fn it_goes_to_the_lowest_place_first() {
        let room = vec![IVec3::Y, IVec3::X, IVec3::new(2, 0, 0), IVec3::new(0, 3, 0)];
        assert_eq!(lowest(room.clone(), 1, |p| -p.x as f32), [IVec3::new(2, 0, 0)]);
        assert_eq!(lowest(room, 9, |p| p.x as f32).len(), 2);
        assert!(lowest(vec![], 3, |_| 0.0).is_empty());
    }

    #[test]
    fn it_is_rock_far_from_its_heart_however_deep_it_is() {
        assert!(!freezes(IVec3::new(29, -50, 0)) && freezes(IVec3::new(31, 0, 0)) && freezes(IVec3::new(25, 0, 25)));
    }

    #[test]
    fn a_heart_fills_what_is_around_it_up_to_its_own_height_and_rests_until_there_is_a_gap() {
        let (mut sim, heart) = on_floor(2, ring(3, 4));
        (0..60).for_each(|_| sim.flow_lava());
        let lava = all(&sim, Block::Lava);
        assert_eq!(lava.len(), 5 * 5 * 2 - 2);
        assert!(lava.iter().all(|p| p.y <= heart.y) && sim.world.lava.fed.get(&heart).unwrap().rests);
        sim.world.set(IVec3::new(3, FLOOR + 1, 0), Block::Air);
        (0..5).for_each(|_| sim.flow_lava());
        let more = all(&sim, Block::Lava).len() - lava.len();
        assert!((5..=5 * MAKES).contains(&more), "{more}");
    }

    #[test]
    fn walls_right_around_a_heart_stop_it() {
        let (mut sim, _) = on_floor(1, ring(1, 1));
        for side in LEVEL {
            sim.world.set(IVec3::Y * (FLOOR + 1) + side, Block::StoneBricks);
        }
        (0..5).for_each(|_| sim.flow_lava());
        assert_eq!(all(&sim, Block::Lava), []);
    }

    #[test]
    fn at_the_end_of_its_reach_it_dams_itself_with_rock() {
        // A channel, open at its end.
        let (mut sim, _) = on_floor(1, |x, z| if z.abs() == 1 || x < 0 { 3 } else { 0 });
        sim.world.set(IVec3::Y * (FLOOR + 1), Block::LavaHeart);
        (0..40).for_each(|_| sim.flow_lava());
        let lava = all(&sim, Block::Lava);
        assert_eq!(lava.len(), 30, "{lava:?}");
        assert_eq!(sim.world.at(IVec3::new(31, FLOOR + 1, 0)), Some(Block::Basalt));
    }

    #[test]
    fn it_waits_for_whoever_is_where_it_would_be_rock() {
        let (mut sim, heart) = on_floor(1, |x, z| if z.abs() == 1 || x < 0 { 3 } else { 0 });
        let dam = IVec3::new(31, FLOOR + 1, 0);
        sim.player.pos = Point::from(dam.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
        (0..40).for_each(|_| sim.flow_lava());
        assert_eq!(sim.world.at(dam), Some(Block::Air));
        assert!(!sim.world.lava.fed.get(&heart).unwrap().rests);
        sim.player.pos.y += 20.0;
        (0..2).for_each(|_| sim.flow_lava());
        assert_eq!(sim.world.at(dam), Some(Block::Basalt));
    }

    #[test]
    fn it_does_not_cool_around_someone_in_water() {
        let (mut sim, _) = on_floor(1, |x, z| if z.abs() == 1 || x < 0 { 3 } else { 0 });
        let wet = IVec3::new(4, FLOOR + 1, 0);
        sim.world.put(wet, Block::Water);
        assert!(!sim.is_walled_in_by(wet, false), "nobody is there");
        sim.player.pos = Point::from(wet.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
        assert!(sim.is_walled_in_by(wet, false));
        assert!(!sim.is_walled_in_by(wet - IVec3::X * 2, false), "it's dry there");
    }

    #[test]
    fn what_a_heart_just_made_stays_part_of_its_lava() {
        let (mut sim, heart) = on_floor(3, |_, _| 0);
        for _ in 0..10 {
            sim.flow_lava();
            let fed = &sim.world.lava.fed.get(&heart).unwrap().lava;
            assert!(all(&sim, Block::Lava).iter().all(|p| fed.contains(p)));
            assert_eq!(sim.world.flood(heart).lava.len(), all(&sim, Block::Lava).len(), "none of it is loose");
        }
    }

    #[test]
    fn loose_lava_lands_as_rock_past_the_reach_and_runs_on_after_loading() {
        let (mut sim, heart) = on_floor(3, |_, _| 0);
        let edge = IVec3::new(30, FLOOR + 3, 0);
        sim.world.put(edge - IVec3::Y, Block::Stone);
        // The heart is full, and this isn't its lava.
        sim.world.lava.fed.insert(heart, Fed { rests: true, ..Fed::default() });
        for (x, z) in [(-1, 0), (0, 1), (0, -1)] {
            (0..2).for_each(|y| sim.world.put(edge + IVec3::new(x, -y, z), Block::Stone));
        }
        sim.world.put(edge, Block::Lava);
        sim.world.lava.stirred.insert(edge);
        sim.run_down();
        assert_eq!(sim.world.at(edge.with_x(31).with_y(FLOOR + 1)), Some(Block::Basalt));

        let high = IVec3::new(10, FLOOR + 6, 0);
        sim.world.put(high, Block::Lava);
        sim.world.lava.stirred = PlaceSet::default();
        sim.world.find_loose_lava(vec![high]);
        assert!(sim.world.lava.stirred.contains(&high));
    }

    #[test]
    fn water_makes_rock_of_what_flows_into_it() {
        let (mut sim, _) = on_floor(1, |x, z| if z.abs() == 1 || x < 0 { 3 } else { 0 });
        sim.world.put(IVec3::new(4, FLOOR + 1, 0), Block::Water);
        (0..10).for_each(|_| sim.flow_lava());
        assert_eq!(all(&sim, Block::Obsidian).len(), 1);
        assert!(all(&sim, Block::Lava).iter().all(|p| p.x < 4));
    }

    /// A campfire in a small closed forge of brick with a cast in it, and lava behind the campfire. Returns the campfire.
    fn forge() -> (Sim, IVec3) {
        let (mut sim, heart) = on_floor(3, |_, _| 0);
        (sim.animals.spawning, sim.collapses, sim.flows) = (false, false, false);
        sim.world.put(heart, Block::Stone);
        let fire = heart + IVec3::new(0, 0, 9);
        for (x, y, z) in (-2..=3).flat_map(|x| (-1..=1).flat_map(move |y| (-1..=1).map(move |z| (x, y, z)))) {
            sim.world.set(fire + IVec3::new(x, y, z), Block::ClayBricks);
        }
        sim.world.set(fire + IVec3::X, Block::Cast);
        sim.world.set(fire, Block::Campfire);
        sim.world.set(fire - IVec3::X, Block::Lava);
        (sim, fire)
    }

    fn pass(sim: &mut Sim, seconds: f32) {
        for _ in 0..(seconds / TICK) as u32 {
            (sim.vitals.food, sim.vitals.warmth) = (100.0, 100.0);
            sim.tick(&Input::default());
        }
    }

    #[test]
    fn lava_heats_a_forge_without_fuel_until_it_is_rock() {
        let (mut sim, fire) = forge();
        pass(&mut sim, 60.0);
        assert_eq!(sim.world.at(fire), Some(Block::LitCampfire));
        assert_eq!(sim.world.at(fire - IVec3::X), Some(Block::Lava), "it stays where it is");
        assert_eq!(sim.all_fires().map(|fire| fire.smoke).sum::<f32>(), 0.0);
        let hot = sim.temperature(fire + IVec3::X);
        assert!(hot > Metal::Iron.melts_at().unwrap(), "{hot}");
        sim.world.set(fire - IVec3::X, Block::Obsidian);
        pass(&mut sim, 10.0);
        let left = sim.fires[&fire];
        assert!((2.0 * FADES - 11.0..2.0 * FADES - 9.0).contains(&left), "it burns down as usual: {left}");
    }

    #[test]
    fn lava_without_a_heart_runs_down_but_makes_no_more() {
        let (mut sim, heart) = on_floor(3, |_, _| 0);
        sim.world.put(heart, Block::Stone);
        let top = heart + IVec3::Y;
        sim.world.set(top, Block::Lava);
        (0..10).for_each(|_| sim.flow_lava());
        let lava = all(&sim, Block::Lava);
        assert!(lava.len() == 1 && lava[0].y == FLOOR + 1, "{lava:?}");
    }
}
