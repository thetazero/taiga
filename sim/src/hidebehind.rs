//! The hidebehind, which American loggers blamed for whoever didn't come back to camp. It's after players, but never moves while
//! one of them sees it: it stands as still as a dead tree. Out of sight it's quick. It runs up from tree to tree behind their
//! backs, and keeps the trunk between them and itself as they walk around that. Once it's close, it laughs, and then it strikes,
//! unless they turn around in time. Only a hit makes it run in plain sight.

use crate::animals::{Animal, bites_through};
use crate::damage::{Actor, Harm};
use crate::hands::march;
use crate::paths::{self, Aim};
use crate::senses::{Creature, Who};
use crate::species::Bite;
use crate::squirrels::on_bark;
use crate::{Block, Point, Sound, TICK, Turn, World};
use glam::{IVec3, Vec3};

/// Blocks per second. Players run at 7.
pub(crate) const SPEED: f32 = 8.0;
/// In blocks. It's narrower than a trunk.
pub(crate) const WIDTH: f32 = 0.5;
pub const TALL: f32 = 2.3;
/// How far to each side of where they look players see it, as the cosine of that: into the corners of a wide screen, with
/// the widest field of view that there is.
const IN_VIEW: f32 = 0.3;
/// From farther off, in blocks, nobody makes it out between the trees.
const SEEN_FROM: f32 = 96.0;
/// How close it has to be to laugh, in blocks, from its middle to their eyes. It reaches farther than that.
const LAUGHS_AT: f32 = 2.2;
/// It comes no closer than this as it does, in blocks, but for how far it slides.
const BESIDE: f32 = 1.8;
/// Seconds from its laugh until it strikes: long enough to turn around.
const LAUGHS: f32 = 0.8;
/// Seconds until it tries again after it struck, and after they turned around as it laughed.
pub(crate) const RESTS: f32 = 6.0;
const FOILED: f32 = 2.5;
/// For how many seconds it runs from who hurt it, and how far off it waits until it tries again, in blocks: it must not lose
/// them, see `Animal::tracks`.
const BOLTS: f32 = 3.0;
const WAITS_AT: f32 = 20.0;
/// How near to them it looks for cover, in blocks, how much nearer than it is that has to be, and how many ticks pass until it
/// looks again.
const COVER: f32 = 3.5;
const NEARER: f32 = 2.0;
const LOOKS: u32 = 20;
/// How long it waits behind a tree, in seconds, once it's nearer to them than this, in blocks.
const WAITS: f32 = 0.8;
const CREEPS: f32 = 12.0;
/// How far behind a trunk it goes up to that, in blocks, and how far from the bark it stays.
const BEHIND: f32 = 4.0;
const OFF_BARK: f32 = 0.08;
/// How hard it throws them, in blocks per second.
const THROWS: f32 = 6.0;

/// What it's up to.
#[derive(Clone, Default, PartialEq, Debug)]
pub(crate) struct Stalk {
    /// Seconds until it strikes, since it laughed.
    laughs: Option<f32>,
    /// Seconds that it still waits behind a tree.
    waits: f32,
    /// The tick from which it looks for cover again.
    looks: u32,
}

/// Where a player looks from, and which way.
#[derive(Clone, Copy)]
struct Gaze {
    who: Who,
    eye: Point,
    way: Vec3,
}

impl Gaze {
    /// Whether a point would be on their screen, if nothing is in between.
    fn is_toward(&self, p: Point) -> bool {
        let to = p - self.eye;
        let far = to.length();
        far < SEEN_FROM && to.dot(self.way) > IN_VIEW * far
    }

    /// Whether any of it would be, if it stands there.
    fn faces(&self, feet: Point) -> bool {
        body(self.eye, feet).into_iter().any(|p| self.is_toward(p))
    }

    fn sees(&self, world: &World, feet: Point) -> bool {
        body(self.eye, feet).into_iter().any(|p| self.is_toward(p) && is_in_sight(world, self.eye, p))
    }
}

/// Both of its sides as seen from an eye, up and down, if it stands there.
fn body(eye: Point, feet: Point) -> [Point; 6] {
    let to = (feet - eye).with_y(0.0).normalize_or(Vec3::X);
    let side = Vec3::new(-to.z, 0.0, to.x) * WIDTH / 2.0;
    [1.2, 2.2, 0.2].map(|up| [-side, side].map(|side| feet + side + Vec3::Y * up)).as_flattened().try_into().unwrap()
}

