//! Snow slides off anything steep, hills and roofs alike, and goes on until there's room for it, so it piles up below.
//!
//! None is lost on the way, but for what slides into water, or where a whole chunk has no more room. What gets from one
//! chunk to the next is noted for both, in `Slid`. If the next doesn't have its own snow yet, it goes on there once it
//! has. So however often and in whichever order chunks are loaded, each gets what slides there once.

use crate::chunk::{ChunkPos, SIZE};
use crate::hash::{HashMap, HashSet};
use crate::snow::{AROUND, DEEPEST, MAX_COVER, STEEPEST, lets_snow_by};
use crate::{Block, World};
use glam::IVec3;
use std::cell::RefCell;
use std::collections::VecDeque;

/// How many layers stay where it's steep.
const STICKS: i32 = 2;
/// The wind takes a layer out of the way at most this often.
const BLOWS: u32 = 4;
/// How many columns there are right around a chunk.
const BORDER: usize = 4 * SIZE as usize;

/// What slid out of a chunk, and into it, in layers of the snow that's there now.
#[derive(Clone, PartialEq)]
pub(crate) struct Slid {
    /// By the column next to the chunk that it got to: by side, as in `AROUND`, and then along it.
    pub out: Vec<f32>,
    /// By the side that it came from.
    pub into: [f32; 4],
    /// How many layers were on open ground then: in this chunk, and in those that it came from.
    pub cover: f32,
    pub covers: [f32; 4],
}

impl Default for Slid {
    fn default() -> Self {
        Self { out: vec![0.0; BORDER], into: [0.0; 4], cover: 0.0, covers: [0.0; 4] }
    }
}

impl Slid {
    /// There's this much snow on open ground now, after a while.
    pub fn now(&mut self, cover: f32) {
        if cover < self.cover {
            let left = cover / self.cover;
            self.out.iter_mut().for_each(|l| *l *= left);
        }
        self.cover = cover;
    }
}

/// The side of the next chunk that's towards this one.
fn opposite(side: usize) -> usize {
    side ^ 1
}

fn beside(pos: ChunkPos, side: usize) -> ChunkPos {
    ChunkPos::new(pos.x + AROUND[side].x, pos.z + AROUND[side].z)
}

/// The column that's so far along a side of a chunk, right outside it.
fn outside(pos: ChunkPos, side: usize, along: i32) -> IVec3 {
    let corner = IVec3::new(pos.x * SIZE, 0, pos.z * SIZE);
    corner
        + match AROUND[side] {
            IVec3 { x: 1, .. } => IVec3::new(SIZE, 0, along),
            IVec3 { x: -1, .. } => IVec3::new(-1, 0, along),
            IVec3 { z: 1, .. } => IVec3::new(along, 0, SIZE),
            _ => IVec3::new(along, 0, -1),
        }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// Snow lies on it.
    Ground,
    /// Snow melts in it.
    Water,
    /// It doesn't get there.
    Wall,
}

/// The top of a column, under any snow and tree.
struct Top {
    under: IVec3,
    /// In half blocks: where each is only a slab higher than the last, it isn't steep.
    height: i32,
    kind: Kind,
    /// Whether it makes a slope. Trees don't, nor do things that stand on one.
    holds: bool,
}

/// The shape of a chunk and what's around it, under any snow.
pub(crate) struct Slopes {
    corner: IVec3,
    tops: Vec<Top>,
    steep: Vec<bool>,
}

impl Slopes {
    /// How far around the chunk it knows what's steep, and how high things are.
    const EDGE: i32 = 1;
    const MARGIN: i32 = Self::EDGE + 2;
    const WIDTH: i32 = SIZE + 2 * Self::MARGIN;

    pub fn new(world: &World, pos: ChunkPos) -> Self {
        let corner = IVec3::new(pos.x * SIZE - Self::MARGIN, 0, pos.z * SIZE - Self::MARGIN);
        let all = || (0..Self::WIDTH).flat_map(|x| (0..Self::WIDTH).map(move |z| corner + IVec3::new(x, 0, z)));
        let mut slopes = Self { corner, tops: all().map(|p| Top::new(world, p.x, p.z)).collect(), steep: Vec::new() };
        let known = |p: IVec3| {
            let (p, range) = (p - corner, Self::MARGIN - Self::EDGE..Self::WIDTH - Self::MARGIN + Self::EDGE);
            range.contains(&p.x) && range.contains(&p.z)
        };
        slopes.steep = all().map(|p| known(p) && slopes.find_steep(p)).collect();
        slopes
    }

