//! Teams of tame animals that pull a sled, each by its own rope. Whoever sits on the seat at its front drives them: they go
//! where the driver walks, by where they look, in pairs ahead of the sled, and all of them only as fast as the slowest.
//! When the driver runs, they gallop, until one is out of breath. They share its weight by how strong they are.
//!
//! Any tame one that's grown can pull, except birds. How well it does comes from its weight, how tall it is, and how fast
//! it can run, so nothing has to be added here for one that gets tamable. Without a driver, each does as it would alone,
//! and the others keep up with where that has the sled go.

use crate::animals::Animal;
use crate::heading::{self, angle};
use crate::riding::{RESTS, TIRES};
use crate::sleds::{Puller, Sled};
use crate::{Input, Sim, TICK, Turn};
use glam::{Quat, Vec3};

/// How strong a player is next to others who pull the same: the measure of it.
pub(crate) const PLAYER_PULLS: f32 = 1.0;
/// How many times as strong as a person an animal is for what it weighs: a deer 5 times.
const STRENGTH: f32 = 0.5;
/// How fast one that's a block tall trots, in blocks per second: longer legs take longer strides, by the root of that.
const STRIDES: f32 = 5.3;
/// Never faster than this much of what it can run.
const TROTS: f32 = 0.75;
/// How much faster it gallops than it trots.
const GALLOPS: f32 = 1.35;
/// How far a pair is from the middle, to either side, in blocks.
const ASIDE: f32 = 0.75;
/// How far to the side they can be driven at once, in radians, so that they turn the sled in a bend, rather than run into it.
const BENDS: f32 = 1.0;
/// How fast each gets back to its place in the team, per second and block that it's off, and how far off slows them all.
const CATCHES_UP: f32 = 2.5;
const OFF: f32 = 1.5;
/// How much of their speed is left for the others then.
const WAITS: f32 = 0.25;
/// How far past the end of its rope one is when it goes after a sled that others pull, in blocks.
const LAGS: f32 = 0.4;

impl Animal {
    /// Whether it can be harnessed to a sled.
    pub(crate) fn can_pull(&self) -> bool {
        self.life.tame && !self.kind.flies() && !self.is_young() && !self.is_dead()
    }

    /// How many times what a person can pull it does.
    pub(crate) fn strength(&self) -> f32 {
        STRENGTH * self.weight()
    }

    /// How fast it trots, in harness or with a rider, before what it hauls slows it, in blocks per second.
    pub(crate) fn trots(&self) -> f32 {
        trots(self.size().1, self.speed())
    }

    /// The same when it gallops.
    pub(crate) fn gallops(&self) -> f32 {
        gallops(self.size().1, self.speed())
    }
}

/// How fast one trots that's this tall and runs that fast.
fn trots(height: f32, speed: f32) -> f32 {
    (STRIDES * height.sqrt()).min(TROTS * speed)
}

fn gallops(height: f32, speed: f32) -> f32 {
    (GALLOPS * STRIDES * height.sqrt()).min(speed)
}

/// Which way a team goes that pulls a sled that faces one way, if it's to go another. Both are one long.
fn bends(facing: Vec3, wanted: Vec3) -> Vec3 {
    let by = angle(heading::yaw(wanted) - heading::yaw(facing));
    Quat::from_rotation_y(-by.clamp(-BENDS, BENDS)) * facing
}

/// How much of its speed a team has left if one is this far from its place.
fn waits(off: f32) -> f32 {
    (1.0 + (1.0 - off / OFF).min(0.0)).clamp(WAITS, 1.0)
}

/// Where the one that's `i`th of `count` in a team is from the sled, if that goes a way that's one long, and its rope is as
/// long as this.
fn place((i, count): (usize, usize), rope: f32, way: Vec3) -> Vec3 {
    let is_alone = i.is_multiple_of(2) && i + 1 == count;
    let aside = if is_alone { 0.0 } else { ASIDE * if i.is_multiple_of(2) { -1.0 } else { 1.0 } };
    way * (rope * rope - aside * aside).sqrt() + way.cross(Vec3::Y) * aside
}

