use crate::body::{Body, GAP, InSnow, STEP, WADES, broken_fall, columns_between, plunges, slowed, step_up};
use crate::falling::{GRAVITY, height_for};
use crate::ladders::Hold;
use crate::news::{VITALS_STEPS, part};
use crate::spiders::{HELD, SAGS};
use crate::{Block, Entity, Point, TICK, World, chunk, eases, faces, heading, is_entity, ladders, load, skis, vitals};
use glam::{IVec3, Vec2, Vec3};
use serde::{Deserialize, Serialize};

pub const WIDTH: f32 = 0.6;
pub const HEIGHT: f32 = 1.8;
pub const EYE_HEIGHT: f32 = 1.62;
/// How much lower the eyes and the top of the head are while crouching, in blocks, which fits under what's 1.5 blocks up.
/// And how many seconds it takes to get down there, or up.
const CROUCHES: f32 = 0.35;
const CROUCHING: f32 = 0.12;

pub const WALK_SPEED: f32 = 4.5;
pub const RUN_SPEED: f32 = 7.0;
const CROUCH_SPEED: f32 = 1.5;
/// With a shield held up.
const GUARD_SPEED: f32 = 2.0;
const SWIM_SPEED: f32 = 1.5;
/// How deep in water they have to be to swim, in blocks.
const SWIMS: f32 = 0.4;
/// How hard someone in the air can push themselves somewhere, in blocks per second squared.
const DRIFTS: f32 = 15.0;
/// Clears one block, not two.
const JUMP_SPEED: f32 = 8.6;
/// How fast feet on the ground, or hands on a ladder, get someone to the speed they want, per second.
const GRIP: f32 = 14.0;
const MAX_FALL_SPEED: f32 = 50.0;
const SWIM_UP_SPEED: f32 = 5.0;
const SINK_SPEED: f32 = 1.5;
/// The same while they hold crouch: as fast as they swim up.
const DIVE_SPEED: f32 = SWIM_UP_SPEED;
/// How fast water slows swimmers, per second. So it takes this much off the speed of a fall for each block of depth.
const WATER_DRAG: f32 = 8.0;
/// How far up a swimmer gets onto a bank: from floating, a block over the water with some snow on it, even where
/// the water is low.
const CLIMB_OUT: f32 = 2.5;
/// How far over their feet a ledge can be that someone in the air pulls themselves up onto, in blocks. With a jump, that's two
/// blocks with some snow on them, but never three. And how fast they get up there, in blocks per second.
const LEDGE: f32 = 1.25;
const PULLS_UP: f32 = 3.2;
/// From how far below the edge on they slow down, so that they step onto it, and don't fly over it and land.
const SLOWS_BELOW: f32 = 0.5;
/// Who falls faster than this, in blocks per second, can't get hold of one any more: it's no way to break a fall. Whoever jumps at
/// one from a few steps off comes down no faster than that while it's still in reach.
const SLIPS: f32 = 5.7;

/// How far into a fire's cell they can be without being burned.
const FIRE_EDGE: f32 = 0.2;

/// How fast someone who only looks around can fly, in blocks a second.
pub const FASTEST_FLIGHT: f32 = 500.0;

/// What the player is trying to do this tick.
#[derive(Clone, Copy, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct Input {
    /// x is right and y is forward, relative to where they look; each -1 to 1.
    pub walk: Vec2,
    pub jump: bool,
    pub run: bool,
    /// Go slowly, and not over an edge. In water, dive.
    pub crouch: bool,
    /// Dig what's looked at, or hit it. Held down until it's done.
    pub dig: bool,
    /// Use or place what's in hand. Held down to keep placing.
    pub use_held: bool,
    /// How fast they fly, in blocks a second, if they're only looking around.
    pub flies: f32,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Player {
    pub entity: Entity,
    /// Radians; more looks up.
    pub pitch: f32,
    /// How far the boat or cart that they're in turned them in the last tick, for drawing in between.
    pub(crate) turned: f32,
    /// How much more they carry than they don't notice.
    pub(crate) load: f32,
    /// Whether they wear skis.
    pub skis: bool,
    /// How fast they climb faces, in blocks a second, if they have a climbing pick in each hand, and whether they mean to hold on
    /// with those.
    pub(crate) picks: Option<f32>,
    pub(crate) grips: bool,
    /// Whether they hold up a shield.
    pub(crate) guards: bool,
    /// How far they climbed since the picks last wore, in blocks.
    pub(crate) climbed: f32,
    /// The same as `load` for the sled that they move.
    pub(crate) pull: f32,
    /// How far they'd have to fall to land as hard as they did this tick, in blocks. 0 if they didn't.
    pub(crate) fell: f32,
    /// How far they'd have to fall to be stopped as hard as something in their way stopped them on skis in this tick.
    pub(crate) crashed: f32,
    /// How far the eyes still have to rise after a step up, so that it's smooth, and a tick ago.
    pub(crate) rise: f32,
    pub(crate) previous_rise: f32,
    /// How high they last stood, and how many blocks they came down on skis since that are yet to become speed.
    pub(crate) stood: f32,
    pub(crate) came_down: f32,
    /// How far down they are in a crouch, 0 to 1.
    pub crouched: f32,
    /// Whether they're on their way down through loose snow.
    #[serde(skip)]
    pub(crate) dives: bool,
    /// The ladder or the face that they hold on to, or just let go of.
    pub hold: Option<Hold>,
    /// Whether they sit in a boat or a cart, or on an animal, which moves them, or in a chair.
    pub seated: bool,
    /// The chair that they sit in.
    pub chair: Option<IVec3>,
    /// The `Life::id` of the animal that they ride, which moves them.
    pub rides: Option<u32>,
    /// Whether they stand in a boat, or jumped up from it.
    pub(crate) aboard: bool,
    /// Where their body waits while they only look around the world, flying through anything.
    pub body: Option<Point>,
}

is_entity!(Player);

/// The cells that a fire burns a body from.
fn burned_from(body: &Body) -> impl Iterator<Item = IVec3> + use<> {
    let edge = Vec3::new(FIRE_EDGE, 0.0, FIRE_EDGE);
    let (lo, hi) = body.cells_within(edge - Vec3::Y * 0.1, -edge);
    columns_between(lo, hi).flat_map(move |(x, z)| (lo.y..=hi.y).map(move |y| IVec3::new(x, y, z)))
}

/// How fast someone goes on after a tick in the air, who'd walk like that: as before, but for a push. That gets nobody faster
/// than they walk or are already.
fn in_air(velocity: Vec2, walks: Vec2) -> Vec2 {
    let most = velocity.length().max(walks.length());
    (velocity + walks.normalize_or_zero() * DRIFTS * TICK).clamp_length_max(most)
}

