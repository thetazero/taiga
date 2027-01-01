//! Fish, which live in water that's deep enough not to freeze to the bottom: perch, which swim in schools, and in lakes,
//! pike, which hunt them, and in the big ones, salmon, which leap out of the water.

use crate::animals::{Animal, GoesOn, Kind, is_clear};
use crate::body::{cells_between, columns_between};
use crate::death::Hazard;
use crate::heading::{self, ahead};
use crate::noise::Random;
use crate::paths::Aim;
use crate::players::PlayerId;
use crate::senses::{Creature, Who};
use crate::sound::Noise;
use crate::{Block, Flat, Land, Point, Setting, Sound, TICK, Turn, World, eases};
use glam::{IVec3, Vec3};
use taiga_chunks::lookup::Lookup;
pub(crate) use taiga_chunks::terrain::DEPTH;

/// How near another is for them to keep together, in blocks, and how near is near enough.
const SCHOOL: f32 = 14.0;
const CLOSE: f32 = 2.0;
/// Seconds until it swims somewhere else: the least and the most.
const TURNS: (f32, f32) = (2.0, 6.0);
/// How far over the ground one that's asleep is, in blocks.
const RESTS: f32 = 0.15;
/// How high in the topmost block of water they get.
const SURFACE: f32 = 0.35;
/// How far under the surface its back stays, in blocks, where there's room.
const UNDER: f32 = 0.05;
/// In water that's less deep than this, it looks for deeper water, how much deeper that has to be, and how far off it
/// finds it, in blocks.
const SHALLOW: f32 = 1.0;
const DEEPER: f32 = 0.2;
const FINDS_DEEPER: i32 = 5;
/// How fast it wriggles to water over land, in blocks per second.
const WRIGGLES: f32 = 1.0;
/// How fast it gets back under the surface, in blocks per second.
const SINKS: f32 = 0.5;
/// How strong a current it holds out against, of how fast it cruises.
const HOLDS: f32 = 2.0;
/// Seconds that a noise scares it for.
const STARTLED: f32 = 3.0;
/// Seconds that it lives out of water.
const GASPS: f32 = 15.0;
/// Seconds between leaps of a salmon: the least and the most.
pub(crate) const LEAPS: (f32, f32) = (20.0, 80.0);
/// How fast it leaps, forward and up, in blocks per second.
const LEAP: (f32, f32) = (3.0, 8.5);
/// From how deep it leaps, how much room over the water that takes, and how far it gets at most, in blocks.
const LEAPS_FROM: i32 = 3;
const LEAPS_UP: i32 = 3;
const LEAPS_FAR: i32 = 5;
/// After this many seconds without getting out of the water, it gives up.
const LEAP_FAILS: f32 = 1.5;

impl Kind {
    pub fn swims(self) -> bool {
        matches!(self, Kind::Perch | Kind::Pike | Kind::Salmon)
    }

    /// How fast a fish swims that isn't after or away from something, in blocks per second.
    fn cruises(self) -> f32 {
        match self {
            Kind::Pike => 0.7,
            Kind::Salmon => 1.4,
            _ => 0.9,
        }
    }
}

/// Whether fish can live in a column.
pub(crate) fn is_deep(land: &Land, x: i32, z: i32) -> bool {
    land.ground(x, z) <= land.level(x, z) - DEPTH
}

/// What a fish does in the water, unless it leaps.
enum FishDoes {
    /// Which way it goes for it.
    TakesBait(Vec3),
    /// Where it's too shallow.
    GoesDeeper(Vec3),
    Sleeps,
    /// Which one, and where it is.
    Hunts(u32, Point),
    SwimsOn,
}

/// The water around the middle of a fish.
struct Water {
    middle: Point,
    /// The top of all the water there, and whether nothing is between that and the fish.
    level: i32,
    is_open: bool,
    /// How deep and how high the fish may swim.
    lowest: f32,
    highest: f32,
    shallow: bool,
}

impl World {
    /// For a fish this tall.
    fn water_around(&self, middle: Point, tall: f32) -> Water {
        let cell = middle.floor().as_ivec3();
        let wet = |y: &i32| self.at(cell.with_y(*y)).is_some_and(Block::is_water);
        let level = self.surface_in(cell.x, cell.z).y;
        let bottom = (0..cell.y).rev().take_while(wet).last().unwrap_or(cell.y) as f32;
        let top = (cell.y + 1..=level).take_while(wet).last().unwrap_or(cell.y);
        let fill = self.fill(cell.with_y(top));
        let room = if top == level { SURFACE } else { 0.5 }.min(fill - tall - UNDER);
        let highest = (top as f32 + room).max(bottom + 0.01);
        Water {
            middle,
            level,
            is_open: top == level,
            lowest: (bottom + RESTS).min(highest),
            highest,
            // As when the water falls.
            shallow: top as f32 + fill - bottom < SHALLOW,
        }
    }

