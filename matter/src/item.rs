//! Things that can be carried, and what can be made of them.

use crate::feeding::{FLOUR_KCAL, FLOUR_PER_DOUGH};
use crate::meat::{Cure, Meat, once_named};
use crate::metal::{Metal, Tool};
use crate::milk::Vessel;
use crate::nests::{self, EggOf};
use crate::noodles::Noodles;
use crate::wood::Wood;
use crate::{Berry, Block};
use Need::{Any, One};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Item {
    Block(Block),
    Stick,
    Rock,
    Berries(Berry),
    Mushroom,
    /// Cut from tall grass, to tie tools together with.
    Fiber,
    /// Cut, for thatch. They also give fiber.
    Reeds,
    /// Peeled off a birch.
    BirchBark,
    Hatchet,
    Pick,
    Shovel,
    /// To till the ground with, for sowing.
    Hoe,
    Spear,
    /// With the tooth of an ice dragon.
    ToothSpear,
    Knife,
    /// One of metal.
    Tool(Tool, Metal),
    /// Worn over clothes.
    Armor(Metal),
    /// Of wood, to hold up against hits: see `shields`.
    Shield,
    RimmedShield(Metal),
    /// Found, unless it's steel, and to be melted into an ingot.
    Nugget(Metal),
    Ingot(Metal),
    /// Of wood, for melting iron: see `charcoal`.
    Charcoal,
    /// Out of the ground, to burn: see `coal`.
    Coal,
    Bow,
    Arrow,
    /// Cast, it has a `Line`.
    FishingRod,
    /// Put down, it's a `Sled`.
    Sled,
    /// A longer one, for twice as much.
    BigSled,
    /// The same, on wheels.
    Cart,
    /// For a tame moose: see `riding`.
    Saddle,
    /// The same, for `trains`.
    EngineCar,
    TrainCar,
    /// What a `Boat` is built of. Ribs each make it a block wider.
    Keel,
    Ribs,
    HidePanel,
    WoodPanel,
    Seat,
    Meat(Meat, Cure),
    SmokedMushroom,
    DriedMushroom,
    DriedBerries(Berry),
    /// To sow or grind too.
    DriedGrain,
    /// To sow, or to grind in a mill.
    Grain,
    /// With water, it becomes dough.
    Flour,
    /// To bake.
    Dough,
    Flatbread,
    Salt,
    SaltedMushroom,
    Turnip,
    RoastTurnip,
    Cabbage,
    /// Salted cabbage.
    Sauerkraut,
    /// Its stalks, to make linen of.
    Flax,
    Linen,
    /// To sow.
    TurnipSeeds,
    CabbageSeeds,
    FlaxSeeds,
    /// Of animals. Hung up, it dries to rawhide.
    Hide,
    /// Lets light through. In smoke, it becomes leather.
    Rawhide,
    Leather,
    LeatherHat,
    LeatherCoat,
    LeatherTrousers,
    LeatherBoots,
    LinenHat,
    LinenShirt,
    LinenTrousers,
    LinenShoes,
    /// Of bears and beavers.
    Fur,
    FurHat,
    FurCoat,
    FurTrousers,
    FurBoots,
    /// Shorn off tame sheep.
    Wool,
    WoolHat,
    WoolSweater,
    WoolTrousers,
    FeltBoots,
    /// With a pale lantern on it. Nobody knows how to make one anymore.
    MinersHelmet,
    /// Worn instead of boots, to glide over snow: see `skis` in `sim`.
    Skis,
    /// Out of nests.
    Egg(EggOf),
    RoastEgg(EggOf),
    /// Of an egg and flour.
    Noodles(EggOf, Noodles),
    /// A comb of it, out of bees' nests.
    Honey,
    /// Heals whoever drinks it. It's only ever found.
    WeakPotion,
    /// What those combs are built of.
    Wax,
    /// Of clay, to be fired into a pot.
    UnfiredPot,
    /// Of copper. The other `Vessel` is a block.
    Bucket,
    /// Of copper, to shear sheep with.
    Shears,
    /// Of tame deer.
    Milk(Vessel),
    Cheese,
    /// Of birds.
    Feather,
    /// Of animals.
    Fat,
    Bone,
    /// Any food that has gone bad.
    Rotten,
    /// With seeds in it, off a tree or out of a squirrel's hoard.
    Cone,
}

