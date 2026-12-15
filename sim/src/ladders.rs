//! Ladders: they hang on a wall, and are climbed by walking into it.

use crate::block::WAYS;
use crate::chunk::HEIGHT;
use crate::food::Batch;
use crate::hands::REACH;
use crate::player::Player;
use crate::{Block, Input, Item, Sim, Sound, Target, World};
use glam::{IVec3, Vec3};

/// How fast they're climbed, up or down, in blocks a second.
const CLIMBS: f32 = 2.5;
/// How much of their way has to be into the wall for that to mean up.
const INTO_WALL: f32 = 0.3;
/// How far above their feet what they hold on to can be, in blocks: so they get on from the water, or a bit below its end.
const HOLDS_AT: f32 = 0.4;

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
        WAYS.get((self as usize).checked_sub(Block::Ladder as usize)?).copied()
    }

    pub fn is_ladder(self) -> bool {
        self.ladder().is_some()
    }

    /// A ladder on a wall that's that way from it.
    pub(crate) fn of_ladder(on: IVec3) -> Self {
        let i = WAYS.iter().position(|&way| way == on).expect("it's one of the four ways");
        Self::ALL[Block::Ladder as usize + i]
    }

    /// Whether ladders can be on it. Loose snow gives way.
    fn holds_ladder(self) -> bool {
        self.is_wall() && self != Block::Snow
    }
}

impl World {
    /// A block changed, which may have held ladders, or been one. This is asked all the time.
    pub(crate) fn unhang(&mut self, p: IVec3, before: Block, after: Block) {
        if before.holds_ladder() && !after.holds_ladder() {
            let on_it = WAYS.into_iter().filter(|&way| self.at(p - way).and_then(Block::ladder) == Some(way));
            let on_it: Vec<_> = on_it.map(|way| p - way).collect();
            self.unhung.extend(on_it);
        }
        if before.is_ladder() && after.is_water() {
            self.unhung.insert(p);
        }
    }
}

impl Player {
    /// Where the wall is of the ladder that they're on, if they are.
    pub fn ladder(&self, world: &World) -> Option<IVec3> {
        let at = |up: f32| world.at((self.pos + Vec3::Y * up).floor().as_ivec3())?.ladder();
        at(0.0).or_else(|| at(HOLDS_AT))
    }
}

impl Sim {
    /// The ladder there would be if one is placed: on the wall that's looked at, or else the one ahead. One that's used
    /// on another makes that longer: up, or else down.
    pub(crate) fn placed_ladder(&self, target: Target, pos: IVec3) -> Option<(IVec3, Block)> {
        let room = |p: IVec3| {
            let gives_way = |b: Block| b == Block::Air || b.is_plant() || b.is_thin_snow() || b == Block::LooseDirt;
            (0..HEIGHT).contains(&p.y) && self.world.at(p).is_some_and(gives_way)
        };
        let holds = |p: IVec3, on: IVec3| self.world.at(p + on).is_some_and(Block::holds_ladder);
        // Those who are on one look past it, at the wall.
        let ladder = [target.pos, pos].into_iter().find_map(|p| Some((p, self.world.at(p).filter(|b| b.is_ladder())?)));
        if let Some((from, block)) = ladder {
            let on = block.ladder()?;
            let end = |way: IVec3| {
                let next = (1..).map(|i| from + way * i).find(|&p| self.world.at(p) != Some(block))?;
                let near = self.player.eye(1.0).distance(next.as_vec3() + 0.5) <= REACH;
                (near && room(next) && holds(next, on)).then_some((next, block))
            };
            return end(IVec3::Y).or_else(|| end(IVec3::NEG_Y));
        }
        let on = [target.pos - pos, self.player.way()].into_iter().find(|&on| WAYS.contains(&on) && holds(pos, on))?;
        room(pos).then(|| (pos, Block::of_ladder(on)))
    }

    /// Ladders come down when their wall is gone, or water takes them.
    pub(crate) fn tick_ladders(&mut self) {
        for p in std::mem::take(&mut self.world.unhung) {
            let Some(block) = self.world.at(p) else { continue };
            if let Some(on) = block.ladder() {
                if self.world.at(p + on).is_none_or(Block::holds_ladder) {
                    continue;
                }
                self.world.set(p, self.world.left_without(p));
                self.block_noise(Sound::Break, block, p);
            } else if !block.is_water() {
                // Someone took it.
                continue;
            }
            self.drop_item(Item::Block(Block::Ladder), Batch { rot: 0.0, count: 1 }, p.as_vec3() + 0.5);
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
    fn ladders_know_their_wall() {
        for way in WAYS {
            assert_eq!(Block::of_ladder(way).ladder(), Some(way));
            assert_eq!(Block::of_ladder(way).as_carried(), Block::Ladder);
        }
        assert_eq!(Block::ALL.iter().filter(|b| b.is_ladder()).count(), WAYS.len());
    }
}