    /// Whether there's water in all cells from the lowest to the highest.
    fn is_all_wet(&self, (lo, hi): (IVec3, IVec3)) -> bool {
        let blocks = Lookup::new(&self.chunks);
        cells_between(lo, hi).all(|p| blocks.at(p).is_some_and(Block::is_water))
    }

    /// Whether nothing firm is in any of those cells.
    fn is_all_open(&self, (lo, hi): (IVec3, IVec3)) -> bool {
        cells_between(lo, hi).all(|p| self.at(p).is_some() && !self.is_firm(p))
    }

    /// Whether what's in those cells can be partly or all out of the water, as where that drops: it falls into water that's
    /// at least so deep.
    fn is_open_over_water(&self, (lo, hi): (IVec3, IVec3), deep: f32) -> bool {
        let is_deep = |(x, z)| self.depth_from(IVec3::new(x, hi.y, z)) >= deep;
        self.is_all_open((lo, hi)) && columns_between(lo, hi).all(is_deep)
    }

    /// Whether a salmon can leap out of the water this way, and back into it.
    fn can_leap(&self, from: Point, heading: f32) -> bool {
        (0..=LEAPS_FAR).all(|far| {
            let p = (from + ahead(heading) * far as f32).floor().as_ivec3();
            let surface = p.with_y(self.water_top(p.x, p.z));
            let over = |up: i32| self.at(surface + IVec3::Y * up) == Some(Block::Air);
            self.at(surface).is_some_and(Block::is_water) && (1..=LEAPS_UP).all(over)
        })
    }

    fn is_wet(&self, pos: Point) -> bool {
        self.at(pos.floor().as_ivec3()).is_some_and(Block::is_water)
    }

    /// How deep the water is at a cell and under it, also if it has to fall there.
    fn depth_from(&self, p: IVec3) -> f32 {
        let cells = (0..=p.y).rev().map(|y| p.with_y(y));
        let open = cells.map_while(|p| self.at(p).filter(|_| !self.is_firm(p)).map(|b| (p, b)));
        open.filter(|(_, b)| b.is_water()).map(|(p, _)| self.fill(p)).sum()
    }

    /// Which way there's deeper water near a cell, if there is.
    fn way_deeper(&self, from: IVec3) -> Option<Vec3> {
        let here = self.depth_from(from);
        let ways = (-1..=1).flat_map(|x| (-1..=1).map(move |z| IVec3::new(x, 0, z))).filter(|way| *way != IVec3::ZERO);
        let found = ways.flat_map(|way| {
            let along = (1..=FINDS_DEEPER).map(move |far| (far, from + way * far));
            let open = along.take_while(|(_, p)| self.at(*p).is_some() && !self.is_firm(*p));
            // The nearer the better.
            open.filter_map(move |(far, p)| {
                let depth = self.depth_from(p);
                (depth > here + DEEPER).then(|| (depth.min(SHALLOW) - 0.1 * far as f32, way))
            })
        });
        found.max_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, way)| way.as_vec3().normalize())
    }

    /// Somewhere for a fish to be, in a column.
    pub(crate) fn place_to_swim(&self, at: Flat, random: &mut Random) -> Option<Point> {
        let (x, z) = (at.x.floor() as i32, at.z.floor() as i32);
        let level = self.water_top(x, z);
        let wet = |y: &i32| self.block(x, *y, z).is_some_and(Block::is_water);
        // Under the ice.
        let bottom = (0..=level).rev().skip_while(|y| !wet(y)).take_while(wet).last()?;
        let y = bottom + (random.next() * (level - bottom) as f32) as i32;
        let pos = Vec3::new(x as f32 + 0.5, y as f32 + 0.3, z as f32 + 0.5);
        (bottom < level && self.is_wet(pos.into())).then_some(pos.into())
    }
}

impl Animal {
    /// Whether it's all in water there, also if that's around what isn't solid, as ladders that go on down.
    fn has_room_in_water(&self, world: &World, pos: Point) -> bool {
        let (lo, hi) = crate::body::Body { pos, ..self.body() }.cells();
        cells_between(lo, hi).all(|p| world.has_water(p) && !world.at(p).is_some_and(Block::is_solid))
    }

