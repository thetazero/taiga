#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[repr(u8)]
pub enum Block {
    #[default]
    Air,
    Water,
    Stone,
    Gravel,
    Dirt,
    Grass,
    /// Forest floor: dirt under fallen needles.
    Needles,
    Moss,
    Mud,
    Clay,
    Snow,
    SpruceLog,
    SpruceLeaves,
    BirchLog,
    BirchLeaves,
}

impl Block {
    /// Whether the player collides with it.
    pub fn is_solid(self) -> bool {
        !matches!(self, Block::Air | Block::Water)
    }

    pub fn is_leaves(self) -> bool {
        matches!(self, Block::SpruceLeaves | Block::BirchLeaves)
    }

    /// Whether it completely hides what's behind it.
    pub fn is_opaque(self) -> bool {
        self.is_solid() && !self.is_leaves()
    }
}
