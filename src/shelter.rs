//! Where around the eye the air is indoors, for snow and rain not to be seen in it.

use glam::IVec3;
use taiga_sim::heat::lets_air_by;
use taiga_sim::torus::off;
use taiga_sim::{Block, Sim};

/// How many blocks around the eye it's known for, along each axis. The shader knows this too.
const SIZE: i32 = 32;
const SIDES: [IVec3; 6] = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z];

pub struct Shelter {
    /// Where `cells` starts.
    pub corner: IVec3,
    /// What's indoors is from here up to here, from the corner. If nothing is, they're the same.
    pub from: IVec3,
    pub to: IVec3,
    /// A bit for each cell along x, then z, then y.
    pub cells: [[u32; 4]; (SIZE * SIZE / 4) as usize],
}

impl Shelter {
    pub fn around(sim: &Sim, eye: IVec3) -> Self {
        let mut shelter = Self::empty(eye);
        for room in sim.heat.rooms() {
            for &p in &room.cells {
                if !shelter.add(p) {
                    continue;
                }
                // And walls and furniture, so that there's no storm in what's behind a table, as seen from over it.
                for next in SIDES.map(|side| p + side) {
                    if !room.cells.contains(&next) && !lets_air_by(sim.world.at(next).unwrap_or(Block::Air)) {
                        shelter.add(next);
                    }
                }
            }
        }
        shelter
    }

    fn empty(eye: IVec3) -> Self {
        let cells = [[0; 4]; (SIZE * SIZE / 4) as usize];
        Self { corner: eye - SIZE / 2, from: IVec3::ZERO, to: IVec3::ZERO, cells }
    }

    /// Returns whether it's near enough.
    fn add(&mut self, p: IVec3) -> bool {
        // Whichever way around it's known from.
        let p = off(p, self.corner);
        if p.min_element() < 0 || p.max_element() >= SIZE {
            return false;
        }
        let is_first = self.from == self.to;
        self.from = if is_first { p } else { self.from.min(p) };
        self.to = if is_first { p + 1 } else { self.to.max(p + 1) };
        let word = (p.y * SIZE + p.z) as usize;
        self.cells[word / 4][word % 4] |= 1 << p.x;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_near_is_kept() {
        let eye = IVec3::new(-100, 70, 5);
        let mut shelter = Shelter::empty(eye);
        assert!(!shelter.add(eye + IVec3::X * SIZE / 2));
        assert_eq!(shelter.from, shelter.to);
        assert!(shelter.add(eye));
        assert!(shelter.add(eye - SIZE / 2));
        assert_eq!((shelter.from, shelter.to), (IVec3::ZERO, IVec3::splat(SIZE / 2 + 1)));
        let word = (16 * SIZE + 16) as usize;
        assert_eq!(shelter.cells[word / 4][word % 4], 1 << 16);
        assert_eq!(shelter.cells[0][0], 1);
        assert_eq!(shelter.cells.iter().flatten().map(|w| w.count_ones()).sum::<u32>(), 2);
    }
}
