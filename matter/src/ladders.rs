//! Ladders, what they hang on, and what's climbed without any.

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

    /// Where the wall is that it hangs on, if it does: a ladder, a sign or antlers.
    pub fn hung(self) -> Option<IVec3> {
        self.ladder().or_else(|| self.antlers()).or_else(|| self.sign()?.on)
    }

    /// Whether ladders, signs and antlers can be on it. Loose snow gives way.
    pub fn holds_ladder(self) -> bool {
        self.is_wall() && self != Block::Snow
    }

    /// Whether climbing picks hold in it: rock, bricks, ice, and the firm earth and packed snow that faces end in at the top. They
    /// don't in what's loose or soft, like sand and mud, nor in anything of wood.
    pub fn holds_picks(self) -> bool {
        let is_soft = matches!(self, Block::Gravel | Block::Mud | Block::Peat | Block::BogMoss);
        let is_firm = self.is_ground() && !is_soft && self.earth() != Some(Block::Sand);
        self.is_wall() && (is_firm || self.is_bricks() || self.is_any_ice() || self == Block::PackedSnow)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wood::Wood;

    #[test]
    fn picks_hold_in_what_is_hard() {
        let hard = [
            Block::Granite,
            Block::CopperOre,
            Block::Ice,
            Block::IceBlock,
            Block::StoneBricks,
            Block::Dirt,
            Block::PackedSnow,
        ];
        assert!(hard.into_iter().all(Block::holds_picks));
        let others = [
            Block::Air,
            Block::Gravel,
            Block::Sand,
            Block::SandyLichen,
            Block::Mud,
            Block::Peat,
            Block::Snow,
            Block::Planks,
            Block::SpruceLog,
            Block::Glass,
            Block::Water,
        ];
        assert!(!others.into_iter().any(Block::holds_picks));
    }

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
