//! Frost walkers: animals like any other, but of snow. These tall figures come with the worst cold, and go to whatever is
//! warm, until it's too warm for them there. They don't eat or have young. What's knocked off them grows back as long as
//! it's that cold.
//!
//! All that they do to what's around them is to take heat, as much as a few campfires give off, and in the same ways: see
//! `heat.rs`.

use crate::animals::{Animal, Kind};
use crate::death::Hazard;
use crate::heat::{FIRE_HEAT, Warm};
use crate::jobs::Job;
use crate::noise::hash01;
use crate::paths::{Aim, Through};
use crate::{Block, FLAT_SIDES, Material, Point, Setting, Sim, Sound, TICK, Turn, World, eases};
use glam::{IVec3, Vec3};

/// It appears where it's colder than this outdoors, and melts where it's warmer than the second.
pub const APPEARS: f32 = -40.0;
pub const MELTS: f32 = -30.0;
/// It goes on to where it's this much colder than that, and turns back from where it's only that much.
const WARY: f32 = 3.0;
const UNEASY: f32 = 1.0;
/// The colder it is, the more of them appear: about one in this many seconds for each player, by how many degrees colder it is
/// than that.
const UNTIL: f32 = 6000.0;
/// Each that's already this near to the player, in blocks, makes that a quarter as likely. It's about as far as they walk from: what's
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
pub(crate) const STOOPS: f32 = 1.9;
pub(crate) const WIDTH: f32 = 0.7;
/// Blocks per second. The player walks at 4.5, but not in deep snow.
pub(crate) const SPEED: f32 = 3.5;
/// How far it gets with a step, in blocks, and every how many of those it creaks like ice.
const STRIDE: f32 = 1.4;
const CREAKS: u32 = 5;

/// The heat that it gives off, per second: like this many campfires, with a minus sign.
const HEAT: f32 = -2.5 * FIRE_HEAT;

/// Closer than this, in blocks, nothing draws it more.
const DRAWN: f32 = 4.0;
/// How close it gets to what it's after, in blocks, so that it's beside it and not inside.
const BESIDE: f32 = 1.2;

impl Animal {
    /// How much of it there is, 0 to 1: a frost walker is as healthy as it's whole. It rises out of the snow, and sinks into
    /// it as it melts, or as it's hit. Others are always whole.
    pub fn formed(&self) -> f32 {
        if self.kind != Kind::FrostWalker {
            return 1.0;
        }
        (self.health / self.life.health(self.kind)).clamp(0.0, 1.0)
    }

    /// The heat that a frost walker takes, less of it while there's less of it.
    pub(crate) fn radiates_cold(&self) -> Option<Warm> {
        let (at, heat) = (self.middle(), HEAT * self.formed());
        let cold = Warm {
            pos: at.floor().as_ivec3(),
            heat,
            flame: Some(at),
            smoke: 0.0,
            in_burrow: false,
            waits: false,
            moves: false,
        };
        (self.kind == Kind::FrostWalker).then_some(cold)
    }

    /// One that just appeared, of which there's hardly anything yet.
    fn risen(pos: Point) -> Self {
        let mut walker = Self::at(Kind::FrostWalker, pos);
        walker.health *= TICK / RISES;
        walker
    }

    /// Stand as tall as there's room for.
    fn straighten(&mut self, world: &World) {
        let room = STOOPS + self.body().free_distance(&world.chunks, 1, TALL - STOOPS);
        self.stands += (room - self.stands) * eases(6.0);
    }
}

/// How many appear around each player per second when it's this cold outdoors, and there are already so many nearby.
fn appear(outdoors: f32, nearby: usize) -> f32 {
    (APPEARS - outdoors).max(0.0) / UNTIL * 0.25f32.powi(nearby as i32)
}

/// Something that gives off heat: where it is, and how much.
pub(crate) type Source = (Point, f32);

impl Sim {
    /// What draws frost walkers, also through walls, if there are any.
    pub(crate) fn draws_walkers(&self) -> Vec<Source> {
        if !self.entities.living().any(|a| a.kind == Kind::FrostWalker) {
            return Vec::new();
        }
        let middle = |p: IVec3| Point::from(p.as_vec3() + 0.5);
        // What's in a burrow is hidden from it.
        self.warm().filter(|w| !w.in_burrow && w.heat > 0.0).map(|w| (middle(w.pos), w.heat)).collect()
    }
}

impl Setting {
    /// How warm a place feels to a walker.
    fn warmth_for_walker(&self, p: Point) -> f32 {
        let radiation = self.heat.warm_radiation_at(&self.world, p) + self.world.sun_on_body(&self.weather(), p);
        self.temperature(p.floor().as_ivec3()) + radiation
    }
}

