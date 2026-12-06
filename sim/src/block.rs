/// Defines `Block`, with a name for each: what the player and save files call it.
macro_rules! blocks {
    ($($(#[$doc:meta])* $block:ident = $name:literal,)*) => {
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
        #[repr(u8)]
        pub enum Block {
            #[default]
            Air,
            $($(#[$doc])* $block,)*
        }

        impl Block {
            pub const ALL: &[Block] = &[Block::Air, $(Block::$block,)*];

            pub fn name(self) -> &'static str {
                match self {
                    Block::Air => "air",
                    $(Block::$block => $name,)*
                }
            }
        }
    };
}

blocks! {
    Water = "water",
    Stone = "stone",
    Gravel = "gravel",
    Dirt = "dirt",
    Grass = "grass",
    /// Forest floor: dirt under fallen needles.
    Needles = "needles",
    Moss = "moss",
    Mud = "mud",
    Clay = "clay",
    Snow = "snow",
    SpruceLog = "spruce log",
    SpruceLeaves = "spruce leaves",
    BirchLog = "birch log",
    BirchLeaves = "birch leaves",
    Planks = "planks",
    Door = "door",
    OpenDoor = "open door",
    Campfire = "campfire",
    /// How long it still burns is in `Sim::fires`.
    LitCampfire = "lit campfire",
    BerryBush = "berry bush",
    BareBush = "bare bush",
    Mushroom = "mushroom",
    /// Loose stones lying on the ground.
    Pebbles = "pebbles",
}

impl Block {
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|b| b.name() == name)
    }

    /// Whether the player collides with it.
    pub fn is_solid(self) -> bool {
        !(matches!(self, Block::Air | Block::Water | Block::OpenDoor) || self.is_campfire() || self.is_plant())
    }

    pub fn is_leaves(self) -> bool {
        matches!(self, Block::SpruceLeaves | Block::BirchLeaves)
    }

    pub fn is_log(self) -> bool {
        matches!(self, Block::SpruceLog | Block::BirchLog)
    }

    pub fn is_door(self) -> bool {
        matches!(self, Block::Door | Block::OpenDoor)
    }

    pub fn is_campfire(self) -> bool {
        matches!(self, Block::Campfire | Block::LitCampfire)
    }

    /// Small things that lie or grow on the ground.
    pub fn is_plant(self) -> bool {
        matches!(self, Block::BerryBush | Block::BareBush | Block::Mushroom | Block::Pebbles)
    }

    /// Whether it completely hides what's behind it.
    pub fn is_opaque(self) -> bool {
        self.is_solid() && !self.is_leaves()
    }
}