    /// Whether it can be partly or all out of the water where it is.
    fn can_go_over(&self, world: &World) -> bool {
        world.is_open_over_water(self.body().cells(), self.size().1 / 2.0)
    }

    /// Swim for a tick. Returns whether something was in its way sideways.
    pub(crate) fn swim(&mut self, world: &World, wanted: Vec3) -> bool {
        self.goes_on = Some(GoesOn::Swims(wanted));
        self.hold_still();
        self.since_hit += TICK;
        // Also after a leap, or a fall.
        self.airborne = 0.0;
        // How big it is takes a while to work out, so that's done once.
        let mut body = self.body();
        let to_middle = Vec3::Y * self.size().1 / 2.0;
        // It swims against the current, unless that's too strong.
        let current = world.current(self.pos + to_middle);
        let strength = wanted.length().max(self.kind.cruises() * HOLDS);
        let through = (wanted - current).clamp_length_max(strength);
        self.entity.velocity += (current + through - self.entity.velocity) * eases(4.0);
        self.walked += (self.velocity - current).length() * TICK;
        let mut blocked = false;
        let mut cells = body.cells();
        let mut is_wet = world.is_all_wet(cells);
        // If it's partly in something, like ice that just formed, it gets out of that.
        let stuck = !is_wet && !world.is_all_open(cells);
        for axis in [1, 0, 2] {
            body.pos = self.pos;
            body.pos.go(axis, self.velocity[axis] * TICK);
            let middle = body.pos + to_middle;
            let sinks = axis == 1 && self.velocity.y < 0.0;
            let covered = sinks || world.is_in_water(middle);
            // In most ticks, it stays in the same cells.
            let to = body.cells();
            let gets_wet = if to == cells { is_wet } else { world.is_all_wet(to) };
            let swims = covered && (gets_wet || (stuck && world.is_wet(middle)));
            // Or a current would hold it against the edge.
            if swims || ((axis != 1 || sinks) && world.is_open_over_water(to, to_middle.y)) {
                (self.pos, cells, is_wet) = (body.pos, to, gets_wet);
            } else {
                self.velocity[axis] = 0.0;
                blocked |= axis != 1;
            }
        }
        if through.with_y(0.0).length() > 0.1 {
            self.turn_to(through);
        }
        blocked
    }

    /// Go on leaping, for a tick. Returns whether it got out of the water or back in.
    fn leap(&mut self, world: &World, time: f32) -> bool {
        self.hold_still();
        self.since_hit += TICK;
        let was_wet = world.is_wet(self.middle());
        if was_wet {
            let wanted = ahead(self.heading) * LEAP.0 + Vec3::Y * LEAP.1;
            self.entity.velocity += (wanted - self.entity.velocity) * eases(12.0);
        } else {
            self.airborne += TICK;
            self.fall(TICK, 50.0);
        }
        let mut blocked = false;
        for axis in [1, 0, 2] {
            let moving = self.velocity[axis] * TICK;
            let free = self.body().free_distance(&world.chunks, axis, moving);
            self.pos.go(axis, free);
            if free != moving {
                self.velocity[axis] = 0.0;
                // It may just slide down something.
                blocked |= was_wet || axis == 1 && moving < 0.0;
            }
        }
        self.walked += self.pos.distance(self.previous_pos);
        self.turn_to(ahead(self.heading));
        let wet = world.is_wet(self.middle());
        let done = blocked || wet && (!was_wet || time > LEAP_FAILS);
        self.leap = Some(time + TICK).filter(|_| !done);
        wet != was_wet
    }
}

/// Whether other fish have to look out for this one. There are few, so that each fish needn't look at all the others.
pub(crate) fn hunts_fish(animal: &Animal) -> bool {
    let hunts = || Kind::ALL.into_iter().any(|k| k.swims() && k.is_hunted_by(animal.kind));
    animal.kind.swims() && !animal.asleep && !animal.is_young() && hunts()
}