    fn index(&self, p: IVec3) -> usize {
        ((p.x - self.corner.x) * Self::WIDTH + p.z - self.corner.z) as usize
    }

    fn top(&self, p: IVec3) -> &Top {
        &self.tops[self.index(p)]
    }

    /// Whether snow slides off the top of a column: it goes down by a block or more at least twice in a row, here or right
    /// next to it. Just a step isn't steep.
    pub fn is_steep(&self, p: IVec3) -> bool {
        self.steep[self.index(p)]
    }

    /// Whether it's steep there or right next to it.
    pub fn is_near_steep(&self, p: IVec3) -> bool {
        self.is_steep(p) || AROUND.iter().any(|&side| self.is_steep(p + side))
    }

    /// Whether hardly any snow stays there: it's steep, or sticks out of where it is.
    fn sheds(&self, p: IVec3) -> bool {
        self.is_steep(p) || AROUND.iter().filter(|&&side| self.is_steep(p + side)).count() > 1
    }

    fn find_steep(&self, p: IVec3) -> bool {
        let here = self.top(p);
        if here.kind != Kind::Ground {
            return false;
        }
        let height = here.height;
        let falls = |from: i32, to: i32| (2..=4).contains(&(from - to));
        let drops = |from: i32, to: i32| from - to >= 2;
        let goes_down = |side: &IVec3| {
            let (above, next, after) = (self.top(p - side), self.top(p + side), self.top(p + side * 2));
            let goes_on = (above.holds && drops(above.height, height)) || drops(next.height, after.height);
            next.holds && drops(height, next.height) && goes_on
        };
        // The eaves: below a slope, and over the edge.
        let is_below = |side: &IVec3| {
            let (above, next, after) = (self.top(p + side * 2), self.top(p + side), self.top(p - side));
            let slopes = falls(above.height, next.height) || after.height < height - 1;
            next.holds && falls(next.height, height) && slopes
        };
        let is_edge = |side: &IVec3| self.top(p + side).height < height - 4;
        AROUND.iter().any(goes_down) || (AROUND.iter().any(is_below) && AROUND.iter().any(is_edge))
    }
}

impl Top {
    fn new(world: &World, x: i32, z: i32) -> Self {
        let mut under = world.under_snow(IVec3::new(x, world.highest(x, z), z));
        if world.at(under).is_some_and(Block::is_leaves) {
            under = world.under_snow(world.under_branches(under));
        }
        let block = world.at(under);
        let solid = block.is_some_and(|b| (b.is_solid() || b.is_ice()) && !b.is_leaves());
        let pole = block.is_some_and(|b| b.is_log() && world.is_narrow(under));
        let kind = match block {
            Some(b) if b.is_water() => Kind::Water,
            Some(b) if solid && !pole && !b.is_spring() && b != Block::RockSalt => Kind::Ground,
            _ => Kind::Wall,
        };
        Self { under, height: 2 * under.y - i32::from(block == Some(Block::Slab)), kind, holds: solid && !pole }
    }
}

/// Snow that's about to slide in a chunk, with what's known of that.
#[derive(Default)]
pub(crate) struct Sliding {
    pub slopes: Option<Slopes>,
    /// See `World::windswept`.
    pub windswept: Option<HashSet<IVec3>>,
    /// The columns it starts in, and how many layers.
    pub layers: Vec<(IVec3, i32)>,
}

/// A chunk while snow slides there.
struct Area {
    pos: ChunkPos,
    slopes: Slopes,
    windswept: HashSet<IVec3>,
    /// How much snow is on each column of `slopes`, up to right next to the chunk, and how much there was.
    snow: Vec<i32>,
    before: Vec<i32>,
    /// The most that fits on a column, once that's known.
    most: RefCell<Vec<Option<i32>>>,
}

impl Area {
    fn new(world: &World, pos: ChunkPos, slopes: Option<Slopes>, windswept: Option<HashSet<IVec3>>) -> Self {
        let slopes = slopes.unwrap_or_else(|| Slopes::new(world, pos));
        let windswept = windswept.unwrap_or_else(|| world.windswept(pos));
        let snow = slopes.tops.iter().map(|t| if t.kind == Kind::Ground { world.snow_on(t.under) } else { 0 });
        let snow: Vec<_> = snow.collect();
        Self { pos, before: snow.clone(), most: RefCell::new(vec![None; snow.len()]), snow, windswept, slopes }
    }