impl World {
    /// Whether a point of someone with this body is inside of something solid. There's air between leaves.
    pub(crate) fn has_no_air(&self, pos: Point, body: &Body) -> bool {
        let there = Body { pos, width: 0.0, height: 0.0, ..*body };
        there.touched(&self.chunks).into_iter().any(|p| self.at(p).is_some_and(|b| !b.is_leaves()))
    }

    /// The fire that a body is in, if it is.
    pub(crate) fn fire_at(&self, body: &Body) -> Option<IVec3> {
        burned_from(body).find(|&p| self.at(p).is_some_and(|b| b.fire() > 0.0))
    }
}

impl Player {
    pub fn at(pos: impl Into<Point>) -> Self {
        let pos = pos.into();
        // Not exactly on the ground, which could round to inside it.
        let pos = pos + Vec3::Y * GAP;
        Self {
            entity: Entity { health: vitals::MOST, ..Entity::at(pos) },
            pitch: 0.0,
            turned: 0.0,
            load: 0.0,
            skis: false,
            picks: None,
            grips: false,
            guards: false,
            climbed: 0.0,
            pull: 0.0,
            fell: 0.0,
            crashed: 0.0,
            rise: 0.0,
            previous_rise: 0.0,
            stood: pos.y,
            came_down: 0.0,
            crouched: 0.0,
            dives: false,
            hold: None,
            seated: false,
            chair: None,
            rides: None,
            aboard: false,
            body: None,
        }
    }

    /// Leave out of their health what doesn't matter to clients elsewhere. It's only 0 if they're dead.
    pub(crate) fn thin(&mut self) {
        self.health = part(self.health, VITALS_STEPS);
    }

    /// Whether they're more down in a crouch than up.
    pub(crate) fn is_crouched(&self) -> bool {
        self.crouched > 0.5
    }

    /// Turn the head, in radians.
    pub fn look(&mut self, right: f32, up: f32) {
        // It may be from a client, and would never be a number again.
        if !right.is_finite() || !up.is_finite() {
            return;
        }
        self.yaw = (self.yaw + right).rem_euclid(std::f32::consts::TAU);
        self.pitch = (self.pitch + up).clamp(-1.55, 1.55);
    }

    /// Look straight at something.
    pub fn look_at(&mut self, p: impl Into<Point>) {
        self.look_along((p.into() - self.eye(1.0)).normalize());
    }

    /// Look a way that's one long.
    pub fn look_along(&mut self, way: Vec3) {
        (self.yaw, self.pitch) = (heading::yaw(way), way.y.asin());
    }

    /// Be turned by the boat or cart that they're in.
    pub(crate) fn turn_along(&mut self, by: f32) {
        self.yaw = (self.yaw + by).rem_euclid(std::f32::consts::TAU);
        self.turned += by;
    }

    /// Their yaw as it's drawn, `t` (0 to 1) of the way from the last tick to this one. They look around at once, but turn
    /// evenly with their boat or cart.
    pub fn facing(&self, t: f32) -> f32 {
        self.yaw - self.turned * (1.0 - t)
    }

    pub fn look_direction(&self) -> Vec3 {
        self.looks_to(1.0)
    }

    /// The same, `t` (0 to 1) of the way from the last tick to this one.
    pub(crate) fn looks_to(&self, t: f32) -> Vec3 {
        let (sin_yaw, cos_yaw) = self.facing(t).sin_cos();
        let (sin_pitch, cos_pitch) = self.pitch.sin_cos();
        Vec3::new(sin_yaw * cos_pitch, sin_pitch, -cos_yaw * cos_pitch)
    }

    /// Which of the four ways they look.
    pub(crate) fn way(&self) -> IVec3 {
        let look = self.look_direction();
        if look.x.abs() > look.z.abs() { IVec3::X * look.x.signum() as i32 } else { IVec3::Z * look.z.signum() as i32 }
    }

    /// Whether they only look around the world, while their body waits.
    pub fn is_spectating(&self) -> bool {
        self.body.is_some()
    }

    /// Leave the body behind to look around, or go back to it.
    pub(crate) fn spectate(&mut self) {
        match self.body.take() {
            Some(body) => (self.pos, self.previous_pos) = (body, body),
            None => self.body = Some(self.pos),
        }
        (self.velocity, self.fell, self.rise, self.crouched) = (Vec3::ZERO, 0.0, 0.0, 0.0);
        self.hold = None;
    }

    /// Wherever they look, through anything.
    fn fly(&mut self, input: &Input) {
        let right = Vec3::new(self.yaw.cos(), 0.0, self.yaw.sin());
        let up = f32::from(u8::from(input.jump)) - f32::from(u8::from(input.crouch));
        let way = self.looks_to(1.0) * input.walk.y + right * input.walk.x + Vec3::Y * up;
        let speed = if input.flies.is_finite() { input.flies.clamp(0.0, FASTEST_FLIGHT) } else { 0.0 };
        self.pos += way.clamp_length_max(1.0) * speed * TICK;
        self.pos.y = self.pos.y.clamp(1.0, 2.0 * chunk::HEIGHT as f32);
        self.velocity = Vec3::ZERO;
    }

    /// Where the eyes are, `t` (0 to 1) of the way from the last tick to this one.
    pub fn eye(&self, t: f32) -> Point {
        self.drawn_at(t) + Vec3::Y * (EYE_HEIGHT - CROUCHES * self.crouched - self.risen(t))
    }

    /// How far they still have to rise as they're drawn, `t` (0 to 1) of the way from the last tick to this one.
    pub fn risen(&self, t: f32) -> f32 {
        self.previous_rise + (self.rise - self.previous_rise) * t
    }

    pub fn in_water(&self, world: &World) -> bool {
        !self.seated && !self.aboard && world.is_in_water(self.pos + Vec3::Y * SWIMS)
    }

    /// The cell that their head is in.
    pub(crate) fn head(&self) -> IVec3 {
        self.pos.floor().as_ivec3() + IVec3::Y
    }

    /// How fast the water at their feet goes.
    pub(crate) fn current(&self, world: &World) -> Vec3 {
        world.current(self.pos + Vec3::Y * 0.15)
    }

    /// The cell that has to be water for them to be in it.
    pub(crate) fn waist(&self) -> IVec3 {
        (self.pos + Vec3::Y * SWIMS).floor().as_ivec3()
    }

    /// Whether they're standing in a lit fire, or right on top of one. Brushing past its edge is fine.
    pub(crate) fn in_fire(&self, world: &World) -> bool {
        world.fire_at(&self.body()).is_some()
    }

    /// The loose snow under the player's feet, and how many layers it is.
    pub(crate) fn snow_underfoot(&self, world: &World) -> Option<(IVec3, u8)> {
        if self.aboard { None } else { world.snow_underfoot(self.pos) }
    }