impl Turn<'_> {
    /// `others` is what fish there are, `hunters` is those of them that `hunts_fish`, and `prey` is what pike hunt. Returns
    /// which of those it bit, if it did.
    pub(crate) fn tick_fish(
        &mut self,
        fish: &mut Animal,
        players: &[Creature],
        others: &[Creature],
        hunters: &[Creature],
        prey: &[Creature],
    ) -> Option<u32> {
        let world = &self.world;
        let middle = fish.pos + Vec3::Y * fish.size().1 / 2.0;
        let Some(block) = world.at(middle.floor().as_ivec3()) else {
            // Where it isn't loaded yet, it waits.
            fish.hold_still();
            return None;
        };
        if let Some(time) = fish.leap {
            if fish.leap(world, time) {
                self.make_noise(Some(fish.who()), Sound::Leap, fish.pos);
            }
            return None;
        }
        let cell = middle.floor().as_ivec3();
        // There's no room to swim around a block, like over a slab, even with water there.
        if !block.is_water() || !world.is_in_water(middle) {
            // Under the ice that formed around it, if there's water.
            let under = fish.pos.with_y(middle.y.floor() - fish.size().1 - 0.05);
            // That may be more than a block thick.
            let is_ice = |y: &i32| *y == 0 || world.ice_in(cell - IVec3::Y * *y).is_some();
            let mut cells = (0..crate::heat::DEEPEST).take_while(is_ice).map(|y| under + Vec3::NEG_Y * y as f32);
            let under = cells.find(|&pos| fish.has_room_in_water(world, pos));
            if let Some(under) = under.filter(|_| world.is_firm(cell)) {
                fish.pos = under;
                fish.previous_pos = under;
            } else {
                fish.asleep = false;
                // Its middle is just over the surface, as where that drops. It would float there like those on land.
                if !world.is_in_water(middle) && world.is_in_water(fish.pos) && fish.can_go_over(world) {
                    // It can't sink on the bed of what's hardly deep enough, nor with a side over an edge.
                    let is_shallow = world.depth_from(cell) < SHALLOW;
                    let deeper = if is_shallow { world.way_deeper(cell) } else { None };
                    let to_middle = (cell.as_vec3() + 0.5 - middle).with_y(0.0).clamp_length_max(1.0);
                    let way = deeper.unwrap_or(to_middle);
                    fish.swim(world, way * WRIGGLES + Vec3::NEG_Y * SINKS);
                    return None;
                }
                let way = if world.depth_from(cell) < fish.size().1 / 2.0 {
                    let gasps = fish.life.health(fish.kind) * fish.since_it_decided() / GASPS;
                    self.drain(Hazard::Air, fish, gasps);
                    self.world.way_deeper(cell).unwrap_or(Vec3::ZERO)
                } else {
                    // There's water right under it, so it's falling in, or hangs on an edge.
                    (cell.as_vec3() + 0.5 - middle).with_y(0.0).clamp_length_max(1.0)
                };
                fish.step(&self.world, way * WRIGGLES, false);
                return None;
            }
        }
        let beside = |p: &Creature| p.pos.with_y(middle.y.clamp(p.pos.y, p.pos.y + 1.8));
        let players = players.iter().map(|p| Creature { pos: beside(p), ..*p });
        let hunts_it = |c: &Creature| c.kind.is_some_and(|k| fish.kind.is_hunted_by(k));
        let hunters = hunters.iter().filter(|h| hunts_it(h)).copied();
        let far = |c: &Creature| c.pos.distance(fish.pos);
        let noticed = players.chain(hunters).filter(|c| fish.fears(c));
        if let Some(threat) = noticed.min_by(|a, b| far(a).total_cmp(&far(b))) {
            fish.fear = fish.fear.max(1.5);
            fish.flees_from = threat.pos;
        }
        fish.fear -= fish.since_it_decided();
        let scared = fish.fear > 0.0;
        let hunts = !fish.is_young() && fish.would_hunt(self.time);
        fish.asleep = !scared && !hunts && fish.is_tired(self.hour());

        // Until the bait is gone, or it's scared.
        let holds = |id: &PlayerId| {
            self.entities.me.someone(*id).and_then(|p| p.line).is_some_and(|line| line.bitten.is_some())
        };
        fish.bites = fish.bites.filter(|id| !scared && holds(id));
        let mut lines: Vec<_> = self.entities.me.everyone().filter(|p| p.line.is_some()).map(|p| p.id).collect();
        lines.retain(|id| !scared && !fish.asleep && fish.bites.is_none_or(|by| by == *id));
        let wanted = lines.into_iter().find_map(|id| self.as_player(id, |sim| sim.tempt(fish, middle)).flatten());
        let water = self.world.water_around(middle, fish.size().1);
        let does = self.fish_does(fish, &water, wanted, (scared, hunts), prey);
        let world = &self.world;
        let from = fish.pos.y;
        let up_to = |y: f32, most: f32| Vec3::Y * (y - from).clamp(-most, most);
        match does {
            FishDoes::TakesBait(wanted) => {
                fish.swim(world, wanted);
                // Once it's done, it goes on the way it came.
                fish.heading = fish.yaw;
            }
            FishDoes::GoesDeeper(way) => {
                fish.heading = heading::yaw(way);
                fish.until_turn = 0.5;
                let wanted = way * fish.kind.cruises() + up_to(water.highest, 0.5);
                fish.swim(world, wanted);
            }
            FishDoes::Sleeps => {
                let wanted = up_to(water.lowest, 0.4);
                fish.swim(world, wanted);
            }
            FishDoes::Hunts(i, at) => {
                let gets_it = self.is_in_reach(fish, Who::Animal(i));
                let around = fish.next_to(Aim::Prey).filter(|_| !is_clear(world, middle, at));
                let to = around.map_or(at, |p| Point::from(p.as_vec3() + 0.5)) - middle;
                fish.heading = heading::yaw(to);
                fish.swim(world, to.normalize_or_zero() * fish.speed());
                return gets_it.then_some(i);
            }
            FishDoes::SwimsOn => self.swim_on(fish, &water, scared, others),
        }
        None
    }
}