    fn is_inside(&self, p: IVec3) -> bool {
        ChunkPos::of_block(p.x, p.z) == self.pos
    }

    fn is_windswept(&self, p: IVec3) -> bool {
        self.windswept.contains(&self.slopes.top(p).under)
    }

    fn snow(&self, p: IVec3) -> i32 {
        self.snow[self.slopes.index(p)]
    }

    fn add(&mut self, p: IVec3) {
        let i = self.slopes.index(p);
        self.snow[i] += 1;
    }

    /// How high a column is with its snow, in layers.
    fn surface(&self, p: IVec3) -> i32 {
        4 * self.slopes.top(p).height + self.snow(p)
    }

    fn is_full(&self, world: &World, p: IVec3) -> bool {
        let i = self.slopes.index(p);
        let most = *self.most.borrow_mut()[i].get_or_insert_with(|| world.holds_layers(self.slopes.tops[i].under));
        self.snow[i] >= most
    }

    /// Whether a layer can lie on top of a column that it doesn't slide off. Under trees, there's only room up to the
    /// branches, and it's no higher between them.
    fn fits(&self, world: &World, p: IVec3) -> bool {
        let is_full = |q| self.is_full(world, q);
        self.slopes.top(p).kind == Kind::Ground && !is_full(p) && self.next(p, is_full).is_none()
    }

    /// Where a layer on top of a column goes on to, if it doesn't stay there.
    fn next(&self, p: IVec3, may: impl Fn(IVec3) -> bool) -> Option<IVec3> {
        let sides = AROUND.map(|side| p + side).into_iter();
        let open = sides.filter(|&q| self.slopes.top(q).kind != Kind::Wall && may(q));
        let next = open.min_by_key(|&q| self.surface(q))?;
        let stays = match self.slopes.sheds(p) {
            true => STICKS,
            // It hangs over an edge a bit.
            false => self.snow(next).min(MAX_COVER as i32) + STEEPEST,
        };
        (self.surface(p) - self.surface(next) >= STEEPEST && self.snow(p) >= stays).then_some(next)
    }

    /// Let a layer slide from a column here. `blown` is how often the wind took it already, from where it would have been in
    /// the way. `fell` is whether it fell there, rather than coming from elsewhere.
    fn slide(&self, world: &World, mut p: IVec3, blown: &mut u32, mut fell: bool) -> End {
        loop {
            if self.slopes.top(p).kind == Kind::Water {
                return End::Gone;
            }
            if let Some(next) = self.next(p, |q| !self.is_full(world, q)) {
                if !self.is_inside(next) {
                    return End::Leaves(p, next);
                }
                (p, fell) = (next, false);
                continue;
            }
            // The wind keeps the ways into caves and houses open.
            if self.fits(world, p) && (fell || !self.is_windswept(p)) {
                return End::Stays(p);
            }
            // Not where it would slide right back.
            let goes_back = |q: IVec3| self.next(q, |_| true).is_some_and(|next| self.is_windswept(next));
            let room = |q: IVec3| !self.is_windswept(q) && self.fits(world, q) && !goes_back(q);
            match nearest(p, |q| self.is_inside(q), room).filter(|_| *blown < BLOWS) {
                Some(next) => (p, *blown) = (next, *blown + 1),
                None if self.slopes.top(p).kind == Kind::Ground && !self.is_full(world, p) => return End::Stays(p),
                // There's no room at all.
                None => return End::Gone,
            }
        }
    }
}

enum End {
    Stays(IVec3),
    Gone,
    /// From a column at the edge of a chunk, to one in the next.
    Leaves(IVec3, IVec3),
}

impl World {
    /// The most layers that fit on top of a block.
    fn holds_layers(&self, under: IVec3) -> i32 {
        let free =
            |p: IVec3| self.snow_at(p).is_some() || self.at(p).is_some_and(|b| lets_snow_by(b) && !b.is_leaves());
        let cells = (1..=DEEPEST).take_while(|&y| free(under + IVec3::Y * y)).count() as i32;
        8 * cells + if self.at(under).is_some_and(Block::has_step) { 4 } else { 0 }
    }

    /// Whether a chunk has its own snow, and what's around it is loaded, so that more can slide there.
    fn takes_slides(&self, pos: ChunkPos) -> bool {
        self.is_snowed(pos) && self.is_grown(pos) && self.is_surrounded(pos)
    }

