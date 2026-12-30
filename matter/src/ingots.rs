//! Ingots that lie in a stack, which grows by one for each that's put on it.

use crate::shape::Part;
use crate::{Block, Metal};
use glam::{Vec2, Vec3};

/// The most in a stack.
pub const MOST_INGOTS: u8 = ROWS[0] + ROWS[1] + ROWS[2];

/// How many lie beside each other, from the bottom up.
const ROWS: [u8; 3] = [5, 4, 3];
/// How high each is.
const HIGH: f32 = 0.171;

/// What can be stacked, in the order that the blocks are in: all metals that there's a way to make ingots of.
const STACKED: [Metal; 3] = [Metal::Copper, Metal::Iron, Metal::Steel];

impl Block {
    /// Of what metal a stack of ingots is, and how many there are.
    pub fn ingots(self) -> Option<(Metal, u8)> {
        let i = self.nth(Block::CopperIngots1, Block::SteelIngots12)?;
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

/// So many ingots. Each is its foot, and then its top, which is narrower, as they're cast that way.
pub(crate) fn stack(count: u8) -> Vec<Part> {
    // Half of how wide and how long one is, how much narrower its top is on each side, how high its foot is, and how far
    // apart they lie.
    const HALF: Vec2 = Vec2::new(0.085, 0.36);
    const SLOPES: f32 = 0.03;
    const FOOT: f32 = 0.103;
    const APART: f32 = 0.193;
    let ingot = |row: usize, i: u8| {
        let middle = Vec2::new(0.5 + (f32::from(i) - f32::from(ROWS[row] - 1) / 2.0) * APART, 0.5);
        let low = row as f32 * HIGH;
        [(HALF, 0.0, FOOT), (HALF - SLOPES, FOOT, HIGH)].map(|(half, from, to)| {
            let (min, max) = (middle - half, middle + half);
            Part::new(Vec3::new(min.x, low + from, min.y), Vec3::new(max.x, low + to, max.y))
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
    use glam::IVec3;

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
    fn each_ingot_lies_on_others_within_the_cell() {
        let all = stack(MOST_INGOTS);
        assert_eq!(all.len(), 2 * usize::from(MOST_INGOTS));
        for part in &all {
            assert!(part.min.min_element() >= 0.0 && part.max.max_element() <= 1.0, "{part:?}");
            let is_under = |p: &Part| p.max.y == part.min.y && p.min.x < part.max.x && p.max.x > part.min.x;
            assert!(part.min.y == 0.0 || all.iter().any(is_under), "{part:?}");
        }
    }
}
