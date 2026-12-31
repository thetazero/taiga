//! What the ground is made of, and what can be dug and rooted in.

use crate::Block;

impl Block {
    /// Any of the rocks that the ground is made of. What's true of stone is true of all.
    pub fn is_stone(self) -> bool {
        matches!(
            self,
            Block::Stone
                | Block::Granite
                | Block::Slate
                | Block::Limestone
                | Block::Basalt
                | Block::Scoria
                | Block::Obsidian
        )
    }

    /// How much water soil holds, and how much food is in it. Anything else is rock, or nothing.
    pub fn feeds(self) -> Option<(f32, f32)> {
        Some(match self.earth() {
            Some(Block::Sand) => (0.2, 0.2),
            Some(Block::DarkEarth) => (0.6, 1.0),
            Some(_) => (0.5, 0.5),
            None => match self {
                Block::Clay => (0.9, 0.4),
                Block::Mud => (0.8, 0.5),
                Block::Peat | Block::BogMoss => (1.0, 0.1),
                Block::Gravel | Block::BlackSand => (0.2, 0.1),
                _ => return None,
            },
        })
    }

    /// Whether it's ground that burrows are dug in. Fields aren't.
    pub fn is_diggable(self) -> bool {
        use Block::*;
        (self.earth().is_some() && !self.is_tilled())
            || matches!(self, BogMoss | Peat | Mud | Clay | Gravel | BlackSand)
    }

    /// Whether it's only snow, and nobody packed it.
    pub fn is_loose_snow(self) -> bool {
        self.is_snow() && self.snow().is_some_and(|(_, packed)| !packed)
    }
}
