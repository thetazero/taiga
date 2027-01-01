//! Tame sheep are shorn with copper shears, for wool. Their fleece grows back while they're well fed, which takes
//! food, and until then they get cold more easily: see `cold`. Wild ones run off, so nobody shears those.

use crate::animals::{Animal, Kind};
use crate::climate::YEAR;
use crate::sound::Material;
use crate::{DAY, Item, Sim, Sound};

/// How many pieces of wool a whole fleece is. A set of clothes takes 7, so three sheep are enough for one each year.
pub(crate) const PIECES: u32 = 3;
/// How many days a whole one takes to grow back, and how much food it takes. That's less than a year, so that one
/// that's shorn in spring has it by winter.
const GROWS_BACK: f32 = 0.6 * (YEAR / DAY) as f32;
const COSTS: f32 = 0.2;
/// It grows as long as the sheep has at least this much food in it.
const FED: f32 = 0.5;
/// Float sums fall a little short.
const ROUNDING: f32 = 1e-3;

impl Animal {
    /// Whether it's one to shear, though it may have no wool left.
    fn is_sheared(&self) -> bool {
        self.kind == Kind::Sheep && self.life.tame && !self.is_young() && !self.is_dead()
    }

    /// How many pieces of wool it would give now.
    fn wool(&self) -> u32 {
        if self.is_sheared() { ((1.0 - self.life.shorn) * PIECES as f32 + ROUNDING) as u32 } else { 0 }
    }
}

/// Let the fleeces of those that were shorn grow for this many days.
pub(crate) fn grow(all: &mut [&mut Animal], days: f32) {
    for r in all.iter_mut().filter(|r| r.life.shorn > 0.0 && r.food > FED && !r.is_dead()) {
        let grown = (days / GROWS_BACK).min(r.life.shorn);
        r.life.shorn -= grown;
        r.food -= grown * COSTS;
    }
}

impl Sim {
    /// The animal that's looked at, if it's one to shear and shears are in hand.
    pub(crate) fn to_shear(&self) -> Option<usize> {
        self.entities.me.inventory.held().filter(|item| *item == Item::Shears)?;
        self.animal_in_reach().filter(|&i| self.entities.animals[i].is_sheared())
    }

    /// Shear one to the skin, if that gives any wool. What isn't a whole piece is lost.
    pub(crate) fn shear(&mut self, i: usize) {
        let animal = &mut self.entities.animals[i];
        let (wool, at) = (animal.wool(), animal.middle());
        if wool == 0 {
            return;
        }
        animal.life.shorn = 1.0;
        self.entities.me.inventory.add(Item::Wool, wool);
        self.wear_tool(Item::Shears, 1);
        self.entities.me.hands.swing = Some(0.0);
        self.make_noise(Sound::PickUp(Material::Leaves), at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Inventory, Metal};
    use glam::Vec3;

    fn sheep(tame: bool, shorn: f32) -> Animal {
        let mut sheep = Animal::at(Kind::Sheep, Vec3::ZERO);
        (sheep.life.tame, sheep.life.shorn, sheep.food) = (tame, shorn, 0.9);
        sheep
    }

    #[test]
    fn only_tame_grown_sheep_give_wool_and_only_whole_pieces() {
        assert_eq!([0.0, 0.3, 0.6, 0.7, 1.0].map(|shorn| sheep(true, shorn).wool()), [3, 2, 1, 0, 0]);
        assert_eq!(sheep(false, 0.0).wool(), 0);
        let mut lamb = sheep(true, 0.0);
        lamb.life.age = 1.0;
        assert_eq!(lamb.wool(), 0);
        let mut deer = sheep(true, 0.0);
        deer.kind = Kind::Deer;
        assert_eq!(deer.wool(), 0);
    }

    #[test]
    fn wool_grows_back_within_a_year_if_the_sheep_is_fed() {
        for (food, grows) in [(0.95, true), (0.3, false)] {
            let mut sheep = sheep(true, 1.0);
            sheep.food = food;
            grow(&mut [&mut sheep], GROWS_BACK / 3.0);
            assert_eq!(sheep.wool(), u32::from(grows), "one that has {food}");
            assert_eq!(sheep.food < food, grows, "it takes food");
        }
        let mut fed = sheep(true, 1.0);
        for _ in 0..24 {
            fed.food = 0.9;
            grow(&mut [&mut fed], 1.0);
        }
        assert_eq!((fed.wool(), fed.life.shorn), (3, 0.0));
    }

    #[test]
    fn shears_that_wear_out_leave_an_ingot() {
        let mut inventory = Inventory::default();
        inventory.add(Item::Shears, 1);
        inventory.wear(Item::Shears, Item::Shears.durability().unwrap());
        assert_eq!([Item::Shears, Item::Ingot(Metal::Copper)].map(|item| inventory.count(item)), [0, 1]);
    }

    #[test]
    fn a_fleece_that_is_whole_takes_no_food() {
        let mut sheep = sheep(true, 0.0);
        grow(&mut [&mut sheep], 1.0);
        assert_eq!(sheep.food, 0.9);
    }
}
