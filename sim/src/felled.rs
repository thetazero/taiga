//! Trees that were chopped: how deep the notch is, and how they fall.

use crate::block::THIN_LOG;
use crate::chunk::SIZE;
use crate::food::Batch;
use crate::hash::HashMap;
use crate::item::Item;
use crate::noise::hash;
use crate::{Block, ChunkPos, Sim, TICK, World};
use glam::{IVec3, Mat3, Vec3};
use serde::{Deserialize, Serialize};
use std::f32::consts::FRAC_PI_2;

/// Seconds that a tree takes to fall flat. The sound of it knows this too.
const FALLS: f32 = 1.4;
/// Seconds that it then lies there, and for how many of them it shrinks into what it gives.
const LIES: f32 = 1.2;
const SHRINKS: f32 = 0.4;
/// How far over it goes where the ground slopes down, in radians.
const FARTHEST: f32 = 1.75;
/// How far aside of where it would fall it may go, to miss other trees, in radians.
const ASIDE: [f32; 7] = [0.0, 0.2, -0.2, 0.4, -0.4, 0.6, -0.6];
/// What's next to the bottom of the trunk doesn't stop it, up to here, in blocks.
const CLEARS: f32 = 2.0;
/// One in this many of a felled tree's leaves leaves a stick.
const LEAVES_PER_STICK: u32 = 10;

/// What chopping has cut out of a trunk.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Notch {
    /// The side it's on.
    pub side: IVec3,
    /// How far through it is, 0 to 1.
    pub progress: f32,
}

impl Notch {
    /// How many sizes it's drawn in.
    pub const SIZES: u8 = 8;

    /// From 1 up.
    pub fn size(self) -> u8 {
        ((self.progress * f32::from(Self::SIZES)).ceil() as u8).clamp(1, Self::SIZES)
    }
}

impl World {
    /// What's been cut out of a block of a tree.
    pub fn notch(&self, p: IVec3) -> Option<Notch> {
        self.notches.get(&p).copied()
    }

    /// All of those in a chunk and right around it.
    pub fn notches_around(&self, pos: ChunkPos) -> HashMap<IVec3, Notch> {
        let near = |v: i32, chunk: i32| (chunk * SIZE - 1..=(chunk + 1) * SIZE).contains(&v);
        self.notches.iter().filter(|(p, _)| near(p.x, pos.x) && near(p.z, pos.z)).map(|(p, n)| (*p, *n)).collect()
    }

    /// Cut into a tree from a side, unless it's already being cut from another.
    pub(crate) fn chop(&mut self, p: IVec3, side: IVec3, progress: f32) {
        let before = self.notch(p);
        let notch = Notch { side: before.map_or(side, |n| n.side), progress };
        self.notches.insert(p, notch);
        if before.map(Notch::size) != Some(notch.size()) {
            self.log_change(p, false);
        }
    }

    /// How far something could fall that way before there's something else, in blocks.
    fn open_way(&self, from: Vec3, direction: Vec3, length: f32) -> f32 {
        let aside = direction.cross(Vec3::Y) * 0.8;
        let blocked = |d: &f32| {
            let p = from + direction * *d + Vec3::Y * 1.5;
            [p - aside, p, p + aside].iter().any(|p| self.holds_items(p.floor().as_ivec3()) > 0.5)
        };
        (2..=length as i32).map(|d| d as f32).find(blocked).unwrap_or(length)
    }
}

/// A tree that's coming down, or lies there for a moment.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct FallingTree {
    /// Where its blocks were, and the snow on them.
    pub blocks: Vec<(IVec3, Block)>,
    pub notches: HashMap<IVec3, Notch>,
    /// What it turns over.
    pivot: Vec3,
    /// Which way it falls.
    direction: Vec3,
    /// Whether it leaves logs and sticks.
    gives: bool,
    /// How high it was, in blocks.
    height: f32,
    /// How far over it is, in radians, and how far it was a tick ago.
    angle: f32,
    previous_angle: f32,
    /// For how long it has been falling, and then lying, in seconds.
    falling: f32,
    lying: Option<f32>,
}

impl FallingTree {
    fn turn(&self, angle: f32) -> Mat3 {
        Mat3::from_axis_angle(Vec3::Y.cross(self.direction), angle)
    }

    /// How it's turned, `t` (0 to 1) of the way from the last tick to this one, and where a point of it is then.
    pub fn placed(&self, t: f32) -> (Mat3, impl Fn(Vec3) -> Vec3) {
        let turn = self.turn(self.previous_angle + (self.angle - self.previous_angle) * t);
        let pivot = self.pivot;
        (turn, move |p| pivot + turn * (p - pivot))
    }

