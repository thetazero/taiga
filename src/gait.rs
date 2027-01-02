//! How the player's own view moves as they run, walk and land. It's only what they see: where they look and what they hit goes by
//! their eye as if there were none of this.

use glam::{Vec2, Vec3};
use std::f32::consts::PI;
use taiga_sim::player::{RUN_SPEED, WALK_SPEED};
use taiga_sim::sound::{BEGINS, HEARD_FALL, STILL};
use taiga_sim::{Input, Sim};

/// How many degrees wider the view is for someone who runs, and how fast it gets there, per second.
const WIDENS: f32 = 8.0;
const WIDENS_IN: f32 = 11.0;
/// How far the eye goes aside and up and down with each step of someone who runs, in blocks.
const BOBS: Vec2 = Vec2::new(0.022, 0.035);
/// How fast steps are seen to begin and end, per second, and how fast the eye follows them, so that it never jumps.
const STEPS_IN: f32 = 9.0;
const FOLLOWS: f32 = 90.0;
/// The fastest fall that counts for how far the view sinks as it ends, in blocks per second. One that isn't heard doesn't.
const SINKS_TO: f32 = 22.0;
/// How fast it sinks for each block per second of that, and how fast it's back, per second.
const SINKS: f32 = 0.4;
const RISES: f32 = 18.0;
/// The longest step in which that's worked out, in seconds.
const STEP: f32 = 1.0 / 240.0;

/// How the view is moved.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Moved {
    /// How many degrees wider it is.
    pub wider: f32,
    /// How far the eye is to the right and up, in blocks.
    pub eye: Vec2,
    /// How far hands are moved, as seen from there.
    pub hands: Vec3,
}

#[derive(Default)]
pub struct Gait {
    wider: f32,
    /// How far they've got since their last step, in blocks, and whether the next is with the right foot.
    gone: f32,
    is_right: bool,
    /// How much they bob, 0 to 1, and where that has the eye.
    bobs: f32,
    eye: Vec2,
    /// How fast they fall, until they land.
    falls: f32,
    /// How far up the view is from a landing, which is less than 0, and how fast that changes.
    up: f32,
    rises: f32,
}

/// How much of the way something gets in so many seconds that goes this fast.
fn eases(fast: f32, seconds: f32) -> f32 {
    1.0 - (-fast * seconds).exp()
}

/// How much wider the view is for someone who goes this fast, 0 to 1. Not for who only walks.
fn widened(speed: f32) -> f32 {
    ((speed - WALK_SPEED) / (RUN_SPEED - WALK_SPEED)).clamp(0.0, 1.0)
}

/// Where the eye is this far along a step, 0 to 1, as parts of `BOBS`. It's lowest as a foot comes down, and turns around at once
/// there, as that's what makes it an impact.
fn stepping(along: f32, is_right: bool) -> Vec2 {
    let side = if is_right { 1.0 } else { -1.0 };
    Vec2::new(side * (along * PI).sin(), 2.0 * (along * PI).sin() - 1.0)
}

/// How fast the view sinks as someone lands who fell this fast.
fn sinks(falls: f32) -> f32 {
    if falls <= HEARD_FALL { 0.0 } else { falls.min(SINKS_TO) * SINKS }
}

impl Gait {
    /// So many seconds went by in the world, in which the player meant to do that.
    pub fn pass(&mut self, sim: &Sim, input: &Input, seconds: f32) {
        let player = &sim.entities.me.player;
        let on_foot = !player.seated && !player.is_spectating() && crate::hand::are_seen(sim);
        let speed = if on_foot { player.velocity.with_y(0.0).length() } else { 0.0 };
        self.widen(speed, seconds);
        // In water and on ladders steps are heard too, if not seen.
        let moves = if on_foot { player.steps_by(&sim.world, player.velocity) } else { Some(0.0) };
        let bobs = if player.on_ground && !player.skis { speed } else { 0.0 };
        self.walk(bobs, moves, player.strides(&sim.world, input), seconds);
        let falls = if player.in_water(&sim.world) { 0.0 } else { -player.velocity.y };
        self.fall(on_foot.then_some(moves.is_some()), falls, seconds);
    }

    fn widen(&mut self, speed: f32, seconds: f32) {
        self.wider += (widened(speed) - self.wider) * eases(WIDENS_IN, seconds);
    }

    /// They walk this fast, and get on as if they `moves` that fast, or none in the air: how far they've got stays as it is there.
    /// `stride` is how far apart their steps are heard, so that they're seen then too.
    fn walk(&mut self, speed: f32, moves: Option<f32>, stride: f32, seconds: f32) {
        self.bobs += ((speed / RUN_SPEED).min(1.0).powi(2) - self.bobs) * eases(STEPS_IN, seconds);
        match moves {
            None => {}
            Some(moves) if moves < STILL => self.gone += (BEGINS * stride - self.gone) * eases(STEPS_IN, seconds),
            Some(moves) => {
                self.gone += moves * seconds;
                self.is_right ^= self.gone >= stride;
                self.gone %= stride;
            }
        }
        let to = stepping((self.gone / stride).min(1.0), self.is_right) * BOBS * self.bobs;
        self.eye += (to - self.eye) * eases(FOLLOWS, seconds);
    }

