//! News as bytes, for a client elsewhere: only how it differs from what that was told last, which both sides keep.

use super::roll::{RollNews, RollSeen};
use super::{Answer, ChunkNews, News, Same, SameKnown, Shown};
use crate::air::Near;
use crate::animals::{ANIMAL, Animal};
use crate::chunk::{Chunk, ChunkPos, HEIGHT, SIZE};
use crate::cover;
use crate::hash::HashMap;
use crate::land::{LandKnown, LandNews, pack, unpack};
use crate::net::Message;
use crate::places::Places;
use crate::water::Surface;
use crate::wire::{Expect, In, Out, Rows, to_bytes};
use crate::world::Change;
use crate::{Block, TICK, vitals};
use glam::IVec3;
use std::sync::Arc;

/// What both sides know of what was told, so it has to be the same.
pub(crate) struct NewsKnown {
    heard: u64,
    same: SameKnown,
    death: Vec<u8>,
    chest: Vec<u8>,
    rooms: Vec<u8>,
    here: Vec<u8>,
    theirs: Vec<u8>,
    current: Vec<u8>,
    aurora: Vec<u8>,
    centers: Vec<u8>,
    others: Vec<Vec<u8>>,
    animals: RollSeen,
    geese: Rows<ANIMAL>,
    flocks: Vec<u8>,
    surfaces: Rows<7>,
    land: LandKnown,
    chunks: HashMap<ChunkPos, Known>,
    /// By row.
    cover: HashMap<usize, Vec<u8>>,
    /// How many bytes there were after each part of the last message, to find out what takes the most.
    pub parts: Vec<(&'static str, usize)>,
}

impl Default for NewsKnown {
    fn default() -> Self {
        Self {
            heard: 0,
            same: SameKnown::default(),
            death: Vec::new(),
            chest: Vec::new(),
            rooms: Vec::new(),
            here: Vec::new(),
            theirs: Vec::new(),
            current: Vec::new(),
            aurora: Vec::new(),
            centers: Vec::new(),
            others: Vec::new(),
            animals: RollSeen::default(),
            geese: Animal::rows(),
            flocks: Vec::new(),
            surfaces: Rows::new(2, [Expect::Same; 7]),
            land: LandKnown::default(),
            chunks: HashMap::default(),
            cover: HashMap::default(),
            parts: Vec::new(),
        }
    }
}

/// A chunk as it was told last.
struct Known {
    blocks: Blocks,
    buried: Layers,
    fills: Layers,
    /// What's stripped in it.
    rest: Vec<u8>,
}

type Layers = Option<Arc<Places<IVec3, u8>>>;

/// The server keeps them packed, as its own are changing. A client has them anyway.
enum Blocks {
    Packed(Vec<u8>),
    Shared(Arc<Chunk>),
}

impl NewsKnown {
    /// Time goes by before anything is told, so that that's no news.
    fn pass(&mut self) {
        let same = &mut self.same;
        if let Some(time) = In(&same.time).get::<f64>() {
            same.time = to_bytes(&(time + f64::from(TICK)));
        }
        if let Some(since) = In(&same.since_hurt).get::<f32>() {
            same.since_hurt = to_bytes(&(since + TICK));
        }
    }

