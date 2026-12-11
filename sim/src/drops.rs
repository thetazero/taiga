//! Items that lie in the world. They fall, float unless they're spears, ride up on snow, and are picked up by walking to them.

use crate::body::GAP;
use crate::food::Batch;
use crate::item::Item;
use crate::noise::hash01;
use crate::player::{GRAVITY, HEIGHT};
use crate::{Block, LIT_TORCH, ON_CURSOR, Player, Sim, TICK, TORCH, World};
use glam::{IVec3, Vec3};

/// How far from the player items are picked up: sideways, and below their feet.
const REACH: f32 = 1.5;
/// Seconds until something can be picked up, so that it's seen to come out.
const SETTLES: f32 = 0.5;
/// How many more until what was thrown can be.
const STAYS: f32 = 1.5;
/// Seconds until what nobody picked up is gone.
const LASTS: f32 = 300.0;
/// Items of a kind this close together become one heap, in blocks.
const HEAP: f32 = 0.6;
/// How warm what was carried is, in degrees, and about how many seconds it takes to get as warm as the air.
const CARRIED: f32 = 10.0;
const WARMS: f32 = 10.0;
/// How far up something that got stuck looks for a way out, in blocks.
const WAY_UP: i32 = 16;
/// How far below the surface something floats, and how fast it comes up.
const UNDER: f32 = 0.025;
const RISES: f32 = 1.5;
/// Slow enough to fall less than a block each tick.
const MAX_SPEED: f32 = 40.0;

/// Some of an item, lying in the world.
pub struct Drop {
    pub item: Item,
    /// How many, and how bad they've gone.
    pub batch: Batch,
    /// How often it has been used, if it's a tool or a torch. Tools are never several, and of torches, only one has.
    pub(crate) worn: u32,
    temperature: f32,
    /// The middle of its bottom.
    pub pos: Vec3,
    /// Where it was a tick ago, for drawing in between.
    pub previous_pos: Vec3,
    /// Which way it's turned, in radians.
    pub yaw: f32,
    /// Which way its tip points, if it's a spear or an arrow that's flying, sinking or stuck in the ground.
    pub points: Option<Vec3>,
    /// Whether it was thrown or shot and hasn't hit anything yet.
    pub flying: bool,
    pub(crate) velocity: Vec3,
    /// Seconds it has been lying where it's loaded. Less than 0 is until it can be picked up, if it was thrown.
    pub(crate) age: f32,
    /// Whether it came to rest this tick.
    landed: bool,
}

impl World {
    /// How much of a cell items lie on top of, from the bottom. They don't sink into snow, but they do fall
    /// through the branches of trees, where they'd be out of reach.
    pub(crate) fn holds_items(&self, p: IVec3) -> f32 {
        let branch = |p| self.at(p).is_some_and(Block::is_leaves) && !self.is_placed(p);
        if branch(p) || (self.at(p).is_some_and(Block::is_snow) && branch(p - IVec3::Y)) {
            return 0.0;
        }
        let snow = self.snow_at(p).map_or(0.0, |(layers, _)| f32::from(layers) / 8.0);
        self.standing_height(p.x, p.y, p.z).max(snow)
    }

    /// The top of what a point is inside of, if it is.
    pub(crate) fn top_of_item_holder(&self, pos: Vec3) -> Option<f32> {
        let cell = pos.floor().as_ivec3();
        // Fences are higher than their block.
        let height = |p: IVec3| match self.is_lower_step(p, pos) {
            true => (f32::from(self.buried(p)) / 8.0).max(0.5),
            // Under it.
            false if self.at(p) == Some(Block::TopSlab) && pos.y < p.y as f32 + 0.5 => 0.0,
            false => self.holds_items(p),
        };
        let tops = [cell, cell - IVec3::Y].map(|p| p.y as f32 + height(p));
        tops.into_iter().find(|&top| top > pos.y)
    }
}

impl Drop {
    pub(crate) fn at(item: Item, batch: Batch, pos: Vec3) -> Self {
        // So that each is turned differently.
        let bits = pos.to_array().map(|c| c.to_bits() as i32);
        let yaw = hash01(0xD09 ^ bits[1] as u32, bits[0], bits[2]) * std::f32::consts::TAU;
        Self {
            item,
            batch,
            worn: 0,
            temperature: CARRIED,
            pos,
            previous_pos: pos,
            yaw,
            points: None,
            flying: false,
            velocity: Vec3::ZERO,
            age: 0.0,
            landed: false,
        }
    }

