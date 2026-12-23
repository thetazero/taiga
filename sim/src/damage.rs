//! Everything that takes a player's health.

use crate::Sim;
use crate::item::Inventory;
use crate::sound::Sound;
use crate::vitals::{FROZE, STARVED};

/// What kind of damage something does to a player.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Damage {
    /// Something hits, bites or stings them: armor helps against it, and wears from it.
    Physical,
    /// Armor does nothing against it, as with falls, fire, smoke, cold and hunger.
    Pure,
}

impl Damage {
    /// How much of it gets through what they wear, which that wears. Also returns whether it broke their armor.
    fn get_through(self, amount: f32, worn: &mut Inventory) -> (f32, bool) {
        match self {
            Self::Physical => worn.take_hit(amount),
            Self::Pure => (amount, false),
        }
    }
}

/// Whether they notice at once that this hurts them. Cold and hunger creep up on them.
fn is_felt(by: &str) -> bool {
    ![FROZE, STARVED].contains(&by)
}

impl Sim {
    /// Take some of the player's health, before armor. If that's too much for them, `by` is what they died of. Nothing
    /// else may take any.
    pub(crate) fn damage_player(&mut self, damage: Damage, amount: f32, by: &'static str) {
        // They died of something else already.
        if self.vitals.health <= 0.0 {
            return;
        }
        let (hurts, broke) = damage.get_through(amount, &mut self.inventory);
        if broke {
            self.make_noise(Sound::Snap, self.player.pos + glam::Vec3::Y);
        }
        self.vitals.health = (self.vitals.health - hurts).max(0.0);
        self.hurt_by = by;
        if is_felt(by) {
            self.since_hurt = 0.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item::{ARMOR, Item};
    use crate::metal::Metal;
    use crate::vitals::{BURNED, FELL};

    #[test]
    fn armor_helps_against_physical_damage_only_and_wears_only_from_that() {
        for (damage, helps) in [(Damage::Physical, true), (Damage::Pure, false)] {
            let mut worn = Inventory::default();
            worn.add(Item::Armor(Metal::Copper), 1);
            worn.send_across(0);
            let (hurts, broke) = damage.get_through(10.0, &mut worn);
            let wore = worn.condition_in(ARMOR).unwrap() < 1.0;
            assert_eq!((hurts < 10.0, wore, broke), (helps, helps, false), "{damage:?}");
            assert_eq!(damage.get_through(10.0, &mut Inventory::default()), (10.0, false), "{damage:?} without armor");
        }
    }

    #[test]
    fn cold_and_hunger_are_not_felt_at_once() {
        assert_eq!([FROZE, STARVED, BURNED, FELL].map(is_felt), [false, false, true, true]);
    }
}
