//! Makes chunks again from what's in a world's file.

use crate::Block;
use crate::chunk::{ChunkPos, SIZE, all_columns};
use crate::chunk_manager::{Packed, Stored as Kept};
use crate::currents::{self, Borders, Within};
use crate::generate::Species;
use crate::growing::{Growing, Stage};
use crate::land::Surveyed;
use crate::overview::share;
use crate::places::{PlaceSet, Places};
use crate::saved::{Chunk, Water, from_bytes, out_of};
use crate::shelf::Shelf;
use crate::torus::settle_chunk;
use glam::IVec3;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use taiga_matter::block::is_work;
use taiga_matter::water::{FULL, around_block, kept, sixteenths};

/// A chunk from a save, with all that's kept by chunk, ready to be put where it is. Several can be made at once.
pub struct Restored {
    pub blocks: Kept,
    /// Unless that's known.
    pub surveyed: Option<Surveyed>,
    pub has_work: bool,
    pub trees: Vec<Growing>,
    pub tended: Option<i64>,
    pub stripped: PlaceSet<IVec3>,
    pub snowed: Option<f64>,
    pub borders: Borders,
    pub currents: Within,
    /// By column, as they were saved.
    pub waters: Vec<Water>,
    pub buried: Places<IVec3, u8>,
    pub fills: Places<IVec3, u8>,
}

/// What goes over the borders of a chunk.
fn borders(chunk: &Chunk) -> currents::Borders {
    let mut borders = currents::Borders::default();
    for c in chunk.borders.iter().filter(|c| c.side < 4 && i32::from(c.along) < SIZE) {
        borders[c.side as usize].push(currents::Crossing { along: c.along.into(), y: c.y, flow: c.flow });
    }
    borders
}

impl Restored {
    /// What a save has of a chunk, unless it's not whole. It's packed if it `packs`. What it looks like is only worked out if it's
    /// `new` to `Land`.
    pub fn of(pos: ChunkPos, chunk: &Chunk, packs: bool, new: bool, unclear: &mut Vec<String>) -> Option<Self> {
        let blocks = packed_of(pos, chunk, unclear)?;
        let trees: Vec<_> = growing(pos, chunk, unclear).collect();
        let mut within = chunk.currents.clone();
        within.sort_unstable();
        let buried = chunk.buried.iter().filter(|(_, layers)| *layers > 0);
        // With the ice around blocks: under a roof, nothing else would put that back.
        let fill = |saved: u8| kept(sixteenths(saved).min(16), around_block(saved));
        let mut fills: Places<_, _> = chunk.fills.iter().map(|&(at, saved)| (out_of(pos, at), fill(saved))).collect();
        if !chunk.soaks && blocks.may_have(Block::holds_water) {
            let whole = blocks.chunk();
            let corner = IVec3::new(pos.x, 0, pos.z) * SIZE;
            fills.extend(dry_under_water(&whole).map(|p| (corner + p, (FULL * 16.0) as u8)));
        }
        Some(Self {
            surveyed: new.then(|| surveyed(pos, &blocks.chunk(), &trees, chunk)),
            has_work: blocks.may_have(|b| b != Block::Air && is_work(b)),
            blocks: if packs { blocks } else { Kept::Whole(blocks.chunk()) },
            trees,
            tended: chunk.trees_at,
            stripped: chunk.stripped.iter().map(|&at| out_of(pos, at)).collect(),
            snowed: chunk.snowed,
            borders: borders(chunk),
            currents: within,
            waters: chunk.waters.clone(),
            buried: buried.map(|&(at, layers)| (out_of(pos, at), layers.min(8))).collect(),
            fills,
        })
    }
}

impl Shelf {
    /// A chunk that's in the file, to put it in the world. It's packed if it `packs`.
    pub fn restored(&self, pos: ChunkPos, packs: bool, new: bool) -> Result<Option<Restored>, String> {
        self.look(pos, |pos, chunk, unclear| Restored::of(pos, chunk, packs, new, unclear))
    }

    /// Only its blocks.
    pub fn blocks(&self, pos: ChunkPos) -> Result<Option<Arc<crate::chunk::Chunk>>, String> {
        self.look(pos, blocks_of)
    }

    /// Only what goes over its borders.
    pub fn borders(&self, pos: ChunkPos) -> Result<Option<currents::Borders>, String> {
        self.look(pos, |_, chunk, _| Some(borders(chunk)))
    }

    /// What it's like from afar. Its blocks are only read if something that shows is no longer in the game.
    pub fn far(&self, pos: ChunkPos) -> Result<Option<Surveyed>, String> {
        let saved = self.saved_far(pos)?.and_then(|far| Surveyed::of_saved(pos, far));
        saved.map_or_else(|| self.surveyed(pos), |surveyed| Ok(Some(surveyed)))
    }

    /// The same, from its blocks.
    fn surveyed(&self, pos: ChunkPos) -> Result<Option<Surveyed>, String> {
        self.look(pos, |pos, chunk, unclear| {
            let whole = blocks_of(pos, chunk, unclear)?;
            let trees: Vec<_> = growing(pos, chunk, unclear).collect();
            Some(surveyed(pos, &whole, &trees, chunk))
        })
    }

    fn look<T>(
        &self,
        pos: ChunkPos,
        look: impl FnOnce(ChunkPos, &Chunk, &mut Vec<String>) -> Option<T>,
    ) -> Result<Option<T>, String> {
        let Some(chunk) = self.chunk(pos)? else { return Ok(None) };
        let mut unclear = Vec::new();
        let seen = look(settle_chunk(pos), &chunk, &mut unclear);
        self.leave_out(unclear);
        Ok(seen)
    }

