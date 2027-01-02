//! What each item is like, all in one record. What an item becomes, like smoked or roasted, is in functions: see `food`.

use crate::block::Table;
use crate::feeding::{BIRCH_BARK, FLOUR_KCAL, FLOUR_PER_DOUGH, HAY};
use crate::item::Need;
use crate::metal::{Tool, ToolStats};
use crate::pots::WATER_WEIGHS;
use crate::weight::{INGOT, weigh_block};
use crate::{Berry, Block, Item, RECIPES, shields};
use Amount::{Of, OfParts};
use Keeps::{Days, Forever};
use std::sync::LazyLock;

/// What's true of an item. Each use is a field of its own, as one thing can have several.
#[derive(Clone, Copy, Debug)]
pub struct About {
    pub name: &'static str,
    /// That of planks is 1.
    pub weight: Amount,
    pub food: Option<Food>,
    /// How many kcal animals get from it, if it's no food but they eat it.
    pub fodder: Option<f32>,
    /// How much health it gives back to whoever drinks it, in percent.
    pub heals: Option<f32>,
    /// How long it burns, in seconds. Four logs last a night.
    pub fuel: Option<Amount>,
    pub tool: Option<ToolStats>,
    pub clothes: Option<Clothes>,
    /// How often it can be used before it's worn out, or for how long.
    pub durability: Option<u32>,
}

/// How much of something an item has.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Amount {
    Of(f32),
    /// As much as what it's made of, by its recipe.
    OfParts,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Food {
    pub kcal: f32,
    /// By players: not grain, flour or dough.
    pub eaten_raw: bool,
    pub keeps: Keeps,
}