    /// `stands` is none for who has no feet to land on.
    fn fall(&mut self, stands: Option<bool>, falls: f32, seconds: f32) {
        // Who keeps jumping only stands for a tick, which there may be no frame of.
        let lands = stands == Some(true) || stands == Some(false) && falls < 0.0;
        let fell = std::mem::replace(&mut self.falls, if stands == Some(false) { falls.max(0.0) } else { 0.0 });
        if lands {
            self.rises -= sinks(fell);
            if fell > HEARD_FALL {
                // That's heard as a step too.
                self.gone = 0.0;
            }
        }
        let steps = (seconds / STEP).ceil().max(1.0);
        let step = seconds / steps;
        for _ in 0..steps as u32 {
            // As fast as it can without going over.
            self.rises -= (self.up * RISES * RISES + 2.0 * RISES * self.rises) * step;
            self.up += self.rises * step;
        }
    }

    /// What's seen of it, if the player wants this much of it, 0 to 1.
    pub fn moved(&self, much: f32) -> Moved {
        // The other way than the eye, as all else that's seen: it's the head that moves. They land along with it, though.
        let hands = -self.eye;
        Moved {
            wider: self.wider * WIDENS * much,
            eye: (self.eye + Vec2::Y * self.up) * much,
            hands: hands.extend(0.0) * much,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::perspective::{Perspective, Viewpoint};

    const FRAME: f32 = 1.0 / 60.0;

    #[test]
    fn the_view_is_wider_only_for_who_gets_anywhere_by_running() {
        assert_eq!([0.0, WALK_SPEED, RUN_SPEED, 20.0].map(widened), [0.0, 0.0, 1.0, 1.0]);
        let mut gait = Gait::default();
        (0..12).for_each(|_| gait.widen(RUN_SPEED, FRAME));
        assert!((0.8..1.0).contains(&gait.wider), "{}", gait.wider);
    }

    #[test]
    fn the_eye_is_lowest_as_a_foot_comes_down_and_never_jumps() {
        assert_eq!(stepping(0.0, true).y, -1.0);
        let mut gait = Gait::default();
        let mut before = gait.eye;
        // They stop in the middle, and go on.
        for i in 0..240 {
            let speed = if (100..130).contains(&i) { 0.0 } else { RUN_SPEED };
            gait.walk(speed, Some(speed), 2.4, FRAME);
            assert!(gait.eye.distance(before) < 0.025, "{i}: {before} to {}", gait.eye);
            let hands = gait.moved(1.0).hands;
            assert!(hands.truncate().dot(gait.eye) <= 0.0, "they go the other way, like the world");
            before = gait.eye;
        }
        (0..90).for_each(|_| gait.walk(0.0, Some(0.0), 2.4, FRAME));
        assert!(gait.eye.length() < 0.001);
    }

    #[test]
    fn steps_begin_anew_from_a_landing_that_is_heard() {
        for (falls, gone) in [(8.0, 0.0), (HEARD_FALL - 1.0, 1.0)] {
            let mut gait = Gait { gone: 1.0, ..Gait::default() };
            for _ in 0..30 {
                gait.walk(0.0, None, 2.4, FRAME);
                gait.fall(Some(false), falls, FRAME);
            }
            let mut jumps_on = Gait { ..gait };
            gait.fall(Some(true), 0.0, FRAME);
            // The next that's seen of them is how they jump again.
            jumps_on.fall(Some(false), -8.0, FRAME);
            assert_eq!([gait.gone, jumps_on.gone], [gone; 2], "{falls}");
            assert_eq!(gait.up, jumps_on.up);
        }
    }

    #[test]
    fn landing_sinks_the_view_by_how_far_they_fell_at_any_frame_rate() {
        let lowest = |falls: f32, rate: u32| {
            let mut gait = Gait::default();
            gait.fall(Some(false), falls, 0.0);
            let all: Vec<_> = (0..rate)
                .map(|_| {
                    gait.fall(Some(true), 0.0, 1.0 / rate as f32);
                    gait.up
                })
                .collect();
            assert!(all.iter().all(|&up| up < 0.001) && all.last().unwrap().abs() < 0.001, "it goes over");
            -all.into_iter().fold(0.0, f32::min)
        };
        assert_eq!(lowest(2.0, 60), 0.0, "down a step");
        let (jump, far) = (lowest(8.0, 60), lowest(20.0, 60));
        assert!((0.03..0.1).contains(&jump) && far > 2.0 * jump && far < 0.25, "{jump} {far}");
        assert!((lowest(8.0, 144) - jump).abs() < 0.01);
    }

    /// Or it's sickening: hands that go up while the world goes down.
    #[test]
    fn hands_and_the_world_are_seen_to_move_the_same_way() {
        let mut sim = taiga_sim::made::sim(1, 1);
        sim.entities.me.player.look_along(Vec3::NEG_Z);
        let post = sim.eye(1.0) + Vec3::NEG_Z;
        // Where a post and what's in hand are seen, to the right and up.
        let seen = |moved: &Moved| {
            let view = Viewpoint::new(&sim, Perspective::First, moved, 1.0, 1.0);
            [post - view.eye, crate::hand::rod_tip(&sim, view.hands, 1.0)].map(|at| at.truncate())
        };
        let still = seen(&Moved::default());
        let mut gait = Gait::default();
        for i in 0..120 {
            gait.walk(RUN_SPEED, Some(RUN_SPEED), 2.4, FRAME);
            let now = seen(&gait.moved(1.0));
            let [post, hand] = [0, 1].map(|n| now[n] - still[n]);
            assert!(post.distance(hand) < 0.001, "{i}: the world by {post}, and hands by {hand}");
        }
    }

    #[test]
    fn who_wants_none_of_it_sees_none() {
        let mut gait = Gait::default();
        (0..10).for_each(|_| {
            gait.widen(RUN_SPEED, FRAME);
            gait.walk(RUN_SPEED, Some(RUN_SPEED), 2.4, FRAME);
        });
        assert!(gait.moved(1.0).wider > 1.0);
        assert_eq!(gait.moved(0.0), Moved::default());
    }
}
