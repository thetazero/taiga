//! Fish: perch, which live in water that's deep enough not to freeze to the bottom, and swim there in schools.

use crate::animals::{Animal, Kind, RESTLESS, Random};
use crate::{Block, Land, Sim, TICK, World};
use glam::{IVec3, Vec2, Vec3};

/// The least blocks of water over the ground where they live.
const DEPTH: i32 = 2;
/// How fast they swim, in blocks per second.
const SWIMS: f32 = 0.9;
/// How near another is for them to keep together, in blocks, and how near is near enough.
const SCHOOL: f32 = 14.0;
const CLOSE: f32 = 2.0;
/// Seconds until it swims somewhere else: the least and the most.
const TURNS: (f32, f32) = (2.0, 6.0);
/// How far over the ground one that's asleep is, in blocks.
const RESTS: f32 = 0.15;
/// How high in the topmost block of water they get.
const SURFACE: f32 = 0.35;
/// Seconds that a noise scares it for.
const STARTLED: f32 = 3.0;
/// Seconds that it lives out of water.
const GASPS: f32 = 15.0;

impl Kind {
    pub fn swims(self) -> bool {
        self == Kind::Perch
    }
}

/// Whether fish can live in a column.
pub(crate) fn is_deep(land: &Land, x: i32, z: i32) -> bool {
    land.ground(x, z) <= land.level(x, z) - DEPTH
}

impl World {
    fn is_wet(&self, pos: Vec3) -> bool {
        self.at(pos.floor().as_ivec3()).is_some_and(Block::is_water)
    }

    /// Somewhere for a fish to be, in a column.
    pub(crate) fn place_to_swim(&self, at: Vec2, random: &mut Random) -> Option<Vec3> {
        let (x, z) = (at.x.floor() as i32, at.y.floor() as i32);
        let level = self.water_top(x, z);
        let wet = |y: &i32| self.block(x, *y, z).is_some_and(Block::is_water);
        // Under the ice.
        let bottom = (0..=level).rev().skip_while(|y| !wet(y)).take_while(wet).last()?;
        let y = bottom + (random.next() * (level - bottom) as f32) as i32;
        let pos = Vec3::new(x as f32 + 0.5, y as f32 + 0.3, z as f32 + 0.5);
        (bottom < level && self.is_wet(pos)).then_some(pos)
    }
}

impl Animal {
    fn is_all_wet(&self, world: &World, pos: Vec3) -> bool {
        let body = crate::body::Body { pos, ..self.body() };
        let (lo, hi) = (body.min().floor().as_ivec3(), body.max().floor().as_ivec3());
        let mut cells = (lo.x..=hi.x)
            .flat_map(|x| (lo.y..=hi.y).flat_map(move |y| (lo.z..=hi.z).map(move |z| IVec3::new(x, y, z))));
        cells.all(|p| world.at(p).is_some_and(Block::is_water))
    }

    /// Swim for a tick. Returns whether something was in its way sideways.
    fn swim(&mut self, world: &World, wanted: Vec3) -> bool {
        self.previous_pos = self.pos;
        self.since_hit += TICK;
        self.velocity += (wanted - self.velocity) * (1.0 - (-4.0 * TICK).exp());
        let mut blocked = false;
        // If it's partly in something, like ice that just formed, it gets out of that.
        let stuck = !self.is_all_wet(world, self.pos);
        for axis in [1, 0, 2] {
            let mut to = self.pos;
            to[axis] += self.velocity[axis] * TICK;
            let middle = to + Vec3::Y * self.size().1 / 2.0;
            if self.is_all_wet(world, to) || (stuck && world.is_wet(middle)) {
                self.pos = to;
            } else {
                self.velocity[axis] = 0.0;
                blocked |= axis != 1;
            }
        }
        self.walked += self.pos.distance(self.previous_pos);
        if wanted.with_y(0.0).length() > 0.1 {
            self.turn_to(wanted);
        }
        blocked
    }
}

