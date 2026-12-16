//! What animals notice of each other, and of players, who are just other animals to them.

use crate::animals::{Animal, Kind, SEES_PREY, is_clear};
use crate::chunk::SIZE;
use crate::players::PlayerId;
use crate::{Block, ChunkPos, Item, Point, Sim, Someone, TICK, World};
use glam::Vec2;
use serde::{Deserialize, Serialize};

/// How far off predators smell prey that's in the open, in blocks, and how much less far for each block over it.
pub(crate) const SMELLS: f32 = 60.0;
const MUFFLES: f32 = 8.0;
/// How far off grown predators are heard, in blocks: as far as the player when they walk.
pub(crate) const HUNTER_NOISE: f32 = 9.0;
/// How far off players are heard who run, and who stand still, in blocks, and how much less far when they're crouched.
const RUN_NOISE: f32 = 14.0;
const STILL_NOISE: f32 = 5.0;
const SNEAKS: f32 = 0.5;

/// How far off a player is heard, in blocks.
fn player_noise(moves: bool, runs: bool, crouched: bool) -> f32 {
    let upright = match (moves, runs) {
        (false, _) => STILL_NOISE,
        (true, true) => RUN_NOISE,
        (true, false) => HUNTER_NOISE,
    };
    if crouched { upright * SNEAKS } else { upright }
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub(crate) enum Who {
    Player(PlayerId),
    /// Its `tag`.
    Animal(u32),
}

/// Someone others may have to fear.
#[derive(Clone, Copy)]
pub(crate) struct Creature {
    pub who: Who,
    /// None is a player's.
    pub kind: Option<Kind>,
    /// Which of all animals it is, if it isn't a player.
    pub index: Option<usize>,
    pub pos: Point,
    /// What others see of it.
    pub seen_at: Point,
    /// How far off it's heard, in blocks.
    pub noise: f32,
    /// Whether it's on its way somewhere.
    pub moves: bool,
    /// What a player holds out, unless they run.
    pub offers: Option<Item>,
}

impl Creature {
    pub fn player(someone: Someone) -> Self {
        let Someone { id, player, input, .. } = someone;
        let walks = input.walk != Vec2::ZERO;
        let runs = walks && player.runs(&input);
        let noise = player_noise(walks, runs, player.crouched > 0.5);
        let offers = someone.inventory.held().filter(|_| !runs);
        let (who, seen_at) = (Who::Player(id), player.eye(1.0));
        let moves = walks || input.jump;
        Self { who, kind: None, index: None, pos: player.pos, seen_at, noise, moves, offers }
    }

    /// Which player it is, if it's one.
    pub fn as_player(&self) -> Option<PlayerId> {
        if let Who::Player(id) = self.who { Some(id) } else { None }
    }

    /// Whether they hold out something that a kind of animal eats.
    pub fn offers_to(&self, kind: Kind) -> bool {
        self.offers.is_some_and(|item| kind.likes(item))
    }

    pub fn animal(index: usize, animal: &Animal) -> Self {
        Self {
            who: Who::Animal(animal.tag),
            kind: Some(animal.kind),
            index: Some(index),
            pos: animal.pos,
            seen_at: animal.middle(),
            noise: HUNTER_NOISE,
            moves: animal.velocity.length() > 0.1,
            offers: None,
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
    /// The nearest that it hears, if it hears this well, of 1. It doesn't mind its own kind, nor whoever holds out
    /// something for it to eat. Tame ones don't mind players.
    pub(crate) fn hears_any(&self, threats: &[Creature], hears: f32) -> Option<Creature> {
        let minds = |c: &Creature| !(c.offers_to(self.kind) || (self.life.tame && c.kind.is_none()));
        let near = |c: &Creature| c.pos.distance(self.pos) < c.noise * hears * self.kind.wary();
        self.nearest(threats, |c| minds(c) && near(c))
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

impl World {
    /// How far off something here is smelled, in blocks. What's over it keeps the smell in.
    pub(crate) fn scent(&self, at: Point) -> f32 {
        let p = at.floor().as_ivec3();
        let Some(chunk) = self.chunk(ChunkPos::of_block(p.x, p.z)) else { return SMELLS };
        let top = chunk.top(p.x.rem_euclid(SIZE), p.z.rem_euclid(SIZE));
        let covers = |b: Block| b.is_solid() && !b.is_leaves() && !b.is_log();
        let over = (p.y + 1..=top).filter(|&y| self.at(p.with_y(y)).is_some_and(covers));
        let most = (SMELLS / MUFFLES).ceil() as usize;
        (SMELLS - MUFFLES * over.take(most).count() as f32).max(0.0)
    }
}

impl Sim {
    /// Whether a predator notices something that's heard this far: it hears, smells or sees it.
    pub(crate) fn notices(&self, hunter: &Animal, at: Point, noise: f32) -> bool {
        let from = hunter.middle();
        let distance = from.distance(at);
        let heard = distance < noise * hunter.hears() * hunter.kind.wary();
        let seen = || distance < SEES_PREY && is_clear(&self.world, from, at);
        let smelled = || distance < SMELLS && distance < self.world.scent(at);
        heard || !hunter.asleep && (smelled() || seen())
    }

    /// Keep an eye on whom it's angry at. Returns it if it's noticed.
    pub(crate) fn watch_foe(&self, animal: &mut Animal, others: &[Creature]) -> Option<Creature> {
        let mut foe = animal.foe?;
        foe.left -= TICK;
        let there = others.iter().find(|c| c.who == foe.who).copied();
        let Some(there) = there.filter(|_| foe.left > 0.0) else {
            animal.foe = None;
            return None;
        };
        let noticed = self.notices(animal, there.seen_at, there.noise);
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
        assert_eq!(player_noise(true, false, true), HUNTER_NOISE / 2.0);
        assert_eq!(player_noise(false, false, true), STILL_NOISE / 2.0);
        assert_eq!(player_noise(true, true, false), RUN_NOISE);
    }

    #[test]
    fn all_prey_lets_those_nearer_who_crouch() {
        let mut sim = made::sim(1, 1);
        sim.doing = Input { walk: Vec2::Y, ..Input::default() };
        for kind in [Kind::Deer, Kind::Hare, Kind::Goose, Kind::Grouse] {
            let mut animal = Animal::at(kind, sim.player.pos);
            animal.pos.x += HUNTER_NOISE * kind.wary() * 0.75;
            let mut is_heard = |crouched| {
                sim.player.crouched = crouched;
                let players: Vec<_> = sim.everyone().map(Creature::player).collect();
                animal.hears_any(&players, 1.0).is_some()
            };
            assert_eq!([0.0, 1.0].map(&mut is_heard), [true, false], "{kind:?}");
        }
    }
}
