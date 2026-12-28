//! Beds of tame animals: small ones, and large ones, two blocks long. A large one is known by its first half: the one whose
//! other half is to the east or the south.

use crate::Block;
use crate::block::WAYS;
use glam::IVec3;

impl Block {
    /// Where the other half of a large bed for animals is from this one.
    pub fn large_bed(self) -> Option<IVec3> {
        self.nth(Block::LargeBed, Block::LargeBedWest).map(|i| WAYS[usize::from(i)])
    }

    /// Half of one, whose other half is that way.
    pub fn of_large_bed(to_other: IVec3) -> Self {
        let i = WAYS.iter().position(|&w| w == to_other).expect("it's one of the four ways");
        Block::LargeBed.plus(i as u8)
    }

    /// Whatever is in it.
    pub fn is_small_bed(self) -> bool {
        self.nth(Block::SmallBed, Block::SmallBed4).is_some()
    }

    pub fn is_animal_bed(self) -> bool {
        self.is_small_bed() || self.large_bed().is_some()
    }

    /// Where the other half is of what's half a bed, of players or of animals.
    pub fn to_other_half(self) -> Option<IVec3> {
        self.bed().map(|bed| bed.to_other).or(self.large_bed())
    }

    /// Whether a bed for animals is known by where this is.
    pub fn is_first_half(self) -> bool {
        self.is_small_bed() || self.large_bed().is_some_and(|to| to.element_sum() > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_large_bed_is_known_by_one_of_its_halves() {
        for to in WAYS {
            assert_eq!(Block::of_large_bed(to).large_bed(), Some(to));
            assert_eq!(Block::of_large_bed(to).as_carried(), Block::LargeBed);
            assert_ne!(Block::of_large_bed(to).is_first_half(), Block::of_large_bed(-to).is_first_half());
        }
    }
}
