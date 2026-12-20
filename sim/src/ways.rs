//! Where in the whole world animals can go: what's land to those that walk, and water to those that swim.
//!
//! It's known by chunk. At first that's a guess from the seed: big lakes and the ocean for each square of 4 by 4 chunks, and
//! then rivers and the lakes and ponds that they go through. Rivers are too narrow to stop anyone who walks. Chunks that were generated are looked at instead, and those that were changed
//! are again when they're evicted, so what players build and dig counts. Loaded ones aren't kept up to date: the animals
//! there are real, and find out for themselves.
//!
//! Nothing of it is saved, as it's quick to work out again. That's done in the background, once somebody asks for it.

use crate::chunk::{Chunk, ChunkPos, SIZE, all_columns};
use crate::chunk_manager::{ChunkEvent, ChunkListener, ChunkManager};
use crate::fish::DEPTH;
use crate::overview::{overview, share};
use crate::torus::AROUND;
use crate::{Block, Land};
use glam::IVec2;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::thread::JoinHandle;

/// How many chunks there are around the world.
pub const CHUNKS: i32 = AROUND / SIZE;
/// How wide the squares are that it's guessed for, in chunks.
const SQUARE: i32 = 4;
const _: () = assert!(CHUNKS / 2 % SQUARE == 0);

/// Something that's so or not for each chunk of the world.
#[derive(Clone, Serialize, Deserialize)]
struct Bits(Vec<u64>);

impl Bits {
    fn all(is: bool) -> Self {
        Self(vec![if is { u64::MAX } else { 0 }; ((CHUNKS * CHUNKS) as usize).div_ceil(64)])
    }

    fn get(&self, i: usize) -> bool {
        self.0[i / 64] >> (i % 64) & 1 == 1
    }

    fn set(&mut self, i: usize, is: bool) {
        self.0[i / 64] = self.0[i / 64] & !(1 << (i % 64)) | u64::from(is) << (i % 64);
    }
}

fn index(pos: ChunkPos) -> usize {
    (pos.z.rem_euclid(CHUNKS) * CHUNKS + pos.x.rem_euclid(CHUNKS)) as usize
}

/// Whether the water in a column, given from the bottom up, is too deep to walk through. Ice and snow on it don't count, nor
/// do leaves over it. Anything else to stand on does, like a bridge.
fn is_deep(column: &[Block]) -> bool {
    let is_wet = |b: Block| b.is_water() || b.is_ice();
    let holds = |b: Block| b.is_solid() && !b.is_any_ice() && !b.is_snow() && !b.is_leaves();
    let over_ground = column.iter().rev().take_while(|b| !holds(**b));
    over_ground.filter(|b| is_wet(**b)).count() >= DEPTH as usize
}

/// Whether animals can walk through each chunk, and swim.
#[derive(Clone, Serialize, Deserialize)]
pub struct Ways {
    walk: Bits,
    swim: Bits,
}

impl Ways {
    pub(crate) fn all_land() -> Self {
        Self { walk: Bits::all(true), swim: Bits::all(false) }
    }

    /// As far as it can be told without generating anything.
    pub fn guess(land: &Land) -> Self {
        let mut ways = Self::all_land();
        let squares = CHUNKS / SQUARE;
        let look = |p: IVec2| land.seems_deep(p.x, p.y);
        let never = AtomicBool::new(false);
        let deep = overview((squares as usize, squares as usize), &never, look).expect("it isn't cancelled");
        let is_deep = |x: i32, z: i32| deep[(z.rem_euclid(squares) * squares + x.rem_euclid(squares)) as usize];
        let corner = |i: i32| i * SQUARE - CHUNKS / 2;
        let chunks = |x: i32, z: i32| {
            (0..SQUARE).flat_map(move |dx| (0..SQUARE).map(move |dz| ChunkPos::new(corner(x) + dx, corner(z) + dz)))
        };
        let is_shore = |x: i32, z: i32| (-1..=1).any(|dx| (-1..=1).any(|dz| is_deep(x + dx, z + dz) != is_deep(x, z)));
        let all = || (0..squares).flat_map(|z| (0..squares).map(move |x| (x, z)));
        all()
            .filter(|&(x, z)| is_deep(x, z))
            .for_each(|(x, z)| chunks(x, z).for_each(|pos| ways.set(pos, false, true)));
        // Along shores, each chunk is looked at.
        let shores: Vec<_> = all().filter(|&(x, z)| is_shore(x, z)).flat_map(|(x, z)| chunks(x, z)).collect();
        let wet = share(shores.len(), &never, |i| {
            // The middles of its quarters.
            let [near, far] = [SIZE / 4, SIZE * 3 / 4];
            let spots = [(near, near), (near, far), (far, near), (far, far)];
            spots.iter().filter(|(x, z)| look(IVec2::new(shores[i].x * SIZE + x, shores[i].z * SIZE + z))).count()
        });
        for (pos, wet) in shores.iter().zip(wet.expect("it isn't cancelled")) {
            ways.set(*pos, wet < 4, wet > 0);
        }
        for deep in land.also_deep() {
            deep.some.iter().for_each(|pos| ways.swim.set(index(*pos), true));
            deep.all.iter().for_each(|pos| ways.walk.set(index(*pos), false));
        }
        ways
    }

