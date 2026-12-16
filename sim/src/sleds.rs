//! Sleds, for moving crates with what's in them. They glide on snow and ice, and hardly move on bare ground. A player
//! pulls one by its rope, or ties that to a tame deer: see `tame`.
//!
//! Carts are the same, but on wheels. They roll on `rails`, the most easily of all, and go on by themselves once they're
//! pushed. Anywhere else, they hardly move. A player can sit in one that has no crates on it, and push off from there.
//! Rails break under those that are too heavy for them, with who's in them.

use crate::boats::{BODY, IN_WATER};
use crate::body::{Body, GAP};
use crate::food::{Batch, Holder, Stored};
use crate::item::Item;
use crate::load::{self, too_heavy};
use crate::places::Places;
use crate::player::GRAVITY;
use crate::players::PlayerId;
use crate::rails::{Rolled, holds, pulls_down};
use crate::shape::Part;
use crate::{Block, Player, Point, Sim, Sound, TICK, Target, World};
use glam::{IVec3, Quat, Vec3};
use serde::{Deserialize, Serialize};

/// How many crates fit on one.
pub const CRATES: usize = 4;
/// How big a crate is on it.
pub const CRATE_SIZE: f32 = 0.62;
/// The same on a cart, which fits between walls that are a block apart.
pub const CART_CRATE_SIZE: f32 = 0.44;
/// The frame, around where it stands. Its front is along -z.
pub const FRAME: (Vec3, Vec3) = (Vec3::new(-0.66, 0.0, -1.0), Vec3::new(0.66, 0.3, 0.72));
pub const CART_FRAME: (Vec3, Vec3) = (Vec3::new(-0.48, 0.0, -0.52), Vec3::new(0.48, 0.36, 0.52));
/// How close carts on rails get to each other, from middle to middle.
const APART: f32 = 1.06;
/// How fast a cart gets by itself, in blocks per second.
const FASTEST_ROLL: f32 = 12.0;
/// How straight along the rails a cart has to be pushed to move: the cosine of the angle between them.
const ALONG: f32 = 0.3;
/// How quickly a cart turns along with the rails, per second.
const TURNS: f32 = 25.0;
/// How far the wheels of a cart are from its middle, along it.
pub const AXLE: f32 = 0.28;
/// How wide and high it is to what it bumps into: it gets through doors.
const WIDTH: f32 = 0.9;
const HEIGHT: f32 = 0.9;
/// The same with someone in it, and how wide and high their head is, which has to fit under what's over rails.
const RIDDEN_HEIGHT: f32 = 1.4;
const HEAD: f32 = 0.5;
/// Where someone in a cart is, as if they stood there.
const SEAT: Vec3 = Vec3::new(0.0, 0.05, 0.34);
/// How fast they get a light cart by themselves, in blocks per second, and how much faster in a second.
const RIDES: f32 = 6.0;
const STARTS: f32 = 3.0;
/// How much what they look aside counts at a junction, next to which way they go.
const STEERS: f32 = 2.0;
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
    /// How far up its front points, in radians.
    pub pitch: f32,
    pub previous_pitch: f32,
    /// Whether it's a cart.
    pub wheels: bool,
    /// How fast it rolls along rails by itself, as if they were level.
    pub(crate) rolling: Vec3,
    /// Who has its rope.
    pub pulled: Option<Puller>,
    /// Who sits in it, if it's a cart, and how much they weigh with what they carry.
    pub rider: Option<PlayerId>,
    pub(crate) bears: f32,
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
            pitch: 0.0,
            previous_pitch: 0.0,
            wheels: false,
            rolling: Vec3::ZERO,
            pulled: None,
            rider: None,
            bears: 0.0,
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

    pub fn cart_at(pos: Vec3, yaw: f32) -> Self {
        Self { wheels: true, ..Self::at(pos, yaw) }
    }

    /// What it's carried as.
    pub fn item(&self) -> Item {
        if self.wheels { Item::Cart } else { Item::Sled }
    }

    pub fn frame(&self) -> (Vec3, Vec3) {
        if self.wheels { CART_FRAME } else { FRAME }
    }

    pub fn crate_size(&self) -> f32 {
        if self.wheels { CART_CRATE_SIZE } else { CRATE_SIZE }
    }

    /// The middle of the bottom of a crate on it.
    pub fn crate_at(&self, i: usize) -> Vec3 {
        let (x, z) = ([-0.5, 0.5][i % 2], [-0.5, 0.5][i / 2]);
        let (apart, back) = (self.crate_size() + 0.02, if self.wheels { 0.0 } else { 0.05 });
        Vec3::new(x * apart, self.frame().1.y, back + z * apart)
    }

    /// How it's turned as it's drawn, `t` (0 to 1) of the way from the last tick to this one.
    pub fn turned(&self, t: f32) -> Quat {
        let pitch = self.previous_pitch + (self.pitch - self.previous_pitch) * t;
        Self::turn(self.drawn(t).1) * Quat::from_rotation_x(pitch)
    }

    /// Where it's drawn, and its yaw, `t` (0 to 1) of the way from the last tick to this one.
    pub fn drawn(&self, t: f32) -> (Point, f32) {
        let turned = angle(self.yaw - self.previous_yaw);
        (self.previous_pos.lerp(self.pos, t) + Vec3::Y * (self.lift - self.rise), self.previous_yaw + turned * t)
    }

    pub(crate) fn hold_still(&mut self) {
        (self.previous_pos, self.previous_yaw, self.previous_pitch) = (self.pos, self.yaw, self.pitch);
    }

    pub fn weight(&self) -> f32 {
        self.item().weight() + self.bears + self.crates.iter().flatten().map(Loaded::weight).sum::<f32>()
    }

    /// Whether it's too heavy to float. It has no sides to keep water out, so only its wood and the crates' bears it.
    fn sinks(&self) -> bool {
        let crates = self.crates.iter().flatten().count() as f32;
        let wood = self.item().weight() + crates * Item::Block(Block::Crate).weight();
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
        let height = if self.rider.is_some() { RIDDEN_HEIGHT } else { HEIGHT };
        Body { pos: self.pos, width: WIDTH, height, sinks: 0 }
    }

    /// Where the player in it is.
    fn seat(&self) -> Point {
        self.pos + Vec3::Y * self.lift + self.turned(1.0) * SEAT
    }

    /// Whether there's room for the head of someone in it, if it's there.
    fn has_headroom(&self, world: &World, pos: Point) -> bool {
        let head = Body { pos: pos + Vec3::Y * (RIDDEN_HEIGHT - HEAD), width: HEAD, height: HEAD, sinks: 0 };
        head.touched(world).is_empty()
    }

    /// The first crate with food in it.
    pub(crate) fn food(&self) -> Option<usize> {
        let is_food = |l: &Loaded| l.stored.as_ref().is_some_and(|s| s.item.keeps().is_some());
        self.crates.iter().position(|l| l.as_ref().is_some_and(is_food))
    }

    fn has_room(&self) -> bool {
        self.rider.is_none() && self.crates.iter().any(Option::is_none)
    }

    fn is_empty(&self) -> bool {
        self.rider.is_none() && self.crates.iter().all(Option::is_none)
    }

    /// How far along a ray it's hit, and where.
    fn hit(&self, from: Point, direction: Vec3) -> Option<(f32, SledPart)> {
        let back = self.turned(1.0).inverse();
        let (from, direction) = (back * (from - self.pos - Vec3::Y * self.lift), back * direction);
        let size = self.crate_size();
        let half = Vec3::new(size / 2.0, 0.0, size / 2.0);
        let crates = (0..CRATES).filter(|&i| self.crates[i].is_some()).map(|i| {
            let at = self.crate_at(i);
            (SledPart::Crate(i), at - half, at + half + Vec3::Y * size)
        });
        crates
            .chain([(SledPart::Frame, self.frame().0, self.frame().1)])
            .filter_map(|(part, min, max)| Some((Part { min, max, capped: false }.hit(from, direction)?.0, part)))
            .min_by(|a, b| a.0.total_cmp(&b.0))
    }

    /// The cell that the surface is in when it floats.
    fn waterline(&self) -> IVec3 {
        (self.pos + Vec3::Y * UNDER).floor().as_ivec3()
    }

    /// The water that it floats in, if it does.
    fn floats_in(&self, world: &World) -> Option<IVec3> {
        let surface = self.waterline();
        (!self.sinks() && world.at(surface).is_some_and(Block::is_water)).then_some(surface)
    }

    /// How much of its weight is felt here.
    fn friction(&self, world: &World) -> f32 {
        if self.floats_in(world).is_some() {
            return IN_WATER;
        }
        if self.wheels {
            // Its wheels are small, and sink in.
            return world.on_rails(self.pos).map_or(ON_GROUND, |spot| world.rails_resist(spot.cell));
        }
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
            let (lo, hi) = self.body().cells();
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

    /// What it does by itself, or with someone in it who wants to go some way. `weight` is that of all that moves with it.
    fn tick(&mut self, world: &World, wanted: Vec3, weight: f32) {
        self.hold_still();
        if world.at(self.cell()).is_none() {
            return;
        }
        self.rise *= (-14.0 * TICK).exp();
        if self.wheels && self.roll(world, wanted, weight) {
            return;
        }
        self.rolling = Vec3::ZERO;
        self.pitch -= self.pitch * (1.0 - (-TURNS * TICK).exp());
        self.rise_out(world);
        self.lift += (self.snow_over(world) - self.lift) * (1.0 - (-14.0 * TICK).exp());
        let floats = self.floats_in(world);
        if let Some(surface) = floats {
            let up = (surface.y as f32 + world.fill(surface) - UNDER - self.pos.y) * 4.0;
            let deep = world.at(surface + IVec3::Y).is_some_and(Block::is_water);
            self.falling = if deep { -FLOATS } else { -up.clamp(-FLOATS, FLOATS) };
        } else if world.at(self.waterline()).is_some_and(Block::is_water) {
            self.falling = SINKS;
        } else {
            self.falling = (self.falling + GRAVITY * TICK).min(50.0);
        }
        let wanted = -self.falling * TICK;
        let moved = self.body().free_distance(world, 1, wanted);
        self.pos.y += moved;
        self.on_ground = floats.is_some() || moved != wanted;
        if moved != wanted {
            self.falling = 0.0;
        }
    }

    /// The same as `World::roll`, but it stops before the head of who's in it hits anything.
    fn rolled(&self, world: &World, way: Vec3, far: f32) -> Option<Rolled> {
        let rolled = world.roll(self.body(), way, far)?;
        let hits = self.rider.is_some() && !self.has_headroom(world, rolled.pos) && self.has_headroom(world, self.pos);
        Some(if hits { Rolled { pos: self.pos, goes_on: false, ..rolled } } else { rolled })
    }

    /// Roll along rails by itself, or as who's in it wants. Returns whether it's on any.
    fn roll(&mut self, world: &World, wanted: Vec3, weight: f32) -> bool {
        let towards = if self.rolling == Vec3::ZERO { wanted } else { self.rolling };
        let Some(spot) = world.on_rails_towards(self.pos, towards) else { return false };
        (self.falling, self.on_ground) = (0.0, true);
        let (way, slope) = spot.along(towards);
        self.pos = spot.pos();
        let resists = world.rails_resist(spot.cell);
        let mut speed = self.rolling.dot(way);
        if wanted.dot(way).abs() > ALONG {
            let side = wanted.dot(way).signum();
            let up = slope * side;
            let most = RIDES * load::speed(weight * (resists + pulls_down(up).max(0.0)));
            speed = side * pushed_off(speed * side, most, up, resists);
        }
        let speed = rolls_on(speed, slope, resists);
        self.rolling = way * speed;
        if speed != 0.0 {
            let way = way * speed.signum();
            let aside = wanted - way * wanted.dot(way);
            let Some(rolled) = self.rolled(world, way + aside * STEERS, speed.abs() * TICK) else { return true };
            self.pos = rolled.pos;
            self.rolling = if rolled.goes_on { rolled.way * speed.abs() } else { Vec3::ZERO };
        }
        true
    }

    /// Stand with both pairs of wheels on the rails.
    fn settle(&mut self, world: &World) {
        // Either way, its front stays its front.
        let facing = Self::turn(self.yaw) * Vec3::NEG_Z;
        let wheels = |way: Vec3| world.roll(self.body(), way, AXLE).map_or(self.pos, |rolled| rolled.pos);
        let (front, back) = (wheels(facing), wheels(-facing));
        let along = front - back;
        let turn = 1.0 - (-TURNS * TICK).exp();
        self.yaw = (self.yaw + angle(along.x.atan2(-along.z) - self.yaw) * turn).rem_euclid(std::f32::consts::TAU);
        self.pitch += (along.y.atan2(along.with_y(0.0).length()) - self.pitch) * turn;
        self.lift = (front.y + back.y) / 2.0 - self.pos.y;
    }

    /// Be moved along the rails that it's on by someone who goes that fast. Returns whether it's on any.
    fn be_rolled(&mut self, world: &World, by: Vec3, velocity: Vec3) -> bool {
        let Some(spot) = world.on_rails_towards(self.pos, by).filter(|_| self.wheels) else { return false };
        let is_along = spot.track.legs.len() > 2 || spot.along(by).0.dot(by) > ALONG * by.length();
        if let Some(rolled) = self.rolled(world, by, by.length()).filter(|_| is_along && by != Vec3::ZERO) {
            self.pos = rolled.pos;
            // It doesn't bounce off them, and goes on as fast as they do.
            let speed = self.rolling.dot(rolled.way).max(velocity.dot(rolled.way)).max(0.0);
            self.rolling = if rolled.goes_on { rolled.way * speed.min(FASTEST_ROLL) } else { Vec3::ZERO };
        }
        true
    }

    /// How much is felt of a weight that's moved with it that way: more up a slope.
    fn felt(&self, world: &World, weight: f32, way: Vec3) -> f32 {
        let spot = world.on_rails_towards(self.pos, way).filter(|_| self.wheels);
        let slope = spot.map_or(0.0, |spot| spot.along(way).1);
        weight * (self.friction(world) + pulls_down(slope).max(0.0))
    }

    /// Let a player pull or push it, and the carts that it pushes, which weigh this much with it. Returns how much weight
    /// they feel.
    fn be_moved(&mut self, world: &World, who: PlayerId, player: &Player, weight: f32) -> f32 {
        if world.at(self.cell()).is_none() {
            return 0.0;
        }
        let who = Puller::Player(who);
        if let Some(felt) = self.be_pulled(world, who, player.pos, player.pos - player.previous_pos, weight) {
            return felt;
        }
        // Who sits in something only passes by.
        if player.seated {
            return 0.0;
        }
        let to = player.pos - self.pos;
        let across = to.with_y(0.0);
        let (far, way) = (across.length(), across.normalize_or_zero());
        if far < PUSHED && to.y.abs() < HEIGHT {
            let by = -way * (PUSHED - far).min(FASTEST);
            if !self.be_rolled(world, by, (player.pos - player.previous_pos) / TICK) {
                self.go(world, by, false);
            }
            return self.felt(world, weight, by);
        }
        0.0
    }

    /// Go after who's at a point, if they have its rope, unless they've got too far. Returns how much weight they feel.
    fn be_pulled(&mut self, world: &World, who: Puller, at: Point, moved: Vec3, weight: f32) -> Option<f32> {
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
            let by = way * (far - ROPE).min(FASTEST);
            if !self.be_rolled(world, by, moved / TICK) {
                self.go(world, by, moved != Vec3::ZERO);
                let turn = angle(way.x.atan2(-way.z) - self.yaw);
                self.yaw = (self.yaw + turn * (1.0 - (-6.0 * TICK).exp())).rem_euclid(std::f32::consts::TAU);
            }
        }
        Some(self.felt(world, weight, way))
    }

    /// Move along the rails it's on. Returns how far that was.
    fn shift(&mut self, world: &World, way: Vec3, far: f32) -> f32 {
        let start = self.pos;
        if far > 0.0
            && let Some(rolled) = self.rolled(world, way, far)
        {
            self.pos = rolled.pos;
        }
        self.pos.distance(start)
    }

    /// Run into another cart on rails, or the other way around, if they're too close. `pushes` is whether that one makes way,
    /// if it can, or else this one stays back. Returns whether that moved one.
    fn bump(&mut self, other: &mut Self, world: &World, pushes: bool) -> bool {
        let to = other.pos - self.pos;
        let (over, way) = (APART - to.length(), to.with_y(0.0).normalize_or(Vec3::X));
        if over <= GAP {
            return false;
        }
        let [by, others] = [&*self, &*other].map(|cart| (cart.pos - cart.previous_pos).dot(way));
        // The one that came is the one that pushes.
        let (cart, other, way) = if by + others >= 0.0 { (self, other, way) } else { (other, self, -way) };
        let made_way = if pushes { other.shift(world, way, over) } else { 0.0 };
        // What can't make way has the other stay back.
        cart.shift(world, -way, over - made_way);
        let [a, b] = [&*cart, &*other].map(|cart| (cart.weight(), cart.rolling.dot(way)));
        if a.1 > b.1 {
            let speed = if made_way < over - GAP { 0.0 } else { together(a, b) };
            for cart in [cart, other] {
                let spot = world.on_rails_towards(cart.pos, way);
                cart.rolling = spot.map_or(Vec3::ZERO, |spot| spot.along(way).0 * speed);
            }
        }
        true
    }

    /// Move across the ground. `around` is whether to get around what's in the way.
    fn go(&mut self, world: &World, by: Vec3, around: bool) {
        let turns: &[f32] = if around { &[0.0, 0.8, -0.8, 1.4, -1.4] } else { &[0.0] };
        let slid = |turn: f32| self.slid(world, Quat::from_rotation_y(turn) * by);
        let is_far = |p: &Point| (*p - self.pos).with_y(0.0).length() > 0.5 * by.length();
        let to = turns.iter().map(|&turn| slid(turn)).find(is_far).unwrap_or_else(|| slid(0.0));
        self.rise += (to.y - self.pos.y).max(0.0);
        self.pos = to;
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
                    raised.pos.go(axis, further);
                    raised.pos.y += raised.free_distance(world, 1, body.pos.y - raised.pos.y);
                    body = raised;
                    continue;
                }
            }
            body.pos.go(axis, moved);
        }
        body.pos
    }
}

