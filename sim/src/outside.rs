//! How much of what's outside, like the wind, is heard at a place.

use crate::heat::lets_air_by;
use crate::world::Lookup;
use crate::{Block, World};
use glam::IVec3;

/// As far as this from the open sky, all of it is heard, and from `SILENT` on none, in blocks of air.
const LOUD: usize = 12;
const SILENT: usize = 36;
/// How many blocks of air one of rock or of a wall is like.
const SOLID: usize = 4;
const REACH: i32 = SILENT as i32;
const WIDTH: i32 = 2 * REACH + 1;
const SIDES: [IVec3; 6] = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z];

/// How much of it is heard this far in, 0 to 1.
fn heard(far: usize) -> f32 {
    let kept = SILENT.saturating_sub(far) as f32 / (SILENT - LOUD) as f32;
    kept.min(1.0).powi(2)
}

/// How far it's to get into a block. Trees are no shelter from sound.
fn passes(block: Block) -> usize {
    if lets_air_by(block) || block.is_leaves() || block.is_log() || block.is_water() { 1 } else { SOLID }
}

impl World {
    /// How much of what's outside is heard in a cell, 0 to 1: less the farther it is from the open sky, whether through
    /// caves or rock.
    pub fn outside_heard(&self, ears: IVec3) -> f32 {
        heard(self.from_sky(ears))
    }

    /// How far it is to the nearest cell that rain falls into, up to `SILENT`.
    fn from_sky(&self, ears: IVec3) -> usize {
        let blocks = Lookup::new(self);
        let corner = ears - REACH;
        let mut seen = vec![false; (WIDTH * WIDTH * WIDTH) as usize];
        // The highest that rain lands on in each column, once it's known.
        let mut roofs = vec![None; (WIDTH * WIDTH) as usize];
        // Cells by how far they are.
        let mut next = vec![Vec::new(); SILENT];
        next[0].push(ears);
        for far in 0..SILENT {
            for p in std::mem::take(&mut next[far]) {
                let at = p - corner;
                let column = (at.x * WIDTH + at.z) as usize;
                if std::mem::replace(&mut seen[column * WIDTH as usize + at.y as usize], true) {
                    continue;
                }
                let roof = *roofs[column].get_or_insert_with(|| self.rained_on(p.x, p.z));
                if roof.is_some_and(|roof| roof <= p.y) {
                    return far;
                }
                for side in SIDES.map(|side| p + side) {
                    // What isn't loaded leads nowhere.
                    let Some(block) = blocks.at(side) else { continue };
                    if let Some(cells) = next.get_mut(far + passes(block)) {
                        cells.push(side);
                    }
                }
            }
        }
        SILENT
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made;

    #[test]
    fn it_fades_farther_in() {
        assert_eq!([0, LOUD, SILENT].map(heard), [1.0, 1.0, 0.0]);
        assert!((LOUD..SILENT).all(|far| heard(far + 1) < heard(far)));
    }

    #[test]
    fn rock_keeps_out_more_than_air_and_trees() {
        assert_eq!([Block::Air, Block::SpruceLeaves, Block::SpruceLog].map(passes), [1; 3]);
        assert_eq!([Block::Stone, Block::Planks].map(passes), [SOLID; 2]);
    }

    #[test]
    fn it_is_quieter_in_a_cave() {
        let mut world = made::world(1, 4);
        let cave = made::cave();
        world.prepare(cave.mouth.x - 12, cave.mouth.z);
        assert_eq!(world.outside_heard(cave.mouth + IVec3::X * 4), 1.0);
        let [front, back] = [cave.mouth - IVec3::X * 14, cave.back].map(|p| world.outside_heard(p));
        assert!(back < front && back < 0.4, "{front} {back}");
        // All the more once it's walled off.
        for (y, z) in (0..4).flat_map(|y| (-2..=2).map(move |z| (y, z))) {
            (4..12).for_each(|x| world.set(cave.mouth + IVec3::new(-x, y, z), Block::Stone));
        }
        assert!(world.outside_heard(cave.back) < back);
    }
}
