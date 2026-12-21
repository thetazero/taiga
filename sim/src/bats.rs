//! Bats fly out of their cave when it gets dark, look for gnats around it, and come back. Some fly on to another cave, and
//! others come from there: which ones is up to `regions::caves`. Where everyone sleeps, those are there at once.
//!
//! They only leave and come where there's a way through the air between the cave and the sky.

use crate::animals::{Animal, Kind, TURNS_UP};
use crate::birds::Flight;
use crate::body::GAP;
use crate::caves::Cave;
use crate::chunk::{ChunkPos, SIZE};
use crate::climate::{daylight, hour, is_night};
use crate::ecology::newcomer;
use crate::paths::corners;
use crate::places::Places;
use crate::populations::{CAVE, chunk_of, is_wild};
use crate::regions::real::Head;
use crate::tally::Why;
use crate::torus::{near, off};
use crate::{Block, Flat, Point, Sim, TICK, World};
use glam::{IVec3, Vec2, Vec3, Vec3Swizzles};
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::f32::consts::TAU;

/// How far from its mouth a deep cave reaches, about, in blocks.
const DEEP: i32 = 200;
/// How many cells are looked at for a way out, at most.
const LOOKS: usize = 50_000;
/// Every how many seconds a bat that hangs flies out: in the first hour of the night, and later. So they pour out at dusk.
const FLIES_OUT: [f32; 2] = [15.0, 300.0];
/// How long it stays out, in seconds.
const STAYS_OUT: (f32, f32) = (30.0, 100.0);
/// How far from the mouth of its cave it flits about, in blocks, and how high over the ground.
const ROAMS: (f32, f32) = (4.0, 32.0);
const HIGH: (f32, f32) = (3.0, 11.0);
/// How far it flies at a time on its way to another cave, and how far off that it looks for the way in, in blocks.
const LEGS: [f32; 3] = [20.0, 10.0, 5.0];
const ENTERS: f32 = 24.0;
/// How far it goes up where it gets no farther, in blocks.
const CLIMBS: [f32; 2] = [12.0, 6.0];
/// How far to a side of straight on it strays, in radians.
const STRAYS: f32 = 0.5;
/// How far from where it's going it turns to the next place, so that it doesn't slow down, in blocks.
const TURNS: f32 = 5.0;
/// After how many seconds in the air it should be moving, and how far it gets in a tick at most if it isn't, in blocks.
const STARTS: f32 = 1.0;
const STANDS: f32 = 0.005;
/// How many places it looks at to fly to, or to hang from, and how many of those may be closed off.
const PLACES: usize = 8;
const CLOSED: usize = 2;
/// Seconds until it looks again if it found none, and until it tries another cave if it doesn't get into one.
const LOOKS_AGAIN: f32 = 0.5;
const TRIES_AGAIN: f64 = 20.0;
/// For how many seconds one that finds no way out doesn't look again, as that looks through the whole cave.
const CLOSED_FOR: f64 = 240.0;
/// How far from the edge of loaded land those turn up that come from beyond it, in blocks.
const INSIDE: f32 = 12.0;
/// How far it is between the places looked at for that edge, in blocks.
const STRIDE: f32 = 4.0;
/// Every how many ticks one that's outside for no reason looks for its cave.
const LOOKS_HOME: u32 = 20;

/// See `Animal::outing`.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Outing {
    /// The cave that it goes into in the end: the middle of the chunk of its mouth.
    to: Flat,
    /// Until when it stays around that first. 0 if it only goes there, as to another cave.
    until: f64,
    stage: Stage,
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
enum Stage {
    /// It found no way out, so it doesn't look for one until then.
    StaysIn,
    Leaves,
    Flies,
    Enters,
}

/// Every how many seconds one that hangs flies out at a time, if it does.
fn flies_out_every(time: f64) -> Option<f32> {
    let since = (hour(time) - daylight(time).1).rem_euclid(24.0);
    is_night(time).then(|| FLIES_OUT[usize::from(since >= 1.0)])
}