impl Setting {
    /// Have a fish hear what was loud just now, which is only there for a tick.
    pub(crate) fn startle(&self, fish: &mut Animal) {
        let (middle, hears) = (fish.middle(), fish.hears());
        let scares = |n: &&Noise| n.at.distance(middle) < n.sound.scares_fish() * hears;
        if let Some(noise) = self.heard_by(fish.who()).find(scares).copied() {
            // What it already flees from is worse.
            if fish.fear <= 0.0 {
                fish.flees_from = noise.at;
            }
            fish.fear = fish.fear.max(STARTLED);
        }
    }
}

impl Turn<'_> {
    /// What matters the most to a fish now. `bait` is how it would go for some.
    fn fish_does(
        &self,
        fish: &mut Animal,
        water: &Water,
        bait: Option<Vec3>,
        (scared, hunts): (bool, bool),
        prey: &[Creature],
    ) -> FishDoes {
        if let Some(wanted) = bait {
            return FishDoes::TakesBait(wanted);
        }
        if water.shallow
            && !scared
            && let Some(way) = self.world.way_deeper(water.middle.floor().as_ivec3())
        {
            return FishDoes::GoesDeeper(way);
        }
        if fish.asleep {
            return FishDoes::Sleeps;
        }
        if hunts && !scared {
            // Not those in other water, or on land.
            let reach = fish.notices_most();
            let near = |p: &Creature| p.seen_at.distance(water.middle) < reach && self.world.is_wet(p.seen_at);
            let prey: Vec<_> = prey.iter().copied().filter(near).collect();
            if let Some((i, at)) = self.prey_in_reach(fish, &prey) {
                return FishDoes::Hunts(i, at);
            }
        }
        FishDoes::SwimsOn
    }
}

