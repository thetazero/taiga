//! The water that moves, near players: how deep it is, how fast it goes, how white and how warm it is. What makes it move isn't
//! known here.

use super::ChunkManager;
use crate::Block;
use crate::places::Places;
use glam::{IVec2, IVec3, Vec2, Vec3};
use serde::{Deserialize, Serialize};

/// From how fast on it's white, and where it's all white, in blocks per second.
const WHITE: (f32, f32) = (1.1, 2.6);
/// How fast water is told apart from water that's faster yet, in blocks per second, and in how many steps.
pub const FASTEST: f32 = 4.0;
pub const STEPS: f32 = 127.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    /// Its water comes and goes.
    Free,
    /// It's a big lake.
    Lake,
    /// It's past what's near, and frozen in place.
    Edge,
}

/// The water in an open space of a column, from a floor up to whatever is over it. There may be none.
#[derive(Clone, Debug)]
pub struct Stream {
    pub column: IVec2,
    pub kind: Kind,
    /// The y of its lowest cell, and of what's over its highest.
    pub floor: i32,
    pub ceiling: i32,
    /// How much isn't frozen, in blocks. If that's more than there's room for, it's under pressure.
    pub water: f32,
    /// How much is, and how high up the water stood when it froze.
    pub frozen: f32,
    pub froze_at: f32,
    /// How much warmer it is than water that's always been there, as in `Water`.
    pub warm: f32,
    /// How many of its cells are seen to have water in them.
    pub cells: i32,
    /// The y of the ice on it.
    pub ice: Option<i32>,
    /// How fast it goes along x and z, how much goes through, and how white it is, 0 to 1. Evened out over time.
    pub velocity: Vec2,
    pub through: f32,
    pub white: f32,
}

impl Stream {
    pub fn room(&self) -> f32 {
        (self.ceiling - self.floor) as f32
    }

    fn has(&self, y: i32) -> bool {
        (self.floor..self.ceiling).contains(&y)
    }

    /// How white it's seen to be: that's also so where it's fast.
    fn seen_white(&self) -> f32 {
        let fast = (self.velocity.length() - WHITE.0) / (WHITE.1 - WHITE.0);
        self.white.max(fast).clamp(0.0, 1.0)
    }
}

/// All of those, by number.
#[derive(Default)]
pub struct Streams {
    pub all: Vec<Stream>,
    /// Those of each column that has any, or that's known to have none.
    pub columns: Places<IVec2, Vec<u32>>,
}

impl Streams {
    pub fn in_column(&self, column: IVec2) -> &[u32] {
        self.columns.get(&column).map_or(&[], |all| all)
    }

    /// The one that a cell is in.
    pub fn at(&self, p: IVec3) -> Option<u32> {
        self.in_column(IVec2::new(p.x, p.z)).iter().copied().find(|&i| self.all[i as usize].has(p.y))
    }

    /// The same, if its water moves.
    fn free_at(&self, p: IVec3) -> Option<&Stream> {
        Some(&self.all[self.at(p)? as usize]).filter(|stream| stream.kind == Kind::Free)
    }
}

/// The water in a cell.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Flowing {
    /// In blocks per second.
    pub velocity: Vec3,
    /// How much goes through, in blocks of water per second.
    pub amount: f32,
}

/// The water in a column, as it's seen.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Surface {
    pub x: i32,
    /// The topmost cell.
    pub y: i32,
    pub z: i32,
    pub velocity: Vec2,
    /// How white it is, 0 to 1.
    pub white: f32,
    /// How warm it is, in °C.
    pub temperature: f32,
}

impl Surface {
    /// As it's told to clients, as exact as it's drawn.
    pub fn row(&self) -> [i32; 7] {
        let speed = |v: f32| (v / FASTEST * STEPS).round().clamp(-STEPS, STEPS) as i32;
        let white = (self.white.clamp(0.0, 1.0) * STEPS).round() as i32;
        [self.x, self.z, self.y, speed(self.velocity.x), speed(self.velocity.y), white, self.temperature.round() as i32]
    }