/// The same angle, from -PI to PI.
pub(crate) fn angle(a: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    (a + PI).rem_euclid(TAU) - PI
}

/// How fast something goes after another tick on rails that go up this far in a block, and resist that much of its weight.
fn rolls_on(speed: f32, slope: f32, resists: f32) -> f32 {
    let speed = speed - slows(slope);
    let slowed = (speed.abs() - GRAVITY * TICK * resists).clamp(0.0, FASTEST_ROLL);
    slowed * speed.signum()
}

/// How much slower a slope that goes up this far in a block makes what rolls up it, in a tick.
fn slows(slope: f32) -> f32 {
    // What pulls it down is level for as much as it goes sideways.
    GRAVITY * TICK * slope / (1.0 + slope * slope)
}

/// How fast a cart has to go before `rolls_on`, if who's in it pushes it, and gets it to go `most` that way.
fn pushed_off(speed: f32, most: f32, slope: f32, resists: f32) -> f32 {
    // They hold it on a slope.
    let held = slows(slope).max(0.0) + GRAVITY * TICK * resists;
    speed.max((speed + STARTS * TICK).min(most) + held)
}

/// How fast two things go together after one ran into the other.
fn together(a: (f32, f32), b: (f32, f32)) -> f32 {
    let ((weight_a, speed_a), (weight_b, speed_b)) = (a, b);
    (weight_a * speed_a + weight_b * speed_b) / (weight_a + weight_b)
}