    /// Level, and across the way it falls.
    pub fn across(&self) -> Vec3 {
        self.direction.cross(Vec3::Y)
    }

    /// How far over it is, from 0, upright, to 1, flat.
    pub fn fallen(&self) -> f32 {
        (self.angle / FRAC_PI_2).min(1.0)
    }

    /// How far along turning into items it is, 0 to 1.
    pub fn shrunk(&self) -> f32 {
        self.lying.map_or(0.0, |time| ((time - (LIES - SHRINKS)) / SHRINKS).clamp(0.0, 1.0))
    }

    /// What it gives, and where that is.
    pub(crate) fn items(&self) -> Vec<(Item, Vec3)> {
        let (_, place) = self.placed(1.0);
        let gives = |p: IVec3, block: Block| {
            if block.is_log() {
                Some(Item::Block(block))
            } else {
                let stick = block.is_leaves() && hash(p.y as u32, p.x, p.z).is_multiple_of(LEAVES_PER_STICK);
                stick.then_some(Item::Stick)
            }
        };
        let blocks = if self.gives { &self.blocks[..] } else { &[] };
        blocks.iter().filter_map(|&(p, block)| Some((gives(p, block)?, place(p.as_vec3() + 0.5)))).collect()
    }

    /// Whether its trunk would be in the ground, or in something that was built. It brushes past other trees.
    fn hits(&self, world: &World, angle: f32) -> bool {
        let turn = self.turn(angle);
        let steps = ((self.height - CLEARS) * 2.0).ceil().max(0.0) as i32;
        (0..=steps).map(|i| CLEARS + i as f32 * 0.5).any(|up| {
            let p = self.pivot + turn * (Vec3::Y * up - self.direction * 0.2);
            let cell = p.floor().as_ivec3();
            p.y - p.y.floor() < world.holds_items(cell) && world.at(cell).is_some() && world.tree_at(cell).is_none()
        })
    }

    pub(crate) fn hold_still(&mut self) {
        self.previous_angle = self.angle;
    }

    fn step(&mut self, world: &World) {
        self.hold_still();
        if let Some(time) = &mut self.lying {
            *time += TICK;
            return;
        }
        self.falling += TICK;
        let angle = FRAC_PI_2 * (self.falling / FALLS).powi(3);
        if angle > FARTHEST || self.hits(world, angle) {
            self.lying = Some(0.0);
        } else {
            self.angle = angle;
        }
    }
}

impl Sim {
    /// Have what was a tree fall that way.
    pub(crate) fn topple(
        &mut self,
        blocks: Vec<(IVec3, Block)>,
        notches: HashMap<IVec3, Notch>,
        away: Vec3,
        gives: bool,
    ) {
        let logs = || blocks.iter().filter(|(_, b)| b.is_log());
        let Some(&(bottom, log)) = logs().min_by_key(|(p, _)| p.y) else { return };
        let top = logs().map(|(p, _)| p.y).max().unwrap_or(bottom.y);
        let height = (top + 1 - bottom.y) as f32;
        let foot = bottom.as_vec3() + Vec3::new(0.5, 0.0, 0.5);
        let away = away.with_y(0.0).normalize_or(Vec3::X);
        let ways = ASIDE.map(|angle| Mat3::from_rotation_y(angle) * away);
        let mut direction = away;
        let mut farthest = 0.0;
        for way in ways {
            let open = self.world.open_way(foot, way, height);
            if open > farthest {
                (direction, farthest) = (way, open);
            }
        }
        let edge = if log.is_thin_log() { THIN_LOG / 2.0 } else { 0.5 };
        self.falling_trees.push(FallingTree {
            blocks,
            notches,
            pivot: foot + direction * edge,
            direction,
            gives,
            height,
            angle: 0.0,
            previous_angle: 0.0,
            falling: 0.0,
            lying: None,
        });
    }

    pub(crate) fn tick_falling_trees(&mut self) {
        for tree in &mut self.falling_trees {
            tree.step(&self.world);
        }
        let is_done = |tree: &mut FallingTree| tree.lying.is_some_and(|time| time >= LIES);
        let done: Vec<_> = self.falling_trees.extract_if(.., is_done).collect();
        for (item, at) in done.iter().flat_map(FallingTree::items) {
            self.drop_item(item, Batch { rot: 0.0, count: 1 }, at);
        }
    }
}
