//! Birds of prey. Owls hunt rats, chipmunks and hares at night, and live in old trees. Eagles hunt by day, fish too.

use crate::animals::{Animal, Kind, Random};
use crate::climate;
use crate::ecology::PECKISH;
use crate::generate::Tree;
use crate::hands::march;
use crate::{Block, Sim, Sound, TICK, World};
use glam::{Vec2, Vec3};

/// How high a tree is that's old, in blocks.
const OLD: i32 = 16;
/// How far off an owl finds one to sit in, in blocks.
const ROOSTS: i32 = 32;
/// How far an eagle flies, and how far if there's nowhere to sit that near, as over a lake.
const FLIES: [(f32, f32); 2] = [(15.0, 45.0), (30.0, 80.0)];
const PLACES: u32 = 60;
/// How far off they see prey, in blocks, how far from the player it is at least, and from how far they strike.
const SEES: f32 = 40.0;
const SHUNS_PLAYER: f32 = 8.0;
const STRIKES: f32 = 1.3;
/// How deep under the surface an eagle gets at fish, in blocks.
const SHALLOW: f32 = 1.5;
/// Seconds after which it gives up on prey, and until it hunts again after that, or after it caught something.
const CHASES: f32 = 10.0;
const RESTS: f32 = 15.0;

impl Kind {
    pub fn is_raptor(self) -> bool {
        matches!(self, Kind::Owl | Kind::Eagle)
    }
}

/// Whether owls live in a tree.
pub(crate) fn is_old(tree: &Tree) -> bool {
    tree.height >= OLD
}

/// Whether one hunts at this time.
pub(crate) fn is_out(kind: Kind, time: f64) -> bool {
    climate::is_night(time) == (kind == Kind::Owl)
}

impl World {
    /// Whether a fish whose middle is here is just under open water.
    pub(crate) fn is_in_shallows(&self, at: Vec3) -> bool {
        let p = at.floor().as_ivec3();
        let top = self.water_top(p.x, p.z);
        self.at(p.with_y(top)).is_some_and(Block::is_water) && top as f32 + 1.0 - at.y < SHALLOW
    }

    /// Somewhere for a bird of prey to sit: in an old tree, if it's an owl.
    pub(crate) fn roost(&self, kind: Kind, pos: Vec3, random: &mut Random) -> Option<Vec3> {
        if kind != Kind::Owl {
            return FLIES.into_iter().find_map(|(least, most)| {
                (0..PLACES).find_map(|_| {
                    let way = Vec2::from_angle(random.between(0.0, std::f32::consts::TAU));
                    self.treetop(Vec2::new(pos.x, pos.z) + way * random.between(least, most))
                })
            });
        }
        let p = pos.floor().as_ivec3();
        let trees = self.trees_around(p.x, p.z, ROOSTS).into_iter().filter(is_old);
        let tops: Vec<_> = trees.filter_map(|t| self.treetop(Vec2::new(t.x as f32 + 0.5, t.z as f32 + 0.5))).collect();
        tops.get((random.next() * tops.len() as f32) as usize).copied()
    }

    /// Whether a bird sees a point from another, and can fly there.
    fn can_swoop(&self, from: Vec3, to: Vec3) -> bool {
        let (direction, distance) = ((to - from).normalize_or_zero(), from.distance(to));
        !march(from, direction, distance).any(|s| self.stops_birds(s.pos))
    }
}

impl Sim {
    /// The nearest prey that a bird of prey sees, unless the player is close to it.
    fn quarry(&self, bird: &Animal, prey: &[(usize, Vec3)]) -> Option<(usize, Vec3)> {
        let (from, player) = (bird.middle(), self.player.pos);
        let near = prey.iter().filter(|p| p.1.distance(from) < SEES && p.1.distance(player) > SHUNS_PLAYER);
        let seen = near.filter(|p| self.world.can_swoop(from, p.1));
        seen.min_by(|a, b| a.1.distance(from).total_cmp(&b.1.distance(from))).copied()
    }

    /// Returns which prey it struck, if it did.
    pub(crate) fn tick_raptor(
        &mut self,
        bird: &mut Animal,
        noise: f32,
        feared: &[Vec3],
        prey: &[(usize, Vec3)],
    ) -> Option<usize> {
        bird.until_meal -= TICK;
        // The young are fed by their mother.
        let hungry = bird.food < PECKISH && !bird.is_young();
        let hunts = hungry && bird.until_meal <= 0.0 && bird.fear <= 0.0 && is_out(bird.kind, self.time);
        let quarry = if hunts { self.quarry(bird, prey) } else { None };
        let Some((i, at)) = quarry else {
            self.tick_bird(bird, noise, feared);
            return None;
        };
        if bird.flight.take().is_some() {
            // From now on it's after this.
            bird.airborne = TICK;
        } else if bird.airborne == 0.0 {
            bird.climb_out(&self.world);
            if bird.kind == Kind::Eagle {
                self.make_noise(Sound::Wings, bird.pos);
            }
        }
        bird.asleep = false;
        let to = at - bird.middle();
        bird.glide(&self.world, to.normalize_or_zero() * bird.speed());
        let strikes = to.length() < STRIKES;
        if strikes || bird.airborne > CHASES {
            bird.until_meal = RESTS;
        }
        strikes.then_some(i)
    }
}
