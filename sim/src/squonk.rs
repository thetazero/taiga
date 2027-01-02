//! Squonks, which are so ugly that they always cry. Their tears show where they went. One that can't get away from someone, or
//! is hit, dissolves into a puddle of tears, and pulls itself together once it's left alone. The puddle fits in a bucket, so
//! that's how to bring one home.

use crate::animals::{Animal, Kind};
use crate::body::{Body, InSnow};
use crate::hands::Target;
use crate::noise::hash01;
use crate::senses::Creature;
use crate::{Item, Material, Point, Setting, Sim, Sound, TICK, Turn};
use glam::Vec3;

/// Closer than this, in blocks, someone has it cornered.
const CORNERED: f32 = 2.0;
/// For how many seconds a hit has it dissolve.
const SHOCKED: f32 = 1.0;
/// A puddle stays one while anyone is this close, in blocks.
const LEFT_ALONE: f32 = 8.0;
/// Seconds that it takes to dissolve, and to pull itself together.
const DISSOLVES: f32 = 1.5;
const GATHERS: f32 = 10.0;
/// From this on, of 0 to 1, it's a puddle.
const PUDDLE: f32 = 0.5;

/// About how many seconds pass between two sobs, and while it's afraid.
const SOBS: f32 = 6.0;
const SOBS_AFRAID: f32 = 1.5;

/// How far it goes from one tear to the next, in blocks, and how many seconds those can be seen.
const TEAR_EVERY: f32 = 0.5;
pub const TEARS_LAST: f32 = 150.0;
/// How far apart those are at most that it cries in the same place, and how deep they fall, in blocks.
const SCATTERED: f32 = 0.6;
const FALL: f32 = 2.0;

/// How wide and high the puddle is, in blocks, and from how far off it's scooped up.
const WIDE: f32 = 1.3;
const HIGH: f32 = 0.25;
const REACH: f32 = 3.0;

/// How dissolved it is after another tick, 0 to 1, if someone is so far off, in blocks.
fn dissolves(dissolved: f32, nearest: f32, since_hit: f32) -> f32 {
    let is_cornered = nearest < CORNERED || since_hit < SHOCKED;
    let stays = dissolved >= PUDDLE && nearest < LEFT_ALONE;
    let by = if is_cornered || stays { TICK / DISSOLVES } else { -TICK / GATHERS };
    (dissolved + by).clamp(0.0, 1.0)
}

impl Animal {
    /// Whether it's a squonk that's a puddle now. Nothing can hit that.
    pub fn is_puddle(&self) -> bool {
        self.dissolved >= PUDDLE
    }
}

impl Turn<'_> {
    /// `feared` are all that prey fears, players too.
    pub(crate) fn tick_squonk(&mut self, squonk: &mut Animal, feared: &[Creature]) {
        let nearest = feared.iter().map(|c| c.pos.distance(squonk.pos)).fold(f32::INFINITY, f32::min);
        let was_puddle = squonk.is_puddle();
        let before = squonk.dissolved;
        squonk.dissolved = dissolves(before, nearest, squonk.since_hit);
        // Pulling itself together heals it, as nothing else does.
        if squonk.dissolved < before {
            let whole = squonk.life.health(squonk.kind);
            squonk.health = (squonk.health + whole * (before - squonk.dissolved) / PUDDLE).min(whole);
        }
        if squonk.is_puddle() {
            if !was_puddle {
                self.make_noise(Sound::Weep, squonk.middle());
                self.make_noise(Sound::Break(Material::Water), squonk.pos);
            }
            (squonk.doing, squonk.route) = (None, None);
            return squonk.step(&self.world, Vec3::ZERO, false);
        }
        self.tick_prey(squonk, feared);
        self.speak_idly(squonk, Sound::Weep, if squonk.fear > 0.0 { SOBS_AFRAID } else { SOBS });
    }
}

impl Sim {
    /// The puddle that the player looks at, if there's a bucket in hand to scoop it up with: where it is in
    /// `entities.animals`.
    pub(crate) fn to_scoop(&self) -> Option<usize> {
        self.entities.me.inventory.held().filter(|item| *item == Item::Bucket)?;
        let (eye, direction) = (self.entities.me.player.eye(1.0), self.entities.me.player.look_direction());
        let puddles = self.entities.animals.iter().enumerate().filter(|(_, a)| a.is_puddle() && !a.is_dead());
        let hits = puddles.filter_map(|(i, a)| {
            let pos = a.pos.with_y(self.world.on_snow(a.pos));
            let puddle = Body { pos, width: WIDE, height: HIGH, in_snow: InSnow::Solid, fits_flaps: false };
            Some((i, puddle.hit(eye, direction)?))
        });
        let (i, distance) = hits.min_by(|a, b| a.1.total_cmp(&b.1))?;
        let is_clear = self.room_toward(eye, direction, distance, 0.0) >= distance;
        let is_behind = self.sled_before(None, distance).is_some() || self.boat_before(None, distance).is_some();
        (distance <= REACH && is_clear && !is_behind).then_some(i)
    }