    /// Which way walking like that goes, by where they look. At most 1 long.
    pub(crate) fn heads(&self, walk: Vec2) -> Vec3 {
        let (sin, cos) = self.yaw.sin_cos();
        let walk = walk.clamp_length_max(1.0);
        Vec3::new(walk.x * cos + walk.y * sin, 0.0, walk.x * sin - walk.y * cos)
    }

    pub fn tick(&mut self, world: &World, input: &Input) {
        (self.previous_pos, self.previous_rise) = (self.pos, self.rise);
        self.crashed = 0.0;
        self.grips = input.use_held;
        if self.body.is_some() {
            return self.fly(input);
        }
        let crouches = input.crouch && !self.seated && !self.in_water(world);
        let ducks = !self.seated && self.is_under_something(world);
        if ducks {
            // At once, or they'd be stuck in it, as when a world is loaded.
            self.crouched = 1.0;
        } else {
            let step = TICK / CROUCHING;
            self.crouched += (f32::from(u8::from(crouches)) - self.crouched).clamp(-step, step);
        }
        if self.seated {
            (self.hold, self.dives) = (None, false);
            return;
        }
        let glided = self.is_gliding(world);
        self.climb_out(world);
        let swimming = self.in_water(world);
        let ladder = self.ladder(world).filter(|_| !swimming);
        let face = self.face(world).filter(|_| ladder.is_none() && !swimming).zip(self.picks);
        let hangs = self.hangs(world);

        let direction = self.heads(input.walk);
        // Which way into the wall, and how far along that they go.
        let into_face = face.map(|(on, _)| direction.dot(on.as_vec3()));
        let direction = match face {
            // Nobody walks away from a face that they hold on to: that's down.
            Some((on, _)) if hangs => direction - on.as_vec3() * into_face.unwrap_or(0.0).min(0.0),
            _ => direction,
        };
        let tucks = crouches && self.tucks();
        let speed = match () {
            _ if swimming => SWIM_SPEED,
            _ if hangs && let Some((_, speed)) = face => speed,
            _ if crouches && !tucks || ducks || hangs => CROUCH_SPEED,
            _ => self.walk_speed(input),
        };
        // Loose snow is slow going.
        self.dives = crouches && !tucks && !hangs && !self.aboard;
        let under = if self.aboard { 0.0 } else { self.body().under_snow(&world.chunks) };
        let on_snow = self.on_ground || under > 0.0;
        let deep = if on_snow { self.snow_underfoot(world).map_or(0, |s| s.1) } else { 0 };
        // Skis only leave this for when they're down in it.
        let on_top = if self.skis { 1.0 } else { 1.0 - 0.07 * f32::from(deep) };
        let speed = speed * slowed(on_top, under / HEIGHT) * load::speed(self.load + self.pull);
        let skis = self.skis && !swimming && !hangs && !self.aboard;
        let lands = !skis || !self.on_ground;
        let plunges = plunges(self.velocity.y) && lands && !swimming && !self.aboard;
        // Feet grip, and so does snow around them. In the air, that's only for those who jump up from a boat.
        let grip = if self.on_ground || hangs || under > 0.0 {
            GRIP
        } else if swimming {
            6.0
        } else {
            4.0
        };
        let webbed = !swimming && world.is_webbed(&self.body());
        let (speed, grip) = if webbed { (speed * HELD, GRIP) } else { (speed, grip) };
        let blend = eases(grip);
        // Wading counts too.
        let current = if self.aboard { Vec3::ZERO } else { self.current(world) };
        let target = direction * speed + current * if swimming { 1.0 } else { 0.6 };
        let level = Vec2::new(self.velocity.x, self.velocity.z);
        let glides = glided && skis && !webbed && !self.dives && under < skis::RIDES_OVER;
        if !glides {
            self.rise *= (-14.0 * TICK).exp();
        }
        // Skis don't catch on the snow of a step that they get close to.
        let touches = if skis { skis::RIDES_OVER } else { 0.0 };
        let sinks = plunges && under > 0.0;
        let flies = !(self.on_ground || swimming || hangs || webbed || self.aboard)
            && if sinks { skis } else { under <= touches };
        if glides {
            self.came_down += self.stood - self.pos.y;
        } else if !(skis && flies) {
            self.came_down = 0.0;
        }
        // In a leap, all that they come down counts once they land.
        if !(skis && flies) {
            self.stood = self.pos.y;
        }
        let may_hold = !(self.on_ground || swimming || hangs || webbed || skis || self.aboard);
        let ledge = if may_hold { self.ledge(world, input, direction) } else { None };
        let level = match () {
            _ if ledge.is_some() => Vec2::new(direction.x, direction.z) * PULLS_UP,
            _ if glides => {
                let wants = Vec2::new(direction.x, direction.z);
                let load = self.load + self.pull;
                let on_ice = world.is_skied_ice(self.pos);
                let glides = skis::Skier { wants, runs: self.runs(input), tucks, on_ice, load }
                    .glides(level, &mut self.came_down);
                // There's nothing to drag them through on ice. A sled that they pull is on its own runners.
                let drags = if on_ice { 0.0 } else { skis::drags(self.load) };
                let trudges = wants * speed * (1.0 - 0.07 * f32::from(deep)) * skis::TRUDGES;
                let glides = glides.lerp(level, drags * drags);
                glides + (trudges - glides) * eases(GRIP * drags * drags)
            }
            _ if flies => {
                // Or they'd get faster on dry ground by jumping.
                let speed = if skis { speed * skis::DRY } else { speed };
                in_air(level, Vec2::new(direction.x, direction.z) * speed)
            }
            _ if skis && self.on_ground && !webbed && !world.is_skied(self.pos) => {
                skis::scrapes(level, Vec2::new(target.x, target.z) * skis::DRY)
            }
            _ => level + (Vec2::new(target.x, target.z) - level) * blend,
        };
        (self.velocity.x, self.velocity.z) = (level.x, level.y);

        let climbs = ladder.map(|on| ladders::climbs(direction.dot(on.as_vec3()), input));
        let climbs = climbs.or_else(|| Some(faces::climbs(into_face?, input) * face?.1));
        if let Some(climbs) = climbs.filter(|&climbs| hangs || climbs > 0.0) {
            // What they carry slows them on the way up. Whoever falls past one takes a while to stop.
            let target = if climbs > 0.0 { climbs * load::speed(self.load + self.pull) } else { climbs };
            self.velocity.y += (target - self.velocity.y) * eases(GRIP);
        } else if swimming {
            let target = match () {
                _ if input.jump => SWIM_UP_SPEED,
                _ if input.crouch => -DIVE_SPEED,
                _ => -SINK_SPEED,
            };
            self.velocity.y += (target - self.velocity.y) * eases(WATER_DRAG);
        } else if let Some((rise, _)) = ledge {
            let target = pulls_up(rise) * load::speed(self.load + self.pull);
            self.velocity.y += (target - self.velocity.y) * eases(GRIP);
        } else {
            // Out of loose snow, they first have to get up to where it holds them.
            if input.jump && self.on_ground && under < GAP && !webbed {
                self.velocity.y = JUMP_SPEED;
            }
            // Loose snow carries who's in it, unless they mean to go down.
            let carried = under > 0.0 && (plunges || !self.dives) && self.velocity.y <= 0.0;
            self.fall(if carried { 0.0 } else { TICK }, MAX_FALL_SPEED);
        }
        // Up to where they float, or down.
        if plunges {
            self.dives = true;
        } else if self.dives && (under > 0.0 || deep > 0) {
            self.velocity.y = self.velocity.y.max(-WADES);
        } else if under > 0.0 && !swimming && !hangs && self.velocity.y <= 0.0 {
            let up = self.free_distance(world, 1, under.min(WADES * TICK));
            self.pos.y += up;
            self.velocity.y = -GRAVITY * TICK;
        }
        if webbed {
            self.velocity.y = self.velocity.y.clamp(-SAGS, SAGS);
        }
        // Also where it's too shallow to swim.
        let wades = || self.on_ground && !self.aboard && world.is_in_water(self.pos + Vec3::Y * 0.02);
        if input.jump
            && (swimming || wades())
            && let Some(rise) = self.bank(world, direction)
        {
            // Just enough to clear it.
            self.velocity.y = (2.0 * GRAVITY * (rise + 0.1)).sqrt();
        }

        let wanted = self.velocity * TICK;
        // The boat that they stand in isn't in the world, but they can step up from it.
        let on_deck = self.aboard && self.on_ground && wanted.y <= 0.0;
        // From a ladder too, onto the snow on top of a wall.
        let climbs_up = hangs && climbs.is_some_and(|climbs| climbs > 0.0);
        self.on_ground = false;
        self.fell = 0.0;
        // Vertical first, so that landing on an edge counts as landing.
        for axis in [1, 0, 2] {
            let mut moved = self.free_distance(world, axis, wanted[axis]);
            if axis != 1 && moved != wanted[axis] && (self.on_ground || on_deck || climbs_up) {
                moved = self.step_up(world, axis, wanted[axis], moved, STEP);
            }
            // Also as they land.
            if axis != 1 && moved != wanted[axis] && skis && (glides || flies && self.velocity.y <= 0.0) {
                moved = self.step_up(world, axis, wanted[axis], moved, skis::RIDES_UP);
            }
            if axis != 1 && crouches && !tucks && self.velocity.y <= 0.0 {
                moved = self.up_to_edge(world, axis, moved);
            }
            let mut stopped = moved != wanted[axis];
            // To where picks hold too.
            if hangs && let Some((on, _)) = face {
                let holds = self.along_face(world, on, axis, moved);
                if holds != moved {
                    // Nothing is in the way there, so that's no landing.
                    (moved, stopped, self.velocity[axis]) = (holds, false, 0.0);
                }
            }
            self.pos.go(axis, moved);
            if axis == 1 && plunges {
                self.velocity.y = broken_fall(self.velocity.y, self.sunk(world) - under, skis);
            }
            // Too shallow to swim, or they only just fell in.
            if axis == 1 && !swimming && self.velocity.y < -SINK_SPEED {
                let wet = world.water_between(self.pos.raw(), moved.abs());
                self.velocity.y = (self.velocity.y + WATER_DRAG * wet).min(-SINK_SPEED);
            }
            if stopped {
                if axis == 1 && wanted.y < 0.0 {
                    self.on_ground = true;
                    // On skis, they're on it already, however it goes up and down.
                    let speed = if glides { 0.0 } else { self.velocity.y };
                    self.fell = height_for(speed);
                } else if axis != 1 && skis && (glides || flies) && !self.waits(world, axis, wanted[axis]) {
                    self.crashed = self.crashed.max(height_for(self.velocity[axis]));
                }
                self.velocity[axis] = 0.0;
            }
        }
        if glides && self.velocity.y <= 0.0 {
            self.ride(world);
        }
        self.hold_on(world, ledge);
    }

