//! Ingots that lie in a stack, which grows by one for each that's put on it.

use crate::shape::Part;
use crate::{Block, Metal};
use glam::{IVec2, IVec3};

/// The most in a stack.
pub const MOST_INGOTS: u8 = ROWS[0] + ROWS[1] + ROWS[2] + ROWS[3];

/// How many lie beside each other, from the bottom up.
const ROWS: [u8; 4] = [4, 3, 2, 1];

/// What can be stacked, in the order that the blocks are in: all metals that there's a way to make ingots of.
const STACKED: [Metal; 3] = [Metal::Copper, Metal::Iron, Metal::Steel];

impl Block {
    /// Of what metal a stack of ingots is, and how many there are.
    pub fn ingots(self) -> Option<(Metal, u8)> {
        let i = self.nth(Block::CopperIngots1, Block::SteelIngots10)?;
        Some((STACKED[usize::from(i / MOST_INGOTS)], i % MOST_INGOTS + 1))
    }

    /// A stack of so many ingots, if there can be one.
    pub fn of_ingots(metal: Metal, count: u8) -> Option<Self> {
        let i = STACKED.iter().position(|&m| m == metal)? as u8;
        (1..=MOST_INGOTS).contains(&count).then(|| Block::CopperIngots1.plus(i * MOST_INGOTS + count - 1))
    }

    /// The same stack with another ingot on it, if there's room.
    pub fn with_another_ingot(self) -> Option<Self> {
        let (metal, count) = self.ingots()?;
        Self::of_ingots(metal, count + 1)
    }
}

/// How high a stack of so many is.
pub(crate) fn height(count: u8) -> f32 {
    stack(count).iter().map(|part| part.max.y).fold(0.0, f32::max)
}

/// So many ingots. Each is its foot, and then its top, which is shorter, as they're cast that way. All of it is on the grid that
/// blocks are drawn on, with 16 to a side, and each lies across two of those under it.
pub(crate) fn stack(count: u8) -> Vec<Part> {
    // How wide and long one is, how far apart they lie, how much shorter its top is at each end, and how high its foot and all
    // of it are.
    const SIZE: IVec2 = IVec2::new(3, 12);
    const APART: i32 = 4;
    const SLOPES: IVec2 = IVec2::new(0, 1);
    const FOOT: i32 = 1;
    const HIGH: i32 = 3;
    let ingot = |row: usize, i: u8| {
        let min = IVec2::new(row as i32 * APART / 2 + i32::from(i) * APART, (16 - SIZE.y) / 2);
        let low = row as i32 * HIGH;
        [(IVec2::ZERO, 0, FOOT), (SLOPES, FOOT, HIGH)].map(|(inset, from, to)| {
            let (min, max) = (min + inset, min + SIZE - inset);
            let at = |p: IVec2, y: i32| IVec3::new(p.x, low + y, p.y).as_vec3() / 16.0;
            Part::new(at(min, from), at(max, to))
        })
    };
    let all = (0..ROWS.len()).flat_map(|row| (0..ROWS[row]).map(move |i| (row, i)));
    all.take(count.into()).flat_map(|(row, i)| ingot(row, i)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Item;
    use crate::digging::drops;

    #[test]
    fn a_stack_grows_by_one_until_it_is_full_and_gives_all_of_them_back() {
        for metal in STACKED {
            let mut stack = Item::Ingot(metal).places().unwrap();
            for count in 1..=MOST_INGOTS {
                assert_eq!(stack.ingots(), Some((metal, count)));
                assert_eq!(drops(stack, IVec3::ZERO, 0), [(Item::Ingot(metal), count.into())]);
                assert_eq!((stack.placed_from(), stack.counted_as()), (Item::Ingot(metal), Item::Ingot(metal)));
                let name = stack.name();
                assert!(name.contains(&format!(" {count} ")) && name.contains(metal.ingot_name()), "{name}");
                match stack.with_another_ingot() {
                    Some(more) => stack = more,
                    None => assert_eq!(count, MOST_INGOTS),
                }
            }
        }
        assert_eq!(Block::Stone.ingots(), None);
    }

    #[test]
    fn each_ingot_lies_on_others_within_the_cell_and_on_its_grid() {
        let all = stack(MOST_INGOTS);
        assert_eq!(all.len(), 2 * usize::from(MOST_INGOTS));
        for part in &all {
            assert!(part.min.min_element() >= 0.0 && part.max.max_element() <= 1.0, "{part:?}");
            assert!([part.min, part.max].iter().all(|p| (*p * 16.0).fract() == glam::Vec3::ZERO), "{part:?}");
            let is_under = |p: &Part| p.max.y == part.min.y && p.min.x < part.max.x && p.max.x > part.min.x;
            assert!(part.min.y == 0.0 || all.iter().any(is_under), "{part:?}");
        }
    }
}
