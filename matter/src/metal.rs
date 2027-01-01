//! The metals, each better than the one before, and the tools and armor made of them.

use crate::{Block, Item};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Tool {
    Axe,
    Pick,
    Shovel,
    Hoe,
    Spear,
    /// To cut up carcasses with. It's a bad weapon, and one in each hand is a slightly less bad one.
    Knife,
    /// There's none of stone.
    Sword,
    /// One in each hand holds on to rock faces: see `climbing`. There's none of stone.
    ClimbingPick,
    /// To mow with: see `mowing`. There's none of stone.
    Scythe,
}

impl Tool {
    pub const ALL: [Self; 9] = [
        Tool::Axe,
        Tool::Pick,
        Tool::Shovel,
        Tool::Hoe,
        Tool::Spear,
        Tool::Knife,
        Tool::Sword,
        Tool::ClimbingPick,
        Tool::Scythe,
    ];

    /// The one of stone.
    pub fn of_stone(self) -> Option<Item> {
        Some(match self {
            Tool::Axe => Item::Hatchet,
            Tool::Pick => Item::Pick,
            Tool::Shovel => Item::Shovel,
            Tool::Hoe => Item::Hoe,
            Tool::Spear => Item::Spear,
            Tool::Knife => Item::Knife,
            Tool::Sword | Tool::ClimbingPick | Tool::Scythe => return None,
        })
    }

    /// How many ingots one of metal takes, and how many sticks.
    pub const fn ingots(self) -> u32 {
        match self {
            Tool::Axe | Tool::Pick => 3,
            Tool::Hoe | Tool::Sword | Tool::Scythe => 2,
            Tool::Shovel | Tool::Spear | Tool::Knife | Tool::ClimbingPick => 1,
        }
    }

    pub const fn sticks(self) -> u32 {
        match self {
            Tool::Axe | Tool::Pick | Tool::Shovel | Tool::Hoe | Tool::Scythe => 2,
            Tool::Spear => 3,
            Tool::Knife | Tool::Sword | Tool::ClimbingPick => 1,
        }
    }

    /// How often one of stone can be used, or for what there's none of, a quarter of what a copper one can.
    fn lasts(self) -> u32 {
        match self {
            // Two or three trees.
            Tool::Axe => 45,
            Tool::Pick => 20,
            Tool::Shovel => 100,
            Tool::Hoe => 30,
            Tool::Spear => 15,
            // Strokes: about five deer.
            Tool::Knife => 100,
            Tool::Sword => 30,
            // Blocks climbed: a copper pair gets up several mountains and down again.
            Tool::ClimbingPick => 1000,
            // Strokes, each of which cuts all in a half circle.
            Tool::Scythe => 30,
        }
    }
}

/// What a tool is like.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ToolStats {
    pub kind: Tool,
    /// How many steps better than stone it is.
    pub tier: u32,
    /// How many times as long it lasts as others of its kind and tier.
    longer: u32,
}

impl ToolStats {
    /// A spear with the tooth of an ice dragon.
    pub(crate) const OF_TOOTH: Self = Self { kind: Tool::Spear, tier: Metal::Iron.tier(), longer: TOOTH_LASTS };

    pub(crate) fn of_stone(kind: Tool) -> Self {
        Self { kind, tier: 0, longer: 1 }
    }

    pub(crate) fn of_metal(kind: Tool, metal: Metal) -> Self {
        Self { kind, tier: metal.tier(), longer: 1 }
    }

    /// How often it can be used before it's worn out.
    pub(crate) fn lasts(self) -> u32 {
        (self.kind.lasts() << self.tier) * self.longer
    }
}

/// Each metal, the worst first, and what it's called.
macro_rules! metals {
    ($($(#[$doc:meta])* $metal:ident = $name:literal,)*) => {
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
        pub enum Metal {
            $($(#[$doc])* $metal,)*
        }

        impl Metal {
            pub const ALL: [Self; [$($name),*].len()] = [$(Metal::$metal),*];

            pub fn ingot_name(self) -> &'static str {
                match self {
                    $(Metal::$metal => concat!($name, " ingot"),)*
                }
            }

            pub fn nugget_name(self) -> &'static str {
                match self {
                    $(Metal::$metal => concat!($name, " nugget"),)*
                }
            }

            pub fn armor_name(self) -> &'static str {
                match self {
                    $(Metal::$metal => concat!($name, " armor"),)*
                }
            }

            pub fn shield_name(self) -> &'static str {
                match self {
                    $(Metal::$metal => concat!($name, "-rimmed shield"),)*
                }
            }

            pub fn tool_name(self, tool: Tool) -> &'static str {
                match (self, tool) {
                    $(
                        (Metal::$metal, Tool::Axe) => concat!($name, " axe"),
                        (Metal::$metal, Tool::Pick) => concat!($name, " pick"),
                        (Metal::$metal, Tool::Shovel) => concat!($name, " shovel"),
                        (Metal::$metal, Tool::Hoe) => concat!($name, " hoe"),
                        (Metal::$metal, Tool::Spear) => concat!($name, " spear"),
                        (Metal::$metal, Tool::Knife) => concat!($name, " knife"),
                        (Metal::$metal, Tool::Sword) => concat!($name, " sword"),
                        (Metal::$metal, Tool::ClimbingPick) => concat!($name, " climbing pick"),
                        (Metal::$metal, Tool::Scythe) => concat!($name, " scythe"),
                    )*
                }
            }
        }
    };
}

metals! {
    Copper = "copper",
    Iron = "iron",
    Steel = "steel",
    Titanium = "titanium",
    /// What it is stays open.
    Mystery = "???",
}

