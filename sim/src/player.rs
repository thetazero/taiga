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
const SWIM_UP_SPEED: f32 = 5.0;
const SINK_SPEED: f32 = 1.5;
/// How far up a swimmer gets onto a bank: from floating, a block over the water with some snow on it.
const CLIMB_OUT: f32 = 1.9;
/// What the player walks up without jumping, like snow.
const STEP: f32 = 0.51;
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
    /// How far the eyes still have to rise after a step up, so that it's smooth.
    pub(crate) rise: f32,
}

impl Player {
    pub fn at(pos: Vec3) -> Self {
        // Not exactly on the ground, which could round to inside it.
        let pos = pos + Vec3::Y * GAP;
        Self { pos, previous_pos: pos, velocity: Vec3::ZERO, yaw: 0.0, pitch: 0.0, on_ground: false, rise: 0.0 }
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
        self.previous_pos.lerp(self.pos, t) + Vec3::Y * (EYE_HEIGHT - self.rise)
    }

    pub(crate) fn in_water(&self, world: &World) -> bool {
        let p = (self.pos + Vec3::Y * 0.4).floor().as_ivec3();
        world.block(p.x, p.y, p.z) == Some(Block::Water)
    }

    /// The loose snow under the player's feet, and how many layers it is.
    pub(crate) fn snow_underfoot(&self, world: &World) -> Option<(IVec3, u8)> {
        let feet = self.pos.floor().as_ivec3();
        let on = (self.pos - Vec3::Y * 0.1).floor().as_ivec3();
        [feet, on].into_iter().find_map(|p| match world.at(p)?.snow()? {
            (layers, false) => Some((p, layers)),
            _ => None,
        })
    }

    pub fn tick(&mut self, world: &World, input: &Input) {
        self.previous_pos = self.pos;
        self.rise *= (-14.0 * TICK).exp();
        self.climb_out_of_snow(world);
        let swimming = self.in_water(world);

        let (sin, cos) = self.yaw.sin_cos();
        let walk = input.walk.clamp_length_max(1.0);
        let direction = Vec3::new(walk.x * cos + walk.y * sin, 0.0, walk.x * sin - walk.y * cos);
        let speed = match () {
            _ if swimming => SWIM_SPEED,
            _ if input.run => RUN_SPEED,
            _ => WALK_SPEED,
        };
        // Loose snow is slow going, until it's packed.
        let deep = if self.on_ground { self.snow_underfoot(world).map_or(0, |s| s.1) } else { 0 };
        let speed = speed * (1.0 - 0.07 * f32::from(deep));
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
            if input.jump
                && let Some(rise) = self.bank(world, direction)
            {
                // Just enough to clear it.
                self.velocity.y = (2.0 * GRAVITY * (rise + 0.1)).sqrt();
            }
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
            let mut moved = self.free_distance(world, axis, wanted[axis]);
            if axis != 1 && moved != wanted[axis] && self.on_ground {
                moved = self.step_up(world, axis, wanted[axis], moved);
            }
            self.pos[axis] += moved;
            if moved != wanted[axis] {
                self.on_ground |= axis == 1 && wanted.y < 0.0;
                self.velocity[axis] = 0.0;
            }
        }
    }

    /// How far up a swimmer whose head is out of the water has to get to go in a direction, if
    /// something they can climb out onto is in the way.
    fn bank(&self, world: &World, direction: Vec3) -> Option<f32> {
        let head = (self.pos + Vec3::Y * EYE_HEIGHT).floor().as_ivec3();
        if world.at(head) == Some(Block::Water) {
            return None;
        }
        let up = self.free_distance(world, 1, CLIMB_OUT);
        // Not for brushing along a bank.
        let axes = [0, 2].into_iter().filter(|&axis| direction[axis].abs() > 0.3);
        axes.filter_map(|axis| {
            let ahead = 0.1 * direction[axis].signum();
            let is_free = |rise: f32| {
                let raised = Player { pos: self.pos + Vec3::Y * rise, ..*self };
                raised.free_distance(world, axis, ahead) == ahead
            };
            // Snow comes in eighths of a block.
            let mut rises = (1..).map(|i| i as f32 / 8.0).take_while(|&rise| rise <= up);
            if is_free(0.0) { None } else { rises.find(|&rise| is_free(rise)) }
        })
        .min_by(f32::total_cmp)
    }

    /// Try to get further along an axis than `moved` by stepping up. Returns how far they get then.
    fn step_up(&mut self, world: &World, axis: usize, wanted: f32, moved: f32) -> f32 {
        let start = self.pos;
        self.pos.y += self.free_distance(world, 1, STEP);
        let further = self.free_distance(world, axis, wanted);
        if further.abs() <= moved.abs() {
            self.pos = start;
            return moved;
        }
        self.pos[axis] += further;
        self.pos.y += self.free_distance(world, 1, start.y - self.pos.y);
        self.pos[axis] = start[axis];
        self.rise += self.pos.y - start.y;
        further
    }

    /// Snow that falls where the player stands lifts them.
    fn climb_out_of_snow(&mut self, world: &World) {
        let snowed_in = |at: &IVec3| world.at(*at).is_some_and(Block::is_snow);
        if !self.touched(world).iter().any(snowed_in) {
            return;
        }
        let start = self.pos.y;
        for i in 1..=16 {
            self.pos.y = ((start * 8.0).floor() + i as f32) / 8.0 + GAP;
            if !self.is_stuck(world) {
                self.rise += self.pos.y - start;
                self.velocity.y = 0.0;
                return;
            }
        }
        self.pos.y = start;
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
                    let height = world.standing_height(x, y, z);
                    if height == 0.0 || swept_min.y >= y as f32 + height {
                        continue;
                    }
                    let block = [x, y, z][axis] as f32;
                    let size = if axis == 1 { height } else { 1.0 };
                    // Never push backwards out of a block.
                    if distance < 0.0 {
                        free = free.max((block + size + GAP - min[axis]).min(0.0));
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

    /// The cells with something solid in them that the player is inside of.
    fn touched(&self, world: &World) -> Vec<IVec3> {
        let lo = (self.pos - Vec3::new(WIDTH / 2.0, 0.0, WIDTH / 2.0)).floor().as_ivec3();
        let hi = (self.pos + Vec3::new(WIDTH / 2.0, HEIGHT, WIDTH / 2.0)).floor().as_ivec3();
        let cells = (lo.x..=hi.x).flat_map(|x| (lo.y..=hi.y).map(move |y| (x, y)));
        let cells = cells.flat_map(|(x, y)| (lo.z..=hi.z).map(move |z| IVec3::new(x, y, z)));
        let solid = |p: &IVec3| {
            let height = world.standing_height(p.x, p.y, p.z);
            height > 0.0 && self.pos.y < p.y as f32 + height
        };
        cells.filter(solid).collect()
    }

    /// Whether any part of the player is inside a solid block.
    pub fn is_stuck(&self, world: &World) -> bool {
        !self.touched(world).is_empty()
    }
}
