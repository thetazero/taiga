//! What animals notice of each other, and of players, who are just other animals to them. All go by how close someone is
//! and how much noise they make: see `Animal::fears` and `Animal::notices`. What's in between makes
//! no difference.

use crate::animals::{Animal, Kind};
use crate::players::PlayerId;
use crate::{Item, Point, Setting, Someone};
use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};

/// How far off those are heard who walk, who run, and who stand still, in blocks, and how much less far when they're
/// crouched.
pub(crate) const WALK_NOISE: f32 = 9.0;
const RUN_NOISE: f32 = 14.0;
const STILL_NOISE: f32 = 5.0;
const SNEAKS: f32 = 0.5;
/// An animal that's faster than this runs, in blocks per second. Players walk at 4.5.
const RUNS: f32 = 5.0;

/// How far off someone is heard, in blocks.
fn noise(moves: bool, runs: bool, crouched: bool) -> f32 {
    let upright = match (moves, runs) {
        (false, _) => STILL_NOISE,
        (true, true) => RUN_NOISE,
        (true, false) => WALK_NOISE,
    };
    if crouched { upright * SNEAKS } else { upright }
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Who {
    Player(PlayerId),
    /// Its `id`.
    Animal(u32),
}

impl Who {
    pub(crate) fn as_animal(self) -> Option<u32> {
        if let Self::Animal(id) = self { Some(id) } else { None }
    }
}

/// Someone others may have to fear.
#[derive(Clone, Copy)]
pub(crate) struct Creature {
    pub who: Who,
    /// None is a player's.
    pub kind: Option<Kind>,
    pub tame: bool,
    pub pos: Point,
    /// What others see of it.
    pub seen_at: Point,
    /// What it's worth to who catches it: see `Kind::worth`. 0 for players.
    pub kcal: f32,
    /// How far off it's heard, in blocks.
    pub noise: f32,
    /// Whether it's on its way somewhere.
    pub moves: bool,
    /// What a player holds out, unless they run.
    pub offers: Option<Item>,
    /// What a player rides.
    pub mount: Option<Mount>,
}

/// An animal that someone rides.
#[derive(Clone, Copy)]
pub(crate) struct Mount {
    /// Which animal it is.
    pub id: u32,
    pub pos: Point,
    pub middle: Point,
}

impl Kind {
    /// How far it keeps from players on its way somewhere: no one who walks there scares it.
    pub(crate) fn keeps_off(self) -> f32 {
        WALK_NOISE * self.wary() + 0.7
    }
}

impl Creature {
    pub fn player(someone: Someone) -> Self {
        let Someone { id, player, input, .. } = someone;
        let walks = input.walk != Vec2::ZERO;
        // Skis are heard by how fast they go, whatever keys are held.
        let speed = if player.skis { player.velocity.with_y(0.0).length() } else { 0.0 };
        let runs = walks && player.runs(&input) || speed > RUNS;
        let noise = noise(walks || speed > 1.0, runs, player.crouched > 0.5 && speed <= RUNS);
        let offers = someone.inventory.held().filter(|_| !runs);
        let who = Who::Player(id);
        // In bed, they're seen from over it.
        let in_bed = someone.sleep.map(|sleep| sleep.halves()[0]);
        let (pos, seen_at) = in_bed.map_or((player.pos, player.eye(1.0)), |bed| (bed, bed + Vec3::Y * 1.05));
        let moves = walks || input.jump || speed > 1.0;
        Self { who, kind: None, tame: false, pos, seen_at, kcal: 0.0, noise, moves, offers, mount: None }
    }

    /// Which player it is, if it's one.
    pub fn as_player(&self) -> Option<PlayerId> {
        if let Who::Player(id) = self.who { Some(id) } else { None }
    }

    /// Whether they hold out something that a kind of animal eats.
    pub fn offers_to(&self, kind: Kind) -> bool {
        self.offers.is_some_and(|item| kind.likes(item))
    }

    /// Whether tame animals are used to it: players, and other tame ones, such as wolves.
    pub fn is_friend_of_tame(&self) -> bool {
        self.kind.is_none() || self.tame
    }

    pub fn animal(animal: &Animal) -> Self {
        Self {
            who: Who::Animal(animal.id),
            kind: Some(animal.kind),
            tame: animal.life.tame,
            pos: animal.pos,
            seen_at: animal.middle(),
            kcal: animal.kind.worth(&animal.life),
            noise: animal.noise(),
            moves: animal.moves(),
            offers: None,
            mount: None,
        }
    }
}

/// Whom an animal fights, or runs from if it's too weak.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(crate) struct Foe {
    pub who: Who,
    /// Where it was when it was last noticed.
    pub at: Point,
    /// Seconds until it's forgotten.
    pub left: f32,
}

