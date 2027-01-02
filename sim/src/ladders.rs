//! Ladders: they hang on a wall, and are climbed by walking into it. Faces of rock are climbed without any: see `faces`.

use crate::block::WAYS;
use crate::food::Batch;
use crate::hands::REACH;
use crate::player::{Player, WIDTH};
use crate::{Block, Input, Item, Point, Sim, Sound, TICK, Target, World};
use glam::{IVec3, Vec3};
use serde::{Deserialize, Serialize};

/// How fast they're climbed, up or down, in blocks a second.
pub(crate) const CLIMBS: f32 = 2.5;
/// How much of their way has to be into the wall for that to mean up.
pub(crate) const INTO_WALL: f32 = 0.3;
/// How far above their feet what they hold on to can be, in blocks: so they get on from the water, or a bit below its end.
const HOLDS_AT: f32 = 0.4;

/// How many seconds it takes to get hold of one, or to let go.
const GRABS: f32 = 0.15;
/// How far over their feet it matters where a ladder ends, in blocks: nobody reaches further.
pub(crate) const REACHES: i32 = 3;

/// How someone holds on to a ladder, for drawing them.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Hold {
    /// In the middle of the ladder, right at its wall, as high as it goes. If that's out of reach, it's lower.
    pub top: Point,
    /// Where the wall is.
    pub on: IVec3,
    /// How far they got hold of it, 0 to 1.
    pub firm: f32,
    /// Whether there's no ladder, and it's with a climbing pick in each hand. Then `top` is right ahead of them.
    pub picks: bool,
    /// Whether it's the edge of a ledge that they pull themselves up onto.
    pub ledge: bool,
    /// How far they've got on a face since they took hold of it, in any direction, but less again on the way down. Hands and
    /// feet go by that.
    pub climbed: f32,
}

/// How much further someone on a face has climbed who got this far: less again if it's down.
fn further(by: Vec3) -> f32 {
    let all = by.length();
    if by.y < -0.1 * all { -all } else { all }
}

impl Hold {
    /// How far they had climbed when they were yet to get this far, for `climbed`.
    pub fn climbed_before(&self, by: Vec3) -> f32 {
        self.climbed - further(by)
    }

    /// What becomes of it in a tick, when they're `at` this ladder, which is on a wall that's that way, or at none. It
    /// may be a face, which they're at with `picks`.
    fn next(before: Option<Self>, at: Option<(Point, IVec3)>, picks: bool) -> Option<Self> {
        let (firm, step) = (before.map_or(0.0, |hold| hold.firm), TICK / GRABS);
        match at {
            Some((top, on)) => Some(Self {
                top,
                on,
                firm: (firm + step).min(1.0),
                picks,
                ledge: false,
                climbed: before.map_or(0.0, |hold| hold.climbed),
            }),
            None => before.map(|hold| Self { firm: firm - step, ..hold }).filter(|hold| hold.firm > 0.0),
        }
    }
}

/// How fast someone on a ladder wants to go up, who walks this much of the way into the wall it's on.
pub(crate) fn climbs(into_wall: f32, input: &Input) -> f32 {
    match () {
        _ if input.jump || into_wall > INTO_WALL => CLIMBS,
        _ if input.crouch => 0.0,
        _ => -CLIMBS,
    }
}

impl World {
    /// A block changed, which may have held ladders or signs. This is asked all the time.
    pub(crate) fn unhang(&mut self, p: IVec3, before: Block, after: Block) {
        if before.holds_ladder() && !after.holds_ladder() {
            let on_it = WAYS.into_iter().filter(|&way| self.at(p - way).and_then(Block::hung) == Some(way));
            let on_it: Vec<_> = on_it.map(|way| p - way).collect();
            self.unhung.extend(on_it);
        }
    }
}

impl Player {
    /// Where the wall is of the ladder that they're on, if they are.
    pub(crate) fn ladder(&self, world: &World) -> Option<IVec3> {
        self.ladder_at(world).map(|(_, on)| on)
    }

    /// And where a part of it is that's in reach.
    fn ladder_at(&self, world: &World) -> Option<(IVec3, IVec3)> {
        let at = |up: f32| {
            let p = (self.pos + Vec3::Y * up).floor().as_ivec3();
            Some((p, world.climbed_at(p)?))
        };
        at(0.0).or_else(|| at(HOLDS_AT))
    }

    /// Whether they hang on a ladder or a face, rather than only standing or walking at the foot of one.
    pub(crate) fn hangs(&self, world: &World) -> bool {
        !self.on_ground && !self.in_water(world) && (self.ladder(world).is_some() || self.face(world).is_some())
    }