    pub(crate) fn set(&mut self, pos: ChunkPos, walk: bool, swim: bool) {
        self.walk.set(index(pos), walk);
        self.swim.set(index(pos), swim);
    }

    /// A chunk is like this. One column to stand on is enough to walk through it, so water stops nobody unless it's wider
    /// than a chunk.
    pub fn see(&mut self, pos: ChunkPos, chunk: &Chunk) {
        let deep = all_columns().filter(|&(x, z)| is_deep(chunk.under_sky(x, z))).count();
        self.set(pos, deep < (SIZE * SIZE) as usize, deep > 0);
    }

    pub fn can_walk(&self, pos: ChunkPos) -> bool {
        self.walk.get(index(pos))
    }

    pub fn can_swim(&self, pos: ChunkPos) -> bool {
        self.swim.get(index(pos))
    }

    /// Which land each chunk is part of, in rows from the north, starting at the origin: nobody can walk from one to another.
    /// 0 is water, and 1 the largest.
    pub fn lands(&self) -> Vec<u32> {
        let mut lands = vec![0; (CHUNKS * CHUNKS) as usize];
        let mut sizes = Vec::new();
        for start in 0..lands.len() {
            if lands[start] != 0 || !self.walk.get(start) {
                continue;
            }
            let id = sizes.len() as u32 + 1;
            lands[start] = id;
            let (mut found, mut size) = (vec![start], 0);
            while let Some(i) = found.pop() {
                size += 1;
                let (x, z) = (i as i32 % CHUNKS, i as i32 / CHUNKS);
                for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let next = index(ChunkPos { x: x + dx, z: z + dz });
                    if lands[next] == 0 && self.walk.get(next) {
                        lands[next] = id;
                        found.push(next);
                    }
                }
            }
            sizes.push(size);
        }
        let mut order: Vec<_> = (0..sizes.len()).collect();
        order.sort_by_key(|&i| std::cmp::Reverse(sizes[i]));
        let mut rank = vec![0; sizes.len() + 1];
        order.iter().enumerate().for_each(|(rank_of, &i)| rank[i + 1] = rank_of as u32 + 1);
        lands.iter_mut().for_each(|id| *id = rank[*id as usize]);
        lands
    }
}

/// What's changed in a world.
pub(crate) struct Seen(Vec<(ChunkPos, Arc<Chunk>)>);

impl Seen {
    pub fn of(chunks: &ChunkManager) -> Self {
        Self(chunks.changed().filter_map(|pos| Some((*pos, chunks.known(pos)?.clone()))).collect())
    }

    /// Have the ways be as they are with that, and with the land that was generated already.
    pub fn change(&self, ways: &mut Ways, land: &Land) {
        land.made_since(0).into_iter().for_each(|pos| ways.see(pos, &land.chunk(pos)));
        self.0.iter().for_each(|(pos, chunk)| ways.see(*pos, chunk));
    }
}

/// The `Ways` of a world that's being played.
pub struct WaysNow {
    land: Arc<Land>,
    ways: Option<Ways>,
    /// Working them out, if somebody asked. What was seen meanwhile comes after.
    job: Option<JoinHandle<Ways>>,
    seen: Vec<(ChunkPos, Arc<Chunk>)>,
}

impl WaysNow {
    pub fn new(land: Arc<Land>) -> Self {
        Self { land, ways: None, job: None, seen: Vec::new() }
    }

    /// `None` while they're being worked out, unless it `waits`.
    pub fn get(&mut self, chunks: &ChunkManager, waits: bool) -> Option<&Ways> {
        if self.ways.is_none() {
            let job = self.job.take().unwrap_or_else(|| self.start(chunks));
            if waits || job.is_finished() {
                let mut ways = job.join().expect("looking at land doesn't panic");
                self.seen.drain(..).for_each(|(pos, chunk)| ways.see(pos, &chunk));
                self.ways = Some(ways);
            } else {
                self.job = Some(job);
            }
        }
        self.ways.as_ref()
    }

