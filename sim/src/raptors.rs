//! Birds of prey. Owls hunt small animals at night, and live in old trees. Eagles hunt by day, fish too.

use crate::animals::{Animal, Kind, Random};
use crate::birds::Flight;
use crate::ecology::would_hunt;
use crate::generate::Tree;
use crate::senses::Creature;
use crate::{Block, Flat, Point, Sim, Sound, TICK, World};
use glam::{Vec2, Vec3};

/// How high a tree is that's old, in blocks.
const OLD: i32 = 16;
/// How far off an owl finds one to sit in, in blocks.
const ROOSTS: i32 = 32;
/// How far an eagle flies, and how far if there's nowhere to sit that near, as over a lake.
const FLIES: [(f32, f32); 2] = [(15.0, 45.0), (30.0, 80.0)];
const PLACES: u32 = 60;
/// How far off they hunt, in blocks, how far from the player it is at least, and from how far they strike.
const HUNTS: f32 = 40.0;
const SHUNS_PLAYER: f32 = 8.0;
const STRIKES: f32 = 1.3;
/// How deep under the surface an eagle gets at fish, in blocks.
const SHALLOW: f32 = 1.5;
/// Seconds between looking for a way to prey that it can't fly straight at.
const CHECKS: f32 = 0.3;
/// Seconds until it hunts again after it caught something, or couldn't get to it.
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

impl World {
    /// Whether a fish whose middle is here is just under open water.
    pub(crate) fn is_in_shallows(&self, at: Point) -> bool {
        let p = at.floor().as_ivec3();
        let top = self.water_top(p.x, p.z);
        self.at(p.with_y(top)).is_some_and(Block::is_water) && top as f32 + 1.0 - at.y < SHALLOW
    }

    /// Somewhere for a bird of prey to sit: in an old tree, if it's an owl.
    pub(crate) fn roost(&self, kind: Kind, pos: Point, random: &mut Random) -> Option<Point> {
        if kind != Kind::Owl {
            return FLIES.into_iter().find_map(|(least, most)| {
                (0..PLACES).find_map(|_| {
                    let way = Vec2::from_angle(random.between(0.0, std::f32::consts::TAU));
                    self.treetop(Flat::from(pos.xz() + way * random.between(least, most)))
                })
            });
        }
        let p = pos.floor().as_ivec3();
        let trees = self.trees_around(p.x, p.z, ROOSTS).into_iter().filter(is_old);
        let tops: Vec<_> =
            trees.filter_map(|t| self.treetop(Vec2::new(t.x as f32 + 0.5, t.z as f32 + 0.5).into())).collect();
        tops.get((random.next() * tops.len() as f32) as usize).copied()
    }
}

impl Sim {
    /// The nearest prey that a bird of prey notices and gets straight at, unless a player is close to it.
    fn quarry(&self, bird: &mut Animal, prey: &[Creature]) -> Option<(usize, Point)> {
        let from = bird.middle();
        let players = self.positions_up();
        let is_shunned = |at: Point| players.iter().any(|p| p.distance(at) <= SHUNS_PLAYER);
        let far = |p: &Creature| p.seen_at.distance(from);
        let noticed = prey.iter().filter(|p| far(p) < HUNTS && bird.tracks(p, bird.hunts) && !is_shunned(p.seen_at));
        // Or it would wait for what's behind a wall or under the ground.
        let in_reach = noticed.filter(|p| self.world.is_open(from, p.seen_at, (0.0, 0.0)));
        let nearest = in_reach.min_by(|a, b| far(a).total_cmp(&far(b)));
        bird.hunts = nearest.map(|p| p.who);
        let nearest = nearest?;
        Some((nearest.index?, nearest.seen_at))
    }

    /// Returns which prey it struck, if it did.
    pub(crate) fn tick_raptor(&mut self, bird: &mut Animal, feared: &[Creature], prey: &[Creature]) -> Option<usize> {
        bird.until_meal -= TICK;
        // The young are fed by their mother.
        let hungry = would_hunt(bird.kind, bird.food, self.time) && !bird.is_young();
        let hunts = hungry && bird.until_meal <= 0.0 && bird.fear <= 0.0;
        let quarry = if hunts { self.quarry(bird, prey) } else { None };
        let way = quarry.and_then(|(i, at)| Some((i, at, self.swoop(bird, at)?)));
        let Some((i, at, mut flight)) = way else {
            bird.flight = bird.flight.take().filter(|f| !f.hunts);
            self.tick_bird(bird, feared);
            return None;
        };
        if bird.airborne == 0.0 && bird.kind == Kind::Eagle {
            self.make_noise(Sound::Wings, bird.pos);
        }
        bird.asleep = false;
        let middle = bird.middle();
        flight.time += TICK;
        bird.glide(&self.world, (flight.aim(middle) - middle).normalize_or_zero() * bird.speed());
        bird.flight = Some(flight);
        let strikes = at.distance(middle) < STRIKES;
        if strikes {
            (bird.until_meal, bird.flight) = (RESTS, None);
        }
        strikes.then_some(i)
    }

    /// The way to prey, if a bird of prey gets to it. Otherwise it leaves it alone for a while.
    fn swoop(&self, bird: &mut Animal, prey: Point) -> Option<Flight> {
        // Over it, as it may be on the ground.
        let to = prey + Vec3::Y * bird.size().1 / 2.0;
        // Not of the leaves that it flies through.
        if bird.airborne == 0.0 {
            bird.get_on_top(&self.world);
        }
        let straight = self.world.is_open(bird.middle(), to, bird.size());
        if !straight && let Some(flight) = bird.flight.take_if(|f| f.hunts && f.time < CHECKS) {
            return Some(flight);
        }
        let Some(path) = bird.way_by_air(&self.world, to) else {
            bird.until_meal = RESTS;
            return None;
        };
        Some(Flight::along(to, bird.middle(), path, true))
    }
}
