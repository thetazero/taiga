//! The salmon run: every autumn, just before winter, salmon swim from the big lakes up the rivers, and leap up falls on
//! the way. As winter comes, they swim back down.

use crate::animals::{Animal, Kind, Random};
use crate::climate::YEAR;
use crate::generate::WATER_LEVEL;
use crate::hash::HashSet;
use crate::noise::{hash01, place_hash01};
use crate::player::GRAVITY;
use crate::rivers::{self, Stretch};
use crate::{Block, DAY, Flat, Land, Point, Sim, World, lakes};
use glam::{IVec3, Vec2, Vec3};

/// From which day of the year to which they run. Rivers begin to freeze at the end of that.
const RUN: (f64, f64) = (6.3, 8.7);
/// Until when more set off.
const SET_OFF: f64 = 7.8;
/// Half of how wide a river is at least that they swim up, in blocks.
const WIDE: f32 = 1.7;
/// How far from the middle of one, besides that, they're still in it, and how near a point of it they've got there.
const BESIDE: f32 = 3.0;
const THERE: f32 = 2.5;
/// How far from the mouth of a river they come, in blocks.
const COMES_FROM: f32 = 350.0;
/// How far one that's far from the player gets in a step of `Ecology`, and how likely it goes on rather than rests.
const FAR: f32 = 40.0;
const GOES_ON: f32 = 0.25;
/// For how many seconds one near the player does either, and how much of that it swims.
const SPELL: f64 = 20.0;
const SWIMS: f32 = 0.5;
/// How much of a river is spawning grounds, and how likely one that's there goes on, instead.
const GROUNDS: f32 = 0.3;
const GOES_ON_FROM_GROUNDS: f32 = 0.06;
/// About how many blocks of a river there are for each.
const APART: f32 = 4.0;
/// How many blocks up and down they leap at falls, how far ahead, and how fast forward, in blocks per second.
const LEAPS_UP: i32 = 4;
const LEAPS_DOWN: i32 = 8;
const AHEAD: i32 = 3;
const FORWARD: f32 = 3.0;
/// How much higher than the water they leap.
const OVER: f32 = 0.8;

/// Whether they run.
pub(crate) fn run_at(time: f64) -> bool {
    (RUN.0..RUN.1).contains(&(time.rem_euclid(YEAR) / DAY))
}

/// Whether more set off.
pub(crate) fn set_off_at(time: f64) -> bool {
    (RUN.0..SET_OFF).contains(&(time.rem_euclid(YEAR) / DAY))
}

/// Whether one is up a river, if it's in water: higher than the big lakes.
fn is_up(land: &Land, p: Vec2) -> bool {
    land.level(p.x.floor() as i32, p.y.floor() as i32) > WATER_LEVEL
}

/// Whether those on land get at a kind of animal here: at salmon, only while they run, up a river.
pub(crate) fn in_reach(land: &Land, kind: Kind, p: Vec2, time: f64) -> bool {
    kind != Kind::Salmon || run_at(time) && is_up(land, p)
}

/// How far a point is from a river.
fn away(stretch: &Stretch, p: Vec2) -> f32 {
    let (a, b) = (stretch.from, stretch.to);
    let along = ((p - a).dot(b - a) / (b - a).length_squared().max(0.01)).clamp(0.0, 1.0);
    p.distance(a.lerp(b, along))
}

/// Which river one is in, of all those that are wide enough.
fn river_at(all: &[Stretch], p: Vec2) -> Option<usize> {
    let wide = all.iter().enumerate().filter(|(_, s)| s.half >= WIDE);
    let nearest = wide.map(|(i, s)| (away(s, p) - s.half, i)).min_by(|a, b| a.0.total_cmp(&b.0));
    nearest.filter(|n| n.0 < BESIDE).map(|n| n.1)
}

/// Whether it's at a spawning ground, where it stays for a while.
fn at_grounds(land: &Land, p: Vec2) -> bool {
    let seed = land.seed;
    rivers::with_stretches(seed, lakes::basin(seed, p.x, p.y).id, |all| {
        let from = river_at(all, p).map(|i| all[i].from);
        from.is_some_and(|from| place_hash01(seed ^ 0x5A16, from.x.floor() as i32, from.y.floor() as i32) < GROUNDS)
    })
}