impl Sim {
    /// Which carts are on rails.
    fn rolling_carts(&self) -> Vec<usize> {
        let rolls = |&i: &usize| self.sleds[i].wheels && self.world.on_rails(self.sleds[i].pos).is_some();
        (0..self.sleds.len()).filter(rolls).collect()
    }

    /// How much each sled weighs with all that move along with it: carts in a row.
    fn weights(&self) -> Vec<f32> {
        let mut weights: Vec<_> = self.sleds.iter().map(Sled::weight).collect();
        let mut left = self.rolling_carts();
        while let Some(first) = left.pop() {
            let mut row = vec![first];
            let mut i = 0;
            while i < row.len() {
                let at = self.sleds[row[i]].pos;
                row.extend(left.extract_if(.., |&mut j| self.sleds[j].pos.distance(at) < APART + 0.05));
                i += 1;
            }
            let all = row.iter().map(|&i| weights[i]).sum();
            row.into_iter().for_each(|i| weights[i] = all);
        }
        weights
    }

    /// Carts push those that they run into.
    fn bump_carts(&mut self) {
        let carts = self.rolling_carts();
        // As often as it takes to get from one end of a row to the other, and back if it can't go on.
        for pass in 0..2 * carts.len() {
            let mut bumped = false;
            for (n, &i) in carts.iter().enumerate() {
                for &j in &carts[n + 1..] {
                    let [a, b] = self.sleds.get_disjoint_mut([i, j]).expect("they're two");
                    bumped |= a.bump(b, &self.world, pass < carts.len());
                }
            }
            if !bumped {
                break;
            }
        }
    }

