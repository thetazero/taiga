//! Frost walkers: tall figures of snow that come with the worst cold. They go to whatever is warm, until it's too warm for
//! them there. They aren't animals: they don't eat, and can't be hurt, only melted.
//!
//! All that they do to what's around them is to take heat, as much as a few campfires give off, and in the same ways: see
//! `heat.rs`.

use crate::body::{Body, GAP};
use crate::chunk::SIZE;
use crate::heat::{FIRE_HEAT, Warm};
use crate::noise::hash01;
use crate::paths::{self, Route};
use crate::player::GRAVITY;
use crate::{Block, ChunkPos, Material, Point, Sim, Sound, TICK, TICK_RATE, World};
use glam::{IVec3, Vec3};
use serde::{Deserialize, Serialize};

/// It appears where it's colder than this outdoors, and melts where it's warmer than the second.
pub const APPEARS: f32 = -40.0;
pub const MELTS: f32 = -30.0;
/// It goes on to where it's this much colder than that, and turns back from where it's only that much.
const WARY: f32 = 3.0;
const UNEASY: f32 = 1.0;
/// The colder it is, the more of them appear: about one in this many seconds for each player, by how many degrees colder it is
/// than that.
const UNTIL: f32 = 3000.0;
/// Each that's already this near to the player, in blocks, makes that half as likely. It's about as far as they walk from: what's
/// farther away isn't loaded.
const NEARBY: f32 = 256.0;
/// How near and far from the player that is, in blocks.
const AWAY: [f32; 2] = [25.0, 45.0];
/// How many places there it tries.
const TRIES: i32 = 8;
/// Seconds that it takes to rise out of the snow, and to melt.
const RISES: f32 = 4.0;
const MELTING: f32 = 6.0;

/// How tall it is, in blocks, and how far it stoops to get through somewhere.
pub const TALL: f32 = 3.0;
const STOOPS: f32 = 1.9;
const WIDTH: f32 = 0.7;
/// Blocks per second. The player walks at 4.5, but not in deep snow.
const SPEED: f32 = 3.5;
/// How fast it gets up what's in its way, and how high that can be, in blocks.
const CLIMB_SPEED: f32 = 3.5;
const CLIMBS: f32 = 1.05;
/// How far it gets with a step, in blocks, and every how many of those it creaks like ice.
const STRIDE: f32 = 1.4;
const CREAKS: u32 = 5;

/// The heat that it gives off, per second: like this many campfires, with a minus sign.
const HEAT: f32 = -5.0 * FIRE_HEAT;

/// Closer than this, in blocks, nothing draws it more.
const DRAWN: f32 = 4.0;
/// How close it gets to what it's after, in blocks, so that it's beside it and not inside.
const BESIDE: f32 = 1.2;
/// Ticks between looking for a way there.
const PATH_TICKS: u32 = 40;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Walker {
    /// The middle of its bottom.
    pub pos: Point,
    /// Where it was a tick ago, for drawing in between.
    pub previous_pos: Point,
    /// Radians, like the player's.
    pub yaw: f32,
    /// How much of it there is, 0 to 1: it rises out of the snow, and sinks into it as it melts.
    pub formed: f32,
    /// How tall it stands, in blocks.
    pub height: f32,
    /// How far it has walked, for moving its legs.
    pub walked: f32,
    /// How fast it walks now, in blocks per second.
    pub pace: f32,
    #[serde(skip)]
    pub(crate) falls: f32,
    /// The way it's on, if it isn't as close as it gets, and whether it's somewhere that no way starts from. Nobody sees
    /// those, so clients aren't told.
    #[serde(skip)]
    pub(crate) route: Option<Route>,
    #[serde(skip)]
    pub(crate) is_stuck: bool,
    #[serde(skip)]
    pub(crate) until_path: u32,
}

impl Walker {
    /// One that has just appeared.
    pub fn at(pos: impl Into<Point>) -> Self {
        let pos = pos.into();
        let pos = pos + Vec3::Y * GAP;
        Self {
            pos,
            previous_pos: pos,
            yaw: 0.0,
            formed: 0.0,
            height: TALL,
            walked: 0.0,
            pace: 0.0,
            falls: 0.0,
            route: None,
            is_stuck: false,
            until_path: 0,
        }
    }

    pub(crate) fn hold_still(&mut self) {
        self.previous_pos = self.pos;
    }

    fn body(&self) -> Body {
        Body { pos: self.pos, width: WIDTH, height: STOOPS, sinks: 0 }
    }

    fn middle(&self) -> Point {
        self.pos + Vec3::Y * STOOPS / 2.0
    }

    /// The heat that it takes, less of it while there's less of the walker.
    pub(crate) fn cold(&self) -> Warm {
        let at = self.middle();
        Warm { pos: at.floor().as_ivec3(), heat: HEAT * self.formed, flame: Some(at), smoke: 0.0, in_burrow: false }
    }