impl Item {
    pub fn name(self) -> &'static str {
        match self {
            Item::Block(block) => block.name(),
            Item::Stick => "stick",
            Item::Rock => "rock",
            Item::Berries(Berry::Blueberry) => "blueberries",
            Item::Berries(Berry::Lingonberry) => "lingonberries",
            Item::Berries(Berry::Raspberry) => "raspberries",
            Item::Mushroom => "mushroom",
            Item::Fiber => "fiber",
            Item::Reeds => "reeds",
            Item::BirchBark => "birch bark",
            Item::Hatchet => "hatchet",
            Item::Pick => "stone pick",
            Item::Shovel => "stone shovel",
            Item::Hoe => "stone hoe",
            Item::Spear => "spear",
            Item::ToothSpear => "dragon tooth spear",
            Item::Knife => "stone knife",
            Item::Tool(tool, metal) => metal.tool_name(tool),
            Item::Armor(metal) => metal.armor_name(),
            Item::Shield => "wooden shield",
            Item::RimmedShield(metal) => metal.shield_name(),
            Item::Nugget(metal) => metal.nugget_name(),
            Item::Ingot(metal) => metal.ingot_name(),
            Item::Charcoal => "charcoal",
            Item::Coal => "coal",
            Item::Bow => "bow",
            Item::Arrow => "arrow",
            Item::FishingRod => "fishing rod",
            Item::Saddle => "saddle",
            Item::Sled => "sled",
            Item::BigSled => "big sled",
            Item::Cart => "cart",
            Item::EngineCar => "engine car",
            Item::TrainCar => "train car",
            Item::Keel => "keel",
            Item::Ribs => "ribs",
            Item::HidePanel => "hide panel",
            Item::WoodPanel => "wood panel",
            Item::Seat => "seat",
            Item::Meat(meat, cure) => meat.name(cure),
            Item::SmokedMushroom => "smoked mushroom",
            Item::DriedMushroom => "dried mushroom",
            Item::DriedBerries(Berry::Blueberry) => "dried blueberries",
            Item::DriedBerries(Berry::Lingonberry) => "dried lingonberries",
            Item::DriedBerries(Berry::Raspberry) => "dried raspberries",
            Item::DriedGrain => "dried grain",
            Item::Grain => "barley grain",
            Item::Flour => "flour",
            Item::Dough => "dough",
            Item::Flatbread => "flatbread",
            Item::Salt => "salt",
            Item::SaltedMushroom => "salted mushroom",
            Item::Turnip => "turnip",
            Item::RoastTurnip => "roast turnip",
            Item::Cabbage => "cabbage",
            Item::Sauerkraut => "sauerkraut",
            Item::Flax => "flax",
            Item::Linen => "linen",
            Item::TurnipSeeds => "turnip seeds",
            Item::CabbageSeeds => "cabbage seeds",
            Item::FlaxSeeds => "flax seeds",
            Item::Hide => "hide",
            Item::Rawhide => "rawhide",
            Item::Leather => "leather",
            Item::LeatherHat => "leather hat",
            Item::LeatherCoat => "leather coat",
            Item::LeatherTrousers => "leather trousers",
            Item::LeatherBoots => "leather boots",
            Item::LinenHat => "linen hat",
            Item::LinenShirt => "linen shirt",
            Item::LinenTrousers => "linen trousers",
            Item::LinenShoes => "linen shoes",
            Item::Fur => "fur",
            Item::FurHat => "fur hat",
            Item::FurCoat => "fur coat",
            Item::FurTrousers => "fur trousers",
            Item::FurBoots => "fur boots",
            Item::Wool => "wool",
            Item::WoolHat => "wool hat",
            Item::WoolSweater => "wool sweater",
            Item::WoolTrousers => "wool trousers",
            Item::FeltBoots => "felt boots",
            Item::MinersHelmet => "miner's helmet",
            Item::Skis => "skis",
            Item::Egg(of) => of.name(false),
            Item::RoastEgg(of) => of.name(true),
            Item::Noodles(of, noodles) => noodles.name(of),
            Item::Honey => "honey",
            Item::WeakPotion => "weak health potion",
            Item::Wax => "wax",
            Item::UnfiredPot => "unfired pot",
            Item::Bucket => "copper bucket",
            Item::Shears => "copper shears",
            Item::Milk(Vessel::Pot) => "pot of milk",
            Item::Milk(Vessel::Bucket) => "bucket of milk",
            Item::Cheese => "cheese",
            Item::Feather => "feather",
            Item::Fat => "fat",
            Item::Bone => "bone",
            Item::Rotten => "rotten food",
            Item::Cone => "cone",
        }
    }

    /// All meat there is, however it's prepared.
    pub fn meats() -> impl Iterator<Item = Self> {
        Meat::ALL.into_iter().flat_map(|meat| Cure::ALL.map(|cure| Item::Meat(meat, cure)))
    }

    /// All that aren't blocks.
    fn things() -> impl Iterator<Item = Self> {
        let items = [
            Item::Stick,
            Item::Rock,
            Item::Mushroom,
            Item::Fiber,
            Item::Reeds,
            Item::BirchBark,
            Item::Hatchet,
            Item::Pick,
            Item::Shovel,
            Item::Hoe,
            Item::Spear,
            Item::ToothSpear,
            Item::Knife,
            Item::Shield,
            Item::Bow,
            Item::Arrow,
            Item::FishingRod,
            Item::Sled,
            Item::BigSled,
            Item::Saddle,
            Item::Cart,
            Item::EngineCar,
            Item::TrainCar,
            Item::Keel,
            Item::Ribs,
            Item::HidePanel,
            Item::WoodPanel,
            Item::Seat,
            Item::SmokedMushroom,
            Item::DriedMushroom,
            Item::Grain,
            Item::DriedGrain,
            Item::Flour,
            Item::Dough,
            Item::Flatbread,
            Item::Salt,
            Item::SaltedMushroom,
            Item::Turnip,
            Item::RoastTurnip,
            Item::Cabbage,
            Item::Sauerkraut,
            Item::Flax,
            Item::Linen,
            Item::TurnipSeeds,
            Item::CabbageSeeds,
            Item::FlaxSeeds,
            Item::Hide,
            Item::Rawhide,
            Item::Leather,
            Item::LeatherHat,
            Item::LeatherCoat,
            Item::LeatherTrousers,
            Item::LeatherBoots,
            Item::LinenHat,
            Item::LinenShirt,
            Item::LinenTrousers,
            Item::LinenShoes,
            Item::Fur,
            Item::FurHat,
            Item::FurCoat,
            Item::FurTrousers,
            Item::FurBoots,
            Item::Wool,
            Item::WoolHat,
            Item::WoolSweater,
            Item::WoolTrousers,
            Item::FeltBoots,
            Item::MinersHelmet,
            Item::Skis,
            Item::Honey,
            Item::WeakPotion,
            Item::Wax,
            Item::UnfiredPot,
            Item::Bucket,
            Item::Shears,
            Item::Charcoal,
            Item::Coal,
            Item::Cheese,
            Item::Feather,
            Item::Fat,
            Item::Bone,
            Item::Rotten,
            Item::Cone,
        ];
        items
            .into_iter()
            .chain(Berry::ALL.into_iter().flat_map(|berry| [Item::Berries(berry), Item::DriedBerries(berry)]))
            .chain(EggOf::ALL.into_iter().flat_map(|of| [Item::Egg(of), Item::RoastEgg(of)]))
            .chain(EggOf::ALL.into_iter().flat_map(|of| Noodles::ALL.map(|noodles| Item::Noodles(of, noodles))))
            .chain(Vessel::ALL.into_iter().map(Item::Milk))
            .chain(Item::meats())
            .chain(Item::metals())
    }

    /// All there are, and blocks that can't be carried, but not logs on their sides.
    pub fn all() -> impl Iterator<Item = Self> {
        Self::things().chain(Block::ALL.iter().copied().filter(|b| b.upright() == *b).map(Item::Block))
    }

    pub fn named(name: &str) -> Option<Self> {
        // Blocks last: the mushroom that's carried is the food, not the block.
        let thing = Self::things().find(|i| i.name() == name);
        thing
            .or_else(|| Block::named(name).map(Item::Block))
            .or_else(|| once_named(name))
            .or_else(|| nests::once_named(name))
    }

    /// Whether it doesn't stack, as tools and clothes don't: each wears by itself.
    pub fn is_single(self) -> bool {
        let is_worn = matches!(self, Item::Skis | Item::MinersHelmet | Item::Armor(_));
        let is_other = is_worn || matches!(self, Item::Bow | Item::FishingRod | Item::Shears);
        self.tool().is_some() || self.is_shield() || is_other || self.clothes().is_some()
    }

    /// Which part of a set of clothes it is, if it's one, from 0 for the head to 3 for the feet.
    pub fn clothes(self) -> Option<usize> {
        [CLOTHES, FUR_CLOTHES, WOOL_CLOTHES, LINEN_CLOTHES].iter().find_map(|set| set.iter().position(|&c| c == self))
    }

    /// How much less heat a body loses with it on, 0 to 1.
    pub fn insulates(self) -> f32 {
        match self {
            Item::LinenHat => 0.025,
            Item::LinenShirt => 0.05,
            Item::LinenTrousers => 0.035,
            Item::LinenShoes => 0.02,
            Item::LeatherHat => 0.04,
            Item::LeatherCoat => 0.08,
            Item::LeatherTrousers => 0.05,
            Item::LeatherBoots => 0.03,
            Item::WoolHat => 0.05,
            Item::WoolSweater => 0.1,
            Item::WoolTrousers => 0.065,
            Item::FeltBoots => 0.035,
            // All four are just enough at -7°C.
            Item::FurHat => 0.06,
            Item::FurCoat => 0.12,
            Item::FurTrousers => 0.08,
            Item::FurBoots => 0.04,
            _ => 0.0,
        }
    }

    /// How often it can be used before it's worn out, if it's a tool, a torch, a candle, armor, a shield or clothes.
    pub fn durability(self) -> Option<u32> {
        match self {
            // In arrows.
            Item::Bow => Some(30),
            // In fish.
            Item::FishingRod => Some(15),
            // In fleeces.
            Item::Shears => Some(40),
            // In tenths of damage.
            Item::Armor(_) => Some(self.armor_lasts()),
            Item::Shield | Item::RimmedShield(_) => Some(self.shield_lasts()),
            // In seconds of gliding over snow.
            Item::Skis => Some(2400),
            // In seconds in the cold: 5 days.
            _ if self.clothes().is_some() => Some(4800),
            // In seconds.
            _ if let Some((kind, _)) = self.torch() => Some(kind.lasts()),
            _ => self.tool_lasts(),
        }
    }

    /// How much health it gives back to whoever drinks it, in percent, if it does.
    pub fn heals(self) -> Option<f32> {
        (self == Item::WeakPotion).then_some(30.0)
    }

    /// Whether a player eats or drinks it.
    pub fn is_eaten(self) -> bool {
        self.food().is_some() || self.heals().is_some()
    }

    /// How many kcal a player gets from it.
    pub fn food(self) -> Option<f32> {
        match self {
            Item::Berries(_) | Item::DriedBerries(_) => Some(20.0),
            Item::Cone => Some(10.0),
            Item::Turnip => Some(47.0),
            Item::RoastTurnip => Some(93.0),
            Item::Cabbage | Item::Sauerkraut => Some(120.0),
            Item::Mushroom | Item::SmokedMushroom | Item::DriedMushroom | Item::SaltedMushroom => Some(60.0),
            Item::Meat(meat, cure) => Some(meat.food(cure)),
            Item::Flatbread => Some(FLOUR_PER_DOUGH as f32 * FLOUR_KCAL),
            Item::Egg(of) => Some(of.food(false)),
            Item::RoastEgg(of) => Some(of.food(true)),
            Item::Noodles(of, noodles) => Some(noodles.food(of)),
            Item::Honey => Some(133.0),
            Item::Milk(vessel) => Some(vessel.feeds()),
            Item::Cheese => Some(100.0),
            _ => None,
        }
    }

    /// How long it burns, in seconds. Four logs last a night.
    pub fn fuel(self) -> Option<f32> {
        match self {
            Item::Block(block) if block.is_full_log() => Some(160.0),
            Item::Block(block) if block.is_thin_log() => Some(80.0),
            Item::Block(block) if block.is_planks() => Some(40.0),
            Item::Stick => Some(20.0),
            // Most of a night: as long as three logs.
            Item::Coal => Some(480.0),
            // Mostly stone, or too easily burned by mistake: tools and torches are often in hand at a fire, as are bellows.
            Item::Block(Block::Campfire | Block::Mill | Block::Bellows) => None,
            _ if self.durability().is_some() => None,
            // As long as the wood that it's made of.
            _ => {
                let recipe = RECIPES.iter().find(|r| r.makes.0 == self)?;
                // The metal would be lost.
                if recipe.needs.iter().any(|(need, _)| matches!(need, One(Item::Ingot(_)))) {
                    return None;
                }
                let wood: f32 =
                    recipe.needs.iter().filter_map(|(need, n)| Some(need.items()[0].fuel()? * *n as f32)).sum();
                (wood > 0.0).then_some(wood / recipe.makes.1 as f32)
            }
        }
    }
}

