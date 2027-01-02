//! Items that lie in the world. They fall, float unless they're spears, ride up on snow, and are picked up by walking to them.

use crate::body::GAP;
use crate::inventory::put_out;
use crate::item::Item;
use crate::noise::hash01;
use crate::player::HEIGHT;
use crate::players::{Person, PlayerId};
use crate::water::FULL;
use crate::{Block, Entities, Entity, ON_CURSOR, Player, Point, Sim, Stack, TICK, Turn, World, is_entity};
use glam::{IVec3, Vec3};
use serde::{Deserialize, Serialize};

/// How far from the player items are picked up: sideways, and below their feet.
const REACH: f32 = 1.5;
/// Seconds until something can be picked up, so that it's seen to come out.
const SETTLES: f32 = 0.5;
/// How many more until what was thrown can be.
const STAYS: f32 = 1.5;
/// How fast what the player drops leaves their hand, in blocks per second.
const THROWN: f32 = 12.0;
/// Seconds until what nobody picked up is gone.
const LASTS: f32 = 300.0;
/// Items of a kind this close together become one heap, in blocks.
const HEAP: f32 = 0.6;
/// How far up something that got stuck looks for a way out, in blocks.
const WAY_UP: i32 = 16;
/// How far below the surface something floats, and how fast it comes up.
const UNDER: f32 = 0.025;
const RISES: f32 = 1.5;
/// Slow enough to fall less than a block each tick.
const MAX_SPEED: f32 = 40.0;

/// Some of an item, lying in the world.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Drop {
    pub entity: Entity,
    pub stack: Stack,
    /// Which way its tip points, if it's a spear or an arrow that's flying, sinking or stuck in the ground.
    pub points: Option<Vec3>,
    /// Whether it was thrown or shot and hasn't hit anything yet.
    pub flying: bool,
    /// By whom, until it's loaded from a save.
    #[serde(skip)]
    pub(crate) thrown_by: Option<PlayerId>,
    /// The `id` of the hound that has it in its mouth: see `hound`.
    #[serde(skip)]
    pub(crate) held_by: Option<u32>,
    /// Seconds it has been lying where it's loaded. Less than 0 is until it can be picked up, if it was thrown.
    pub(crate) age: f32,
    /// Whether it came to rest this tick.
    landed: bool,
}

is_entity!(Drop);

impl World {
    /// How much of a cell items lie on top of, from the bottom. They don't sink into snow, but they do fall
    /// through leaves, as they'd be out of reach in a tree.
    pub(crate) fn holds_items(&self, p: IVec3) -> f32 {
        let branch = |p| self.at(p).is_some_and(Block::is_leaves);
        if branch(p) || (self.at(p).is_some_and(Block::is_snow) && branch(p - IVec3::Y)) {
            return 0.0;
        }
        let snow = self.snow_at(p).map_or(0.0, |(layers, _)| f32::from(layers) / 8.0);
        self.standing_height(p.x, p.y, p.z).max(snow)
    }

    /// The top of what a point is inside of, if it is.
    pub(crate) fn top_of_item_holder(&self, pos: Point) -> Option<f32> {
        let cell = pos.floor().as_ivec3();
        // Fences are higher than their block.
        let height = |p: IVec3| match self.chunks.is_lower_step(p, pos) {
            true => (f32::from(self.buried(p)) / 8.0).max(0.5),
            // Under it.
            false if self.chunks.is_under_step(p, pos) => 0.0,
            false => self.holds_items(p),
        };
        let ice = |p: IVec3| if self.at(p).is_some_and(|b| self.is_iced_with(p, b)) { FULL } else { 0.0 };
        let tops = [cell, cell - IVec3::Y].map(|p| p.y as f32 + height(p).max(ice(p)));
        tops.into_iter().find(|&top| top > pos.y)
    }
}

impl Drop {
    pub(crate) fn at(stack: Stack, pos: impl Into<Point>) -> Self {
        let pos = pos.into();
        // So that each is turned differently.
        let bits = pos.raw().to_array().map(|c| c.to_bits() as i32);
        let yaw = hash01(0xD09 ^ bits[1] as u32, bits[0], bits[2]) * std::f32::consts::TAU;
        Self {
            entity: Entity { yaw, ..Entity::at(pos) },
            stack,
            points: None,
            flying: false,
            thrown_by: None,
            held_by: None,
            age: 0.0,
            landed: false,
        }
    }