impl World {
    /// How a bat gets from a cell to the sky, cell by cell, if it does, only where land is loaded: nobody knows what's in the
    /// way elsewhere. It looks toward `mouth` first, as that's the quickest.
    fn way_out(&self, from: IVec3, mouth: IVec3) -> Option<Vec<IVec3>> {
        let far = |p: IVec3| Reverse(p.distance_squared(mouth));
        let is_open = |p: IVec3| !self.stops_birds(p) && !self.at(p).is_some_and(Block::is_wet);
        if !is_open(from) {
            return None;
        }
        let mut before = Places::default();
        before.insert(from, from);
        let mut next = BinaryHeap::from([(far(from), from.to_array())]);
        while let Some((_, cell)) = next.pop() {
            let p = IVec3::from_array(cell);
            if self.sees_sky(p) {
                let back = |p: &IVec3| before.get(p).copied().filter(|b| b != p);
                let mut way: Vec<_> = std::iter::successors(Some(p), back).collect();
                way.reverse();
                return Some(way);
            }
            if before.len() >= LOOKS {
                return None;
            }
            for side in [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z] {
                let to = p + side;
                let is_loaded = self.chunks.is_loaded(&ChunkPos::of_block(to.x, to.z));
                if is_loaded && is_open(to) && !before.contains_key(&to) {
                    before.insert(to, p);
                    next.push((far(to), to.to_array()));
                }
            }
        }
        None
    }

    /// The chunk of the mouth of the cave that something is in, or else of the nearest, as from far down.
    fn cave_of(&self, at: Point) -> Option<ChunkPos> {
        let at = at.floor().as_ivec3();
        let far = |mouth: IVec3| off(mouth.with_y(at.y), at).length_squared();
        let caves = self.land.terrain.caves(at.x - DEEP, at.z - DEEP, 2 * DEEP);
        let is_in = |c: &Cave| c.hollows.get(&(at.x, at.z)).is_some_and(|h| (h.floor..=h.ceiling).contains(&at.y));
        let cave = caves.iter().min_by_key(|c| (!is_in(c), far(c.mouth)))?;
        Some(ChunkPos::of_block(cave.mouth.x, cave.mouth.z))
    }
}

/// About where the mouth of a cave is, given its chunk, as counted from something in it.
fn mouth_from(at: IVec3, cave: ChunkPos) -> IVec3 {
    near(IVec3::new(cave.x * SIZE + SIZE / 2, at.y, cave.z * SIZE + SIZE / 2), at)
}

fn center(p: IVec3) -> Point {
    Point::from(p.as_vec3() + 0.5)
}

impl Animal {
    /// Fly until its middle is at the last of these points.
    fn fly_along(&mut self, path: Vec<Point>) {
        let Some(&end) = path.last() else { return };
        let to = end + Vec3::NEG_Y * (GAP + self.size().1 / 2.0);
        self.flight = Some(Flight::along(to, self.middle(), path, false));
        (self.asleep, self.until_turn) = (false, 0.0);
    }
}

impl Sim {
    /// What a bat does that's out, or about to be, and isn't flying right now. Returns whether it is.
    pub(crate) fn is_out(&mut self, bat: &mut Animal) -> bool {
        if bat.outing.is_none() {
            bat.outing = self.goes_out(bat);
        }
        let Some(outing) = &bat.outing else { return false };
        if outing.stage == Stage::StaysIn {
            if self.time >= outing.until {
                bat.outing = None;
            }
            return false;
        }
        if outing.stage == Stage::Enters {
            // It's there, or something got in its way, and then it looks for somewhere to hang.
            (bat.outing, bat.bound) = (None, None);
            return false;
        }
        bat.until_turn -= TICK;
        if bat.until_turn <= 0.0 {
            bat.until_turn = LOOKS_AGAIN;
            self.next_leg(bat);
        }
        if bat.flight.is_none() && bat.outing.is_some() {
            bat.step(&self.world, Vec3::ZERO, false);
        }
        bat.outing.as_ref().is_some_and(|o| o.stage != Stage::StaysIn)
    }

