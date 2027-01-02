//! A grown moose kicks whoever hurts it up close. It goes for a player or a bear just until it got a kick in, and then runs
//! on. Wolves would only come after it, so it stands and keeps kicking them until they leave it alone. If someone rides it,
//! or it's in harness, it goes where it's led, but still kicks. Shot from afar, it just runs, as calves always do.

use crate::animals::{Animal, Kind, bites_through};
use crate::damage::{Actor, By, Harm};
use crate::dragons::{Attack, Strike, damage, reach};
use crate::paths::{Aim, Through};
use crate::places::PlaceSet;
use crate::senses::Creature;
use crate::{Point, TICK, Turn};
use glam::{Mat3, Vec3};

/// How close whoever hurts it has to be for it to kick back, in blocks. A spear in hand reaches 4.
const CLOSE: f32 = 5.0;
/// For how many seconds it tries to kick someone before it runs, and how long it stands against wolves after each bite.
const TRIES: f32 = 2.0;
const STANDS: f32 = 20.0;
/// How far off wolves have to be to leave it alone, in blocks.
const LEFT_ALONE: f32 = 8.0;
/// How hard it shoves whom it kicks: away, and up, in blocks per second.
const SHOVES: (f32, f32) = (5.0, 3.0);

/// For how many seconds it's out to kick who hurt it from this far away, if it is at all.
fn is_out_for(far: f32, is_wolf: bool) -> Option<f32> {
    (far < CLOSE).then_some(if is_wolf { STANDS } else { TRIES })
}

impl Animal {
    fn kicks(&self) -> bool {
        self.kind == Kind::Moose && !self.is_young()
    }

    /// It was just hurt from here, and may want to kick who did it.
    pub(crate) fn resent(&mut self, by: &By, from: Point) {
        if !self.kicks() {
            return;
        }
        let Some(who) = by.who() else {
            // It's a fire: it gets out of that first.
            self.foe = None;
            return;
        };
        let is_wolf = matches!(by, By::Animal(biter) if biter.kind == Kind::Wolf);
        if let Some(seconds) = is_out_for(from.distance(self.pos), is_wolf) {
            self.anger_at(who, from, seconds);
        }
    }

    /// A kick goes on for a tick, whatever else it does.
    pub(crate) fn kick_on(&mut self) {
        if !self.kicks() {
            return;
        }
        self.until_attack -= TICK;
        let lasts = Strike::Kick.times().0;
        self.attack = self.attack.map(|a| Attack { time: a.time + TICK, ..a }).filter(|a| a.time < lasts);
    }
}

