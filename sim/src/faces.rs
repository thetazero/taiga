//! Faces of rock and ice, which are climbed with a climbing pick in each hand. Those hold for as long as the button to use
//! them is held, and whoever lets go of it falls. It's like a ladder, but slower, and it goes sideways too.

use crate::block::WAYS;
use crate::ladders::{INTO_WALL, REACHES};
use crate::player::{Player, WIDTH};
use crate::{Block, Input, Item, Point, Sim, Sound, World};
use glam::{IVec3, Vec3};

/// How fast they'd be climbed with picks of stone, in any direction, in blocks a second.
const CLIMBS: f32 = 0.65;
/// How far from a body a face can be, and how high over the feet what holds the picks, in blocks.
const REACH: f32 = 0.25;
const HOLDS_AT: f32 = 1.3;
/// How much of the way that someone looks has to be into a face for them to get hold of it.
const FACES: f32 = 0.3;

/// How fast someone climbs with these, one in each hand: as fast as the worse one lets them.
pub(crate) fn speed(picks: [Item; 2]) -> f32 {
    CLIMBS * picks[0].speed().min(picks[1].speed())
}

/// Which way up someone on a face goes, 1 to -1, who walks this much of the way into it. Unlike on a ladder, they stay where
/// they are by themselves.
pub(crate) fn climbs(into: f32, input: &Input) -> f32 {
    match () {
        _ if input.jump || into > INTO_WALL => 1.0,
        _ if into < -INTO_WALL => -1.0,
        _ => 0.0,
    }
}

/// How many blocks further along a face someone is who got from there to here: how many cells they got into.
fn blocks_between(from: Point, to: Point) -> u32 {
    (to.near(from).floor() - from.raw().floor()).abs().element_sum() as u32
}

impl Player {
    /// Where the face is that they hold on to, or would as soon as they're off the ground.
    pub(crate) fn face(&self, world: &World) -> Option<IVec3> {
        if self.picks.is_none() || !self.grips || self.seated || self.body.is_some() {
            return None;
        }
        let looks = self.heads(glam::Vec2::Y);
        let into = |on: IVec3| looks.dot(on.as_vec3());
        let mut ahead: Vec<_> = WAYS.into_iter().filter(|&on| into(on) > FACES).collect();
        ahead.sort_by(|&a, &b| into(b).total_cmp(&into(a)));
        // Those who are on one can look around.
        let held = self.hold.filter(|hold| hold.picks).map(|hold| hold.on);
        ahead.into_iter().chain(held).find(|&on| self.held_face(world, on).is_some())
    }

    /// The lowest block that picks hold in, of a face that's that way.
    pub(crate) fn held_face(&self, world: &World, on: IVec3) -> Option<IVec3> {
        let at = |up: f32| (self.pos + on.as_vec3() * (WIDTH / 2.0 + REACH) + Vec3::Y * up).floor().as_ivec3();
        let (low, high) = (at(0.0), at(HOLDS_AT));
        (low.y..=high.y).map(|y| low.with_y(y)).find(|&p| world.at(p).is_some_and(Block::holds_picks))
    }

    /// The point of a face that's right ahead of them, as high as it goes, or as they reach.
    pub(crate) fn top_of_face(&self, world: &World, on: IVec3) -> Point {
        let Some(low) = self.held_face(world, on) else { return self.pos };
        let goes_on = |up: &i32| world.at(low + IVec3::Y * *up).is_some_and(Block::holds_picks);
        let top = low.y + (0..=REACHES).take_while(goes_on).count() as i32;
        let far = (Point::from(low.as_vec3() + 0.5) - self.pos).dot(on.as_vec3()) - 0.5;
        (self.pos + on.as_vec3() * far).with_y(top as f32)
    }

    /// Whether they hang on a face, so that both of their hands are busy.
    pub(crate) fn is_on_face(&self) -> bool {
        self.grips && self.hold.is_some_and(|hold| hold.picks)
    }

    /// How much of the way along an axis someone on a face goes, who stays where the picks hold. Only over its top do they get
    /// off it.
    pub(crate) fn along_face(&self, world: &World, on: IVec3, axis: usize, moved: f32) -> f32 {
        let mut there = self.clone();
        there.pos.go(axis, moved);
        let gets_off = axis == 1 && moved > 0.0 || on[axis] != 0;
        if gets_off || there.held_face(world, on).is_some() { moved } else { 0.0 }
    }
}

impl Sim {
    /// Wear the picks that the player climbs with, by how far they got in this tick.
    pub(crate) fn wear_picks(&mut self) {
        if !self.player.is_on_face() || self.inventory.climbing_picks().is_none() {
            return;
        }
        let blocks = blocks_between(self.player.previous_pos, self.player.pos);
        if blocks > 0 && self.inventory.wear_both_hands(blocks) {
            self.make_noise(Sound::Snap, self.player.eye(1.0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Metal, Tool, ladders};

    #[test]
    fn better_picks_are_faster_but_a_ladder_is_faster_still() {
        let of = |metal| Item::Tool(Tool::ClimbingPick, metal);
        let speeds = Metal::ALL.map(|metal| speed([of(metal); 2]));
        assert!(speeds.is_sorted_by(|a, b| a < b) && speeds[4] < ladders::CLIMBS, "{speeds:?}");
        assert_eq!(speed([of(Metal::Steel), of(Metal::Copper)]), speeds[0]);
    }

    #[test]
    fn climbs_up_into_the_face_down_away_from_it_and_stays_otherwise() {
        let idle = Input::default();
        assert_eq!([1.0, 0.0, -1.0].map(|into| climbs(into, &idle)), [1.0, 0.0, -1.0]);
        assert_eq!(climbs(0.0, &Input { jump: true, ..idle }), 1.0);
    }

    #[test]
    fn each_block_along_a_face_counts_once() {
        let at = |x: f32, y: f32| Point::from(Vec3::new(x, y, 0.5));
        assert_eq!(blocks_between(at(3.2, 5.1), at(3.8, 5.9)), 0);
        let steps = (0..100).map(|i| blocks_between(at(3.5, 5.0 + i as f32 * 0.1), at(3.5, 5.1 + i as f32 * 0.1)));
        assert!((9..=11).contains(&steps.sum::<u32>()));
        assert_eq!(blocks_between(at(3.9, 5.5), at(4.1, 5.5)), 1);
    }
}
