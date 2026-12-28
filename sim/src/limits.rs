//! What a client can say that its player did. Everything takes so long, and is only so far away. That's all that's checked, and
//! only here, so that whatever else a client may say of its player only has to name those two.

use crate::client::MAX_AHEAD_FAR;
use crate::hands::REACH;
use crate::{Point, TICK};
use glam::IVec3;
use serde::{Deserialize, Serialize};

/// How many seconds too early something can be, as steps come unevenly. It has to be made up for by the next.
const EARLY: f32 = 0.35;
/// How many seconds without steps count for those that come later: as many as a client goes on for without news. So whatever
/// someone does while their connection stalls counts, once it's there.
const SAVES: f32 = MAX_AHEAD_FAR as f32 * TICK;
/// More seconds than anything takes.
const LONG: f32 = 60.0;
/// How much farther than they reach the middle of a cell can be, in blocks: what's looked at may be in the one beside it.
const ASIDE: f32 = 2.0;

/// What's done at the same time as the others, but only one after another by itself.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Doing {
    Hit,
    /// With a spear or a bow.
    Aim,
    Dig,
    Click,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub(crate) struct Limits {
    /// Seconds for which they can have been doing each since they were last through with it. Less than 0 if that was early.
    spent: [f32; 4],
    /// Seconds that passed here, and that steps didn't take yet. Less than 0 if they were early.
    passed: f32,
}

impl Default for Limits {
    fn default() -> Self {
        let mut limits = Self { spent: [LONG; 4], passed: 0.0 };
        limits.spent[Doing::Dig as usize] = 0.0;
        limits
    }
}

impl Limits {
    /// So many seconds passed here.
    pub fn wait(&mut self, seconds: f32) {
        self.passed = (self.passed + seconds).min(SAVES);
    }

    /// They took a step. Returns whether there was time for it, or else it doesn't count.
    pub fn step(&mut self, digs: bool) -> bool {
        if self.passed - TICK < -EARLY {
            return false;
        }
        self.passed -= TICK;
        self.spent.iter_mut().for_each(|spent| *spent = (*spent + TICK).min(LONG));
        if !digs {
            let dug = &mut self.spent[Doing::Dig as usize];
            *dug = dug.min(0.0);
        }
        true
    }

    /// Whether they can be through with something now that takes so many seconds. If so, they are.
    pub fn allow(&mut self, what: Doing, takes: f32) -> bool {
        let spent = &mut self.spent[what as usize];
        let left = *spent - takes;
        let may = left >= -EARLY;
        if may {
            *spent = left.min(0.0);
        }
        may
    }
}

/// Whether someone with their eyes there can reach something in a cell.
pub(crate) fn reaches(eye: Point, cell: IVec3) -> bool {
    eye.distance(cell.as_vec3() + 0.5) <= REACH + ASIDE
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How many of 600 steps count, if every so many of them say that this was done, and so many come at once.
    fn counts(what: Doing, takes: f32, every: usize, at_once: usize) -> usize {
        let mut limits = Limits::default();
        let mut count = 0;
        for i in 1..=600 {
            if i % at_once == 1 || at_once == 1 {
                limits.wait(at_once as f32 * TICK);
            }
            limits.step(true);
            count += usize::from(i % every == 0 && limits.allow(what, takes));
        }
        count
    }

    #[test]
    fn whatever_someone_can_do_counts_however_the_steps_come() {
        for at_once in [1, 2, 60, 300] {
            let all = [(Doing::Dig, 5.0, 300), (Doing::Dig, 0.07, 5), (Doing::Hit, 0.5, 30), (Doing::Click, 0.14, 9)];
            for (what, takes, every) in all {
                assert_eq!(counts(what, takes, every, at_once), 600 / every, "{what:?}, {at_once} at once");
            }
        }
    }

    #[test]
    fn nothing_is_done_faster_than_it_can_be() {
        for (what, takes) in [(Doing::Dig, 0.5), (Doing::Hit, 0.5), (Doing::Aim, 1.0), (Doing::Dig, 5.0)] {
            let count = counts(what, takes, 1, 1);
            assert!(count <= (10.0 / takes) as usize + 1, "{what:?}: {count} of {takes} s in 10 s");
        }
        // Not even if they waited first, or say that more time passed than did.
        let mut limits = Limits::default();
        (0..600).for_each(|_| {
            limits.wait(TICK);
            limits.step(false);
        });
        assert!(!limits.allow(Doing::Dig, 0.5));
        let more = (0..600).filter(|_| limits.step(false)).count();
        assert!(more as f32 * TICK <= EARLY, "{more} steps too many count");
        assert!(!limits.step(true));
    }

    #[test]
    fn a_cell_is_in_reach_or_not() {
        let eye = Point::from(glam::Vec3::new(0.5, 2.0, 0.5));
        assert!(reaches(eye, IVec3::new(0, 0, -5)) && !reaches(eye, IVec3::new(0, 0, -9)));
    }
}
