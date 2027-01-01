//! What lives in caves: in any dark hole, see `dark`. Giant beetles eat the fungi there, bats eat gnats, and salamanders eat
//! both. Spiders eat all of these: see `spiders`. How many there are is up to `ecology`, as for others.
//!
//! They only come out at dusk, when some leave for another cave: see `regions::caves`. The sun hurts them, so by day whoever is
//! outside heads for the nearest dark.

use crate::animals::{Animal, BACK_OFF, Kind, Quarry};
use crate::body::GAP;
use crate::hands::march;
use crate::noise::Random;
use crate::paths::{Aim, Through};
use crate::places::PlaceSet;
use crate::ranks::Sorts;
use crate::senses::Creature;
use crate::sun::{beam, sun};
use crate::torus::off;
use crate::{Block, Point, Setting, Sim, TICK, Turn, World};
use glam::{IVec3, Vec2, Vec3};
use std::f32::consts::TAU;

/// How much health the bite of a beetle takes.
pub(crate) const BEETLE_BITE: f32 = 9.0;

/// How far bats fly at a time, in blocks, and how many ways they look for somewhere to hang.
const FLIES: (f32, f32) = (5.0, 22.0);
const LOOKS: u32 = 24;
/// How far to a side of where it wants to one flies, in radians.
const ASIDE: f32 = 1.2;
/// How often one flies about towards the part of its cave that it's bound for. That may be around a corner.
const STEERS: f32 = 0.6;
/// How high a ceiling may be over where they look, in blocks.
const HIGHEST: i32 = 28;
/// How many seconds they hang in one place while they're out for gnats, and while they rest.
const HANGS: (f32, f32) = (1.0, 6.0);
const RESTS: (f32, f32) = (60.0, 240.0);
/// How many seconds it takes one that flew into a web to get loose, about.
const STRUGGLES: f32 = 60.0;
/// Seconds until one that found no way looks again.
const LOOKS_AGAIN: f32 = 2.0;
/// By how many degrees the sun has to warm one to kill it in a second.
const SCORCHES: f32 = 600.0;
/// How far off they know of somewhere dark, and of a way out, in blocks.
const KNOWS: i32 = 32;
/// How many of the nearest they try to get to.
const TRIES: usize = 4;
/// How far ahead a spider goes at a time on its way to another cave.
const ONWARD: f32 = 12.0;

impl Kind {
    pub(crate) const IN_CAVES: [Kind; 4] = [Kind::Bat, Kind::Beetle, Kind::Salamander, Kind::CaveSpider];

    pub(crate) fn lives_in_caves(self) -> bool {
        Self::IN_CAVES.contains(&self)
    }
}

impl Animal {
    /// Where it has to be so that it hangs from the ceiling of a cell.
    fn hung_in(&self, cell: IVec3) -> Point {
        let top = cell.as_vec3() + Vec3::new(0.5, 1.0, 0.5);
        Point::from(top - Vec3::Y * (self.size().1 + 2.0 * GAP))
    }

    /// Hang a bat from the ceiling over where it is, if there's one. For screenshots.
    pub fn hang_up(&mut self, world: &World) {
        if let Some(cell) = world.ceiling(self.middle().floor().as_ivec3()) {
            self.pos = self.hung_in(cell);
            self.hold_still();
        }
    }

    /// Whether it's a bat that hangs from something.
    pub fn hangs_upside_down(&self, world: &World) -> bool {
        let over = (self.pos + Vec3::Y * (self.size().1 + 0.1)).floor().as_ivec3();
        // What isn't loaded is as it was.
        self.kind == Kind::Bat && !self.is_dead() && self.flight.is_none() && world.at(over).is_none_or(Block::is_solid)
    }
}

impl World {
    /// The topmost empty cell under the ceiling over a cell, if there's one that isn't too high.
    fn ceiling(&self, p: IVec3) -> Option<IVec3> {
        let is_free = |p: IVec3| self.at(p) == Some(Block::Air);
        let mut cells = (0..HIGHEST).map(|y| p + IVec3::Y * y);
        cells
            .find(|&p| !is_free(p + IVec3::Y))
            .filter(|&p| is_free(p) && !self.stops_birds(p))
            .filter(|&p| self.stops_birds(p + IVec3::Y))
    }

