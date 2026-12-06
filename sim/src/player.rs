use crate::{Block, TICK, World};
use glam::{IVec3, Vec2, Vec3};

pub const WIDTH: f32 = 0.6;
pub const HEIGHT: f32 = 1.8;
pub const EYE_HEIGHT: f32 = 1.62;

const WALK_SPEED: f32 = 4.5;
const RUN_SPEED: f32 = 7.0;
const SWIM_SPEED: f32 = 2.5;
const GRAVITY: f32 = 28.0;
/// Clears one block, not two.
const JUMP_SPEED: f32 = 8.6;
const MAX_FALL_SPEED: f32 = 50.0;
/// Enough to climb out of water onto a bank.
const SWIM_UP_SPEED: f32 = 5.0;
const SINK_SPEED: f32 = 1.5;
/// Kept between the player and what they touch, so rounding never puts them inside it.
const GAP: f32 = 0.001;

/// What the player is trying to do this tick.
#[derive(Clone, Copy, Default, Debug)]
pub struct Input {
    /// x is right and y is forward, relative to where they look; each -1 to 1.
    pub walk: Vec2,
    pub jump: bool,
    pub run: bool,
    /// Dig what's looked at. Held down until it's done.
    pub dig: bool,
    /// Use or place what's in hand. Held down to keep placing.
    pub use_held: bool,
}

pub struct Player {
    /// The middle of the bottom of the player.
    pub pos: Vec3,
    /// Where they were a tick ago, for drawing in between.
    pub previous_pos: Vec3,
    pub velocity: Vec3,
    /// Radians; 0 looks along -z, and more turns right.
    pub yaw: f32,
    /// Radians; more looks up.
    pub pitch: f32,
    pub on_ground: bool,
}

impl Player {
    pub fn at(pos: Vec3) -> Self {
        // Not exactly on the ground, which could round to inside it.
        let pos = pos + Vec3::Y * GAP;
        Self { pos, previous_pos: pos, velocity: Vec3::ZERO, yaw: 0.0, pitch: 0.0, on_ground: false }
    }

    /// Turn the head, in radians.
    pub fn look(&mut self, right: f32, up: f32) {
        self.yaw = (self.yaw + right).rem_euclid(std::f32::consts::TAU);
        self.pitch = (self.pitch + up).clamp(-1.55, 1.55);
    }

    pub fn look_direction(&self) -> Vec3 {
        let (sin_yaw, cos_yaw) = self.yaw.sin_cos();
        let (sin_pitch, cos_pitch) = self.pitch.sin_cos();
        Vec3::new(sin_yaw * cos_pitch, sin_pitch, -cos_yaw * cos_pitch)
    }

    /// Where the eyes are, `t` (0 to 1) of the way from the last tick to this one.
    pub fn eye(&self, t: f32) -> Vec3 {
        self.previous_pos.lerp(self.pos, t) + Vec3::Y * EYE_HEIGHT
    }

    pub(crate) fn in_water(&self, world: &World) -> bool {
        let p = (self.pos + Vec3::Y * 0.4).floor().as_ivec3();
        world.block(p.x, p.y, p.z) == Some(Block::Water)
    }

    pub fn tick(&mut self, world: &World, input: &Input) {
        self.previous_pos = self.pos;
        let swimming = self.in_water(world);

        let (sin, cos) = self.yaw.sin_cos();
        let walk = input.walk.clamp_length_max(1.0);
        let direction = Vec3::new(walk.x * cos + walk.y * sin, 0.0, walk.x * sin - walk.y * cos);
        let speed = match () {
            _ if swimming => SWIM_SPEED,
            _ if input.run => RUN_SPEED,
            _ => WALK_SPEED,
        };
        // Feet grip better than air.
        let grip = if self.on_ground {
            14.0
        } else if swimming {
            6.0
        } else {
            4.0
        };
        let blend = 1.0 - (-grip * TICK).exp();
        let target = direction * speed;
        self.velocity.x += (target.x - self.velocity.x) * blend;
        self.velocity.z += (target.z - self.velocity.z) * blend;

        if swimming {
            let target = if input.jump { SWIM_UP_SPEED } else { -SINK_SPEED };
            self.velocity.y += (target - self.velocity.y) * (1.0 - (-8.0 * TICK).exp());
        } else {
            if input.jump && self.on_ground {
                self.velocity.y = JUMP_SPEED;
            }
            self.velocity.y = (self.velocity.y - GRAVITY * TICK).max(-MAX_FALL_SPEED);
        }

        let wanted = self.velocity * TICK;
        self.on_ground = false;
        // Vertical first, so that landing on an edge counts as landing.
        for axis in [1, 0, 2] {
            let moved = self.free_distance(world, axis, wanted[axis]);
            self.pos[axis] += moved;
            if moved != wanted[axis] {
                self.on_ground |= axis == 1 && wanted.y < 0.0;
                self.velocity[axis] = 0.0;
            }
        }
    }

    /// How much of `distance` the player can go along an axis before hitting a
    /// block. Checks everything on the way, so no speed gets through a wall.
    fn free_distance(&self, world: &World, axis: usize, distance: f32) -> f32 {
        let min = self.pos - Vec3::new(WIDTH / 2.0, 0.0, WIDTH / 2.0);
        let max = self.pos + Vec3::new(WIDTH / 2.0, HEIGHT, WIDTH / 2.0);
        let (mut swept_min, mut swept_max) = (min, max);
        if distance < 0.0 {
            swept_min[axis] += distance - GAP;
        } else {
            swept_max[axis] += distance + GAP;
        }
        let (lo, hi) = (swept_min.floor().as_ivec3(), swept_max.floor().as_ivec3());
        let mut free = distance;
        for x in lo.x..=hi.x {
            for y in lo.y..=hi.y {
                for z in lo.z..=hi.z {
                    if !world.is_solid(x, y, z) {
                        continue;
                    }
                    let block = [x, y, z][axis] as f32;
                    // Never push backwards out of a block.
                    if distance < 0.0 {
                        free = free.max((block + 1.0 + GAP - min[axis]).min(0.0));
                    } else {
                        free = free.min((block - GAP - max[axis]).max(0.0));
                    }
                }
            }
        }
        free
    }

    /// Whether any part of the player is inside a cell.
    pub fn overlaps(&self, cell: IVec3) -> bool {
        let min = self.pos - Vec3::new(WIDTH / 2.0, 0.0, WIDTH / 2.0);
        let max = self.pos + Vec3::new(WIDTH / 2.0, HEIGHT, WIDTH / 2.0);
        let cell = cell.as_vec3();
        min.cmplt(cell + 1.0).all() && max.cmpgt(cell).all()
    }

    /// Whether any part of the player is inside a solid block.
    pub fn is_stuck(&self, world: &World) -> bool {
        let lo = (self.pos - Vec3::new(WIDTH / 2.0, 0.0, WIDTH / 2.0)).floor().as_ivec3();
        let hi = (self.pos + Vec3::new(WIDTH / 2.0, HEIGHT, WIDTH / 2.0)).floor().as_ivec3();
        (lo.x..=hi.x).any(|x| (lo.y..=hi.y).any(|y| (lo.z..=hi.z).any(|z| world.is_solid(x, y, z))))
    }
}