impl Turn<'_> {
    /// It grows or melts, and goes to what's warm.
    pub(crate) fn tick_walker(&mut self, walker: &mut Animal, sources: &[Source]) {
        let (warmth, whole) = (self.warmth_for_walker(walker.middle()), walker.life.health(walker.kind));
        let change = if warmth > MELTS { -TICK / MELTING } else { TICK / RISES };
        if change < 0.0 {
            self.drain(Hazard::Melting, walker, -change * whole);
        } else {
            walker.health = (walker.health + change * whole).min(whole);
        }
        let draws = |s: &Source| s.1 / s.0.distance_squared(walker.middle()).max(DRAWN * DRAWN);
        let goal = sources.iter().max_by(|a, b| draws(a).total_cmp(&draws(b))).map(|s| s.0);
        // Hitting it doesn't stop it.
        let is_up = walker.formed() >= 1.0 || warmth > MELTS || walker.since_hit < RISES;
        // Where nobody is, it stands still.
        let is_loaded = self.world.at(walker.pos.floor().as_ivec3()).is_some();
        let walked = walker.walked;
        if let Some(goal) = goal.filter(|_| is_up && is_loaded) {
            self.walk_to_warmth(walker, warmth, goal);
        } else {
            walker.step(&self.world, Vec3::ZERO, false);
        }
        walker.straighten(&self.world);
        let [before, steps] = [walked, walker.walked].map(|walked| (walked / STRIDE) as u32);
        if steps > before {
            if let Some(material) = Material::underfoot(&self.world, walker.pos) {
                self.make_noise(Sound::Paw(material), walker.pos);
            }
            if before.is_multiple_of(CREAKS) {
                self.make_noise(Sound::Creak(Material::Stone), walker.middle());
            }
        }
    }

    fn walk_to_warmth(&mut self, walker: &mut Animal, warmth: f32, goal: Point) {
        // Beside it, as nobody walks into a fire.
        let beside = || FLAT_SIDES.map(|side| self.world.cell_under(goal + side.as_vec3())).into_iter().collect();
        self.finds_way(walker, Aim::Warmth, (Through::Nothing, true), beside);
        let on = walker.walk(&self.world, SPEED);
        let to = (goal - walker.pos).with_y(0.0);
        if warmth > MELTS - UNEASY {
            // It faces what it's after, even as it backs off.
            let yaw = walker.yaw;
            walker.step(&self.world, -to.normalize_or_zero() * SPEED, true);
            walker.yaw = yaw;
        } else if on != Vec3::ZERO
            && to.length() > BESIDE
            && self.warmth_for_walker(walker.middle() + on / SPEED) < MELTS - WARY
        {
            return walker.step(&self.world, on, walker.hops);
        } else {
            walker.step(&self.world, Vec3::ZERO, false);
        }
        if to.length() > 0.1 {
            walker.turn_to(to);
        }
    }
}

impl Sim {
    /// Maybe some appear, somewhere around the players.
    pub(crate) fn raise_walkers(&mut self) {
        if self.is_due(Job::Walkers) {
            self.each_up(Self::raise_walker);
        }
    }

    /// Maybe one appears, somewhere around the player.
    fn raise_walker(&mut self) {
        let weather = self.weather();
        let random = |i: i32| hash01(self.world.seed() ^ 0xF057 ^ self.entities.me.id.0 as u32, self.time as i32, i);
        let walkers = self.entities.living().filter(|a| a.kind == Kind::FrostWalker);
        let nearby = walkers.filter(|w| w.pos.distance(self.entities.me.player.pos) < NEARBY).count();
        if random(0) >= appear(weather.outdoors(self.entities.me.player.pos), nearby) {
            return;
        }
        let place = (0..TRIES).find_map(|i| {
            let way = glam::Vec2::from_angle(random(1 + 2 * i) * std::f32::consts::TAU);
            let at = self.entities.me.player.pos.xz() + way * (AWAY[0] + (AWAY[1] - AWAY[0]) * random(2 + 2 * i));
            let place = self.open_snow(at.x.floor() as i32, at.z.floor() as i32)?;
            let is_cold = weather.outdoors(place) < APPEARS;
            (is_cold && self.warmth_for_walker(Animal::risen(place).middle()) < MELTS - WARY).then_some(place)
        });
        self.entities.animals.extend(place.map(Animal::risen));
    }

