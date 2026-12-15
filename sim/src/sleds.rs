//! Sleds, for moving crates with what's in them. They glide on snow and ice, and hardly move on bare ground. A player
//! pulls one by its rope, or ties that to a tame deer: see `tame`.

use crate::Point;
use crate::body::{Body, GAP};
use crate::food::{Batch, Holder, Stored};
use crate::item::Item;
use crate::load::too_heavy;
use crate::player::GRAVITY;
use crate::players::PlayerId;
use crate::shape::Part;
use crate::{Block, Player, Sim, Sound, TICK, Target, World};
use glam::{IVec3, Quat, Vec3};
use serde::{Deserialize, Serialize};

/// How many crates fit on one.
pub const CRATES: usize = 4;
/// How big a crate is on it.
pub const CRATE_SIZE: f32 = 0.62;
/// The frame, around where it stands. Its front is along -z.
pub const FRAME: (Vec3, Vec3) = (Vec3::new(-0.66, 0.0, -1.0), Vec3::new(0.66, 0.3, 0.72));
/// How wide and high it is to what it bumps into: it gets through doors.
const WIDTH: f32 = 0.9;
const HEIGHT: f32 = 0.9;
/// How far behind the player it is when it's pulled, from middle to middle, and how far it's lost.
const ROPE: f32 = 2.3;
const LOST: f32 = 5.0;
/// How close the player gets to it before it's pushed.
const PUSHED: f32 = 0.8;
/// The most it moves in a tick, in blocks.
const FASTEST: f32 = 0.25;
/// What it's pulled up: what the player can jump onto.
const CLIMBS: f32 = 1.3;
/// How much of its weight is felt when it's moved: on packed snow or ice, on loose snow, and on anything else.
const ON_PACKED: f32 = 0.1;
const ON_LOOSE: f32 = 0.2;
const ON_GROUND: f32 = 1.2;
/// How far it can be from a crate that's loaded onto it.
const LOADS_FROM: f32 = 4.0;
/// Seconds to unload a crate, or to take the sled.
const UNLOADING: f32 = 0.5;
/// How deep it's in the water when it floats, in blocks, and how fast it comes up, in blocks per second.
const UNDER: f32 = 0.06;
const FLOATS: f32 = 1.5;
/// How fast it sinks, in blocks per second.
const SINKS: f32 = 0.8;
/// How many times its weight in water wood pushes aside.
const BUOYANCY: f32 = 2.0;

/// Who a sled's rope is tied to, or held by.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Puller {
    Player(PlayerId),
    /// The `id` of its `Life`.
    Animal(u32),
}

/// A crate on a sled.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Loaded {
    pub stored: Option<Stored>,
}

impl Loaded {
    pub(crate) fn weight(&self) -> f32 {
        Item::Block(Block::Crate).weight() + self.stored.as_ref().map_or(0.0, Stored::weight)
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Sled {
    /// The middle of its bottom.
    pub pos: Point,
    /// Where it was a tick ago, for drawing in between.
    pub previous_pos: Point,
    /// Which way its front is, like the player's.
    pub yaw: f32,
    pub previous_yaw: f32,
    /// Who has its rope.
    pub pulled: Option<Puller>,
    pub crates: [Option<Loaded>; CRATES],
    pub(crate) falling: f32,
    pub(crate) on_ground: bool,
    /// How far it still has to rise after a step up, to the eye.
    pub(crate) rise: f32,
    /// How far over that the snow holds it, which feet would sink into.
    pub(crate) lift: f32,
}

/// What of a sled is pointed at.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum SledPart {
    Frame,
    Crate(usize),
}

impl Sled {
    pub fn at(pos: impl Into<Point>, yaw: f32) -> Self {
        let pos = pos.into();
        Self {
            pos,
            previous_pos: pos,
            yaw,
            previous_yaw: yaw,
            pulled: None,
            crates: Default::default(),
            falling: 0.0,
            on_ground: false,
            rise: 0.0,
            lift: 0.0,
        }
    }

    /// Where a point on it is in the world, if the sled were at zero.
    pub fn turn(yaw: f32) -> Quat {
        Quat::from_rotation_y(-yaw)
    }

