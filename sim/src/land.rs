//! What the land of a world is like, seen from afar: see `taiga_chunks::land`.

pub use taiga_chunks::land::*;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunk::SIZE;
    use crate::fish;
    use crate::generate::{Species, TREE_CELL, Tree};
    use crate::noise::Random;
    use crate::torus::AROUND;
    use crate::{Block, ChunkPos, Point, Sim, World, made};
    use glam::{IVec2, IVec3, Vec2};
    fn start() -> (Sim, IVec3) {
        let sim = made::sim(1, 2);
        let feet = sim.entities.me.player.pos.floor().as_ivec3();
        let ground = sim.world.ground(feet.x, feet.z).unwrap();
        (sim, feet.with_y(ground))
    }

    fn square(middle: IVec3, by: i32) -> impl Iterator<Item = IVec3> {
        (-by..=by).flat_map(move |x| (-by..=by).map(move |z| middle + IVec3::new(x, 0, z)))
    }

    #[test]
    fn what_was_generated_is_known_from_its_blocks() {
        for seed in 1..4 {
            let mut world = World::new(seed, 1);
            let land = world.land.clone();
            let generated = Land::new(seed);
            for pos in ChunkPos::new(seed as i32 * 40, 0).within(6) {
                world.make_chunk(pos);
                let cells = SIZE / TREE_CELL;
                for (x, z) in (0..cells).flat_map(|x| (0..cells).map(move |z| (x, z))) {
                    let cell = (pos.x * cells + x, pos.z * cells + z);
                    assert_eq!(land.tree(cell.0, cell.1), generated.tree(cell.0, cell.1));
                }
                for (x, z) in pos.columns() {
                    assert_eq!(land.is_wet(x, z), generated.is_wet(x, z));
                    if land.is_wet(x, z) {
                        assert_eq!(land.level(x, z), generated.level(x, z));
                    }
                }
            }
        }
    }

    #[test]
    fn felled_trees_are_gone_from_afar() {
        let (mut sim, ground) = start();
        let cells = |pos: ChunkPos| {
            let all = (0..4).flat_map(|x| (0..4).map(move |z| (x, z)));
            all.map(move |(x, z)| (pos.x * 4 + x, pos.z * 4 + z))
        };
        let mut trees = ChunkPos::of_block(ground.x, ground.z)
            .within(2)
            .into_iter()
            .flat_map(cells)
            .filter_map(|(x, z)| sim.world.land.tree(x, z));
        let tree = trees.find(|t| t.species == Species::Spruce).expect("there's one");
        let cell = (tree.x.div_euclid(TREE_CELL), tree.z.div_euclid(TREE_CELL));
        let land = sim.world.land.clone();
        sim.world.take_away(&tree);
        sim.world.survey(usize::MAX);
        assert_eq!(land.tree(cell.0, cell.1), None);
        assert!(land.edits(&mut 0).contains(&ChunkPos::of_block(tree.x, tree.z)));

        // Also once it's been loaded.
        let loaded = made::load(&sim.save(), 2);
        assert_eq!(loaded.unwrap().world.land.tree(cell.0, cell.1), None);
    }

    #[test]
    fn trees_that_grew_are_seen_from_afar_whichever_way_around_they_are_said_to_be() {
        let (sim, ground) = start();
        let (land, pos) = (&sim.world.land, ChunkPos::of_block(ground.x, ground.z));
        let cell = IVec2::new(ground.x, ground.z).div_euclid(IVec2::splat(TREE_CELL));
        let tree = Tree { species: Species::Birch, height: 5, x: ground.x, y: ground.y, z: ground.z };
        let around = ChunkPos::new(pos.x + AROUND / SIZE, pos.z - AROUND / SIZE);
        let mut chunk = sim.world.known_chunk(pos).unwrap().copy();
        tree.trunk().for_each(|p| chunk.set(p.x & 15, p.y, p.z & 15, Block::ThinBirchLog));
        // So that it has changed each time.
        for (y, said) in [(200, pos), (210, around)] {
            chunk.set(3, y, 5, Block::Stone);
            land.resurvey(said, &chunk, vec![tree]);
            assert!(land.tree(cell.x, cell.y).is_some_and(|t| t.is_at(tree.x, tree.z)), "{said:?}");
        }
    }

    #[test]
    fn fish_live_where_there_is_water_now() {
        let (mut sim, ground) = start();
        assert!(!fish::is_deep(&sim.world.land, ground.x, ground.z));
        for p in square(ground, 3) {
            (0..3).for_each(|y| sim.world.set(p - IVec3::Y * y, Block::Water));
        }
        sim.world.survey(usize::MAX);
        let at = Vec2::new(ground.x as f32 + 0.5, ground.z as f32 + 0.5);
        assert!(fish::is_deep(&sim.world.land, ground.x, ground.z));
        assert_eq!(sim.world.level(ground.x, ground.z), ground.y);
        assert!(sim.world.place_to_swim(at.into(), &mut Random(1)).is_some());
        for p in square(ground, 3) {
            (0..3).for_each(|y| sim.world.set(p - IVec3::Y * y, Block::Dirt));
        }
        sim.world.survey(usize::MAX);
        assert!(!sim.world.land.is_wet(ground.x, ground.z));
        assert!(sim.world.place_to_swim(at.into(), &mut Random(1)).is_none());
    }

    #[test]
    fn animals_go_by_the_ground_there_is_now() {
        let (mut sim, ground) = start();
        // A pit.
        for p in square(ground, 4) {
            (-12..=8).for_each(|y| sim.world.set(p + IVec3::Y * y, Block::Air));
        }
        let y = |sim: &Sim| sim.world.place_to_stand(Point::from(ground.as_vec3() + 0.5)).map(|p| p.y as i32);
        assert_eq!(y(&sim), Some(ground.y - 12));
        // A hill.
        for p in square(ground, 4) {
            (-12..=20).for_each(|y| sim.world.set(p + IVec3::Y * y, Block::Dirt));
        }
        assert_eq!(y(&sim), Some(ground.y + 21));
        // But a roof isn't one.
        for p in square(ground, 4) {
            (1..=20).for_each(|y| sim.world.set(p + IVec3::Y * y, Block::Air));
            sim.world.set(p + IVec3::Y * 4, Block::Dirt);
        }
        assert_eq!(y(&sim), Some(ground.y + 1));
    }
}