    /// Move for a tick.
    fn step(&mut self, world: &World) {
        self.hold_still();
        let cell = self.pos.floor().as_ivec3();
        // Where it isn't loaded yet, it waits.
        if world.at(cell).is_none() {
            return;
        }
        self.age += TICK;
        self.come_out(world);
        let cell = self.pos.floor().as_ivec3();
        let sinks = self.item.is_spear();
        if sinks && world.is_in_water(self.pos) {
            self.sink(world.current(self.pos));
        } else if !sinks && world.at(cell).is_some_and(Block::is_water) {
            let deep = world.at(cell + IVec3::Y).is_some_and(Block::is_water);
            let up = if deep { RISES } else { (cell.y as f32 + world.fill(cell) - UNDER - self.pos.y) * 4.0 };
            self.velocity += (world.current(self.pos) - self.velocity) * 0.1;
            self.velocity = self.velocity.with_y(up.clamp(-RISES, RISES));
        } else {
            self.velocity.y = (self.velocity.y - GRAVITY * TICK).max(-MAX_SPEED);
        }
        for axis in [1, 0, 2] {
            let mut to = self.pos;
            to[axis] += self.velocity[axis] * TICK;
            if let Some(top) = world.top_of_item_holder(to) {
                if axis == 1 && self.velocity.y < 0.0 {
                    // It landed.
                    self.pos.y = self.pos.y.min(top + GAP);
                    self.velocity = Vec3::ZERO;
                }
                self.velocity[axis] = 0.0;
            } else {
                self.pos = to;
            }
        }
        if sinks && world.is_in_water(self.pos) {
            self.tip_down();
        }
    }

    /// Out of snow that fell on it, or a block that was put there.
    fn come_out(&mut self, world: &World) {
        let Some(top) = world.top_of_item_holder(self.pos) else { return };
        let middle = self.pos.floor() + Vec3::new(0.5, GAP, 0.5);
        let up = [self.pos.with_y(top + GAP)].into_iter();
        let sides = [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z].map(|side| middle + side).into_iter();
        let farther_up = (1..=WAY_UP).map(|y| middle + Vec3::Y * y as f32);
        let free = |p: &Vec3| world.top_of_item_holder(*p).is_none();
        if let Some(out) = up.chain(sides).chain(farther_up).find(free) {
            self.pos = out;
            self.velocity = Vec3::ZERO;
        }
    }

    fn is_at_rest(&self) -> bool {
        self.pos.distance(self.previous_pos) < 0.001
    }

    /// Whether it's food that has come to rest.
    pub(crate) fn is_food(&self) -> bool {
        self.item.keeps().is_some() && self.is_at_rest()
    }

    pub(crate) fn cell(&self) -> IVec3 {
        self.pos.floor().as_ivec3()
    }

    fn is_in_reach(&self, player: &Player) -> bool {
        let to = self.pos - player.pos;
        !self.flying
            && !self.is_molten()
            && self.age >= SETTLES
            && to.with_y(0.0).length() <= REACH
            && (-REACH..=HEIGHT).contains(&to.y)
    }

    /// Whether another can be in one heap with it.
    fn goes_with(&self, other: &Drop) -> bool {
        self.item == other.item
            && !self.item.is_single()
            && self.batch.is_like(other.batch)
            && self.worn + other.worn == 0
            && self.points.is_none()
            && other.points.is_none()
            && self.is_at_rest()
            && other.is_at_rest()
            && self.pos.distance(other.pos) < HEAP
    }

    pub(crate) fn hold_still(&mut self) {
        self.previous_pos = self.pos;
    }

    /// Let it get closer to the temperature of the air, and melt if it's hot enough.
    pub(crate) fn warm(&mut self, air: f32, dt: f32) {
        self.temperature += (air - self.temperature) * (dt / WARMS).min(1.0);
        if let Some((_, becomes)) = self.item.melts().filter(|m| self.temperature >= m.0) {
            self.item = becomes;
        }
    }

    /// Whether it's a puddle of metal. It can't be picked up until that has cooled.
    pub fn is_molten(&self) -> bool {
        self.item.melts().is_some_and(|m| self.temperature >= m.0)
    }

    pub(crate) fn spoil(&mut self, temperature: f32, dt: f32) {
        self.batch.spoil(self.item, temperature, dt);
        if self.item.keeps().is_some() && self.batch.rot >= 1.0 {
            self.item = Item::Rotten;
            self.batch.rot = 0.0;
        }
    }
}

impl Sim {
    /// Have an item come out of a point in the world.
    pub(crate) fn drop_item(&mut self, item: Item, batch: Batch, from: Vec3) {
        self.drop_worn(item, batch, 0, from);
    }

    /// Lay an item down somewhere.
    pub fn lay_down(&mut self, item: Item, count: u32, at: Vec3) {
        self.drops.push(Drop::at(item, Batch { rot: 0.0, count }, at));
    }