    /// Move for a tick.
    pub(crate) fn step(&mut self, world: &World) {
        self.hold_still();
        let cell = self.pos.floor().as_ivec3();
        // Where it isn't loaded yet, it waits.
        if world.at(cell).is_none() {
            return;
        }
        self.age += TICK;
        self.come_out(world);
        let cell = self.pos.floor().as_ivec3();
        let sinks = self.item().is_spear();
        if sinks && world.is_in_water(self.pos) {
            self.sink(world.current(self.pos));
        } else if !sinks && world.has_water(cell) {
            let deep = world.has_water(cell + IVec3::Y);
            let up = if deep { RISES } else { (cell.y as f32 + world.fill(cell) - UNDER - self.pos.y) * 4.0 };
            self.entity.velocity += (world.current(self.entity.pos) - self.entity.velocity) * 0.1;
            self.velocity = self.velocity.with_y(up.clamp(-RISES, RISES));
        } else {
            self.fall(TICK, MAX_SPEED);
        }
        for axis in [1, 0, 2] {
            let mut to = self.pos;
            to.go(axis, self.velocity[axis] * TICK);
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
        let middle = Point::from(self.pos.floor()) + Vec3::new(0.5, GAP, 0.5);
        let up = [self.pos.with_y(top + GAP)].into_iter();
        let sides = [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z].map(|side| middle + side).into_iter();
        let farther_up = (1..=WAY_UP).map(|y| middle + Vec3::Y * y as f32);
        let free = |p: &Point| world.top_of_item_holder(*p).is_none();
        if let Some(out) = up.chain(sides).chain(farther_up).find(free) {
            self.pos = out;
            self.velocity = Vec3::ZERO;
        }
    }

    pub fn item(&self) -> Item {
        self.stack.item()
    }

    pub fn count(&self) -> u32 {
        self.stack.count()
    }

    pub(crate) fn is_at_rest(&self) -> bool {
        self.pos.distance(self.previous_pos) < 0.001
    }

    /// Whether it's food that has come to rest.
    pub(crate) fn is_food(&self) -> bool {
        self.item().is_food() && self.is_at_rest()
    }

    pub(crate) fn cell(&self) -> IVec3 {
        self.pos.floor().as_ivec3()
    }

    fn is_in_reach(&self, player: &Player) -> bool {
        let to = self.pos - player.pos;
        !self.flying && self.age >= SETTLES && to.with_y(0.0).length() <= REACH && (-REACH..=HEIGHT).contains(&to.y)
    }

    /// Whether another can be in one heap with it.
    fn goes_with(&self, other: &Drop) -> bool {
        self.stack.joins(&other.stack)
            && self.held_by.is_none()
            && other.held_by.is_none()
            && self.points.is_none()
            && other.points.is_none()
            && self.is_at_rest()
            && other.is_at_rest()
            && self.pos.distance(other.pos) < HEAP
    }

    /// Returns what has gone bad, unless that's all there is.
    pub(crate) fn spoil(&mut self, temperature: f32, dt: f32) -> Vec<Stack> {
        self.stack.spoil(temperature, dt);
        let mut bad = self.stack.take_bad();
        if self.stack.is_empty()
            && let Some(all) = bad.pop()
        {
            self.stack = all;
        }
        bad
    }
}

impl Turn<'_> {
    /// One of what's lying there is gone.
    pub(crate) fn lose_drop(&mut self, i: usize) {
        self.entities.drops[i].stack.take(1);
        if self.entities.drops[i].stack.is_empty() {
            self.entities.drops.remove(i);
        }
    }

    /// Have new items come out of a point in the world.
    pub(crate) fn drop_item(&mut self, item: Item, count: u32, from: impl Into<Point>) {
        let from = from.into();
        Stack::all(item, count).into_iter().for_each(|stack| self.drop_stack(stack, from));
    }

    /// The same, for what may not be new. Nothing comes out if it's empty.
    pub(crate) fn drop_stack(&mut self, stack: Stack, from: impl Into<Point>) {
        if stack.is_empty() {
            return;
        }
        let from = from.into();
        let n = self.entities.drops.len() as i32;
        let random = |salt: u32| hash01(0xD0 + salt, self.ticks as i32, n) * 2.0 - 1.0;
        let aside = Vec3::new(random(0), 0.0, random(1));
        let mut drop = Drop::at(stack, from + aside * 0.2);
        drop.velocity = aside * 0.8 + Vec3::Y * 2.0;
        self.entities.drops.push(drop);
    }
}

