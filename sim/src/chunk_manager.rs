//! The part of `Sim` that has chunks loaded around the players: see `taiga_chunks::chunk_manager`.

pub use taiga_chunks::chunk_manager::*;

use crate::Sim;

impl Sim {
    /// Load and evict chunks around the players, and tell of it.
    pub(crate) fn stream(&mut self) {
        self.around.world.stream(&self.centers());
        self.tell_of_chunks();
    }

    /// Have nothing in memory that nobody sees, right now: for when nobody plays on, as otherwise it goes bit by bit. If
    /// nobody's there, that's all that isn't loaded.
    pub(crate) fn let_go_of_chunks(&mut self) {
        let centers = if self.is_empty { Vec::new() } else { self.centers() };
        self.world.let_go_of_all(&centers);
    }

    /// Tell all who listen what happened to chunks.
    pub(crate) fn tell_of_chunks(&mut self) {
        let events = self.world.chunks.take_events();
        self.correct_lairs(events.iter().filter_map(|event| match event {
            ChunkEvent::Loaded(pos) => Some(*pos),
            _ => None,
        }));
        self.populations.hear(&events);
    }
}

#[cfg(test)]
mod generated;

/// What's generated in new land, for tests of that.
#[cfg(test)]
pub(crate) fn generated_for_a_test(seed: u32, pos: crate::ChunkPos) -> crate::Chunk {
    ChunkManager::told(std::sync::Arc::new(crate::Land::new(seed)), 1).make(pos).expect("there's none yet").chunk
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hash::HashSet;
    use crate::places::PlaceSet;
    use crate::{Block, ChunkPos, Land, World, made};
    use glam::IVec3;
    use std::sync::Arc;

    const HERE: ChunkPos = ChunkPos { x: 0, z: 0 };
    /// So far off that nothing around the other is loaded.
    const AWAY: ChunkPos = ChunkPos { x: 20, z: 0 };
    const NOTHING: [Vec<&str>; 2] = [Vec::new(), Vec::new()];
    #[test]
    fn nobody_has_the_land_any_more_once_the_world_is_gone() {
        let land = Arc::new(Land::new(1));
        let mut world = World::on_land(land.clone(), 2);
        world.stream(&[HERE]);
        assert!(!world.is_settled(), "chunks are still being made");
        drop(world);
        assert_eq!(Arc::strong_count(&land), 1);
    }

    /// Go somewhere, and wait until it's loaded. What happened to `HERE` meanwhile, in short.
    fn go(world: &mut World, to: ChunkPos) -> Vec<&'static str> {
        world.stream(&[to]);
        while !world.is_settled() {
            world.stream(&[to]);
        }
        happened(world, HERE)
    }

    fn happened(world: &mut World, at: ChunkPos) -> Vec<&'static str> {
        let name = |event: ChunkEvent| match event {
            ChunkEvent::Generated(pos) if pos == at => Some("generated"),
            ChunkEvent::Loaded(pos) if pos == at => Some("loaded"),
            ChunkEvent::Evicted { pos, .. } if pos == at => Some("evicted"),
            _ => None,
        };
        world.chunks.take_events().into_iter().filter_map(name).collect()
    }

    #[test]
    fn all_that_happens_to_a_chunk_is_told_once() {
        let mut world = made::world(1, 1);
        assert_eq!(go(&mut world, HERE), ["generated", "loaded"]);
        assert!(happened(&mut world, HERE).is_empty());
        assert_eq!(go(&mut world, AWAY), ["evicted"]);
        assert_eq!(go(&mut world, HERE), ["loaded"], "it was generated before");
    }

    #[test]
    fn land_is_made_as_far_as_players_see_but_only_loaded_near_them() {
        const FAR: i32 = 5;
        let mut world = made::world(1, 1);
        go(&mut world, HERE);
        let loaded = world.chunks.count();
        world.see_far(FAR);
        while !world.chunks.has_far() {
            world.stream(&[HERE]);
            // The nearest first.
            let there: Vec<_> = HERE.within(FAR).iter().map(|pos| world.chunks.has(pos)).collect();
            let after = there.iter().skip_while(|&&is| is).filter(|&&is| is).count();
            assert!(after < MAX_FAR_PENDING, "{after}");
        }
        assert!(HERE.within(FAR).iter().all(|pos| world.chunks.has(pos) && world.land.has(*pos)));
        assert_eq!(world.chunks.count(), loaded);
        // Those that are needed after all are loaded as they are.
        let generated =
            |events: Vec<ChunkEvent>| events.iter().filter(|e| matches!(e, ChunkEvent::Generated(_))).count();
        world.chunks.take_events();
        world.see_far(0);
        go(&mut world, ChunkPos::new(HERE.x + 2, HERE.z));
        assert_eq!(generated(world.chunks.take_events()), 0);
    }

    #[test]
    fn chunks_stay_as_they_are_however_land_is_generated_later() {
        let mut sim = made::sim(1, 1);
        let p = IVec3::new(8, made::GROUND + 30, 8);
        sim.world.set(p, Block::Planks);
        sim.world.survey(usize::MAX);
        let before: Vec<_> =
            sim.world.chunks.in_memory().map(|&pos| (pos, sim.world.known_chunk(pos).unwrap())).collect();
        // A version of the game that makes other land.
        let other = Arc::new(Land::new(1));
        assert_ne!(other.top(8, 8), sim.world.land.top(8, 8));
        let save = sim.save().reread().unwrap();
        let mut world = Sim::load_on(&save, 1, Some(other)).unwrap().around.world;
        for to in [HERE, AWAY, HERE] {
            go(&mut world, to);
            for (pos, chunk) in &before {
                let now = world.known_chunk(*pos).unwrap();
                // Grass may grow meanwhile.
                let is_grass = |b: Block| b == Block::Air || b.is_tall_grass() || b.is_grass_top();
                assert!(now.unlike(chunk).iter().all(|c| is_grass(c.1) && is_grass(c.2)), "{pos:?}");
                assert_eq!(now.levels(), chunk.levels());
            }
            assert_eq!(world.land.ground(8, 8), sim.world.land.ground(8, 8));
        }
        // Only what's new is like that.
        assert!(!before.iter().any(|(pos, _)| *pos == AWAY));
        let there = generated_for_a_test(1, AWAY);
        assert!(world.known_chunk(AWAY).unwrap().unlike(&there).len() < 200);
    }

    #[test]
    fn chunks_that_are_not_loaded_are_packed_and_can_be_changed() {
        let mut world = made::world(1, 1);
        go(&mut world, HERE);
        let (p, before) = (IVec3::new(8, made::GROUND + 30, 8), world.known_chunk(HERE).unwrap());
        go(&mut world, AWAY);
        let is_packed = |world: &World| matches!(world.chunks.share(&HERE), Some(Stored::Packed(_)));
        world.chunks.pack(usize::MAX);
        assert!(is_packed(&world) && world.known_chunk(HERE).unwrap().runs() == before.runs());
        std::mem::take(world.chunks.unsaved());
        world.set(p, Block::Planks);
        assert_eq!(std::mem::take(world.chunks.unsaved()), HashSet::from_iter([HERE]));
        assert!(!is_packed(&world));
        world.chunks.pack(usize::MAX);
        assert!(is_packed(&world) && world.known_block(p) == Some(Block::Planks));
        go(&mut world, HERE);
        assert_eq!(world.at(p), Some(Block::Planks));
        assert!(world.chunks.make(HERE).is_none(), "there's only ever one");
    }

    #[test]
    fn chunks_that_were_unpacked_but_are_not_wanted_any_more_are_packed_again() {
        let mut world = made::world(1, 1);
        go(&mut world, HERE);
        go(&mut world, AWAY);
        world.chunks.pack(usize::MAX);
        // They turn back before it's there.
        world.stream(&[HERE]);
        go(&mut world, AWAY);
        world.chunks.pack(usize::MAX);
        let whole = world
            .chunks
            .in_memory()
            .filter(|pos| !world.chunks.is_loaded(pos) && matches!(world.chunks.share(pos), Some(Stored::Whole(_))));
        assert_eq!(whole.count(), 0);
    }

    #[test]
    fn a_chunk_is_told_of_as_it_was_when_it_was_evicted() {
        let mut world = made::world(1, 1);
        go(&mut world, HERE);
        let p = IVec3::new(8, made::GROUND + 30, 8);
        world.set(p, Block::Planks);
        world.stream(&[AWAY]);
        let here = |event: &ChunkEvent| match event {
            ChunkEvent::Evicted { pos, chunk, .. } if *pos == HERE => Some(chunk.at(p)),
            _ => None,
        };
        assert_eq!(world.chunks.take_events().iter().find_map(here), Some(Block::Planks));
        go(&mut world, HERE);
        assert_eq!(world.at(p), Some(Block::Planks), "it's still there");
    }

    #[test]
    fn those_that_are_generated_but_not_loaded_are_told_of() {
        let mut world = made::world(1, 1);
        world.make_chunk(AWAY);
        assert_eq!(happened(&mut world, AWAY), ["generated"]);
    }

    /// What's known of a chunk, apart from its blocks. First what's only for loaded ones, then what's also for saved ones.
    fn known_of(world: &World, pos: ChunkPos) -> [Vec<&'static str>; 2] {
        let is_in = |p: &IVec3| ChunkPos::of_block(p.x, p.z) == pos;
        let forage = &world.forage;
        let of_loaded = [
            ("caught up", world.caught_up.contains(&pos)),
            ("unslid", world.unslid.contains(&pos)),
            ("windswept", world.windswept.contains_key(&pos)),
            ("ground", world.chunks.grounds.contains_key(&pos)),
            ("ground until", world.ground_until.contains_key(&pos)),
            ("soils", world.soils.contains_key(&pos)),
            ("grown", world.grown.contains_key(&pos)),
            ("animal beds", world.animal_beds.iter().any(is_in)),
            ("bones", world.bones.iter().any(is_in)),
            ("hearts", world.hearts.iter().any(is_in)),
            ("turners", world.turners.places().any(is_in)),
            ("tilled", world.tilled.places().any(is_in)),
            ("forage", forage.grows_in(pos)),
        ];
        let of_saved = [
            ("buried", world.chunks.buried.contains_key(&pos)),
            ("fills", world.chunks.fills.contains_key(&pos)),
            ("snowed", world.snowed.contains_key(&pos)),
            ("waters", world.chunks.waters.contains_key(&pos)),
            ("stripped", forage.stripped.contains_key(&pos)),
            ("tended", world.tended.contains_key(&pos)),
        ];
        let known = |all: &[(&'static str, bool)]| all.iter().filter(|(_, is)| *is).map(|(name, _)| *name).collect();
        [known(&of_loaded), known(&of_saved)]
    }

    /// Have something of everything known of a loaded chunk.
    fn know_all(world: &mut World, pos: ChunkPos) {
        let p = IVec3::new(pos.x * 16 + 8, made::GROUND + 30, pos.z * 16 + 8);
        for (y, block) in [(0, Block::Axle), (2, Block::SmallBed)] {
            world.put(p + IVec3::Y * y, block);
        }
        for set in [&mut world.caught_up, &mut world.unslid] {
            set.insert(pos);
        }
        world.windswept.insert(pos, PlaceSet::default());
        world.grown.insert(pos, 0.0);
        world.chunks.grounds.insert(pos, Vec::new());
        world.ground_until.insert(pos, 0.0);
        world.soils.insert(pos, Default::default());
        world.forage.stripped.or_default(pos).insert(p);
        world.chunks.buried.or_default(pos);
        world.chunks.fills.or_default(pos);
        world.snowed.insert(pos, 0.0);
        world.chunks.waters.or_default(pos);
        world.tended.insert(pos, 0);
    }

    #[test]
    fn what_is_known_of_loaded_chunks_is_let_go_of_with_them() {
        let mut world = made::world(1, 1);
        go(&mut world, HERE);
        know_all(&mut world, HERE);
        let [of_loaded, of_saved] = known_of(&world, HERE);
        assert_eq!((of_loaded.len(), of_saved.len()), (10, 6), "{of_loaded:?} {of_saved:?}");
        go(&mut world, AWAY);
        assert_eq!(known_of(&world, HERE), [vec![], of_saved]);
        // What's in it is found again.
        go(&mut world, HERE);
        let found = known_of(&world, HERE)[0].clone();
        assert!(["turners", "animal beds", "forage"].iter().all(|name| found.contains(name)), "{found:?}");
    }

    #[test]
    fn what_is_known_where_there_is_no_chunk_is_let_go_of() {
        let mut world = made::world(1, 1);
        go(&mut world, HERE);
        let other = ChunkPos::new(-20, 0);
        world.chunks.buried.or_default(other);
        world.chunks.note(other);
        assert_eq!(known_of(&world, other), [vec![], vec!["buried"]]);
        go(&mut world, ChunkPos::new(1, 0));
        assert_eq!(known_of(&world, other), NOTHING);
    }

    #[test]
    fn those_that_are_kept_stay_loaded() {
        let mut world = made::world(1, 1);
        go(&mut world, HERE);
        world.chunks.keep(HashSet::from_iter([HERE]));
        assert!(go(&mut world, AWAY).is_empty());
        world.chunks.keep(HashSet::default());
        assert_eq!(go(&mut world, AWAY), ["evicted"], "nobody moved");
    }
}