    /// Which way to go to get to a point.
    fn way_to(&mut self, world: &World, to: Point) -> Vec3 {
        if self.until_path == 0 {
            self.until_path = PATH_TICKS;
            let found = paths::to_warmth(world, (self.pos, WIDTH), (STOOPS, CLIMBS), to);
            (self.is_stuck, self.route) = (found.is_err(), found.unwrap_or_default());
        }
        self.until_path -= 1;
        if self.is_stuck {
            return (to - self.pos).with_y(0.0).normalize_or_zero();
        }
        self.route.as_mut().and_then(|r| r.go_on(self.pos)).map_or(Vec3::ZERO, |(_, way)| way)
    }

    /// Move for a tick, with the horizontal velocity it wants.
    fn step(&mut self, world: &World, wanted: Vec3) {
        // Out of snow that fell on it.
        for _ in 0..24 {
            if self.body().touched(world).is_empty() {
                break;
            }
            self.pos.y += 0.125;
        }
        let mut climbs = false;
        for axis in [0, 2] {
            let move_by = wanted[axis] * TICK;
            let free = self.body().free_distance(world, axis, move_by);
            if free != move_by {
                // No higher than it has to, as there may be something right over it.
                climbs |= [CLIMBS / 4.0, CLIMBS / 2.0, CLIMBS].into_iter().any(|by| {
                    let mut above = self.body();
                    above.pos.y += above.free_distance(world, 1, by);
                    above.free_distance(world, axis, move_by).abs() > free.abs()
                });
            }
            self.pos.go(axis, free);
        }
        self.falls = if climbs { -CLIMB_SPEED } else { (self.falls + GRAVITY * TICK).min(50.0) };
        let down = -self.falls * TICK;
        let free = self.body().free_distance(world, 1, down);
        self.pos.y += free;
        if free != down {
            self.falls = 0.0;
        }
        let room = STOOPS + Body { height: STOOPS, ..self.body() }.free_distance(world, 1, TALL - STOOPS);
        self.height += (room - self.height) * (1.0 - (-6.0 * TICK).exp());
        let moved = (self.pos - self.previous_pos).with_y(0.0).length();
        self.walked += moved;
        self.pace += (moved / TICK - self.pace) * (1.0 - (-6.0 * TICK).exp());
    }

    fn turn_to(&mut self, direction: Vec3) {
        let pi = std::f32::consts::PI;
        let turn = (direction.x.atan2(-direction.z) - self.yaw + pi).rem_euclid(2.0 * pi) - pi;
        self.yaw += turn * (1.0 - (-4.0 * TICK).exp());
    }
}

/// How many appear around each player per second when it's this cold outdoors, and there are already so many nearby.
fn appear(outdoors: f32, nearby: usize) -> f32 {
    (APPEARS - outdoors).max(0.0) / UNTIL * 0.5f32.powi(nearby as i32)
}

/// Something that gives off heat: where it is, and how much.
type Source = (Point, f32);

impl Sim {
    /// What draws walkers, also through walls.
    fn sources(&self) -> Vec<Source> {
        let middle = |p: IVec3| Point::from(p.as_vec3() + 0.5);
        let fires = self.fires.keys().map(|&p| (middle(p), self.fire_heat(p)));
        // What's in a burrow is hidden from it.
        let others = self.warm().filter(|w| !w.in_burrow).map(|w| (middle(w.pos), w.heat));
        fires.chain(others).filter(|s| s.1 > 0.0).collect()
    }

    /// How warm a place feels to a walker.
    fn warmth_for_walker(&self, p: Point) -> f32 {
        let radiation = self.heat.warm_radiation_at(&self.world, p) + self.world.sun_on_body(&self.weather(), p);
        self.temperature(p.floor().as_ivec3()) + radiation
    }

    pub(crate) fn tick_walkers(&mut self) {
        if self.animals.spawning && self.ticks.is_multiple_of(TICK_RATE as u32) {
            self.each_up(Self::raise_walker);
        }
        if self.walkers.is_empty() {
            return;
        }
        let sources = self.sources();
        let mut walkers = std::mem::take(&mut self.walkers);
        for walker in &mut walkers {
            let warmth = self.warmth_for_walker(walker.middle());
            let change = if warmth > MELTS { -TICK / MELTING } else { TICK / RISES };
            walker.formed = (walker.formed + change).min(1.0);
            walker.previous_pos = walker.pos;
            // Where nobody is, it stands still.
            if self.world.at(walker.pos.floor().as_ivec3()).is_some() {
                self.walk_to_warmth(walker, warmth, &sources);
            }
        }
        walkers.retain(|w| w.formed > 0.0);
        self.walkers = walkers;
    }