    /// One that flies about outside goes on before it's all the way where it was going.
    pub(crate) fn flies_on(&mut self, bat: &mut Animal) {
        // Something that it can't squeeze by is in its way, so it looks for another from here.
        if bat.outing.is_some() && bat.airborne > STARTS && bat.pos.distance(bat.previous_pos) < STANDS {
            bat.flight = None;
            return;
        }
        let flits = bat.outing.as_ref().is_some_and(|o| o.stage == Stage::Flies);
        let is_near = |f: &Flight| bat.middle_at(f.to).distance(bat.middle()) < TURNS;
        if flits && bat.flight.as_ref().is_some_and(is_near) {
            self.next_leg(bat);
        }
    }

    /// Whether one that isn't out flies out now. The young stay in, and so do all when it's freezing, as there are no gnats.
    fn goes_out(&mut self, bat: &Animal) -> Option<Outing> {
        if !is_wild(bat) || bat.is_young() {
            return None;
        }
        let home = || self.world.cave_of(bat.pos).map(middle);
        // One that's outside, as in a world that was just loaded, goes home.
        if self.world.sees_sky(bat.middle().floor().as_ivec3()) {
            // It isn't looked for in each tick.
            let looks = self.ticks.wrapping_add(bat.tag).is_multiple_of(LOOKS_HOME);
            return looks.then(home)?.map(|to| Outing { to, until: 0.0, stage: Stage::Flies });
        }
        let every = flies_out_every(self.time)?;
        if self.animals.random.next() >= TICK / every || self.weather().outdoors(bat.pos.raw()) <= 0.0 {
            return None;
        }
        let to = home()?;
        let until = self.time + f64::from(self.animals.random.between(STAYS_OUT.0, STAYS_OUT.1));
        Some(Outing { to, until, stage: Stage::Leaves })
    }

    /// Set off to where a bat that's out goes next.
    fn next_leg(&mut self, bat: &mut Animal) {
        let Some(Outing { to, until, stage }) = bat.outing.clone() else { return };
        let at = bat.middle().floor().as_ivec3();
        if stage == Stage::Leaves && !self.world.sees_sky(at) {
            let home = self.world.cave_of(bat.pos);
            let way = home.and_then(|home| self.world.way_out(at, mouth_from(at, home)));
            let Some(way) = way else {
                let until = self.time + CLOSED_FOR;
                (bat.outing, bat.bound) = (Some(Outing { to, until, stage: Stage::StaysIn }), None);
                return;
            };
            // Deep caves have more than one mouth, so it comes back to the one that it leaves by.
            if let Some(out) = way.last().and_then(|out| self.world.cave_of(center(*out))).filter(|_| until > 0.0) {
                bat.outing = Some(Outing { to: middle(out), until, stage });
            }
            let way: Vec<_> = way.into_iter().map(center).collect();
            return bat.fly_along(corners(&self.world, bat.middle(), &way, bat.size()));
        }
        // Only from here on, or it would be gone from inside its cave where loaded land ends close by.
        if stage == Stage::Leaves && until == 0.0 {
            bat.bound = Some(to);
        }
        let roams = self.time < until;
        let mut next = Outing { to, until, stage: Stage::Flies };
        if roams || to.distance(bat.pos.xz()) > ENTERS {
            if let Some(leg) = self.leg(bat, to, roams) {
                bat.fly_along(vec![leg]);
            }
        } else if let Some(way) = self.way_in(bat, chunk_of(to)) {
            next.stage = Stage::Enters;
            bat.fly_along(way);
        } else {
            // It's closed, so it goes elsewhere.
            next.until = self.time + TRIES_AGAIN;
            if let Some(other) = self.populations.regions_mut().and_then(|r| r.other_cave(chunk_of(to))) {
                next.to = other;
                bat.bound = Some(other);
            }
        }
        bat.outing = Some(next);
    }

