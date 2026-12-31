//! Water in a pot, which a campfire under it heats. Whatever is in boiling water cooks: see `Item::boiled`.

use crate::passing::{AIR_RESISTANCE, WATER_MASS, passes};
use crate::{Item, Noodles};

/// How hot water has to be to boil, in degrees. It gets no hotter.
pub const BOILS: f32 = 100.0;
/// How warm what's put in it is, and snow that has just melted.
const COLD: f32 = 0.0;
/// The weight of the water in a pot. That of planks is 1.
pub const WATER_WEIGHS: f32 = 0.2;
/// How many things fit in it.
pub const POT_HOLDS: u32 = 10;
/// Heat it takes to warm the water by a degree. A block of water weighs 1.
const MASS: f32 = WATER_WEIGHS * WATER_MASS;
/// Water that's this close to as warm as the air, in degrees, is as warm as that.
const ALIKE: f32 = 1.0;

/// How warm water is after a while, with a fire under it that's this hot, if there's one. The fire heats it from below, and it
/// loses heat to the air over it. A campfire boils it in about half a minute, coals in longer.
pub fn after(water: f32, fire: Option<f32>, air: f32, seconds: f32) -> f32 {
    let face = passes(AIR_RESISTANCE, 0.0);
    let (faces, settles) = fire.map_or((1.0, air), |fire| (2.0, (fire + air) / 2.0));
    (settles + (water - settles) * (-faces * face / MASS * seconds).exp()).min(BOILS)
}

/// How warm water is once something of this weight is put in it.
pub fn with(water: f32, weight: f32) -> f32 {
    COLD + (water - COLD) * WATER_WEIGHS / (WATER_WEIGHS + weight)
}

pub fn is_as_warm_as(water: f32, air: f32) -> bool {
    (water - air).abs() < ALIKE
}

impl Item {
    /// What it becomes in boiling water, if that changes it: what becomes of food in a fire, and noodles are done.
    pub fn boiled(self) -> Option<Self> {
        match self {
            Item::Noodles(_, Noodles::Boiled) => None,
            Item::Noodles(of, _) => Some(Item::Noodles(of, Noodles::Boiled)),
            _ => self.roasted().filter(|_| self.is_boilable()),
        }
    }

    /// Whether it can be put in a pot of water: food that wouldn't dissolve in it.
    pub fn is_boilable(self) -> bool {
        self.keeps().is_some() && !self.is_loose()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::embers::settled;
    use crate::{Block, Cure, EggOf, FIRE_HEAT, Meat, Piece};

    /// How many seconds it takes until it boils, where the air is this warm, if it does within 5 minutes.
    fn boils_after(burns: Block, air: f32) -> Option<u32> {
        let fire = settled(burns.fire() * FIRE_HEAT, air);
        let mut water = 0.0;
        (1..=300).find(|_| {
            water = after(water, Some(fire), air, 1.0);
            water >= BOILS
        })
    }

    #[test]
    fn a_campfire_boils_water_in_under_a_minute_also_in_the_cold() {
        for air in [-30.0, 0.0, 20.0] {
            let seconds = boils_after(Block::LitCampfire, air).expect("it boils");
            assert!((20..60).contains(&seconds), "{seconds} s at {air}");
        }
        let [fire, coals] = [Block::LitCampfire, Block::Coals].map(|burns| boils_after(burns, 0.0).unwrap_or(u32::MAX));
        assert!(coals > fire * 3 / 2, "{coals} s over coals");
    }

    #[test]
    fn it_cools_down_without_a_fire_and_with_something_cold_in_it() {
        assert!(after(BOILS, None, 10.0, 60.0) < 80.0);
        assert!((after(BOILS, None, 10.0, 3000.0) - 10.0).abs() < 0.1);
        assert!(with(BOILS, 0.05) < BOILS && with(BOILS, 0.5) < with(BOILS, 0.05));
    }

    #[test]
    fn boiling_cooks_what_a_fire_does_of_food_but_not_dried_meat() {
        let meat = |cure| Item::Meat(Meat::Game(Piece::Small), cure);
        assert_eq!(meat(Cure::Raw).boiled(), Some(meat(Cure::Roast)));
        assert_eq!(Item::Egg(EggOf::Goose).boiled(), Some(Item::RoastEgg(EggOf::Goose)));
        assert_eq!(Item::Turnip.boiled(), Some(Item::RoastTurnip));
        assert_eq!(
            [meat(Cure::Dried), Item::Dough, Item::Block(Block::Clay), Item::Mushroom].map(Item::boiled),
            [None; 4]
        );
        // It can be put in, but stays as it is.
        assert!(meat(Cure::Dried).is_boilable() && !Item::Flour.is_boilable() && !Item::Hide.is_boilable());
    }
}