impl Animal {
    fn moves(&self) -> bool {
        self.velocity.length() > 0.1
    }

    /// How far off it's heard, in blocks.
    fn noise(&self) -> f32 {
        // Wings aren't as loud as feet that run, and those of owls make no sound.
        let flies = self.airborne > 0.0;
        let silent = self.kind == Kind::Owl && flies;
        if silent { 0.0 } else { noise(self.moves(), !flies && self.velocity.length() > RUNS, false) }
    }

    /// Whether someone is close and loud enough to scare it, if it's one to be scared.
    pub(crate) fn fears(&self, other: &Creature) -> bool {
        self.hears_from(other, self.kind.wary())
    }

    /// Whether it notices someone that it would hunt, fight or warn others of. Asleep, it only does what would scare it.
    pub(crate) fn notices(&self, other: &Creature) -> bool {
        self.hears_from(other, if self.asleep { self.kind.wary() } else { self.kind.keen() })
    }

    fn hears_from(&self, other: &Creature, well: f32) -> bool {
        other.pos.distance(self.pos) < other.noise * self.hears() * well
    }

    /// The farthest off that it notices anyone, in blocks.
    pub(crate) fn notices_most(&self) -> f32 {
        RUN_NOISE * self.kind.keen()
    }

    /// Whether a predator notices someone it would hunt. Whom it's `hunted` so far doesn't get away by standing still: it
    /// notices them as if they walked.
    pub(crate) fn tracks(&self, other: &Creature, hunted: Option<Who>) -> bool {
        let is_after = hunted == Some(other.who);
        let noise = if is_after { other.noise.max(WALK_NOISE) } else { other.noise };
        self.notices(&Creature { noise, ..*other })
    }

