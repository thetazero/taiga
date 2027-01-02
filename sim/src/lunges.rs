//! How wolves and bears go for whoever stands up to them: a wolf crouches and leaps, a bear rears up and swipes. Until shortly
//! before that they turn after whom they mean, so whoever steps aside then isn't there any more, and they're open for a moment.
//! Game that doesn't look, or runs, is bitten as soon as they catch up with it. So is a player who turns their back and runs.

use crate::animals::{Animal, BACK_OFF, Kind, bites_through};
use crate::damage::{Actor, Harm};
use crate::dragons::{Attack, Strike};
use crate::senses::Who;
use crate::{Point, Sound, TICK, Turn};
use glam::Vec3;

/// How fast a wolf leaps, along and up, in blocks per second, and how many seconds after it began to crouch.
const LEAPS: (f32, f32) = (10.5, 4.0);
pub const LEAPS_AFTER: f32 = 0.45;
/// For how many seconds they turn after whom they mean.
const AIMS: [f32; 2] = [0.32, 0.45];
/// How near they get before they begin, in blocks.
const FROM: [f32; 2] = [3.4, 2.1];
/// How many times as much as a bite it hurts.
const HURTS: [f32; 2] = [1.5, 1.4];
/// How far a bear's paw reaches from its middle, in blocks, and how hard it shoves: away, and up, in blocks per second.
const SWIPES: f32 = 2.0;
const SHOVES: (f32, f32) = (7.0, 3.0);
/// How much of the way someone looks is at who comes for them, if they stand up to it, and how fast they can go off from it
/// meanwhile, in blocks per second: as fast as one walks backward.
const FACES: f32 = 0.2;
const GIVES_WAY: f32 = 5.0;

/// Which of the numbers above are for this one.
fn which(strike: Strike) -> usize {
    usize::from(strike == Strike::Swipe)
}

impl Kind {
    fn lunge(self) -> Option<Strike> {
        match self {
            Kind::Wolf => Some(Strike::Leap),
            Kind::Bear => Some(Strike::Swipe),
            _ => None,
        }
    }

    /// How near it gets to those who stand up to it, in blocks.
    pub(crate) fn lunges_from(self) -> f32 {
        self.lunge().map_or(0.0, |strike| FROM[which(strike)])
    }
}

/// Whether someone who looks that way and goes this fast stands up to who's `to` there from them.
fn stands_up(looks: Vec3, velocity: Vec3, to: Vec3) -> bool {
    let to = to.with_y(0.0).normalize_or_zero();
    looks.with_y(0.0).normalize_or_zero().dot(to) > FACES && -velocity.dot(to) < GIVES_WAY
}

/// Whether someone who's this far up from them can be lunged at.
fn is_level(up: f32) -> bool {
    up.abs() < 1.6
}

/// Whether a paw that goes this way gets someone who's off by this from the middle of a bear.
fn is_swiped(way: Vec3, off: Vec3) -> bool {
    off.length() < SWIPES && off.with_y(0.0).normalize_or_zero().dot(way) > 0.4
}