    /// Somewhere in the air to fly to from here: around a place, or on the way there. Where the hillside is in its way, it looks
    /// farther to the sides, and then goes up.
    fn leg(&mut self, bat: &Animal, to: Flat, roams: bool) -> Option<Point> {
        let from = bat.middle();
        let on = (to - from.xz()).to_angle();
        let is_open = |sim: &Self, end: &Point| sim.world.is_open(from, *end, bat.size());
        let leg = (0..PLACES).find_map(|i| {
            let random = &mut self.animals.random;
            let high = random.between(HIGH.0, HIGH.1);
            let flat = if roams {
                to + Vec2::from_angle(random.between(0.0, TAU)) * random.between(ROAMS.0, ROAMS.1)
            } else {
                let strays = STRAYS * (1 + i / LEGS.len()) as f32;
                from.xz() + Vec2::from_angle(on + random.between(-strays, strays)) * LEGS[i % LEGS.len()]
            };
            self.over(flat, high).filter(|end| is_open(self, end))
        });
        leg.or_else(|| CLIMBS.iter().map(|up| from + Vec3::Y * *up).find(|end| is_open(self, end)))
    }

    /// So high over what's in a column, if it's loaded.
    fn over(&self, at: Flat, high: f32) -> Option<Point> {
        let top = self.world.top(at.x.floor() as i32, at.z.floor() as i32)?;
        Some(at.with_y(top as f32 + 1.0 + high))
    }

    /// The way from where a bat is into a cave, to where it hangs then, if it gets in.
    fn way_in(&mut self, bat: &Animal, cave: ChunkPos) -> Option<Vec<Point>> {
        let (new, mut way) = self.gets_into(cave)?;
        way.reverse();
        let mut path = bat.way_by_air(&self.world, center(way[0]))?;
        let inside: Vec<_> = way.into_iter().map(center).chain([new.middle()]).collect();
        path.extend(corners(&self.world, inside[0], &inside[1..], bat.size()));
        Some(path)
    }

    /// A bat somewhere in the cave with its mouth in this chunk, or one beside it, and its way out, if there's any. Of a cave
    /// that's partly loaded, that's in the loaded part.
    fn gets_into(&mut self, cave: ChunkPos) -> Option<(Animal, Vec<IVec3>)> {
        let floors = self.world.land.terrain.cave_floors(cave.x * SIZE - CAVE, cave.z * SIZE - CAVE, SIZE + 2 * CAVE);
        let mut closed = 0;
        for _ in 0..PLACES {
            let random = &mut self.animals.random;
            let floor = floors.get((random.next() * floors.len() as f32) as usize)?.at;
            let new = newcomer(Kind::Bat, Flat::from(floor.as_vec3().xz() + 0.5), self.time, random);
            let placed = self.place_in_cave(&new).filter(|bat| self.world.chunks.is_loaded(&chunk_of(bat.pos.xz())));
            let Some(mut bat) = placed else { continue };
            (bat.food, bat.health) = (new.food, new.health);
            let at = bat.middle().floor().as_ivec3();
            match self.world.way_out(at, mouth_from(at, cave)) {
                Some(way) => return Some((bat, way)),
                None => closed += 1,
            }
            if closed == CLOSED {
                break;
            }
        }
        None
    }

