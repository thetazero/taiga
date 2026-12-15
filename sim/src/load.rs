//! What carrying things does to the player. Everything weighs as much as it does in what's built. However much it is, it
//! can be carried, but it's harder the more it is.

use crate::structure::LAYER;
use crate::{Block, Cure, Inventory, Item, Sim};

/// What's carried without noticing. The weight of planks is 1.
const LIGHT: f32 = 12.0;
/// How much more than that halves the player's speed.
const HALVES_SPEED: f32 = 60.0;
/// How many times what a person can pull a grown deer does.
const DEER_PULLS: f32 = 5.0;
/// How much more makes walking take as much more food as living does.
const HUNGER: f32 = 40.0;
/// How much more makes them sink another layer into snow, and the most layers that does: no more than what's walked up.
const SINKS: f32 = 20.0;
const DEEPEST: u8 = 4;
const INGOT: f32 = 0.2;

impl Item {
    /// The weight of one.
    pub fn weight(self) -> f32 {
        match self {
            // Both halves.
            Item::Block(block @ (Block::Door | Block::Bed)) => 2.0 * block.weight(),
            Item::Block(Block::Campfire) => 4.0 * Item::Rock.weight() + 3.0 * Item::Stick.weight(),
            Item::Block(block) if block.torch().is_some() => 0.1,
            Item::Block(Block::Rails) => 0.6,
            Item::Block(block) => match (block.weight(), block.snow()) {
                (_, Some((layers, _))) => f32::from(layers) * LAYER,
                // Small plants and the like.
                (0.0, None) => 0.05,
                (weight, None) => weight,
            },
            Item::Rock => 0.3,
            Item::Hatchet | Item::Shovel | Item::Hoe => 0.7,
            Item::Pick => 1.3,
            Item::Spear => 0.5,
            // As a nugget makes an ingot. Metal tools are no heavier than those of stone.
            Item::Nugget(_) | Item::Ingot(_) => INGOT,
            Item::Tool(tool, _) => tool.ingots() as f32 * INGOT + tool.sticks() as f32 * Item::Stick.weight(),
            Item::FishingRod | Item::Bow => 0.15,
            Item::Sled => 5.0,
            Item::Cart => 7.0,
            Item::Keel | Item::Seat => 0.5,
            Item::Ribs => 0.2,
            Item::HidePanel => 0.05,
            Item::WoodPanel => 1.0,
            Item::Hide | Item::Fur | Item::Meat(_, Cure::Raw | Cure::Roast | Cure::Salted) => 0.1,
            Item::Meat(..) | Item::Rawhide | Item::Leather | Item::Salt | Item::Flatbread | Item::Rotten => 0.05,
            Item::Dough | Item::Honey | Item::Cheese => 0.05,
            Item::UnfiredPot => 0.3,
            Item::Bucket => 2.0 * INGOT,
            Item::Milk(vessel) => vessel.empty().weight() + 0.2 * vessel.potfuls() as f32,
            // As much as the leather or fur that it's made of.
            Item::FurHat | Item::FurBoots => 0.1,
            Item::FurTrousers => 0.2,
            Item::FurCoat => 0.3,
            Item::LeatherHat | Item::LeatherBoots => 0.05,
            Item::LeatherTrousers => 0.1,
            Item::LeatherCoat => 0.15,
            Item::LinenHat | Item::LinenShoes | Item::Linen => 0.02,
            Item::LinenTrousers => 0.04,
            Item::LinenShirt => 0.06,
            Item::Cabbage | Item::Sauerkraut => 0.1,
            Item::Turnip | Item::RoastTurnip => 0.05,
            Item::Stick | Item::Arrow | Item::Charcoal => 0.05,
            Item::Berries(_) | Item::Mushroom | Item::SmokedMushroom | Item::SaltedMushroom | Item::Grain => 0.02,
            Item::Flour => 0.02,
            Item::Egg | Item::RoastEgg => 0.02,
            Item::Feather
            | Item::DriedMushroom
            | Item::DriedBerries(_)
            | Item::Flax
            | Item::TurnipSeeds
            | Item::CabbageSeeds
            | Item::FlaxSeeds
            | Item::DriedGrain
            | Item::Fiber
            | Item::BirchBark => 0.01,
        }
    }
}

impl Inventory {
    /// The weight of everything in it.
    pub fn weight(&self) -> f32 {
        let bait = self.bait.iter().flatten().map(|(item, batch)| (*item, batch.count));
        self.slots().iter().flatten().copied().chain(bait).map(|(item, count)| item.weight() * count as f32).sum()
    }

    /// How much of that is too much to not notice.
    pub(crate) fn load(&self) -> f32 {
        too_heavy(self.weight())
    }

    /// How much is carried of what can be without noticing, 0 to 1.
    pub fn unnoticed(&self) -> f32 {
        (self.weight() / LIGHT).min(1.0)
    }

    /// How much of the player's speed the rest takes, 0 to 1.
    pub fn slows(&self) -> f32 {
        1.0 - speed(self.load())
    }
}

impl Sim {
    /// How much of the player's speed what they carry and pull takes, 0 to 1.
    pub fn slows(&self) -> f32 {
        1.0 - speed(self.inventory.load() + self.player.pull)
    }
}

/// How much of a weight is too much to not notice.
pub(crate) fn too_heavy(weight: f32) -> f32 {
    (weight - LIGHT).max(0.0)
}

/// What's left of the player's speed with a load, 0 to 1.
pub(crate) fn speed(load: f32) -> f32 {
    1.0 / (1.0 + load / HALVES_SPEED)
}

/// The same of a deer's that pulls something this heavy.
pub(crate) fn deer_speed(pull: f32) -> f32 {
    speed(pull / DEER_PULLS)
}

/// How much food walking with a load takes, compared to just living.
pub(crate) fn effort(load: f32) -> f32 {
    load / HUNGER
}

/// How many more layers of snow a load makes the player sink into.
pub(crate) fn sinks(load: f32) -> u8 {
    ((load / SINKS) as u8).min(DEEPEST)
}
