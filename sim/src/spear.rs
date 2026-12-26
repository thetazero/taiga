//! Spears that are thrown, and arrows that are shot. They're `Drop`s that fly until they hit something.

use crate::body::GAP;
use crate::bow::arrow_damage;
use crate::damage::{Harm, Victim};
use crate::food::Batch;
use crate::item::Item;
use crate::{Drop, Material, Sim, Sound, TICK};
use glam::Vec3;

/// How fast they're thrown, and how fast they fall, in blocks per second and per second squared.
const SPEED: f32 = 28.0;
const FALL: f32 = 10.0;
/// How much of their speed is left after a tick under water, and how slow they just sink.
const IN_WATER: f32 = 0.9;
const SLOW: f32 = 6.0;
/// How much a stone spear hurts: more than a stab, as it has to be fetched.
const DAMAGE: f32 = 30.0;
/// How many steps they move in each tick, so that they hit what they should.
const STEPS: u32 = 4;
/// Seconds until one is clear of whoever threw or shot it, and could come down on them.
const LEAVES: f32 = 0.5;
/// How far down one that's stuck in the ground points, at least, of 1.
const STEEP: f32 = 0.8;
/// How fast they sink, in blocks per second, and how much of the way their heads tip down each tick.
const SINKS: f32 = 2.5;
const TIPS: f32 = 0.06;

impl Sim {
    /// Throw the spear that's in hand.
    pub(crate) fn throw_spear(&mut self, item: Item) {
        let Some(worn) = self.inventory.take_used(item) else { return };
        let eye = self.player.eye(1.0);
        let mut spear = Drop::at(item, Batch { rot: 0.0, count: 1 }, eye);
        spear.worn = worn;
        spear.velocity = self.player.look_direction() * SPEED;
        spear.points = Some(self.player.look_direction());
        spear.flying = true;
        spear.thrown_by = Some(self.id);
        self.drops.push(spear);
        self.make_noise(Sound::Throw, eye);
    }

    pub(crate) fn tick_flying(&mut self) {
        let mut drops = std::mem::take(&mut self.drops);
        drops.retain_mut(|drop| !drop.flying || self.fly(drop));
        self.drops = drops;
    }

    /// Move for a tick. Returns whether it's still whole.
    fn fly(&mut self, drop: &mut Drop) -> bool {
        drop.hold_still();
        let cell = drop.cell();
        // Where it isn't loaded yet, it waits.
        if self.world.at(cell).is_none() {
            return true;
        }
        drop.age += TICK;
        if self.world.is_in_water(drop.pos) {
            drop.velocity *= IN_WATER;
            if drop.velocity.length() < SLOW {
                // Its head still points ahead, but an arrow floats up.
                drop.flying = false;
                drop.points = drop.points.filter(|_| drop.item.is_spear());
                return true;
            }
        } else {
            drop.velocity.y -= FALL * TICK;
        }
        let direction = drop.velocity.normalize();
        drop.points = Some(direction);
        for _ in 0..STEPS {
            let from = drop.pos;
            let to = from + drop.velocity * TICK / STEPS as f32;
            // It starts out inside of whoever let it go.
            let thrower = drop.thrown_by.filter(|_| drop.age < LEAVES).map(Victim::Player);
            if let Some((victim, _)) = self.hit_between(from, to, |_, who| Some(who) == thrower) {
                let is_arrow = drop.item == Item::Arrow;
                let damage = if is_arrow { arrow_damage(drop.velocity) } else { DAMAGE * drop.item.sharpness() };
                // Whoever let it go may have left by now.
                let by = drop.thrown_by.unwrap_or(self.id);
                let at = self.someone(by).map_or(from, |p| p.player.pos);
                self.harm(victim, Harm::weapon(damage, by, at, direction));
                drop.stop(direction * -1.5);
                // Arrows don't wear.
                let Some(most) = drop.item.durability() else { return true };
                drop.worn += 1;
                let is_whole = drop.worn < most;
                if !is_whole {
                    self.make_noise(Sound::Snap, drop.pos);
                }
                return is_whole;
            }
            if let Some(top) = self.world.top_of_item_holder(to) {
                if from.y >= top {
                    // It sticks in the ground.
                    drop.pos = to.with_y(top + GAP);
                    let across = direction.with_y(0.0).normalize_or_zero();
                    let down = direction.y.min(-STEEP);
                    drop.stop(Vec3::ZERO);
                    drop.points = Some(across * (1.0 - down * down).max(0.0).sqrt() + Vec3::Y * down);
                    if let Some(material) = Material::underfoot(&self.world, drop.pos) {
                        self.make_noise(Sound::Place(material), drop.pos);
                    }
                } else {
                    // It bounces off, or else it'd be out of reach up there.
                    drop.stop(direction * -1.5);
                    if let Some(block) = self.world.at(to.floor().as_ivec3()) {
                        self.block_noise(Sound::Place, block, to.floor().as_ivec3());
                    }
                }
                return true;
            }
            drop.pos = to;
        }
        true
    }
}

impl Drop {
    /// How fast a spear moves that sinks, which the current pushes along.
    pub(crate) fn sink(&mut self, current: Vec3) {
        self.velocity += (current - Vec3::Y * SINKS - self.velocity) * 0.1;
    }

    /// Its heavy head tips down as it sinks.
    pub(crate) fn tip_down(&mut self) {
        if self.pos.y < self.previous_pos.y {
            self.points = self.points.map(|way| way.lerp(Vec3::NEG_Y, TIPS).normalize_or(Vec3::NEG_Y));
        }
    }

    /// No longer fly, but fall.
    fn stop(&mut self, velocity: Vec3) {
        self.flying = false;
        self.points = None;
        self.velocity = velocity;
    }
}