/// What's worn, from head to feet: of leather, of fur, of wool and of linen.
pub const CLOTHES: [Item; 4] = [Item::LeatherHat, Item::LeatherCoat, Item::LeatherTrousers, Item::LeatherBoots];
pub const FUR_CLOTHES: [Item; 4] = [Item::FurHat, Item::FurCoat, Item::FurTrousers, Item::FurBoots];
pub const WOOL_CLOTHES: [Item; 4] = [Item::WoolHat, Item::WoolSweater, Item::WoolTrousers, Item::FeltBoots];
pub const LINEN_CLOTHES: [Item; 4] = [Item::LinenHat, Item::LinenShirt, Item::LinenTrousers, Item::LinenShoes];

/// Ice as it's carried, a layer of it.
pub const ICE: Item = Item::Block(Block::IceLayer1);
pub const TORCH: Item = Item::Block(Block::Torch);
pub const LIT_TORCH: Item = Item::Block(Block::LitTorch);
pub const CANDLE: Item = Item::Block(Block::Candle);
pub const LIT_CANDLE: Item = Item::Block(Block::LitCandle);
pub const TALLOW_CANDLE: Item = Item::Block(Block::TallowCandle);
pub const LIT_TALLOW_CANDLE: Item = Item::Block(Block::LitTallowCandle);

