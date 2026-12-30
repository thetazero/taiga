//! Animals that lie or stand still. Most do, and what holds them up is the same in every tick, so it's only worked out again
//! once something may have changed.

use crate::animals::Animal;
use crate::body::cells_between;
use crate::{ChunkPos, Point, World};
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
    like: Like,
}

/// What a chunk is like.
pub(crate) type Like = (u64, u64);

/// A chunk's blocks and the snow around them are the same as long as this is.
pub(crate) fn like(world: &World, pos: ChunkPos) -> Option<Like> {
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
        if cells_between(low, high).any(|p| world.is_wet_at(p)) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animals::Kind;
    use crate::{Block, made};

    /// A hare that lies still in the middle of a chunk, and the cell it's in.
    fn lying() -> (World, Animal, IVec3) {
        let mut world = made::world(1, 1);
        world.prepare(8, 8);
        let p = IVec3::new(8, made::GROUND + 20, 8);
        world.set(p - IVec3::Y, Block::Stone);
        let mut hare = Animal::at(Kind::Hare, p.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
        (0..10).for_each(|_| hare.step(&world, Vec3::ZERO, false));
        (world, hare, p)
    }

    #[test]
    fn it_rests_until_something_around_it_changes() {
        let (mut world, mut hare, p) = lying();
        assert!(hare.rest().goes_on(&world, &hare));
        world.set(p + IVec3::X * 3, Block::Stone);
        assert!(!hare.rest().goes_on(&world, &hare), "a block may be in its way");
        hare.step(&world, Vec3::ZERO, false);
        assert!(hare.rest().goes_on(&world, &hare), "that one wasn't");
        hare.velocity.x = 1.0;
        assert!(!hare.rest().goes_on(&world, &hare), "it was pushed");
    }

    #[test]
    fn it_falls_once_nothing_is_under_it() {
        let (mut world, mut hare, p) = lying();
        world.set(p - IVec3::Y, Block::Air);
        (0..10).for_each(|_| hare.step(&world, Vec3::ZERO, false));
        assert!(hare.pos.y < p.y as f32 - 0.05, "{}", hare.pos.y);
    }

    #[test]
    fn it_gets_out_of_snow_that_piles_up_around_a_plant() {
        let (mut world, mut hare, p) = lying();
        world.set(p, Block::Shrub);
        hare.step(&world, Vec3::ZERO, false);
        assert!(hare.rest().goes_on(&world, &hare));
        world.bury(p, 4);
        (0..10).for_each(|_| hare.step(&world, Vec3::ZERO, false));
        // With its head out.
        assert!(hare.pos.y > p.y as f32 + 0.05, "{}", hare.pos.y);
    }

    #[test]
    fn it_never_rests_in_water() {
        let (mut world, mut hare, p) = lying();
        world.set(p + IVec3::X, Block::Water);
        (0..10).for_each(|_| hare.step(&world, Vec3::ZERO, false));
        assert!(!hare.rest().goes_on(&world, &hare));
    }

    #[test]
    fn it_notices_water_that_gets_around_a_block() {
        let (mut world, mut hare, p) = lying();
        world.set(p + IVec3::X, Block::Slab);
        hare.step(&world, Vec3::ZERO, false);
        assert!(hare.rest().goes_on(&world, &hare));
        world.wet(p + IVec3::X);
        assert!(!hare.rest().goes_on(&world, &hare));
    }
}
