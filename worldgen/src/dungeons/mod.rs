//! How dungeons are made, whichever they are: the old mines in the north, and the forges in volcanoes.
//!
//! Each is planned first: its rooms are placed, from the top to the bottom, and then the ways between them, see `builder.rs`. Then
//! each of those builds itself, whatever the rest is like. What makes a dungeon its own is its `Style`, with a table of the kinds of
//! rooms there can be and one of the kinds of ways, its way in, and where it is in the world.
//!
//! What's in them is only blocks, like all of the land.

pub(crate) mod builder;
pub(crate) mod links;
pub(crate) mod rooms;

use crate::blocks::Blocks;
use crate::{forges, mines};
pub(crate) use builder::{Plan, Site, Space};
use glam::{IVec2, IVec3};
use links::Link;
use taiga_matter::Block;
use taiga_matter::chunk::{Chunk, ChunkPos, SIZE, all_columns};
use taiga_matter::hash::HashMap;

/// Whether what grows or lies in a column would be in the way into any dungeon, or float over what's dug out there.
pub(crate) fn stands_at(seed: u32, x: i32, z: i32) -> bool {
    mines::stands_at(seed, x, z) || forges::stands_at(seed, x, z)
}

/// What all dungeons of a kind have in common.
pub(crate) struct Style {
    pub rooms: &'static [rooms::Kind],
    pub links: &'static [links::Kind],
    /// Put what was left along a way there, once that's dug.
    pub leave: fn(&mut Blocks, &Link),
    /// Put what's left of someone there, who rises from it. Returns whether there was a place.
    pub dead: fn(&mut Blocks, IVec3) -> bool,
    /// How many blocks of floor there are in rooms for each of those, at the top and at the bottom.
    pub space: [f32; 2],
    /// Whether ways may go down by a ladder.
    pub climbs: bool,
}

/// One that's built.
#[derive(Clone)]
pub struct Dungeon {
    /// What it's made of, by x and z, with the air in it.
    blocks: HashMap<(i32, i32), Vec<(i32, Block)>>,
    /// The middle of each room, on its floor, and what it is.
    pub rooms: Vec<(&'static str, IVec3)>,
}

impl Dungeon {
    pub(crate) fn new(plan: &Plan, blocks: Blocks) -> Self {
        let mut columns: HashMap<_, Vec<_>> = HashMap::default();
        for (p, block) in blocks.all {
            columns.entry((p.x, p.z)).or_default().push((p.y, block));
        }
        columns.values_mut().for_each(|column| column.sort_unstable_by_key(|c| c.0));
        Self { blocks: columns, rooms: plan.rooms.iter().map(|room| (room.kind.name, room.middle())).collect() }
    }

    /// How it's seen from some other way around the world.
    pub(crate) fn moved(&self, by: IVec2) -> Self {
        let blocks = self.blocks.iter().map(|(&(x, z), column)| ((x + by.x, z + by.y), column.clone())).collect();
        Self { blocks, rooms: self.rooms.iter().map(|&(name, p)| (name, p + IVec3::new(by.x, 0, by.y))).collect() }
    }

    /// Put what's in a chunk of it there. `tops` are how high the ground is in each column, which is as high as its roof or
    /// floor under the sky after that.
    pub(crate) fn lay(&self, chunk: &mut Chunk, pos: ChunkPos, tops: &mut [i32]) {
        for (cx, cz) in all_columns() {
            let Some(column) = self.blocks.get(&(pos.x * SIZE + cx, pos.z * SIZE + cz)) else { continue };
            column.iter().for_each(|&(y, block)| chunk.lay(cx, y, cz, block));
            let top = &mut tops[(cx * SIZE + cz) as usize];
            while *top > 0 && !chunk.get(cx, *top, cz).is_solid() {
                *top -= 1;
            }
        }
    }

    /// All that it's made of in one column.
    #[cfg(test)]
    pub(crate) fn column(&self, at: IVec2) -> &[(i32, Block)] {
        self.blocks.get(&(at.x, at.y)).map_or(&[], |column| column)
    }

    /// All that it's made of.
    pub fn blocks(&self) -> impl Iterator<Item = (IVec3, Block)> {
        self.blocks.iter().flat_map(|(&(x, z), column)| column.iter().map(move |&(y, b)| (IVec3::new(x, y, z), b)))
    }

    /// Where there are blocks like this.
    pub fn find(&self, is: impl Fn(Block) -> bool) -> Vec<IVec3> {
        let mut found: Vec<_> = self.blocks().filter(|c| is(c.1)).map(|c| c.0).collect();
        found.sort_by_key(|p| (p.x, p.y, p.z));
        found
    }
}