impl Setting {
    /// With others of its kind, or away from what it fears. Salmon leap.
    fn swim_on(&mut self, fish: &mut Animal, water: &Water, scared: bool, others: &[Creature]) {
        let Water { middle, lowest, highest, .. } = *water;
        let world = &self.world;
        if fish.kind == Kind::Salmon {
            fish.until_leap -= fish.since_it_decided();
            if fish.until_leap <= 0.0 && water.is_open && water.level - middle.y.floor() as i32 <= LEAPS_FROM {
                // If it can't here, it tries again soon.
                fish.until_leap = 1.0;
                if world.can_leap(fish.pos, fish.heading) {
                    fish.until_leap = self.animals.random.between(LEAPS.0, LEAPS.1);
                    (fish.leap, fish.airborne) = (Some(0.0), 0.0);
                }
            }
        }
        fish.until_turn -= fish.since_it_decided();
        let random = &mut self.animals.random;
        if scared && fish.until_turn <= 0.0 {
            let away = middle - fish.flees_from;
            fish.heading = heading::yaw(away) + random.between(-0.4, 0.4);
            fish.until_turn = 0.3;
        } else if fish.until_turn <= 0.0
            && let Some(to) = fish.strayed_from()
        {
            let to = to - fish.pos;
            fish.heading = heading::yaw(to) + random.between(-0.4, 0.4);
            fish.until_turn = random.between(0.5, 1.5);
        } else if fish.until_turn <= 0.0 {
            let distance = |p: &Point| p.distance(fish.pos);
            let is_like_it = |c: &&Creature| c.kind == Some(fish.kind) && c.who != Who::Animal(fish.id);
            let school = others.iter().filter(|c| is_like_it(c) && fish.kind != Kind::Pike).map(|c| c.pos);
            let near = school.filter(|p| (CLOSE..SCHOOL).contains(&distance(p)));
            let nearest = near.min_by(|a, b| distance(a).total_cmp(&distance(b)));
            fish.heading = match nearest {
                Some(to) if fish.bound.is_none() && random.next() < 0.6 => {
                    let to = to - fish.pos;
                    heading::yaw(to) + random.between(-0.4, 0.4)
                }
                _ => fish.way_on(1.2, random),
            };
            fish.until_turn = random.between(TURNS.0, TURNS.1);
        }
        // Each changes how deep it swims, slowly.
        let depth = 0.5 + 0.5 * (self.time as f32 * 0.05 + fish.habit * 40.0).sin();
        let level = lowest + (highest - lowest) * depth;
        let speed = if scared { fish.speed() } else { fish.kind.cruises() };
        let wanted = ahead(fish.heading) * speed + Vec3::Y * (level - fish.pos.y).clamp(-0.5, 0.5) * speed.min(2.0);
        if fish.swim(world, wanted) {
            let turns = 4.0 * fish.since_it_decided();
            fish.heading += if fish.habit < 0.5 { turns } else { -turns };
            fish.until_turn = fish.until_turn.max(0.4);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made;

    #[test]
    fn a_fish_that_decides_less_often_is_afraid_for_as_long_and_swims_in_every_tick() {
        let mut sim = made::sim(1, 1);
        sim.animals.spawning = false;
        sim.world.prepare(0, 0);
        let middle = IVec3::Y * (made::GROUND + 20);
        for c in (-7..=7).flat_map(|x| (-3..=3).flat_map(move |y| (-7..=7).map(move |z| IVec3::new(x, y, z)))) {
            let is_edge = c.x.abs() == 7 || c.z.abs() == 7 || c.y == -3;
            sim.world.set(middle + c, if is_edge { Block::Stone } else { Block::Water });
        }
        let mut fish = Animal::at(Kind::Perch, middle.as_vec3() + 0.5);
        (fish.fear, fish.flees_from) = (2.0, middle.as_vec3().into());
        sim.entities.animals = vec![fish].into();
        let (mut decided, mut stood) = (0, 0);
        for _ in 0..60 {
            sim.ticks += 1;
            sim.tick_animals();
            let fish = &sim.entities.animals[0];
            decided += u32::from(fish.went_on() == 0);
            stood += u32::from(fish.pos == fish.previous_pos);
        }
        let left = sim.entities.animals[0].fear;
        assert!((left - 1.0).abs() < 2.5 * TICK, "it's afraid for {left} s more");
        assert!(decided <= 22 && stood < 10, "it decided {decided} times, and stood in {stood} ticks");
    }

    #[test]
    fn fish_only_look_out_for_grown_pike_that_are_awake() {
        let of = |kind| Animal::at(kind, Vec3::ZERO);
        assert!(Kind::ALL.into_iter().all(|kind| hunts_fish(&of(kind)) == (kind == Kind::Pike)));
        let (mut young, mut asleep) = (of(Kind::Pike), of(Kind::Pike));
        (young.life.age, asleep.asleep) = (0.0, true);
        assert!(!hunts_fish(&young) && !hunts_fish(&asleep));
    }

    #[test]
    fn fish_go_over_an_edge_only_into_deep_enough_water() {
        let mut world = made::world(1, 1);
        world.prepare(0, 0);
        let edge = IVec3::Y * (made::GROUND + 20);
        for (x, y, z) in (-3..3).flat_map(|x| (-3..=0).flat_map(move |y| (-2..=2).map(move |z| (x, y, z)))) {
            let block = match (x < 0, y) {
                (_, -3) => Block::Stone,
                (false, 0) => Block::Air,
                _ => Block::Water,
            };
            world.set(edge + IVec3::new(x, y, z), block);
        }
        let over = Point::from(edge.as_vec3() + Vec3::new(0.1, 0.2, 0.5));
        let fish = Animal::at(Kind::Perch, over);
        assert!(!world.is_all_wet(fish.body().cells()) && fish.can_go_over(&world));
        // Not onto land, nor into it.
        for (y, block) in [(-1, Block::Stone), (0, Block::Stone)] {
            let p = edge + IVec3::Y * y;
            let was = world.at(p).unwrap();
            world.set(p, block);
            assert!(!fish.can_go_over(&world), "{y}");
            world.set(p, was);
        }
    }

    #[test]
    fn a_salmon_is_in_the_air_only_until_its_back_in_the_water() {
        let mut world = made::world(1, 1);
        world.prepare(0, 0);
        let surface = IVec3::Y * (made::GROUND + 20);
        for (x, y, z) in (-2..8).flat_map(|x| (-4..=0).flat_map(move |y| (-2..=2).map(move |z| (x, y, z)))) {
            world.set(surface + IVec3::new(x, y, z), if y == -4 { Block::Stone } else { Block::Water });
        }
        let mut fish = Animal::at(Kind::Salmon, surface.as_vec3() + Vec3::new(0.5, -1.0, 0.5));
        fish.heading = heading::yaw(Vec3::X);
        fish.leap = Some(0.0);
        let mut flew = false;
        while let Some(time) = fish.leap {
            fish.leap(&world, time);
            flew |= fish.is_in_the_air() && !world.is_wet(fish.middle());
        }
        assert!(flew && world.is_wet(fish.middle()));
        fish.swim(&world, Vec3::ZERO);
        assert!(!fish.is_in_the_air());
    }

    #[test]
    fn a_fish_with_its_middle_over_the_surface_gets_back_under_it() {
        let mut sim = made::sim(1, 1);
        sim.animals.spawning = false;
        sim.world.prepare(0, 0);
        let surface = IVec3::Y * (made::GROUND + 20);
        for (x, y, z) in (-6..=6i32).flat_map(|x| (-4..=0).flat_map(move |y| (-6..=6i32).map(move |z| (x, y, z)))) {
            let is_edge = x.abs() == 6 || z.abs() == 6 || y == -4;
            sim.world.set(surface + IVec3::new(x, y, z), if is_edge { Block::Stone } else { Block::Water });
            if !is_edge && y == 0 {
                sim.world.set_fill(surface + IVec3::new(x, y, z), Some(5));
            }
        }
        let mut fish = Animal::at(Kind::Perch, surface.as_vec3() + 0.5);
        fish.pos.y = surface.y as f32 + 0.3125 - fish.size().1 / 2.0 + 0.02;
        assert!(!sim.world.is_in_water(fish.middle()));
        for _ in 0..60 {
            sim.turn().tick_fish(&mut fish, &[], &[], &[], &[]);
        }
        assert!(sim.world.is_in_water(fish.middle()), "{}", fish.pos);
    }

    #[test]
    fn a_pike_on_the_bed_of_water_that_barely_holds_it_gets_to_deeper_water() {
        let mut sim = made::sim(1, 1);
        sim.animals.spawning = false;
        sim.world.prepare(0, 0);
        let bed = IVec3::Y * (made::GROUND + 20);
        for (x, y, z) in (-6..=6i32).flat_map(|x| (-3..=0).flat_map(move |y| (-6..=6i32).map(move |z| (x, y, z)))) {
            let is_rock = x.abs() == 6 || z.abs() == 6 || y == -3 || x < 2 && y < 0;
            let p = bed + IVec3::new(x, y, z);
            sim.world.set(p, if is_rock { Block::Stone } else { Block::Water });
            if !is_rock && y == 0 {
                sim.world.set_fill(p, Some(4));
            }
        }
        let mut pike = Animal::at(Kind::Pike, bed.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
        assert!(pike.size().1 == 0.5 && !sim.world.is_in_water(pike.middle()));
        for _ in 0..240 {
            sim.turn().tick_fish(&mut pike, &[], &[], &[], &[]);
        }
        assert!(sim.world.is_in_water(pike.middle()), "{}", pike.pos);
    }

    #[test]
    fn fish_do_not_stay_in_the_water_around_a_slab() {
        let mut sim = made::sim(1, 1);
        sim.animals.spawning = false;
        sim.world.prepare(0, 0);
        let p = IVec3::Y * (made::GROUND + 20);
        (0..5).for_each(|x| sim.world.set_soaked(p + IVec3::X * x, Block::Slab, Some(14)));
        let fish = Animal::at(Kind::Perch, p.as_vec3() + Vec3::new(0.5, 0.5, 0.5));
        assert!(sim.world.is_in_water(fish.pos + Vec3::Y * fish.size().1 / 2.0));
        let health = fish.health;
        sim.entities.animals = vec![fish].into();
        for _ in 0..60 {
            sim.ticks += 1;
            sim.tick_animals();
        }
        assert!(sim.entities.animals.iter().all(|fish| fish.health < health));
    }

    #[test]
    fn fish_by_a_ladder_get_under_the_ice_around_it() {
        // Water below, or more ladder in it, or ice there too.
        for (below, thick) in [(Block::Water, 1), (Block::Ladder, 1), (Block::Ladder, 2)] {
            let mut sim = made::sim(1, 1);
            sim.animals.spawning = false;
            sim.world.prepare(0, 0);
            let p = IVec3::Y * (made::GROUND + 20);
            for (x, y, z) in (-3..=3).flat_map(|x| (-3..=0).flat_map(move |y| (-3..=3).map(move |z| (x, y, z)))) {
                sim.world.set(p + IVec3::new(x, y, z), Block::Water);
            }
            sim.world.set(p, Block::Ladder);
            sim.world.set(p - IVec3::Y, below);
            let mut fish = Animal::at(Kind::Perch, p.as_vec3() + Vec3::new(0.5, 0.3, 0.5));
            for (x, z) in (-3..=3).flat_map(|x| (-3..=3).map(move |z| (x, z))) {
                (0..thick).for_each(|y| sim.world.freeze(p + IVec3::new(x, -y, z), Block::ThickIce));
            }
            assert!(sim.world.ice_in(p).is_some());
            sim.turn().tick_fish(&mut fish, &[], &[], &[], &[]);
            assert!(
                fish.pos.y < (p.y + 1 - thick) as f32 && sim.world.has_water(fish.pos.floor().as_ivec3()),
                "{below:?}, {thick}: {}",
                fish.pos.y - p.y as f32
            );
        }
    }

    #[test]
    fn fish_with_their_back_in_the_ice_around_a_ladder_get_out_of_it() {
        let mut world = made::world(1, 1);
        world.prepare(0, 0);
        let p = IVec3::Y * (made::GROUND + 20);
        for (x, y, z) in (-3..=3).flat_map(|x| (-3..=0).flat_map(move |y| (-3..=3).map(move |z| (x, y, z)))) {
            world.set(p + IVec3::new(x, y, z), Block::Water);
        }
        world.set(p, Block::Ladder);
        let mut fish = Animal::at(Kind::Perch, p.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
        fish.pos.y -= fish.size().1 / 2.0 + 0.02;
        world.freeze(p, Block::Ice);
        let was = fish.pos.y;
        (0..60).for_each(|_| drop(fish.swim(&world, Vec3::NEG_Y * 0.5)));
        assert!(fish.pos.y < was - 0.2, "{} {was}", fish.pos.y);
    }

    #[test]
    fn fish_look_for_deeper_water_when_it_drains() {
        for left in [Block::Water, Block::Air] {
            let mut sim = made::sim(1, 1);
            sim.world.prepare(0, 0);
            // What's left in a bed of stone, with a pit at one end.
            let bed = IVec3::Y * (made::GROUND + 20);
            for (x, y, z) in (-6i32..=6).flat_map(|x| (-4..=2).flat_map(move |y| (-3i32..=3).map(move |z| (x, y, z)))) {
                let block = match y {
                    _ if x.abs() == 6 || z.abs() == 3 || y == -4 => Block::Stone,
                    1.. => Block::Air,
                    0 => left,
                    _ if x < 2 => Block::Stone,
                    _ => Block::Water,
                };
                sim.world.set(bed + IVec3::new(x, y, z), block);
            }
            for x in -5..=5 {
                (-2..=2).for_each(|z| sim.world.set_fill(bed + IVec3::new(x, 0, z), Some(9)));
            }
            let mut fish = Animal::at(Kind::Perch, bed.as_vec3() + Vec3::new(-1.5, 0.0, 0.5));
            // It was on its way elsewhere, and doesn't come by as it turns around.
            (fish.heading, fish.until_turn) = (heading::yaw(Vec3::NEG_X), 100.0);
            let gets_there = (0..6 * 60).any(|_| {
                sim.turn().tick_fish(&mut fish, &[], &[], &[], &[]);
                fish.pos.x - 2 > 0.0 && sim.world.is_wet(fish.middle())
            });
            assert!(gets_there && !fish.is_dead(), "{left:?}: {}", fish.pos);
        }
    }
}