    /// Some of the snow on a chunk settles or melts, or more falls: how much is left of each layer, and how many there are
    /// now on open ground.
    pub(crate) fn change_slid(&mut self, pos: ChunkPos, keep: f32, cover: f32) {
        let keep = keep.clamp(0.0, 1.0);
        if cover > 0.0 || self.slid.get(&pos).is_some_and(|s| s.cover > 0.0) {
            let slid = self.slid.or_default(pos);
            slid.out.iter_mut().for_each(|l| *l *= keep);
            slid.cover = cover;
        }
        for side in 0..4 {
            let (to, side) = (beside(pos, side), opposite(side));
            if self.slid.get(&to).is_some_and(|s| s.covers[side] > 0.0) {
                let slid = self.slid.or_default(to);
                slid.into[side] *= keep;
                slid.covers[side] = cover;
            }
        }
    }

    /// What slid out of one side of a chunk and isn't in the next one yet: whole layers, by the column that they get to.
    /// From now on, it counts as being there.
    fn take_slid(&mut self, from: ChunkPos, side: usize) -> Vec<(IVec3, i32)> {
        let (to, back) = (beside(from, side), opposite(side));
        if !self.is_snowed(from) || !self.takes_slides(to) {
            return Vec::new();
        }
        let Some(slid) = self.slid.get(&from) else { return Vec::new() };
        let (out, cover) = (slid.out[side * SIZE as usize..][..SIZE as usize].to_vec(), slid.cover);
        let there = self.slid.get(&to).map_or(0.0, |t| {
            // Some of that melted along with the rest.
            t.into[back] * if t.covers[back] > cover { cover / t.covers[back] } else { 1.0 }
        });
        let total = out.iter().sum::<f32>();
        // It may get there elsewhere each time that the chunk is loaded, so it's all of it that counts.
        let more = (total - there + 0.01).floor().max(0.0);
        if there == 0.0 && more == 0.0 {
            return Vec::new();
        }
        let slid = self.slid.or_default(to);
        (slid.into[back], slid.covers[back]) = (there + more, cover.max(f32::MIN_POSITIVE));
        let mut part = 0.5;
        let layers = out.iter().map(|layers| {
            part += layers * more / total.max(0.01);
            let whole = part.floor();
            part -= whole;
            whole as i32
        });
        (0..).zip(layers).filter(|l| l.1 > 0).map(|(i, l)| (outside(from, side, i), l)).collect()
    }

    /// Let snow slide in a chunk that has its own, and then on into those around it and through them. It also gets what
    /// slid there from them, if it hasn't yet.
    pub(crate) fn slide_on(&mut self, pos: ChunkPos, sliding: Sliding) {
        let Sliding { slopes, windswept, layers, .. } = sliding;
        let mut starts: Vec<_> = layers.into_iter().map(|(p, count)| (p, count, true)).collect();
        for side in 0..4 {
            let into =
                [(pos, side), (beside(pos, side), opposite(side))].map(|(from, side)| self.take_slid(from, side));
            starts.extend(into.into_iter().flatten().map(|(p, count)| (p, count, false)));
        }
        if starts.is_empty() {
            return;
        }
        let mut areas: HashMap<ChunkPos, Area> = HashMap::default();
        areas.insert(pos, Area::new(self, pos, slopes, windswept));
        for (start, count, fell) in starts {
            for _ in 0..count {
                self.slide_layer(&mut areas, start.with_y(0), fell);
            }
        }
        let mut areas: Vec<_> = areas.into_values().collect();
        // In order, so that it's the same every time.
        areas.sort_unstable_by_key(|a| (a.pos.x, a.pos.z));
        for area in areas {
            let more =
                area.slopes.tops.iter().zip(area.before.iter().zip(&area.snow)).filter(|(top, (before, now))| {
                    now > before && ChunkPos::of_block(top.under.x, top.under.z) == area.pos
                });
            let more: Vec<_> = more.map(|(top, (before, now))| (top.under, now - before)).collect();
            if more.is_empty() {
                continue;
            }
            if area.pos != pos {
                // Logged along with what falls.
                let before = (self.chunks[&area.pos].clone(), self.buried_in(area.pos));
                self.before_snow.entry(area.pos).or_insert(before);
            }
            for (mut top, layers) in more {
                while self.covering(top + IVec3::Y).is_some() {
                    top.y += 1;
                }
                self.pile(top, layers);
            }
            self.weigh_snow(area.pos);
        }
    }