/// Where one goes next, up a river or back down, if it's in one, or else to the nearest mouth of one. `pick` is which way
/// it goes where rivers meet, 0 to 1.
fn way(land: &Land, p: Vec2, up: bool, pick: f32) -> Option<Vec2> {
    let seed = land.seed;
    rivers::with_stretches(seed, lakes::basin(seed, p.x, p.y).id, |all| {
        let wide = || all.iter().enumerate().filter(|(_, s)| s.half >= WIDE);
        let Some(i) = river_at(all, p) else {
            let in_lake = land.level(p.x.floor() as i32, p.y.floor() as i32) == WATER_LEVEL;
            let mouths = wide().filter(|(_, s)| s.down.is_none()).map(|(_, s)| s.to);
            let nearest = mouths.min_by(|a, b| a.distance(p).total_cmp(&b.distance(p)));
            return nearest.filter(|m| up && in_lake && m.distance(p) < COMES_FROM);
        };
        let here = &all[i];
        if !up {
            return match here.down {
                Some(down) if here.to.distance(p) < THERE => Some(all[down].to),
                None if here.to.distance(p) < THERE => None,
                _ => Some(here.to),
            };
        }
        if here.from.distance(p) >= THERE {
            return Some(here.from);
        }
        let ups: Vec<&Stretch> = wide().map(|(_, s)| s).filter(|s| s.down == Some(i)).collect();
        // More go where there's more water.
        let mut left = pick * ups.iter().map(|s| s.half * s.half).sum::<f32>();
        let picked = ups.iter().find(|s| {
            left -= s.half * s.half;
            left <= 0.0
        });
        picked.map(|s| s.from)
    })
}

/// Whether one is in a river, that it has to get back down from once the run is over.
pub(crate) fn in_river(land: &Land, p: Vec2) -> bool {
    is_up(land, p) && way(land, p, false, 0.0).is_some()
}

/// Where one that's far from the player gets in a step.
pub(crate) fn swim_far(land: &Land, from: Vec2, time: f64, random: &mut Random) -> Vec2 {
    let up = run_at(time);
    let goes_on = || if at_grounds(land, from) { GOES_ON_FROM_GROUNDS } else { GOES_ON };
    if up && random.next() >= goes_on() {
        return from;
    }
    let (mut at, mut left) = (from, FAR);
    while left > 0.0
        && let Some(to) = way(land, at, up, random.next())
    {
        let next = at + (to - at).clamp_length_max(4.0);
        // Something may be in the way.
        if !land.is_wet(next.x.floor() as i32, next.y.floor() as i32) || next.distance(at) < 0.01 {
            break;
        }
        left -= next.distance(at);
        at = next;
    }
    at
}

/// Rivers that some swim up: both ends of each part, the lower one last.
fn parts(land: &Land, places: impl Iterator<Item = Vec2>) -> Vec<(Vec2, Vec2)> {
    let seed = land.seed;
    let ids: HashSet<_> = places.map(|p| lakes::basin(seed, p.x, p.y).id).collect();
    let mut ids: Vec<_> = ids.into_iter().collect();
    ids.sort_unstable();
    let wide = |all: &[Stretch]| -> Vec<_> { all.iter().filter(|s| s.half >= WIDE).map(|s| (s.from, s.to)).collect() };
    ids.into_iter().flat_map(|id| rivers::with_stretches(seed, id, wide)).collect()
}

/// Where in the rivers there are some already, on land that's new. `places` are some points of it.
pub(crate) fn already_in(
    land: &Land,
    places: impl Iterator<Item = Vec2>,
    is_new: impl Fn(Flat) -> bool,
    random: &mut Random,
) -> Vec<Flat> {
    let mut found = Vec::new();
    for (from, to) in parts(land, places) {
        for _ in 0..(from.distance(to) / APART + random.next()) as usize {
            let at = Flat::from(from.lerp(to, random.next()));
            found.extend(Some(at).filter(|&at| is_new(at)));
        }
    }
    found
}

