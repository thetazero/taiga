//! Faces of rock and ice, which are climbed with a climbing pick in each hand. Those hold for as long as the button to use
//! them is held, and whoever lets go of it falls. It's like a ladder, but slower, and it goes sideways too.

use crate::block::WAYS;
use crate::body::STEP;
use crate::ladders::{INTO_WALL, REACHES};
use crate::player::{Player, WIDTH};
use crate::{Block, Input, Item, Point, Sim, Sound, World};
use glam::{IVec3, Vec3};

/// How fast they'd be climbed with picks of stone, in any direction, in blocks a second.
const CLIMBS: f32 = 0.5;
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

/// How often picks were used by the time that someone got this much further with them, and how far that is into the next
/// time.
fn uses(climbed: f32, further: f32) -> (u32, f32) {
    let climbed = climbed + further;
    (climbed as u32, climbed.fract())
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
    /// off it, if there's room for them there.
    pub(crate) fn along_face(&self, world: &World, on: IVec3, axis: usize, moved: f32) -> f32 {
        let mut there = self.clone();
        there.pos.go(axis, moved);
        let into = on[axis] as f32 * moved > 0.0;
        let gets_off = || into || (axis == 1 && moved > 0.0 && there.can_step(world, on));
        if there.held_face(world, on).is_some() || gets_off() { moved } else { 0.0 }
    }

    /// Whether nothing keeps them from a step that way, which may be up.
    fn can_step(&self, world: &World, way: IVec3) -> bool {
        let (axis, up) = (if way.x != 0 { 0 } else { 2 }, self.free_distance(world, 1, STEP));
        let ahead = way[axis] as f32 * REACH;
        [0.0, up].into_iter().any(|up| {
            let mut raised = self.clone();
            raised.pos.y += up;
            raised.free_distance(world, axis, ahead) == ahead
        })
    }
}

impl Sim {
    /// Wear the picks that the player climbs with, by how far they got in this tick.
    pub(crate) fn wear_picks(&mut self) {
        if !self.entities.me.player.is_on_face() || self.entities.me.inventory.climbing_picks().is_none() {
            return;
        }
        let further = self.entities.me.player.pos.distance(self.entities.me.player.previous_pos);
        let (uses, climbed) = uses(self.entities.me.player.climbed, further);
        self.entities.me.player.climbed = climbed;
        if uses > 0 && self.entities.me.inventory.wear_both_hands(uses) {
            self.around.make_noise(Sound::Snap, self.entities.me.player.eye(1.0));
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
    fn each_block_climbed_counts_once_and_those_who_go_back_and_forth_count_no_more() {
        let after = |step: f32, times: u32| {
            (0..times).fold((0, 0.0), |(all, climbed), _| {
                let (used, climbed) = uses(climbed, step);
                (all + used, climbed)
            })
        };
        assert_eq!(after(0.125, 80).0, 10);
        assert_eq!(after(0.0078125, 100), (0, 0.78125));
        assert_eq!(uses(0.5, 2.75), (3, 0.25));
    }
}
