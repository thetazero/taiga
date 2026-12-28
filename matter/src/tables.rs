//! Tables and shelves have a few slots, and each holds one thing. This is where those are.

use crate::Block;
use crate::shape::{SHELF_BOARDS, SHELF_DEPTH, TABLE_TOP, out_from};
use crate::torches::TorchKind;
use glam::{IVec3, Vec3};

/// How many slots a table has, two by two: along x first, and then along z. On a shelf, from left to right, and then up.
pub const TABLE_SLOTS: usize = 4;
/// How far the middles of slots are from the sides of the cell.
const INSET: f32 = 0.26;
/// How far they are from the middle of a shelf.
const ASIDE: f32 = 0.235;

impl Block {
    /// Where what's in a slot stands, from the corner of the cell of the table or shelf.
    pub fn spot(self, slot: usize) -> Vec3 {
        let (second, third) = (slot % 2 == 1, slot / 2 == 1);
        if let Some(back) = self.shelf() {
            let across = if second { ASIDE } else { -ASIDE };
            return out_from(back, SHELF_DEPTH / 2.0, SHELF_BOARDS[usize::from(third)], across);
        }
        let at = |far: bool| if far { 1.0 - INSET } else { INSET };
        Vec3::new(at(second), TABLE_TOP, at(third))
    }

    /// The slot that a place on it is in, from the corner of its cell.
    pub fn slot_at(self, place: Vec3) -> usize {
        if let Some(back) = self.shelf() {
            let right = back.as_vec3().cross(Vec3::Y);
            return usize::from((place - 0.5).dot(right) > 0.0) + 2 * usize::from(place.y >= SHELF_BOARDS[1] - 0.05);
        }
        usize::from(place.x > 0.5) + 2 * usize::from(place.z > 0.5)
    }

    /// The cell that things on it are in, when it's here.
    pub fn over(self, p: IVec3) -> IVec3 {
        if self.shelf().is_some() { p } else { p + IVec3::Y }
    }

    /// How wide things are there, at most, and how high.
    pub fn thing_size(self) -> f32 {
        if self.shelf().is_some() { 0.4 } else { 0.46 }
    }
}

/// Whether things on a table have room, with this over it.
pub fn has_room(over: Block) -> bool {
    over == Block::Air || over.is_thin_snow() || over.torch().is_some()
}

impl TorchKind {
    /// Whether it stands on a table, rather than just lie there.
    pub fn is_candle(self) -> bool {
        self != TorchKind::Torch
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::WAYS;

    #[test]
    fn slots_are_where_they_are_pointed_at() {
        for slot in 0..TABLE_SLOTS {
            for on in WAYS.map(|way| Block::BirchShelf.shelf_on(way)).into_iter().chain([Block::Table]) {
                assert_eq!(on.slot_at(on.spot(slot)), slot, "{on:?}");
            }
        }
    }

    #[test]
    fn shelves_know_their_back() {
        for (way, lit) in WAYS.into_iter().flat_map(|way| [(way, false), (way, true)]) {
            for shelf in [Block::Shelf, Block::LarchShelf] {
                let put = shelf.shelf_on(way).with_lit_slots(lit);
                assert_eq!((put.shelf(), put.glow() > 0.0, put.as_carried()), (Some(way), lit, shelf));
                assert_eq!(put.shelf_on(IVec3::X), shelf.shelf_on(IVec3::X).with_lit_slots(lit));
            }
        }
    }
}