    pub(crate) fn scoop(&mut self, i: usize) {
        if self.entities.me.inventory.take(Item::Bucket, 1) {
            let at = self.entities.animals.remove(i).pos;
            self.entities.me.inventory.add(Item::BucketOfTears, 1);
            self.entities.me.hands.swing = Some(0.0);
            self.make_noise(Sound::Place(Material::Water), at);
        }
    }

    /// Pour one out in front of what's looked at.
    pub(crate) fn pour_out(&mut self, target: Target) {
        let is_free = self.world.at(target.front).is_some_and(|block| !block.is_solid());
        if is_free && self.entities.me.inventory.take(Item::BucketOfTears, 1) {
            let at = Point::from(target.front.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
            let mut squonk = Animal::at(Kind::Squonk, at);
            squonk.dissolved = 1.0;
            self.entities.animals.push(squonk);
            self.entities.me.inventory.add(Item::Bucket, 1);
            self.entities.me.hands.swing = Some(0.0);
            self.make_noise(Sound::Place(Material::Water), at);
        }
    }
}

/// One that fell on the ground.
pub struct Tear {
    pub at: Point,
    /// The `Sim::time` when it did.
    pub since: f64,
}

/// The trails of tears. Only a client has any.
#[derive(Default)]
pub struct Tears(Vec<Tear>);

impl Setting {
    pub fn tears(&self) -> &[Tear] {
        &self.tears.0
    }

    /// As time has gone by, animals have moved, and the ground may have changed.
    pub(crate) fn shed_tears(&mut self, animals: &[Animal]) {
        let now = self.time;
        let mut tears = std::mem::take(&mut self.tears.0);
        // Time may also have been set back.
        tears.retain(|tear| {
            (0.0..f64::from(TEARS_LAST)).contains(&(now - tear.since)) && self.tear_lands(tear.at, 0.1).is_some()
        });
        for squonk in animals.iter().filter(|a| a.kind == Kind::Squonk && !a.is_dead() && !a.is_puddle()) {
            let went = squonk.moved().with_y(0.0).length();
            let [before, after] = [squonk.walked - went, squonk.walked].map(|walked| (walked / TEAR_EVERY).floor());
            if after > before {
                let pos = squonk.pos.with_y(self.world.on_snow(squonk.pos));
                let [x, z] = [pos.raw().x, pos.raw().z].map(|v| (v * 64.0) as i32);
                let [x, z] = [0, 1].map(|n| (hash01(0x7EA2 + n, x, z) - 0.5) * SCATTERED);
                let lands = self.tear_lands(pos + Vec3::new(x, 0.0, z), FALL);
                tears.extend(lands.map(|at| Tear { at, since: now }));
            }
        }
        self.tears.0 = tears;
    }