impl Sim {
    /// How strong all who pull a sled are together.
    pub(crate) fn team_strength(&self, sled: &Sled) -> f32 {
        let strength = |who: &Puller| match who {
            Puller::Player(_) => PLAYER_PULLS,
            Puller::Animal(id) => {
                self.entities.animals.iter().find(|a| a.life.id == *id).map_or(0.0, |animal| animal.strength())
            }
        };
        sled.ropes.iter().map(strength).sum::<f32>().max(f32::MIN_POSITIVE)
    }

    /// Teams go where their drivers want, but for those of them that are `ridden`. Returns the `Life::id`s of all that did.
    pub(crate) fn drive_teams(&mut self, ridden: &[u32]) -> Vec<u32> {
        let driven: Vec<_> = (0..self.entities.sleds.len()).flat_map(|i| self.drive_team(i, ridden)).collect();
        // The others in harness get their breath back, of whatever kind they are.
        for animal in self.entities.animals.iter_mut().filter(|animal| animal.pull.is_some()) {
            if !driven.contains(&animal.life.id) && !ridden.contains(&animal.life.id) {
                animal.breathe(RESTS * TICK);
            }
        }
        driven
    }

    fn drive_team(&mut self, i: usize, ridden: &[u32]) -> Vec<u32> {
        let sled = &self.entities.sleds[i];
        let driver = sled.rider.filter(|_| sled.seat).and_then(|id| self.someone(id)).filter(|who| who.is_up);
        let Some((input, wanted)) = driver.map(|who| (*who.input, who.player.heads(who.input.walk))) else {
            return Vec::new();
        };
        if wanted == Vec3::ZERO || self.world.at(sled.cell()).is_none() {
            return Vec::new();
        }
        let way = bends(sled.facing(), wanted.normalize());
        let ids: Vec<_> = sled.team().collect();
        let find = |id: &u32| self.entities.animals.iter().position(|a| a.life.id == *id && a.can_pull());
        // Which of `entities.animals`, and how far it is from its place.
        let team: Vec<_> = ids
            .iter()
            .enumerate()
            .filter(|(_, id)| !ridden.contains(id))
            .filter_map(|(n, id)| {
                let animal = find(id)?;
                let place = sled.pos + place((n, ids.len()), sled.rope(Puller::Animal(*id)), way);
                Some((animal, (place - self.entities.animals[animal].pos).with_y(0.0)))
            })
            .collect();
        let speed = self.team_speed(team.iter().map(|t| t.0), input) * wanted.length();
        let speed = speed * waits(team.iter().map(|t| t.1.length()).fold(0.0, f32::max));
        for &(a, off) in &team {
            let animal = &mut self.entities.animals[a];
            animal.breathe(if input.run { -TIRES } else { RESTS } * TICK);
            animal.be_led();
            let walked = animal.walked;
            let catches_up = (off * CATCHES_UP).clamp_length_max(animal.trots());
            animal.step(&self.around.world, way * speed + catches_up, true);
            // It decides again once nobody drives it.
            animal.goes_on = None;
            let animal = self.entities.animals[a].clone();
            self.hear_steps_of(&animal, walked);
        }
        team.into_iter().map(|(a, _)| self.entities.animals[a].life.id).collect()
    }

    /// How fast some of `entities.animals` go together: as the slowest.
    fn team_speed(&self, team: impl Iterator<Item = usize> + Clone, input: Input) -> f32 {
        let runs = input.run && team.clone().all(|a| self.entities.animals[a].stamina > 0.0);
        let speed = |a: usize| {
            let animal = &self.entities.animals[a];
            if runs { animal.gallops() } else { animal.trots() }
        };
        team.map(speed).fold(f32::INFINITY, f32::min)
    }
}