impl Turn<'_> {
    /// Whom a moose is out to kick now, of some that may have hurt it. Of wolves, that's the
    /// nearest that it gets at, whichever bit it.
    pub(crate) fn to_kick(&self, moose: &mut Animal, others: &[Creature]) -> Option<Creature> {
        let mut foe = moose.foe.filter(|_| moose.kicks())?;
        foe.left -= moose.since_it_decided();
        let is_near = |c: &Creature| c.pos.distance(moose.pos) < LEFT_ALONE;
        let hurt_it = others.iter().find(|c| c.who == foe.who && c.kind != Some(Kind::Wolf)).copied();
        let is_wolf = |c: &Creature| c.kind == Some(Kind::Wolf) && (!c.tame || c.who == foe.who);
        let in_reach = || moose.nearest(others, |c| is_wolf(c) && self.gets_at_to_kick(moose, c));
        let nearest = || in_reach().or_else(|| moose.nearest(others, is_wolf));
        let there = hurt_it.or_else(nearest).filter(|c| foe.left > 0.0 && is_near(c));
        moose.foe = there.map(|_| foe);
        there
    }

    fn gets_at_to_kick(&self, moose: &Animal, foe: &Creature) -> bool {
        let from = moose.middle();
        let at = foe.as_player().and_then(|id| self.entities.me.someone(id)).map_or(foe.seen_at, |p| p.nearest(from));
        from.distance(at) < reach(Strike::Kick, 1.0) && bites_through(&self.world, from, at)
    }

    /// Kick someone, if they're in reach, and it's ready to. Returns whether it did.
    pub(crate) fn kick(&mut self, moose: &mut Animal, foe: &Creature) -> bool {
        if moose.until_attack > 0.0 || moose.staggers() || !self.gets_at_to_kick(moose, foe) {
            return false;
        }
        let way = (foe.pos - moose.pos).with_y(0.0).normalize_or_zero();
        // As seen from it, whose front is at -z, so that it goes on with the same leg as it turns.
        let seen = Mat3::from_rotation_y(moose.yaw) * way;
        moose.attack = Some(Attack { strike: Strike::Kick, time: 0.0, way: seen });
        moose.until_attack = Strike::Kick.times().2;
        let kick = Harm::bite(damage(Strike::Kick, 1.0), way * SHOVES.0 + Vec3::Y * SHOVES.1);
        self.hurt(Actor::Animal(moose), foe.who, kick);
        if foe.kind != Some(Kind::Wolf) {
            moose.foe = None;
        }
        true
    }

    /// A moose that's out to kick someone does nothing else.
    pub(crate) fn tick_kicks(&mut self, moose: &mut Animal, foe: &Creature) {
        (moose.asleep, moose.is_idle, moose.skipped, moose.doing) = (false, false, 0, None);
        let kicked = self.kick(moose, foe);
        let wanted = if kicked || foe.kind == Some(Kind::Wolf) {
            // Not while it kicks.
            if moose.attack.is_none() {
                moose.turn_to((foe.pos - moose.pos).with_y(0.0));
            }
            Vec3::ZERO
        } else {
            self.charge(moose, foe)
        };
        moose.step(&self.world, wanted, moose.hops);
    }

    /// Go up to someone: how it moves. It gives up on them if it can't get there.
    fn charge(&self, moose: &mut Animal, foe: &Creature) -> Vec3 {
        let goal = || PlaceSet::from_iter([self.world.cell_under(foe.pos)]);
        let gets_there = self.finds_way(moose, Aim::Foe, (Through::Nothing, false), goal);
        if gets_there == Some(false) {
            moose.foe = None;
        }
        if gets_there == Some(true) && moose.next_to(Aim::Foe).is_none() {
            // They stepped on since it looked for the way.
            return (foe.pos - moose.pos).with_y(0.0).normalize_or_zero() * moose.speed();
        }
        moose.walk(&self.world, moose.speed())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Sim;
    use crate::death::Hazard;
    use crate::senses::Who;
    use crate::{Input, made};

    /// A moose on flat ground, calm and awake, with the player this far from it.
    fn beside(far: f32) -> Sim {
        let mut sim = made::sim(1, 1);
        (sim.animals.spawning, sim.time) = (false, 1.5 * crate::DAY);
        let at = sim.world.prepare(0, 0);
        sim.entities.me.player.pos = at + Vec3::X * far;
        sim.entities.animals = vec![Animal::at(Kind::Moose, at)].into();
        sim
    }

    fn hit(sim: &mut Sim) {
        let (by, harm) = (sim.entities.me.id, Harm::weapon(5.0, sim.entities.me.player.pos, Vec3::NEG_X));
        let moose = Who::Animal(sim.entities.animals[0].id);
        sim.turn().hurt(Actor::Player(by), moose, harm);
    }

    fn bitten_by(sim: &mut Sim, kind: Kind, at: Vec3) {
        let mut hunter = Animal::at(kind, sim.entities.animals[0].pos + at);
        hunter.id = 77;
        let moose = Who::Animal(sim.entities.animals[0].id);
        sim.turn().hurt(Actor::Animal(&mut hunter), moose, Harm::bite(5.0, Vec3::ZERO));
        sim.entities.animals.push(hunter);
    }

    /// Whom it kicks right now, of the player and the animals beside it.
    fn kicks(sim: &mut Sim) -> Option<Who> {
        let mut others: Vec<_> = sim.those_up().map(Creature::player).collect();
        others.extend(sim.entities.animals.iter().skip(1).map(Creature::animal));
        let (moose, mut turn) = sim.turn_of(0);
        let foe = turn.to_kick(moose, &others)?;
        turn.kick(moose, &foe).then(|| foe.who)
    }

    #[test]
    fn it_only_goes_for_those_up_close_and_stands_longer_against_wolves() {
        assert_eq!([4.0, 12.0].map(|far| is_out_for(far, false).is_some()), [true, false]);
        assert_eq!(is_out_for(12.0, true), None);
        assert!(is_out_for(1.0, true) > is_out_for(1.0, false));
    }

    #[test]
    fn it_kicks_a_player_once_for_each_blow_also_if_its_tame_and_stays_so() {
        for tame in [false, true] {
            let mut sim = beside(1.2);
            sim.entities.animals[0].life.tame = tame;
            assert_eq!(kicks(&mut sim), None, "nobody hurt it");
            hit(&mut sim);
            assert_eq!(kicks(&mut sim), Some(Who::Player(sim.entities.me.id)));
            assert!(sim.entities.animals[0].foe.is_none() && sim.entities.animals[0].fear > 0.0, "it runs on");
            assert_eq!(sim.entities.animals[0].life.tame, tame);
        }
    }

    #[test]
    fn it_only_runs_if_its_shot_and_so_do_calves_and_deer() {
        let angry = |far: f32, kind: Kind, age: f32| {
            let mut sim = beside(far);
            (sim.entities.animals[0].kind, sim.entities.animals[0].life.age) = (kind, age);
            hit(&mut sim);
            assert!(sim.entities.animals[0].fear > 0.0);
            sim.entities.animals[0].foe.is_some()
        };
        let grown = Animal::at(Kind::Moose, Vec3::ZERO).life.age;
        assert!(angry(1.2, Kind::Moose, grown));
        assert!(!angry(12.0, Kind::Moose, grown) && !angry(1.2, Kind::Moose, 1.0) && !angry(1.2, Kind::Deer, grown));
    }

    #[test]
    fn it_keeps_kicking_wolves_but_a_bear_only_once() {
        for (kind, stays) in [(Kind::Wolf, true), (Kind::Bear, false)] {
            let mut sim = beside(30.0);
            bitten_by(&mut sim, kind, Vec3::X * 1.2);
            assert_eq!(kicks(&mut sim), Some(Who::Animal(sim.entities.animals[1].id)), "{kind:?}");
            assert_eq!(kicks(&mut sim), None, "not twice at once");
            assert_eq!(sim.entities.animals[0].foe.is_some(), stays, "{kind:?}");
            sim.entities.animals[0].until_attack = 0.0;
            assert_eq!(kicks(&mut sim).is_some(), stays, "{kind:?}");
        }
    }

    #[test]
    fn it_kicks_with_the_same_leg_until_it_is_done_also_as_it_turns_away() {
        for (behind, sign) in [(false, -1.0), (true, 1.0)] {
            let mut sim = beside(1.2);
            let to = sim.entities.me.player.pos - sim.entities.animals[0].pos;
            sim.entities.animals[0].yaw = crate::heading::yaw(if behind { -to } else { to });
            hit(&mut sim);
            assert!(kicks(&mut sim).is_some());
            let way = |sim: &Sim| sim.entities.animals[0].attack.map(|a| a.way);
            let first = way(&sim).unwrap();
            assert!(first.z * sign > 0.9, "{first}");
            (0..15).for_each(|_| sim.tick(&Input::default()));
            assert_eq!(way(&sim), Some(first));
        }
    }

    #[test]
    fn it_kicks_the_nearest_wolf_also_if_the_one_that_bit_it_backs_off() {
        for far in [4.0, 12.0] {
            let mut sim = beside(30.0);
            bitten_by(&mut sim, Kind::Wolf, Vec3::X * 1.2);
            let at = sim.entities.animals[0].pos;
            sim.entities.animals[1].pos = at + Vec3::X * far;
            sim.entities.animals.push(Animal::at(Kind::Wolf, at + Vec3::Z * 1.2));
            assert_eq!(kicks(&mut sim), Some(Who::Animal(sim.entities.animals[2].id)), "{far}");
        }
    }

    #[test]
    fn it_kicks_the_wolf_that_it_gets_at_rather_than_a_nearer_one_behind_a_wall() {
        let mut sim = beside(30.0);
        bitten_by(&mut sim, Kind::Wolf, Vec3::X * 1.5);
        let at = sim.entities.animals[0].pos;
        sim.entities.animals.push(Animal::at(Kind::Wolf, at + Vec3::Z * 1.3));
        let wall = (at + Vec3::Z).floor().as_ivec3();
        (0..3).for_each(|y| sim.world.set(wall + glam::IVec3::Y * y, crate::Block::Stone));
        assert_eq!(kicks(&mut sim), Some(Who::Animal(sim.entities.animals[1].id)));
    }

    #[test]
    fn it_gets_over_a_low_wall_to_who_hit_it() {
        let mut sim = beside(4.0);
        let at = sim.entities.animals[0].pos.floor().as_ivec3();
        (-6..=6).for_each(|z| sim.world.set(at + glam::IVec3::new(2, 0, z), crate::Block::Stone));
        hit(&mut sim);
        assert!((0..120).any(|_| {
            sim.tick(&Input::default());
            sim.entities.me.player.health < 90.0
        }));
    }

    #[test]
    fn it_does_not_run_into_a_pit_in_front_of_who_hit_it() {
        let mut sim = beside(4.0);
        let start = sim.entities.animals[0].pos;
        let at = start.floor().as_ivec3();
        for (z, y) in (-3..=3).flat_map(|z| (1..=5).map(move |y| (z, y))) {
            (1..=2).for_each(|x| sim.world.set(at + glam::IVec3::new(x, -y, z), crate::Block::Air));
        }
        hit(&mut sim);
        for _ in 0..120 {
            sim.tick(&Input::default());
            assert!(sim.entities.animals[0].pos.y > start.y - 1.5);
        }
    }

    #[test]
    fn a_kick_does_not_have_a_wolf_bite_again_sooner() {
        let mut sim = beside(30.0);
        bitten_by(&mut sim, Kind::Wolf, Vec3::X * 1.2);
        sim.entities.animals[1].fear = 1.3;
        let wolf = Who::Animal(sim.entities.animals[1].id);
        let (moose, mut turn) = sim.turn_of(0);
        turn.hurt(Actor::Animal(moose), wolf, Harm::bite(damage(Strike::Kick, 1.0), Vec3::ZERO));
        assert_eq!(sim.entities.animals[1].fear, 1.3);
    }

    #[test]
    fn it_runs_out_of_a_fire_rather_than_stand_against_wolves() {
        let mut sim = beside(30.0);
        bitten_by(&mut sim, Kind::Wolf, Vec3::X * 1.2);
        let at = sim.entities.animals[0].pos;
        let moose = Who::Animal(sim.entities.animals[0].id);
        sim.turn().hurt(Actor::Hazard(Hazard::Fire), moose, Harm::new(1.0, Some(at)));
        assert!(kicks(&mut sim).is_none() && sim.entities.animals[0].fear > 0.0);
    }

    #[test]
    fn it_goes_after_who_steps_back_after_the_blow() {
        let mut sim = beside(3.0);
        hit(&mut sim);
        let kicked = (0..100).any(|_| {
            // About as fast as someone walks.
            sim.entities.me.player.pos.x += 4.5 * TICK;
            sim.tick(&Input::default());
            sim.entities.me.player.health < 90.0
        });
        assert!(kicked);
    }

    #[test]
    fn a_wolf_that_was_kicked_twice_runs() {
        let mut sim = beside(30.0);
        bitten_by(&mut sim, Kind::Wolf, Vec3::X * 1.2);
        let wolf = Who::Animal(sim.entities.animals[1].id);
        let (moose, mut turn) = sim.turn_of(0);
        turn.hurt(Actor::Animal(moose), wolf, Harm::bite(damage(Strike::Kick, 1.0), Vec3::ZERO));
        // The other is the moose's own.
        (0..90).for_each(|_| sim.tick(&Input::default()));
        let [moose, wolf] = &sim.entities.animals[..] else { panic!() };
        assert!(!wolf.is_dead() && wolf.health < 20.0 && wolf.pos.distance(moose.pos) > 5.0);
    }

    #[test]
    fn it_goes_up_to_who_hit_it_with_a_spear_kicks_them_and_runs() {
        let mut sim = beside(3.5);
        hit(&mut sim);
        let from = sim.entities.me.player.pos;
        let kicked = (0..60).any(|_| {
            sim.tick(&Input::default());
            sim.entities.me.player.health < 90.0
        });
        assert!(kicked && sim.entities.me.player.pos.distance(from) < 3.0);
        let health = sim.entities.me.player.health;
        (0..90).for_each(|_| sim.tick(&Input::default()));
        assert!(
            sim.entities.animals[0].pos.distance(sim.entities.me.player.pos) > 6.0
                && sim.entities.me.player.health > health - 1.0
        );
    }
}