/// What recipes are sorted into.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Group {
    #[default]
    Tools,
    Building,
    Home,
    Food,
    Clothes,
    Boats,
}

impl Group {
    pub const ALL: [Self; 6] = [Group::Tools, Group::Building, Group::Home, Group::Food, Group::Clothes, Group::Boats];

    pub fn name(self) -> &'static str {
        match self {
            Group::Tools => "tools",
            Group::Building => "building",
            Group::Home => "home",
            Group::Food => "food",
            Group::Clothes => "clothes",
            Group::Boats => "boats",
        }
    }
}

/// Something that a recipe takes.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Need {
    One(Item),
    /// Any of these, also some of each.
    Any(&'static Kinds),
}

/// Things that do for each other in recipes.
#[derive(PartialEq, Debug)]
pub struct Kinds {
    pub name: &'static str,
    /// Those that are used up first come first.
    pub items: &'static [Item],
}

impl Need {
    /// All that will do.
    pub fn items(&self) -> &[Item] {
        match self {
            Need::One(item) => std::slice::from_ref(item),
            Need::Any(kinds) => kinds.items,
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Need::One(item) => item.name(),
            Need::Any(kinds) => kinds.name,
        }
    }
}

pub static THICK_LOGS: Kinds = Kinds {
    name: "any thick log",
    items: &[
        Item::Block(Block::SpruceLog),
        Item::Block(Block::PineLog),
        Item::Block(Block::LarchLog),
        Item::Block(Block::DeadLog),
        Item::Block(Block::BirchLog),
    ],
};

pub static THIN_LOGS: Kinds = Kinds {
    name: "any thin log",
    items: &[
        Item::Block(Block::ThinBirchLog),
        Item::Block(Block::ThinSpruceLog),
        Item::Block(Block::ThinPineLog),
        Item::Block(Block::ThinLarchLog),
    ],
};

pub static PLANKS: Kinds = Kinds {
    name: "any planks",
    items: &[
        Item::Block(Block::Planks),
        Item::Block(Block::PinePlanks),
        Item::Block(Block::LarchPlanks),
        Item::Block(Block::DeadPlanks),
        Item::Block(Block::BirchPlanks),
    ],
};

static STONES: Kinds = Kinds {
    name: "any stone",
    items: &[
        Item::Block(Block::Stone),
        Item::Block(Block::Granite),
        Item::Block(Block::Slate),
        Item::Block(Block::Limestone),
    ],
};

/// Those that fires take too.
pub static BURNT: [&Kinds; 3] = [&THICK_LOGS, &THIN_LOGS, &STONES];

#[derive(Clone, Copy)]
pub struct Recipe {
    pub group: Group,
    pub makes: (Item, u32),
    pub needs: &'static [(Need, u32)],
}

impl Recipe {
    /// What it makes, and all that it can be made of.
    pub fn items(&self) -> impl Iterator<Item = Item> + use<> {
        self.needs.iter().flat_map(|(need, _)| need.items()).copied().chain([self.makes.0])
    }
}

const CLAY_BRICKS: Item = Item::Block(Block::ClayBricks);
const AXLE: Item = Item::Block(Block::Axle);
const STEEL: Item = Item::Ingot(Metal::Steel);
const STONE_BRICKS: Item = Item::Block(Block::StoneBricks);
const THATCH: Item = Item::Block(Block::Thatch);

/// The tools of a metal.
macro_rules! metal_tools {
    ($metal:ident: $($tool:ident)*) => {
        [$(Recipe {
            group: Group::Tools,
            makes: (Item::Tool(Tool::$tool, Metal::$metal), 1),
            needs: &[(One(Item::Stick), Tool::$tool.sticks()), (One(Item::Ingot(Metal::$metal)), Tool::$tool.ingots())],
        }),*]
    };
    ($metal:ident) => {
        metal_tools!($metal: Axe Pick Shovel Hoe Spear Knife Sword ClimbingPick Scythe)
    };
}

const METAL_TOOLS: [[Recipe; Tool::ALL.len()]; Metal::ALL.len()] =
    [metal_tools!(Copper), metal_tools!(Iron), metal_tools!(Steel), metal_tools!(Titanium), metal_tools!(Mystery)];

/// What each kind of log is cut up into, and how much of it one gives.
macro_rules! from_logs {
    ($($log:ident: $count:literal $makes:ident)*) => {
        &[$(Recipe {
            group: Group::Building,
            makes: (Item::Block(Block::$makes), $count),
            needs: &[(One(Item::Block(Block::$log)), 1)],
        }),*]
    };
}

const PLANKS_FROM_LOGS: &[Recipe] = from_logs!(
    SpruceLog: 4 Planks
    PineLog: 4 PinePlanks
    LarchLog: 4 LarchPlanks
    BirchLog: 4 BirchPlanks
    DeadLog: 4 DeadPlanks
    ThinSpruceLog: 2 Planks
    ThinPineLog: 2 PinePlanks
    ThinLarchLog: 2 LarchPlanks
    ThinBirchLog: 2 BirchPlanks
);

/// As much as of planks.
const SHINGLES_FROM_LOGS: &[Recipe] = from_logs!(
    SpruceLog: 4 Shingles
    PineLog: 4 PineShingles
    LarchLog: 4 LarchShingles
    BirchLog: 4 BirchShingles
    DeadLog: 4 DeadShingles
    ThinSpruceLog: 2 Shingles
    ThinPineLog: 2 PineShingles
    ThinLarchLog: 2 LarchShingles
    ThinBirchLog: 2 BirchShingles
);