    pub fn of_row([x, z, y, along_x, along_z, white, temperature]: [i32; 7]) -> Self {
        let velocity = Vec2::new(along_x as f32, along_z as f32) * FASTEST / STEPS;
        Self { x, y, z, velocity, white: white as f32 / STEPS, temperature: temperature as f32 }
    }
}

impl ChunkManager {
    /// What the water in a cell does, if it's near a player and not a big lake.
    pub fn flowing(&self, p: IVec3) -> Option<Flowing> {
        let stream = self.streams.free_at(p).filter(|stream| p.y < stream.floor + stream.cells)?;
        let velocity = Vec3::new(stream.velocity.x, 0.0, stream.velocity.y);
        Some(Flowing { velocity, amount: stream.through })
    }

    /// All the water that moves in some columns. How warm it is takes a while to work out.
    pub fn surfaces_in(&self, is_in: impl Fn(IVec2) -> bool) -> impl Iterator<Item = Surface> {
        let free = self.streams.all.iter().filter(move |s| s.kind == Kind::Free && s.cells > 0 && is_in(s.column));
        free.map(|s| {
            let at = IVec3::new(s.column.x, s.floor + s.cells - 1, s.column.y);
            Surface {
                x: at.x,
                y: at.y,
                z: at.z,
                velocity: s.velocity,
                white: s.seen_white(),
                temperature: if s.ice == Some(at.y) { 0.0 } else { self.water_in(at).top + s.warm },
            }
        })
    }

    /// Whether there's no water in a cell, if it's not ice.
    pub fn is_over_water(&self, p: IVec3) -> bool {
        match self.streams.free_at(p) {
            Some(stream) => p.y >= stream.floor + stream.cells,
            None => self.at(p - IVec3::Y) == Some(Block::Air),
        }
    }

    /// How much warmer the water in a cell is than other water, if it's water that moves.
    pub fn warm_in_stream(&self, p: IVec3) -> Option<f32> {
        self.streams.free_at(p).map(|stream| stream.warm)
    }

    /// How much warmer water is than other water there, because it came from a hot spring.
    pub fn warm_at(&self, p: IVec3) -> f32 {
        self.warm_in_stream(p).unwrap_or_else(|| self.water_in(p).warm)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Land;
    use std::sync::Arc;

    #[test]
    fn what_moves_is_known_by_its_cell_as_far_up_as_there_is_water() {
        let mut chunks = ChunkManager::told(Arc::new(Land::new(1)), 2);
        let column = IVec2::new(3, 5);
        let stream = |kind: Kind, floor: i32| Stream {
            column,
            kind,
            floor,
            ceiling: floor + 5,
            water: 1.5,
            frozen: 0.0,
            froze_at: 0.0,
            warm: 7.0,
            cells: 2,
            ice: None,
            velocity: Vec2::X * 3.0,
            through: 4.0,
            white: 0.0,
        };
        chunks.streams.all = vec![stream(Kind::Free, 60), stream(Kind::Lake, 70)];
        chunks.streams.columns.insert(column, vec![0, 1]);
        let at = |y: i32| IVec3::new(3, y, 5);
        assert_eq!(chunks.flowing(at(61)), Some(Flowing { velocity: Vec3::X * 3.0, amount: 4.0 }));
        assert!(!chunks.is_over_water(at(61)) && chunks.is_over_water(at(62)));
        assert_eq!([62, 65, 70].map(|y| chunks.flowing(at(y))), [None; 3], "over it, in rock, and in a lake");
        assert_eq!([60, 70].map(|y| chunks.warm_at(at(y))), [7.0, 0.0]);
        let seen: Vec<_> = chunks.surfaces_in(|_| true).collect();
        assert_eq!(seen.iter().map(|s| (s.y, s.white)).collect::<Vec<_>>(), [(61, 1.0)], "it's white as it's fast");
        assert_eq!(chunks.surfaces_in(|c| c != column).count(), 0);
    }
}