    /// Whom of `game` a predator goes for: the nearest that it notices within `far` blocks and gets at. If something only
    /// comes between them, it remembers whom it hunted.
    pub(crate) fn picks<'a>(
        &mut self,
        game: impl Iterator<Item = &'a Creature>,
        far: f32,
        gets_at: impl Fn(&Creature) -> bool,
    ) -> Option<&'a Creature> {
        let distance = |c: &Creature| c.seen_at.distance(self.middle());
        let noticed: Vec<_> = game.filter(|c| distance(c) < far && self.tracks(c, self.hunts)).collect();
        let in_reach = noticed.iter().copied().filter(|c| gets_at(c));
        let nearest = in_reach.min_by(|a, b| distance(a).total_cmp(&distance(b)));
        let hunted = self.hunts.filter(|who| noticed.iter().any(|c| c.who == *who));
        self.hunts = nearest.map(|c| c.who).or(hunted);
        nearest
    }

    /// The nearest that scares it. It doesn't mind its own kind, nor whoever holds out something for it to eat. Tame ones
    /// don't mind players or each other, and those with some of their hearts full let them get closer.
    pub(crate) fn hears_any(&self, threats: &[Creature]) -> Option<Creature> {
        self.nearest(threats, |c| self.minds(c, self.kind.wary()))
    }

    /// All that it minds of those it notices, also from farther off than they scare it.
    pub(crate) fn notices_all(&self, threats: &[Creature]) -> impl Iterator<Item = Creature> {
        let others = threats.iter().filter(|c| c.kind != Some(self.kind));
        others.filter(|c| self.notices(c) && self.minds(c, self.kind.keen())).copied()
    }

    /// Whether it hears someone this well whom it isn't used to.
    fn minds(&self, other: &Creature, well: f32) -> bool {
        let is_used_to = other.offers_to(self.kind) || (self.life.tame && other.is_friend_of_tame());
        !is_used_to && self.hears_from(other, well * self.shyness_of(other))
    }

    /// How near it lets someone come, of how near a wild one does: see `shyness`. That's only for players.
    pub(crate) fn shyness_of(&self, other: &Creature) -> f32 {
        if other.kind.is_none() { self.shyness() } else { 1.0 }
    }

    /// The nearest that's like this, and not of its own kind.
    pub(crate) fn nearest(&self, others: &[Creature], is: impl Fn(&Creature) -> bool) -> Option<Creature> {
        let others = others.iter().filter(|c| c.kind != Some(self.kind) && is(c));
        others.min_by(|a, b| a.pos.distance(self.pos).total_cmp(&b.pos.distance(self.pos))).copied()
    }

    /// Be angry at someone for at least this many seconds.
    pub(crate) fn anger_at(&mut self, who: Who, at: Point, seconds: f32) {
        let left = self.foe.filter(|f| f.who == who).map_or(0.0, |f| f.left);
        self.foe = Some(Foe { who, at, left: left.max(seconds) });
    }
}

impl Setting {
    /// Keep an eye on whom it's angry at. Returns it if it's noticed.
    pub(crate) fn watch_foe(&self, animal: &mut Animal, others: &[Creature]) -> Option<Creature> {
        let mut foe = animal.foe?;
        foe.left -= animal.since_it_decided();
        let there = others.iter().find(|c| c.who == foe.who).copied();
        let Some(there) = there.filter(|_| foe.left > 0.0) else {
            animal.foe = None;
            return None;
        };
        let noticed = animal.notices(&there);
        if noticed {
            foe.at = there.pos;
        }
        animal.foe = Some(foe);
        noticed.then_some(there)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Input, made};

    #[test]
    fn who_crouches_is_heard_from_half_as_far() {
        assert_eq!(noise(true, false, true), WALK_NOISE / 2.0);
        assert_eq!(noise(false, false, true), STILL_NOISE / 2.0);
        assert_eq!(noise(true, true, false), RUN_NOISE);
    }

    #[test]
    fn running_carries_far_and_flying_does_not() {
        let noise = |kind, speed: f32, airborne: f32| {
            let mut animal = Animal::at(kind, Point::from(glam::Vec3::ZERO));
            (animal.velocity.x, animal.airborne) = (speed, airborne);
            animal.noise()
        };
        assert_eq!([0.0, 2.0, 8.0].map(|v| noise(Kind::Deer, v, 0.0)), [STILL_NOISE, WALK_NOISE, RUN_NOISE]);
        assert_eq!([Kind::Eagle, Kind::Owl].map(|k| noise(k, 8.0, 1.0)), [WALK_NOISE, 0.0]);
    }

    #[test]
    fn wild_deer_only_let_those_near_who_hold_out_food() {
        let deer = Animal::at(Kind::Deer, Point::from(glam::Vec3::ZERO));
        let near = Creature::animal(&Animal::at(Kind::Deer, Point::from(glam::Vec3::X * 4.0)));
        let fears = |item| deer.hears_any(&[Creature { kind: None, offers: Some(item), ..near }]).is_some();
        assert!(fears(Item::Rock) && !fears(Item::Berries(crate::Berry::Blueberry)));
    }