/// How long food lasts at `food::WARM`. In order, the longest last.
#[derive(Clone, Copy, PartialEq, PartialOrd, Debug)]
pub enum Keeps {
    Days(f32),
    Forever,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Clothes {
    /// From 0 for the head to 3 for the feet.
    pub part: usize,
    /// How much less heat a body loses with it on, 0 to 1.
    pub insulates: f32,
}

/// Something with no use of its own.
const fn thing(name: &'static str, weight: f32) -> About {
    About {
        name,
        weight: Of(weight),
        food: None,
        fodder: None,
        heals: None,
        fuel: None,
        tool: None,
        clothes: None,
        durability: None,
    }
}

/// Something with a recipe.
const fn made(name: &'static str) -> About {
    About { weight: OfParts, ..thing(name, 0.0) }
}

/// The same, of wood.
const fn wooden(name: &'static str) -> About {
    About { fuel: Some(OfParts), ..made(name) }
}

fn tool(name: &'static str, stats: ToolStats) -> About {
    About { tool: Some(stats), durability: Some(stats.lasts()), ..made(name) }
}

const fn clothes(name: &'static str, part: usize, insulates: f32) -> About {
    // In seconds in the cold: 5 days.
    About { clothes: Some(Clothes { part, insulates }), durability: Some(4800), ..made(name) }
}

const fn food(name: &'static str, weight: f32, kcal: f32, keeps: Keeps) -> About {
    About { food: Some(Food { kcal, eaten_raw: true, keeps }), ..thing(name, weight) }
}

/// What a player can't eat as it is.
const fn raw(name: &'static str, weight: f32, kcal: f32, keeps: Keeps) -> About {
    About { food: Some(Food { kcal, eaten_raw: false, keeps }), ..thing(name, weight) }
}

const BERRIES: f32 = 20.0;
const MUSHROOM: f32 = 60.0;
const CABBAGE: f32 = 120.0;

impl Item {
    pub fn about(self) -> About {
        match self {
            Item::Block(block) => {
                // It's asked all the time.
                static BLOCKS: LazyLock<Table<About>> = LazyLock::new(|| Block::table(about_block));
                BLOCKS[block as usize]
            }
            Item::Stick => About { fuel: Some(Of(20.0)), ..thing("stick", 0.05) },
            Item::Rock => thing("rock", 0.3),
            // As sour as they are, lingonberries keep for long.
            Item::Berries(Berry::Lingonberry) => food("lingonberries", 0.02, BERRIES, Days(6.0)),
            Item::Berries(Berry::Blueberry) => food("blueberries", 0.02, BERRIES, Days(2.0)),
            Item::Berries(Berry::Raspberry) => food("raspberries", 0.02, BERRIES, Days(2.0)),
            Item::DriedBerries(Berry::Blueberry) => food("dried blueberries", 0.01, BERRIES, Days(12.0)),
            Item::DriedBerries(Berry::Lingonberry) => food("dried lingonberries", 0.01, BERRIES, Days(12.0)),
            Item::DriedBerries(Berry::Raspberry) => food("dried raspberries", 0.01, BERRIES, Days(12.0)),
            Item::Mushroom => food("mushroom", 0.02, MUSHROOM, Days(1.0)),
            Item::SmokedMushroom => food("smoked mushroom", 0.02, MUSHROOM, Days(12.0)),
            Item::DriedMushroom => food("dried mushroom", 0.01, MUSHROOM, Days(12.0)),
            // Longer than a winter.
            Item::SaltedMushroom => food("salted mushroom", 0.02, MUSHROOM, Days(15.0)),
            Item::Fiber => About { fodder: Some(HAY), ..thing("fiber", 0.01) },
            Item::Reeds => thing("reeds", 0.1),
            Item::BirchBark => About { fodder: Some(BIRCH_BARK), ..thing("birch bark", 0.01) },
            Item::Hatchet => tool("hatchet", ToolStats::of_stone(Tool::Axe)),
            Item::Pick => tool("stone pick", ToolStats::of_stone(Tool::Pick)),
            Item::Shovel => tool("stone shovel", ToolStats::of_stone(Tool::Shovel)),
            Item::Hoe => tool("stone hoe", ToolStats::of_stone(Tool::Hoe)),
            Item::Spear => tool("spear", ToolStats::of_stone(Tool::Spear)),
            Item::ToothSpear => tool("dragon tooth spear", ToolStats::OF_TOOTH),
            Item::Knife => tool("stone knife", ToolStats::of_stone(Tool::Knife)),
            Item::Tool(kind, metal) => tool(metal.tool_name(kind), ToolStats::of_metal(kind, metal)),
            // In tenths of damage, as for shields.
            Item::Armor(metal) => About { durability: Some(metal.armor_lasts()), ..made(metal.armor_name()) },
            Item::Shield => About { durability: Some(shields::lasts(None)), ..made("wooden shield") },
            Item::RimmedShield(metal) => {
                About { durability: Some(shields::lasts(Some(metal))), ..made(metal.shield_name()) }
            }
            // One makes an ingot.
            Item::Nugget(metal) => thing(metal.nugget_name(), INGOT),
            Item::Ingot(metal) => thing(metal.ingot_name(), INGOT),
            Item::Charcoal => thing("charcoal", 0.05),
            // Half of a block. It burns for most of a night: as long as three logs.
            Item::Coal => About { fuel: Some(Of(480.0)), ..thing("coal", 0.65) },
            // In arrows.
            Item::Bow => About { durability: Some(30), ..made("bow") },
            Item::Arrow => wooden("arrow"),
            // In fish.
            Item::FishingRod => About { durability: Some(15), ..made("fishing rod") },
            Item::Sled => wooden("sled"),
            Item::BigSled => wooden("big sled"),
            Item::Saddle => wooden("saddle"),
            // The metal in these would be lost in a fire.
            Item::Cart => made("cart"),
            Item::EngineCar => made("engine car"),
            Item::TrainCar => made("train car"),
            Item::Keel => wooden("keel"),
            Item::Ribs => wooden("ribs"),
            Item::HidePanel => made("hide panel"),
            Item::WoodPanel => wooden("wood panel"),
            Item::Seat => wooden("seat"),
            Item::Meat(meat, cure) => food(meat.name(cure), meat.weight(cure), meat.food(cure), cure.keeps()),
            Item::Grain => raw("barley grain", 0.02, HAY, Days(6.0)),
            // Longer than a year, as flatbread.
            Item::DriedGrain => raw("dried grain", 0.01, HAY, Days(30.0)),
            Item::Flour => raw("flour", 0.02, HAY, Days(6.0)),
            Item::Dough => raw("dough", 0.05, FLOUR_PER_DOUGH as f32 * HAY, Days(1.0)),
            Item::Flatbread => food("flatbread", 0.05, FLOUR_PER_DOUGH as f32 * FLOUR_KCAL, Days(30.0)),
            Item::Salt => thing("salt", 0.05),
            Item::Turnip => food("turnip", 0.05, 47.0, Days(10.0)),
            Item::RoastTurnip => food("roast turnip", 0.05, 93.0, Days(2.0)),
            Item::Cabbage => food("cabbage", 0.1, CABBAGE, Days(5.0)),
            // Longer than a winter.
            Item::Sauerkraut => food("sauerkraut", 0.1, CABBAGE, Days(15.0)),
            Item::Flax => thing("flax", 0.01),
            Item::Linen => made("linen"),
            Item::TurnipSeeds => thing("turnip seeds", 0.01),
            Item::CabbageSeeds => thing("cabbage seeds", 0.01),
            Item::FlaxSeeds => thing("flax seeds", 0.01),
            Item::Hide => made("hide"),
            Item::Rawhide => thing("rawhide", 0.05),
            Item::Leather => thing("leather", 0.05),
            Item::LeatherHat => clothes("leather hat", 0, 0.04),
            Item::LeatherCoat => clothes("leather coat", 1, 0.08),
            Item::LeatherTrousers => clothes("leather trousers", 2, 0.05),
            Item::LeatherBoots => clothes("leather boots", 3, 0.03),
            Item::LinenHat => clothes("linen hat", 0, 0.025),
            Item::LinenShirt => clothes("linen shirt", 1, 0.05),
            Item::LinenTrousers => clothes("linen trousers", 2, 0.035),
            Item::LinenShoes => clothes("linen shoes", 3, 0.02),
            Item::Fur => thing("fur", 0.1),
            // All four are just enough at -7°C.
            Item::FurHat => clothes("fur hat", 0, 0.06),
            Item::FurCoat => clothes("fur coat", 1, 0.12),
            Item::FurTrousers => clothes("fur trousers", 2, 0.08),
            Item::FurBoots => clothes("fur boots", 3, 0.04),
            Item::Wool => thing("wool", 0.1),
            Item::WoolHat => clothes("wool hat", 0, 0.05),
            Item::WoolSweater => clothes("wool sweater", 1, 0.1),
            Item::WoolTrousers => clothes("wool trousers", 2, 0.065),
            Item::FeltBoots => clothes("felt boots", 3, 0.035),
            Item::MinersHelmet => thing("miner's helmet", INGOT + Block::PaleLantern.own_weight() / 2.0),
            // In seconds of gliding over snow.
            Item::Skis => About { durability: Some(2400), ..made("skis") },
            Item::Egg(of) => food(of.name(false), of.weight(), of.food(false), Days(3.0)),
            Item::RoastEgg(of) => food(of.name(true), of.weight(), of.food(true), Days(2.0)),
            Item::Noodles(of, noodles) => food(noodles.name(of), noodles.weight(of), noodles.food(of), noodles.keeps()),
            Item::Honey => food("honey", 0.05, 133.0, Forever),
            Item::WeakPotion => About { heals: Some(30.0), ..thing("weak health potion", 0.1) },
            Item::Wax => thing("wax", 0.02),
            Item::UnfiredPot => made("unfired pot"),
            Item::Bucket => made("copper bucket"),
            Item::BucketOfTears => thing("bucket of tears", Item::Bucket.weight() + WATER_WEIGHS * 2.0),
            // In fleeces.
            Item::Shears => About { durability: Some(40), ..made("copper shears") },
            Item::Milk(vessel) => {
                let weight = vessel.empty().weight() + WATER_WEIGHS * vessel.potfuls() as f32;
                food(vessel.of_milk(), weight, vessel.feeds(), Days(1.0))
            }
            // Longer than a winter, as cones.
            Item::Cheese => food("cheese", 0.05, 100.0, Days(15.0)),
            Item::Cone => food("cone", 0.02, 10.0, Days(15.0)),
            Item::Feather => thing("feather", 0.01),
            Item::Fat => thing("fat", 0.1),
            Item::Bone => thing("bone", 0.1),
            Item::Rotten => thing("rotten food", 0.05),
        }
    }

