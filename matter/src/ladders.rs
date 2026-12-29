//! Ladders, and what they hang on.

use crate::Block;
use glam::IVec3;

impl Block {
    /// Where the wall is that a ladder is on.
    pub fn ladder(self) -> Option<IVec3> {
        self.in_spruce().way_from(Block::Ladder)
    }

    pub fn is_ladder(self) -> bool {
        self.ladder().is_some()
    }

    /// Where the wall is that it hangs on, if it does: a ladder, a sign or antlers.
    pub fn hung(self) -> Option<IVec3> {
        self.ladder().or_else(|| self.antlers()).or_else(|| self.sign()?.on)
    }

    /// Whether ladders, signs and antlers can be on it. Loose snow gives way.
    pub fn holds_ladder(self) -> bool {
        self.is_wall() && self != Block::Snow
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::WAYS;
    use crate::wood::Wood;

    #[test]
    fn ladders_know_their_wall() {
        for way in WAYS {
            for ladder in [Block::Ladder, Block::BirchLadder] {
                assert_eq!(ladder.put_to(way).ladder(), Some(way));
                assert_eq!(ladder.put_to(way).as_carried(), ladder);
            }
        }
        assert_eq!(Block::ALL.iter().filter(|b| b.is_ladder()).count(), Wood::ALL.len() * WAYS.len());
    }
}
