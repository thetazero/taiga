//! What of the blocks, the snow and the ice in a cell can be stood on.

use super::ChunkManager;
use crate::{Block, Point};
use glam::{IVec3, Vec3};
use taiga_matter::shape::Steps;
use taiga_matter::water::FULL;

impl ChunkManager {
    /// How much of a cell stops the player, from the bottom. What isn't loaded, and what's below the world, stops them, so they
    /// can't fall out of it.
    pub fn standing_height(&self, p: IVec3) -> f32 {
        self.standing_height_with(p, 0)
    }

    /// The same, for someone who sinks this many more layers into loose snow.
    pub fn standing_height_with(&self, p: IVec3, sinks: u8) -> f32 {
        match self.at(p) {
            Some(block) if p.y >= 0 => {
                // Only into the topmost.
                let sinks = if sinks > 0 && self.snow_at(p + IVec3::Y).is_some() { 0 } else { sinks };
                let snow = Block::of_snow(self.buried(p));
                let ice = if self.is_iced_with(p, block) { FULL } else { 0.0 };
                block.standing_height_with(sinks).max(snow.standing_height_with(sinks)).max(ice)
            }
            _ => 1.0,
        }
    }

    /// How far the sides of what stops the player are from those of its cell.
    pub fn inset(&self, p: IVec3) -> Vec3 {
        // Snow around it fills the cell.
        self.at(p).filter(|_| self.buried(p) == 0).map_or(Vec3::ZERO, Block::inset)
    }

    /// The shape of the stairs in a cell, if there are any.
    pub fn steps(&self, p: IVec3) -> Option<Steps> {
        Some(Steps::new(self.at(p)?.stairs()?, |to| self.at(p + to).unwrap_or(Block::Air)))
    }

    /// Whether a point is over or in the slab or the lower step of the stairs in a cell.
    pub fn is_lower_step(&self, p: IVec3, at: Point) -> bool {
        let is_low = |steps: Steps| !steps.stairs.upside_down && !steps.is_high(at - Point::from(p.as_vec3()));
        self.at(p).is_some_and(Block::is_low_slab) || self.steps(p).is_some_and(is_low)
    }

    /// Whether a point is in the open half under an upper slab or a trapdoor, or under stairs that are upside down.
    pub fn is_under_step(&self, p: IVec3, at: Point) -> bool {
        let is_open = |steps: Steps| steps.stairs.upside_down && !steps.is_high(at - Point::from(p.as_vec3()));
        let is_under =
            self.at(p).is_some_and(|b| b.is_top_slab() || b.is_shut_trapdoor()) || self.steps(p).is_some_and(is_open);
        is_under && at.y < p.y as f32 + 0.5
    }
}