impl Metal {
    /// How many steps better than stone it is. The first step is left out, so that copper is worth making.
    pub(crate) const fn tier(self) -> u32 {
        match self {
            Metal::Copper => 2,
            Metal::Iron => 3,
            Metal::Steel => 4,
            Metal::Titanium => 5,
            Metal::Mystery => 6,
        }
    }

    /// How much damage armor of it takes, in tenths, before it's worn out: 1200 bites of a wolf if it's of copper.
    pub(crate) fn armor_lasts(self) -> u32 {
        48_000 << self.tier()
    }

    /// At how many degrees, if it can be melted yet.
    pub fn melts_at(self) -> Option<f32> {
        match self {
            Metal::Copper => Some(1085.0),
            // With the carbon that it takes up from charcoal. By itself, it'd be 1538.
            Metal::Iron => Some(1150.0),
            // With less of that, and hot enough to pour. A forge hardly gets there by hand: something that turns fast has to
            // drive the bellows.
            Metal::Steel => Some(1600.0),
            _ => None,
        }
    }

    /// Whether each ingot takes a piece of charcoal, in the cast with the ore.
    pub fn needs_charcoal(self) -> bool {
        self == Metal::Iron
    }

    /// The block it's found in. Steel has none, nor nuggets: it's made from iron.
    pub fn ore(self) -> Option<Block> {
        match self {
            Metal::Copper => Some(Block::CopperOre),
            Metal::Iron => Some(Block::IronOre),
            Metal::Steel => None,
            Metal::Titanium => Some(Block::TitaniumOre),
            Metal::Mystery => Some(Block::MysteryOre),
        }
    }
}

impl Block {
    pub fn is_ore(self) -> bool {
        matches!(self, Block::CopperOre | Block::IronOre | Block::TitaniumOre | Block::MysteryOre)
    }

    /// Hard, and in the ground.
    pub fn is_rock(self) -> bool {
        self.is_stone() || matches!(self, Block::RockSalt | Block::CoalSeam) || self.is_ore()
    }
}

/// How many times as long as an iron spear one with a dragon's tooth lasts.
const TOOTH_LASTS: u32 = 10;

impl Item {
    /// The nuggets, ingots, tools, armor and shields of all metals.
    pub fn metals() -> impl Iterator<Item = Self> {
        Metal::ALL.into_iter().flat_map(|metal| {
            let nugget = metal.ore().map(|_| Item::Nugget(metal));
            let tools = Tool::ALL.into_iter().map(move |tool| Item::Tool(tool, metal));
            nugget
                .into_iter()
                .chain([Item::Ingot(metal)])
                .chain(tools)
                .chain([Item::Armor(metal), Item::RimmedShield(metal)])
        })
    }

    /// What tool it is, of stone or metal.
    pub fn tool(self) -> Option<Tool> {
        self.about().tool.map(|stats| stats.kind)
    }

    pub fn is_spear(self) -> bool {
        self.tool() == Some(Tool::Spear)
    }

    /// How many steps better than stone it is.
    pub(crate) fn tier(self) -> u32 {
        match self {
            Item::Armor(metal) | Item::RimmedShield(metal) => metal.tier(),
            _ => self.about().tool.map_or(0, |stats| stats.tier),
        }
    }

    /// How fast a tool is, compared to one of stone.
    pub fn speed(self) -> f32 {
        1.3_f32.powi(self.tier() as i32)
    }

    /// How much more a weapon hurts than one of stone.
    pub fn sharpness(self) -> f32 {
        1.2_f32.powi(self.tier() as i32)
    }

    /// How much of what hits the player armor lets through, 0 to 1. Each metal makes up for how much sharper its weapons
    /// are.
    pub fn lets_through(self) -> f32 {
        1.0 / self.sharpness()
    }

    /// The metal that it melts into in a cast, if anything gets hot enough for that.
    pub fn melts_into(self) -> Option<Metal> {
        let metal = match self {
            Item::Nugget(metal) => Some(metal),
            Item::Ingot(Metal::Iron) => Some(Metal::Steel),
            Item::Block(block) => Metal::ALL.into_iter().find(|m| m.ore() == Some(block)),
            _ => None,
        };
        metal.filter(|m| m.melts_at().is_some())
    }

    /// What's left of it when it's worn out.
    pub fn remains(self) -> Option<Self> {
        match self {
            Item::Tool(tool, metal) if tool.ingots() >= 2 => Some(Item::Ingot(metal)),
            Item::Armor(metal) | Item::RimmedShield(metal) => Some(Item::Ingot(metal)),
            Item::Shears => Some(Item::Ingot(Metal::Copper)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copper_is_two_steps_better_than_stone_and_each_metal_one_better_than_the_last() {
        let picks = Metal::ALL.map(|metal| Item::Tool(Tool::Pick, metal));
        let better = |a: Item, b: Item| (b.speed() / a.speed(), b.durability().unwrap() / a.durability().unwrap());
        let (faster, longer) = better(Item::Pick, picks[0]);
        assert!((faster - 1.69).abs() < 0.001 && longer == 4, "{faster} {longer}");
        for pair in picks.windows(2) {
            let (faster, longer) = better(pair[0], pair[1]);
            assert!((faster - 1.3).abs() < 0.001 && longer == 2, "{pair:?}: {faster} {longer}");
        }
    }

    #[test]
    fn a_dragon_tooth_spear_is_as_good_as_an_iron_one_and_lasts_ten_times_as_long() {
        let (tooth, iron) = (Item::ToothSpear, Item::Tool(Tool::Spear, Metal::Iron));
        assert!(tooth.is_spear() && tooth.is_single());
        assert_eq!(tooth.sharpness(), iron.sharpness());
        assert_eq!(tooth.durability(), iron.durability().map(|n| 10 * n));
    }
}