    /// What a chunk is told as a change of: as it was told last, if it was.
    fn before(&self, pos: ChunkPos) -> Option<Arc<Chunk>> {
        match self.chunks.get(&pos).map(|known| &known.blocks) {
            Some(Blocks::Packed(packed)) => unpack(packed).map(Arc::new),
            Some(Blocks::Shared(chunk)) => Some(chunk.clone()),
            None => None,
        }
    }
}

const IS_SNOWED: u64 = 1;
const IS_WHOLE: u64 = 2;
const HAS_BURIED: u64 = 4;
const HAS_FILLS: u64 = 8;
const HAS_REST: u64 = 16;

const COLUMN: usize = HEIGHT as usize;
const COLUMNS: usize = (SIZE * SIZE) as usize;

/// Which cells of a chunk have another number of layers, and how many more, where none is 0.
fn layers_changed(was: &Layers, now: &Layers) -> Vec<(usize, i16)> {
    if let (Some(was), Some(now)) = (was, now)
        && Arc::ptr_eq(was, now)
    {
        return Vec::new();
    }
    let layers = |all: &Layers, p: &IVec3| all.as_ref().and_then(|all| all.get(p)).map_or(0, |n| n.wrapping_add(1));
    let more = |p: &IVec3| i16::from(layers(now, p)) - i16::from(layers(was, p));
    let all = [was, now].into_iter().flatten().flat_map(|all| all.keys());
    let mut changed: Vec<_> = all.map(|p| (Chunk::index(*p), more(p))).collect();
    changed.retain(|c| c.1 != 0);
    changed.sort_unstable();
    changed.dedup();
    changed
}

fn change_layers(was: Layers, pos: ChunkPos, changed: Vec<(usize, i16)>, is_some: bool) -> Option<Layers> {
    if !is_some {
        return Some(None);
    }
    let mut all = was.unwrap_or_default();
    if !changed.is_empty() {
        let layers = Arc::make_mut(&mut all);
        for (i, more) in changed {
            let p = (i < COLUMNS * COLUMN).then(|| Chunk::cell(pos, i))?;
            let was = i16::from(layers.get(&p).map_or(0, |n| n.wrapping_add(1)));
            match u8::try_from(was.checked_add(more)?).ok()? {
                0 => drop(layers.remove(&p)),
                n => drop(layers.insert(p, n - 1)),
            }
        }
    }
    Some(Some(all))
}

impl ChunkNews {
    fn write(&self, out: &mut Out, known: &mut NewsKnown) {
        let Self { pos, blocks, snowed, buried, fills, stripped } = self;
        let before = known.before(*pos);
        let packed = pack(blocks);
        let last = known.chunks.remove(pos);
        let (was_buried, was_fills, was_rest) =
            last.map_or_else(Default::default, |known| (known.buried, known.fills, known.rest));
        let rest = if stripped.is_empty() { Vec::new() } else { to_bytes(stripped) };
        let is = [
            (IS_SNOWED, *snowed),
            (IS_WHOLE, before.is_none()),
            (HAS_BURIED, buried.is_some()),
            (HAS_FILLS, fills.is_some()),
            (HAS_REST, rest != was_rest),
        ];
        out.int(pos.x.into());
        out.int(pos.z.into());
        out.uint(is.iter().filter(|is| is.1).map(|is| is.0).sum());
        match before {
            None => out.bytes(&packed),
            Some(before) => {
                // By how far apart they are in the list, as one layer of snow is from the next.
                let off = |(i, was, now): (usize, Block, Block)| (i, now as i16 - was as i16);
                out.cells(&blocks.unlike(&before).into_iter().map(off).collect::<Vec<_>>(), COLUMN);
                let levels =
                    before.levels().iter().zip(blocks.levels()).enumerate().filter(|(_, (was, now))| was != now);
                let levels: Vec<_> = levels.map(|(i, (_, now))| (i, *now)).collect();
                out.uint(levels.len() as u64);
                for (i, level) in levels {
                    out.0.push(i as u8);
                    out.uint(level.into());
                }
            }
        }
        out.cells(&layers_changed(&was_buried, buried), COLUMN);
        out.cells(&layers_changed(&was_fills, fills), COLUMN);
        if rest != was_rest {
            out.bytes(&rest);
        }
        let (buried, fills) = (buried.clone(), fills.clone());
        known.chunks.insert(*pos, Known { blocks: Blocks::Packed(packed), buried, fills, rest });
    }