    /// Whether what stops them along an axis is only land that hasn't come yet.
    fn waits(&self, world: &World, axis: usize, wanted: f32) -> bool {
        let mut there = self.pos;
        there.go(axis, wanted + wanted.signum() * WIDTH);
        world.at(there.floor().as_ivec3()).is_none()
    }

    /// Stay on the snow on skis, over steps up and down, as if it were smooth. Only where it ends do they fly on.
    fn ride(&mut self, world: &World) {
        let y = self.pos.y;
        let under = self.body().under_snow(&world.chunks);
        if under > 0.0 && under < skis::RIDES_OVER {
            self.pos.y += self.free_distance(world, 1, under);
            self.on_ground = true;
        } else {
            let down = self.free_distance(world, 1, -skis::RIDES_OVER);
            self.on_ground = down > -skis::RIDES_OVER;
            if self.on_ground {
                self.pos.y += down;
            } else {
                self.velocity.y = 0.0;
            }
        }
        self.rise += self.pos.y - y;
        if self.on_ground {
            // Along the slope, and not from step to step.
            let smooth = -world.slope(self.pos).over.clamp(-0.6, 0.6);
            self.rise += (smooth - self.rise) * eases(20.0);
        }
    }

    /// How far up a swimmer whose head is out of the water has to get to go in a direction, if
    /// something they can climb out onto is in the way.
    fn bank(&self, world: &World, direction: Vec3) -> Option<f32> {
        let head = (self.pos + Vec3::Y * EYE_HEIGHT).floor().as_ivec3();
        if world.has_water(head) {
            return None;
        }
        self.over(world, direction, CLIMB_OUT).map(|(rise, _)| rise)
    }

    /// The ledge that someone pulls themselves up onto, who jumped at it, rises no faster than that gets them up, and has free
    /// hands: how high over their feet it is, and which way.
    fn ledge(&self, world: &World, input: &Input, direction: Vec3) -> Option<(f32, IVec3)> {
        let is_free = input.jump && !input.dig && !input.use_held && !self.guards;
        let gets_hold = is_free && (-SLIPS..PULLS_UP).contains(&self.velocity.y);
        let edge = if gets_hold { self.over(world, direction, LEDGE) } else { None };
        edge.filter(|&(rise, way)| !self.is_fenced(world, rise, way))
    }

    /// Whether it's a fence or a gate that's so far over their feet, that way. Those are there to keep others out.
    fn is_fenced(&self, world: &World, rise: f32, way: IVec3) -> bool {
        // They're a block and a half high.
        let at = self.pos + way.as_vec3() * (WIDTH / 2.0 + 0.1) + Vec3::Y * (rise - 0.75);
        let side = way.as_vec3().cross(Vec3::Y) * (WIDTH / 2.0);
        [side, -side].into_iter().any(|side| world.at((at + side).floor().as_ivec3()).is_some_and(Block::is_fence))
    }