    fn start(&self, chunks: &ChunkManager) -> JoinHandle<Ways> {
        let (land, seen) = (self.land.clone(), Seen::of(chunks));
        // Guessing starts threads of its own.
        crate::background::lead("ways", move || {
            let mut ways = Ways::guess(&land);
            seen.change(&mut ways, &land);
            ways
        })
    }
}

impl ChunkListener for WaysNow {
    fn hear(&mut self, events: &[ChunkEvent]) {
        // Until somebody asks, there's nothing to keep up to date.
        if self.ways.is_none() && self.job.is_none() {
            return;
        }
        for event in events {
            let (pos, chunk) = match event {
                ChunkEvent::Generated(pos) => (*pos, Arc::new(self.land.chunk(*pos))),
                ChunkEvent::Evicted { pos, chunk, changed: true } => (*pos, chunk.clone()),
                ChunkEvent::Loaded(_) | ChunkEvent::Evicted { .. } | ChunkEvent::Noted { .. } => continue,
            };
            match &mut self.ways {
                Some(ways) => ways.see(pos, &chunk),
                None => self.seen.push((pos, chunk)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{World, made};
    use Block::{Air, Ice, Mud, Planks, Snow, SpruceLeaves, Stone, Water};
    use glam::IVec3;

    #[test]
    fn deep_water_is_what_nobody_can_stand_in() {
        assert!(is_deep(&[Stone, Mud, Water, Water]));
        assert!(is_deep(&[Mud, Water, Water, Ice, Snow]), "lakes that froze over aren't land");
        assert!(is_deep(&[Mud, Water, Water, Air, Air, SpruceLeaves]));
        assert!(!is_deep(&[Stone, Mud, Water]));
        assert!(!is_deep(&[Stone, Mud]));
        assert!(!is_deep(&[Mud, Water, Water, Air, Planks]), "it's a bridge");
        assert!(!is_deep(&[Mud, Water, Water, Water, Stone, Mud]), "the water is in a cave");
    }

    /// Only water this deep, but for a row of planks over it along x, this many blocks long.
    fn lake(bridge: i32) -> Chunk {
        let mut chunk = Chunk::default();
        for (x, z) in all_columns() {
            chunk.set(x, 0, z, Mud);
            (1..5).for_each(|y| chunk.set(x, y, z, Water));
        }
        (0..bridge).for_each(|x| chunk.set(x, 6, 3, Planks));
        chunk
    }

    #[test]
    fn water_splits_land_until_there_is_a_bridge() {
        let mut ways = Ways::all_land();
        let count = |ways: &Ways| ways.lands().into_iter().max().unwrap();
        // All the way around the world.
        (0..CHUNKS).for_each(|z| ways.see(ChunkPos::new(10, z), &lake(0)));
        assert_eq!(count(&ways), 1, "there's still the other way around");
        (0..CHUNKS).for_each(|z| ways.see(ChunkPos::new(-10, z), &lake(0)));
        let lands = ways.lands();
        let land = |x: i32| lands[index(ChunkPos::new(x, 5))];
        assert_eq!((land(0), land(500), land(-500), land(10)), (2, 1, 1, 0));
        assert!(ways.can_swim(ChunkPos::new(10, 5)) && !ways.can_walk(ChunkPos::new(10, 5)));
        ways.see(ChunkPos::new(10, 5), &lake(SIZE));
        assert_eq!(count(&ways), 1);
        assert!(ways.can_swim(ChunkPos::new(10, 5)), "fish go under it");
    }

    #[test]
    fn what_is_built_counts_once_it_is_out_of_sight() {
        let mut world: World = made::world(1, 1);
        // The middle of a lake: they're in the middle of squares.
        let p = IVec3::new(made::LAKES / 2, made::GROUND + 2, made::LAKES / 2);
        let (here, away) = (ChunkPos::of_block(p.x, p.z), ChunkPos::new(0, 0));
        let mut now = WaysNow::new(world.land.clone());
        assert!(now.get(&world.chunks, true).unwrap().can_swim(here));
        let mut go = |world: &mut World, to: ChunkPos| {
            world.stream(&[to]);
            while !world.is_settled() {
                world.stream(&[to]);
            }
            now.hear(&world.chunks.take_events());
            now.get(&world.chunks, true).unwrap().can_walk(here)
        };
        assert!(!go(&mut world, here));
        world.set(p, Planks);
        assert!(!go(&mut world, here), "it's still loaded");
        assert!(go(&mut world, away));
        // As when it's loaded from a save.
        assert!(WaysNow::new(world.land.clone()).get(&world.chunks, true).unwrap().can_walk(here));
    }
}
