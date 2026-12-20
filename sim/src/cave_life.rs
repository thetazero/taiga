//! What lives in caves, besides spiders. Fungi grow on the floors all year, from nothing. Giant beetles eat them, and bats
//! eat the gnats that live on them; and salamanders eat both. Spiders eat all of these: see `spiders`. How many there are is up to `ecology`, as for others.

use crate::animals::{Animal, BACK_OFF, Kind, Quarry, Random, SEES_PREY};
use crate::body::GAP;
use crate::ecology::would_hunt;
use crate::hands::march;
use crate::senses::Creature;
use crate::{Block, Point, Sim, TICK, World};
use glam::{IVec3, Vec2, Vec3};
use std::f32::consts::TAU;

pub(crate) const KILLED_BY_BEETLE: &str = "A giant beetle killed you.";
/// How much health the bite of a beetle takes.
pub(crate) const BEETLE_BITE: f32 = 9.0;

/// How far bats fly at a time, in blocks, and how many ways they look for somewhere to hang.
const FLIES: (f32, f32) = (5.0, 22.0);
const LOOKS: u32 = 24;
/// How far to a side of straight away from what scared it one flies, in radians.
const ASIDE: f32 = 1.2;
/// How high a ceiling may be over where they look, in blocks.
const HIGHEST: i32 = 28;
/// How many seconds they hang in one place while they're out for gnats, and while they rest.
const HANGS: (f32, f32) = (1.0, 6.0);
const RESTS: (f32, f32) = (60.0, 240.0);
/// How many seconds it takes one that flew into a web to get loose, about.
const STRUGGLES: f32 = 60.0;
/// Seconds until one that found no way looks again.
const LOOKS_AGAIN: f32 = 2.0;
/// How far from where it was it may turn up, in blocks.
const ABOUT: i32 = 3;

impl Kind {
    /// Those that never leave caves, but for spiders, which have their nests.
    pub(crate) const IN_CAVES: [Kind; 3] = [Kind::Bat, Kind::Beetle, Kind::Salamander];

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
            self.previous_pos = self.pos;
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