    /// In a step of `Regions` at night, some bats set off from loaded caves to others, and some come from those that aren't
    /// loaded.
    pub(crate) fn bats_change_caves(&mut self) {
        if !is_night(self.time) {
            return;
        }
        let unseen = self.all_sleep() || self.animals.alone;
        let mut all = std::mem::take(&mut self.animals.all);
        all.retain_mut(|bat| {
            let Some(to) = self.leaves_cave(bat) else { return true };
            if !unseen {
                bat.outing = Some(Outing { to, until: 0.0, stage: Stage::Leaves });
                return true;
            }
            if self.world.chunks.is_loaded(&chunk_of(to)) {
                if let Some((mut new, _)) = self.gets_into(chunk_of(to)) {
                    (new.life, new.food, new.health) = (bat.life, bat.food, bat.health);
                    *bat = new;
                }
                return true;
            }
            self.animals.ecology.tally.note(bat.kind, Why::Left);
            if let Some(regions) = self.populations.regions_mut() {
                regions.leave(Head { at: to, ..bat.head() });
            }
            false
        });
        let come = self.populations.regions_mut().map(|regions| regions.bats_come());
        for (head, to) in come.into_iter().flatten() {
            let new = self.gets_into(to).map(|(bat, _)| bat);
            let new = if unseen { new } else { new.and_then(|bat| self.flies_in(bat, head.at, middle(to))) };
            if let Some(bat) = new {
                self.animals.ecology.tally.note(bat.kind, Why::Arrived);
                all.push(bat);
            } else if let Some(regions) = self.populations.regions_mut() {
                regions.leave(head);
            }
        }
        self.animals.all = all;
    }

    /// The cave that one leaves for in a step, if it does and can.
    fn leaves_cave(&mut self, bat: &Animal) -> Option<Flat> {
        let stays = !is_wild(bat) || bat.is_young() || bat.outing.is_some() || self.world.is_webbed(&bat.body());
        if bat.kind != Kind::Bat || stays {
            return None;
        }
        let home = self.world.cave_of(bat.pos)?;
        let to = self.populations.regions_mut()?.bat_flies_to(home)?;
        let at = bat.middle().floor().as_ivec3();
        self.world.way_out(at, mouth_from(at, home)).map(|_| to)
    }

    /// Have a bat come into sight where loaded land ends, on its way from one place to a cave, unless a player is right there.
    fn flies_in(&self, mut bat: Animal, from: Flat, to: Flat) -> Option<Animal> {
        let way = (from - to).normalize_or_zero();
        let far = (from - to).length();
        let is_loaded = |on: &f32| self.world.chunks.is_loaded(&chunk_of(to + way * *on));
        let edge = std::iter::successors(Some(0.0), |on| Some(on + STRIDE))
            .take_while(|on| *on < far && is_loaded(on))
            .last()?;
        let at = to + way * (edge - INSIDE).max(0.0);
        if self.whereabouts().distance(at) < TURNS_UP {
            return None;
        }
        bat.pos = self.over(at, HIGH.1)?;
        (bat.previous_pos, bat.until_turn) = (bat.pos, 0.0);
        (bat.outing, bat.bound) = (Some(Outing { to, until: 0.0, stage: Stage::Flies }), Some(to));
        Some(bat)
    }
}