/// Where some come up rivers from land that isn't known, in a step.
pub(crate) fn coming_up(
    land: &Land,
    places: impl Iterator<Item = Vec2>,
    is_known: impl Fn(Flat) -> bool,
    random: &mut Random,
) -> Vec<Flat> {
    let mut found = Vec::new();
    for (from, _) in parts(land, places)
        .into_iter()
        .map(|(from, to)| (Flat::from(from), Flat::from(to)))
        .filter(|&(from, to)| is_known(from) && !is_known(to))
    {
        // As many as swim on by there.
        let count = FAR * GOES_ON / APART + random.next();
        found.extend((0..count as usize).map(|_| from));
    }
    found
}

impl World {
    /// How fast one has to leap forward and up, to get up a fall ahead, or down it.
    fn leap_at_fall(&self, from: Point, to: Flat) -> Option<Vec2> {
        let cell = from.floor().as_ivec3();
        let top = self.water_top(cell.x, cell.z);
        let way = (to - from.xz()).normalize_or_zero();
        let open = |p: IVec3| self.at(p).is_some_and(|b| !b.is_solid() && !b.is_wet());
        for far in 1..=AHEAD {
            let p = (from + Vec3::new(way.x, 0.0, way.y) * far as f32).floor().as_ivec3();
            let there = self.water_top(p.x, p.z);
            if !self.at(p.with_y(there)).is_some_and(Block::is_water) {
                return None;
            }
            if there == top {
                continue;
            }
            let higher = there.max(top);
            let room = [cell, p].iter().all(|c| (1..=2).all(|y| open(c.with_y(higher + y))));
            if !room || !(-LEAPS_DOWN..=LEAPS_UP).contains(&(there - top)) {
                return None;
            }
            let height = (higher + 1) as f32 + OVER - from.y;
            return Some(Vec2::new(FORWARD, (2.0 * GRAVITY * height.max(0.5)).sqrt()));
        }
        None
    }
}

impl Sim {
    /// Where a salmon near the player goes, if it runs, or is on its way back.
    pub(crate) fn salmon_way(&self, fish: &Animal) -> Option<Vec2> {
        if fish.kind != Kind::Salmon || fish.is_young() {
            return None;
        }
        let (land, p) = (&self.world.land, fish.pos.xz());
        if !run_at(self.time) {
            return in_river(land, p.raw()).then(|| way(land, p.raw(), false, 0.0)).flatten();
        }
        // Each rests now and then.
        let spell = (self.time / SPELL) as i32;
        let swims = hash01(0x5A15, spell, (fish.habit * 65536.0) as i32);
        let swims = swims < SWIMS && (swims < GOES_ON_FROM_GROUNDS || !at_grounds(land, p.raw()));
        swims.then(|| way(land, p.raw(), true, fish.habit)).flatten()
    }