    pub fn name(self) -> &'static str {
        self.about().name
    }

    /// Also if players can't eat it as it is, like grain.
    pub fn is_food(self) -> bool {
        self.about().food.is_some()
    }

    /// How long it keeps where it's warm, if it's food.
    pub fn keeps(self) -> Option<Keeps> {
        self.about().food.map(|food| food.keeps)
    }

    /// Whether it's food that goes bad.
    pub fn goes_bad(self) -> bool {
        self.keeps().is_some_and(|keeps| keeps != Forever)
    }

    /// How many kcal a player gets from it, if they can eat it.
    pub fn kcal(self) -> Option<f32> {
        self.about().food.filter(|food| food.eaten_raw).map(|food| food.kcal)
    }

    /// How many kcal are in it, also if only animals eat it.
    pub fn feeds(self) -> f32 {
        let about = self.about();
        about.food.map(|food| food.kcal).or(about.fodder).unwrap_or(0.0)
    }

    /// How much health it gives back to whoever drinks it, in percent, if it does.
    pub fn heals(self) -> Option<f32> {
        self.about().heals
    }

    /// Whether a player eats or drinks it.
    pub fn is_eaten(self) -> bool {
        self.kcal().is_some() || self.heals().is_some()
    }

    /// Which part of a set of clothes it is, if it's one, from 0 for the head to 3 for the feet.
    pub fn clothes(self) -> Option<usize> {
        self.about().clothes.map(|clothes| clothes.part)
    }