    #[test]
    fn only_tame_animals_do_not_fear_a_tame_wolf() {
        let fears = |tame: bool, tame_wolf: bool| {
            let mut deer = Animal::at(Kind::Deer, Point::from(glam::Vec3::ZERO));
            let mut wolf = Animal::at(Kind::Wolf, Point::from(glam::Vec3::X * 3.0));
            (deer.life.tame, wolf.life.tame, wolf.velocity.x) = (tame, tame_wolf, 5.0);
            deer.hears_any(&[Creature::animal(&wolf)]).is_some()
        };
        assert!(!fears(true, true));
        assert!(fears(true, false) && fears(false, true) && fears(false, false));
    }

    #[test]
    fn hunters_notice_others_from_farther_off_than_they_fear_them_unless_they_sleep() {
        let mut wolf = Animal::at(Kind::Wolf, Point::from(glam::Vec3::ZERO));
        let mut deer = Animal::at(Kind::Deer, Point::from(glam::Vec3::X * WALK_NOISE * 2.0));
        assert!(!wolf.notices(&Creature::animal(&deer)), "it stands still");
        deer.velocity.x = 2.0;
        let deer = Creature::animal(&deer);
        assert!(wolf.notices(&deer) && !wolf.fears(&deer));
        wolf.asleep = true;
        assert!(!wolf.notices(&deer));
        wolf.asleep = false;
        let still = |at: glam::Vec3| Creature::animal(&Animal::at(Kind::Deer, Point::from(at)));
        assert!(wolf.notices(&still(glam::Vec3::X * 9.0)));
        assert!(!wolf.notices(&still(glam::Vec3::new(9.0, -20.0, 0.0))), "it's in a mine far below");
    }

    #[test]
    fn none_fears_from_farther_off_than_it_notices() {
        assert!(Kind::ALL.iter().all(|k| k.keen() >= k.wary()));
    }

    #[test]
    fn standing_still_does_not_shake_off_a_hunter() {
        let wolf = Animal::at(Kind::Wolf, Point::from(glam::Vec3::ZERO));
        let still = |far: f32| Creature::animal(&Animal::at(Kind::Deer, Point::from(glam::Vec3::X * far)));
        let deer = still(20.0);
        assert!(!wolf.tracks(&deer, None) && wolf.tracks(&deer, Some(deer.who)));
        assert!(!wolf.tracks(&still(30.0), Some(deer.who)), "it's too far off by now");
    }

    #[test]
    fn a_hunter_remembers_whom_it_hunts_while_something_is_in_between() {
        let mut dragon = Animal::at(Kind::IceDragon, Point::from(glam::Vec3::ZERO));
        let far = WALK_NOISE * dragon.kind.keen() * 0.9;
        let mut deer = Animal::at(Kind::Deer, Point::from(glam::Vec3::X * far));
        let still = [Creature::animal(&deer)];
        deer.velocity.x = 2.0;
        let walks = [Creature::animal(&deer)];
        let mut picks = |game: &[Creature], clear: bool| dragon.picks(game.iter(), 60.0, |_| clear).is_some();
        assert!(!picks(&still, true), "it hasn't noticed it yet");
        assert!(picks(&walks, true) && !picks(&still, false) && picks(&still, true));
        assert!(!picks(&[], true) && !picks(&still, true), "it's gone");
    }

    #[test]
    fn all_prey_lets_those_nearer_who_crouch() {
        let mut sim = made::sim(1, 1);
        sim.entities.me.doing = Input { walk: Vec2::Y, ..Input::default() };
        for kind in [Kind::Deer, Kind::Hare, Kind::Goose, Kind::Grouse] {
            let mut animal = Animal::at(kind, sim.entities.me.player.pos);
            animal.pos.x += WALK_NOISE * kind.wary() * 0.75;
            let mut is_heard = |crouched| {
                sim.entities.me.player.crouched = crouched;
                let players: Vec<_> = sim.everyone().map(Creature::player).collect();
                animal.hears_any(&players).is_some()
            };
            assert_eq!([0.0, 1.0].map(&mut is_heard), [true, false], "{kind:?}");
        }
    }
}