    /// Let one that's on its way leap, if there's a fall ahead. Returns whether it does.
    pub(crate) fn leap_fall(&self, fish: &mut Animal, to: Flat) -> bool {
        let Some(speed) = self.world.leap_at_fall(fish.pos, to) else { return false };
        let way = to - fish.pos.xz();
        fish.heading = way.x.atan2(-way.y);
        (fish.leap, fish.airborne, fish.leap_speed) = (Some(0.0), 0.0, Some(speed));
        fish.velocity = Vec3::new(0.0, speed.y, 0.0);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::climate::{AUTUMN, WINTER};
    use crate::ecology::Ecology;
    use crate::players::Crowd;
    use crate::{Input, generate};

    /// The mouth of a river that's wide enough.
    fn mouth(seed: u32) -> (i32, i32) {
        rivers::places(seed, 0, 0).mouths.into_iter().find(|m| m.1 >= 16).expect("there's a river").0
    }

    #[test]
    fn they_run_up_rivers_just_before_winter_and_come_back() {
        // In these there's a big river. In small ones, how many there are depends on luck.
        let check = |seed: u32| {
            let (x, z) = mouth(seed);
            let mut e = Ecology::new(seed);
            let mut in_rivers = |time: f64| {
                e.advance(&Vec2::new(x as f32, z as f32).into(), time, &Crowd::default());
                let is_up = |p: Vec2| generate::level(seed, p.x.floor() as i32, p.y.floor() as i32) > WATER_LEVEL;
                let salmon = e.roamers.iter().filter(|r| r.kind == Kind::Salmon);
                let up: Vec<_> = salmon.map(|r| r.pos).filter(|&p| is_up(p.raw())).collect();
                // Those where there are the most.
                let near = |p: &Flat| up.iter().filter(|o| o.distance(*p) < 60.0).count();
                (up.len(), up.iter().map(near).max().unwrap_or(0))
            };
            assert_eq!(in_rivers(0.0).0, 0);
            assert_eq!(in_rivers(AUTUMN).0, 0);
            let mut ran = 0;
            for day in [7.2, 8.0, 8.6] {
                let (all, most) = in_rivers(day * DAY);
                assert!(all >= 20 && most >= 6, "seed {seed}, day {day}: {all} {most}");
                ran = ran.max(all);
            }
            let (left, _) = in_rivers(WINTER + DAY);
            assert!(left * 10 < ran, "seed {seed}: {left} of {ran}");
        };
        std::thread::scope(|scope| {
            for seed in [1, 7] {
                scope.spawn(move || check(seed));
            }
        });
    }

    /// Where the river from that mouth, or one by it, gets higher than the lake.
    fn first_fall(seed: u32) -> (i32, i32) {
        let (x, z) = mouth(seed);
        let mouth = Vec2::new(x as f32, z as f32);
        let all = rivers::stretches(seed, lakes::basin(seed, mouth.x, mouth.y).id);
        let rises = all.iter().filter(|s| s.half >= WIDE && s.level > WATER_LEVEL);
        let low = rises.filter_map(|s| s.down).map(|i| &all[i]).filter(|s| s.level == WATER_LEVEL);
        let nearest = low.map(|s| s.from).min_by(|a, b| a.distance(mouth).total_cmp(&b.distance(mouth)));
        let p = nearest.expect("it rises").floor().as_ivec2();
        (p.x, p.y)
    }

    #[test]
    fn they_leap_up_falls() {
        let (x, z) = first_fall(1);
        let mut sim = Sim::new(1, 4);
        sim.world.waits = true;
        (sim.animals.spawning, sim.collapses) = (false, false);
        sim.time = (RUN.0 + 1.1) * DAY;
        // Out of their way.
        let player = sim.world.prepare(x, z) + Vec3::Y * 40.0;
        let wait = |sim: &mut Sim| {
            (sim.player.pos, sim.player.velocity) = (player, Vec3::ZERO);
            (sim.vitals.food, sim.vitals.warmth) = (100.0, 100.0);
            sim.tick(&Input::default());
        };
        wait(&mut sim);
        while !sim.world.is_settled() {
            wait(&mut sim);
        }
        let around = (-12..=12).flat_map(|dx| (-12..=12).map(move |dz| IVec3::new(x + dx, WATER_LEVEL - 1, z + dz)));
        let wet: Vec<_> = around.filter(|&p| sim.world.at(p).is_some_and(Block::is_water)).collect();
        for p in wet.iter().step_by(wet.len().div_ceil(12)) {
            sim.animals.all.push(Animal::at(Kind::Salmon, p.as_vec3() + Vec3::new(0.5, 0.2, 0.5)));
        }
        let mut climbed = 0;
        // Most stay at spawning grounds for a while, so it may take minutes.
        for _ in 0..5 * 60 * 60 {
            wait(&mut sim);
            let swims = sim.animals.all.iter().filter(|a| a.leap.is_none());
            climbed = climbed.max(swims.filter(|a| a.pos.y > (WATER_LEVEL + 2) as f32).count());
            assert!(sim.animals.all.iter().all(|a| !a.is_dead()));
            if climbed >= 2 {
                break;
            }
        }
        assert!(climbed >= 2, "{climbed}");
    }

    fn try_out(n: usize) -> String {
        let (x, z) = first_fall(1);
        let mut sim = Sim::new(1, 4);
        sim.world.waits = true;
        (sim.animals.spawning, sim.collapses) = (false, false);
        sim.time = (RUN.0 + 1.1) * DAY + n as f64 * 0.37;
        // Out of their way.
        let player = sim.world.prepare(x, z) + Vec3::Y * 40.0;
        let wait = |sim: &mut Sim| {
            (sim.player.pos, sim.player.velocity) = (player, Vec3::ZERO);
            (sim.vitals.food, sim.vitals.warmth) = (100.0, 100.0);
            sim.tick(&Input::default());
        };
        wait(&mut sim);
        while !sim.world.is_settled() {
            wait(&mut sim);
        }
        let around = (-12..=12).flat_map(|dx| (-12..=12).map(move |dz| IVec3::new(x + dx, WATER_LEVEL - 1, z + dz)));
        let wet: Vec<_> = around.filter(|&p| sim.world.at(p).is_some_and(Block::is_water)).collect();
        for p in wet.iter().step_by(wet.len().div_ceil(12)) {
            sim.animals.all.push(Animal::at(Kind::Salmon, p.as_vec3() + Vec3::new(0.5, 0.2, 0.5)));
        }
        let mut climbed = 0;
        let mut most = Vec::new();
        // Most stay at spawning grounds for a while, so it may take minutes.
        let mut told = String::new();
        for step in 0..150 * 60 {
            wait(&mut sim);
            if step < 5 || step % 120 == 0 {
                for i in [0, 4, 10] {
                    let a = &sim.animals.all[i];
                    let at = a.pos - Point::from(Vec3::new(x as f32, 0.0, z as f32));
                    let p = a.pos.xz().raw();
                    let land = &sim.world.land;
                    let all = rivers::stretches(land.seed, lakes::basin(land.seed, p.x, p.y).id);
                    let river = river_at(&all, p);
                    let from = river.map(|i| Flat::from(all[i].from) - Flat::from(Vec2::new(x as f32, z as f32)));
                    let way = sim.salmon_way(a).map(|w| Flat::from(w) - Flat::from(Vec2::new(x as f32, z as f32)));
                    let current = sim.world.current(a.middle());
                    let c = a.pos.floor().as_ivec3();
                    told += &format!(
                        "\nDIAG s{step} f{i} {at:.3} v{:.3} h{:.4} head{:.3} turn{:.3} cur{current:.3} way{way:.1?} r{river:?} {from:.3?} g{} up{} top{} fill{:.2} fear{:.1} rnd{:?}",
                        a.velocity,
                        a.habit,
                        a.heading,
                        a.until_turn,
                        at_grounds(land, p),
                        is_up(land, p),
                        sim.world.water_top(c.x, c.z),
                        sim.world.fill(c),
                        a.fear,
                        sim.animals.random
                    );
                }
            }
            let swims = sim.animals.all.iter().filter(|a| a.leap.is_none());
            climbed = climbed.max(swims.filter(|a| a.pos.y > (WATER_LEVEL + 2) as f32).count());
            assert!(sim.animals.all.iter().all(|a| !a.is_dead()));
            if most.len() < climbed {
                most.push(sim.time);
            }
        }
        let (o, all) = (Vec3::new(x as f32, 0.0, z as f32), &sim.animals.all);
        let at: Vec<_> = all.iter().map(|a| (a.pos - Point::from(o)).round().to_array()).collect();
        let first = most.iter().map(|t| (t - (RUN.0 + 1.1) * DAY).round()).collect::<Vec<_>>();
        format!("DIAG {n} at {x} {z}: {climbed} {first:?} {} fish {at:?}{told}", wet.len())
    }

    #[test]
    fn diag_falls() {
        let all: Vec<_> = std::thread::scope(|s| {
            let all: Vec<_> = (0..2).map(|n| s.spawn(move || try_out(n))).collect();
            all.into_iter().map(|t| t.join().unwrap_or_default()).collect()
        });
        panic!("{}", all.join("\n"));
    }
}
