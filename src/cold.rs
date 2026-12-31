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
/// Seconds in which the glow gets most of the way (63%) to how strong it should be.
const FADE: f32 = 1.5;
/// The most seconds it fades by at once, or it would jump when time does, as while asleep.
const FADE_STEP: f64 = 0.1;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Cold {
    /// How far the frost has grown, 0 to 1. A bit more as it throbs, once the player is freezing to death.
    pub frost: f32,
    /// How clearly the player's breath shows, 0 to 1.
    pub breath: f32,
    /// How far along that breath is, 0 to 1.
    pub breath_phase: f32,
    /// How strongly the edges glow, 0 to 1. It jumps, as when a post hides a fire: `Glow` is what's shown of it.
    pub glow: f32,
}

impl Cold {
    /// `t` (0 to 1) of the way from the last tick to this one.
    pub fn of_player(sim: &Sim, t: f32) -> Self {
        Self::new(sim.entities.me.vitals.warmth, sim.warming(), sim.time + f64::from(t * TICK))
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

/// How strongly the edges of the screen are shown to glow: that fades to how strongly they should.
#[derive(Default)]
pub struct Glow {
    pub shown: f32,
    /// The world's time as of that, once there's any.
    as_of: Option<f64>,
}

impl Glow {
    pub fn update(&mut self, sim: &Sim) {
        self.fade_to(Cold::of_player(sim, 1.0).glow, sim.time);
    }

    /// At first, it's just as strong as it should be.
    fn fade_to(&mut self, glow: f32, time: f64) {
        let passed = self.as_of.map(|as_of| (time - as_of).clamp(0.0, FADE_STEP) as f32);
        self.shown = passed.map_or(glow, |passed| glow + (self.shown - glow) * (-passed / FADE).exp());
        self.as_of = Some(time);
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

    /// How strongly it's shown to glow after each tick, if it should as strongly as `glow` says for each.
    fn shown(glow: impl IntoIterator<Item = f32>) -> Vec<f32> {
        let mut shown = Glow::default();
        shown.fade_to(0.0, 0.0);
        let ticks = glow.into_iter().enumerate();
        let mut after = |(n, glow)| {
            shown.fade_to(glow, (n + 1) as f64 * f64::from(TICK));
            shown.shown
        };
        ticks.map(&mut after).collect()
    }

    #[test]
    fn the_glow_fades_in_and_out() {
        let seconds = |glow: f32, seconds: f32| std::iter::repeat_n(glow, (seconds / TICK) as usize);
        let glow = shown(seconds(1.0, 10.0).chain(seconds(0.0, 10.0)));
        let (fades_in, fades_out) = glow.split_at(glow.len() / 2);
        assert!(fades_in.is_sorted() && fades_in[fades_in.len() - 1] > 0.99);
        assert!(fades_out.is_sorted_by(|a, b| a >= b) && fades_out[fades_out.len() - 1] < 0.01);
        assert!(glow.windows(2).all(|w| (w[1] - w[0]).abs() < 0.02), "it jumps");
    }

    #[test]
    fn the_glow_does_not_flash_when_warmth_comes_and_goes() {
        // Every quarter of a second, as when walking past posts in front of a fire.
        let glow = shown((0..600).map(|n| f32::from(n / 15 % 2 == 0)));
        let settled = &glow[300..];
        assert!(settled.iter().all(|g| (0.4..0.6).contains(g)), "{settled:?}");
    }

    #[test]
    fn the_glow_does_not_jump_when_time_does() {
        let mut glow = Glow::default();
        glow.fade_to(0.0, 0.0);
        for time in [DAY, 0.0] {
            glow.fade_to(1.0, time);
            assert!(glow.shown < 0.1);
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