    /// Let a layer slide through as many chunks as it takes.
    fn slide_layer(&mut self, areas: &mut HashMap<ChunkPos, Area>, mut p: IVec3, mut fell: bool) {
        let mut blown = 0;
        loop {
            let pos = ChunkPos::of_block(p.x, p.z);
            if !areas.contains_key(&pos) {
                let mut area = Area::new(self, pos, None, None);
                // With what got to its edge meanwhile.
                for side in 0..4 {
                    let Some(next) = areas.get(&beside(pos, side)) else { continue };
                    for q in (0..SIZE).map(|i| outside(pos, side, i)) {
                        let i = area.slopes.index(q);
                        area.snow[i] = next.snow(q);
                    }
                }
                areas.insert(pos, area);
            }
            match areas[&pos].slide(self, p, &mut blown, fell) {
                End::Gone => return,
                End::Stays(at) => {
                    areas.get_mut(&pos).expect("it's there").add(at);
                    for next in AROUND.map(|side| at + side) {
                        let next = ChunkPos::of_block(next.x, next.z);
                        if let Some(area) = areas.get_mut(&next).filter(|_| next != pos) {
                            area.add(at);
                        }
                    }
                    return;
                }
                End::Leaves(from, next) => {
                    let side = AROUND.iter().position(|&side| from + side == next).expect("it's beside it");
                    let along = if AROUND[side].x == 0 { from.x } else { from.z }.rem_euclid(SIZE);
                    let slid = self.slid.or_default(pos);
                    slid.out[side * SIZE as usize + along as usize] += 1.0;
                    let (out, cover) =
                        (slid.out[side * SIZE as usize..][..SIZE as usize].iter().sum::<f32>(), slid.cover);
                    let (to, back) = (beside(pos, side), opposite(side));
                    if !self.takes_slides(to) {
                        // It waits there.
                        return;
                    }
                    let slid = self.slid.or_default(to);
                    if slid.into[back] >= out {
                        // It's been there since before this chunk was loaded again.
                        return;
                    }
                    slid.into[back] += 1.0;
                    slid.covers[back] = cover.max(f32::MIN_POSITIVE);
                    (p, fell) = (next, false);
                }
            }
        }
    }
}