    /// The top of the ground in a column, if it's loaded, with nothing but snow on it.
    fn open_snow(&self, x: i32, z: i32) -> Option<Point> {
        let top = IVec3::new(x, self.world.top(x, z)?, z);
        let is_open = self.world.is_ground(top) || self.world.at(top).is_some_and(Block::is_snow);
        let snowy = self.world.snow_on(top) > 0 || self.world.at(top).is_some_and(Block::is_snow);
        (is_open && snowy).then(|| (top + IVec3::Y).as_vec3() + Vec3::new(0.5, 0.0, 0.5)).map(Point::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::climate::YEAR;
    use crate::{Weather, made};

    #[test]
    fn one_weighs_as_much_as_that_much_snow() {
        let snow = Block::Snow.weight() * WIDTH * WIDTH * TALL;
        assert!((Kind::FrostWalker.species().weight - snow).abs() < 1e-5, "{snow}");
    }

    #[test]
    fn the_colder_it_is_the_more_appear() {
        assert_eq!((appear(0.0, 0), appear(APPEARS, 0)), (0.0, 0.0));
        assert!(appear(-45.0, 0) > 0.0 && (appear(-50.0, 0) / appear(-45.0, 0) - 2.0).abs() < 0.01);
    }

    #[test]
    fn the_more_there_are_the_fewer_appear() {
        assert!((0..20).all(|n| appear(-60.0, n + 1) < appear(-60.0, n)));
        // If it stayed this cold for a whole year, it'd be 77 without that.
        let mut there = 0.0;
        for _ in 0..crate::climate::YEAR as u32 {
            there += appear(-60.0, there as usize);
        }
        assert!((3.0..5.0).contains(&there), "{there}");
    }

    #[test]
    fn they_appear_in_the_worst_storms_and_stay_when_saved() {
        let mut sim = made::sim(1, 4);
        // Every second that it's that cold, in a few winters.
        let times = |sim: &Sim, cold: std::ops::Range<f32>| {
            let (seed, at) = (sim.world.seed(), sim.entities.me.player.pos);
            let seconds = (0..(4.0 * YEAR) as i32).map(f64::from);
            seconds.filter(move |t| cold.contains(&Weather::new(seed, *t).outdoors(at)))
        };
        // There has to be snow as far away as they rise.
        sim.time = times(&sim, -60.0..-41.0).next().expect("it's that cold at some time");
        let mut sim = made::load(&sim.save(), 4).expect("it was just saved");
        sim.animals.spawning = false;
        made::settle(&mut sim);
        for time in times(&sim, -39.0..-20.0).take(200) {
            sim.time = time;
            sim.raise_walker();
        }
        assert!(sim.entities.animals.is_empty(), "it isn't cold enough");
        for time in times(&sim, -60.0..-41.0).take(3000) {
            sim.time = time;
            sim.raise_walker();
            if !sim.entities.animals.is_empty() {
                break;
            }
        }
        let seen =
            |sim: &Sim| sim.entities.animals.iter().map(|w| (w.kind, w.pos, w.yaw, w.formed())).collect::<Vec<_>>();
        assert_eq!(seen(&sim).len(), 1);
        assert_eq!(seen(&made::load(&sim.save(), 1).expect("it was just saved")), seen(&sim));
    }

    #[test]
    fn it_gets_close_to_a_fire_but_not_as_close_to_a_bigger_one() {
        let mut sim = made::sim(1, 1);
        sim.animals.spawning = false;
        let (seed, at) = (sim.world.seed(), sim.entities.me.player.pos);
        let cold = |t: &f64| (-52.0..-48.0).contains(&Weather::new(seed, *t).outdoors(at));
        sim.time = (0..(4.0 * YEAR) as i32).map(f64::from).find(cold).expect("it's that cold at some time");
        let fire = IVec3::new(0, made::GROUND + 1, 0);
        // How near it gets to the edge of so many fires in a row.
        let mut near = |across: i32| {
            let mut sources = Vec::new();
            for p in (0..across).flat_map(|x| (0..across).map(move |z| fire + IVec3::new(-x, 0, z - across / 2))) {
                sim.world.set(p - IVec3::Y, Block::Stone);
                sim.world.set(p, Block::LitCampfire);
                sim.fires.insert(p, 500.0);
                sources.push((Point::from(p.as_vec3() + 0.5), FIRE_HEAT));
            }
            (0..60).for_each(|_| sim.tick(&crate::Input::default()));
            let mut walker = Animal::at(Kind::FrostWalker, fire.as_vec3() + Vec3::new(12.5, 0.0, 0.5));
            for _ in 0..(8.0 / TICK) as u32 {
                sim.ticks += 1;
                sim.animals.looks.set(0);
                sim.turn().tick_walker(&mut walker, &sources);
            }
            assert_eq!(walker.formed(), 1.0);
            walker.pos.distance(Point::from(fire.as_vec3() + Vec3::new(0.5, 0.0, 0.5)))
        };
        let (one, nine) = (near(1), near(3));
        assert!((0.9..4.0).contains(&one) && (one + 1.0..10.0).contains(&nine), "{one} {nine}");
    }

    #[test]
    fn it_takes_heat_as_fires_give_it() {
        let mut walker = Animal::at(Kind::FrostWalker, Vec3::ZERO);
        let takes = |a: &Animal| a.radiates_cold().map(|cold| cold.heat);
        assert_eq!((takes(&walker), takes(&Animal::at(Kind::Deer, Vec3::ZERO))), (Some(HEAT), None));
        assert!(HEAT < 0.0);
        walker.health /= 2.0;
        assert_eq!(takes(&walker), Some(HEAT / 2.0));
    }
}