    /// Carts press down the snow on the rails that they get to.
    fn clear_rails(&mut self) {
        for i in self.rolling_carts() {
            let sled = &self.sleds[i];
            let [was, is] = [sled.previous_pos, sled.pos].map(|p| self.world.on_rails(p).map(|spot| spot.cell));
            if let Some(cell) = is.filter(|&cell| was != is && self.world.buried(cell) > 0)
                && !self.world.at(cell + IVec3::Y).is_some_and(Block::is_snow)
            {
                self.world.press_snow(cell);
            }
        }
    }

    /// Rails break under more than they hold.
    fn break_rails(&mut self) {
        let mut loads = Places::<IVec3, f32>::default();
        for i in self.rolling_carts() {
            let Some(spot) = self.world.on_rails(self.sleds[i].pos) else { continue };
            *loads.entry(spot.cell).or_default() += self.sleds[i].weight();
        }
        for (cell, load) in loads {
            let Some(rails) = self.world.at(cell).filter(|rails| load > holds(rails.rail_metal())) else { continue };
            self.block_noise(Sound::Break, rails, cell);
            self.break_block(cell, rails);
        }
    }

    pub(crate) fn tick_sleds(&mut self) {
        self.each(|sim| sim.player.turned = 0.0);
        let wanted = self.seat_riders();
        let weights = self.weights();
        let mut landed = Vec::new();
        for (i, sled) in self.sleds.iter_mut().enumerate() {
            let falling = sled.falling;
            sled.tick(&self.world, wanted[i], weights[i]);
            let fell = if sled.falling == 0.0 { falling.max(0.0).powi(2) / (2.0 * GRAVITY) } else { 0.0 };
            landed.extend(sled.rider.map(|id| (id, fell)));
        }
        for (id, fell) in landed {
            self.as_player(id, |sim| sim.player.fell = fell);
        }
        self.each_up(|sim| {
            let (world, player) = (&sim.world, &sim.player);
            let sleds = sim.sleds.iter_mut().zip(&weights);
            sim.player.pull = sleds.map(|(sled, weight)| sled.be_moved(world, sim.id, player, *weight)).sum();
        });
        self.animals.all.iter_mut().for_each(|animal| animal.pull = None);
        for (sled, weight) in self.sleds.iter_mut().zip(&weights) {
            let Some(who @ Puller::Animal(id)) = sled.pulled else { continue };
            // Where it isn't loaded yet, it waits, as animals do.
            if self.world.at(sled.cell()).is_none() {
                continue;
            }
            let puller = self.animals.all.iter_mut().find(|a| a.life.id == id && !a.is_dead());
            match puller {
                Some(a) => a.pull = sled.be_pulled(&self.world, who, a.pos, a.pos - a.previous_pos, *weight),
                None => sled.pulled = None,
            }
        }
        self.bump_carts();
        for i in self.rolling_carts() {
            self.sleds[i].settle(&self.world);
        }
        self.clear_rails();
        self.break_rails();
        let turned = |s: &Sled| Some((s.rider?, angle(s.yaw - s.previous_yaw)));
        for (id, turned) in self.sleds.iter().filter_map(turned).collect::<Vec<_>>() {
            self.as_player(id, |sim| sim.player.turn_along(turned));
        }
    }

