//! How to come by what's found in nature, in words, for the recipe book.

use crate::meat::{Cure, Meat, Piece};
use crate::{Berry, Block, EggOf, Item, Metal};

impl Item {
    /// How it's found, if it is. Some of it can be made too.
    pub fn found(self) -> Option<&'static str> {
        Some(match self {
            Item::Block(block) => return block.found(),
            Item::Nugget(Metal::Copper) => "On dry ground. There are more where the rock below has more copper in it.",
            Item::Nugget(Metal::Iron) => "On dry ground in the far north.",
            Item::Coal => "In flat seams through the rock, and under bogs. There's more in the south. A pick helps.",
            Item::Salt => "Dig rock salt, which sticks out of low, dry ground in small outcrops. A pick helps.",
            Item::Rock => "As pebbles on the ground, mostly on gravel.",
            Item::Stick => "In the leaves of trees, and in stumps.",
            Item::Fiber => "Cut tall grass, shrubs or sedge.",
            Item::Reeds => "By the water of lakes and rivers.",
            Item::BirchBark => "Right-click the trunk of a birch with nothing in hand.",
            Item::Mushroom => "On the ground in woods, and in some caves.",
            Item::Berries(Berry::Blueberry) => "On bushes in woods with moss on the ground.",
            Item::Berries(Berry::Lingonberry) => "On bushes where lichen covers the ground.",
            Item::Berries(Berry::Raspberry) => "On bushes among grass.",
            Item::Grain => "Some of the tall grass that has gone to seed is barley. Sow it on tilled soil to get more.",
            Item::Turnip => {
                "Sow turnip seeds on tilled soil. Wild turnips, which grow in patches among grass, give seeds."
            }
            Item::Cabbage => {
                "Sow cabbage seeds on tilled soil. Wild cabbages, which grow in patches among grass, give seeds."
            }
            Item::Flax => "Sow flax seeds on tilled soil. Wild flax, which grows in patches among grass, gives seeds.",
            Item::Hide => "From hares, wolves, sheep, deer and moose.",
            Item::Fur => "From bears and beavers.",
            Item::Fat => {
                "From bears, moose, deer and sheep that are well fed, and from beavers, wolves, geese and salmon."
            }
            Item::Feather => "From birds. Geese have the most.",
            Item::Wax => {
                "In the nests of wild bees, on the trunks of big trees near flowers, and in beehives, along with honey."
            }
            Item::Meat(meat, Cure::Raw) => match meat {
                Meat::Game(Piece::Tiny) => "From the smallest animals, like bats.",
                Meat::Game(Piece::Small) => "From small animals, like songbirds and chipmunks.",
                Meat::Game(Piece::Medium) => "From animals like hares, squirrels and geese.",
                Meat::Game(Piece::Large) => "From big animals, like deer, moose, sheep and bears.",
                Meat::Fish(Piece::Tiny | Piece::Small) => "From fish that are still young.",
                Meat::Fish(Piece::Medium) => "From fish like perch and salmon.",
                Meat::Fish(Piece::Large) => "From big pike.",
            },
            Item::Egg(of) => match of {
                EggOf::Songbird | EggOf::Jay => "In nests on the branches of trees.",
                EggOf::Grouse => "In nests on the ground.",
                EggOf::Goose => "In nests on shores.",
                EggOf::Owl | EggOf::Eagle => "In nests at the tops of trees.",
                EggOf::Dragon => "In the nests of ice dragons, high up in the far north.",
            },
            _ => return None,
        })
    }
}

impl Block {
    fn found(self) -> Option<&'static str> {
        use Block::*;
        Some(match self {
            SpruceLog | ThinSpruceLog => "Fell a spruce with an axe. They like deep soil. Those in bogs are thin.",
            PineLog | ThinPineLog => "Fell a pine with an axe. They like dry ground. Young ones are thin.",
            LarchLog | ThinLarchLog => "Fell a larch with an axe. They like damp ground. Young ones are thin.",
            BirchLog => "Birches are thin, and only give thin logs.",
            ThinBirchLog => "Fell a birch with an axe. They like rich soil and light.",
            DeadLog => "Fell a dead tree with an axe. They have no leaves.",
            Clay => "On the banks and beds of lakes and rivers, and under the peat of bogs.",
            Gravel => "On the banks and beds of lakes and rivers, and under cliffs.",
            Stone | Granite | Slate | Limestone => "Under the soil everywhere, and bare on mountains. Take a pick.",
            CopperOre => "In veins through the rock. Nuggets on the ground are a sign that there's some. Take a pick.",
            IronOre => "In veins through the rock of the far north, and in the middle of craters. Take a pick.",
            Snow1 => "On the ground in winter.",
            DragonTooth => "From ice dragons.",
            _ => return None,
        })
    }
}