    /// How far up someone has to get to go in a direction, if something is in the way, and there's room for them on top of it
    /// no higher than this. And which way that is.
    fn over(&self, world: &World, direction: Vec3, highest: f32) -> Option<(f32, IVec3)> {
        let up = self.free_distance(world, 1, highest);
        // Not for brushing along a bank.
        let axes = [0, 2].into_iter().filter(|&axis| direction[axis].abs() > 0.3);
        axes.filter_map(|axis| {
            let ahead = 0.1 * direction[axis].signum();
            let is_free = |rise: f32| {
                let mut raised = self.clone();
                raised.pos.y += rise;
                raised.free_distance(world, axis, ahead) == ahead
            };
            // Snow comes in eighths of a block.
            let mut rises = (1..).map(|i| i as f32 / 8.0).take_while(|&rise| rise <= up);
            let rise = if is_free(0.0) { None } else { rises.find(|&rise| is_free(rise)) };
            let way = if axis == 0 { IVec3::X } else { IVec3::Z } * direction[axis].signum() as i32;
            rise.map(|rise| (rise, way))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
    }

    /// Try to get further along an axis than `moved` by stepping up this high at most. Returns how far they get then.
    fn step_up(&mut self, world: &World, axis: usize, wanted: f32, moved: f32, high: f32) -> f32 {
        let (body, y) = (self.body(), self.pos.y);
        let free = |pos, axis, distance| Body { pos, ..body }.free_distance(&world.chunks, axis, distance);
        let further = step_up(&mut self.pos, (axis, wanted), moved, high, free);
        self.rise += self.pos.y - y;
        further
    }

    /// Whether there's something under them, no farther down than they get without falling.
    fn is_held(&self, world: &World) -> bool {
        self.free_distance(world, 1, -STEP) > -STEP
    }

    /// How much of the way along an axis they get without going over an edge. If they're over one already, as in a fall,
    /// or on a boat, which isn't in the world, that's all of it.
    fn up_to_edge(&self, world: &World, axis: usize, distance: f32) -> f32 {
        let is_held = |distance: f32| {
            let mut there = self.clone();
            there.pos.go(axis, distance);
            there.is_held(world)
        };
        if is_held(distance) || !is_held(0.0) {
            return distance;
        }
        let (mut held, mut over) = (0.0, distance);
        for _ in 0..8 {
            let middle = (held + over) / 2.0;
            *if is_held(middle) { &mut held } else { &mut over } = middle;
        }
        held
    }

    /// Whatever the player is inside of pushes them up, out onto it: snow that falls where they stand, or a block that
    /// someone placed there. They stay where they are if there's no room right above that. Only stairs that became a
    /// corner there push them down, if they're upside down.
    fn climb_out(&mut self, world: &World) {
        // What isn't loaded isn't known to be there.
        let touched: Vec<_> = self.touched(world).into_iter().filter(|at| world.at(*at).is_some()).collect();
        let Some(top) = touched.iter().map(|at| at.y + 1).max() else { return };
        let start = self.pos.y;
        // In eighths of a block, as snow comes in those. Fences are higher than their cell.
        let fence = touched.iter().any(|at| world.at(*at).is_some_and(Block::is_fence));
        let up = ((top as f32 - start) * 8.0).ceil() as i32 + if fence { 4 } else { 0 };
        let down = if touched.iter().any(|at| world.chunks.steps(*at).is_some()) { -4 } else { 1 };
        for i in (1..=up.max(16)).chain((down..=0).rev()) {
            self.pos.y = ((start * 8.0).floor() + i as f32) / 8.0 + GAP;
            if !self.is_stuck(world) {
                self.rise += self.pos.y - start;
                self.velocity.y = 0.0;
                return;
            }
        }
        self.pos.y = start;
    }

    pub(crate) fn body(&self) -> Body {
        let height = HEIGHT - CROUCHES * self.crouched;
        let in_snow = match () {
            _ if self.dives => InSnow::Dives,
            _ if self.skis => InSnow::Skis(skis::sinks(self.load)),
            _ => InSnow::Wades(load::sinks(self.load)),
        };
        Body { pos: self.pos, width: WIDTH, height, in_snow, fits_flaps: false }
    }

    /// How far they are under where they float in loose snow, also while they go down through it.
    fn sunk(&self, world: &World) -> f32 {
        // Skis float higher than what `Dives` goes by.
        let in_snow = if self.skis { InSnow::Skis(skis::sinks(self.load)) } else { self.body().in_snow };
        Body { in_snow, ..self.body() }.under_snow(&world.chunks)
    }

    /// Whether something is where their head would be if they stood up, so that they can't.
    fn is_under_something(&self, world: &World) -> bool {
        let pos = self.pos + Vec3::Y * (HEIGHT - CROUCHES);
        !Body { pos, height: CROUCHES, ..self.body() }.touched(&world.chunks).is_empty()
    }

    /// Nobody runs crouched, also where they can't stand up.
    pub(crate) fn runs(&self, input: &Input) -> bool {
        input.run && !self.guards && !input.crouch && self.crouched < 1.0
    }

    /// How fast they go on foot, upright and on good ground.
    pub(crate) fn walk_speed(&self, input: &Input) -> f32 {
        match () {
            _ if self.guards => GUARD_SPEED,
            _ if self.runs(input) => RUN_SPEED,
            _ => WALK_SPEED,
        }
    }

    pub(crate) fn free_distance(&self, world: &World, axis: usize, distance: f32) -> f32 {
        self.body().free_distance(&world.chunks, axis, distance)
    }

    /// Where their body is, also while they look around elsewhere.
    pub(crate) fn stands_at(&self) -> Point {
        self.body.unwrap_or(self.pos)
    }

    /// Whether any part of the player's body is inside a cell.
    pub fn overlaps(&self, cell: IVec3) -> bool {
        Body { pos: self.stands_at(), ..self.body() }.overlaps(cell)
    }

    /// The cells with something solid in them that the player is inside of.
    fn touched(&self, world: &World) -> Vec<IVec3> {
        self.body().touched(&world.chunks)
    }

    /// Whether their head is in a block that they aren't about to be pushed out of. Their own computer does that, and may
    /// take a while to hear of the block.
    pub(crate) fn is_smothered(&self, world: &World) -> bool {
        if !self.is_head_in_block(world) {
            return false;
        }
        let mut out = self.clone();
        out.climb_out(world);
        out.is_head_in_block(world)
    }

    /// Whether their eyes are inside of something without air.
    fn is_head_in_block(&self, world: &World) -> bool {
        let pos = self.pos + Vec3::Y * (EYE_HEIGHT - CROUCHES * self.crouched);
        world.has_no_air(pos, &self.body())
    }

    /// Whether what they see from is under water, or the eyes of the body that waits for them. The hull of a boat that they're in keeps it out: that isn't known here.
    pub(crate) fn is_head_under_water(&self, world: &World) -> bool {
        world.is_in_water(self.eye(1.0) + (self.stands_at() - self.pos))
    }

    /// Whether any part of the player is inside a solid block.
    pub fn is_stuck(&self, world: &World) -> bool {
        !self.touched(world).is_empty()
    }
}

/// How fast someone pulls themselves up onto a ledge that's still this far over their feet.
fn pulls_up(rise: f32) -> f32 {
    PULLS_UP * (rise / SLOWS_BELOW).clamp(0.4, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made;
    use crate::vitals::fall_damage;

    /// How far north of the middle someone got.
    fn north(player: &Player) -> f32 {
        -(player.pos - Point::from(Vec3::ZERO)).z
    }

    /// Three blocks of this snow from z = -2 on, on bare stone, and someone in front of it who looks at it.
    fn before_a_drift(snow: Block) -> (World, Player, f32) {
        let mut world = made::world(1, 1);
        world.prepare(0, 0);
        let floor = made::GROUND + 1;
        for (x, z) in (-6..=6).flat_map(|x| (-6..=6).map(move |z| (x, z))) {
            for y in 0..8 {
                world.set(IVec3::new(x, floor + y, z), if y < 3 && z <= -2 { snow } else { Block::Air });
            }
            world.set(IVec3::new(x, floor - 1, z), Block::Stone);
        }
        (world, Player::at(Vec3::new(0.5, floor as f32, 0.5)), floor as f32)
    }

    /// Someone who walks north and jumps at a wall this high, and the ticks until they stand on it, if they get up there.
    fn climbs(high: i32, input: Input, load: f32) -> Option<usize> {
        let (mut world, player, floor) = before_a_drift(Block::Stone);
        for (x, z) in (-6..=6).flat_map(|x| (-6..=-2).map(move |z| (x, z))) {
            world.set(IVec3::new(x, floor as i32 + 2, z), if high == 3 { Block::Stone } else { Block::Air });
        }
        let mut player = Player { load, ..player };
        (0..120).position(|_| {
            player.tick(&world, &input);
            player.on_ground && player.pos.y > floor + high as f32 - 0.1
        })
    }

    const UP: Input =
        Input { walk: Vec2::Y, jump: true, run: false, crouch: false, dig: false, use_held: false, flies: 0.0 };

    #[test]
    fn they_pull_themselves_up_two_blocks_but_not_three_nor_with_busy_hands() {
        let (light, heavy) = (climbs(2, UP, 0.0), climbs(2, UP, 90.0));
        assert!(light.is_some_and(|ticks| ticks < 75) && heavy > light, "{light:?} {heavy:?}");
        assert_eq!(climbs(3, UP, 0.0), None);
        for busy in [Input { jump: false, ..UP }, Input { dig: true, ..UP }, Input { use_held: true, ..UP }] {
            assert_eq!(climbs(2, busy, 0.0), None, "{busy:?}");
        }
    }

    #[test]
    fn nobody_climbs_over_a_fence() {
        let (mut world, start, floor) = before_a_drift(Block::Air);
        let goes = |world: &World| {
            let mut player = start.clone();
            (0..120).for_each(|_| player.tick(world, &UP));
            north(&player)
        };
        assert!(goes(&world) > 3.0);
        for fence in [Block::Fence, Block::Gate, Block::StoneWall] {
            (-6..=6).for_each(|x| _ = world.set(IVec3::new(x, floor as i32, -2), fence));
            assert!(goes(&world) < 1.0, "{fence:?}");
        }
    }

    #[test]
    fn who_gets_onto_a_ledge_slows_down_but_never_stops() {
        assert_eq!(pulls_up(1.0), PULLS_UP);
        assert!(pulls_up(0.25) < PULLS_UP && pulls_up(0.125) > 1.0);
    }

    #[test]
    fn one_jump_gets_hold_of_a_ledge_from_any_distance_that_it_reaches() {
        let (mut world, start, floor) = before_a_drift(Block::Stone);
        for (x, z) in (-6..=6).flat_map(|x| (-6..=-2).map(move |z| (x, z))) {
            world.set(IVec3::new(x, floor as i32 + 2, z), Block::Air);
        }
        for away in [0.0, 0.5, 1.0, 1.5, 2.0] {
            let mut player = start.clone();
            player.pos.go(2, -1.5 + WIDTH / 2.0 + away);
            (player.velocity, player.on_ground) = (Vec3::NEG_Z * WALK_SPEED, true);
            let landed = (0..120).find_map(|_| {
                player.tick(&world, &UP);
                player.on_ground.then_some(player.pos.y)
            });
            assert!(
                landed.is_some_and(|y| y > floor + 1.9),
                "from {away} blocks off they land at {landed:?} over {floor}"
            );
        }
    }

    #[test]
    fn a_ledge_breaks_no_fall() {
        let (world, start, _) = before_a_drift(Block::Stone);
        let lands = |input: Input| {
            let mut player = start.clone();
            player.pos.go(2, -1.1);
            // They come by the top of the wall, right beside it.
            player.pos.y += 2.0;
            player.velocity.y = -15.0;
            (0..60).fold(0.0_f32, |most, _| {
                player.tick(&world, &input);
                most.max(player.fell)
            })
        };
        assert_eq!(lands(UP), lands(Input::default()));
    }

    #[test]
    fn who_jumps_along_a_wall_is_not_slowed_as_they_rise() {
        let (world, mut player, _) = before_a_drift(Block::Stone);
        player.pos.go(2, -1.1);
        // At an angle to it.
        player.look_along(Vec3::new(1.0, 0.0, -1.0).normalize());
        (player.velocity, player.on_ground) = (Vec3::X * 4.9, true);
        (0..8).for_each(|_| player.tick(&world, &Input { run: true, ..UP }));
        assert!(player.velocity.y > PULLS_UP && player.velocity.x > 4.5, "{}", player.velocity);
    }

    /// How much health it takes to fall onto a place from so far above it.
    fn hurt_by_fall(world: &World, onto: Vec3, height: f32) -> f32 {
        let mut player = Player::at(onto + Vec3::Y * height);
        let hurts = (0..240).map(|_| {
            player.tick(world, &Input::default());
            fall_damage(player.fell)
        });
        hurts.fold(0.0, f32::max)
    }

    #[test]
    fn standing_next_to_a_lit_fire_does_not_hurt() {
        // Where they stand, from the corner of the fire's cell.
        for (x, burns) in [(0.5, true), (1.15, false), (1.5, false), (-0.15, false)] {
            let player = Player::at(Vec3::new(x, 0.01, 0.5));
            assert_eq!(burned_from(&player.body()).any(|p| p == IVec3::ZERO), burns, "{x}");
        }
    }

    #[test]
    fn they_wade_up_onto_loose_snow_and_go_down_through_it_crouched() {
        let (world, mut player, floor) = before_a_drift(Block::Snow);
        let forward = Input { walk: Vec2::Y, ..Input::default() };
        (0..150).for_each(|_| player.tick(&world, &forward));
        (0..120).for_each(|_| player.tick(&world, &Input::default()));
        assert!(north(&player) > 2.0 && (player.pos.y - floor - 3.0).abs() < 0.02, "{}", player.pos);
        let stands = player.pos.y;
        (0..30).for_each(|_| player.tick(&world, &Input::default()));
        assert_eq!(player.pos.y, stands);
        // Deeper in it with a heavy load, but not stuck, until that's put down.
        let start = north(&player);
        player.load = 200.0;
        (0..60).for_each(|_| player.tick(&world, &Input { walk: Vec2::NEG_Y, ..Input::default() }));
        assert!(start - north(&player) > 0.1 && player.pos.y < stands - 0.1, "{}", player.pos);
        player.load = 0.0;
        (0..60).for_each(|_| player.tick(&world, &Input::default()));
        assert!((player.pos.y - stands).abs() < 0.02, "{}", player.pos);

        let crouch = Input { crouch: true, ..Input::default() };
        (0..60).for_each(|_| player.tick(&world, &crouch));
        assert!((1.0..2.0).contains(&(stands - player.pos.y)), "{}", player.pos);
        (0..120).for_each(|_| player.tick(&world, &crouch));
        assert!((player.pos.y - floor).abs() < 0.02, "{}", player.pos);
        // And back up.
        (0..180).for_each(|_| player.tick(&world, &Input::default()));
        assert!((player.pos.y - stands).abs() < 0.02, "{}", player.pos);
    }

    #[test]
    fn they_plunge_into_loose_snow_the_deeper_the_faster_they_fall_and_it_hurts_less() {
        let (mut world, player, floor) = before_a_drift(Block::Snow);
        let depth = |from: f32| {
            let mut player = player.clone();
            player.pos = Point::from(Vec3::new(0.5, floor + 3.0 + from, -4.5));
            let heights = (0..240).map(|_| {
                player.tick(&world, &Input::default());
                player.pos.y
            });
            let lowest = heights.fold(f32::MAX, f32::min);
            assert!((player.pos.y - floor - 3.0).abs() < 0.02, "it's back up: {}", player.pos);
            floor + 3.0 - lowest
        };
        let depths = [0.1, 1.0, 3.0, 8.0].map(depth);
        assert!(depths[0] < 0.25 && depths.is_sorted_by(|a, b| a < b), "{depths:?}");

        let (bare, on_snow) = (Vec3::new(0.5, floor, 2.5), Vec3::new(0.5, floor + 3.0, -4.5));
        let hard = hurt_by_fall(&world, bare, 12.0);
        // Not from as far as it gets.
        assert!(hurt_by_fall(&world, on_snow, 60.0) >= 100.0);
        world.set(bare.floor().as_ivec3(), Block::Snow4);
        let thin = hurt_by_fall(&world, bare + Vec3::Y * 0.5, 11.5);
        world.set(on_snow.floor().as_ivec3() - IVec3::Y * 3, Block::Stone);
        let deep = hurt_by_fall(&world, on_snow, 12.0);
        assert!(0.0 < deep && deep < thin && thin < hard, "{deep} {thin} {hard}");
        world.set(on_snow.floor().as_ivec3() - IVec3::Y, Block::PackedSnow);
        assert_eq!(hurt_by_fall(&world, on_snow, 12.0), hard);
    }

    #[test]
    fn jumping_over_loose_snow_is_hardly_faster_than_running() {
        let mut world = made::world(1, 1);
        world.prepare(0, 0);
        let floor = made::GROUND + 1;
        let mut far = |snow: Block, jump: bool| -> f32 {
            for (x, z) in (-2..=2).flat_map(|x| (-14..=14).map(move |z| (x, z))) {
                (0..8).for_each(|y| world.set(IVec3::new(x, floor + y, z), if y < 4 { snow } else { Block::Air }));
            }
            let mut player = Player::at(Vec3::new(0.5, floor as f32 + 4.0, 12.5));
            let input = Input { walk: Vec2::Y, run: true, jump, ..Input::default() };
            // Over some distance, wherever in a jump it ends.
            let far = (0..200).map(|_| {
                player.tick(&world, &input);
                north(&player) + 12.5
            });
            far.sum::<f32>()
        };
        let (runs, jumps) = (far(Block::Snow, false), far(Block::Snow, true));
        assert!(jumps < 1.3 * runs, "{jumps} jumping, and {runs} running");
        // The air is the same over anything.
        assert!(far(Block::PackedSnow, true) > 1.5 * jumps);
    }

    #[test]
    fn skis_keep_them_on_top_of_loose_snow() {
        for (snow, height) in [(Block::Snow, 3.0), (Block::Snow5, 2.625)] {
            let (mut world, player, floor) = before_a_drift(Block::Snow);
            for (x, z) in (-6..=6).flat_map(|x| (-6..=-2).map(move |z| (x, z))) {
                world.set(IVec3::new(x, floor as i32 + 2, z), snow);
            }
            let after = |mut player: Player, ticks: i32, input: Input| {
                (0..ticks).for_each(|_| player.tick(&world, &input));
                player
            };
            let is_on_top = |player: &Player| (player.pos.y - floor - height).abs() < 0.02;
            let there = Point::from(Vec3::new(0.5, floor + height, -2.5));
            // On foot, they sink into it.
            let mut start = Player { load: 200.0, ..player };
            start.pos = there;
            assert!(!is_on_top(&after(start.clone(), 60, Input::default())));
            let on_skis = Player { skis: true, load: 0.0, ..start };
            let stands = after(on_skis, 60, Input::default());
            assert!(is_on_top(&stands), "{}", stands.pos);

            // They hardly sink as they land after a jump, but more from far up, or if they mean to go down.
            let lowest = |up: f32, input: Input| {
                let mut player = Player { load: 0.0, ..stands.clone() };
                player.pos.y += up;
                (0..120).fold(f32::MAX, |lowest, _| {
                    player.tick(&world, &input);
                    lowest.min(player.pos.y - stands.pos.y)
                })
            };
            let [jumps, falls] = [1.4, 6.0].map(|up| lowest(up, Input::default()));
            assert!(jumps > -0.8 && falls < jumps - 0.2, "{jumps} {falls}");
            assert!(lowest(0.0, Input { crouch: true, ..Input::default() }) < -1.0);
        }
    }

    #[test]
    fn they_keep_their_speed_in_the_air_unless_they_push_back() {
        let (fast, walks) = (Vec2::new(0.0, -13.0), Vec2::new(0.0, -WALK_SPEED));
        assert_eq!([in_air(fast, Vec2::ZERO), in_air(fast, walks)], [fast; 2]);
        assert!(in_air(fast, -walks).length() < 13.0 && in_air(fast, Vec2::X * WALK_SPEED).x > 0.0);
        let after = |from: Vec2| (0..30).fold(from, |velocity, _| in_air(velocity, walks));
        assert!((after(Vec2::ZERO) - walks).length() < 0.01);
    }

    #[test]
    fn packed_snow_stops_them() {
        let (world, mut player, floor) = before_a_drift(Block::PackedSnow);
        (0..150).for_each(|_| player.tick(&world, &Input { walk: Vec2::Y, jump: true, ..Input::default() }));
        assert!(north(&player) < 1.0 && player.pos.y < floor + 2.0, "{}", player.pos);
        // They don't sink into it either, however much they carry.
        let mut player = Player { load: 200.0, ..Player::at(Vec3::new(0.5, floor + 3.0, -4.5)) };
        (0..60).for_each(|_| player.tick(&world, &Input::default()));
        assert!((player.pos.y - floor - 3.0).abs() < 0.02, "{}", player.pos);
    }

    #[test]
    fn they_go_through_loose_snow_where_there_is_no_room_on_top() {
        let (mut world, mut player, floor) = before_a_drift(Block::Snow);
        for (x, z) in (-6..=6).flat_map(|x| (-6..=-2).map(move |z| (x, z))) {
            world.set(IVec3::new(x, floor as i32 + 2, z), Block::Planks);
        }
        (0..240).for_each(|_| player.tick(&world, &Input { walk: Vec2::Y, ..Input::default() }));
        assert!(north(&player) > 3.0 && player.pos.y < floor + 0.25, "{}", player.pos);
    }

    #[test]
    fn swimmers_sink_faster_while_they_crouch_and_deeper_water_breaks_farther_falls() {
        let mut world = made::world(1, 1);
        world.prepare(0, 0);
        let floor = made::GROUND + 1;
        for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
            (0..20).for_each(|y| world.set(IVec3::new(x, floor + y, z), Block::Water));
        }
        let mut player = Player::at(Vec3::new(0.5, floor as f32 + 17.0, 0.5));
        let mut sinks = |crouch: bool| {
            (0..60).for_each(|_| player.tick(&world, &Input { crouch, ..Input::default() }));
            assert!(!player.on_ground, "{}", player.pos);
            -player.velocity.y
        };
        let speeds = [false, true, false].map(&mut sinks);
        let wanted = [SINK_SPEED, DIVE_SPEED, SINK_SPEED];
        assert!(speeds.iter().zip(wanted).all(|(speed, wanted)| (speed - wanted).abs() < 0.05), "{speeds:?}");

        let mut hurt = |depth: i32, height: f32| {
            for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
                let block = |y| if y < depth { Block::Water } else { Block::Air };
                (0..20).for_each(|y| world.set(IVec3::new(x, floor + y, z), block(y)));
            }
            hurt_by_fall(&world, Vec3::new(0.5, (floor + depth) as f32, 0.5), height)
        };
        // A pond is enough for a jump off a roof, but not off a cliff.
        assert_eq!([(1, 5.0), (2, 12.0), (5, 60.0)].map(|(depth, height)| hurt(depth, height)), [0.0; 3]);
        let cliff = [1, 2, 3, 4].map(|depth| hurt(depth, 25.0));
        assert!(cliff.is_sorted_by(|a, b| a > b || *b == 0.0) && cliff[0] > 20.0 && cliff[3] == 0.0, "{cliff:?}");
        assert!(hurt(1, 12.0) < hurt(0, 12.0) && hurt(1, 12.0) < hurt(1, 16.0));
    }

    /// Whether a swimmer who holds forward and jump gets out of a pool. `up` is how many blocks its banks are above the
    /// block that the water's surface is in, `snow` how many layers lie on them, and `fill` how full that block is, in
    /// sixteenths.
    fn gets_out(world: &mut World, depth: i32, fill: u8, up: i32, snow: u8, turns: i32, floats: bool) -> bool {
        // In the clearing.
        let surface = IVec3::Y * made::GROUND;
        let is_pool = |x: i32, z: i32| x.abs() <= 1 && z.abs() <= 1;
        for (x, z) in (-4..=4).flat_map(|x| (-4..=4).map(move |z| (x, z))) {
            for y in -5..=8 {
                let block = match y {
                    _ if y <= -depth => Block::Stone,
                    _ if is_pool(x, z) && y <= 0 => Block::Water,
                    _ if is_pool(x, z) => Block::Air,
                    _ if y <= up => Block::Stone,
                    _ if y == up + 1 && snow > 0 => Block::of_snow(snow),
                    _ => Block::Air,
                };
                world.set(surface + IVec3::new(x, y, z), block);
            }
            if is_pool(x, z) {
                world.set_fill(surface + IVec3::new(x, 0, z), Some(fill));
            }
        }
        let y = if floats { f32::from(fill) / 16.0 - 0.6 } else { 1.0 - depth as f32 };
        let mut player = Player::at(surface.as_vec3() + Vec3::new(0.5, y.max(1.0 - depth as f32), 0.5));
        player.yaw = turns as f32 * std::f32::consts::FRAC_PI_2;
        (0..300).any(|_| {
            player.tick(world, &Input { walk: Vec2::Y, jump: true, ..Default::default() });
            player.on_ground && player.pos.y >= (surface.y + up + 1) as f32
        })
    }

    /// Only the player moves, so nothing depends on what else happens in a world.
    #[test]
    fn gets_out_of_water() {
        let mut world = made::world(1, 2);
        world.prepare(0, 0);
        for (depth, turns, floats) in
            (1..=4).flat_map(|d| (0..4).flat_map(move |t| [true, false].map(|floats| (d, t, floats))))
        {
            // As usual, and where the water is low.
            for (fill, up, snow) in [(14, 0, 0), (14, 0, 6), (14, 1, 0), (14, 1, 6), (4, 0, 0), (4, 1, 0), (4, 1, 2)] {
                let out = gets_out(&mut world, depth, fill, up, snow, turns, floats);
                assert!(out, "depth {depth}, fill {fill}, up {up}, snow {snow}, turns {turns}, floats {floats}");
            }
            assert!(!gets_out(&mut world, depth, 14, 3, 0, turns, floats), "that's too high: depth {depth}");
        }
    }
}