impl Sim {
    /// `noise` is how far off prey hears the player, and `others` is where fish are.
    pub(crate) fn tick_fish(&mut self, fish: &mut Animal, noise: f32, others: &[Vec3]) {
        let world = &self.world;
        let middle = fish.pos + Vec3::Y * fish.size().1 / 2.0;
        let Some(block) = world.at(middle.floor().as_ivec3()) else {
            // Where it isn't loaded yet, it waits.
            fish.previous_pos = fish.pos;
            return;
        };
        if !block.is_water() {
            // Under the ice that formed around it, if there's water.
            let under = fish.pos.with_y(middle.y.floor() - fish.size().1 - 0.05);
            if fish.is_all_wet(world, under) {
                fish.pos = under;
                fish.previous_pos = under;
            } else {
                fish.asleep = false;
                fish.health -= fish.life.health(fish.kind) * TICK / GASPS;
                return fish.step(world, Vec3::ZERO, false);
            }
        }
        let from = self.player.pos;
        let away = middle - from.with_y(middle.y.clamp(from.y, from.y + 1.8));
        if away.length() < noise * fish.hears() * fish.kind.wary() {
            fish.fear = fish.fear.max(1.5);
        }
        let hears = fish.hears();
        if self.noises.iter().any(|n| n.at.distance(middle) < n.sound.scares_fish() * hears) {
            fish.fear = fish.fear.max(STARTLED);
        }
        fish.fear -= TICK;
        let scared = fish.fear > 0.0;
        fish.asleep = !scared && fish.food > RESTLESS && fish.kind.sleeps(self.hour(), fish.habit);

        // Until the bait is gone, or it's scared.
        fish.bites &= !scared && self.line.as_ref().is_some_and(|line| line.bitten.is_some());
        let line = self.line.as_mut().filter(|_| !scared && !fish.asleep);
        if let Some(wanted) = line.and_then(|line| line.tempt(world, fish, middle)) {
            fish.swim(world, wanted);
            // Once it's done, it goes on the way it came.
            fish.heading = fish.yaw;
            return;
        }

        let cell = middle.floor().as_ivec3();
        let wet = |y: &i32| world.at(cell.with_y(*y)).is_some_and(Block::is_water);
        let level = world.water_top(cell.x, cell.z);
        let bottom = (0..cell.y).rev().take_while(wet).last().unwrap_or(cell.y) as f32;
        let top = (cell.y + 1..=level).take_while(wet).last().unwrap_or(cell.y);
        let room = if top == level { SURFACE } else { 0.5 };
        let (lowest, highest) = (bottom + RESTS, (top as f32 + room).max(bottom + RESTS));
        if fish.asleep {
            let wanted = Vec3::Y * (lowest - fish.pos.y).clamp(-0.4, 0.4);
            fish.swim(world, wanted);
            return;
        }
        let random = &mut self.animals.random;
        fish.until_turn -= TICK;
        if scared && fish.until_turn <= 0.0 {
            fish.heading = away.x.atan2(-away.z) + random.between(-0.4, 0.4);
            fish.until_turn = 0.3;
        } else if fish.until_turn <= 0.0
            && let Some(to) = fish.strayed_from()
        {
            let to = to - fish.pos;
            fish.heading = to.x.atan2(-to.z) + random.between(-0.4, 0.4);
            fish.until_turn = random.between(0.5, 1.5);
        } else if fish.until_turn <= 0.0 {
            let distance = |p: &Vec3| p.distance(fish.pos);
            // Not itself.
            let near = others.iter().filter(|p| (CLOSE..SCHOOL).contains(&distance(p)));
            let nearest = near.min_by(|a, b| distance(a).total_cmp(&distance(b)));
            fish.heading = match nearest {
                Some(to) if random.next() < 0.6 => {
                    let to = *to - fish.pos;
                    to.x.atan2(-to.z) + random.between(-0.4, 0.4)
                }
                _ => fish.heading + random.between(-1.2, 1.2),
            };
            fish.until_turn = random.between(TURNS.0, TURNS.1);
        }
        // Each changes how deep it swims, slowly.
        let depth = 0.5 + 0.5 * (self.time as f32 * 0.05 + fish.habit * 40.0).sin();
        let level = lowest + (highest - lowest) * depth;
        let speed = if scared { fish.speed() } else { SWIMS };
        let ahead = Vec3::new(fish.heading.sin(), 0.0, -fish.heading.cos()) * speed;
        let wanted = ahead + Vec3::Y * (level - fish.pos.y).clamp(-0.5, 0.5) * speed.min(2.0);
        if fish.swim(world, wanted) {
            fish.heading += if fish.habit < 0.5 { 4.0 * TICK } else { -4.0 * TICK };
            fish.until_turn = fish.until_turn.max(0.4);
        }
    }
}
