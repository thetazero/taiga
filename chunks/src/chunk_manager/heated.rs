//! How warm the blocks and the air are that something heats, and with that, how warm any place is. What heats them isn't known
//! here.

use super::ChunkManager;
use super::rooms::{Room, Rooms};
use crate::ChunkPos;
use crate::chunk::SIZE;
use crate::hash::HashMap;
use crate::torus::settle_chunk;
use glam::IVec3;
use taiga_matter::passing::lets_air_by;

/// Nothing gets colder than this.
pub const ABSOLUTE_ZERO: f32 = -273.15;

/// A temperature as it's stored: in steps of 1/512 of a degree, from -64 degrees. What's colder is less than 0, as an `i32`.
pub fn pack(temperature: f32) -> u32 {
    // Quicker than `round`, for what's over 0.
    const OVER: f32 = 256.0;
    (((temperature.max(ABSOLUTE_ZERO) + 64.0 + OVER) * 512.0 + 0.5) as i32 - OVER as i32 * 512) as u32
}

pub fn unpack(stored: u32) -> f32 {
    stored as i32 as f32 / 512.0 - 64.0
}

pub const CELLS: usize = (SIZE * SIZE * SIZE) as usize;

pub fn section_of(p: IVec3) -> IVec3 {
    settled(p.div_euclid(IVec3::splat(SIZE)))
}

pub fn settled(section: IVec3) -> IVec3 {
    let pos = settle_chunk(ChunkPos::new(section.x, section.z));
    IVec3::new(pos.x, section.y, pos.z)
}

pub fn index(p: IVec3) -> usize {
    let p = p.rem_euclid(IVec3::splat(SIZE));
    ((p.x * SIZE + p.z) * SIZE + p.y) as usize
}

/// All cells of a cube from `from` up to `to`, without it.
pub fn cells(from: i32, to: i32) -> impl Iterator<Item = IVec3> {
    let along = move || from..to;
    along().flat_map(move |x| along().flat_map(move |z| along().map(move |y| IVec3::new(x, y, z))))
}

/// How warm all blocks are around rooms and fires, in cubes of `SIZE`, by where those are in the middle of the world, counted in
/// sections. Where there's air, it's what that was a moment ago.
#[derive(Default, Clone)]
pub struct Temperatures(pub HashMap<IVec3, Vec<u32>>);

impl Temperatures {
    pub fn at(&self, p: IVec3) -> Option<f32> {
        self.0.get(&section_of(p)).map(|temperatures| unpack(temperatures[index(p)]))
    }
}

/// How warm it is where something heats it.
#[derive(Default, Clone)]
pub struct Heated {
    /// Those with players, or anything else that gives off heat, in them, those still warm from that, and those behind their
    /// walls.
    pub rooms: Rooms,
    pub blocks: Temperatures,
}

impl Heated {
    /// The room around a cell, if it's one that's simulated.
    pub fn room_at(&self, p: IVec3) -> Option<&Room> {
        self.rooms.iter().find(|r| r.cells.contains(&p))
    }

    /// How warm that is.
    pub fn room_temperature(&self, p: IVec3) -> Option<f32> {
        self.room_at(p).map(|r| r.temperature)
    }

    /// How warm a place is, by how warm it is outdoors there.
    pub fn temperature_by(&self, chunks: &ChunkManager, outdoors: impl Fn() -> f32, p: IVec3) -> f32 {
        let known = match chunks.at(p) {
            Some(block) if block.is_water() || chunks.is_soaked_with(p, block) => None,
            Some(block) if !lets_air_by(block) => self.blocks.at(p),
            _ => self.room_temperature(p),
        };
        known.unwrap_or_else(|| chunks.unheated_by(outdoors, p))
    }

    /// The way that smoke from a fire goes in the room around it, and in those that open doors join to that: see
    /// `Room::smoke_way`.
    pub fn smoke_way(&self, fire: IVec3) -> Option<(Vec<IVec3>, bool)> {
        Some(Room::joined_at(&self.rooms, fire)?.smoke_way(fire))
    }

    /// How thick the smoke in a cell is, 0 to 1.
    pub fn smoke_at(&self, p: IVec3) -> f32 {
        let room = self.room_at(p).filter(|r| r.smoky.contains(&p));
        room.map_or(0.0, |r| r.thickness()[&p.y])
    }
}

impl ChunkManager {
    /// How warm a place is, by how warm it is outdoors there.
    pub fn temperature_by(&self, outdoors: impl Fn() -> f32, p: IVec3) -> f32 {
        self.heated.temperature_by(self, outdoors, p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Block, Land};
    use std::sync::Arc;

    #[test]
    fn a_place_is_as_warm_as_its_room_or_its_block_and_else_as_outdoors() {
        let mut chunks = ChunkManager::told(Arc::new(Land::new(1)), 2);
        chunks.load(ChunkPos::new(0, 0), Arc::default());
        let (air, wall) = (IVec3::new(3, 70, 5), IVec3::new(4, 70, 5));
        chunks.set(wall, Block::Planks);
        let warmth = |chunks: &ChunkManager| [air, wall].map(|p| chunks.temperature_by(|| -20.0, p));
        assert_eq!(warmth(&chunks), [-20.0; 2]);
        let room = Room { cells: [air].into_iter().collect(), temperature: 15.0, ..Room::default() };
        chunks.heated.rooms = Rooms(Arc::new(vec![room]));
        chunks.heated.blocks.0.insert(section_of(wall), vec![pack(4.0); CELLS]);
        assert_eq!(warmth(&chunks), [15.0, 4.0]);
        assert_eq!(chunks.temperature_by(|| -20.0, air + IVec3::Y), -20.0, "it's not in the room");
    }

    #[test]
    fn temperatures_are_stored_as_they_are() {
        for temperature in [-273.0, -100.25, -64.0, -63.5, 0.0, 21.75, 2500.0] {
            assert_eq!(unpack(pack(temperature)), temperature);
        }
        // As in saves.
        assert_eq!((pack(-64.0), pack(0.0)), (0, 64 * 512));
    }
}
