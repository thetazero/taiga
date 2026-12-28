//! What carrying things does to the player. Everything weighs as much as it does in what's built. However much it is, it
//! can be carried, but it's harder the more it is.

use crate::animals::Kind;
use crate::stress::LAYER;
use crate::{Block, Inventory, Item, RECIPES, Sim};

/// What's carried without noticing. The weight of planks is 1.
const LIGHT: f32 = 12.0;
/// How much more than that halves the player's speed.
const HALVES_SPEED: f32 = 60.0;
/// How many times what a person can pull a grown deer does, and a moose.
const DEER_PULLS: f32 = 5.0;
const MOOSE_PULLS: f32 = 12.5;
/// How much more makes walking take as much more food as living does.
const HUNGER: f32 = 40.0;
/// How much more makes them sink another layer into snow, and the most layers that does: no more than what's walked up.
const SINKS: f32 = 20.0;
const DEEPEST: u8 = 4;
const INGOT: f32 = 0.2;
/// What wood, stone and reeds are cut up into, rather than put together from. They have weights of their own, which
/// everything that's made of them adds up from.
fn is_material(item: Item) -> bool {
    matches!(item, Item::Stick | Item::Rock | Item::Fiber) || matches!(item, Item::Block(block) if block.is_planks())
}

impl Item {
    /// The weight of one: that of its parts, if it has any.
    pub fn weight(self) -> f32 {
        if let Some(weight) = self.parts_weigh() {
            return weight;
        }
        match self {
            // However it's put.
            Item::Block(block) if block.as_carried() != block => Item::Block(block.as_carried()).weight(),
            // Firing it changes nothing.
            Item::Block(Block::Pot) => Item::UnfiredPot.weight(),
            Item::Block(block) => match (block.own_weight(), block.snow()) {
                (_, Some((layers, _))) => f32::from(layers) * LAYER,
                // Small plants and the like.
                (0.0, None) => 0.05,
                (weight, None) => weight,
            },
            Item::Rock => 0.3,
            // Half of a block.
            Item::Coal => 0.65,
            // As a nugget makes an ingot.
            Item::Nugget(_) | Item::Ingot(_) => INGOT,
            Item::Fur | Item::Wool | Item::Fat | Item::Bone | Item::Reeds => 0.1,
            Item::Meat(meat, cure) => meat.weight(cure),
            Item::Rawhide | Item::Leather | Item::Salt | Item::Flatbread | Item::Rotten => 0.05,
            Item::Dough | Item::Honey | Item::Cheese => 0.05,
            Item::Milk(vessel) => vessel.empty().weight() + 0.2 * vessel.potfuls() as f32,
            Item::Cabbage | Item::Sauerkraut => 0.1,
            Item::Turnip | Item::RoastTurnip => 0.05,
            Item::Stick | Item::Charcoal => 0.05,
            Item::Berries(_)
            | Item::Mushroom
            | Item::SmokedMushroom
            | Item::SaltedMushroom
            | Item::Grain
            | Item::Cone => 0.02,
            Item::Flour => 0.02,
            Item::Egg | Item::RoastEgg | Item::Wax => 0.02,
            Item::DragonEgg | Item::RoastDragonEgg => 3.0,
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
            // `parts_weigh` knows the rest.
            _ => unreachable!("{self:?} isn't made of anything, and has no weight"),
        }
    }