/// Whether nothing hides a point from another. Glass and leaves don't.
fn is_in_sight(world: &World, from: Point, to: Point) -> bool {
    let (way, far) = ((to - from).normalize_or_zero(), from.distance(to));
    !march(from, way, far).any(|s| world.at(s.pos).is_none_or(Block::is_opaque))
}

/// Whether it can't be seen from an eye at all, whichever way that looks.
fn is_hidden(world: &World, eye: Point, feet: Point) -> bool {
    !body(eye, feet).into_iter().any(|p| is_in_sight(world, eye, p))
}

/// Right behind a trunk as seen from an eye, given the middle of that and how far its sides are from there.
fn behind(trunk: Vec3, half: f32, eye: Vec3) -> Option<Vec3> {
    let way = (trunk - eye).with_y(0.0);
    (way != Vec3::ZERO).then(|| trunk + on_bark(way, half + WIDTH / 2.0 + OFF_BARK))
}

impl World {
    /// Where it's right behind the tree that hides it, if one does.
    fn behind_tree(&self, eye: Point, feet: Point) -> Option<Point> {
        let to = feet + Vec3::Y * 1.2;
        let (way, far) = ((to - eye).normalize_or_zero(), eye.distance(to));
        let logs = march(eye, way, far).filter(|s| far - s.enters < BEHIND).map(|s| s.pos);
        let tree = logs.into_iter().find_map(|p: IVec3| self.tree_at(p))?;
        let stems: Vec<_> = tree.stems().map(|(x, z, _)| Vec3::new(x as f32 + 0.5, feet.y, z as f32 + 0.5)).collect();
        let middle = stems.iter().sum::<Vec3>() / stems.len() as f32;
        // Trees are where their cell is, and that may be a whole world away.
        let middle = eye.raw() + (Point::from(middle) - eye);
        let at = Point::from(behind(middle, if stems.len() > 1 { 1.0 } else { 0.5 }, eye.raw())?);
        is_hidden(self, eye, at).then_some(at)
    }
}