    /// See who's still in carts, and how heavy they are. Returns which way the one in each sled wants to go.
    fn seat_riders(&mut self) -> Vec<Vec3> {
        let riders: Vec<_> = self
            .sleds
            .iter()
            .map(|sled| {
                let who = self.someone(sled.rider?)?;
                let wanted = if who.is_up { who.player.heads(who.input.walk) } else { Vec3::ZERO };
                Some((who.id, BODY + who.inventory.weight(), wanted))
            })
            .collect();
        let seat = |(sled, rider): (&mut Sled, Option<(PlayerId, f32, Vec3)>)| {
            sled.rider = rider.map(|r| r.0);
            sled.bears = rider.map_or(0.0, |r| r.1);
            rider.map_or(Vec3::ZERO, |r| r.2)
        };
        self.sleds.iter_mut().zip(riders).map(seat).collect()
    }

    /// Sit down in a cart, facing the end of it that the player looks to.
    fn get_in_cart(&mut self, i: usize) {
        let sled = &self.sleds[i];
        if !sled.has_headroom(&self.world, sled.pos) || self.is_wet(sled) {
            return;
        }
        self.let_go();
        self.give_up_seat();
        let sled = &mut self.sleds[i];
        if angle(self.player.yaw - sled.yaw).abs() > std::f32::consts::FRAC_PI_2 {
            // Both of its ends look the same.
            sled.yaw = (sled.yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU);
            sled.pitch = -sled.pitch;
            sled.hold_still();
        }
        sled.rider = Some(self.id);
        self.player.seated = true;
        (self.player.yaw, self.player.pitch) = (sled.yaw, 0.0);
    }