impl Turn<'_> {
    /// How an animal moves to keep up with a sled that others pull too, if that got too far from it.
    pub(crate) fn keeps_up(&self, animal: &Animal) -> Option<Vec3> {
        // Most have none.
        animal.pull?;
        let who = Puller::Animal(animal.life.id);
        let sled = self.entities.sleds.iter().find(|sled| sled.ropes.len() > 1 && sled.is_pulled_by(who))?;
        let to = (sled.pos - animal.pos).with_y(0.0);
        (to.length() > sled.rope(who) + LAGS).then(|| to.normalize() * animal.trots())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animals::Kind;
    use crate::player::WALK_SPEED;
    use crate::sleds::SledKind;
    use crate::young::Life;
    use crate::{Block, Item, TICK_RATE, load, made};
    use glam::{IVec3, Vec2};

    fn tame(kind: Kind) -> Animal {
        let mut animal = Animal::at(kind, Vec3::ZERO);
        (animal.life, animal.food) = (Life { tame: true, ..Life::aged(2.0) }, 1.0);
        animal
    }

    /// Someone who sits on a sled on packed snow, with a team ahead of it.
    fn driving(team: &[Kind], kind: SledKind) -> Sim {
        let mut sim = made::sim(1, 3);
        let p = sim.entities.me.player.pos.floor().as_ivec3();
        for (x, z) in (-14..=14).flat_map(|x| (-36..=6).map(move |z| (x, z))) {
            sim.world.set(p + IVec3::new(x, -1, z), Block::PackedSnow);
            (0..4).for_each(|y| sim.world.set(p + IVec3::new(x, y, z), Block::Air));
        }
        let mut sled =
            Sled { kind, seat: true, rider: Some(sim.entities.me.id), ..Sled::at(sim.entities.me.player.pos, 0.0) };
        sim.entities.animals.clear();
        for (i, kind) in team.iter().enumerate() {
            let mut animal = tame(*kind);
            animal.life.id = 70 + i as u32;
            sled.ropes.push(Puller::Animal(animal.life.id));
            let at = place((i, team.len()), sled.rope(sled.ropes[i]), Vec3::NEG_Z);
            (animal.pos, animal.previous_pos) = (sled.pos + at, sled.pos + at);
            sim.entities.animals.push(animal);
        }
        sim.entities.sleds.push(sled);
        (sim.entities.me.player.seated, sim.entities.me.player.yaw, sim.entities.me.player.pitch) = (true, 0.0, 0.0);
        sim
    }

    fn drive(sim: &mut Sim, yaw: f32, seconds: f32) -> Vec3 {
        let start = sim.entities.sleds[0].pos;
        for _ in 0..(seconds * TICK_RATE) as u32 {
            sim.entities.me.vitals.warmth = 100.0;
            sim.entities.me.player.yaw = yaw;
            sim.tick(&Input { walk: Vec2::Y, ..Input::default() });
        }
        sim.entities.sleds[0].pos - start
    }

    #[test]
    fn any_tame_grown_animal_but_a_bird_pulls() {
        for kind in Kind::ALL {
            assert_eq!(tame(kind).can_pull(), !kind.flies(), "{kind:?}");
        }
        for (is_tame, age) in [(false, 1000.0), (true, 1.0)] {
            let mut deer = tame(Kind::Deer);
            (deer.life.tame, deer.life.age) = (is_tame, age);
            assert!(!deer.can_pull(), "tame: {is_tame}, {age} days old");
        }
    }

    #[test]
    fn how_well_they_pull_comes_from_their_size_and_speed() {
        // A driver on a sled, on loose snow.
        let goes = |kind: Kind, pull: f32| tame(kind).trots() * load::hauling_speed(tame(kind).strength(), pull);
        let ridden = 3.0;
        let speeds = [Kind::Hare, Kind::Wolf, Kind::Sheep, Kind::Deer, Kind::Moose].map(|kind| goes(kind, ridden));
        assert!(speeds[0] < 0.8 * WALK_SPEED, "a hare is a bad idea: {speeds:?}");
        assert!(speeds[1..].iter().all(|&speed| speed > WALK_SPEED), "{speeds:?}");
        assert!(goes(Kind::Moose, 200.0) > 1.3 * goes(Kind::Deer, 200.0));
        for kind in Kind::ALL {
            let animal = tame(kind);
            assert!(animal.gallops() >= animal.trots(), "{kind:?}");
        }
    }

    #[test]
    fn they_turn_in_a_bend_and_wait_for_who_is_off() {
        assert!(bends(Vec3::NEG_Z, Vec3::NEG_Z).distance(Vec3::NEG_Z) < 1e-5);
        let right = bends(Vec3::NEG_Z, Vec3::X);
        assert!(right.x > 0.5 && right.z < -0.3, "{right}");
        // Around, rather than back over it.
        assert!(bends(Vec3::NEG_Z, Vec3::Z).z < 0.0);
        assert_eq!([0.0, OFF, 10.0].map(waits), [1.0, 1.0, WAITS]);
    }

    #[test]
    fn each_has_its_place_on_its_rope() {
        for (count, rope) in [(1, 2.3), (2, 2.3), (3, 4.7)] {
            let places: Vec<_> = (0..count).map(|i| place((i, count), rope, Vec3::NEG_Z)).collect();
            assert!(places.iter().all(|p| (p.length() - rope).abs() < 1e-4 && p.z < 0.0), "{places:?}");
        }
        assert_eq!(place((0, 1), 2.3, Vec3::NEG_Z).x, 0.0);
        assert!(place((0, 2), 2.3, Vec3::NEG_Z).x < 0.0 && place((1, 2), 2.3, Vec3::NEG_Z).x > 0.0);
    }

    #[test]
    fn a_team_goes_where_its_driver_wants_and_stays_together() {
        let mut sim = driving(&[Kind::Deer, Kind::Wolf, Kind::Sheep], SledKind::BigSled);
        let went = drive(&mut sim, 0.0, 3.0);
        assert!(went.z < -3.0 * WALK_SPEED * 0.8 && went.x.abs() < 0.5, "{went}");
        assert!(
            (sim.entities.me.player.pos - sim.entities.sleds[0].pos).with_y(0.0).length() < 1.5
                && sim.entities.me.player.seated
        );
        let went = drive(&mut sim, std::f32::consts::FRAC_PI_2, 2.0);
        assert!(went.x > 3.0, "to the right: {went}");
        assert_eq!(sim.entities.sleds[0].ropes.len(), 3, "nobody is lost");
        let apart = sim.entities.animals[0].pos.distance(sim.entities.animals[1].pos);
        assert!(apart > 0.8, "{apart}");
        // They stop when nobody drives them on.
        (0..TICK_RATE as u32).for_each(|_| sim.tick(&Input::default()));
        let stood = sim.entities.sleds[0].pos;
        (0..TICK_RATE as u32).for_each(|_| sim.tick(&Input::default()));
        assert!(sim.entities.sleds[0].pos.distance(stood) < 0.1);
    }

    #[test]
    fn more_of_them_pull_a_heavy_sled_faster() {
        let [one, four] = [1, 4].map(|count| {
            let mut sim = driving(&[Kind::Deer; 4][..count], SledKind::Sled);
            // As much as a few thousand kg.
            sim.entities.sleds[0].crates[2] = crate::sleds::Loaded::of(Block::Crate);
            let mut stored = crate::food::Stored::new(Item::Block(Block::Stone));
            stored.pile.add(crate::food::Batch { rot: 0.0, count: 2000 });
            sim.entities.sleds[0].crates[2].as_mut().unwrap().stored = Some(stored);
            -drive(&mut sim, 0.0, 2.0).z
        });
        assert!(four > 1.5 * one, "{four} and {one}");
    }

    #[test]
    fn a_team_that_cannot_get_on_keeps_its_ropes() {
        let mut sim = driving(&[Kind::Deer; 2], SledKind::Sled);
        let p = sim.entities.sleds[0].pos.floor().as_ivec3();
        for (x, y) in (-14..=14).flat_map(|x| (0..4).map(move |y| (x, y))) {
            sim.world.set(p + IVec3::new(x, y, -8), Block::Stone);
        }
        drive(&mut sim, 0.0, 4.0);
        assert_eq!(sim.entities.sleds[0].ropes.len(), 2);
    }

    #[test]
    fn whoever_is_in_harness_waits_with_the_sled() {
        for kind in [Kind::Deer, Kind::Wolf] {
            // At noon, and at midnight.
            for day in [1.5, 2.0] {
                let mut sim = driving(&[kind], SledKind::Sled);
                sim.time = day * crate::DAY;
                let start = sim.entities.animals[0].pos;
                (0..5 * TICK_RATE as u32).for_each(|_| sim.tick(&Input::default()));
                assert!(sim.entities.animals[0].pos.distance(start) < 1.0, "{kind:?} on day {day}");
                assert_eq!(sim.entities.sleds[0].ropes.len(), 1);
            }
        }
    }

    #[test]
    fn all_get_their_breath_back_as_they_wait() {
        let mut sim = driving(&[Kind::Deer, Kind::Wolf], SledKind::Sled);
        sim.tick(&Input::default());
        sim.entities.animals.iter_mut().for_each(|animal| animal.stamina = 0.0);
        (0..2 * TICK_RATE as u32).for_each(|_| sim.tick(&Input::default()));
        for animal in &sim.entities.animals {
            assert!((animal.stamina - 2.0 * RESTS).abs() < 0.05, "{:?} {}", animal.kind, animal.stamina);
        }
    }

    #[test]
    fn the_rest_of_a_team_stay_calm_as_the_first_one_leaves() {
        // Animals look at each other only every few ticks, and it may be any of those.
        for wait in 0..3 {
            let mut sim = driving(&[Kind::Deer, Kind::Deer, Kind::Wolf, Kind::Deer], SledKind::Sled);
            sim.time = 1.5 * crate::DAY;
            (0..6 + wait).for_each(|_| sim.tick(&Input::default()));
            // Both of these stay in their rows.
            let deer =
                |sim: &Sim| [71, 73].map(|id| sim.entities.animals.iter().find(|a| a.life.id == id).unwrap().pos);
            let before = deer(&sim);
            sim.entities.sleds[0].lose_rope(Puller::Animal(70));
            (0..TICK_RATE as u32).for_each(|_| sim.tick(&Input::default()));
            for (now, before) in deer(&sim).into_iter().zip(before) {
                assert!(now.distance(before) < 0.5, "{wait}: {}", now.distance(before));
            }
        }
    }

    #[test]
    fn one_in_harness_leaves_the_water_to_sleep() {
        let mut sim = driving(&[Kind::Deer], SledKind::Sled);
        sim.time = 2.0 * crate::DAY;
        let p = sim.entities.animals[0].pos.floor().as_ivec3();
        for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
            sim.world.set(p + IVec3::new(x, -2, z), Block::Stone);
            sim.world.set(p + IVec3::new(x, -1, z), Block::Water);
        }
        let deer = &mut sim.entities.animals[0];
        deer.pos = deer.pos + Vec3::NEG_Y;
        deer.hold_still();
        let is_dry = |sim: &Sim| {
            let pos = sim.entities.animals[0].pos;
            !sim.world.reaches_water(pos.floor().as_ivec3(), pos.y)
        };
        assert!(!is_dry(&sim));
        let sleeps = (0..40 * TICK_RATE as u32).any(|_| {
            sim.tick(&Input::default());
            sim.entities.animals[0].asleep
        });
        assert!(sleeps && is_dry(&sim));
    }

    #[test]
    fn a_sheep_is_shorn_in_harness() {
        let mut sim = driving(&[Kind::Sheep], SledKind::Sled);
        sim.entities.sleds[0].rider = None;
        sim.entities.me.player.seated = false;
        let at = sim.entities.animals[0].pos;
        sim.entities.me.player.pos = at + Vec3::X * 1.8;
        sim.entities.me.player.look_at(sim.entities.animals[0].middle());
        assert!(matches!(sim.click_on_animal(), Some(crate::tame::AnimalClick::Harness(..))));
        sim.entities.me.inventory.add(Item::Shears, 1);
        assert_eq!(sim.click_on_animal(), Some(crate::tame::AnimalClick::Shear(0)));
    }

    #[test]
    fn who_pulls_with_another_keeps_up_with_it() {
        let mut sim = driving(&[Kind::Deer; 2], SledKind::Sled);
        sim.entities.sleds[0].rider = None;
        sim.entities.me.player.seated = false;
        sim.tick_sleds();
        let keeps_up = |sim: &mut Sim| {
            let (deer, turn) = sim.turn_of(0);
            turn.keeps_up(deer)
        };
        assert_eq!(keeps_up(&mut sim), None);
        sim.entities.animals[0].pos += Vec3::NEG_Z * 1.5;
        let back = keeps_up(&mut sim).expect("it's too far off");
        assert!(back.z > 0.0, "{back}");
    }
}