    fn read(from: &mut In, known: &mut NewsKnown) -> Option<Self> {
        let pos = ChunkPos::new(from.int()? as i32, from.int()? as i32);
        let is = from.uint()?;
        let is = |what: u64| is & what != 0;
        let blocks = if is(IS_WHOLE) {
            Arc::new(unpack(from.bytes()?)?)
        } else {
            let mut chunk = known.before(pos)?;
            let changed = from.cells(COLUMN)?;
            let levels = (0..from.count()?).map(|_| Some((usize::from(from.byte()?), from.uint()?)));
            let levels = levels.collect::<Option<Vec<_>>>()?;
            if !changed.is_empty() || !levels.is_empty() {
                let chunk = Arc::make_mut(&mut chunk);
                for (i, off) in changed {
                    let now = |was: Block| Block::ALL.get((was as usize).checked_add_signed(off.into())?).copied();
                    chunk.tell_block(i, now).then_some(())?;
                }
                levels.into_iter().for_each(|(i, level)| chunk.tell_level(i, level as u16));
            }
            chunk
        };
        let last = known.chunks.remove(&pos);
        let (buried, fills, rest) = last.map_or_else(Default::default, |known| (known.buried, known.fills, known.rest));
        let buried = change_layers(buried, pos, from.cells(COLUMN)?, is(HAS_BURIED))?;
        let fills = change_layers(fills, pos, from.cells(COLUMN)?, is(HAS_FILLS))?;
        let rest = if is(HAS_REST) { from.bytes()?.to_vec() } else { rest };
        let stripped = if rest.is_empty() { Default::default() } else { In(&rest).get()? };
        let shared =
            Known { blocks: Blocks::Shared(blocks.clone()), buried: buried.clone(), fills: fills.clone(), rest };
        known.chunks.insert(pos, shared);
        Some(Self { pos, blocks, snowed: is(IS_SNOWED), buried, fills, stripped })
    }
}

/// Something that's only there if it's news.
fn write_new<T: serde::Serialize>(out: &mut Out, new: Option<&T>, known: &mut Vec<u8>) {
    out.0.push(new.is_some().into());
    if let Some(now) = new {
        out.news(now, known);
    }
}

fn read_new<T: serde::de::DeserializeOwned>(from: &mut In, known: &mut Vec<u8>) -> Option<Option<(T,)>> {
    Some(if from.uint()? == 0 { None } else { Some((from.news(known)?,)) })
}

/// What changed as a row of numbers, and back.
fn row_of(change: &Change) -> [i32; 4] {
    let Change { at, relit, gradual } = *change;
    [at.x, at.z, at.y, i32::from(relit) | i32::from(gradual) << 1]
}

fn change_of([x, z, y, how]: [i32; 4]) -> Change {
    Change { at: IVec3::new(x, y, z), relit: how & 1 != 0, gradual: how & 2 != 0 }
}

/// Where blocks changed: each as how far it is from the one before.
fn changes() -> Rows<4> {
    Rows::new(4, [Expect::Same; 4])
}

impl Message for News {
    type Told = NewsKnown;

    fn write(&self, known: &mut NewsKnown) -> Vec<u8> {
        let Self {
            heard,
            answers,
            not_saved,
            finished,
            opened,
            said,
            loading,
            ticks_per_second,
            same,
            death,
            chest,
            rooms,
            here,
            current,
            aurora,
            animals,
            flocks,
            noises,
            others,
            theirs,
            swung,
            centers,
            chunks,
            unloaded,
            changes: changed,
            land,
            skies,
            cover,
        } = self;
        known.pass();
        let mut out = Out::default();
        let mut parts = std::mem::take(&mut known.parts);
        parts.clear();
        out.int(heard.wrapping_sub(known.heard) as i64);
        known.heard = *heard;
        out.put(&(not_saved, finished, opened, said, loading, ticks_per_second));
        out.news(current, &mut known.current);
        out.news(aurora, &mut known.aurora);
        out.news(centers, &mut known.centers);
        write_new(&mut out, death.as_ref().map(|d| &d.0), &mut known.death);
        out.put(swung);
        out.put(noises);
        parts.push(("rest", out.0.len()));
        same.write(&mut out, &mut known.same, |name, at| parts.push((name, at)));

        write_new(&mut out, chest.as_ref().map(|c| &c.0), &mut known.chest);
        write_new(&mut out, rooms.as_ref().map(|r| &r.0), &mut known.rooms);
        write_new(&mut out, here.as_ref().map(|h| &h.0), &mut known.here);
        write_new(&mut out, theirs.as_ref().map(|t| &t.0), &mut known.theirs);
        parts.push(("chest, rooms, here", out.0.len()));
        out.uint(others.len() as u64);
        known.others.resize(others.len(), Vec::new());
        others.iter().zip(&mut known.others).for_each(|(look, known)| out.news(look, known));
        parts.push(("others", out.0.len()));

        match animals {
            Shown::Whole(all) => RollNews::all(all).write(&mut out),
            Shown::New(news) => news.write(&mut out),
        }
        parts.push(("animals", out.0.len()));
        known.geese.write(&mut out, flocks.iter().flat_map(|f| &f.geese).map(Animal::row).collect());
        let counts: Vec<_> = flocks.iter().map(|f| f.geese.len()).collect();
        out.news(&counts, &mut known.flocks);
        parts.push(("flocks", out.0.len()));

        out.uint(answers.len() as u64);
        for answer in answers {
            let is_surfaces = matches!(answer, Answer::Surfaces(_));
            out.0.push(is_surfaces.into());
            match answer {
                Answer::Surfaces(all) => known.surfaces.write(&mut out, all.iter().map(Surface::row).collect()),
                _ => out.put(answer),
            }
        }
        parts.push(("answers", out.0.len()));

        // Chunks are told by how their land was made.
        land.write(&mut out, &mut known.land);
        parts.push(("land", out.0.len()));
        out.put(unloaded);
        unloaded.iter().for_each(|pos| drop(known.chunks.remove(pos)));
        out.uint(chunks.len() as u64);
        chunks.iter().for_each(|chunk| chunk.write(&mut out, known));
        parts.push(("chunks", out.0.len()));
        let rows = changed.iter().map(row_of);
        changes().write(&mut out, rows.collect());
        parts.push(("changes", out.0.len()));

        out.put(skies);
        parts.push(("skies", out.0.len()));
        out.uint(cover.len() as u64);
        for (z, row) in cover {
            out.uint(*z as u64);
            let (known, now) = (known.cover.entry(*z).or_default(), row.concat());
            out.patch(known, &now);
            *known = now;
        }
        parts.push(("cover", out.0.len()));
        known.parts = parts;
        out.0
    }