    fn walk_to_warmth(&mut self, walker: &mut Walker, warmth: f32, sources: &[Source]) {
        let draws = |s: &Source| s.1 / s.0.distance_squared(walker.middle()).max(DRAWN * DRAWN);
        let goal = sources.iter().max_by(|a, b| draws(a).total_cmp(&draws(b))).map(|s| s.0);
        let mut wanted = Vec3::ZERO;
        if let Some(goal) = goal.filter(|_| walker.formed >= 1.0 || warmth > MELTS) {
            let way = walker.way_to(&self.world, goal);
            if warmth > MELTS - UNEASY {
                wanted = (walker.pos - goal).with_y(0.0).normalize_or_zero() * SPEED;
            } else if (goal - walker.pos).with_y(0.0).length() > BESIDE
                && self.warmth_for_walker(walker.middle() + way) < MELTS - WARY
            {
                wanted = way * SPEED;
            }
            // It faces what it's after, even as it backs off.
            let faces = if wanted == way * SPEED { way } else { (goal - walker.pos).with_y(0.0) };
            if faces.length() > 0.1 {
                walker.turn_to(faces);
            }
        }
        let steps = (walker.walked / STRIDE) as u32;
        walker.step(&self.world, wanted);
        if (walker.walked / STRIDE) as u32 > steps {
            if let Some(material) = Material::underfoot(&self.world, walker.pos) {
                self.make_noise(Sound::Paw(material), walker.pos);
            }
            if steps.is_multiple_of(CREAKS) {
                self.make_noise(Sound::Creak(Material::Stone), walker.middle());
            }
        }
    }

    /// Maybe one appears, somewhere around the player.
    fn raise_walker(&mut self) {
        let weather = self.weather();
        let random = |i: i32| hash01(self.world.seed() ^ 0xF057 ^ self.id.0 as u32, self.time as i32, i);
        let nearby = self.walkers.iter().filter(|w| w.pos.distance(self.player.pos) < NEARBY).count();
        if random(0) >= appear(weather.outdoors(self.player.pos), nearby) {
            return;
        }
        let place = (0..TRIES).find_map(|i| {
            let way = glam::Vec2::from_angle(random(1 + 2 * i) * std::f32::consts::TAU);
            let at = self.player.pos.xz() + way * (AWAY[0] + (AWAY[1] - AWAY[0]) * random(2 + 2 * i));
            let place = self.open_snow(at.x.floor() as i32, at.z.floor() as i32)?;
            let is_cold = weather.outdoors(place) < APPEARS;
            (is_cold && self.warmth_for_walker(Walker::at(place).middle()) < MELTS - WARY).then_some(place)
        });
        self.walkers.extend(place.map(Walker::at));
    }

    /// The top of the ground in a column, if it's loaded, with nothing but snow on it.
    fn open_snow(&self, x: i32, z: i32) -> Option<Point> {
        let chunk = self.world.chunk(ChunkPos::of_block(x, z))?;
        let top = IVec3::new(x, chunk.top(x.rem_euclid(SIZE), z.rem_euclid(SIZE)), z);
        let is_open = self.world.is_ground(top) || self.world.at(top).is_some_and(Block::is_snow);
        let snowy = self.world.snow_on(top) > 0 || self.world.at(top).is_some_and(Block::is_snow);
        (is_open && snowy).then(|| (top + IVec3::Y).as_vec3() + Vec3::new(0.5, 0.0, 0.5)).map(Point::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::climate::YEAR;
    use crate::{Input, Weather, made};

    #[test]
    fn the_colder_it_is_the_more_appear() {
        assert_eq!((appear(0.0, 0), appear(APPEARS, 0)), (0.0, 0.0));
        assert!(appear(-45.0, 0) > 0.0 && (appear(-50.0, 0) / appear(-45.0, 0) - 2.0).abs() < 0.01);
    }

    #[test]
    fn the_more_there_are_the_fewer_appear() {
        assert!((0..20).all(|n| appear(-60.0, n + 1) < appear(-60.0, n)));
        // If it stayed this cold for a whole year, it'd be 150 without that.
        let mut there = 0.0;
        for _ in 0..crate::climate::YEAR as u32 {
            there += appear(-60.0, there as usize);
        }
        assert!((4.0..10.0).contains(&there), "{there}");
    }

    #[test]
    fn they_appear_in_the_worst_storms_and_stay_when_saved() {
        let mut sim = made::sim(1, 4);
        // Every second that it's that cold, in a few winters.
        let times = |sim: &Sim, cold: std::ops::Range<f32>| {
            let (seed, at) = (sim.world.seed(), sim.player.pos);
            let seconds = (0..(4.0 * YEAR) as i32).map(f64::from);
            seconds.filter(move |t| cold.contains(&Weather::new(seed, *t).outdoors(at)))
        };
        // There has to be snow as far away as they rise.
        sim.time = times(&sim, -60.0..-41.0).next().expect("it's that cold at some time");
        let mut sim = made::load(&sim.save(), 4).expect("it was just saved");
        sim.animals.spawning = false;
        while !sim.world.is_settled() {
            sim.tick(&Input::default());
        }
        for time in times(&sim, -39.0..-20.0).take(200) {
            sim.time = time;
            sim.raise_walker();
        }
        assert!(sim.walkers.is_empty(), "it isn't cold enough");
        for time in times(&sim, -60.0..-41.0).take(3000) {
            sim.time = time;
            sim.raise_walker();
            if !sim.walkers.is_empty() {
                break;
            }
        }
        let seen = |sim: &Sim| sim.walkers.iter().map(|w| (w.pos, w.yaw, w.formed)).collect::<Vec<_>>();
        assert_eq!(seen(&sim).len(), 1);
        assert_eq!(seen(&made::load(&sim.save(), 1).expect("it was just saved")), seen(&sim));
    }
}