    /// The middle of the bottom of a crate on it.
    pub fn crate_at(i: usize) -> Vec3 {
        let (x, z) = ([-0.5, 0.5][i % 2], [-0.5, 0.5][i / 2]);
        Vec3::new(x * (CRATE_SIZE + 0.02), FRAME.1.y, 0.05 + z * (CRATE_SIZE + 0.02))
    }

    /// Where it's drawn, and its yaw, `t` (0 to 1) of the way from the last tick to this one.
    pub fn drawn(&self, t: f32) -> (Point, f32) {
        let turned = angle(self.yaw - self.previous_yaw);
        (self.previous_pos.lerp(self.pos, t) + Vec3::Y * (self.lift - self.rise), self.previous_yaw + turned * t)
    }

    pub(crate) fn hold_still(&mut self) {
        (self.previous_pos, self.previous_yaw) = (self.pos, self.yaw);
    }

    pub fn weight(&self) -> f32 {
        Item::Sled.weight() + self.crates.iter().flatten().map(Loaded::weight).sum::<f32>()
    }

    /// Whether it's too heavy to float. It has no sides to keep water out, so only its wood and the crates' bears it.
    fn sinks(&self) -> bool {
        let crates = self.crates.iter().flatten().count() as f32;
        let wood = Item::Sled.weight() + crates * Item::Block(Block::Crate).weight();
        self.weight() > BUOYANCY * wood
    }

    /// How much of its weight strains ice: as much as if the player carried it.
    pub(crate) fn load(&self) -> f32 {
        too_heavy(self.weight())
    }

    pub(crate) fn cell(&self) -> IVec3 {
        (self.pos + Vec3::Y * 0.1).floor().as_ivec3()
    }

    pub(crate) fn body(&self) -> Body {
        Body { pos: self.pos, width: WIDTH, height: HEIGHT, sinks: 0 }
    }

    /// The first crate with food in it.
    pub(crate) fn food(&self) -> Option<usize> {
        let is_food = |l: &Loaded| l.stored.as_ref().is_some_and(|s| s.item.keeps().is_some());
        self.crates.iter().position(|l| l.as_ref().is_some_and(is_food))
    }

    fn has_room(&self) -> bool {
        self.crates.iter().any(Option::is_none)
    }

    fn is_empty(&self) -> bool {
        self.crates.iter().all(Option::is_none)
    }

    /// How far along a ray it's hit, and where.
    fn hit(&self, from: Point, direction: Vec3) -> Option<(f32, SledPart)> {
        let back = Self::turn(self.yaw).inverse();
        let (from, direction) = (back * (from - self.pos - Vec3::Y * self.lift), back * direction);
        let half = Vec3::new(CRATE_SIZE / 2.0, 0.0, CRATE_SIZE / 2.0);
        let crates = (0..CRATES).filter(|&i| self.crates[i].is_some()).map(|i| {
            let at = Self::crate_at(i);
            (SledPart::Crate(i), at - half, at + half + Vec3::Y * CRATE_SIZE)
        });
        crates
            .chain([(SledPart::Frame, FRAME.0, FRAME.1)])
            .filter_map(|(part, min, max)| Some((Part { min, max, capped: false }.hit(from, direction)?.0, part)))
            .min_by(|a, b| a.0.total_cmp(&b.0))
    }

    /// How much of its weight is felt here.
    fn friction(&self, world: &World) -> f32 {
        let (cell, below) = (self.cell(), (self.pos + Vec3::NEG_Y * 0.1).floor().as_ivec3());
        let on = |x: i32, z: i32| {
            let at = |p: IVec3| IVec3::new(x, p.y, z);
            match [at(cell), at(below)].into_iter().find_map(|p| world.layers_at(p)) {
                Some((_, true)) => Some(ON_PACKED),
                Some((_, false)) => Some(ON_LOOSE),
                None if world.at(at(below)).is_some_and(Block::is_any_ice) => Some(ON_PACKED),
                None => world.at(at(below)).is_some_and(Block::is_solid).then_some(ON_GROUND),
            }
        };
        // At the edge of a step, its middle hangs in the air.
        let around = || {
            let (lo, hi) = (self.body().min().floor().as_ivec3(), self.body().max().floor().as_ivec3());
            let columns = (lo.x..=hi.x).flat_map(|x| (lo.z..=hi.z).map(move |z| (x, z)));
            columns.filter_map(|(x, z)| on(x, z)).max_by(f32::total_cmp)
        };
        on(cell.x, cell.z).or_else(around).unwrap_or(ON_GROUND)
    }