/// What's made of planks or shingles, of those of each wood.
macro_rules! of_each_wood {
    ($group:ident $count:literal, $made:ident, $planks:ident $n:literal $(, $item:ident $(($metal:ident))? $of_it:literal)*) => {
        Recipe {
            group: Group::$group,
            makes: (Item::Block(Block::$made), $count),
            needs: &[(One(Item::Block(Block::$planks)), $n) $(, (One(Item::$item $((Metal::$metal))?), $of_it))*],
        }
    };
    (
        $group:ident $count:literal [$spruce:ident $pine:ident $larch:ident $birch:ident $dead:ident]:
        planks $n:literal $(, $item:ident $(($metal:ident))? $of_it:literal)?
    ) => {
        [
            of_each_wood!($group $count, $spruce, Planks $n $(, $item $(($metal))? $of_it)?),
            of_each_wood!($group $count, $pine, PinePlanks $n $(, $item $(($metal))? $of_it)?),
            of_each_wood!($group $count, $larch, LarchPlanks $n $(, $item $(($metal))? $of_it)?),
            of_each_wood!($group $count, $birch, BirchPlanks $n $(, $item $(($metal))? $of_it)?),
            of_each_wood!($group $count, $dead, DeadPlanks $n $(, $item $(($metal))? $of_it)?),
        ]
    };
    ($group:ident $count:literal [$spruce:ident $pine:ident $larch:ident $birch:ident $dead:ident]: shingles $n:literal) => {
        [
            of_each_wood!($group $count, $spruce, Shingles $n),
            of_each_wood!($group $count, $pine, PineShingles $n),
            of_each_wood!($group $count, $larch, LarchShingles $n),
            of_each_wood!($group $count, $birch, BirchShingles $n),
            of_each_wood!($group $count, $dead, DeadShingles $n),
        ]
    };
}

/// Noodles of the eggs of each bird, and of dragons.
macro_rules! noodles {
    ($($of:ident)*) => {
        [$(Recipe {
            group: Group::Food,
            makes: (Item::Noodles(EggOf::$of, Noodles::Raw), 1),
            needs: &[(One(Item::Egg(EggOf::$of)), 1), (One(Item::Flour), 1)],
        }),*]
    };
}

const NOODLES: [Recipe; EggOf::ALL.len()] = noodles!(Songbird Jay Grouse Goose Owl Eagle Dragon);

/// Each takes as much salt, however big it is.
macro_rules! salted {
    ($($raw:expr => $salted:expr),* $(,)?) => {
        &[$(Recipe { group: Group::Food, makes: ($salted, 1), needs: &[(One($raw), 1), (One(Item::Salt), 1)] }),*]
    };
}

/// The same as `Item::salted` says.
const SALTED: &[Recipe] = {
    use crate::Piece::{Large, Medium, Small, Tiny};
    use Cure::{Raw, Salted};
    use Meat::{Fish, Game};
    salted!(
        Item::Meat(Game(Tiny), Raw) => Item::Meat(Game(Tiny), Salted),
        Item::Meat(Game(Small), Raw) => Item::Meat(Game(Small), Salted),
        Item::Meat(Game(Medium), Raw) => Item::Meat(Game(Medium), Salted),
        Item::Meat(Game(Large), Raw) => Item::Meat(Game(Large), Salted),
        Item::Meat(Fish(Tiny), Raw) => Item::Meat(Fish(Tiny), Salted),
        Item::Meat(Fish(Small), Raw) => Item::Meat(Fish(Small), Salted),
        Item::Meat(Fish(Medium), Raw) => Item::Meat(Fish(Medium), Salted),
        Item::Meat(Fish(Large), Raw) => Item::Meat(Fish(Large), Salted),
        Item::Mushroom => Item::SaltedMushroom,
        Item::Cabbage => Item::Sauerkraut,
    )
};

const WOODEN: [[Recipe; Wood::ALL.len()]; 18] = [
    of_each_wood!(Building 4 [Stairs PineStairs LarchStairs BirchStairs DeadStairs]: planks 3),
    of_each_wood!(Building 2 [Slab PineSlab LarchSlab BirchSlab DeadSlab]: planks 1),
    of_each_wood!(Building 1 [Door PineDoor LarchDoor BirchDoor DeadDoor]: planks 3),
    of_each_wood!(Building 1 [Trapdoor PineTrapdoor LarchTrapdoor BirchTrapdoor DeadTrapdoor]: planks 2),
    of_each_wood!(Building 1 [Flap PineFlap LarchFlap BirchFlap DeadFlap]: planks 2, Rawhide 1),
    of_each_wood!(Building 1 [Window PineWindow LarchWindow BirchWindow DeadWindow]: planks 2, Rawhide 1),
    of_each_wood!(Building 3 [Ladder PineLadder LarchLadder BirchLadder DeadLadder]: planks 3, Fiber 3),
    of_each_wood!(Building 2 [Fence PineFence LarchFence BirchFence DeadFence]: planks 1, Stick 2),
    of_each_wood!(Building 1 [Gate PineGate LarchGate BirchGate DeadGate]: planks 2, Stick 2),
    of_each_wood!(Home 1 [Crate PineCrate LarchCrate BirchCrate DeadCrate]: planks 4, Stick 2),
    of_each_wood!(Home 1 [Chest PineChest LarchChest BirchChest DeadChest]: planks 6, Fiber 4),
    of_each_wood!(Home 1 [IronBoundCrate PineIronBoundCrate LarchIronBoundCrate BirchIronBoundCrate DeadIronBoundCrate]: planks 4, Ingot(Iron) 2),
    of_each_wood!(Home 1 [IronBoundChest PineIronBoundChest LarchIronBoundChest BirchIronBoundChest DeadIronBoundChest]: planks 4, Ingot(Iron) 2),
    of_each_wood!(Home 1 [Table PineTable LarchTable BirchTable DeadTable]: planks 2, Stick 4),
    of_each_wood!(Home 1 [Shelf PineShelf LarchShelf BirchShelf DeadShelf]: planks 2, Stick 2),
    of_each_wood!(Home 1 [Rack PineRack LarchRack BirchRack DeadRack]: planks 2, Fiber 2),
    of_each_wood!(Home 1 [Chair PineChair LarchChair BirchChair DeadChair]: planks 2, Stick 2),
    of_each_wood!(Home 2 [Sign PineSign LarchSign BirchSign DeadSign]: planks 1, Stick 1),
];