    /// Where the player sits, if it's in a cart.
    pub(crate) fn cart_seat(&self) -> Option<Point> {
        self.sleds.iter().find(|s| s.rider == Some(self.id)).map(Sled::seat)
    }

    fn is_wet(&self, sled: &Sled) -> bool {
        self.world.is_in_water(sled.pos + Vec3::Y * CART_FRAME.1.y)
    }

    /// Whether the player sits in a cart that went into water.
    pub(crate) fn rides_into_water(&self) -> bool {
        self.sleds.iter().any(|s| s.rider == Some(self.id) && self.is_wet(s))
    }

    /// Get out of a cart, next to it if there's room, rather than in its way. Returns whether they were in one.
    pub(crate) fn leave_cart(&mut self) -> bool {
        let Some(i) = self.sleds.iter().position(|s| s.rider == Some(self.id)) else { return false };
        self.give_up_seat();
        let sled = &self.sleds[i];
        let along = Sled::turn(sled.yaw) * Vec3::NEG_Z;
        let far = |p: &Point| p.distance(sled.pos) + (*p - sled.pos).dot(along).abs();
        let is_clear = |p: &Point| !self.sleds.iter().any(|s| s.body().overlaps(p.floor().as_ivec3()));
        let near = self.dry_ground(sled.pos).filter(is_clear);
        let above = (0..3).map(|y| sled.seat() + Vec3::Y * y as f32);
        let above = above.filter(|p| !Player::at(*p).is_stuck(&self.world));
        let to = near.min_by(|a, b| far(a).total_cmp(&far(b))).or_else(|| above.into_iter().next());
        if let Some(to) = to {
            self.player.pos = to + Vec3::Y * GAP;
        }
        self.player.velocity = Vec3::ZERO;
        true
    }

