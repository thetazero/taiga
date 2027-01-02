//! What quick feet do: sidesteps, slides, rolling out of a fall, and jumps that come a little late or early. Nobody is out of
//! reach meanwhile. What hits where they were misses, as they're gone, and that's all. What they carry and the snow that
//! they're in slow all of it as they slow walking.

use crate::player::{RUN_SPEED, WALK_SPEED};
use crate::{Input, TICK};
use glam::Vec2;
use serde::{Deserialize, Serialize};

/// How fast a sidestep is, in blocks per second, and how many seconds it takes. Until the next one, it's some more, in which
/// nobody runs: so it's no way to get anywhere faster.
pub(crate) const HOP_SPEED: f32 = 11.5;
const HOPS: f32 = 0.2;
const RESTS: f32 = 0.8;
/// How fast feet get someone to the speed they want, per second, as they push off for one. And for as long as they're faster
/// than a walk, or mean to be: who runs takes a moment to get going, to turn and to stop.
pub(crate) const PUSHES_OFF: f32 = 40.0;
pub(crate) const STRIDES: f32 = 6.0;
/// From what speed on those who crouch slide, and until which, in blocks per second.
const SLIDES_FROM: f32 = 5.5;
const SLIDES_TO: f32 = 2.5;
/// How fast the ground slows that, in blocks per second squared: dry ground, snow and ice.
const RUBS: [f32; 3] = [8.0, 4.0, 1.5];
/// How far down the next step can be for those who slide. They stop before any other edge, as all do who crouch.
pub(crate) const SLIDES_DOWN: f32 = 1.05;
/// For how many seconds someone can still jump who ran over an edge, and how much too early before they land.
const LATE: f32 = 0.1;
const EARLY: f32 = 0.1;
/// How many seconds before they land someone can begin to crouch to roll, and how many blocks that takes off the fall.
const ROLLS: f32 = 0.3;
const ROLLED: f32 = 1.5;

/// What someone slides on.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Ground {
    Dry,
    Snow,
    Ice,
}

/// What their feet are up to. All times are in seconds that are left.
#[derive(Clone, Copy, Default, PartialEq, Debug, Serialize, Deserialize)]
pub struct Footwork {
    /// Which way the last sidestep went, in the world, and whether they're still in it.
    way: Vec2,
    hops: f32,
    rests: f32,
    /// How long they can jump though nothing holds them, and how long a press of that counts.
    stands: f32,
    jumps: f32,
    rolls: f32,
    pub(crate) slides: bool,
    /// What was down at the last tick.
    hop_down: bool,
    jump_down: bool,
    crouch_down: bool,
}

impl Footwork {
    pub(crate) fn is_finite(&self) -> bool {
        self.way.is_finite() && (self.hops + self.rests + self.stands + self.jumps + self.rolls).is_finite()
    }

    /// Another tick begins, for someone who means to go `way`, and stands or not. `may_hop` is whether their feet are free
    /// for that. Returns whether they just came out of a sidestep.
    pub(crate) fn go_on(&mut self, input: &Input, way: Vec2, stands: bool, may_hop: bool) -> bool {
        let was_hopping = self.is_hopping();
        for left in [&mut self.hops, &mut self.rests, &mut self.stands, &mut self.jumps, &mut self.rolls] {
            *left = (*left - TICK).max(0.0);
        }
        if stands {
            self.stands = LATE;
        }
        if input.jump && !self.jump_down {
            self.jumps = EARLY;
        }
        if input.crouch && !self.crouch_down {
            self.rolls = ROLLS;
        }
        if input.hop && !self.hop_down && may_hop && stands && self.rests <= 0.0 && way != Vec2::ZERO {
            (self.way, self.hops, self.rests) = (way.normalize(), HOPS, HOPS + RESTS);
        }
        (self.hop_down, self.jump_down, self.crouch_down) = (input.hop, input.jump, input.crouch);
        was_hopping && !self.is_hopping()
    }

    pub fn is_hopping(&self) -> bool {
        self.hops > 0.0
    }

    pub fn is_sliding(&self) -> bool {
        self.slides
    }

    /// Which way they go in a sidestep, if they're in one.
    pub(crate) fn hop(&self) -> Option<Vec2> {
        self.is_hopping().then_some(self.way)
    }

    /// Whether they're yet to get going again after one.
    pub(crate) fn is_resting(&self) -> bool {
        self.rests > 0.0
    }