const OF_SHINGLES: [[Recipe; Wood::ALL.len()]; 2] = [
    of_each_wood!(Building 4 [ShingleStairs PineShingleStairs LarchShingleStairs BirchShingleStairs DeadShingleStairs]: shingles 3),
    of_each_wood!(Building 2 [ShingleSlab PineShingleSlab LarchShingleSlab BirchShingleSlab DeadShingleSlab]: shingles 1),
];

/// The armor of each metal.
macro_rules! armor {
    ($($metal:ident)*) => {
        [$(Recipe {
            group: Group::Clothes,
            makes: (Item::Armor(Metal::$metal), 1),
            needs: &[(One(Item::Ingot(Metal::$metal)), 5), (One(Item::Leather), 1)],
        }),*]
    };
}

const METAL_ARMOR: [Recipe; Metal::ALL.len()] = armor!(Copper Iron Steel Titanium Mystery);

/// The shields with a rim of each metal.
macro_rules! rimmed_shields {
    ($($metal:ident)*) => {
        [$(Recipe {
            group: Group::Tools,
            makes: (Item::RimmedShield(Metal::$metal), 1),
            needs: &[(Any(&PLANKS), 4), (One(Item::Stick), 1), (One(Item::Ingot(Metal::$metal)), 2)],
        }),*]
    };
}

const RIMMED_SHIELDS: [Recipe; Metal::ALL.len()] = rimmed_shields!(Copper Iron Steel Titanium Mystery);

pub const RECIPES: &[Recipe] = &{
    let parts = [
        PLANKS_FROM_LOGS,
        WOODEN.as_flattened(),
        SHINGLES_FROM_LOGS,
        OF_SHINGLES.as_flattened(),
        SIMPLE,
        METAL_TOOLS.as_flattened(),
        &METAL_ARMOR,
        &RIMMED_SHIELDS,
        &NOODLES,
        SALTED,
    ];
    const COUNT: usize = PLANKS_FROM_LOGS.len()
        + WOODEN.as_flattened().len()
        + SHINGLES_FROM_LOGS.len()
        + OF_SHINGLES.as_flattened().len()
        + SIMPLE.len()
        + METAL_TOOLS.as_flattened().len()
        + METAL_ARMOR.len()
        + RIMMED_SHIELDS.len()
        + NOODLES.len()
        + SALTED.len();
    let mut all = [SIMPLE[0]; COUNT];
    let (mut i, mut part) = (0, 0);
    while part < parts.len() {
        let mut j = 0;
        while j < parts[part].len() {
            all[i] = parts[part][j];
            (i, j) = (i + 1, j + 1);
        }
        part += 1;
    }
    all
};

