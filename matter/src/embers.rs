//! How hot a campfire is. What burns in it heats it, and it gives that off to the air, and by glowing: the more, the hotter it
//! is. So blowing on it makes it hotter, and in hot air it's hotter than in the cold.

use crate::FIRE_HEAT;

/// How hot one gets that nothing blows on, where the air is at 0°C, in degrees. It then gives off half of its heat by glowing.
const HOT: f32 = 600.0;
/// Heat it takes to warm one by a degree. It's nearly as hot as it gets, or as cold, after half a minute.
const MASS: f32 = 20.0;
/// What passes to the air per degree that it's hotter than that, per second.
const TO_AIR: f32 = 0.5 * FIRE_HEAT / HOT;
const KELVIN: f32 = 273.15;
/// The longest step that's taken at once, in seconds.
const STEP: f32 = 0.1;

/// The heat that a fire gives off, per second.
#[derive(Clone, Copy, Debug)]
pub struct Gives {
    pub to_air: f32,
    pub glow: f32,
}

impl Gives {
    pub fn all(self) -> f32 {
        self.to_air + self.glow
    }
}

/// What a black body of the size of a fire would glow, by the fourth power of how hot it is, next to one that's `HOT`.
fn glow(temperature: f32) -> f32 {
    let to_fourth = |t: f32| ((t + KELVIN) / (HOT + KELVIN)).powi(4);
    0.5 * FIRE_HEAT * to_fourth(temperature) / (1.0 - to_fourth(0.0))
}

/// What a fire gives off that's this hot. What's around it glows back at it, about as hot as the air. If that's hotter than the
/// fire, it gives off nothing until it's as hot.
pub fn gives(temperature: f32, air: f32) -> Gives {
    let hotter = temperature.max(air);
    Gives { to_air: TO_AIR * (hotter - air), glow: glow(hotter) - glow(air) }
}

/// How hot a fire is after a while, in which what burns heats it by so much per second.
pub fn after(mut temperature: f32, burns: f32, air: f32, seconds: f32) -> f32 {
    let steps = (seconds / STEP).ceil().max(1.0);
    for _ in 0..steps as u32 {
        temperature += (burns - gives(temperature, air).all()) / MASS * (seconds / steps);
    }
    temperature
}

/// How hot a fire is that has burned like that for long: it gives off as much as it gets.
pub fn settled(burns: f32, air: f32) -> f32 {
    let (mut low, mut high) = (air, air + burns / TO_AIR);
    for _ in 0..24 {
        let middle = (low + high) / 2.0;
        if gives(middle, air).all() < burns { low = middle } else { high = middle }
    }
    (low + high) / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Block, Metal};

    #[test]
    fn a_campfire_gets_as_hot_as_it_should_and_gives_off_all_that_burns() {
        assert!((settled(FIRE_HEAT, 0.0) - HOT).abs() < 0.5);
        for (burns, air) in [(100.0, -40.0), (FIRE_HEAT, 20.0), (4.0 * FIRE_HEAT, 1200.0)] {
            assert!((gives(settled(burns, air), air).all() / burns - 1.0).abs() < 0.01, "{burns} {air}");
        }
    }

    #[test]
    fn coals_are_colder_and_blown_on_fires_and_those_in_forges_hotter() {
        let coals = settled(Block::Coals.fire() * FIRE_HEAT, 0.0);
        let all = [50.0, coals, HOT, settled(4.0 * FIRE_HEAT, 0.0), settled(4.0 * FIRE_HEAT, 1000.0)];
        assert!(all.is_sorted_by(|a, b| a + 50.0 < *b), "{all:?}");
        assert!(all[4] > Metal::Copper.melts_at().unwrap(), "{all:?}");
    }

    #[test]
    fn fires_heat_up_and_cool_down_within_half_a_minute() {
        for (from, burns, air) in [(600.0, 4.0 * FIRE_HEAT, 0.0), (1100.0, FIRE_HEAT, 0.0), (0.0, FIRE_HEAT, 0.0)] {
            let (to, soon, later) = (settled(burns, air), after(from, burns, air, 1.0), after(from, burns, air, 30.0));
            assert!((soon - to).abs() > 0.5 * (from - to).abs(), "{from}: {soon}, {to}");
            assert!((later - to).abs() < 0.1 * (from - to).abs(), "{from}: {later}, {to}");
        }
    }

    #[test]
    fn a_fire_in_hotter_air_gives_off_nothing_until_it_is_as_hot() {
        assert_eq!(gives(500.0, 900.0).all(), 0.0);
        assert!(after(500.0, FIRE_HEAT, 900.0, 60.0) > 900.0);
    }
}