impl Sim {
    /// Throw one of what's in hand, or all that's in that slot, to where it isn't picked up again right away.
    pub fn throw(&mut self, all: bool) {
        self.throw_from(self.entities.me.inventory.selected(), all);
    }

    /// The same, from any slot.
    pub fn throw_from(&mut self, slot: usize, all: bool) {
        if !self.is_up() || self.entities.me.sleep.is_some() {
            return;
        }
        let first = self.entities.drops.len();
        self.drop_slot(slot, if all { u32::MAX } else { 1 }, self.entities.me.player.eye(1.0) + Vec3::NEG_Y * 0.3);
        let velocity = self.entities.me.player.look_direction() * THROWN + Vec3::Y * 2.0;
        for drop in &mut self.entities.drops[first..] {
            drop.velocity += velocity;
            drop.thrown_by = Some(self.entities.me.id);
            drop.age = -STAYS;
        }
    }

    /// Have as much as that of what's in a slot come out of a point in the world.
    fn drop_slot(&mut self, slot: usize, most: u32, from: impl Into<Point>) {
        if let Some(stack) = self.entities.me.inventory.take_from(slot, most) {
            self.turn().drop_stack(put_out(stack), from);
        }
    }

    /// Put what the cursor holds back in the inventory, as it's closed. If there's no room, it's dropped.
    pub fn clear_cursor(&mut self) {
        self.entities.me.inventory.clear_cursor();
        self.drop_slot(ON_CURSOR, u32::MAX, self.entities.me.player.pos + Vec3::Y * 0.5);
    }
}

impl Turn<'_> {
    /// Drop all that the player carries where they are.
    pub(crate) fn drop_inventory(&mut self) {
        let mut carried = std::mem::take(&mut self.entities.me.inventory);
        carried.douse_torches();
        let from = self.entities.me.player.pos + Vec3::Y * 0.5;
        carried.take_all().into_iter().for_each(|stack| self.drop_stack(stack, from));
    }
}

impl Sim {
    pub(crate) fn tick_drops(&mut self) {
        self.each(|sim| {
            for stack in sim.entities.me.inventory.take_spilled() {
                let at = sim.entities.me.player.pos + Vec3::Y * 0.5;
                sim.turn().drop_stack(stack, at);
            }
        });
        self.tick_flying();
        let Entities { animals, drops, .. } = &mut self.entities;
        for drop in drops.iter_mut().filter(|d| !d.flying) {
            let holder = drop.held_by.and_then(|id| animals.by_id(id)).filter(|a| !a.is_dead());
            if let Some(holder) = holder {
                drop.hold_still();
                drop.velocity = Vec3::ZERO;
                // Across its mouth.
                (drop.pos, drop.yaw) = (holder.jaws(), holder.yaw);
                (drop.points, drop.landed) = (None, false);
                // It's in reach once it has been there for a moment, and doesn't get old.
                drop.age = (drop.age + TICK).min(SETTLES);
                continue;
            }
            drop.held_by = None;
            let was_at_rest = drop.is_at_rest();
            drop.step(&self.around.world);
            // Only what just landed can be new to a heap.
            drop.landed = drop.is_at_rest() && !was_at_rest;
        }
        self.heap_up();
        self.entities.drops.retain(|drop| drop.age < LASTS);
        self.each_up(|sim| {
            let Person { player, inventory, .. } = &mut *sim.entities.me;
            sim.entities.drops.retain(|drop| !(drop.is_in_reach(player) && inventory.pick_up(drop.stack.clone())));
        });
    }

    fn heap_up(&mut self) {
        let mut i = 0;
        while i < self.entities.drops.len() {
            let new = &self.entities.drops[i];
            let heap = new
                .landed
                .then(|| (0..self.entities.drops.len()).find(|&j| j != i && self.entities.drops[j].goes_with(new)));
            if let Some(heap) = heap.flatten() {
                let (stack, age) = (self.entities.drops[i].stack.clone(), self.entities.drops[i].age);
                self.entities.drops[heap].stack.add(stack);
                // It lasts as long as the newest of it.
                self.entities.drops[heap].age = self.entities.drops[heap].age.min(age);
                self.entities.drops.remove(i);
            } else {
                i += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_lies_there_where_there_is_none() {
        let mut sim = crate::made::sim(1, 1);
        sim.turn().drop_item(Item::Stick, 0, Vec3::ZERO);
        sim.turn().drop_stack(Stack::new(Item::Bone, 0), Vec3::ZERO);
        assert!(sim.entities.drops.is_empty());
    }
}
