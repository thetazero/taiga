//! Spears that are thrown. They're `Drop`s that fly until they hit something.

use crate::body::GAP;
use crate::food::Batch;
use crate::item::Item;
use crate::{Block, Drop, Material, Sim, Sound, TICK};
use glam::Vec3;

/// How fast they're thrown, and how fast they fall, in blocks per second and per second squared.
const SPEED: f32 = 28.0;
const FALL: f32 = 10.0;
/// How much of their speed is left after a tick under water, and how slow they just float.
const IN_WATER: f32 = 0.9;
const SLOW: f32 = 6.0;
/// How much one hurts: more than a stab, as it has to be fetched.
const DAMAGE: f32 = 30.0;
/// How many steps they move in each tick, so that they hit what they should.
const STEPS: u32 = 4;
/// How far down one that's stuck in the ground points, at least, of 1.
const STEEP: f32 = 0.8;

impl Sim {
    /// Throw the spear that's in hand.
    pub(crate) fn throw_spear(&mut self) {
        let Some(worn) = self.inventory.take_tool(Item::Spear) else { return };
        let eye = self.player.eye(1.0);
        let mut spear = Drop::at(Item::Spear, Batch { rot: 0.0, count: 1 }, eye);
        spear.worn = worn;
        spear.velocity = self.player.look_direction() * SPEED;
        spear.points = Some(self.player.look_direction());
        spear.flying = true;
        self.drops.push(spear);
        self.make_noise(Sound::Throw, eye);
    }

    pub(crate) fn tick_spears(&mut self) {
        let mut drops = std::mem::take(&mut self.drops);
        drops.retain_mut(|drop| !drop.flying || self.fly(drop));
        self.drops = drops;
    }

    /// Move for a tick. Returns whether the spear is still whole.
    fn fly(&mut self, spear: &mut Drop) -> bool {
        spear.hold_still();
        spear.age += TICK;
        let cell = spear.cell();
        // Where it isn't loaded yet, it waits.
        if self.world.at(cell).is_none() {
            return true;
        }
        if self.world.at(cell).is_some_and(Block::is_water) {
            spear.velocity *= IN_WATER;
            if spear.velocity.length() < SLOW {
                spear.stop(Vec3::ZERO);
                return true;
            }
        } else {
            spear.velocity.y -= FALL * TICK;
        }
        let direction = spear.velocity.normalize();
        spear.points = Some(direction);
        for _ in 0..STEPS {
            let from = spear.pos;
            let to = from + spear.velocity * TICK / STEPS as f32;
            if let Some(i) = self.animals.hit_between(from, to) {
                self.hurt(i, DAMAGE, direction);
                spear.stop(direction * -1.5);
                spear.worn += 1;
                return Item::Spear.durability().is_none_or(|most| spear.worn < most);
            }
            if let Some(top) = self.world.top_of_item_holder(to) {
                if from.y >= top {
                    // It sticks in the ground.
                    spear.pos = to.with_y(top + GAP);
                    let across = direction.with_y(0.0).normalize_or_zero();
                    let down = direction.y.min(-STEEP);
                    spear.stop(Vec3::ZERO);
                    spear.points = Some(across * (1.0 - down * down).max(0.0).sqrt() + Vec3::Y * down);
                    if let Some(material) = Material::underfoot(&self.world, spear.pos) {
                        self.make_noise(Sound::Place(material), spear.pos);
                    }
                } else {
                    // It bounces off, or else it'd be out of reach up there.
                    spear.stop(direction * -1.5);
                    if let Some(block) = self.world.at(to.floor().as_ivec3()) {
                        self.block_noise(Sound::Place, block, to.floor().as_ivec3());
                    }
                }
                return true;
            }
            spear.pos = to;
        }
        true
    }
}

impl Drop {
    /// No longer fly, but fall.
    fn stop(&mut self, velocity: Vec3) {
        self.flying = false;
        self.points = None;
        self.velocity = velocity;
    }
}