    /// Somewhere else under the ceiling of a cave, about this way if it's one.
    fn perch(&self, from: Point, way: Option<f32>, random: &mut Random) -> Option<IVec3> {
        (0..LOOKS).find_map(|_| {
            let angle = match way {
                Some(way) => way + random.between(-ASIDE, ASIDE),
                None => random.between(0.0, TAU),
            };
            let flat = Vec2::from_angle(angle);
            let way = Vec3::new(flat.x, random.between(-0.4, 0.3), flat.y).normalize();
            let most = random.between(FLIES.0, FLIES.1);
            let free = march(from, way, most).map(|s| s.pos).take_while(|&p| !self.stops_birds(p));
            let end = self.ceiling(free.last()?)?;
            (from.distance(end.as_vec3() + 0.5) >= FLIES.0 - 1.0).then_some(end)
        })
    }
}

fn cell_of(animal: &Animal) -> IVec3 {
    animal.middle().floor().as_ivec3()
}

/// How much of its health one that lives in caves loses in a second if the sun warms it by so many degrees.
fn scorches(warmer: f32) -> f32 {
    warmer / SCORCHES
}

impl Setting {
    /// The sun hurts what lives in caves, for a second.
    pub(crate) fn scorch(&self, animal: &mut Animal) {
        if animal.kind.lives_in_caves() {
            let warmer = self.world.sun_on_body(&self.weather(), animal.middle());
            animal.health -= animal.life.health(animal.kind) * scorches(warmer);
        }
    }

    pub(crate) fn is_sunny(&self) -> bool {
        beam(sun(self.time)) > 0.0
    }

    /// Whether one that lives in caves has to get out of the dark, or into it, if it isn't where it's to be: by day it stays in
    /// there, and at night it only leaves for another cave.
    pub(crate) fn wants_out(&self, animal: &Animal) -> Option<bool> {
        let is_in = || self.world.is_in_a_hole(cell_of(animal));
        if self.is_sunny() {
            return (!is_in()).then_some(false);
        }
        let to = animal.bound?;
        let out = is_in();
        let changes = if out {
            self.populations.is_same_cave(animal.pos.xz(), to) != Some(true)
        } else {
            to.distance(animal.pos.xz()) < KNOWS as f32
        };
        changes.then_some(out)
    }

    /// Where it gets then, or where on the way `first`. One that's bound for a cave only goes into that.
    fn ways_out(&self, animal: &Animal, out: bool, first: bool) -> PlaceSet<IVec3> {
        if out {
            return self.world.outside_near(cell_of(animal), KNOWS);
        }
        let to = animal.bound.filter(|_| !self.is_sunny());
        let is_it = |p: &IVec3| {
            let at = Point::from(p.as_vec3() + 0.5).xz();
            to.is_none_or(|to| self.populations.is_same_cave(at, to) != Some(false))
        };
        self.world.dark_near(cell_of(animal), KNOWS, first).filter(is_it).collect()
    }

    /// The nearest of these to try, for those that don't look for a way to all of them at once.
    fn nearest_ways_out(&self, animal: &Animal, out: bool) -> Vec<IVec3> {
        let here = cell_of(animal);
        let nearest = |first: bool| {
            let mut all: Vec<_> = self.ways_out(animal, out, first).into_iter().collect();
            all.sort_by_rank(|p| (off(*p, here).length_squared(), p.y, p.x, p.z));
            all.truncate(TRIES);
            all
        };
        let mut all = nearest(true);
        // As under a gap in the roof of a cave.
        all.extend(if out { Vec::new() } else { nearest(false) });
        all
    }
}

impl Turn<'_> {
    /// Whether it goes there on foot, and how it moves then.
    fn go_in_or_out(&self, animal: &mut Animal) -> Option<Vec3> {
        let out = self.wants_out(animal).filter(|_| animal.fear <= 0.0)?;
        let to = animal.clone();
        let goes = self.finds_way(animal, Aim::Dark, (Through::Nothing, true), || self.ways_out(&to, out, false));
        let speed = if out { animal.heads_on(&self.world) } else { animal.speed() };
        (goes == Some(true)).then(|| animal.walk(&self.world, speed))
    }

    /// The same for a bat. Outside, it flies from tree to tree on its way to another cave. Returns whether it set off.
    fn fly_in_or_out(&mut self, bat: &mut Animal) -> bool {
        let looks = &mut bat.looked[Aim::Dark as usize];
        if self.ticks < *looks {
            return false;
        }
        *looks = self.ticks + (LOOKS_AGAIN / TICK) as u32;
        if let Some(out) = self.wants_out(bat) {
            return self.nearest_ways_out(bat, out).into_iter().any(|cell| {
                let cell = self.world.ceiling(cell).unwrap_or(cell);
                self.fly_to(bat, bat.hung_in(cell), HANGS.0, true)
            });
        }
        let goes_on = bat.bound.is_some() && !self.is_sunny() && !self.world.is_in_a_hole(cell_of(bat));
        goes_on && (self.take_off(bat, None, true) || self.take_off(bat, None, false))
    }
}