/// The nearest column to one that's so, by going from each to those next to it.
fn nearest(from: IVec3, inside: impl Fn(IVec3) -> bool, is_so: impl Fn(IVec3) -> bool) -> Option<IVec3> {
    let mut seen = HashSet::default();
    let mut edge = VecDeque::from([from]);
    while let Some(p) = edge.pop_front() {
        if p != from && is_so(p) {
            return Some(p);
        }
        for q in AROUND.map(|side| p + side) {
            if inside(q) && seen.insert(q) {
                edge.push_back(q);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::climate::WINTER;
    use crate::{DAY, Input, Sim, made};
    use glam::{IVec2, Vec3};

    fn settle(sim: &mut Sim) {
        sim.tick(&Input::default());
        while !sim.world.is_settled() {
            sim.tick(&Input::default());
        }
    }

    /// The foot of a mountain that's steep all the way up, and higher up there.
    const FOOT: IVec2 = IVec2::new(made::MOUNTAIN.x - 86, 0);
    const FACE: IVec2 = IVec2::new(made::MOUNTAIN.x - 60, 0);

    /// At the foot of it.
    fn mountain(time: f64) -> Sim {
        let mut sim = made::sim(1, 5);
        (sim.animals.spawning, sim.collapses, sim.flows) = (false, false, false);
        sim.time = time;
        go(&mut sim, FOOT);
        sim
    }

    fn go(sim: &mut Sim, to: IVec2) {
        sim.vitals = Default::default();
        sim.player.velocity = Vec3::ZERO;
        sim.player.pos =
            Vec3::new(to.x as f32 + 0.5, sim.world.land.ground(to.x, to.y) as f32 + 40.0, to.y as f32 + 0.5);
        settle(sim);
    }

    /// The layers on top of each column of some chunks.
    fn lying(world: &World, chunks: &[ChunkPos]) -> HashMap<(i32, i32), i32> {
        let columns = chunks
            .iter()
            .flat_map(|pos| (0..SIZE * SIZE).map(move |i| (pos.x * SIZE + i / SIZE, pos.z * SIZE + i % SIZE)));
        columns.map(|(x, z)| ((x, z), world.snow_on(Top::new(world, x, z).under))).collect()
    }

    fn around(to: IVec2, by: i32) -> Vec<ChunkPos> {
        let middle = ChunkPos::of_block(to.x, to.y);
        (-by..=by).flat_map(|x| (-by..=by).map(move |z| ChunkPos::new(middle.x + x, middle.z + z))).collect()
    }

    #[test]
    fn as_much_snow_arrives_as_slid() {
        let mut sim = mountain(WINTER + DAY);
        let chunks: Vec<_> = sim.world.chunks.keys().copied().collect();
        let total = |world: &World| lying(world, &chunks).values().sum::<i32>();
        // What gets to chunks without their snow waits there.
        let waits = |world: &World| {
            let sides = world.slid.iter().flat_map(|(pos, s)| {
                (0..4).map(move |side| (*pos, side, &s.out[side * SIZE as usize..][..SIZE as usize]))
            });
            sides
                .filter(|(pos, side, _)| !world.takes_slides(beside(*pos, *side)))
                .map(|s| s.2.iter().sum::<f32>())
                .sum::<f32>()
        };
        let (before, waited) = (total(&sim.world), waits(&sim.world));
        let pos = ChunkPos::of_block(FACE.x, FACE.y);
        let slopes = Slopes::new(&sim.world, pos);
        let columns = (0..SIZE * SIZE).map(|i| IVec3::new(pos.x * SIZE + i / SIZE, 0, pos.z * SIZE + i % SIZE));
        let steep: Vec<_> = columns.filter(|&p| slopes.is_steep(p)).map(|p| (p, 20)).collect();
        assert!(steep.len() > 60, "{}", steep.len());
        let fell = 20 * steep.len() as i32;
        sim.world.slide_on(pos, Sliding { layers: steep, ..Sliding::default() });
        let arrived = total(&sim.world) - before;
        assert_eq!(arrived + (waits(&sim.world) - waited).round() as i32, fell);
        assert!(arrived > fell / 2);
    }

    /// Nor does any float.
    #[test]
    fn slid_snow_makes_no_towers() {
        let mut sim = mountain(WINTER + DAY);
        sim.world.add_snow(10.0);
        let mut deepest = 0;
        for pos in around(FOOT, 2) {
            let slopes = Slopes::new(&sim.world, pos);
            let surface = |p: IVec3| 4 * slopes.top(p).height + sim.world.snow_on(slopes.top(p).under);
            for i in 0..SIZE * SIZE {
                let p = IVec3::new(pos.x * SIZE + i / SIZE, 0, pos.z * SIZE + i % SIZE);
                let snow = sim.world.snow_on(slopes.top(p).under);
                if slopes.top(p).kind != Kind::Ground {
                    continue;
                }
                deepest = deepest.max(snow);
                let higher = AROUND.iter().filter(|&&side| surface(p) - surface(p + side) > STEEPEST + 2).count();
                assert!(snow <= MAX_COVER as i32 * 3 || higher < 4, "{p} {snow}");
                assert!(!slopes.is_steep(p) || snow <= STICKS || higher < 4, "{p} {snow}");
            }
        }
        assert!(deepest > 24, "it piles up: {deepest}");
    }

    /// However often chunks are loaded. In which order makes some difference to where it spreads.
    #[test]
    fn snow_that_slid_is_there_once() {
        let mut sim = mountain(WINTER + DAY);
        // Those that are loaded each time.
        let middle = ChunkPos::of_block(FOOT.x, FOOT.y);
        let chunks: Vec<_> = around(FOOT, 3).into_iter().filter(|pos| (pos.x - middle.x).abs() < 3).collect();
        let total = |sim: &Sim| lying(&sim.world, &chunks).values().sum::<i32>() as f32;
        let first = total(&sim);
        // Some of it is saved.
        for pos in chunks.iter().filter(|pos| pos.x % 2 == 0) {
            sim.world.keep_changes(*pos);
        }
        let mut totals = Vec::new();
        for by in [IVec2::X * 130, IVec2::X * 600, IVec2::X * 130, IVec2::X * 600] {
            go(&mut sim, FOOT + by);
            go(&mut sim, FOOT);
            totals.push(total(&sim));
        }
        let mut loaded = made::load(&sim.save(), 5).unwrap();
        settle(&mut loaded);
        totals.push(total(&loaded));
        assert!((first - totals[0]).abs() < 0.15 * first, "{first} {totals:?}");
        assert!(totals.iter().all(|t| (t - totals[0]).abs() < 0.05 * first), "{first} {totals:?}");
    }
}
