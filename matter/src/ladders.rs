//! Ladders, and what they hang on.

use crate::Block;
use crate::block::WAYS;
use glam::IVec3;

impl Block {
    /// Where the wall is that a ladder is on.
    pub fn ladder(self) -> Option<IVec3> {
        WAYS.get((self.in_spruce() as usize).checked_sub(Block::Ladder as usize)?).copied()
    }

    pub fn is_ladder(self) -> bool {
        self.ladder().is_some()
    }

    /// The same ladder, on a wall that's that way from it.
    pub fn hung_on(self, on: IVec3) -> Self {
        let i = WAYS.iter().position(|&way| way == on).expect("it's one of the four ways");
        self.in_its_wood(|_| Block::Ladder.plus(i as u8))
    }

    /// Where the wall is that it hangs on, if it does: a ladder, a sign or a trophy.
    pub fn hung(self) -> Option<IVec3> {
        let tooth = || self.tooth().filter(|on| on.y == 0);
        self.ladder().or_else(|| self.antlers()).or_else(tooth).or_else(|| self.sign()?.on)
    }

    /// Whether ladders, signs and trophies can be on it. Loose snow gives way.
    pub fn holds_ladder(self) -> bool {
        self.is_wall() && self != Block::Snow
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wood::Wood;

    #[test]
    fn ladders_know_their_wall() {
        for way in WAYS {
            for ladder in [Block::Ladder, Block::BirchLadder] {
                assert_eq!(ladder.hung_on(way).ladder(), Some(way));
                assert_eq!(ladder.hung_on(way).as_carried(), ladder);
            }
        }
        assert_eq!(Block::ALL.iter().filter(|b| b.is_ladder()).count(), Wood::ALL.len() * WAYS.len());
    }
}
