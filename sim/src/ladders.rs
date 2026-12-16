//! Ladders: they hang on a wall, and are climbed by walking into it.

use crate::block::WAYS;
use crate::chunk::HEIGHT;
use crate::food::Batch;
use crate::hands::REACH;
use crate::player::Player;
use crate::{Block, Input, Item, Point, Sim, Sound, TICK, Target, World};
use glam::{IVec3, Vec3};
use serde::{Deserialize, Serialize};

/// How fast they're climbed, up or down, in blocks a second.
const CLIMBS: f32 = 2.5;
/// How much of their way has to be into the wall for that to mean up.
const INTO_WALL: f32 = 0.3;
/// How far above their feet what they hold on to can be, in blocks: so they get on from the water, or a bit below its end.
const HOLDS_AT: f32 = 0.4;

/// How many seconds it takes to get hold of one, or to let go.
const GRABS: f32 = 0.15;
/// How far over their feet it matters where a ladder ends, in blocks: nobody reaches further.
const REACHES: i32 = 3;

/// How someone holds on to a ladder, for drawing them.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Hold {
    /// In the middle of the ladder, right at its wall, as high as it goes. If that's out of reach, it's lower.
    pub top: Point,
    /// Where the wall is.
    pub on: IVec3,
    /// How far they got hold of it, 0 to 1.
    pub firm: f32,
}