    /// How far it would sink into loose snow.
    fn snow_over(&self, world: &World) -> f32 {
        let below = (self.pos + Vec3::NEG_Y * 0.1).floor().as_ivec3();
        let top = |p: IVec3| Some(p.y as f32 + f32::from(world.layers_at(p).filter(|s| !s.1)?.0) / 8.0);
        [self.cell(), below].into_iter().find_map(top).map_or(0.0, |top| (top - self.pos.y).clamp(0.0, 0.5))
    }

    /// Get out of snow that fell where it is, or anything else.
    fn rise_out(&mut self, world: &World) {
        if self.body().touched(world).is_empty() {
            return;
        }
        let start = self.pos.y;
        let mut touched = Vec::new();
        for i in 1.. {
            // Snow gets deep while nobody's there.
            if i > 16 && !touched.iter().any(|&p| world.snow_at(p).is_some()) {
                break;
            }
            self.pos.y = ((start * 8.0).floor() + i as f32) / 8.0 + GAP;
            touched = self.body().touched(world);
            if touched.is_empty() {
                return;
            }
        }
        self.pos.y = start;
    }

    /// What it does by itself.
    fn tick(&mut self, world: &World) {
        self.hold_still();
        if world.at(self.cell()).is_none() {
            return;
        }
        self.rise *= (-14.0 * TICK).exp();
        self.rise_out(world);
        self.lift += (self.snow_over(world) - self.lift) * (1.0 - (-14.0 * TICK).exp());
        let surface = (self.pos + Vec3::Y * UNDER).floor().as_ivec3();
        let in_water = world.at(surface).is_some_and(Block::is_water);
        let floats = in_water && !self.sinks();
        if floats {
            let up = (surface.y as f32 + world.fill(surface) - UNDER - self.pos.y) * 4.0;
            let deep = world.at(surface + IVec3::Y).is_some_and(Block::is_water);
            self.falling = if deep { -FLOATS } else { -up.clamp(-FLOATS, FLOATS) };
        } else if in_water {
            self.falling = SINKS;
        } else {
            self.falling = (self.falling + GRAVITY * TICK).min(50.0);
        }
        let wanted = -self.falling * TICK;
        let moved = self.body().free_distance(world, 1, wanted);
        self.pos.y += moved;
        self.on_ground = floats || moved != wanted;
        if moved != wanted {
            self.falling = 0.0;
        }
    }

    /// Let a player pull or push it. Returns how much weight they feel of it.
    fn be_moved(&mut self, world: &World, who: PlayerId, player: &Player) -> f32 {
        if world.at(self.cell()).is_none() {
            return 0.0;
        }
        let who = Puller::Player(who);
        if let Some(felt) = self.be_pulled(world, who, player.pos, player.pos != player.previous_pos) {
            return felt;
        }
        let to = player.pos - self.pos;
        let across = to.with_y(0.0);
        let (far, way) = (across.length(), across.normalize_or_zero());
        if far < PUSHED && to.y.abs() < HEIGHT {
            self.go(world, -way * (PUSHED - far).min(FASTEST), false);
            return self.weight() * self.friction(world);
        }
        0.0
    }

    /// Go after who's at a point, if they have its rope, unless they've got too far. Returns how much weight they feel.
    fn be_pulled(&mut self, world: &World, who: Puller, at: Point, moves: bool) -> Option<f32> {
        if self.pulled != Some(who) {
            return None;
        }
        let to = at - self.pos;
        if to.length() > LOST {
            self.pulled = None;
            return None;
        }
        let across = to.with_y(0.0);
        let (far, way) = (across.length(), across.normalize_or_zero());
        if far > ROPE {
            self.go(world, way * (far - ROPE).min(FASTEST), moves);
            let turn = angle(way.x.atan2(-way.z) - self.yaw);
            self.yaw = (self.yaw + turn * (1.0 - (-6.0 * TICK).exp())).rem_euclid(std::f32::consts::TAU);
        }
        Some(self.weight() * self.friction(world))
    }