    /// Somewhere else under the ceiling of a cave, and away from something if need be.
    fn perch(&self, from: Point, away_from: Option<Point>, random: &mut Random) -> Option<IVec3> {
        (0..LOOKS).find_map(|_| {
            let angle = match away_from {
                Some(danger) => from.angle_from(danger) + random.between(-ASIDE, ASIDE),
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

impl Sim {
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
        let danger = bat.hears_any(threats, bat.hears()).map(|c| c.pos);
        let danger = danger.or((bat.fear > 0.0).then_some(bat.flees_from));
        bat.until_flight -= TICK;
        bat.fear -= TICK;
        let restless = bat.until_flight <= 0.0 || !hangs && bat.on_ground;
        let looks = danger.is_some() || restless;
        // After it found none, it waits.
        bat.until_turn -= TICK;
        if looks && bat.until_turn <= 0.0 {
            let random = &mut self.animals.random;
            let perch = self.world.perch(bat.middle(), danger, random);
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
        bat.previous_pos = bat.pos;
        bat.since_hit += TICK;
        (bat.velocity, bat.airborne) = (Vec3::ZERO, 0.0);
    }

    /// It grazes on fungi, and minds nobody until it's hurt. Returns which animal it bit, if it did.
    pub(crate) fn tick_beetle(&mut self, beetle: &mut Animal, others: &[Creature]) -> Option<usize> {
        beetle.fear -= TICK;
        let foe = self.watch_foe(beetle, others);
        if beetle.foe.is_some() {
            return self.fight(beetle, foe, None, &[]);
        }
        beetle.fear = 0.0;
        self.tick_prey(beetle, &[]);
        None
    }

    /// It runs from what's bigger, and hunts when it's hungry. Returns which animal it bit, if it did.
    pub(crate) fn tick_salamander(
        &mut self,
        salamander: &mut Animal,
        threats: &[Creature],
        prey: &[(usize, Point)],
    ) -> Option<usize> {
        salamander.until_attack -= TICK;
        let is_calm = salamander.fear <= 0.0 && salamander.hears_any(threats, salamander.hears()).is_none();
        if is_calm && !salamander.is_young() && would_hunt(salamander.kind, salamander.food, self.time) {
            // Those on a high ceiling it can't get at.
            let low = |at: Point| {
                (1..=2).any(|y| self.world.at(at.floor().as_ivec3() - IVec3::Y * y).is_some_and(Block::is_solid))
            };
            let prey: Vec<_> = prey.iter().copied().filter(|p| low(p.1)).collect();
            if let Some((i, at)) = self.prey_in_reach(salamander, &prey, SEES_PREY) {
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
        self.tick_prey(salamander, threats);
        None
    }

    /// One that lives in a cave near the players, if that's loaded, and none of them would see it turn up.
    pub(crate) fn cave_comes(&mut self, like: &Animal) -> Option<Animal> {
        let (x, z) = (like.pos.x.floor() as i32 - ABOUT, like.pos.z.floor() as i32 - ABOUT);
        let floors = self.world.land.terrain.cave_floors(x, z, 2 * ABOUT + 1);
        let random = &mut self.animals.random;
        let floor = floors.get((random.next() * floors.len() as f32) as usize)?.at;
        let yaw = random.between(0.0, TAU);
        // It may have been filled in, or dug away.
        let is_open = !self.world.stops_birds(floor) && self.world.stops_birds(floor - IVec3::Y);
        let cell = if like.kind == Kind::Bat { self.world.ceiling(floor + IVec3::Y)? } else { floor };
        let mut new = Animal::at(like.kind, cell.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
        (new.life, new.yaw, new.heading) = (like.life, yaw, yaw);
        if like.kind == Kind::Bat {
            new.pos = new.hung_in(cell) + Vec3::Y * GAP;
            new.previous_pos = new.pos;
        }
        // Not in a pit, where it'd starve.
        let gets_about = || like.kind.flies() || new.gets_about(&self.world);
        let fits = is_open && new.body().touched(&self.world).is_empty() && gets_about();
        (fits && !self.would_see(new.middle())).then_some(new)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::body::cells_between;
    use crate::{DAY, Input, made};

    /// An empty hall in stone, 4 high, with the player in one corner of it. Returns the middle of its floor.
    fn hall(reach: i32) -> (Sim, IVec3) {
        let mut sim = made::sim(1, 3);
        sim.animals.spawning = false;
        (sim.collapses, sim.flows, sim.time) = (false, false, DAY / 2.0);
        while !sim.world.is_settled() {
            sim.tick(&Input::default());
        }
        let middle = sim.player.pos.floor().as_ivec3().with_y(20);
        for p in cells_between(middle - reach - 3, middle + reach + 3) {
            let off = p - middle;
            let is_open = off.x.abs() <= reach && off.z.abs() <= reach && (0..4).contains(&off.y);
            sim.world.set(p, if is_open { Block::Air } else { Block::Stone });
        }
        sim.player.pos = center(middle - IVec3::new(reach, 0, reach));
        (sim, middle)
    }

    fn center(p: IVec3) -> Point {
        Point::from(p.as_vec3() + Vec3::new(0.5, 0.001, 0.5))
    }

    fn until(sim: &mut Sim, seconds: f32, mut done: impl FnMut(&mut Sim) -> bool) -> bool {
        (0..(seconds / TICK) as u32).any(|_| {
            (sim.vitals.food, sim.vitals.warmth) = (100.0, 100.0);
            sim.tick(&Input::default());
            done(sim)
        })
    }

    #[test]
    fn none_turns_up_in_a_pit_or_under_the_sky() {
        let (mut sim, middle) = hall(9);
        let pit = middle - IVec3::Y * 3;
        cells_between(pit, middle - IVec3::Y).for_each(|p| sim.world.set(p, Block::Air));
        let gets_about = |p: IVec3| Animal::at(Kind::Beetle, center(p)).gets_about(&sim.world);
        assert!(gets_about(middle + IVec3::X * 3) && !gets_about(pit));
        // Nothing is left of the hall but a niche.
        let sky = cells_between(middle - IVec3::new(9, 0, 9), middle + IVec3::new(9, 150, 8));
        sky.for_each(|p| sim.world.set(p, Block::Air));
        let gets_about = |kind: Kind| Animal::at(kind, center(middle + IVec3::Z * 9)).gets_about(&sim.world);
        assert!(gets_about(Kind::Hare) && !gets_about(Kind::Beetle));
    }

    #[test]
    fn bats_hang_from_ceilings_and_fly_off_to_others() {
        let (mut sim, middle) = hall(9);
        let mut bat = Animal::at(Kind::Bat, center(middle));
        bat.food = 0.9;
        sim.animals.all.push(bat);
        let hangs = |sim: &mut Sim| sim.animals.all[0].hangs_upside_down(&sim.world);
        assert!(until(&mut sim, 20.0, hangs), "it's on the floor");
        let there = sim.animals.all[0].pos;
        assert!(there.y > middle.y as f32 + 3.0);
        // By day, nothing but someone near makes it leave.
        assert!(!until(&mut sim, 3.0, |sim| sim.animals.all[0].flight.is_some()));
        sim.player.pos = there.with_y(middle.y as f32 + 0.001);
        let runs = Input { walk: glam::Vec2::Y, run: true, ..Input::default() };
        let leaves = (0..60).any(|_| {
            sim.tick(&runs);
            sim.animals.all[0].flight.is_some()
        });
        assert!(leaves, "it sleeps on");
        sim.player.pos = center(middle - IVec3::new(9, 0, 9));
        assert!(until(&mut sim, 20.0, hangs));
        assert!(sim.animals.all[0].pos.distance(there) > 2.0);
    }

    #[test]
    fn a_web_holds_a_bat_that_flies_into_it_until_it_gets_loose() {
        let (mut sim, middle) = hall(9);
        for y in 0..4 {
            (-9..=9).for_each(|z| sim.world.set(middle + IVec3::new(3, y, z), Block::Web));
        }
        sim.animals.all.push(Animal::at(Kind::Bat, center(middle + IVec3::Y * 2)));
        let mut bat = sim.animals.all[0].clone();
        assert!(sim.fly_to(&mut bat, center(middle + IVec3::new(7, 2, 0)), 5.0, false));
        sim.animals.all[0] = bat;
        let is_caught = |sim: &mut Sim| {
            let bat = &sim.animals.all[0];
            bat.flight.is_none() && sim.world.is_webbed(&bat.body())
        };
        assert!(until(&mut sim, 5.0, is_caught), "it flew through");
        let there = sim.animals.all[0].pos;
        assert!(until(&mut sim, 10.0 * STRUGGLES, |sim| !is_caught(sim)));
        assert!(sim.animals.all[0].pos.distance(there) < 1.0);
        assert!(until(&mut sim, 20.0, |sim| !sim.world.is_webbed(&sim.animals.all[0].body())));
    }

    #[test]
    fn beetles_only_fight_those_that_hurt_them() {
        let (mut sim, middle) = hall(4);
        sim.player.pos = center(middle - IVec3::X);
        sim.animals.all.push(Animal::at(Kind::Beetle, center(middle + IVec3::X)));
        assert!(!until(&mut sim, 5.0, |sim| sim.vitals.health < 100.0 || sim.animals.all[0].foe.is_some()));
        sim.hurt_as_player(0, 5.0, Vec3::X);
        assert!(until(&mut sim, 10.0, |sim| sim.vitals.health < 100.0));
    }

    #[test]
    fn a_hungry_salamander_hunts_a_beetle_which_fights_back() {
        let (mut sim, middle) = hall(4);
        for (kind, at) in [(Kind::Beetle, IVec3::new(3, 0, 3)), (Kind::Salamander, IVec3::new(0, 0, 3))] {
            let mut animal = Animal::at(kind, center(middle + at));
            animal.food = 0.4;
            sim.animals.all.push(animal);
        }
        // Out of the way.
        sim.player.pos = center(middle + IVec3::Y * 40);
        let mut fought = false;
        let fed = until(&mut sim, 90.0, |sim| {
            let salamander = sim.animals.all.iter().find(|a| a.kind == Kind::Salamander).unwrap();
            fought |= salamander.health < Kind::Salamander.health();
            salamander.food > 0.8
        });
        assert!(fed && fought, "fed: {fed}, fought: {fought}");
    }

    #[test]
    fn beetles_graze_on_fungi_and_those_grow_back_in_winter() {
        let mut sim = made::sim(1, 4);
        (sim.animals.spawning, sim.time) = (false, crate::climate::WINTER + DAY);
        let floors = sim.world.land.terrain.cave_floors(made::HILL.x - 64, made::HILL.y - 64, 128);
        let at = floors.iter().find(|f| f.fungi).expect("some grow in there").at;
        sim.world.prepare(at.x, at.z);
        sim.player.pos = center(at + IVec3::Y * 30);
        while !sim.world.is_settled() {
            sim.player.pos = center(at + IVec3::Y * 30);
            sim.tick(&Input::default());
        }
        let mut beetle = Animal::at(Kind::Beetle, center(at));
        beetle.food = 0.3;
        sim.animals.all.push(beetle);
        assert_eq!(sim.world.at(at), Some(Block::CaveFungus));
        assert!(until(&mut sim, 60.0, |sim| sim.world.at(at) == Some(Block::Air)));
        assert!(sim.animals.all[0].food > 0.3);
        sim.animals.all.clear();
        sim.world.time += 4.0 * DAY;
        (0..1000).for_each(|_| sim.world.tick_forage());
        assert_eq!(sim.world.at(at), Some(Block::CaveFungus));
    }
}