    /// Get hold of the ladder or the face that they hang on, or the ledge that they pull themselves up onto, this high over
    /// their feet and that way. Or let go.
    pub(crate) fn hold_on(&mut self, world: &World, ledge: Option<(f32, IVec3)>) {
        let at = self.ladder_at(world).filter(|_| self.hangs(world)).map(|(p, on)| {
            let goes_on = |up: &i32| world.climbed_at(p + IVec3::Y * *up) == Some(on);
            let parts = (0..=REACHES).take_while(goes_on).count();
            let top = p.as_vec3() + Vec3::new(0.5, parts as f32, 0.5) + on.as_vec3() * 0.5;
            (top.into(), on)
        });
        let face = || self.face(world).filter(|_| self.hangs(world)).map(|on| (self.top_of_face(world, on), on));
        let edge = ledge.map(|(up, on)| (self.pos + on.as_vec3() * (WIDTH / 2.0) + Vec3::Y * up, on));
        let is_ledge = at.is_none() && edge.is_some();
        let (at, picks) = at.or(edge).map_or_else(|| (face(), true), |at| (Some(at), false));
        self.hold = Hold::next(self.hold, at, picks);
        if let Some(hold) = self.hold.as_mut().filter(|_| is_ledge) {
            hold.ledge = true;
        }
        if let Some(hold) = self.hold.as_mut().filter(|hold| hold.picks) {
            hold.climbed += further(self.entity.moved());
        }
    }
}

impl Sim {
    /// The ladder there would be if one is placed: on the wall that's looked at, or else the one ahead. One that's used
    /// on another makes that longer: up, or else down.
    pub(crate) fn placed_ladder(&self, held: Block, target: Target, pos: IVec3) -> Option<(IVec3, Block)> {
        let room = |p: IVec3| self.has_room(p);
        let holds = |p: IVec3, on: IVec3| self.world.at(p + on).is_some_and(Block::holds_ladder);
        // Those who are on one look past it, at the wall.
        let ladder = [target.pos, pos].into_iter().find_map(|p| Some((p, self.world.at(p).filter(|b| b.is_ladder())?)));
        if let Some((from, block)) = ladder {
            let on = block.ladder()?;
            let is_more = |p: IVec3| self.world.at(p).and_then(Block::ladder) == Some(on);
            let end = |way: IVec3| {
                let next = (1..).map(|i| from + way * i).find(|&p| !is_more(p))?;
                let near = self.entities.me.player.eye(1.0).distance(next.as_vec3() + 0.5) <= REACH;
                (near && room(next) && holds(next, on)).then(|| (next, held.put_to(on)))
            };
            return end(IVec3::Y).or_else(|| end(IVec3::NEG_Y));
        }
        let on = [target.pos - pos, self.entities.me.player.way()]
            .into_iter()
            .find(|&on| WAYS.contains(&on) && holds(pos, on))?;
        room(pos).then(|| (pos, held.put_to(on)))
    }

    /// Which way what a sign or a trophy is put on is from it: the wall that's looked at, or else down, if the floor is level.
    pub(crate) fn put_on(&self, target: Target, pos: IVec3) -> Option<IVec3> {
        let on = target.pos - pos;
        if WAYS.contains(&on) && self.world.at(target.pos).is_some_and(Block::holds_ladder) {
            return Some(on);
        }
        self.world.at(pos - IVec3::Y).is_some_and(Block::is_level).then_some(IVec3::NEG_Y)
    }

    /// Ladders, signs and trophies come down when their wall is gone.
    pub(crate) fn tick_ladders(&mut self) {
        for p in std::mem::take(&mut self.world.unhung) {
            let Some(block) = self.world.at(p) else { continue };
            // Someone may have taken it.
            let Some(on) = block.hung() else { continue };
            if self.world.at(p + on).is_none_or(Block::holds_ladder) {
                continue;
            }
            self.around.world.set(p, self.around.world.left_without(p));
            self.block_noise(Sound::Break, block, p);
            self.turn().drop_item(Item::Block(block.as_carried()), Batch { rot: 0.0, count: 1 }, p.as_vec3() + 0.5);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn climbs_up_into_the_wall_and_down_otherwise() {
        let (idle, jump, crouch) = (
            Input::default(),
            Input { jump: true, ..Default::default() },
            Input { crouch: true, ..Default::default() },
        );
        assert_eq!([1.0, 0.0, -1.0].map(|into| climbs(into, &idle)), [CLIMBS, -CLIMBS, -CLIMBS]);
        assert_eq!([1.0, 0.0, -1.0].map(|into| climbs(into, &crouch)), [CLIMBS, 0.0, 0.0]);
        assert_eq!(climbs(0.0, &jump), CLIMBS);
    }

    #[test]
    fn hands_step_alike_whichever_way_along_a_face_they_go() {
        for x in [-0.7, 0.0, 0.7] {
            assert!((1.0..1.3).contains(&further(Vec3::new(x, 1.0, 0.0))));
            assert!((-1.3..=-1.0).contains(&further(Vec3::new(x, -1.0, 0.0))));
        }
        assert_eq!(further(Vec3::X), further(Vec3::NEG_X));
    }

    #[test]
    fn gets_hold_of_one_and_lets_go() {
        let at = Some((Point::ZERO, IVec3::X));
        let after = |from, at| (0..(GRABS / TICK).ceil() as u32 + 1).fold(from, |hold, _| Hold::next(hold, at, false));
        let begun = Hold::next(None, at, false).unwrap();
        assert!(begun.firm > 0.0 && begun.firm < 1.0);
        let held = after(None, at);
        assert_eq!(held.unwrap().firm, 1.0);
        let gone = Hold::next(held, None, true).unwrap();
        assert!(gone.firm < 1.0 && gone.on == IVec3::X && !gone.picks);
        assert_eq!((after(held, None), Hold::next(None, None, false)), (None, None));
    }
}
