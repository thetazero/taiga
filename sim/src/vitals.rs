use crate::TICK;
use crate::animals::{KILLED_BY_BEAR, KILLED_BY_WOLVES};
use crate::bees::STUNG;
use serde::{Deserialize, Serialize};

/// Without clothes, the player warms up when it feels warmer than this, and gets colder when it doesn't.
pub const COMFORTABLE: f32 = 6.0;

/// How warm a body is, in °C.
const BODY: f32 = 37.0;
/// How much warmth a body loses for each °C that the air is colder than it, per second.
const HEAT_LOSS: f32 = 0.04;
/// How much warmth a body makes, per second: what it loses when it's just comfortable.
const BODY_HEAT: f32 = HEAT_LOSS * (BODY - COMFORTABLE);

pub(crate) const FROZE: &str = "You froze to death.";
pub(crate) const BURNED: &str = "You burned to death.";
pub(crate) const CHOKED: &str = "You choked on smoke.";
pub(crate) const SUFFOCATED: &str = "You suffocated.";
pub(crate) const FELL: &str = "You fell to your death.";
pub(crate) const CRUSHED: &str = "You were crushed.";
pub(crate) const STARVED: &str = "You starved.";

/// What the player died of, from a save or a server. If it's no longer in the game, they froze.
pub(crate) fn death_named(death: &str) -> &'static str {
    let deaths = [FROZE, BURNED, CHOKED, SUFFOCATED, STARVED, FELL, CRUSHED, KILLED_BY_WOLVES, KILLED_BY_BEAR, STUNG];
    deaths.into_iter().find(|d| *d == death).unwrap_or(FROZE)
}

/// How much health standing in a fire takes, per second.
const BURNING_HURTS: f32 = 10.0;
/// The same for having one's head in a block.
const SUFFOCATING_HURTS: f32 = 10.0;
/// The farthest fall that doesn't hurt, in blocks, and how much health each block more takes.
const SAFE_FALL: f32 = 4.0;
const FALL_HURTS: f32 = 7.0;
/// This many layers of loose snow halve that. More don't help more.
const SOFT_SNOW: u32 = 8;

/// How much health a fall takes, from how many blocks, into how many layers of loose snow.
pub(crate) fn fall_damage(fell: f32, snow: u32) -> f32 {
    let softened = 0.5 * snow.min(SOFT_SNOW) as f32 / SOFT_SNOW as f32;
    (fell - SAFE_FALL).max(0.0) * FALL_HURTS * (1.0 - softened)
}

/// Each 0 to 100.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Vitals {
    pub health: f32,
    pub warmth: f32,
    pub food: f32,
}

impl Default for Vitals {
    fn default() -> Self {
        Self { health: 100.0, warmth: 100.0, food: 100.0 }
    }
}

/// How fast warmth changes, per second: the heat a body makes, less what it loses to air that feels like `felt`.
/// `lost` is how much of that clothes let through, 0 to 1.
pub fn warming(felt: f32, lost: f32) -> f32 {
    BODY_HEAT - HEAT_LOSS * lost * (BODY - felt)
}

impl Vitals {
    /// `warming` is how fast warmth changes, per second, and `exertion` is how much food moving takes, compared to just living. Returns what the player died of, if they did.
    pub(crate) fn tick(
        &mut self,
        warming: f32,
        burning: bool,
        smoke: bool,
        smothered: bool,
        exertion: f32,
    ) -> Option<&'static str> {
        self.warmth = (self.warmth + warming * TICK).clamp(0.0, 100.0);
        // Moving and being cold take energy.
        let effort = 1.0 + exertion + 0.5 * f32::from(u8::from(self.warmth < 50.0));
        self.food = (self.food - 0.1 * effort * TICK).max(0.0);

        let harms = [
            (burning, BURNING_HURTS, BURNED),
            (smothered, SUFFOCATING_HURTS, SUFFOCATED),
            (self.warmth <= 0.0, 1.5, FROZE),
            (smoke, 2.0, CHOKED),
            (self.food <= 0.0, 0.4, STARVED),
        ];
        let mut harmed = false;
        for (applies, rate, death) in harms {
            if applies {
                harmed = true;
                self.health -= rate * TICK;
                if self.health <= 0.0 {
                    self.health = 0.0;
                    return Some(death);
                }
            }
        }
        if !harmed && self.warmth > 40.0 && self.food > 25.0 {
            self.health = (self.health + 0.5 * TICK).min(100.0);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warmth_comes_and_goes_at_one_rate() {
        for (felt, seconds) in [(-30.0, -70.0), (-15.0, -120.0), (0.0, -420.0), (12.0, 420.0), (24.0, 140.0)] {
            let takes = 100.0 / warming(felt, 1.0);
            assert!((takes / seconds - 1.0).abs() < 0.02, "{felt}: {takes}");
        }
    }
}
