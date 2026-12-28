//! What's seen and pointed at in a cell of the world.

use crate::hands::march;
use crate::water::FULL;
use crate::{Block, Point, World};
use glam::{IVec3, Vec3};
pub use taiga_matter::shape::*;

impl World {
    /// What's seen at a position, in the world: the block, and the snow around it. But rocks and sticks are
    /// `Litter`.
    pub fn shape(&self, p: IVec3) -> Vec<Part> {
        let Some(block) = self.at(p) else { return vec![] };
        let parts = parts(block, p, |to| self.at(p + to).unwrap_or(Block::Air));
        in_snow(parts, self.buried(p)).into_iter().map(|part| part.moved(p.as_vec3())).collect()
    }

    /// The shape of the stairs in a cell, if there are any.
    pub(crate) fn steps(&self, p: IVec3) -> Option<Steps> {
        Some(Steps::new(self.at(p)?.stairs()?, |to| self.at(p + to).unwrap_or(Block::Air)))
    }

    /// What can be pointed at, which is also what's between some of the parts.
    pub(crate) fn aimed_at(&self, p: IVec3) -> Vec<Part> {
        let shape = self.shape(p);
        let mut aimed_at = match self.at(p) {
            // Also what stands on it, and where that could.
            Some(block) if let Some(back) = block.shelf().filter(|_| self.buried(p) == 0) => {
                vec![against(back, (0.0, SHELF_DEPTH), (0.0, 0.99), (-0.5, 0.5)).moved(p.as_vec3())]
            }
            // Or else they'd be hard to use. But snow around them is wider.
            Some(block)
                if (matches!(block.in_spruce(), Block::Gate | Block::Rack)
                    || block.is_ladder()
                    || block.is_antlers())
                    && self.buried(p) == 0 =>
            {
                shape.into_iter().reduce(Part::around).into_iter().collect()
            }
            _ => shape,
        };
        // The block in the ice has to come out first.
        aimed_at.extend(self.ice_shape(p));
        aimed_at
    }

    /// The first ice around a block that's in the way from one point to another: how far that is, and its cell. Whoever stands
    /// on it has their feet in that cell, but over the ice.
    pub(crate) fn ice_between(&self, from: Point, to: Point) -> Option<(f32, IVec3)> {
        let (way, far) = ((to - from).normalize_or_zero(), from.distance(to));
        let hit = |p: IVec3| Some((self.ice_shape(p)?.hit(from, way)?.0.max(0.0), p)).filter(|hit| hit.0 <= far);
        // The first may be right over the ice.
        std::iter::once(from.floor().as_ivec3()).chain(march(from, way, far).map(|step| step.pos)).find_map(hit)
    }

    /// The ice around the block in a cell, if there's some that carries.
    pub(crate) fn ice_shape(&self, p: IVec3) -> Option<Part> {
        let is_iced = self.at(p).is_some_and(|block| self.is_iced_with(p, block));
        is_iced.then(|| Part::between(Vec3::ZERO, Vec3::ONE.with_y(FULL)).moved(p.as_vec3()))
    }
}