    /// Jump, if they mean to, and stand or just did. Returns whether they do.
    pub(crate) fn jump(&mut self, input: &Input) -> bool {
        let jumps = (input.jump || self.jumps > 0.0) && self.stands > 0.0 && !self.is_hopping();
        if jumps {
            (self.stands, self.jumps) = (0.0, 0.0);
        }
        jumps
    }

    /// Slide on or not, for someone who goes this fast. In the air, as over a step down, it goes on.
    pub(crate) fn slide(&mut self, may: bool, stands: bool, speed: f32) {
        let least = if self.slides { SLIDES_TO } else { SLIDES_FROM };
        self.slides = may && if stands { speed > least } else { self.slides };
    }

    /// What's left of a fall from this many blocks once they land, if they roll.
    pub(crate) fn roll(&self, fell: f32) -> f32 {
        if self.rolls > 0.0 { (fell - ROLLED).max(0.0) } else { fell }
    }
}

/// How fast someone still goes after a tick of sliding.
pub(crate) fn slid(velocity: Vec2, on: Ground) -> Vec2 {
    let speed = velocity.length();
    velocity.normalize_or_zero() * (speed - RUBS[on as usize] * TICK).max(0.0)
}

/// How fast feet on the ground get them to the speed they want, per second: `usual` for those who walk.
pub(crate) fn grip(velocity: Vec2, wanted: Vec2, usual: f32) -> f32 {
    if velocity.length().max(wanted.length()) > WALK_SPEED + 0.1 { STRIDES } else { usual }
}