    /// Drop all that the player carries where they are.
    pub(crate) fn drop_inventory(&mut self) {
        let mut carried = std::mem::take(&mut self.inventory);
        carried.douse_torches();
        let from = self.player.pos + Vec3::Y * 0.5;
        for (item, batch) in carried.take_spilled() {
            self.drop_item(item, batch, from);
        }
        let slots = carried.slots().iter().copied().zip(*carried.worn()).collect::<Vec<_>>();
        for (item, count, worn) in slots.into_iter().filter_map(|(slot, worn)| slot.map(|s| (s.0, s.1, worn))) {
            if item.keeps().is_some() {
                for batch in carried.take_food(item, count) {
                    self.drop_item(item, batch, from);
                }
            } else {
                self.drop_worn(item, Batch { rot: 0.0, count }, worn, from);
            }
        }
    }

    /// Throw one of what's in hand, or all that's in that slot, to where it isn't picked up again right away.
    pub fn throw(&mut self, all: bool) {
        self.throw_from(self.inventory.selected(), all);
    }

    /// The same, from any slot.
    pub fn throw_from(&mut self, slot: usize, all: bool) {
        if self.death.is_some() || self.won || self.sleep.is_some() {
            return;
        }
        let first = self.drops.len();
        self.drop_slot(slot, if all { u32::MAX } else { 1 }, self.player.eye(1.0) - Vec3::Y * 0.3);
        let velocity = self.player.look_direction() * 6.0 + Vec3::Y * 2.0;
        for drop in &mut self.drops[first..] {
            drop.velocity += velocity;
            drop.age = -STAYS;
        }
    }

    /// Have as much as that of what's in a slot come out of a point in the world.
    fn drop_slot(&mut self, slot: usize, most: u32, from: Vec3) {
        let Some((item, batches, worn)) = self.inventory.take_from(slot, most) else { return };
        // It goes out.
        let item = if item == LIT_TORCH { TORCH } else { item };
        for batch in batches {
            self.drop_worn(item, batch, worn, from);
        }
    }

    /// Put what the cursor holds back in the inventory, as it's closed. If there's no room, it's dropped.
    pub fn clear_cursor(&mut self) {
        self.inventory.clear_cursor();
        self.drop_slot(ON_CURSOR, u32::MAX, self.player.pos + Vec3::Y * 0.5);
    }

    /// Have items come out of a point in the world, of tools and torches that may have been used. Of several, one has.
    pub(crate) fn drop_worn(&mut self, item: Item, batch: Batch, worn: u32, from: Vec3) {
        if item.is_single() && batch.count > 1 {
            // Each by itself.
            for i in 0..batch.count {
                self.drop_worn(item, Batch { count: 1, ..batch }, if i == 0 { worn } else { 0 }, from);
            }
            return;
        }
        if batch.count == 0 {
            return;
        }
        let n = self.drops.len() as i32;
        let random = |salt: u32| hash01(0xD0 + salt, self.ticks as i32, n) * 2.0 - 1.0;
        let aside = Vec3::new(random(0), 0.0, random(1));
        let mut drop = Drop::at(item, batch, from + aside * 0.2);
        drop.worn = worn;
        drop.velocity = aside * 0.8 + Vec3::Y * 2.0;
        self.drops.push(drop);
    }

    pub(crate) fn tick_drops(&mut self) {
        for (item, batch) in self.inventory.take_spilled() {
            self.drop_item(item, batch, self.player.pos + Vec3::Y * 0.5);
        }
        self.tick_flying();
        for drop in self.drops.iter_mut().filter(|d| !d.flying) {
            let was_at_rest = drop.is_at_rest();
            drop.step(&self.world);
            // Only what just landed can be new to a heap.
            drop.landed = drop.is_at_rest() && !was_at_rest;
        }
        self.heap_up();
        let (player, inventory) = (&self.player, &mut self.inventory);
        self.drops.retain(|drop| drop.age < LASTS);
        self.drops.retain(|drop| !(drop.is_in_reach(player) && inventory.pick_up(drop.item, drop.batch, drop.worn)));
    }

    fn heap_up(&mut self) {
        let mut i = 0;
        while i < self.drops.len() {
            let new = &self.drops[i];
            let heap = new.landed.then(|| (0..self.drops.len()).find(|&j| j != i && self.drops[j].goes_with(new)));
            if let Some(heap) = heap.flatten() {
                let (batch, age) = (self.drops[i].batch, self.drops[i].age);
                let (there, new) = (self.drops[heap].batch.count as f32, batch.count as f32);
                self.drops[heap].temperature =
                    (self.drops[heap].temperature * there + self.drops[i].temperature * new) / (there + new);
                self.drops[heap].batch.merge(batch);
                // It lasts as long as the newest of it.
                self.drops[heap].age = self.drops[heap].age.min(age);
                self.drops.remove(i);
            } else {
                i += 1;
            }
        }
    }
}