/// The middle of a chunk.
fn middle(pos: ChunkPos) -> Flat {
    Flat::from((Vec2::new(pos.x as f32, pos.z as f32) + 0.5) * SIZE as f32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::regions::Regions;
    use crate::regions::kinds::{FOOD, Food};
    use crate::regions::real::number;
    use crate::ways::{CHUNKS, Ways};
    use crate::{DAY, Input, made};

    /// By a cave, with another one 160 blocks off, and nothing else that animals live on. The player stands in front of it.
    fn by_cave() -> (Sim, ChunkPos, ChunkPos) {
        let mouth = made::cave().mouth;
        let mut sim = made::sim(1, 4);
        (sim.animals.spawning, sim.collapses, sim.flows) = (false, false, false);
        sim.player.pos = sim.world.prepare(mouth.x + 12, mouth.z);
        while !sim.world.is_settled() {
            sim.stream();
        }
        let here = ChunkPos::of_block(mouth.x, mouth.z);
        let there = ChunkPos::new(here.x + 10, here.z);
        sim.tick_numbers();
        (sim, here, there)
    }

    /// Fill the tunnel from the mouth to the hall.
    fn close(sim: &mut Sim) {
        let cave = made::cave();
        let hall = cave.mouth.x - 18;
        for (&(x, z), hollow) in cave.hollows.iter().filter(|(at, _)| at.0 > hall) {
            (hollow.floor..=hollow.ceiling).for_each(|y| sim.world.set(IVec3::new(x, y, z), Block::Stone));
        }
    }

    #[test]
    fn the_mouth_is_close_by_however_its_chunk_is_counted() {
        let at = IVec3::new(-100, 20, -300);
        let cave = ChunkPos::of_block(-130, -310);
        let other = ChunkPos::new(cave.x + CHUNKS, cave.z + CHUNKS);
        assert_eq!(mouth_from(at, other), mouth_from(at, cave));
        assert!(mouth_from(at, other).distance_squared(at) < 50 * 50);
    }

    #[test]
    fn they_pour_out_at_dusk_and_none_leave_by_day() {
        let sets = f64::from(daylight(0.0).1) / 24.0 * DAY;
        assert_eq!(flies_out_every(sets - 60.0), None);
        let [dusk, later] = [20.0, 60.0].map(|on| flies_out_every(sets + on).unwrap());
        assert!(dusk < later);
    }

    #[test]
    fn bats_get_into_a_cave_until_its_closed() {
        let (mut sim, here, there) = by_cave();
        assert!(sim.gets_into(here).is_some() && sim.gets_into(there).is_none(), "there's no cave in this world");
        close(&mut sim);
        assert!(sim.gets_into(here).is_none());
    }

    #[test]
    fn a_bat_that_finds_no_way_out_doesnt_look_again_for_a_while() {
        let (mut sim, here, _) = with_bats(1);
        close(&mut sim);
        let mut bat = sim.animals.all.remove(0);
        bat.outing = Some(Outing { to: middle(here), until: sim.time, stage: Stage::Leaves });
        assert!(!sim.is_out(&mut bat));
        assert!(bat.outing.as_ref().is_some_and(|o| o.stage == Stage::StaysIn));
        sim.time += CLOSED_FOR;
        assert!(!sim.is_out(&mut bat) && bat.outing.is_none());
    }

    /// Count animals beyond loaded land too, which takes a second to set up.
    fn with_regions(sim: &mut Sim, caves: [ChunkPos; 2]) {
        let mut fits = vec![[0.0; FOOD]; (CHUNKS * CHUNKS) as usize];
        for at in caves {
            fits[(at.z.rem_euclid(CHUNKS) * CHUNKS + at.x.rem_euclid(CHUNKS)) as usize][Food::Gnats as usize] = 1.0;
        }
        sim.populations.set(Regions::of(Ways::all_land(), fits), &sim.world.chunks);
        sim.tick_numbers();
    }

    /// At midnight, with this many bats in the hall.
    fn with_bats(count: usize) -> (Sim, ChunkPos, ChunkPos) {
        let (mut sim, here, there) = by_cave();
        sim.time = 21.0 * DAY;
        let hall = Point::from(made::cave().hall.as_vec3() + Vec3::new(0.5, 1.0, 0.5));
        sim.animals.all = (0..count).map(|_| Animal::at(Kind::Bat, hall)).collect();
        sim.tick_numbers();
        (sim, here, there)
    }

    fn is_outside(sim: &Sim, bat: &Animal) -> bool {
        sim.world.sees_sky(bat.middle().floor().as_ivec3())
    }

    fn until(sim: &mut Sim, seconds: f32, mut done: impl FnMut(&mut Sim) -> bool) -> bool {
        (0..(seconds / TICK) as u32).any(|_| {
            sim.vitals = Default::default();
            sim.tick(&Input::default());
            done(sim)
        })
    }

    #[test]
    fn a_bat_flies_out_and_back_in() {
        let (mut sim, here, _) = with_bats(1);
        let until_when = sim.time + 20.0;
        sim.animals.all[0].outing = Some(Outing { to: middle(here), until: until_when, stage: Stage::Leaves });
        assert!(until(&mut sim, 20.0, |sim| is_outside(sim, &sim.animals.all[0])), "it's still inside");
        // It's not a jump from one place to another.
        let mut last = sim.animals.all[0].pos;
        let back = until(&mut sim, 120.0, |sim| {
            let bat = &sim.animals.all[0];
            assert!(bat.pos.distance(last) < 1.5, "{last:?} {:?}", bat.pos);
            last = bat.pos;
            bat.outing.is_none() && bat.hangs_upside_down(&sim.world)
        });
        assert!(back && !is_outside(&sim, &sim.animals.all[0]), "it's still out");
        assert!(sim.time > until_when);
    }

    #[test]
    fn a_bat_flies_off_to_a_cave_that_isnt_loaded_and_another_comes_from_there() {
        const BATS: usize = 6;
        let (mut sim, here, there) = with_bats(BATS);
        with_regions(&mut sim, [here, there]);
        let number = number(Kind::Bat).unwrap();
        // Or none leave loaded land.
        sim.animals.spawning = true;
        let far = |sim: &Sim| sim.populations.regions().unwrap().count_all(number);
        for (tag, bat) in sim.animals.all.iter_mut().enumerate() {
            bat.tag = tag as u32;
            bat.outing = Some(Outing { to: middle(there), until: 0.0, stage: Stage::Leaves });
        }
        let mut out = Vec::new();
        let gone = until(&mut sim, 60.0, |sim| {
            assert_eq!(sim.animals.all.len() as f64 + far(sim), BATS as f64);
            // It's only gone at the edge of loaded land once it's outside.
            let bound = || sim.animals.all.iter().filter(|bat| bat.bound.is_some());
            assert!(bound().filter(|bat| !out.contains(&bat.tag)).all(|bat| is_outside(sim, bat)));
            out = bound().map(|bat| bat.tag).collect();
            sim.animals.all.is_empty()
        });
        assert!(gone, "some are still here");

        let new = sim.gets_into(here).unwrap().0;
        let new = sim.flies_in(new, middle(there), middle(here)).unwrap();
        assert!(is_outside(&sim, &new) && new.pos.distance(sim.player.pos) > TURNS_UP);
        sim.animals.all.push(new);
        let hangs = |sim: &mut Sim| !sim.animals.all.is_empty() && sim.animals.all[0].hangs_upside_down(&sim.world);
        assert!(until(&mut sim, 90.0, hangs), "it's not in yet");
        assert!(!is_outside(&sim, &sim.animals.all[0]));
    }

    #[test]
    fn none_are_lost_or_made_as_they_change_caves() {
        let (mut sim, here, there) = with_bats(20);
        with_regions(&mut sim, [here, there]);
        let bat = number(Kind::Bat).unwrap();
        // As while everyone sleeps.
        sim.animals.alone = true;
        let count = |sim: &Sim| (sim.animals.all.len(), sim.populations.regions().unwrap().count_all(bat));
        let steps = |sim: &mut Sim| (0..300).for_each(|_| sim.bats_change_caves());
        steps(&mut sim);
        let (left, gone) = count(&sim);
        assert!(gone > 0.0 && left as f64 + gone == 20.0, "{left} {gone}");

        // All that are here now come from the other one.
        sim.animals.all.clear();
        sim.populations.regions_mut().unwrap().at(there, false).unwrap().set_count(bat, 1000.0);
        (0..20).for_each(|_| sim.bats_change_caves());
        let (came, far) = count(&sim);
        assert!(came > 0 && far + came as f64 == 1000.0, "{came} {far}");
        assert!(sim.animals.all.iter().all(|a| !is_outside(&sim, a)));

        close(&mut sim);
        steps(&mut sim);
        assert_eq!(count(&sim), (came, far), "it's closed");
    }
}