impl Setting {
    /// The same for a spider: the cells that it tries to crawl to, the best first.
    pub(crate) fn crawls_in_or_out(&self, spider: &Animal) -> Vec<IVec3> {
        if let Some(out) = self.wants_out(spider) {
            return self.nearest_ways_out(spider, out);
        }
        let Some(to) = spider.bound.filter(|_| !self.is_sunny()) else { return Vec::new() };
        let on = (to - spider.pos.xz()).clamp_length_max(ONWARD);
        let at = self.world.place_to_stand(spider.pos + Vec3::new(on.x, 0.0, on.y));
        at.into_iter().map(|at| at.floor().as_ivec3()).collect()
    }
}

impl Turn<'_> {
    /// It hangs from the ceiling, by day for long and at night only now and then, and flies off from whoever comes near.
    pub(crate) fn tick_bat(&mut self, bat: &mut Animal, threats: &[Creature]) {
        let was_webbed = self.world.is_webbed(&bat.body());
        if bat.flight.is_some() {
            bat.fly(&self.world);
            // One that got loose gets out of there.
            if !was_webbed && self.world.is_webbed(&bat.body()) {
                bat.flight = None;
            }
            return;
        }
        // It can't fly off from whoever comes, until it's loose.
        if was_webbed {
            if self.animals.random.next() >= TICK / STRUGGLES {
                (bat.previous_pos, bat.velocity, bat.asleep) = (bat.pos, Vec3::ZERO, false);
                bat.since_hit += TICK;
                return;
            }
            (bat.until_flight, bat.until_turn) = (0.0, 0.0);
        }
        let hangs = bat.hangs_upside_down(&self.world);
        let tired = bat.is_tired(self.hour());
        bat.asleep = hangs && tired && bat.fear <= 0.0;
        let danger = bat.hears_any(threats).map(|c| c.pos);
        let danger = danger.or((bat.fear > 0.0).then_some(bat.flees_from));
        bat.until_flight -= TICK;
        bat.fear -= TICK;
        let restless = bat.until_flight <= 0.0 || !hangs && bat.on_ground;
        let looks = danger.is_some() || restless;
        // After it found none, it waits.
        bat.until_turn -= TICK;
        if danger.is_none() && self.fly_in_or_out(bat) {
            return;
        }
        if looks && bat.until_turn <= 0.0 {
            let random = &mut self.around.animals.random;
            let from = bat.middle();
            // Away from that, or on through its cave.
            let way = danger.map(|danger| from.angle_from(danger));
            let on = bat.bound.filter(|to| {
                random.next() < STEERS && self.around.populations.is_same_cave(from.xz(), *to) == Some(true)
            });
            let way = way.or_else(|| on.map(|to| (to - from.xz()).to_angle()));
            let perch = self.around.world.perch(from, way, random);
            let (least, most) = if tired { RESTS } else { HANGS };
            let stays = random.between(least, most);
            if let Some(cell) = perch
                && self.fly_to(bat, bat.hung_in(cell), stays, danger.is_some())
            {
                return;
            }
            bat.until_turn = LOOKS_AGAIN * if danger.is_some() { 0.2 } else { 1.0 };
        }
        if !hangs {
            return bat.step(&self.world, Vec3::ZERO, false);
        }
        bat.hold_still();
        bat.since_hit += TICK;
        (bat.velocity, bat.airborne) = (Vec3::ZERO, 0.0);
    }

    /// It grazes on fungi, and minds nobody until it's hurt. Returns which animal it bit, if it did.
    pub(crate) fn tick_beetle(&mut self, beetle: &mut Animal, others: &[Creature]) -> Option<u32> {
        beetle.fear -= TICK;
        let foe = self.watch_foe(beetle, others);
        if beetle.foe.is_some() {
            return self.fight(beetle, foe, None, &[]);
        }
        beetle.fear = 0.0;
        if let Some(wanted) = self.go_in_or_out(beetle) {
            beetle.step(&self.world, wanted, beetle.hops);
            return None;
        }
        self.tick_prey(beetle, &[]);
        None
    }

    /// It runs from what's bigger, and hunts when it's hungry. Returns which animal it bit, if it did.
    pub(crate) fn tick_salamander(
        &mut self,
        salamander: &mut Animal,
        threats: &[Creature],
        prey: &[Creature],
    ) -> Option<u32> {
        salamander.until_attack -= TICK;
        let is_calm = salamander.fear <= 0.0 && salamander.hears_any(threats).is_none();
        if is_calm && !salamander.is_young() && salamander.would_hunt(self.time) {
            // Those on a high ceiling it can't get at.
            let low = |at: Point| {
                (1..=2).any(|y| self.world.at(at.floor().as_ivec3() - IVec3::Y * y).is_some_and(Block::is_solid))
            };
            let prey: Vec<_> = prey.iter().copied().filter(|p| low(p.seen_at)).collect();
            if let Some((i, at)) = self.prey_in_reach(salamander, &prey) {
                if salamander.until_attack > 0.0 {
                    salamander.step(&self.world, Vec3::ZERO, false);
                    return None;
                }
                let bitten = self.go_for(salamander, Quarry::prey(i, at), None, &[]);
                if bitten.is_some() {
                    (salamander.fear, salamander.until_attack) = (0.0, BACK_OFF);
                }
                return bitten;
            }
        }
        self.tick_shy(salamander, threats);
        None
    }

    /// One that runs from what's bigger, and otherwise heads for the dark by day.
    pub(crate) fn tick_shy(&mut self, animal: &mut Animal, threats: &[Creature]) {
        let is_calm = animal.fear <= 0.0 && animal.hears_any(threats).is_none();
        if is_calm && let Some(wanted) = self.go_in_or_out(animal) {
            return animal.step(&self.world, wanted, animal.hops);
        }
        self.tick_prey(animal, threats);
    }
}

