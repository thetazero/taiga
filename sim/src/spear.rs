//! Spears that are thrown, and arrows that are shot. They're `Drop`s that fly until they hit something.

use crate::blows::{Blow, What};
use crate::body::GAP;
use crate::bow::arrow_damage;
use crate::damage::{Actor, Harm};
use crate::food::Batch;
use crate::item::Item;
use crate::senses::Who;
use crate::{Drop, Material, Sim, Sound, TICK, hindsight};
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
/// For how many ticks at most one has already flown when the server hears of it. Whom it hits goes back less far.
const LATE: u32 = 45;
/// How far down one that's stuck in the ground points, at least, of 1.
const STEEP: f32 = 0.8;
/// How fast they sink, in blocks per second, and how much of the way their heads tip down each tick.
const SINKS: f32 = 2.5;
const TIPS: f32 = 0.06;

impl Sim {
    /// Throw the spear that's in hand, by someone who saw the world as it was so many ticks `ago`.
    pub(crate) fn throw_spear(&mut self, item: Item, ago: u32) {
        let Some(spear) = self.take_spear(item) else { return };
        self.my_noise(Sound::Throw, spear.pos);
        self.let_fly(spear, ago);
    }

    /// For a client: take what the player throws or shoots out of their inventory.
    pub(crate) fn spend(&mut self, blow: &Blow) -> Option<Drop> {
        match blow.what {
            What::Strike => None,
            What::Throw(item) => self.take_spear(item),
            What::Shoot(drawn) => self.nock(drawn),
        }
    }

    /// Take the spear that's about to fly.
    fn take_spear(&mut self, item: Item) -> Option<Drop> {
        let worn = self.entities.me.inventory.take_used(item)?;
        let eye = self.entities.me.player.eye(1.0);
        let mut spear = Drop::at(item, Batch { rot: 0.0, count: 1 }, eye);
        spear.worn = worn;
        spear.velocity = self.entities.me.player.look_direction() * SPEED;
        spear.points = Some(self.entities.me.player.look_direction());
        spear.flying = true;
        spear.thrown_by = Some(self.entities.me.id);
        Some(spear)
    }

    /// Something flies from now on. For whoever let it go, it has already for so many ticks, past those that they saw then.
    pub(crate) fn let_fly(&mut self, mut drop: Drop, ago: u32) {
        for ago in (0..ago.min(LATE)).rev() {
            if !drop.flying {
                // It fell on for the rest of that, as whoever let it go saw.
                drop.step(&self.world);
            } else if !self.fly(&mut drop, ago.min(hindsight::MOST)) {
                return;
            }
        }
        self.entities.drops.push(drop);
    }

    pub(crate) fn tick_flying(&mut self) {
        let mut drops = std::mem::take(&mut self.entities.drops);
        drops.retain_mut(|drop| !drop.flying || self.fly(drop, 0));
        // Whoever died of it dropped what they had.
        drops.append(&mut self.entities.drops);
        self.entities.drops = drops;
    }

    /// Move for a tick, past where everyone was so many ticks `ago`. Returns whether it's still whole.
    fn fly(&mut self, drop: &mut Drop, ago: u32) -> bool {
        let Some((victim, direction)) = self.fly_on(drop, ago) else { return true };
        let is_arrow = drop.item == Item::Arrow;
        let damage = if is_arrow { arrow_damage(drop.velocity) } else { DAMAGE * drop.item.sharpness() };
        // Whoever let it go may have left by now.
        let by = drop.thrown_by.unwrap_or(self.entities.me.id);
        let at = self.someone(by).map_or(drop.pos, |p| p.player.pos);
        self.turn().hurt(Actor::Player(by), victim, Harm::weapon(damage, at, direction).flying(direction));
        drop.bounce_off(direction);
        // Arrows don't wear.
        let Some(most) = drop.item.durability() else { return true };
        drop.worn += 1;
        let is_whole = drop.worn < most;
        if !is_whole {
            self.make_noise(None, Sound::Snap, drop.pos);
        }
        is_whole
    }

    /// The same, but hurt nobody. Returns whom it hits, and which way it flew.
    pub(crate) fn fly_on(&mut self, drop: &mut Drop, ago: u32) -> Option<(Who, Vec3)> {
        drop.hold_still();
        let cell = drop.cell();
        // Where it isn't loaded yet, it waits.
        self.world.at(cell)?;
        drop.age += TICK;
        if self.world.is_in_water(drop.pos) {
            drop.velocity *= IN_WATER;
            if drop.velocity.length() < SLOW {
                // Its head still points ahead, but an arrow floats up.
                drop.flying = false;
                drop.points = drop.points.filter(|_| drop.item.is_spear());
                return None;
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
            let thrower = drop.thrown_by.filter(|_| drop.age < LEAVES);
            // They're right over what they ride.
            let mount = thrower.and_then(|id| self.mount_of(id)).map(|i| Who::Animal(self.entities.animals[i].id));
            let spared = [thrower.map(Who::Player), mount];
            if let Some((victim, _)) = self.hit_between(from, to, ago, |_, who| spared.contains(&Some(who))) {
                return Some((victim, direction));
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
                        self.make_noise(None, Sound::Place(material), drop.pos);
                    }
                } else {
                    // It bounces off, or else it'd be out of reach up there.
                    drop.stop(direction * -1.5);
                    if let Some(block) = self.world.at(to.floor().as_ivec3()) {
                        self.block_noise(None, Sound::Place, block, to.floor().as_ivec3());
                    }
                }
                return None;
            }
            drop.pos = to;
        }
        None
    }
}

impl Drop {
    /// How fast a spear moves that sinks, which the current pushes along.
    pub(crate) fn sink(&mut self, current: Vec3) {
        self.entity.velocity += (current - Vec3::Y * SINKS - self.entity.velocity) * 0.1;
    }

    /// Its heavy head tips down as it sinks.
    pub(crate) fn tip_down(&mut self) {
        if self.pos.y < self.previous_pos.y {
            self.points = self.points.map(|way| way.lerp(Vec3::NEG_Y, TIPS).normalize_or(Vec3::NEG_Y));
        }
    }

    /// It hit someone.
    pub(crate) fn bounce_off(&mut self, direction: Vec3) {
        self.stop(direction * -1.5);
    }

    /// No longer fly, but fall.
    fn stop(&mut self, velocity: Vec3) {
        self.flying = false;
        self.points = None;
        self.velocity = velocity;
    }
}