    /// Move across the ground. `around` is whether to get around what's in the way.
    fn go(&mut self, world: &World, by: Vec3, around: bool) {
        let turns: &[f32] = if around { &[0.0, 0.8, -0.8, 1.4, -1.4] } else { &[0.0] };
        let slid = |turn: f32| self.slid(world, Quat::from_rotation_y(turn) * by);
        let is_far = |p: &Point| (*p - self.pos).with_y(0.0).length() > 0.5 * by.length();
        let to = turns.iter().map(|&turn| slid(turn)).find(is_far).unwrap_or_else(|| slid(0.0));
        self.rise += (to.y - self.pos.y).max(0.0);
        self.pos = to.into();
    }

    /// Where it gets to.
    fn slid(&self, world: &World, by: Vec3) -> Point {
        let mut body = self.body();
        for axis in [0, 2] {
            let moved = body.free_distance(world, axis, by[axis]);
            if moved != by[axis] && self.on_ground {
                let mut raised = body;
                raised.pos.y += body.free_distance(world, 1, CLIMBS);
                let further = raised.free_distance(world, axis, by[axis]);
                if further.abs() > moved.abs() {
                    raised.pos[axis] += further;
                    raised.pos.y += raised.free_distance(world, 1, body.pos.y - raised.pos.y);
                    body = raised;
                    continue;
                }
            }
            body.pos[axis] += moved;
        }
        body.pos
    }
}

/// The same angle, from -PI to PI.
pub(crate) fn angle(a: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    (a + PI).rem_euclid(TAU) - PI
}

impl Sim {
    pub(crate) fn tick_sleds(&mut self) {
        self.sleds.iter_mut().for_each(|sled| sled.tick(&self.world));
        self.each_up(|sim| {
            let (world, player) = (&sim.world, &sim.player);
            sim.player.pull = sim.sleds.iter_mut().map(|sled| sled.be_moved(world, sim.id, player)).sum();
        });
        self.animals.all.iter_mut().for_each(|animal| animal.pull = None);
        for sled in &mut self.sleds {
            let Some(who @ Puller::Animal(id)) = sled.pulled else { continue };
            // Where it isn't loaded yet, it waits, as animals do.
            if self.world.at(sled.cell()).is_none() {
                continue;
            }
            let puller = self.animals.all.iter_mut().find(|a| a.life.id == id && !a.is_dead());
            match puller {
                Some(a) => a.pull = sled.be_pulled(&self.world, who, a.pos, a.pos != a.previous_pos),
                None => sled.pulled = None,
            }
        }
    }

    /// Which sled is in front of what's behind it, if it's in reach.
    pub(crate) fn sled_before(&self, target: Option<Target>, reach: f32) -> Option<(usize, SledPart)> {
        let (eye, direction) = (self.player.eye(1.0), self.player.look_direction());
        let hits = self.sleds.iter().enumerate().filter_map(|(i, s)| Some((i, s.hit(eye.into(), direction)?)));
        let (i, (far, part)) = hits.min_by(|a, b| a.1.0.total_cmp(&b.1.0))?;
        let block = target.and_then(|t| {
            let hits = self.world.aimed_at(t.pos).into_iter().filter_map(|p| Some(p.hit(eye, direction)?.0));
            hits.min_by(f32::total_cmp)
        });
        (far <= reach && block.is_none_or(|b| far < b)).then_some((i, part))
    }

    /// Put a sled where the player looks, if there's room.
    pub(crate) fn place_sled(&mut self, target: Target) {
        let mut sled = Sled::at(target.front.as_vec3() + Vec3::new(0.5, GAP, 0.5), self.player.yaw);
        sled.rise_out(&self.world);
        let is_free = sled.body().touched(&self.world).is_empty() && !self.someone_overlaps(target.front);
        if is_free && self.inventory.take(Item::Sled, 1) {
            self.block_noise(Sound::Place, Block::Planks, sled.cell());
            self.sleds.push(sled);
        }
    }

