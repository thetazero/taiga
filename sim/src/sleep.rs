//! Sleeping in a bed. The game only goes by faster meanwhile: everything in it still happens.

use crate::vitals::warming;
use crate::{Block, Input, Sim, TICK, climate};
use glam::{IVec3, Vec2, Vec3};

/// Colder than this, and getting colder, the player doesn't sleep.
const TOO_COLD: f32 = 30.0;
/// How high over the bottom of a bed a sleeper's eyes are.
const EYES: f32 = 0.8;
/// More layers of snow than this bury a bed.
const BURIED: u8 = 4;

pub struct Sleep {
    /// The head of the bed, and which way that is from its foot.
    head: IVec3,
    way: IVec3,
    /// How long they've slept, in seconds.
    pub time: f32,
    /// Whether the keys that get them up are still down from before.
    restless: bool,
}

impl Sim {
    /// Whether the sun is down.
    pub fn is_night(&self) -> bool {
        let winter = climate::winteriness(self.time);
        !(6.0 + 2.5 * winter..20.0 - 2.5 * winter).contains(&self.hour())
    }

    /// Where the player's eyes are, `t` (0 to 1) of the way from the last tick to this one.
    pub fn eye(&self, t: f32) -> Vec3 {
        match &self.sleep {
            Some(sleep) => sleep.head.as_vec3() + Vec3::new(0.5, EYES, 0.5),
            None => self.player.eye(t),
        }
    }

    /// Which way they look: in bed, up past its foot.
    pub fn look_direction(&self) -> Vec3 {
        match &self.sleep {
            Some(sleep) => (Vec3::Y * 0.15 - sleep.way.as_vec3()).normalize(),
            None => self.player.look_direction(),
        }
    }

    /// Whether they could sleep in the bed with this head now, or go on sleeping.
    fn can_sleep(&self, head: IVec3) -> bool {
        let is_bed = |p: IVec3| self.world.at(p).is_some_and(|b| b.bed().is_some()) && self.world.buried(p) <= BURIED;
        let foot = self.world.bed_at(head);
        let freezing = self.vitals.warmth < TOO_COLD && warming(self.heat.felt()) < 0.0;
        self.is_night() && is_bed(head) && foot.is_some_and(is_bed) && !freezing
    }

    /// Go to sleep in a bed, either half of which is here, if that's possible now.
    pub(crate) fn go_to_sleep(&mut self, pos: IVec3) {
        let Some(bed) = self.world.at(pos).and_then(Block::bed) else { return };
        let head = if bed.is_head { pos } else { pos + bed.to_other };
        if self.can_sleep(head) {
            self.sleep = Some(Sleep { head, way: bed.way, time: 0.0, restless: true });
        }
    }

    /// What the player does this tick, which is nothing if they're asleep. Trying to do anything wakes them.
    pub(crate) fn rest(&mut self, input: &Input) -> Input {
        let Some(sleep) = &mut self.sleep else { return *input };
        // So that a click to get up doesn't go right back to bed, and a later one works.
        self.hands.use_held = input.use_held;
        let moves = input.walk != Vec2::ZERO || input.jump || input.dig || input.use_held;
        if moves && !sleep.restless {
            self.sleep = None;
            return *input;
        }
        sleep.restless &= moves;
        sleep.time += TICK;
        Input::default()
    }

    /// Wake up in the morning, or when something's wrong. `health` is what it was before this tick.
    pub(crate) fn wake(&mut self, health: f32) {
        let Some(sleep) = &self.sleep else { return };
        let hurt = self.vitals.health < health;
        if hurt || self.death.is_some() || self.won || !self.can_sleep(sleep.head) {
            self.sleep = None;
        }
    }

    /// Put a bed here, with its head away from the player. Returns whether there's room.
    pub(crate) fn place_bed(&mut self, foot: IVec3) -> bool {
        let look = self.player.look_direction();
        let way = if look.x.abs() > look.z.abs() {
            IVec3::X * look.x.signum() as i32
        } else {
            IVec3::Z * look.z.signum() as i32
        };
        let head = foot + way;
        let fits = [foot, head].into_iter().all(|p| {
            let room = |b: Block| b == Block::Air || b.is_plant() || b.is_thin_snow();
            let someone = self.player.overlaps(p) || self.animals.overlap(p);
            self.world.at(p).is_some_and(room) && self.world.at(p - IVec3::Y).is_some_and(Block::is_solid) && !someone
        });
        if fits {
            self.world.set(foot, Block::of_bed(false, way));
            self.world.set(head, Block::of_bed(true, way));
        }
        fits
    }
}