impl Sim {
    /// One that comes to the dark floor of a cave, if none of the players would see it turn up.
    pub(crate) fn cave_comes(&mut self, like: &Animal, floor: IVec3) -> Option<Animal> {
        if like.kind == Kind::CaveSpider {
            return self.spider_comes(like, floor);
        }
        let random = &mut self.animals.random;
        let yaw = random.between(0.0, TAU);
        // It may have been filled in, or dug away, since someone looked.
        let is_open = !self.world.stops_birds(floor) && self.world.stops_birds(floor - IVec3::Y);
        let cell = if like.kind == Kind::Bat { self.world.ceiling(floor + IVec3::Y)? } else { floor };
        let mut new = Animal::at(like.kind, cell.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
        (new.life, new.yaw, new.heading) = (like.life, yaw, yaw);
        if like.kind == Kind::Bat {
            new.pos = new.hung_in(cell) + Vec3::Y * GAP;
            new.hold_still();
        }
        let fits = is_open && new.body().touched(&self.world.chunks).is_empty();
        (fits && !self.would_see(new.middle())).then_some(new)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::body::cells_between;
    use crate::damage::{Actor, Harm};
    use crate::senses::Who;
    use crate::{DAY, Input, made};

    /// An empty hall in stone, 4 high, with the player in one corner of it. Returns the middle of its floor.
    fn hall(reach: i32) -> (Sim, IVec3) {
        let mut sim = made::sim(1, 3);
        sim.animals.spawning = false;
        (sim.collapses, sim.flows, sim.time) = (false, false, DAY / 2.0);
        made::settle(&mut sim);
        let middle = sim.entities.me.player.pos.floor().as_ivec3().with_y(20);
        for p in cells_between(middle - reach - 3, middle + reach + 3) {
            let off = p - middle;
            let is_open = off.x.abs() <= reach && off.z.abs() <= reach && (0..4).contains(&off.y);
            sim.world.set(p, if is_open { Block::Air } else { Block::Stone });
        }
        sim.entities.me.player.pos = center(middle - IVec3::new(reach, 0, reach));
        (sim, middle)
    }

    fn center(p: IVec3) -> Point {
        Point::from(p.as_vec3() + Vec3::new(0.5, 0.001, 0.5))
    }

    fn until(sim: &mut Sim, seconds: f32, mut done: impl FnMut(&mut Sim) -> bool) -> bool {
        (0..(seconds / TICK) as u32).any(|_| {
            (sim.entities.me.vitals.food, sim.entities.me.vitals.warmth) = (100.0, 100.0);
            sim.tick(&Input::default());
            done(sim)
        })
    }

    #[test]
    fn bats_hang_from_ceilings_and_fly_off_to_others() {
        let (mut sim, middle) = hall(9);
        let mut bat = Animal::at(Kind::Bat, center(middle));
        bat.food = 0.9;
        sim.entities.animals.push(bat);
        let hangs = |sim: &mut Sim| sim.entities.animals[0].hangs_upside_down(&sim.world);
        assert!(until(&mut sim, 20.0, hangs), "it's on the floor");
        let there = sim.entities.animals[0].pos;
        assert!(there.y > middle.y as f32 + 3.0);
        // By day, nothing but someone near makes it leave.
        assert!(!until(&mut sim, 3.0, |sim| sim.entities.animals[0].flight.is_some()));
        sim.entities.me.player.pos = there.with_y(middle.y as f32 + 0.001);
        let runs = Input { walk: glam::Vec2::Y, run: true, ..Input::default() };
        let leaves = (0..60).any(|_| {
            sim.tick(&runs);
            sim.entities.animals[0].flight.is_some()
        });
        assert!(leaves, "it sleeps on");
        sim.entities.me.player.pos = center(middle - IVec3::new(9, 0, 9));
        assert!(until(&mut sim, 20.0, hangs));
        assert!(sim.entities.animals[0].pos.distance(there) > 2.0);
    }

    #[test]
    fn a_web_holds_a_bat_that_flies_into_it_until_it_gets_loose() {
        let (mut sim, middle) = hall(9);
        for y in 0..4 {
            (-9..=9).for_each(|z| sim.world.set(middle + IVec3::new(3, y, z), Block::Web));
        }
        sim.entities.animals.push(Animal::at(Kind::Bat, center(middle + IVec3::Y * 2)));
        let mut bat = sim.entities.animals[0].clone();
        assert!(sim.fly_to(&mut bat, center(middle + IVec3::new(7, 2, 0)), 5.0, false));
        sim.entities.animals[0] = bat;
        let is_caught = |sim: &mut Sim| {
            let bat = &sim.entities.animals[0];
            bat.flight.is_none() && sim.world.is_webbed(&bat.body())
        };
        assert!(until(&mut sim, 5.0, is_caught), "it flew through");
        let there = sim.entities.animals[0].pos;
        assert!(until(&mut sim, 10.0 * STRUGGLES, |sim| !is_caught(sim)));
        assert!(sim.entities.animals[0].pos.distance(there) < 1.0);
        assert!(until(&mut sim, 20.0, |sim| !sim.world.is_webbed(&sim.entities.animals[0].body())));
    }

    /// The same hall with a tunnel to the outside. Returns a place outside, too.
    fn cave_mouth(hour: f64) -> (Sim, Point) {
        let mut sim = made::sim(1, 4);
        sim.animals.spawning = false;
        // On a day without clouds.
        let mut clear = |day: &i32| {
            sim.time = (f64::from(*day) + hour / 24.0) * DAY;
            sim.weather().at(sim.entities.me.player.pos).sunshine > 0.9
        };
        assert!((15..40).any(|day| clear(&day)));
        let mouth = made::cave().mouth;
        sim.world.prepare(mouth.x, mouth.z);
        sim.entities.me.player.pos = center(mouth + IVec3::new(8, 40, 0));
        while !sim.world.is_settled() {
            sim.entities.me.player.pos = center(mouth + IVec3::new(8, 40, 0));
            sim.tick(&Input::default());
        }
        let outside = sim.world.place_to_stand(center(mouth + IVec3::X * 8)).unwrap();
        (sim, outside)
    }

    /// Do that for one of each kind that lives in caves, at the same hour, with none of the others there.
    fn for_each(sim: &mut Sim, at: Point, check: impl Fn(&mut Sim, Kind)) {
        let time = sim.time;
        for kind in Kind::IN_CAVES {
            (sim.entities.animals, sim.time) = ([Animal::at(kind, at)].into(), time);
            check(sim, kind);
        }
    }

    /// Let that go on for some seconds without anybody near.
    fn alone(sim: &mut Sim, seconds: f32, mut done: impl FnMut(&Sim) -> bool) -> bool {
        let high = sim.entities.me.player.pos;
        until(sim, seconds, |sim| {
            (sim.entities.me.player.pos, sim.entities.me.player.velocity) = (high, Vec3::ZERO);
            done(sim)
        })
    }

    #[test]
    fn by_day_those_outside_head_for_the_nearest_dark_and_the_sun_hurts_them() {
        let (mut sim, outside) = cave_mouth(12.0);
        // A dark hole that's closed is nearer.
        let shut = outside.floor().as_ivec3() - IVec3::Y * 5;
        cells_between(shut - 2, shut + 2).for_each(|p| {
            let is_wall = (p - shut).abs().max_element() == 2;
            sim.world.set(p, if is_wall { Block::Stone } else { Block::Air });
        });
        for_each(&mut sim, outside, |sim, kind| {
            let gets_in = alone(sim, 60.0, |sim| sim.world.is_in_a_hole(cell_of(&sim.entities.animals[0])));
            let animal = &sim.entities.animals[0];
            assert!(gets_in && animal.health < kind.health(), "{kind:?} at {:?}: {}", animal.pos, animal.health);
        });
        // A young one that has no mother there does, too.
        let mut young = Animal::at(Kind::Beetle, outside);
        young.life = crate::young::Life { age: 0.1, ..Default::default() };
        assert!(young.is_young());
        (sim.entities.animals, sim.time) = ([young].into(), 0.5 * DAY);
        assert!(alone(&mut sim, 60.0, |sim| sim.world.is_in_a_hole(cell_of(&sim.entities.animals[0]))));
    }

    #[test]
    fn at_night_one_that_leaves_for_another_cave_gets_out_and_one_bound_for_this_one_goes_in() {
        let (mut sim, outside) = cave_mouth(23.0);
        let is_in = |sim: &Sim| sim.world.is_in_a_hole(cell_of(&sim.entities.animals[0]));
        for_each(&mut sim, center(made::cave().hall), |sim, kind| {
            alone(sim, 4.0, |_| false);
            assert!(is_in(sim), "{kind:?} stays");
            sim.entities.animals[0].bound = Some(outside.xz() + Vec2::X * 300.0);
            assert!(alone(sim, 60.0, |sim| !is_in(sim)), "{kind:?} is at {:?}", sim.entities.animals[0].pos);
        });
        for_each(&mut sim, outside, |sim, kind| {
            sim.entities.animals[0].bound = Some(center(made::cave().mouth).xz());
            assert!(alone(sim, 60.0, is_in), "{kind:?} is at {:?}", sim.entities.animals[0].pos);
        });
    }

    #[test]
    fn the_sun_kills_in_minutes() {
        let (sim, outside) = cave_mouth(12.0);
        let mut beetle = Animal::at(Kind::Beetle, outside);
        sim.scorch(&mut beetle);
        let lost = 1.0 - beetle.health / beetle.kind.health();
        assert!((1.0 / 300.0..1.0 / 30.0).contains(&lost), "{lost}");
        let mut hare = Animal::at(Kind::Hare, outside);
        sim.scorch(&mut hare);
        assert_eq!(hare.health, hare.kind.health());
    }

    #[test]
    fn beetles_only_fight_those_that_hurt_them() {
        let (mut sim, middle) = hall(4);
        sim.entities.me.player.pos = center(middle - IVec3::X);
        sim.entities.animals.push(Animal::at(Kind::Beetle, center(middle + IVec3::X)));
        assert!(
            !until(&mut sim, 5.0, |sim| sim.entities.me.player.health < 100.0 || sim.entities.animals[0].foe.is_some())
        );
        let (by, harm) = (sim.entities.me.id, Harm::weapon(5.0, sim.entities.me.player.pos, Vec3::X));
        let beetle = Who::Animal(sim.entities.animals[0].id);
        sim.turn().hurt(Actor::Player(by), beetle, harm);
        assert!(until(&mut sim, 10.0, |sim| sim.entities.me.player.health < 100.0));
    }

    #[test]
    fn a_hungry_salamander_hunts_a_beetle_which_fights_back() {
        // Whichever has its turn first.
        for first in [Kind::Beetle, Kind::Salamander] {
            let (mut sim, middle) = hall(4);
            let mut both = [(Kind::Beetle, IVec3::new(3, 0, 3)), (Kind::Salamander, IVec3::new(0, 0, 3))];
            both.sort_by_key(|(kind, _)| *kind != first);
            for (kind, at) in both {
                let mut animal = Animal::at(kind, center(middle + at));
                animal.food = 0.4;
                sim.entities.animals.push(animal);
            }
            // Out of the way.
            sim.entities.me.player.pos = center(middle + IVec3::Y * 40);
            let mut fought = false;
            let fed = until(&mut sim, 90.0, |sim| {
                let salamander = sim.entities.animals.iter().find(|a| a.kind == Kind::Salamander).unwrap();
                fought |= salamander.health < Kind::Salamander.health();
                salamander.food > 0.5
            });
            assert!(fed && fought, "{first:?} first, fed: {fed}, fought: {fought}");
        }
    }

    #[test]
    fn a_hungry_spider_comes_to_where_others_fight_and_eats_one() {
        // Whether it has its turn before they do, or after.
        for spider_at in [0, 2] {
            let (mut sim, middle) = hall(9);
            let mut all = vec![
                Animal::at(Kind::Salamander, center(middle + IVec3::new(5, 0, 7))),
                Animal::at(Kind::Beetle, center(middle + IVec3::new(7, 0, 7))),
            ];
            all[0].food = 0.4;
            all.insert(spider_at, Animal::at(Kind::CaveSpider, center(middle - IVec3::X * 8)));
            all[spider_at].food = 0.4;
            sim.entities.animals.extend(all);
            // Out of the way.
            sim.entities.me.player.pos = center(middle + IVec3::Y * 40);
            let spider = |sim: &Sim| sim.entities.animals.iter().find(|a| a.kind == Kind::CaveSpider).unwrap().clone();
            let bitten = until(&mut sim, 60.0, |sim| {
                sim.entities.animals.iter().any(|a| a.kind == Kind::Beetle && a.health < Kind::Beetle.health())
            });
            assert!(bitten && !spider(&sim).is_locked_on(), "the spider is number {spider_at}, bitten: {bitten}");
            sim.tick(&Input::default());
            assert!(spider(&sim).is_locked_on(), "the spider is number {spider_at}");
            assert!(until(&mut sim, 30.0, |sim| spider(sim).food > 0.4), "it eats one, as number {spider_at}");
        }
    }

    #[test]
    fn beetles_graze_on_fungi_and_those_grow_back_in_winter() {
        let mut sim = made::sim(1, 4);
        (sim.animals.spawning, sim.time) = (false, crate::climate::WINTER + DAY);
        let at =
            made::cave().floors(1, made::HILL.x - 64, made::HILL.y - 64, 128).find(|f| f.fungi).expect("some grow").at;
        sim.world.prepare(at.x, at.z);
        sim.entities.me.player.pos = center(at + IVec3::Y * 30);
        while !sim.world.is_settled() {
            sim.entities.me.player.pos = center(at + IVec3::Y * 30);
            sim.tick(&Input::default());
        }
        // Others may have eaten it before the land was loaded.
        sim.world.put(at, Block::CaveFungus);
        let mut beetle = Animal::at(Kind::Beetle, center(at));
        beetle.food = 0.3;
        sim.entities.animals.push(beetle);
        // A few bites, of which each lasts it for a twentieth of a day.
        assert!(until(&mut sim, 60.0, |sim| sim.entities.animals[0].food > 0.304));
        sim.entities.animals.clear();
        // It's so small that it leaves most of one.
        sim.world.lose_growth(at, false);
        assert_eq!(sim.world.at(at), Some(Block::Air));
        sim.world.let_grow(12.0);
        let others =
            (-24..24).flat_map(|x| (-24..24).flat_map(move |z| (-8..8).map(move |y| at + IVec3::new(x, y, z))));
        assert!(others.filter(|&p| sim.world.at(p) == Some(Block::CaveFungus)).count() > 0, "there are others");
    }
}