    /// Which sled is in front of what's behind it, if it's in reach.
    pub(crate) fn sled_before(&self, target: Option<Target>, reach: f32) -> Option<(usize, SledPart)> {
        let (eye, direction) = (self.player.eye(1.0), self.player.look_direction());
        let hits = self.sleds.iter().enumerate().filter_map(|(i, s)| Some((i, s.hit(eye, direction)?)));
        let (i, (far, part)) = hits.min_by(|a, b| a.1.0.total_cmp(&b.1.0))?;
        let block = target.and_then(|t| {
            let hits = self.world.aimed_at(t.pos).into_iter().filter_map(|p| Some(p.hit(eye, direction)?.0));
            hits.min_by(f32::total_cmp)
        });
        (far <= reach && block.is_none_or(|b| far < b)).then_some((i, part))
    }

    /// Put a sled where the player looks, or a cart, if there's room.
    pub(crate) fn place_sled(&mut self, target: Target, wheels: bool) {
        let at = |p: IVec3| p.as_vec3() + Vec3::new(0.5, GAP, 0.5);
        let mut sled = Sled { wheels, ..Sled::at(at(target.front), self.player.yaw) };
        let rails = self.world.on_rails(at(target.pos).into()).filter(|_| wheels);
        let is_free = if let Some(rails) = rails {
            sled.pos = rails.pos();
            sled.hold_still();
            self.sleds.iter().all(|other| other.pos.distance(sled.pos) > APART)
        } else {
            sled.rise_out(&self.world);
            sled.body().touched(&self.world).is_empty() && !self.someone_overlaps(target.front)
        };
        if is_free && self.inventory.take(sled.item(), 1) {
            self.block_noise(Sound::Place, Block::Planks, sled.cell());
            self.sleds.push(sled);
        }
    }