impl Turn<'_> {
    /// Another animal than the one whose turn it is.
    fn animal(&self, id: u32) -> Option<&Animal> {
        self.entities.animals.iter().find(|a| a.id == id)
    }

    /// Where someone is that one goes for: the nearest of them to this point, where they stand, and whether they stand up to
    /// who's there.
    fn lunged_at(&self, who: Who, from: Point) -> Option<(Point, Point, bool)> {
        match who {
            Who::Player(id) => {
                let someone = self.entities.me.someone(id).filter(|p| p.is_up)?;
                let player = someone.player;
                let stands_up = stands_up(player.look_direction(), player.velocity, from - player.pos);
                Some((someone.nearest(from), player.pos, stands_up && someone.sleep.is_none()))
            }
            // Animals just bite each other.
            Who::Animal(id) => {
                let animal = self.animal(id).filter(|a| !a.is_dead())?;
                Some((animal.middle(), animal.pos, false))
            }
        }
    }

    /// Whether someone is to be lunged at, and can't just be bitten, as they stand up to it. Not if they're up on something, or
    /// behind a wall: it has to get to them first. Nor while it climbs up to them, as it only lunges from the ground.
    pub(crate) fn is_wary_of(&self, hunter: &Animal, who: Who) -> bool {
        let from = hunter.middle();
        let there = self.lunged_at(who, from).filter(|_| hunter.kind.lunge().is_some() && hunter.on_ground);
        there.is_some_and(|(nearest, at, stands_up)| {
            stands_up && is_level((at - hunter.pos).y) && bites_through(&self.world, from, nearest)
        })
    }

    /// Begin to go for someone who stands up to it, if it's ready to, close enough, and no other of its `pack` does already: they
    /// take turns. Returns whether it does.
    pub(crate) fn begin_lunge(&mut self, hunter: &mut Animal, who: Who, pack: &[(u32, Point)]) -> bool {
        let Some(strike) = hunter.kind.lunge().filter(|_| hunter.on_ground && !hunter.staggers()) else { return false };
        let from = hunter.middle();
        let Some((nearest, at, true)) = self.lunged_at(who, from) else { return false };
        let to = at - hunter.pos;
        let is_near = to.with_y(0.0).length() < FROM[which(strike)] && is_level(to.y);
        let is_busy = |id: u32| self.animal(id).is_some_and(|a| a.attack.is_some() && !a.is_dead());
        if !is_near || !bites_through(&self.world, from, nearest) || pack.iter().any(|(id, _)| is_busy(*id)) {
            return false;
        }
        let way = to.with_y(0.0).normalize_or(hunter.facing());
        (hunter.attack, hunter.lunges_at) = (Some(Attack { strike, time: 0.0, way }), Some(who));
        self.make_noise(if strike == Strike::Swipe { Sound::BearGrowl } else { Sound::Growl }, from);
        true
    }

    /// Go on with that for a tick, whatever else happens.
    pub(crate) fn lunge(&mut self, hunter: &mut Animal, attack: Attack) {
        let strike = attack.strike;
        let (lasts, lands, _) = strike.times();
        let from = hunter.middle();
        let there = hunter.lunges_at.and_then(|who| self.lunged_at(who, from));
        let mut now = Attack { time: attack.time + TICK, ..attack };
        if let Some((_, at, _)) = there.filter(|_| now.time < AIMS[which(strike)]) {
            now.way = (at - hunter.pos).with_y(0.0).normalize_or(now.way);
        }
        (hunter.skipped, hunter.is_idle, hunter.asleep) = (0, false, false);
        hunter.attack = Some(now).filter(|a| a.time < lasts);
        hunter.turn_to(now.way);
        let begins = |after: f32| attack.time < after && now.time >= after;
        let flies = strike == Strike::Leap && (LEAPS_AFTER..lands).contains(&now.time);
        if strike == Strike::Leap && begins(LEAPS_AFTER) && hunter.on_ground {
            hunter.velocity = now.way * LEAPS.0 + Vec3::Y * LEAPS.1;
        }
        hunter.step(&self.world, if flies { now.way * LEAPS.0 } else { Vec3::ZERO }, false);
        if hunter.attack.is_none() {
            // Not at once again.
            (hunter.fear, hunter.lunges_at) = (BACK_OFF, None);
        }
        let from = hunter.middle();
        let gets = |nearest: Point| match strike {
            Strike::Swipe => begins(lands) && is_swiped(now.way, nearest - from),
            _ => flies && from.distance(nearest) < hunter.kind.bite_reach(),
        };
        if strike == Strike::Swipe && begins(lands) {
            self.make_noise(Sound::Throw, from);
        }
        let Some(who) = hunter.lunges_at else { return };
        if !there.is_some_and(|there| gets(there.0) && bites_through(&self.world, from, there.0)) {
            return;
        }
        let shove = if strike == Strike::Swipe { now.way * SHOVES.0 + Vec3::Y * SHOVES.1 } else { Vec3::ZERO };
        if strike == Strike::Leap {
            // It has them, and lets go again.
            (hunter.attack, hunter.fear, hunter.lunges_at) = (None, BACK_OFF, None);
        }
        let harm = Harm::bite(hunter.kind.bite() * HURTS[which(strike)], shove);
        self.hurt(Actor::Animal(hunter), who, harm);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Input, Sim, made};
    use glam::Vec2;

    #[test]
    fn who_looks_at_them_stands_up_to_them_and_who_runs_does_not() {
        let there = Vec3::X * 3.0;
        assert!(stands_up(Vec3::X, Vec3::ZERO, there) && stands_up(Vec3::X, Vec3::X * -4.5, there));
        assert!(!stands_up(Vec3::NEG_X, Vec3::ZERO, there) && !stands_up(Vec3::X, Vec3::X * -7.0, there));
    }

    #[test]
    fn a_swipe_only_gets_those_in_front() {
        assert!(is_swiped(Vec3::X, Vec3::new(1.5, 0.3, 0.5)));
        assert!(!is_swiped(Vec3::X, Vec3::NEG_X) && !is_swiped(Vec3::X, Vec3::Z) && !is_swiped(Vec3::X, Vec3::X * 2.5));
    }

    /// How much health it costs a player to meet one lunge of such an animal, if they do this once it begins, and whether it
    /// was open after that.
    fn meets(kind: Kind, does: impl Fn(f32) -> Input) -> (f32, bool) {
        let mut sim: Sim = made::sim(1, 1);
        sim.animals.spawning = false;
        made::settle(&mut sim);
        let at = sim.entities.me.player.pos;
        let mut hunter = Animal::at(kind, at + Vec3::NEG_Z * (FROM[which(kind.lunge().unwrap())] - 0.3));
        (hunter.id, hunter.on_ground) = (7, true);
        sim.entities.me.player.look_along(Vec3::NEG_Z);
        let me = Who::Player(sim.entities.me.id);
        assert!(sim.turn().begin_lunge(&mut hunter, me, &[]), "{kind:?}");
        let (mut was_open, mut i) = (false, 0);
        while let Some(attack) = hunter.attack {
            sim.turn().lunge(&mut hunter, attack);
            let input = does(attack.time);
            let world = &sim.around.world;
            sim.entities.me.player.tick(world, &Input { hop: input.hop && i % 2 == 0, ..input });
            was_open |= hunter.is_open();
            i += 1;
        }
        (100.0 - sim.entities.me.player.health, was_open)
    }

    #[test]
    fn stepping_aside_in_time_leaves_them_open_and_standing_there_hurts() {
        for kind in [Kind::Wolf, Kind::Bear] {
            let stands = meets(kind, |_| Input::default());
            assert!(stands.0 > 15.0, "{kind:?}: {stands:?}");
            let aside = Input { walk: Vec2::X, hop: true, ..Input::default() };
            let steps = meets(kind, |time| if time > 0.35 { aside } else { Input::default() });
            assert_eq!(steps, (0.0, true), "{kind:?}");
        }
    }

    /// They only decide every few ticks what to do, and go on with it in between, but not with this.
    #[test]
    fn hungry_ones_lunge_by_themselves_and_as_fast_as_they_should() {
        for kind in [Kind::Wolf, Kind::Bear] {
            let mut sim = made::sim(1, 1);
            sim.animals.spawning = false;
            made::settle(&mut sim);
            sim.entities.me.player.look_along(Vec3::NEG_Z);
            sim.add_wild(kind, sim.entities.me.player.pos + Vec3::NEG_Z * 5.0, 0.2);
            let lands = kind.lunge().unwrap().times().1;
            let (mut took, mut hurt) = (0, false);
            for _ in 0..(5.0 / TICK) as u32 {
                sim.tick(&Input::default());
                hurt |= sim.entities.me.player.health < 95.0;
                if hurt {
                    break;
                }
                took += u32::from(sim.entities.animals[0].attack.is_some());
            }
            assert!(hurt && took as f32 * TICK < lands + 0.1, "{kind:?}: {} s", took as f32 * TICK);
        }
    }

    #[test]
    fn a_pack_takes_turns() {
        let mut sim = made::sim(1, 1);
        let at = sim.entities.me.player.pos;
        sim.entities.me.player.look_along(Vec3::NEG_Z);
        let wolf = |id: u32, x: f32| {
            let mut wolf = Animal::at(Kind::Wolf, at + Vec3::new(x, 0.0, -2.5));
            (wolf.id, wolf.on_ground) = (id, true);
            wolf
        };
        let (mut first, mut second) = (wolf(7, 0.5), wolf(8, -0.5));
        let me = Who::Player(sim.entities.me.id);
        assert!(sim.turn().begin_lunge(&mut first, me, &[(8, second.pos)]));
        let pack = [(7, first.pos)];
        sim.entities.animals = vec![first].into();
        assert!(!sim.turn().begin_lunge(&mut second, me, &pack));
        sim.entities.animals[0].attack = None;
        assert!(sim.turn().begin_lunge(&mut second, me, &pack));
    }
}