    /// Put a crate on a sled or use one that's there, or else take its rope or let go of it.
    pub(crate) fn use_sled(&mut self, i: usize, part: SledPart, pressed: bool) {
        let is_crate = self.inventory.held() == Some(Item::Block(Block::Crate));
        if pressed
            && is_crate
            && let Some(free) = self.sleds[i].crates.iter().position(Option::is_none)
        {
            if self.inventory.take(Item::Block(Block::Crate), 1) {
                self.sleds[i].crates[free] = Some(Loaded::default());
                self.block_noise(Sound::Place, Block::Crate, self.sleds[i].cell());
            }
            return;
        }
        match part {
            SledPart::Crate(n) => self.use_stored(Holder::Sled(i, n), Block::Crate, self.sleds[i].cell(), pressed),
            SledPart::Frame if pressed => {
                let drops = self.sleds[i].pulled == Some(Puller::Player(self.id));
                self.let_go();
                if !drops {
                    self.sleds[i].pulled = Some(Puller::Player(self.id));
                }
            }
            SledPart::Frame => {}
        }
    }

    /// Unload what's pointed at: a full crate next to the player. Or take the sled, if it's empty. Returns
    /// whether that's done.
    pub(crate) fn unload(&mut self, i: usize, part: SledPart) -> bool {
        let sled = &self.sleds[i];
        let from = sled.pos + Vec3::Y * 0.6;
        let one = Batch { rot: 0.0, count: 1 };
        match part {
            SledPart::Frame if !sled.is_empty() => return false,
            SledPart::Frame => {
                self.sleds.remove(i);
                self.drop_item(Item::Sled, one, from);
            }
            SledPart::Crate(n) if sled.crates[n].as_ref().is_some_and(|l| l.stored.is_some()) => {
                let Some(p) = self.spot_by(i) else { return false };
                let stored = self.sleds[i].crates[n].take().and_then(|l| l.stored);
                self.world.set(p, Block::Crate);
                self.crates.extend(stored.map(|s| (p, s)));
                self.block_noise(Sound::Place, Block::Crate, p);
                return true;
            }
            SledPart::Crate(n) => {
                self.sleds[i].crates[n] = None;
                self.drop_item(Item::Block(Block::Crate), one, from);
            }
        }
        self.block_noise(Sound::Break, Block::Crate, from.floor().as_ivec3());
        true
    }

    /// How long that takes, in seconds.
    pub(crate) fn unloading_time(&self, i: usize, part: SledPart) -> f32 {
        if part == SledPart::Frame && !self.sleds[i].is_empty() { f32::INFINITY } else { UNLOADING }
    }

    /// Where a crate from a sled goes: on the ground by it, as close to the player as there's room.
    fn spot_by(&self, i: usize) -> Option<IVec3> {
        let sled = &self.sleds[i];
        let middle = sled.cell();
        let around = (-2..=2).flat_map(|x| (-1..=1).flat_map(move |y| (-2..=2).map(move |z| IVec3::new(x, y, z))));
        let far = |p: &IVec3, from: Point| from.distance(p.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
        let is_free = |p: &IVec3| self.takes_crate(*p) && far(p, sled.pos.with_y(p.y as f32)) > 1.2;
        let spots = around.map(|d| middle + d).filter(is_free);
        spots.min_by(|a, b| far(a, self.player.pos).total_cmp(&far(b, self.player.pos)))
    }

    /// Whether there's room for a crate here, on the ground.
    pub(crate) fn takes_crate(&self, p: IVec3) -> bool {
        let room = |b: Block| b == Block::Air || b.is_plant() || b.is_thin_snow();
        self.world.at(p).is_some_and(room)
            && self.world.buried(p) < 8
            && self.world.at(p - IVec3::Y).is_some_and(|b| b.is_solid() && !b.is_thin_snow() && !b.has_step())
            && !self.is_occupied(p, Block::Crate)
    }

    /// The nearest sled that a crate could be loaded onto.
    pub(crate) fn sled_for(&self, crate_at: IVec3) -> Option<usize> {
        let far = |s: &Sled| s.pos.distance(crate_at.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
        let near = self.sleds.iter().enumerate().filter(|(_, s)| s.has_room() && far(s) < LOADS_FROM);
        near.min_by(|a, b| far(a.1).total_cmp(&far(b.1))).map(|(i, _)| i)
    }

    /// Put a crate that's in the world on a sled, with what's in it.
    pub(crate) fn load_sled(&mut self, i: usize, p: IVec3) {
        let Some(free) = self.sleds[i].crates.iter().position(Option::is_none) else { return };
        let stored = self.crates.remove(&p);
        self.gather(p, Block::Crate);
        self.sleds[i].crates[free] = Some(Loaded { stored });
        self.block_noise(Sound::Place, Block::Crate, p);
    }
}