impl Turn<'_> {
    /// How all who are awake look around.
    fn gazes(&self) -> Vec<Gaze> {
        let awake = self.entities.me.those_up().filter(|p| p.sleep.is_none());
        awake.map(|p| Gaze { who: Who::Player(p.id), eye: p.player.eye(1.0), way: p.player.look_direction() }).collect()
    }

    /// `feared` are all that prey fears, players too.
    pub(crate) fn tick_hidebehind(&mut self, it: &mut Animal, feared: &[Creature]) {
        it.until_attack = (it.until_attack - TICK).max(0.0);
        // It never stands up to who hurt it.
        it.foe = None;
        if it.since_hit < BOLTS {
            it.stalk = Stalk::default();
            let way = it.flee(&self.around.world, it.flees_from, SPEED, &mut self.around.animals.random);
            return self.slips(it, way);
        }
        let gazes = self.gazes();
        if gazes.iter().any(|g| g.sees(&self.world, it.pos)) {
            if it.stalk.laughs.take().is_some() {
                it.until_attack = FOILED;
            }
            // At once, and not as others slow down.
            (it.velocity.x, it.velocity.z) = (0.0, 0.0);
            (it.doing, it.is_idle) = (None, false);
            return it.step(&self.world, Vec3::ZERO, false);
        }
        let hunted = it.hunts;
        let prey = it.nearest(feared, |c| c.as_player().is_some() && it.tracks(c, hunted));
        it.hunts = prey.map(|c| c.who);
        let Some(prey) = prey else {
            it.stalk = Stalk::default();
            return self.tick_prey(it, &[]);
        };
        if let Some(left) = it.stalk.laughs {
            return self.pounce(it, &prey, left - TICK);
        }
        // If they look its way, they only don't see it because something is in between. What others would see next, it doesn't
        // know.
        if let Some(gaze) = gazes.iter().find(|g| g.who == prey.who && g.faces(it.pos)) {
            it.route = None;
            let to = self.world.behind_tree(gaze.eye, it.pos).map_or(Vec3::ZERO, |at| (at - it.pos).with_y(0.0));
            self.slips(it, (to * 10.0).clamp_length_max(SPEED));
            return it.turn_to((gaze.eye - it.pos).with_y(0.0));
        }
        if it.until_attack > 0.0 {
            let way = if prey.pos.distance(it.pos) < WAITS_AT {
                it.flee(&self.around.world, prey.pos, SPEED, &mut self.around.animals.random)
            } else {
                Vec3::ZERO
            };
            return self.slips(it, way);
        }
        if self.gets_at_back(it, &prey, LAUGHS_AT) {
            it.stalk.laughs = Some(LAUGHS);
            self.make_noise(Sound::Laugh, it.middle());
            return self.pounce(it, &prey, LAUGHS);
        }
        let way = self.sneak_up(it, &prey);
        self.slips(it, way);
    }

    /// Move out of sight, without a sound.
    fn slips(&mut self, it: &mut Animal, way: Vec3) {
        (it.asleep, it.doing, it.is_idle, it.skipped) = (false, None, false, 0);
        let hops = it.hops;
        it.step(&self.world, way, hops);
    }

    fn gets_at_back(&self, it: &Animal, prey: &Creature, reach: f32) -> bool {
        let from = it.middle();
        from.distance(prey.seen_at) < reach && bites_through(&self.world, from, prey.seen_at)
    }

    /// Keep close until it strikes, in so many seconds.
    fn pounce(&mut self, it: &mut Animal, prey: &Creature, left: f32) {
        let to = (prey.pos - it.pos).with_y(0.0);
        let way = if to.length() > BESIDE && self.gets_to(it, Aim::Player, prey.pos) {
            it.walk(&self.world, SPEED)
        } else {
            Vec3::ZERO
        };
        self.slips(it, way);
        it.turn_to(to);
        it.stalk.laughs = Some(left).filter(|&left| left > 0.0);
        if it.stalk.laughs.is_some() {
            return;
        }
        it.until_attack = RESTS;
        let Some(Bite { hurts, reach }) = it.kind.species().bite else { return };
        if self.gets_at_back(it, prey, reach) {
            let push = to.normalize_or_zero() * THROWS + Vec3::Y * 3.0;
            // Only whom it fights is shoved: see `Harm::done_by`.
            it.anger_at(prey.who, prey.pos, TICK);
            self.hurt(Actor::Animal(it), prey.who, Harm::bite(hurts, push));
        }
    }

    /// Run up to someone who looks elsewhere, from tree to tree, or straight if there's none on the way: how it moves.
    fn sneak_up(&mut self, it: &mut Animal, prey: &Creature) -> Vec3 {
        if it.stalk.waits > 0.0 {
            it.stalk.waits -= TICK;
            return Vec3::ZERO;
        }
        if it.is_under_way(Aim::Around) {
            let way = it.walk(&self.world, SPEED);
            if !it.is_under_way(Aim::Around) {
                it.route = None;
                if prey.pos.distance(it.pos) < CREEPS {
                    it.stalk.waits = WAITS;
                    // They may take it for the wind.
                    self.make_noise(Sound::Groan, it.middle());
                }
            }
            return way;
        }
        if self.ticks >= it.stalk.looks && !it.is_in_the_air() {
            it.stalk.looks = self.ticks + LOOKS;
            if self.finds_cover(it, prey) {
                return it.walk(&self.world, SPEED);
            }
        }
        self.gets_to(it, Aim::Player, prey.pos);
        it.walk(&self.world, SPEED)
    }

    /// Set it on its way to the nearest place to someone where they wouldn't see it. Returns whether there's one.
    fn finds_cover(&self, it: &mut Animal, prey: &Creature) -> bool {
        let far = |p: IVec3| paths::center(p).distance(prey.pos);
        let most = it.pos.distance(prey.pos) - NEARER;
        let is_cover =
            |p: IVec3| (COVER..most).contains(&far(p)) && is_hidden(&self.world, prey.seen_at, paths::center(p));
        let score = |p: IVec3, way: f32| if is_cover(p) { -far(p) - 0.3 * way } else { f32::MIN };
        let before = it.route.take();
        let gait = it.gait();
        it.pick(&self.world, &gait, Aim::Around, u32::MAX, score);
        let found = it.route.as_ref().and_then(|r| r.end()).is_some_and(is_cover);
        if !found {
            it.route = before;
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animals::Kind;
    use crate::generate::{Species, Tree};
    use crate::saplings::Stage;
    use crate::{Sim, TICK_RATE, made};

    #[test]
    fn it_fits_right_behind_a_trunk_from_all_around() {
        for i in 0..32 {
            let (x, z) = (i as f32 * 0.2).sin_cos();
            let way = Vec3::new(x, 0.0, z);
            let at = behind(Vec3::ZERO, 0.5, way * 5.0).unwrap();
            let gap = at.x.abs().max(at.z.abs()) - 0.5 - WIDTH / 2.0;
            assert!((gap - OFF_BARK).abs() < 1e-4 && at.normalize().dot(way) < -0.999, "{at}");
        }
    }

    #[test]
    fn it_is_in_view_up_to_the_corners_of_the_screen() {
        let gaze = Gaze { who: Who::Animal(0), eye: Point::from(Vec3::ZERO), way: Vec3::X };
        let toward = |degrees: f32| gaze.is_toward(Point::from(Vec3::new(1.0, 0.0, degrees.to_radians().tan()) * 9.0));
        assert!(toward(71.0) && !toward(75.0) && !gaze.is_toward(Point::from(Vec3::NEG_X)));
    }

    #[test]
    fn nobody_sees_it_from_very_far_off() {
        let gaze = Gaze { who: Who::Animal(0), eye: Point::from(Vec3::ZERO), way: Vec3::X };
        let sees = [SEEN_FROM - 1.0, SEEN_FROM + 1.0].map(|far| gaze.is_toward(Point::from(Vec3::X * far)));
        assert_eq!(sees, [true, false]);
    }

    /// It on level ground, this far behind the player, who looks along +x, and the ground that it stands on.
    fn behind_back(far: f32) -> (Sim, IVec3) {
        let mut sim = made::sim(1, 2);
        sim.animals.spawning = false;
        let ground = sim.world.prepare(0, 0).floor().as_ivec3() - IVec3::Y;
        sim.clear_trees(ground.x, ground.z, 40);
        for (x, z) in (-24..=24).flat_map(|x| (-9..=9).map(move |z| (x, z))) {
            sim.world.set(ground + IVec3::new(x, 0, z), Block::Dirt);
            (1..12).for_each(|y| _ = sim.world.set(ground + IVec3::new(x, y, z), Block::Air));
        }
        let at = Point::from(ground.as_vec3() + Vec3::new(0.5, 1.0, 0.5));
        let mut it = Animal::at(Kind::Hidebehind, at);
        it.until_attack = 0.0;
        sim.entities.animals = vec![it].into();
        sim.entities.me.player.pos = at + Vec3::X * far;
        sim.entities.me.player.look_along(Vec3::X);
        (sim, ground)
    }

    fn ticks(sim: &mut Sim, seconds: f32, mut each: impl FnMut(&mut Sim) -> bool) -> bool {
        (0..(seconds * TICK_RATE) as u32).any(|_| {
            sim.ticks += 1;
            sim.entities.animals.iter_mut().for_each(|a| a.previous_pos = a.pos);
            sim.tick_animals();
            each(sim)
        })
    }

    fn is_hurt(sim: &mut Sim) -> bool {
        sim.entities.me.player.health < 100.0
    }

    fn laughs(sim: &mut Sim) -> bool {
        sim.entities.animals[0].stalk.laughs.is_some()
    }

    #[test]
    fn it_only_moves_while_nobody_sees_it() {
        let (mut sim, _) = behind_back(12.0);
        let at = |sim: &Sim| sim.entities.animals[0].pos;
        let start = at(&sim);
        sim.entities.me.player.look_along(Vec3::NEG_X);
        ticks(&mut sim, 1.0, |_| false);
        assert_eq!(at(&sim), start);
        sim.entities.me.player.look_along(Vec3::X);
        ticks(&mut sim, 0.8, |_| false);
        let moved = at(&sim);
        assert!(moved.distance(start) > 3.0);
        sim.entities.me.player.look_along(Vec3::NEG_X);
        ticks(&mut sim, 1.0, |_| false);
        assert!(at(&sim).distance(moved) < 0.05, "it stops at once");
    }

    #[test]
    fn it_laughs_and_strikes_unless_they_turn_around() {
        for turns in [false, true] {
            let (mut sim, _) = behind_back(8.0);
            assert!(ticks(&mut sim, 4.0, laughs) && !is_hurt(&mut sim));
            if turns {
                sim.entities.me.player.look_along(Vec3::NEG_X);
            }
            assert_eq!(ticks(&mut sim, LAUGHS + 1.0, is_hurt), !turns);
            assert_eq!(sim.entities.me.player.velocity.x > 1.0, !turns, "it throws them");
        }
    }

    #[test]
    fn it_comes_back_to_strike_again() {
        let (mut sim, _) = behind_back(8.0);
        for _ in 0..2 {
            sim.entities.me.player.health = 100.0;
            assert!(ticks(&mut sim, RESTS + 12.0, is_hurt));
        }
    }

    #[test]
    fn a_hit_makes_it_run_though_they_see_it() {
        let (mut sim, _) = behind_back(3.0);
        sim.entities.me.player.look_along(Vec3::NEG_X);
        let (me, at) = (sim.entities.me.id, sim.entities.me.player.pos);
        sim.entities.animals[0].blame(Some(Who::Player(me)), at);
        ticks(&mut sim, 2.0, |_| false);
        assert!(sim.entities.animals[0].pos.distance(at) > 8.0);
    }

    /// A tree that's so far along x from where it stands.
    fn plant(sim: &mut Sim, ground: IVec3, x: i32) -> Tree {
        let at = ground + IVec3::X * x;
        assert!(sim.grow_at(at, Block::PineSapling, Stage::Full));
        let tree = sim.world.tree_in(at.x, at.z).unwrap();
        assert_eq!(tree.species, Species::Pine);
        tree
    }

    #[test]
    fn it_keeps_the_trunk_between_them_as_they_walk_around_it() {
        let (mut sim, ground) = behind_back(8.0);
        plant(&mut sim, ground, 2);
        let trunk = sim.entities.animals[0].pos + Vec3::X * 2.0;
        let start = sim.entities.animals[0].pos;
        for i in 0..(3.0 * TICK_RATE) as u32 {
            // As fast as players walk.
            let way = glam::Vec2::from_angle(i as f32 * TICK * 4.5 / 6.0);
            sim.entities.me.player.pos = trunk + Vec3::new(way.x, 0.0, way.y) * 6.0;
            sim.entities.me.player.look_at(trunk + Vec3::Y);
            ticks(&mut sim, TICK * 1.01, |_| false);
            let eye = sim.entities.me.player.eye(1.0);
            assert!(is_hidden(&sim.world, eye, sim.entities.animals[0].pos), "{i}");
        }
        assert!(sim.entities.animals[0].pos.distance(start) > 1.0);
    }

    #[test]
    fn it_stops_behind_a_tree_on_its_way() {
        let (mut sim, ground) = behind_back(14.0);
        plant(&mut sim, ground, 7);
        assert!(ticks(&mut sim, 3.0, |sim| sim.entities.animals[0].stalk.waits > 0.0));
        let eye = sim.entities.me.player.eye(1.0);
        assert!(is_hidden(&sim.world, eye, sim.entities.animals[0].pos));
        sim.entities.me.player.look_along(Vec3::NEG_X);
        assert!(!ticks(&mut sim, 2.0, is_hurt) && is_hidden(&sim.world, eye, sim.entities.animals[0].pos));
    }

    #[test]
    fn it_does_not_strike_through_walls() {
        let (mut sim, ground) = behind_back(6.0);
        for (y, z) in (1..5).flat_map(|y| (-9..=9).map(move |z| (y, z))) {
            sim.world.set(ground + IVec3::new(5, y, z), Block::Stone);
            sim.world.set(ground + IVec3::new(8, y, z), Block::Stone);
        }
        for (x, z) in [(6, -3), (7, -3), (6, 3), (7, 3)] {
            (1..5).for_each(|y| _ = sim.world.set(ground + IVec3::new(x, y, z), Block::Stone));
        }
        assert!(!ticks(&mut sim, 4.0, |sim| laughs(sim) || is_hurt(sim)));
    }
}
