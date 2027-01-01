//! What carrying things does to the player. Everything weighs as much as it does in what's built. However much it is, it
//! can be carried, but it's harder the more it is.

use crate::{Inventory, Sim};

/// How much people can carry and pull: twice this is twice the weight for the same trouble, in all that a load does to them.
/// Animals are as many times as strong as they are.
pub(crate) const CARRIES: f32 = 1.5;
/// What's carried without noticing. The weight of planks is 1.
const LIGHT: f32 = 12.0 * CARRIES;
/// How much more than that halves the player's speed.
const HALVES_SPEED: f32 = 60.0 * CARRIES;
/// How much more makes walking take as much more food as living does.
const HUNGER: f32 = 40.0 * CARRIES;
/// How much more makes them sink another layer into snow, and the most layers that does: no more than what's walked up.
const SINKS: f32 = 20.0 * CARRIES;
const DEEPEST: u8 = 4;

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
        1.0 - speed(self.entities.me.inventory.load() + self.entities.me.player.pull)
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

/// The same of an animal's that pulls something this heavy, and is as many times as strong as a person.
pub(crate) fn hauling_speed(strength: f32, pull: f32) -> f32 {
    speed(pull / strength)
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
    use crate::{Block, Item};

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
}
