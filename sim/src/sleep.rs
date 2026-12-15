//! Sleeping in a bed. The game only goes by faster meanwhile: everything in it still happens.

use crate::Point;
use crate::chunk::SIZE;
use crate::places::same;
use crate::torus::off;
use crate::{Block, ChunkPos, Input, Player, Sim, TICK, climate};
use glam::{IVec3, Vec2, Vec3};
use serde::{Deserialize, Serialize};

/// Colder than this, and getting colder, the player doesn't sleep.
const TOO_COLD: f32 = 30.0;
/// How high over the bottom of a bed a sleeper's eyes are.
const EYES: f32 = 0.8;
/// More layers of snow than this bury a bed.
const BURIED: u8 = 4;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Sleep {
    /// The head of the bed, and which way that is from its foot.
    pub head: IVec3,
    pub way: IVec3,
    /// How long they've slept, in seconds.
    pub time: f32,
    /// Whether the keys that get them up are still down from before.
    restless: bool,
    /// What their health was in the last tick.
    health: f32,
}

/// Where the eyes of someone are who sleeps in the bed with this head.
pub fn sleep_eye(head: IVec3) -> Vec3 {
    head.as_vec3() + Vec3::new(0.5, EYES, 0.5)
}

impl Sim {
    /// Whether the sun is down.
    pub fn is_night(&self) -> bool {
        climate::is_night(self.time)
    }

    /// Where the player's eyes are, `t` (0 to 1) of the way from the last tick to this one.
    pub fn eye(&self, t: f32) -> Point {
        match &self.sleep {
            Some(sleep) => sleep_eye(sleep.head).into(),
            None => self.player.eye(t),
        }
    }

    /// Which way they look, `t` (0 to 1) of the way from the last tick to this one: in bed, up past its foot.
    pub fn look_direction(&self, t: f32) -> Vec3 {
        match &self.sleep {
            Some(sleep) => (Vec3::Y * 0.15 - sleep.way.as_vec3()).normalize(),
            None => self.player.looks_to(t),
        }
    }

    /// Whether they could sleep in the bed with this head now, or go on sleeping.
    fn can_sleep(&self, head: IVec3) -> bool {
        let is_bed = |p: IVec3| self.world.at(p).is_some_and(|b| b.bed().is_some()) && self.world.buried(p) <= BURIED;
        let foot = self.world.bed_at(head);
        let freezing = self.vitals.warmth < TOO_COLD && self.warming() < 0.0;
        self.is_night() && is_bed(head) && foot.is_some_and(is_bed) && !freezing
    }

    /// Go to sleep in a bed, either half of which is here, if that's possible now.
    pub(crate) fn go_to_sleep(&mut self, pos: IVec3) {
        let Some(bed) = self.world.at(pos).and_then(Block::bed) else { return };
        let head = if bed.is_head { pos } else { pos + bed.to_other };
        self.bed = Some(head);
        let is_taken = self.others().any(|p| p.sleep.is_some_and(|sleep| same(sleep.head, head)));
        if self.can_sleep(head) && !is_taken {
            self.sleep = Some(Sleep { head, way: bed.way, time: 0.0, restless: true, health: self.vitals.health });
        }
    }

    /// The player does nothing this tick if they're asleep. Trying to do anything wakes them.
    pub(crate) fn rest(&mut self) {
        let Some(sleep) = &mut self.sleep else { return };
        let input = &self.doing;
        // So that a click to get up doesn't go right back to bed, and a later one works.
        self.hands.use_held = input.use_held;
        let moves = input.walk != Vec2::ZERO || input.jump || input.dig || input.use_held;
        if moves && !sleep.restless {
            self.sleep = None;
            return;
        }
        sleep.restless &= moves;
        sleep.time += TICK;
        self.doing = Input::default();
    }

    /// Wake up in the morning, or when something's wrong.
    pub(crate) fn wake(&mut self) {
        let Some(sleep) = &mut self.sleep else { return };
        let hurt = self.vitals.health < std::mem::replace(&mut sleep.health, self.vitals.health);
        let head = sleep.head;
        if hurt || self.death.is_some() || self.won || !self.can_sleep(head) {
            self.sleep = None;
        }
    }

    /// Whether everyone who's up is asleep, so that time may go by faster.
    pub(crate) fn all_sleep(&self) -> bool {
        self.those_up().next().is_some() && self.those_up().all(|p| p.sleep.is_some())
    }

    /// A bed here, its foot first, with its head away from the player, if there's room.
    pub(crate) fn placed_bed(&self, foot: IVec3) -> Vec<(IVec3, Block)> {
        let way = self.player.way();
        let head = foot + way;
        let fits = [foot, head].into_iter().all(|p| {
            let room = |b: Block| b == Block::Air || b.is_plant() || b.is_thin_snow();
            let someone = self.someone_overlaps(p) || self.animals.overlap(p);
            self.world.at(p).is_some_and(room) && self.world.at(p - IVec3::Y).is_some_and(Block::is_solid) && !someone
        });
        if fits { vec![(foot, Block::of_bed(false, way)), (head, Block::of_bed(true, way))] } else { Vec::new() }
    }

    /// The head of the player's bed. If it's gone, of the nearest other one.
    pub fn bed(&self) -> Option<IVec3> {
        // It may be too far away to be loaded.
        let is_head = |p: &IVec3| {
            let chunk = self.world.known_chunk(ChunkPos::of_block(p.x, p.z));
            let block = chunk.map(|c| c.get(p.x.rem_euclid(SIZE), p.y, p.z.rem_euclid(SIZE)));
            block.and_then(Block::bed).is_some_and(|b| b.is_head)
        };
        let here = self.player.pos.floor().as_ivec3();
        let others = self.world.saved_blocks().filter(|(_, b)| b.bed().is_some()).map(|(p, _)| p).filter(is_head);
        let nearest = || others.min_by_key(|p| off(*p, here).length_squared());
        self.bed.filter(is_head).or_else(nearest)
    }

    /// Where to stand by the player's bed, which is loaded if need be.
    pub(crate) fn by_bed(&mut self) -> Option<Point> {
        let head = self.bed()?;
        let top = self.world.prepare(head.x, head.z);
        let foot = self.world.bed_at(head).unwrap_or(head);

        let range = |r: i32| -r..=r;
        let around = range(4).flat_map(|x| range(3).flat_map(move |y| range(4).map(move |z| IVec3::new(x, y, z))));
        let mut around: Vec<IVec3> = around.map(|d| head + d).collect();
        around.sort_by_key(|&p| {
            let far = |half: IVec3| (p - half).abs().element_sum();
            // Right next to it, where there's no wall in between, or else on it.
            match far(head).min(far(foot)) {
                0 => 3,
                n => 2 * n,
            }
        });
        Some(around.into_iter().find_map(|p| self.standing_room(p)).map_or(top, Point::from))
    }

    /// Where the player's feet would be if they stood in a cell, if they can.
    fn standing_room(&self, p: IVec3) -> Option<Vec3> {
        let height = self.world.standing_height(p.x, p.y, p.z);
        let held_up = height > 0.0 || self.world.standing_height(p.x, p.y - 1, p.z) >= 1.0;
        let pos = p.as_vec3() + Vec3::new(0.5, height, 0.5);
        let player = Player::at(pos);
        let fits = height < 1.0 && held_up && player.body().touched(&self.world).is_empty();
        (fits && !player.in_water(&self.world) && !player.in_fire(&self.world)).then_some(pos)
    }
}
