//! Animals that lie or stand still. Most do, and what holds them up is the same in every tick, so it's only worked out again
//! once something may have changed.

use crate::animals::Animal;
use crate::body::cells_between;
use crate::{Block, ChunkPos, Point, World};
use glam::{IVec3, Vec3};

/// How an animal was when a step changed nothing about it, if one did, so the next one doesn't either.
#[derive(Clone, Default)]
pub(crate) struct Rest(Option<Still>);

/// It says nothing about an animal that isn't known without it, so nobody has to be told of it.
impl PartialEq for Rest {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

#[derive(Clone)]
struct Still {
    pos: Point,
    velocity: Vec3,
    size: (f32, f32),
    /// The only chunk that matters to it, and what that was like.
    chunk: ChunkPos,
    like: (u64, u64),
}

/// A chunk's blocks and the snow around them are the same as long as this is.
fn like(world: &World, pos: ChunkPos) -> Option<(u64, u64)> {
    Some((world.chunk(pos)?.stamp(), world.stirred.get(&pos).copied().unwrap_or(0)))
}

impl Rest {
    pub fn of(world: &World, animal: &Animal) -> Self {
        Self(Still::of(world, animal))
    }

    /// Whether another step without going anywhere would still change nothing.
    pub fn goes_on(&self, world: &World, animal: &Animal) -> bool {
        self.0.as_ref().is_some_and(|still| still.is_same(world, animal))
    }
}

impl Still {
    /// None where it takes more to know than how its chunk is: by the edge of that, and in water, which rises and flows.
    fn of(world: &World, animal: &Animal) -> Option<Self> {
        // Fences reach up from the block below, and stairs go by what's beside them.
        let (low, high) = animal.body().cells_within(Vec3::NEG_Y * 0.1, Vec3::ZERO);
        let (low, high) = (low - IVec3::new(1, 2, 1), high + IVec3::ONE);
        let chunk = ChunkPos::of_block(low.x, low.z);
        if chunk != ChunkPos::of_block(high.x, high.z) {
            return None;
        }
        if cells_between(low, high).any(|p| world.at(p).is_some_and(Block::is_wet)) {
            return None;
        }
        let like = like(world, chunk)?;
        Some(Self { pos: animal.pos, velocity: animal.velocity, size: animal.size(), chunk, like })
    }

    fn is_same(&self, world: &World, animal: &Animal) -> bool {
        animal.on_ground
            && (self.pos, self.velocity, self.size) == (animal.pos, animal.velocity, animal.size())
            && like(world, self.chunk) == Some(self.like)
    }
}