    fn read(bytes: &[u8], known: &mut NewsKnown) -> Option<Self> {
        known.pass();
        let from = &mut In(bytes);
        known.heard = known.heard.wrapping_add(from.int()? as u64);
        let heard = known.heard;
        let (not_saved, finished, opened, said, loading, ticks_per_second) = from.get()?;
        let (current, aurora) = (from.news(&mut known.current)?, from.news(&mut known.aurora)?);
        let centers = from.news(&mut known.centers)?;
        let death = read_new::<Option<String>>(from, &mut known.death)?;
        let death = death.map(|(death,)| (death.map(|death| vitals::death_named(&death)),));
        let (swung, noises) = (from.get()?, from.get()?);
        let same = Same::read(from, &mut known.same)?;

        let chest = read_new(from, &mut known.chest)?;
        let (rooms, here) = (read_new(from, &mut known.rooms)?, read_new(from, &mut known.here)?);
        let theirs = read_new(from, &mut known.theirs)?;
        known.others.resize(from.count()?, Vec::new());
        let others = known.others.iter_mut().map(|known| from.news(known)).collect::<Option<_>>()?;

        let animals = Shown::Whole(known.animals.read(from)?.iter().map(Animal::of_row).collect::<Option<_>>()?);
        let mut geese = known.geese.read(from)?.into_iter();
        let counts: Vec<usize> = from.news(&mut known.flocks)?;
        let flock = |count| geese.by_ref().take(count).map(|row| Animal::of_row(&row)).collect::<Option<Vec<_>>>();
        let flocks = counts.into_iter().map(flock).map(|geese| geese.map(crate::geese::Flock::seen));
        let flocks = flocks.collect::<Option<_>>()?;

        let answers = (0..from.count()?).map(|_| {
            if from.uint()? == 0 {
                return from.get();
            }
            Some(Answer::Surfaces(known.surfaces.read(from)?.into_iter().map(Surface::of_row).collect()))
        });
        let answers = answers.collect::<Option<_>>()?;

        let land = LandNews::read(from, &mut known.land)?;
        let unloaded: Vec<ChunkPos> = from.get()?;
        unloaded.iter().for_each(|pos| drop(known.chunks.remove(pos)));
        let chunks = (0..from.count()?).map(|_| ChunkNews::read(from, known)).collect::<Option<_>>()?;
        let changes = changes().read(from)?.into_iter().map(change_of).collect();
        let skies = from.get::<Vec<Near>>()?;
        if !skies.iter().all(Near::is_whole) {
            return None;
        }
        let cover = (0..from.count()?).map(|_| {
            let z = usize::try_from(from.uint()?).ok().filter(|z| *z < cover::SPOTS)?;
            let known = known.cover.entry(z).or_default();
            *known = from.patch(known)?;
            Some((z, Arc::new(cover::row_from_bytes(known)?)))
        });
        let cover = cover.collect::<Option<_>>()?;
        Some(Self {
            heard,
            answers,
            not_saved,
            finished,
            opened,
            said,
            loading,
            ticks_per_second,
            same,
            death,
            chest,
            rooms,
            here,
            current,
            aurora,
            animals,
            flocks,
            noises,
            others,
            theirs,
            swung,
            centers,
            chunks,
            unloaded,
            changes,
            land,
            skies,
            cover,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::Seen;
    use crate::news::{Question, Teller};
    use crate::{Input, made};

    #[test]
    fn changes_are_told_as_they_are() {
        for (relit, gradual) in [(false, false), (true, false), (false, true)] {
            let change = Change { at: IVec3::new(-5, 60, 7), relit, gradual };
            assert!(change_of(row_of(&change)) == change);
        }
    }

    #[test]
    fn water_is_seen_to_flow_elsewhere_too() {
        let mut sim = made::sim(1, 3);
        let high = sim.player.pos.floor().as_ivec3() + IVec3::new(4, 3, 0);
        let (mut to, mut from) = <(NewsKnown, NewsKnown)>::default();
        let mut teller = Teller::default();
        let mut most = 0;
        for i in 0..60 {
            if i % 5 == 0 {
                sim.world.set(high, Block::Water);
            }
            (0..6).for_each(|_| sim.tick(&Input::default()));
            let mut news = teller.tell(&sim, Vec::new(), usize::MAX);
            news.answers = vec![sim.answer(&Question::Surfaces), sim.answer(&Question::Bed)];
            let read = News::read(&news.write(&mut to), &mut from).unwrap();
            let [Answer::Surfaces(real), bed] = &news.answers[..] else { panic!() };
            let [Answer::Surfaces(seen), seen_bed] = &read.answers[..] else { panic!() };
            assert!(bed == seen_bed && real.len() == seen.len());
            for (real, seen) in real.iter().zip(seen) {
                assert_eq!((real.x, real.y, real.z), (seen.x, seen.y, seen.z));
                // It's drawn the same.
                assert_eq!(real.row(), seen.row());
            }
            most = most.max(real.iter().filter(|s| s.velocity.length() > 0.1).count());
        }
        assert!(most > 3, "{most} columns flow");
    }

    #[test]
    fn land_far_away_is_told_of_as_it_is() {
        let mut sim = made::sim(1, 1);
        sim.world.see_far(4);
        sim.finish_far_view();
        // More than what's loaded, and it isn't there yet.
        let far = ChunkPos::containing(sim.player.pos).within(4);
        let far = || far.iter().filter(|pos| !sim.world.chunks.is_loaded(pos)).flat_map(|pos| pos.columns());
        assert!(far().count() > 0);
        let (mut to, mut from) = <(NewsKnown, NewsKnown)>::default();
        let mut client = Seen::new(1);
        assert!(far().all(|(x, z)| client.world.land.seen(x, z).is_none()));
        let news = Teller::default().tell(&sim, Vec::new(), usize::MAX);
        client.learn(News::read(&news.write(&mut to), &mut from).unwrap());
        for (x, z) in far() {
            let (told, real) = (&client.world.land, &sim.world.land);
            assert_eq!((told.seen(x, z), told.rock(x, z)), (real.seen(x, z), real.rock(x, z)));
            assert_eq!(told.tree_in(x, z), real.tree_in(x, z));
        }
    }

    #[test]
    fn every_block_is_told() {
        let (pos, p) = (ChunkPos::new(0, 0), |i: usize| IVec3::new(i as i32 % SIZE, 40, i as i32 / SIZE % SIZE));
        let (mut to, mut from) = <(NewsKnown, NewsKnown)>::default();
        let last = Block::ALL.len() - 1;
        // Whole at first, then what changed: from the first in the list to the last, and back.
        for number in [|i, _| i, |i, last| last - i, |i, _| i] {
            let mut chunk = Chunk::default();
            for i in 0..200 {
                let p = p(i);
                chunk.set(p.x, p.y, p.z, Block::ALL[number(i, last)]);
            }
            let blocks = Arc::new(chunk);
            let news =
                ChunkNews { pos, blocks, snowed: false, buried: None, fills: None, stripped: Default::default() };
            let mut out = Out::default();
            news.write(&mut out, &mut to);
            let read = ChunkNews::read(&mut In(&out.0), &mut from).unwrap();
            assert!(news.blocks.unlike(&read.blocks).is_empty());
        }
    }

    #[test]
    fn logs_of_beavers_are_seen_elsewhere_too() {
        let mut beaver = Animal::at(crate::animals::Kind::Beaver, glam::Vec3::ZERO);
        for log in [None, Some(Block::BirchLog), Some(Block::ThinLarchLog), None] {
            beaver.carries = log;
            assert_eq!(Animal::of_row(&beaver.row()).unwrap().carries, log);
        }
    }

    #[test]
    fn broken_news_does_no_harm() {
        let mut sim = made::sim(1, 2);
        (0..60).for_each(|_| sim.tick(&Input::default()));
        let mut teller = Teller::default();
        let bytes = teller.tell(&sim, Vec::new(), usize::MAX).write(&mut NewsKnown::default());
        assert!(News::read(&bytes, &mut NewsKnown::default()).is_some());
        for i in (0..bytes.len()).step_by(bytes.len() / 300) {
            assert!(News::read(&bytes[..i], &mut NewsKnown::default()).is_none());
            let mut other = bytes.clone();
            other[i] ^= 0x55;
            drop(News::read(&other, &mut NewsKnown::default()));
        }
    }
}