impl Hold {
    /// What becomes of it in a tick, when they're `at` this ladder, which is on a wall that's that way, or at none.
    fn next(before: Option<Self>, at: Option<(Point, IVec3)>) -> Option<Self> {
        let (firm, step) = (before.map_or(0.0, |hold| hold.firm), TICK / GRABS);
        match at {
            Some((top, on)) => Some(Self { top, on, firm: (firm + step).min(1.0) }),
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

impl Block {
    /// Where the wall is that a ladder is on.
    pub fn ladder(self) -> Option<IVec3> {
        WAYS.get((self.in_spruce() as usize).checked_sub(Block::Ladder as usize)?).copied()
    }

    pub fn is_ladder(self) -> bool {
        self.ladder().is_some()
    }

    /// The same ladder, on a wall that's that way from it.
    pub(crate) fn hung_on(self, on: IVec3) -> Self {
        let i = WAYS.iter().position(|&way| way == on).expect("it's one of the four ways");
        self.in_its_wood(|_| Block::Ladder.plus(i as u8))
    }

    /// Whether ladders can be on it. Loose snow gives way.
    fn holds_ladder(self) -> bool {
        self.is_wall() && self != Block::Snow
    }
}

impl World {
    /// A block changed, which may have held ladders. This is asked all the time.
    pub(crate) fn unhang(&mut self, p: IVec3, before: Block, after: Block) {
        if before.holds_ladder() && !after.holds_ladder() {
            let on_it = WAYS.into_iter().filter(|&way| self.at(p - way).and_then(Block::ladder) == Some(way));
            let on_it: Vec<_> = on_it.map(|way| p - way).collect();
            self.unhung.extend(on_it);
        }
    }

    /// A block changed. If water took what was put there, that isn't lost.
    pub(crate) fn wash_away(&mut self, p: IVec3, before: Block, after: Block) {
        if after.is_water() && (before.is_ladder() || before.rails().is_some() || before.is_campfire()) {
            self.loose.push((p, before.as_carried()));
        }
    }

    /// What was under a cell is gone. Rails and campfires come loose then.
    pub(crate) fn loosen(&mut self, p: IVec3) {
        if let Some(block) = self.at(p).filter(|b| b.rails().is_some() || b.is_campfire()) {
            self.loose.push((p, block.as_carried()));
            self.set(p, Block::Air);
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
            Some((p, world.at(p)?.ladder()?))
        };
        at(0.0).or_else(|| at(HOLDS_AT))
    }

    /// Whether they hang on a ladder, rather than only standing or walking at the foot of one.
    pub(crate) fn hangs(&self, world: &World) -> bool {
        !self.on_ground && !self.in_water(world) && self.ladder(world).is_some()
    }

    /// Get hold of the ladder that they hang on, or let go.
    pub(crate) fn hold_on(&mut self, world: &World) {
        let at = self.ladder_at(world).filter(|_| self.hangs(world)).map(|(p, on)| {
            let goes_on = |up: &i32| world.at(p + IVec3::Y * *up).and_then(Block::ladder) == Some(on);
            let parts = (0..=REACHES).take_while(goes_on).count();
            let top = p.as_vec3() + Vec3::new(0.5, parts as f32, 0.5) + on.as_vec3() * 0.5;
            (top.into(), on)
        });
        self.hold = Hold::next(self.hold, at);
    }
}

impl Sim {
    /// The ladder there would be if one is placed: on the wall that's looked at, or else the one ahead. One that's used
    /// on another makes that longer: up, or else down.
    pub(crate) fn placed_ladder(&self, held: Block, target: Target, pos: IVec3) -> Option<(IVec3, Block)> {
        let room = |p: IVec3| {
            let gives_way = |b: Block| b == Block::Air || b.is_plant() || b.is_thin_snow() || b == Block::LooseDirt;
            (0..HEIGHT).contains(&p.y) && self.world.at(p).is_some_and(gives_way)
        };
        let holds = |p: IVec3, on: IVec3| self.world.at(p + on).is_some_and(Block::holds_ladder);
        // Those who are on one look past it, at the wall.
        let ladder = [target.pos, pos].into_iter().find_map(|p| Some((p, self.world.at(p).filter(|b| b.is_ladder())?)));
        if let Some((from, block)) = ladder {
            let on = block.ladder()?;
            let is_more = |p: IVec3| self.world.at(p).and_then(Block::ladder) == Some(on);
            let end = |way: IVec3| {
                let next = (1..).map(|i| from + way * i).find(|&p| !is_more(p))?;
                let near = self.player.eye(1.0).distance(next.as_vec3() + 0.5) <= REACH;
                (near && room(next) && holds(next, on)).then(|| (next, held.hung_on(on)))
            };
            return end(IVec3::Y).or_else(|| end(IVec3::NEG_Y));
        }
        let on = [target.pos - pos, self.player.way()].into_iter().find(|&on| WAYS.contains(&on) && holds(pos, on))?;
        room(pos).then(|| (pos, held.hung_on(on)))
    }

    /// Ladders come down when their wall is gone, and what came loose can be picked up.
    pub(crate) fn tick_ladders(&mut self) {
        for (p, block) in std::mem::take(&mut self.world.loose) {
            self.drop_item(Item::Block(block), Batch { rot: 0.0, count: 1 }, p.as_vec3() + 0.5);
        }
        for p in std::mem::take(&mut self.world.unhung) {
            let Some(block) = self.world.at(p) else { continue };
            // Someone may have taken it.
            let Some(on) = block.ladder() else { continue };
            if self.world.at(p + on).is_none_or(Block::holds_ladder) {
                continue;
            }
            self.world.set(p, self.world.left_without(p));
            self.block_noise(Sound::Break, block, p);
            self.drop_item(Item::Block(block.as_carried()), Batch { rot: 0.0, count: 1 }, p.as_vec3() + 0.5);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wood::Wood;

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
    fn gets_hold_of_one_and_lets_go() {
        let at = Some((Point::ZERO, IVec3::X));
        let after = |from, at| (0..(GRABS / TICK).ceil() as u32 + 1).fold(from, |hold, _| Hold::next(hold, at));
        let begun = Hold::next(None, at).unwrap();
        assert!(begun.firm > 0.0 && begun.firm < 1.0);
        let held = after(None, at);
        assert_eq!(held.unwrap().firm, 1.0);
        let gone = Hold::next(held, None).unwrap();
        assert!(gone.firm < 1.0 && gone.on == IVec3::X);
        assert_eq!((after(held, None), Hold::next(None, None)), (None, None));
    }

    #[test]
    fn water_takes_what_was_put_there_but_not_for_good() {
        let mut world = crate::made::world(1, 1);
        world.prepare(0, 0);
        let p = IVec3::Y * (crate::made::GROUND + 5);
        let built = [Block::SteelRails, Block::PineLadder.hung_on(IVec3::X), Block::of_fire(100.0)];
        for block in built.into_iter().chain([Block::Shrub]) {
            world.set(p, block);
            world.set(p, Block::Air);
            world.set(p, block);
            world.set(p, Block::Water);
        }
        let taken: Vec<_> = world.loose.iter().map(|(_, block)| *block).collect();
        assert_eq!(taken, [Block::SteelRails, Block::PineLadder, Block::Campfire]);
    }

    #[test]
    fn ladders_know_their_wall() {
        for way in WAYS {
            for ladder in [Block::Ladder, Block::BirchLadder] {
                assert_eq!(ladder.hung_on(way).ladder(), Some(way));
                assert_eq!(ladder.hung_on(way).as_carried(), ladder);
            }
        }
        assert_eq!(Block::ALL.iter().filter(|b| b.is_ladder()).count(), Wood::ALL.len() * WAYS.len());
    }

    #[test]
    fn rails_and_fires_do_not_stay_over_open_water() {
        let mut world = crate::made::world(1, 1);
        world.prepare(0, 0);
        let p = IVec3::Y * (crate::made::GROUND + 5);
        for block in [Block::SteelRailsX, Block::of_fire(100.0), Block::Planks] {
            world.set(p, block);
            world.drop_into_water(p - IVec3::Y);
        }
        assert_eq!(world.loose, [(p, Block::SteelRails), (p, Block::Campfire)]);
        assert_eq!(world.at(p), Some(Block::Planks));
    }
}