    /// The weight of what it's made of, if it's put together from other things.
    fn parts_weigh(self) -> Option<f32> {
        let recipe = RECIPES.iter().find(|r| r.makes.0 == self && !is_material(self))?;
        let parts: f32 = recipe.needs.iter().map(|(need, n)| need.items()[0].weight() * *n as f32).sum();
        Some(parts / recipe.makes.1 as f32)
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
}

impl Sim {
    /// How much of the player's speed what they carry and pull takes, 0 to 1.
    pub fn slows(&self) -> f32 {
        1.0 - speed(self.inventory.load() + self.player.pull)
    }
}

/// How much of a weight is too much to not notice.
fn too_heavy(weight: f32) -> f32 {
    (weight - LIGHT).max(0.0)
}

/// What's left of the player's speed with a load, 0 to 1.
pub(crate) fn speed(load: f32) -> f32 {
    1.0 / (1.0 + load / HALVES_SPEED)
}

/// The same of an animal's that pulls something this heavy.
pub(crate) fn hauling_speed(kind: Kind, pull: f32) -> f32 {
    speed(pull / if kind == Kind::Moose { MOOSE_PULLS } else { DEER_PULLS })
}

/// How much food walking with a load takes, compared to just living.
pub(crate) fn effort(load: f32) -> f32 {
    load / HUNGER
}

/// How many more layers of snow a load makes the player sink into.
pub(crate) fn sinks(load: f32) -> u8 {
    ((load / SINKS) as u8).min(DEEPEST)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_moose_hauls_what_a_deer_hardly_can() {
        let [deer, moose] = [Kind::Deer, Kind::Moose].map(|kind| [20.0, 200.0].map(|pull| hauling_speed(kind, pull)));
        assert!(moose[0] >= deer[0] && moose[1] > 1.3 * deer[1], "{moose:?} {deer:?}");
    }

    /// Of someone who carries this many logs.
    fn load(logs: u32) -> f32 {
        let mut inventory = Inventory::default();
        inventory.add(Item::Block(Block::SpruceLog), logs);
        let load = inventory.load();
        assert!(inventory.unnoticed() == 1.0 || load == 0.0);
        load
    }

    #[test]
    fn the_more_the_slower_but_never_stuck() {
        // A few, a third of the walls of a small house, a lot more, and a crazy amount.
        let left = [2, 14, 60, 600].map(|logs| speed(load(logs)));
        assert_eq!(left[0], 1.0, "a few make no difference");
        assert!((0.5..0.8).contains(&left[1]) && left[2] < 0.3 && left[3] > 0.01, "{left:?}");
    }

    #[test]
    fn only_what_is_noticed_makes_hungry() {
        assert_eq!([0, 2].map(|logs| effort(load(logs))), [0.0; 2]);
        // Living takes 1 by itself, so hauling this makes more than 3 times as hungry.
        assert!(effort(load(60)) > 2.0);
    }

    #[test]
    fn heavy_loads_sink_deeper_into_loose_snow() {
        for snow in [Block::Snow6, Block::Snow] {
            let [light, heavy] = [0, 60].map(|logs| snow.standing_height_with(sinks(load(logs))));
            assert!(heavy > 0.0 && heavy < light - 0.1, "{snow:?}: {heavy}, {light}");
        }
    }

    #[test]
    fn what_is_made_weighs_what_its_parts_do() {
        for recipe in RECIPES.iter().filter(|r| !is_material(r.makes.0)) {
            let (item, count) = recipe.makes;
            for i in 0..recipe.needs.iter().map(|(need, _)| need.items().len()).max().unwrap() {
                let part = |need: &crate::Need| need.items()[i.min(need.items().len() - 1)].weight();
                let parts: f32 = recipe.needs.iter().map(|(need, n)| part(need) * *n as f32).sum();
                assert!((item.weight() * count as f32 - parts).abs() < 0.001, "{item:?}");
            }
        }
        // 4 planks, 6 sticks and 6 fiber.
        assert!((Item::Sled.weight() - 4.36).abs() < 0.001);
    }

    #[test]
    fn logs_weigh_what_their_planks_do() {
        let is_planks = |item: Item| matches!(item, Item::Block(block) if block.is_planks());
        for recipe in RECIPES.iter().filter(|r| is_planks(r.makes.0)) {
            let planks = recipe.makes.0;
            for log in recipe.needs[0].0.items() {
                assert_eq!(log.weight(), planks.weight() * recipe.makes.1 as f32, "{log:?}");
            }
        }
    }

    #[test]
    fn everything_has_a_weight() {
        for item in Item::all().filter(|&i| i != Item::Block(Block::Air)) {
            assert!(item.weight() > 0.0, "{item:?}");
        }
    }

    #[test]
    fn it_weighs_the_same_put_down() {
        let parts = |block: Block| if block.is_door() || block.bed().is_some() { 2.0 } else { 1.0 };
        for &block in Block::ALL.iter().filter(|b| b.holds() && b.snow().is_none()) {
            let item = Item::Block(block.as_carried());
            assert!((block.weight() * parts(block) - item.weight()).abs() < 0.001, "{block:?}");
        }
    }
}