/// How fast they go on as a sidestep ends, also in the air: no faster than they run.
pub(crate) fn settled(velocity: Vec2) -> Vec2 {
    velocity.clamp_length_max(RUN_SPEED)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Block, Player, World, made};
    use glam::{IVec3, Vec3};

    const FLOOR: i32 = made::GROUND + 1;
    const RUNS: Input = Input {
        walk: Vec2::Y,
        run: true,
        jump: false,
        crouch: false,
        hop: false,
        dig: false,
        use_held: false,
        flies: 0.0,
    };

    /// Bare ground to the north of someone, with `block` at the places that `is_there` says, seen from where they stand.
    fn ground(block: Block, is_there: impl Fn(IVec3) -> bool) -> (World, Player) {
        let mut world = made::world(1, 2);
        world.prepare(0, 0);
        for (x, z) in (-3..=3).flat_map(|x| (-22..=3).map(move |z| (x, z))) {
            for y in -4..8 {
                let p = IVec3::new(x, y, z);
                let other = if y < 0 { Block::Stone } else { Block::Air };
                world.set(IVec3::Y * FLOOR + p, if is_there(p) { block } else { other });
            }
        }
        (world, Player::at(Vec3::new(0.5, FLOOR as f32, 0.5)))
    }

    /// How far north they are.
    fn north(player: &Player) -> f32 {
        -(player.pos - crate::Point::from(Vec3::new(0.5, 0.0, 0.5))).z
    }

    fn goes(world: &World, player: &mut Player, input: Input, seconds: f32) {
        (0..(seconds / TICK).round() as i32).for_each(|_| player.tick(world, &input));
    }

    #[test]
    fn a_sidestep_gets_out_of_the_way_but_nowhere_faster() {
        let (world, start) = ground(Block::Stone, |p| p.y < 0);
        let aside = Input { walk: Vec2::X, run: false, hop: true, ..RUNS };
        let far = |load: f32| {
            let mut player = Player { load, ..start.clone() };
            // They have to stand first.
            goes(&world, &mut player, Input::default(), 0.1);
            goes(&world, &mut player, aside, HOPS);
            player.pos.raw().x - 0.5
        };
        assert!((1.5..2.3).contains(&far(0.0)), "{}", far(0.0));
        assert!(far(90.0) < 0.6 * far(0.0), "a load shortens it");

        let race = |hops: bool| {
            let mut player = start.clone();
            for i in 0..150 {
                player.tick(&world, &Input { hop: hops && i % 2 == 0, ..RUNS });
            }
            north(&player)
        };
        assert!(race(true) < race(false), "{} hopping, {} running", race(true), race(false));
    }

    #[test]
    fn who_hops_over_an_edge_or_jumps_after_it_is_no_faster_than_who_runs() {
        let (world, mut player) = ground(Block::Air, |p| p.z < -1);
        for i in 0..30 {
            player.tick(&world, &Input { hop: true, jump: i > 2, ..RUNS });
        }
        let speed = player.velocity.with_y(0.0).length();
        assert!(!player.on_ground && speed <= RUN_SPEED + 0.01, "{speed}");
    }

    #[test]
    fn who_runs_and_crouches_slides_farthest_on_ice_and_stops_at_edges_but_not_steps() {
        let slides = |world: &World, start: &Player| {
            let mut player = start.clone();
            goes(world, &mut player, RUNS, 0.7);
            let from = north(&player);
            goes(world, &mut player, Input { crouch: true, walk: Vec2::ZERO, ..RUNS }, 4.0);
            (north(&player) - from, player)
        };
        let far = |block: Block| {
            let (world, start) = ground(block, |p| p.y == -1);
            slides(&world, &start).0
        };
        let (dry, ice) = (far(Block::Stone), far(Block::Ice));
        assert!((1.5..4.0).contains(&dry) && ice > 2.0 * dry, "{dry} {ice}");

        for (deep, goes_over) in [(1, true), (3, false)] {
            let (world, start) = ground(Block::Air, |p| p.z < -5 && p.y >= -deep);
            let (_, player) = slides(&world, &start);
            assert_eq!(player.pos.y < FLOOR as f32 - 0.5, goes_over, "{deep}: {}", player.pos);
        }
    }

    #[test]
    fn a_jump_counts_just_after_an_edge_and_just_before_landing() {
        let highest = |waits: i32| {
            let (world, mut player) = ground(Block::Air, |p| p.z < -1);
            while player.on_ground || player.previous_pos == player.pos {
                player.tick(&world, &RUNS);
            }
            (0..waits).for_each(|_| player.tick(&world, &RUNS));
            (0..20).fold(f32::MIN, |highest, _| {
                player.tick(&world, &Input { jump: true, ..RUNS });
                highest.max(player.pos.y - FLOOR as f32)
            })
        };
        assert!(highest(2) > 1.0 && highest(12) < 0.0, "{} {}", highest(2), highest(12));

        let (world, mut player) = ground(Block::Stone, |p| p.y < 0);
        player.pos.y += 1.0;
        let mut feet = Vec::new();
        for i in 0..60 {
            // Falling takes 16 ticks, and it's only tapped.
            player.tick(&world, &Input { jump: (12..14).contains(&i), ..Input::default() });
            feet.push(player.pos.y - FLOOR as f32);
        }
        assert!(feet[20..].iter().any(|&up| up > 1.0), "{feet:?}");
    }

    #[test]
    fn a_roll_takes_some_off_a_fall_only_if_it_is_in_time() {
        let fell = |crouches_at: i32| {
            let (world, mut player) = ground(Block::Stone, |p| p.y < 0);
            player.pos.y += 7.0;
            (0..90).fold(0.0_f32, |most, i| {
                player.tick(&world, &Input { crouch: i >= crouches_at, ..Input::default() });
                most.max(player.fell)
            })
        };
        // It takes 42 ticks.
        assert!((fell(99) - fell(35) - ROLLED).abs() < 0.01, "{} {}", fell(99), fell(35));
        assert_eq!(fell(5), fell(99), "crouching all the way is no roll");
    }

    #[test]
    fn they_pull_themselves_up_two_blocks_but_not_three_nor_with_busy_hands() {
        let climbs = |high: i32, input: Input, load: f32| {
            let (world, player) = ground(Block::Stone, |p| p.y < 0 || p.z < -1 && p.y < high);
            let mut player = Player { load, ..player };
            (0..120).position(|_| {
                player.tick(&world, &input);
                player.on_ground && player.pos.y > (FLOOR + high) as f32 - 0.1
            })
        };
        let up = Input { jump: true, run: false, ..RUNS };
        let (light, heavy) = (climbs(2, up, 0.0), climbs(2, up, 90.0));
        assert!(light.is_some_and(|ticks| ticks < 90) && heavy > light, "{light:?} {heavy:?}");
        assert_eq!(climbs(3, up, 0.0), None);
        for busy in [Input { jump: false, ..up }, Input { dig: true, ..up }, Input { use_held: true, ..up }] {
            assert_eq!(climbs(2, busy, 0.0), None, "{busy:?}");
        }
    }
}