    /// Put a crate on a sled or use one that's there, or else get in a cart, or take its rope or let go of it.
    pub(crate) fn use_sled(&mut self, i: usize, part: SledPart, pressed: bool) {
        let is_crate = self.inventory.held() == Some(Item::Block(Block::Crate));
        if pressed
            && is_crate
            && self.sleds[i].rider.is_none()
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
                let sled = &self.sleds[i];
                let drops = sled.pulled == Some(Puller::Player(self.id));
                // Who crouches takes the rope of an empty cart.
                if sled.wheels && sled.is_empty() && !drops && !self.doing.crouch {
                    return self.get_in_cart(i);
                }
                // Not from where they sit in one.
                if self.cart_seat().is_some() {
                    return;
                }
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
                let item = self.sleds.remove(i).item();
                self.drop_item(item, one, from);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Metal;
    use crate::rails::resists;

    #[test]
    fn they_are_light_afloat_but_not_once_they_sink() {
        let mut world = crate::made::world(1, 1);
        world.prepare(0, 0);
        let p = IVec3::Y * (crate::made::GROUND + 5);
        world.set(p - IVec3::Y, Block::Stone);
        let mut sled = Sled::at(p.as_vec3() + Vec3::new(0.5, GAP, 0.5), 0.0);
        assert_eq!(sled.friction(&world), ON_GROUND);
        world.set(p, Block::Water);
        assert_eq!(sled.friction(&world), IN_WATER);
        let mut stones = Stored::new(Item::Block(Block::Stone));
        stones.pile.add(Batch { rot: 0.0, count: 20 });
        sled.crates[0] = Some(Loaded { stored: Some(stones), ..Default::default() });
        assert_eq!(sled.friction(&world), ON_GROUND);
    }

    #[test]
    fn carts_roll_on_for_a_while_and_down_slopes() {
        let after = |mut speed: f32, slope: f32, resists: f32, seconds: f32| {
            (0..(seconds / TICK) as u32).for_each(|_| speed = rolls_on(speed, slope, resists));
            speed
        };
        let [clear, buried] = [0, 8].map(|buried| resists(Some(Metal::Copper), buried));
        assert!(after(4.5, 0.0, clear, 2.0) > 2.0 && after(4.5, 0.0, buried, 2.0) == 0.0);
        assert_eq!(after(4.5, 0.0, clear, 20.0), 0.0);
        assert_eq!(after(0.0, 0.0, clear, 1.0), 0.0);
        // It comes back down, but never faster than it may.
        assert!(after(4.5, 1.0, clear, 1.0) < -4.0);
        assert_eq!(after(0.0, -1.0, clear, 60.0), FASTEST_ROLL);
    }

    #[test]
    fn those_in_carts_push_them_as_fast_as_they_can() {
        let after = |mut speed: f32, slope: f32, seconds: f32| {
            let resists = resists(None, 0);
            for _ in 0..(seconds / TICK) as u32 {
                speed = rolls_on(pushed_off(speed, 5.0, slope, resists), slope, resists);
            }
            speed
        };
        assert!(after(0.0, 0.0, 0.5) < 2.0);
        for slope in [0.0, 1.0, 2.0] {
            assert!((after(0.0, slope, 5.0) - 5.0).abs() < 0.01, "{slope}");
        }
        // It still rolls down faster, and is slowed by pushing back.
        assert!(after(0.0, -1.0, 5.0) > 10.0);
        assert!(after(-5.0, 0.0, 1.0) > -2.5);
    }

    #[test]
    fn heavy_carts_hardly_slow_for_light_ones() {
        assert!((together((100.0, 4.0), (10.0, 0.0)) - 3.64).abs() < 0.01);
        assert_eq!(together((10.0, 4.0), (10.0, -4.0)), 0.0);
    }
}