    /// All chunks in the file, as they're saved.
    pub fn all(&self) -> Result<BTreeMap<(i32, i32), Chunk>, String> {
        let (mut all, mut last) = (BTreeMap::new(), None);
        loop {
            let some = self.next(last, BATCH)?;
            let Some((pos, _)) = some.last() else { return Ok(all) };
            last = Some(*pos);
            for (pos, bytes) in some {
                all.insert(pos, from_bytes(&bytes)?);
            }
        }
    }

    /// Look at the blocks of all chunks in the file but some, several at once, though only a few are ever in memory. Then
    /// `take` what was seen of some of them, in order by x and then by z.
    pub(crate) fn look_at_all<T: Send>(
        &self,
        but: impl Fn(ChunkPos) -> bool,
        look: impl Fn(ChunkPos, Arc<crate::chunk::Chunk>) -> T + Sync,
        mut take: impl FnMut(Vec<T>),
    ) -> Result<(), String> {
        let mut last = None;
        loop {
            let mut some = self.next(last, BATCH)?;
            let Some((pos, _)) = some.last() else { return Ok(()) };
            last = Some(*pos);
            some.retain(|((x, z), _)| !but(ChunkPos::new(*x, *z)));
            let seen = share(some.len(), &AtomicBool::new(false), |i| {
                let ((x, z), bytes) = &some[i];
                let (pos, mut unclear) = (ChunkPos::new(*x, *z), Vec::new());
                let blocks = blocks_of(pos, &from_bytes(bytes)?, &mut unclear);
                self.leave_out(unclear);
                Ok(blocks.map(|blocks| look(pos, blocks)))
            });
            let seen: Vec<Result<Option<T>, String>> = seen.expect("nobody cancels it");
            take(seen.into_iter().filter_map(Result::transpose).collect::<Result<_, _>>()?);
        }
    }
}

/// How many chunks are read from the file at a time when all of them are gone through.
const BATCH: usize = 256;

fn surveyed(pos: ChunkPos, whole: &crate::chunk::Chunk, trees: &[Growing], chunk: &Chunk) -> Surveyed {
    Surveyed::new(pos, whole, trees.iter().filter_map(Growing::tree).collect(), chunk.dens.clone())
}

/// The blocks of a chunk, unless it's not whole.
fn packed_of(pos: ChunkPos, chunk: &Chunk, unclear: &mut Vec<String>) -> Option<Kept> {
    let packed = Packed::of_saved(&chunk.blocks, &chunk.lakes, |name| _ = known(None::<Block>, name, unclear));
    if packed.is_none() {
        unclear.push(format!("the chunk at {}, {}", pos.x, pos.z));
    }
    Some(Kept::Packed(Arc::new(packed?)))
}

fn blocks_of(pos: ChunkPos, chunk: &Chunk, unclear: &mut Vec<String>) -> Option<Arc<crate::chunk::Chunk>> {
    Some(packed_of(pos, chunk, unclear)?.chunk())
}

fn growing(pos: ChunkPos, chunk: &Chunk, unclear: &mut Vec<String>) -> impl Iterator<Item = Growing> {
    chunk.growing.iter().filter_map(move |g| {
        let species = known(Species::grown_named(&g.species), &g.species, unclear)?;
        let stage = [Stage::Sapling, Stage::Young, Stage::Full, Stage::Giant].get(usize::from(g.stage)).copied();
        let (ground, stage) = (out_of(pos, g.ground), stage.unwrap_or(Stage::Full));
        Some(Growing { ground, species, stage, age: g.age, height: g.height, most: g.most })
    })
}

/// Notes what's no longer in the game.
pub fn known<T>(found: Option<T>, name: &str, unclear: &mut Vec<String>) -> Option<T> {
    if found.is_none() && !unclear.iter().any(|u| u == name) {
        unclear.push(name.into());
    }
    found
}

/// The blocks in a chunk, by their place in it, that water stood on before it could be around them, in worlds from before
/// that. Without water, it'd hang in the air over them.
fn dry_under_water(chunk: &crate::chunk::Chunk) -> impl Iterator<Item = IVec3> {
    all_columns().flat_map(move |(x, z)| {
        let mut under_water = false;
        let down = chunk.column(x, z).iter().enumerate().rev();
        let dry = down.filter(|&(_, &block)| {
            let is_dry = under_water && block.holds_water();
            under_water = is_dry || block.is_wet();
            is_dry
        });
        dry.map(|(y, _)| IVec3::new(x, y as i32, z)).collect::<Vec<_>>()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ranks::Sorts;

    #[test]
    fn water_that_stood_on_a_slab_gets_around_it() {
        let mut chunk = crate::chunk::Chunk::default();
        (10..12).for_each(|y| chunk.set(1, y, 1, Block::Slab));
        chunk.set(1, 12, 1, Block::Water);
        // Also what was frozen by then.
        chunk.set(4, 11, 1, Block::Slab);
        chunk.set(4, 12, 1, Block::Ice);
        chunk.set(7, 11, 1, Block::Slab);
        let mut cells: Vec<_> = dry_under_water(&chunk).collect();
        cells.sort_by_rank(|p| (p.x, p.y));
        assert_eq!(cells, [IVec3::new(1, 10, 1), IVec3::new(1, 11, 1), IVec3::new(4, 11, 1)]);
    }
}