/// All but planks and shingles, what comes in each kind of them, and the tools, armor and shields of metal.
const SIMPLE: &[Recipe] = &[
    Recipe { group: Group::Tools, makes: (Item::Stick, 2), needs: &[(Any(&PLANKS), 1)] },
    Recipe { group: Group::Tools, makes: (Item::Fiber, 1), needs: &[(One(Item::Reeds), 1)] },
    // By scraping the hair off.
    Recipe { group: Group::Tools, makes: (Item::Hide, 1), needs: &[(One(Item::Fur), 1)] },
    Recipe { group: Group::Tools, makes: (Item::Rock, 4), needs: &[(Any(&STONES), 1)] },
    Recipe { group: Group::Tools, makes: (Item::Rock, 1), needs: &[(One(Item::Block(Block::Gravel)), 1)] },
    Recipe {
        group: Group::Tools,
        makes: (Item::Hatchet, 1),
        needs: &[(One(Item::Stick), 2), (One(Item::Fiber), 3), (One(Item::Rock), 2)],
    },
    Recipe {
        group: Group::Tools,
        makes: (Item::Shovel, 1),
        needs: &[(One(Item::Stick), 2), (One(Item::Fiber), 3), (One(Item::Rock), 2)],
    },
    Recipe {
        group: Group::Tools,
        makes: (Item::Hoe, 1),
        needs: &[(One(Item::Stick), 2), (One(Item::Fiber), 3), (One(Item::Rock), 2)],
    },
    Recipe {
        group: Group::Tools,
        makes: (Item::Pick, 1),
        needs: &[(One(Item::Stick), 2), (One(Item::Fiber), 3), (One(Item::Rock), 4)],
    },
    Recipe {
        group: Group::Home,
        makes: (Item::Block(Block::Campfire), 1),
        needs: &[(One(Item::Rock), 4), (One(Item::Stick), 3)],
    },
    Recipe {
        group: Group::Building,
        makes: (Item::Block(Block::PackedSnow), 1),
        needs: &[(One(Item::Block(Block::Snow1)), 8)],
    },
    Recipe { group: Group::Tools, makes: (TORCH, 1), needs: &[(One(Item::BirchBark), 1), (One(Item::Stick), 1)] },
    Recipe { group: Group::Tools, makes: (CANDLE, 6), needs: &[(One(Item::Wax), 1), (One(Item::Linen), 1)] },
    Recipe { group: Group::Tools, makes: (TALLOW_CANDLE, 6), needs: &[(One(Item::Fat), 1), (One(Item::Linen), 1)] },
    Recipe { group: Group::Tools, makes: (Item::Spear, 1), needs: &[(One(Item::Stick), 3), (One(Item::Rock), 1)] },
    Recipe {
        group: Group::Tools,
        makes: (Item::ToothSpear, 1),
        needs: &[(One(Item::Stick), 3), (One(Item::Block(Block::DragonTooth)), 1)],
    },
    Recipe {
        group: Group::Tools,
        makes: (Item::Knife, 1),
        needs: &[(One(Item::Stick), 1), (One(Item::Fiber), 1), (One(Item::Rock), 1)],
    },
    Recipe {
        group: Group::Tools,
        makes: (Item::Shield, 1),
        needs: &[(Any(&PLANKS), 4), (One(Item::Stick), 1), (One(Item::Fiber), 4)],
    },
    Recipe { group: Group::Tools, makes: (Item::Bow, 1), needs: &[(One(Item::Stick), 3), (One(Item::Rawhide), 1)] },
    Recipe {
        group: Group::Tools,
        makes: (Item::Arrow, 4),
        needs: &[(One(Item::Rock), 1), (One(Item::Stick), 1), (One(Item::Feather), 1)],
    },
    Recipe {
        group: Group::Tools,
        makes: (Item::FishingRod, 1),
        needs: &[(One(Item::Stick), 2), (One(Item::Fiber), 4)],
    },
    Recipe {
        group: Group::Tools,
        makes: (Item::Sled, 1),
        needs: &[(Any(&PLANKS), 4), (One(Item::Stick), 6), (One(Item::Fiber), 6)],
    },
    Recipe {
        group: Group::Tools,
        makes: (Item::BigSled, 1),
        needs: &[(Any(&PLANKS), 8), (One(Item::Stick), 10), (One(Item::Fiber), 10)],
    },
    Recipe {
        group: Group::Tools,
        makes: (Item::Saddle, 1),
        needs: &[(One(Item::Leather), 4), (One(Item::Stick), 2), (One(Item::Fiber), 2)],
    },
    Recipe {
        group: Group::Tools,
        makes: (Item::Cart, 1),
        needs: &[(Any(&PLANKS), 6), (One(Item::Ingot(Metal::Copper)), 2)],
    },
    // The engine that goes in it is made by itself.
    Recipe {
        group: Group::Tools,
        makes: (Item::EngineCar, 1),
        needs: &[(Any(&PLANKS), 6), (One(Item::Ingot(Metal::Steel)), 6)],
    },
    Recipe {
        group: Group::Tools,
        makes: (Item::TrainCar, 1),
        needs: &[(Any(&PLANKS), 10), (One(Item::Ingot(Metal::Steel)), 2)],
    },
    Recipe {
        group: Group::Building,
        makes: (Item::Block(Block::Rails), 4),
        needs: &[(Any(&PLANKS), 2), (One(Item::Stick), 4)],
    },
    Recipe {
        group: Group::Building,
        makes: (Item::Block(Block::CopperRails), 4),
        needs: &[(One(Item::Ingot(Metal::Copper)), 1), (One(Item::Stick), 4)],
    },
    Recipe {
        group: Group::Building,
        makes: (Item::Block(Block::IronRails), 4),
        needs: &[(One(Item::Ingot(Metal::Iron)), 1), (One(Item::Stick), 4)],
    },
    Recipe {
        group: Group::Building,
        makes: (Item::Block(Block::SteelRails), 4),
        needs: &[(One(Item::Ingot(Metal::Steel)), 1), (One(Item::Stick), 4)],
    },
    Recipe { group: Group::Building, makes: (Item::Block(Block::Axle), 4), needs: &[(Any(&THICK_LOGS), 1)] },
    Recipe {
        group: Group::Building,
        makes: (Item::Block(Block::WaterWheel), 1),
        needs: &[(Any(&PLANKS), 8), (One(Item::Stick), 8), (One(Item::Ingot(Metal::Iron)), 1)],
    },
    Recipe {
        group: Group::Building,
        makes: (Item::Block(Block::Windmill), 1),
        needs: &[(Any(&PLANKS), 6), (One(Item::Stick), 8), (One(Item::Linen), 4), (One(Item::Ingot(Metal::Iron)), 1)],
    },
    Recipe {
        group: Group::Building,
        makes: (Item::Block(Block::SmallEngine), 1),
        needs: &[(One(STEEL), 4), (One(AXLE), 1)],
    },
    Recipe {
        group: Group::Building,
        makes: (Item::Block(Block::MediumEngine), 1),
        needs: &[(One(STEEL), 10), (One(AXLE), 1)],
    },
    Recipe {
        group: Group::Building,
        makes: (Item::Block(Block::LargeEngine), 1),
        needs: &[(One(STEEL), 24), (One(AXLE), 1)],
    },
    Recipe { group: Group::Building, makes: (Item::Block(Block::ClayStairs), 4), needs: &[(One(CLAY_BRICKS), 3)] },
    Recipe { group: Group::Building, makes: (Item::Block(Block::ClaySlab), 2), needs: &[(One(CLAY_BRICKS), 1)] },
    Recipe { group: Group::Building, makes: (Item::Block(Block::ClayWall), 2), needs: &[(One(CLAY_BRICKS), 1)] },
    Recipe { group: Group::Building, makes: (Item::Block(Block::StoneStairs), 4), needs: &[(One(STONE_BRICKS), 3)] },
    Recipe { group: Group::Building, makes: (Item::Block(Block::StoneSlab), 2), needs: &[(One(STONE_BRICKS), 1)] },
    Recipe { group: Group::Building, makes: (Item::Block(Block::StoneWall), 2), needs: &[(One(STONE_BRICKS), 1)] },
    Recipe { group: Group::Building, makes: (Item::Block(Block::Thatch), 1), needs: &[(One(Item::Reeds), 3)] },
    Recipe { group: Group::Building, makes: (Item::Block(Block::ThatchStairs), 4), needs: &[(One(THATCH), 3)] },
    Recipe { group: Group::Building, makes: (Item::Block(Block::ThatchSlab), 2), needs: &[(One(THATCH), 1)] },
    Recipe {
        group: Group::Home,
        makes: (Item::Block(Block::Mill), 1),
        needs: &[(Any(&STONES), 2), (One(Item::Stick), 1)],
    },
    Recipe { group: Group::Home, makes: (Item::Block(Block::StoneChest), 1), needs: &[(Any(&STONES), 4)] },
    Recipe { group: Group::Home, makes: (Item::Block(Block::StoneCrate), 1), needs: &[(Any(&STONES), 4)] },
    Recipe {
        group: Group::Home,
        makes: (Item::Block(Block::Bellows), 1),
        needs: &[(Any(&PLANKS), 3), (One(Item::Leather), 2)],
    },
    Recipe { group: Group::Home, makes: (Item::Block(Block::Cast), 1), needs: &[(One(Item::Block(Block::Clay)), 1)] },
    Recipe { group: Group::Home, makes: (Item::Block(Block::Retort), 1), needs: &[(One(Item::Block(Block::Clay)), 2)] },
    Recipe {
        group: Group::Home,
        makes: (Item::Block(Block::ForgeDoor), 1),
        needs: &[(One(Item::Block(Block::Clay)), 1)],
    },
    Recipe { group: Group::Home, makes: (Item::UnfiredPot, 1), needs: &[(One(Item::Block(Block::Clay)), 2)] },
    Recipe { group: Group::Home, makes: (Item::Bucket, 1), needs: &[(One(Item::Ingot(Metal::Copper)), 2)] },
    Recipe { group: Group::Tools, makes: (Item::Shears, 1), needs: &[(One(Item::Ingot(Metal::Copper)), 2)] },
    Recipe {
        group: Group::Home,
        makes: (Item::Block(Block::Beehive), 1),
        needs: &[(Any(&PLANKS), 4), (One(Item::Fiber), 4)],
    },
    Recipe {
        group: Group::Home,
        makes: (Item::Block(Block::Bed), 1),
        needs: &[(Any(&PLANKS), 3), (One(Item::Fiber), 6)],
    },
    Recipe {
        group: Group::Home,
        makes: (Item::Block(Block::SmallBed), 1),
        needs: &[(Any(&PLANKS), 1), (One(Item::Fiber), 4)],
    },
    Recipe {
        group: Group::Home,
        makes: (Item::Block(Block::LargeBed), 1),
        needs: &[(Any(&PLANKS), 2), (One(Item::Fiber), 12)],
    },
    Recipe { group: Group::Home, makes: (Item::Block(Block::Rug), 2), needs: &[(One(Item::Fur), 1)] },
    Recipe { group: Group::Clothes, makes: (Item::LeatherHat, 1), needs: &[(One(Item::Leather), 1)] },
    Recipe { group: Group::Clothes, makes: (Item::LeatherCoat, 1), needs: &[(One(Item::Leather), 3)] },
    Recipe { group: Group::Clothes, makes: (Item::LeatherTrousers, 1), needs: &[(One(Item::Leather), 2)] },
    Recipe { group: Group::Clothes, makes: (Item::LeatherBoots, 1), needs: &[(One(Item::Leather), 1)] },
    Recipe { group: Group::Clothes, makes: (Item::Linen, 1), needs: &[(One(Item::Flax), 2)] },
    Recipe { group: Group::Clothes, makes: (Item::LinenHat, 1), needs: &[(One(Item::Linen), 1)] },
    Recipe { group: Group::Clothes, makes: (Item::LinenShirt, 1), needs: &[(One(Item::Linen), 3)] },
    Recipe { group: Group::Clothes, makes: (Item::LinenTrousers, 1), needs: &[(One(Item::Linen), 2)] },
    Recipe { group: Group::Clothes, makes: (Item::LinenShoes, 1), needs: &[(One(Item::Linen), 1)] },
    Recipe { group: Group::Clothes, makes: (Item::WoolHat, 1), needs: &[(One(Item::Wool), 1)] },
    Recipe { group: Group::Clothes, makes: (Item::WoolSweater, 1), needs: &[(One(Item::Wool), 3)] },
    Recipe { group: Group::Clothes, makes: (Item::WoolTrousers, 1), needs: &[(One(Item::Wool), 2)] },
    Recipe { group: Group::Clothes, makes: (Item::FeltBoots, 1), needs: &[(One(Item::Wool), 1)] },
    Recipe { group: Group::Clothes, makes: (Item::FurHat, 1), needs: &[(One(Item::Fur), 1)] },
    Recipe { group: Group::Clothes, makes: (Item::FurCoat, 1), needs: &[(One(Item::Fur), 3)] },
    Recipe { group: Group::Clothes, makes: (Item::FurTrousers, 1), needs: &[(One(Item::Fur), 2)] },
    Recipe { group: Group::Clothes, makes: (Item::FurBoots, 1), needs: &[(One(Item::Fur), 1)] },
    Recipe { group: Group::Clothes, makes: (Item::Skis, 1), needs: &[(Any(&PLANKS), 2), (One(Item::Fiber), 4)] },
    Recipe { group: Group::Boats, makes: (Item::Keel, 2), needs: &[(Any(&THICK_LOGS), 1)] },
    Recipe { group: Group::Boats, makes: (Item::Ribs, 1), needs: &[(One(Item::Stick), 3), (One(Item::Fiber), 1)] },
    Recipe { group: Group::Boats, makes: (Item::HidePanel, 2), needs: &[(One(Item::Hide), 1), (One(Item::Fiber), 2)] },
    Recipe { group: Group::Boats, makes: (Item::WoodPanel, 1), needs: &[(Any(&PLANKS), 1), (One(Item::Fiber), 1)] },
    Recipe { group: Group::Boats, makes: (Item::Seat, 1), needs: &[(Any(&PLANKS), 1), (One(Item::Stick), 2)] },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DAY;

    #[test]
    fn all_that_can_be_salted_has_a_recipe() {
        let can_be = Item::all().filter_map(|item| Some((item, item.salted()?))).collect::<Vec<_>>();
        for &(item, salted) in &can_be {
            let recipe = RECIPES.iter().find(|r| r.makes == (salted, 1)).expect("there's one");
            assert_eq!(recipe.needs, [(One(item), 1), (One(Item::Salt), 1)]);
        }
        assert_eq!(can_be.len(), SALTED.len());
    }

    #[test]
    fn a_fire_of_four_logs_or_as_much_in_sticks_lasts_a_night() {
        let lasts = |item: Item, count: f32| f64::from(item.fuel().unwrap() * count);
        let logs = lasts(Item::Block(Block::SpruceLog), 4.0);
        assert!(logs >= DAY / 2.0 && lasts(Item::Stick, 32.0) == logs, "{logs}");
    }
}
