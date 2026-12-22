//! What a bear does about someone who's close: it warns them for a while, and then attacks them or leaves.

use crate::TICK;

/// For how many seconds it warns.
const WARNS: f32 = 10.0;
/// How much farther off than they were someone has to get to have backed off, in blocks.
const BACKS_OFF: f32 = 3.0;
/// How near its cub has to be for it to attack, in blocks. That's farther than a cub strays.
pub(crate) const CUB_CLOSE: f32 = 16.0;
/// How likely it attacks without one.
const BOLD: f32 = 0.2;
/// For how many seconds it runs when it leaves.
pub(crate) const LEAVES: f32 = 10.0;

/// A warning that's under way.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Warned {
    /// Seconds until it's over.
    left: f32,
    /// How close they've been since it began, in blocks.
    nearest: f32,
}

impl Warned {
    /// It warns someone this far away for one more tick, and from the start if they backed off. None once it has warned
    /// them for long enough.
    pub fn go_on(before: Option<Self>, far: f32) -> Option<Self> {
        let Some(Self { left, nearest }) = before.filter(|w| far < w.nearest + BACKS_OFF) else {
            return Some(Self { left: WARNS, nearest: far });
        };
        let left = left - TICK;
        (left > 0.0).then_some(Self { left, nearest: nearest.min(far) })
    }
}

/// Whether it attacks who's still there after it warned them, rather than leave. `luck` is from 0 to 1.
pub(crate) fn attacks(has_cub: bool, luck: f32) -> bool {
    has_cub || luck < BOLD
}

#[cfg(test)]
mod tests {
    use super::*;

    /// For how many seconds it warns someone who's this far away after so many seconds, or a minute.
    fn warns_for(far: impl Fn(f32) -> f32) -> f32 {
        let mut warned = None;
        let ticks = (0..(60.0 / TICK) as u32).take_while(|&i| {
            warned = Warned::go_on(warned, far(i as f32 * TICK));
            warned.is_some()
        });
        ticks.count() as f32 * TICK
    }

    #[test]
    fn it_warns_for_a_while() {
        assert!((warns_for(|_| 9.0) - WARNS).abs() < 0.1);
        assert!((warns_for(|t| 11.0 - 0.5 * t) - WARNS).abs() < 0.1, "coming closer changes nothing");
    }

    #[test]
    fn it_warns_again_who_backs_off() {
        let steps_back = |by: f32| warns_for(move |t| if t < 5.0 { 7.0 } else { 7.0 + by });
        assert!((steps_back(BACKS_OFF - 0.5) - WARNS).abs() < 0.1);
        assert!((steps_back(BACKS_OFF + 0.5) - WARNS - 5.0).abs() < 0.1);
        // From where they came closest.
        let comes_and_goes = |t: f32| {
            if t < 2.0 {
                11.0
            } else if t < 5.0 {
                6.0
            } else {
                10.0
            }
        };
        assert!((warns_for(comes_and_goes) - WARNS - 5.0).abs() < 0.1);
    }

    #[test]
    fn it_always_attacks_for_its_cub_and_seldom_without() {
        let share = |has_cub| (0..100).filter(|&i| attacks(has_cub, i as f32 / 100.0)).count();
        assert_eq!(share(true), 100);
        assert!((1..50).contains(&share(false)));
    }
}