    /// How much less heat a body loses with it on, 0 to 1.
    pub fn insulates(self) -> f32 {
        self.about().clothes.map_or(0.0, |clothes| clothes.insulates)
    }

    /// How often it can be used before it's worn out, if it's a tool, a torch, a candle, armor, a shield or clothes.
    pub fn durability(self) -> Option<u32> {
        self.about().durability
    }

    /// How long it burns, in seconds.
    pub fn fuel(self) -> Option<f32> {
        match self.about().fuel? {
            Of(seconds) => Some(seconds),
            OfParts => parts_burn(self),
        }
    }
}

/// The record of a block. It may not ask for that of another block, as all are made at once.
fn about_block(block: Block) -> About {
    About {
        fuel: block_burns(block).map(Of),
        // In seconds.
        durability: block.torch().map(|torch| torch.kind.lasts()),
        ..thing(block.name(), weigh_block(block))
    }
}

fn block_burns(block: Block) -> Option<f32> {
    match block {
        _ if block.is_full_log() => Some(160.0),
        _ if block.is_thin_log() => Some(80.0),
        _ if block.is_planks() => Some(40.0),
        // Mostly stone, or too easily burned by mistake: torches are often in hand at a fire, as are bellows.
        Block::Campfire | Block::Mill | Block::Bellows => None,
        _ if block.torch().is_some() => None,
        _ => parts_burn(Item::Block(block)),
    }
}

/// How long something burns that's put together from other things: as long as the wood in it.
fn parts_burn(item: Item) -> Option<f32> {
    let recipe = RECIPES.iter().find(|r| r.makes.0 == item)?;
    // The metal would be lost.
    if recipe.needs.iter().any(|(need, _)| matches!(need, Need::One(Item::Ingot(_)))) {
        return None;
    }
    let burns = |part: Item| if let Item::Block(block) = part { block_burns(block) } else { part.fuel() };
    let wood: f32 = recipe.needs.iter().filter_map(|(need, n)| Some(burns(need.items()[0])? * *n as f32)).sum();
    (wood > 0.0).then_some(wood / recipe.makes.1 as f32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CLOTHES, FUR_CLOTHES, LINEN_CLOTHES, WOOL_CLOTHES};

    #[test]
    fn honey_is_food_that_never_goes_bad() {
        assert!(Item::Honey.is_food() && !Item::Honey.goes_bad());
        assert!(Item::Honey.keeps() > Item::DriedGrain.keeps());
        assert!(Item::Cheese.goes_bad() && !Item::Rock.goes_bad());
    }

    #[test]
    fn players_cant_eat_grain_flour_or_dough() {
        for item in [Item::Grain, Item::DriedGrain, Item::Flour, Item::Dough] {
            assert!(item.is_food() && !item.is_eaten() && item.feeds() > 0.0, "{item:?}");
        }
    }

    #[test]
    fn what_is_made_of_wood_burns_unless_it_wears_out() {
        for item in RECIPES.iter().map(|r| r.makes.0).filter(|i| !matches!(i, Item::Block(_) | Item::Stick)) {
            let burns = item.durability().is_none() && parts_burn(item).is_some();
            assert_eq!(item.fuel().is_some(), burns, "{item:?}");
        }
    }

    #[test]
    fn each_part_of_a_set_of_clothes_is_worn_in_its_place() {
        for set in [CLOTHES, FUR_CLOTHES, WOOL_CLOTHES, LINEN_CLOTHES] {
            assert_eq!(set.map(Item::clothes), [0, 1, 2, 3].map(Some));
        }
    }
}
