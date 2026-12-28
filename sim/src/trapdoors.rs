//! Trapdoors: lids that are level with the floor they're in. They hang on one side of their cell, and swing down to it.
//! What can be climbed up to one goes on through it.

pub use taiga_matter::trapdoors::*;
use crate::block::WAYS;
use crate::shape::Part;
use crate::{Block, World};
use glam::{IVec3, Vec3};

impl World {
    /// Where the wall is that's climbed in a cell: that of a ladder, or of one that ends under an open trapdoor.
    pub(crate) fn climbed_at(&self, p: IVec3) -> Option<IVec3> {
        let block = self.at(p)?;
        let under = || self.at(p - IVec3::Y).and_then(Block::ladder).filter(|_| block.is_open_trapdoor());
        block.ladder().or_else(under)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made::{self, GROUND};
    use crate::player::Player;
    use crate::wood::Wood;
    use crate::{Input, Point};
    use glam::Vec2;

    /// A shaft with a ladder in it, and a trapdoor over that, level with the ground. Returns how high above the bottom
    /// someone gets who climbs it.
    fn climbed(lid: Block) -> f32 {
        let mut world = made::world(1, 1);
        world.prepare(0, 0);
        let bottom = IVec3::Y * (GROUND - 3);
        for y in 0..3 {
            world.set(bottom + IVec3::Y * y, Block::Ladder.hung_on(IVec3::NEG_Z));
        }
        world.set(bottom + IVec3::Y * 3, lid);
        let start = Point::from(bottom.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
        let mut player = Player { pos: start, ..Player::at(start) };
        (0..240).for_each(|_| player.tick(&world, &Input { walk: Vec2::Y, ..Default::default() }));
        (player.pos - start).y
    }

    #[test]
    fn ladders_go_on_through_open_ones() {
        assert!(climbed(Block::OpenTrapdoor) >= 4.0);
        assert!(climbed(Block::Trapdoor) < 2.5);
    }
}
