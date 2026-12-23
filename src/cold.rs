//! How the player sees that they're cold: frost grows in from the edges of the screen. Their breath shows
//! while they're getting colder, and the edges glow faintly while they warm up from being properly cold.

use taiga_sim::{DAY, Sim, TICK};

/// The player has no frost on them while they're warmer than this.
const FROSTLESS: f32 = 60.0;
/// Warming up shows only while they're colder than this, so that a little rain doesn't make the screen glow.
const CHILLED: f32 = 70.0;
/// Seconds from one breath, or heartbeat, to the next.
const BREATH: f64 = 3.2;
const HEARTBEAT: f64 = 1.2;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Cold {
    /// How far the frost has grown, 0 to 1. A bit more as it throbs, once the player is freezing to death.
    pub frost: f32,
    /// How clearly the player's breath shows, 0 to 1.
    pub breath: f32,
    /// How far along that breath is, 0 to 1.
    pub breath_phase: f32,
    /// How strongly the edges glow, 0 to 1.
    pub glow: f32,
}

impl Cold {
    /// `t` (0 to 1) of the way from the last tick to this one.
    pub fn of_player(sim: &Sim, t: f32) -> Self {
        Self::new(sim.vitals.warmth, sim.warming(), sim.time + f64::from(t * TICK))
    }

    fn new(warmth: f32, rate: f32, time: f64) -> Self {
        let phase = |period: f64| ((time % DAY) % period / period) as f32;
        let throb = if warmth <= 0.0 { 0.12 * (-5.0 * phase(HEARTBEAT)).exp() } else { 0.0 };
        Self {
            frost: ((FROSTLESS - warmth) / FROSTLESS).max(0.0) + throb,
            breath: (-rate / 0.12).clamp(0.0, 1.0),
            breath_phase: phase(BREATH),
            glow: (rate / 0.06).clamp(0.0, 1.0) * ((CHILLED - warmth) / 30.0).clamp(0.0, 1.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use taiga_sim::vitals::{self, COMFORTABLE};

    fn cold(warmth: f32, felt: f32, time: f64) -> Cold {
        Cold::new(warmth, vitals::warming(felt, 1.0), time)
    }

    #[test]
    fn nothing_shows_while_warm() {
        let cold = cold(100.0, COMFORTABLE + 10.0, 1.0);
        assert_eq!((cold.frost, cold.breath, cold.glow), (0.0, 0.0, 0.0));
    }

    #[test]
    fn a_slight_chill_brings_no_frost() {
        assert_eq!(cold(65.0, -5.0, 0.0).frost, 0.0);
    }

    #[test]
    fn frost_grows_with_the_cold() {
        let frost: Vec<_> = [59.0, 40.0, 20.0, 1.0, 0.0].map(|w| cold(w, -5.0, 0.0).frost).into();
        assert!(frost[0] > 0.0 && frost.is_sorted_by(|a, b| a < b), "{frost:?}");
    }

    #[test]
    fn warming_up_from_a_slight_chill_does_not_glow() {
        for warmth in [75.0, 90.0, 99.0] {
            assert_eq!(cold(warmth, COMFORTABLE + 10.0, 1.0).glow, 0.0);
        }
    }

    #[test]
    fn getting_colder_looks_different_from_warming_up() {
        let colder = cold(50.0, COMFORTABLE - 5.0, 1.0);
        let warmer = cold(50.0, COMFORTABLE + 5.0, 1.0);
        assert!(colder.breath > 0.0 && colder.glow == 0.0);
        assert!(warmer.breath == 0.0 && warmer.glow > 0.0);
        assert_eq!(colder.frost, warmer.frost);
    }
}