    /// Where a tear comes to lie that falls from there, if there's ground or snow less than `fall` below.
    fn tear_lands(&self, from: Point, fall: f32) -> Option<Point> {
        // From a bit above, as it may lie right on the ground already.
        let above = from + Vec3::Y * 0.05;
        let far = self.free_toward(above, Vec3::NEG_Y, fall);
        let at = above + Vec3::NEG_Y * far;
        // Not in a wall, or in water.
        (far > 0.0 && far < fall && !self.world.is_in_water(at)).then_some(at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Block, TICK_RATE, made};
    use glam::IVec3;

    /// How dissolved it is after so many seconds with someone this far off.
    fn after(seconds: f32, nearest: f32, from: f32) -> f32 {
        (0..(seconds * TICK_RATE as f32) as u32).fold(from, |dissolved, _| dissolves(dissolved, nearest, f32::MAX))
    }

    #[test]
    fn it_dissolves_when_cornered_and_gathers_once_it_is_left_alone() {
        assert!(after(0.3, 1.0, 0.0) < PUDDLE, "it has a moment to get away");
        assert!(after(1.0, 1.0, 0.0) >= PUDDLE);
        assert_eq!(after(60.0, CORNERED + 0.1, 0.0), 0.0);
        assert_eq!(after(60.0, LEFT_ALONE - 0.1, 1.0), 1.0);
        assert!(after(GATHERS * 0.6, LEFT_ALONE + 0.1, 1.0) < PUDDLE);
        assert!(dissolves(0.0, f32::INFINITY, 0.0) > 0.0, "a hit does it, too");
    }

    /// One at the player's feet, in a pen that it can't get out of, and a few seconds later.
    fn cornered() -> (Sim, IVec3) {
        let mut sim = made::sim(1, 1);
        sim.animals.spawning = false;
        let top = sim.world.prepare(0, 0).floor().as_ivec3();
        for (x, z) in (-2..=2).flat_map(|x| (-2..=2).map(move |z| (x, z))) {
            sim.world.set(top + IVec3::new(x, -1, z), Block::Planks);
            let is_wall = x.abs() == 2 || z.abs() == 2;
            (0..4).for_each(|y| {
                sim.world.set(top + IVec3::new(x, y, z), if is_wall { Block::Planks } else { Block::Air })
            });
        }
        let middle = Point::from(top.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
        sim.entities.me.player.pos = middle;
        sim.entities.animals = vec![Animal::at(Kind::Squonk, middle + Vec3::X)].into();
        for _ in 0..3 * TICK_RATE as u32 {
            sim.ticks += 1;
            sim.tick_animals();
        }
        (sim, top)
    }

    #[test]
    fn one_in_a_corner_is_scooped_up_and_poured_out_again() {
        let (mut sim, top) = cornered();
        assert!(sim.entities.animals[0].is_puddle() && sim.hitboxes(1.0).is_empty());
        let (eye, at) = (sim.entities.me.player.eye(1.0), sim.entities.animals[0].pos);
        let way = (at - eye).normalize();
        (sim.entities.me.player.yaw, sim.entities.me.player.pitch) = (way.x.atan2(-way.z), way.y.asin());
        assert_eq!(sim.to_scoop(), None, "not with bare hands");
        sim.entities.me.inventory.add(Item::Bucket, 1);
        let i = sim.to_scoop().expect("it's in reach");
        let between = eye + (at - eye) * 0.6;
        sim.entities.sleds = vec![crate::sleds::Sled::at(between, 0.0)].into();
        assert_eq!(sim.to_scoop(), None, "not through a sled");
        sim.entities.sleds = vec![].into();
        sim.world.set(top + IVec3::X, Block::Slab);
        sim.entities.animals[i].pos.y += 0.5;
        assert_eq!(sim.to_scoop(), Some(i), "off a slab, too");
        sim.scoop(i);
        let count = |sim: &Sim| [Item::Bucket, Item::BucketOfTears].map(|item| sim.entities.me.inventory.count(item));
        assert!(sim.entities.animals.is_empty() && count(&sim) == [0, 1]);
        sim.pour_out(Target { pos: top - IVec3::Y, front: top });
        assert!(sim.entities.animals[0].is_puddle() && count(&sim) == [1, 0]);
    }

    #[test]
    fn one_that_was_hurt_is_whole_again_once_it_has_pulled_itself_together() {
        let (mut sim, _) = cornered();
        sim.entities.animals[0].health = 1.0;
        sim.entities.me.player.pos += Vec3::X * 50.0;
        for _ in 0..(GATHERS * 1.1) as i32 * TICK_RATE as i32 {
            sim.ticks += 1;
            sim.tick_animals();
        }
        let squonk = &sim.entities.animals[0];
        assert!(squonk.dissolved == 0.0 && squonk.health == Kind::Squonk.health());
    }

    #[test]
    fn its_tears_show_where_it_went_until_they_dry() {
        let mut sim = made::sim(1, 1);
        let top = sim.world.prepare(0, 0).floor().as_ivec3();
        // Along the edge of a step, so that some fall down that.
        for (x, z) in (-1..6).flat_map(|x| (-2..=2).map(move |z| (x, z))) {
            (-2..3).for_each(|y| {
                let is_ground = y < if z < 0 { -1 } else { 0 };
                sim.world.set(top + IVec3::new(x, y, z), if is_ground { Block::Planks } else { Block::Air })
            });
        }
        let mut squonk = Animal::at(Kind::Squonk, Point::from(top.as_vec3()));
        for _ in 0..40 {
            squonk.previous_pos = squonk.pos;
            squonk.pos += Vec3::X * 0.1;
            squonk.walked += 0.1;
            sim.shed_tears(std::slice::from_ref(&squonk));
        }
        assert!((7..=8).contains(&sim.tears().len()), "{}", sim.tears().len());
        let off = |tear: &Tear| tear.at - Point::from(top.as_vec3());
        let is_down = |tear: &Tear| off(tear).z < 0.0;
        let lies = |tear: &Tear| off(tear).y + if is_down(tear) { 1.0 } else { 0.0 };
        assert!(sim.tears().iter().all(|tear| lies(tear).abs() < 0.01), "none hang in the air");
        let down = sim.tears().iter().filter(|tear| is_down(tear)).count();
        assert!(down > 0 && down < sim.tears().len());
        (-1..6).for_each(|x| (0..=2).for_each(|z| sim.world.set(top + IVec3::new(x, -1, z), Block::Air)));
        sim.shed_tears(&[]);
        assert_eq!(sim.tears().len(), down, "those go whose ground is dug out");
        sim.time += f64::from(TEARS_LAST) + 1.0;
        sim.shed_tears(&[]);
        assert!(sim.tears().is_empty());
    }
}
