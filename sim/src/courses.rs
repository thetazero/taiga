//! What rivers do far from the player, once land was changed where there's water.
//!
//! Elsewhere they run as they were generated. Where one comes to land that was changed, its water is followed block by
//! block instead: it runs downhill, fills hollows, and spills over their lowest edge, until it gets to a big lake, or
//! into a river that's as it was generated. Hollows take time to fill, and nothing gets past them until then.
//!
//! That's worked out in the background. The water itself is blocks, like everywhere: they're changed to what it's come
//! to, except near the player, where water really moves.

use crate::FLAT_SIDES;
use crate::chunk::{ChunkPos, HEIGHT, all_columns, nth_column};
use crate::chunk_manager::Stored;
use crate::generate::WATER_LEVEL;
use crate::hash::{HashMap, HashSet};
use crate::places::{Place, PlaceSet, Places};
use crate::rivers::{self, Stretch, ragged_by};
use crate::torus::{AROUND, off, off_flat};
use crate::water::{Flow, Kind, PART};
use crate::{Block, Land, World};
use glam::{IVec2, IVec3, Vec2};
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// How long after land was last changed it's looked at, in seconds.
const QUIET: f64 = 3.0;
/// How close to a river that has to be, in blocks.
const CLOSE: f32 = 6.0;
/// How many columns a pond has at most. It never gets full if it'd be bigger.
const BIGGEST: usize = 40_000;
/// A hollow that holds less is always full, and water only leaves it one way.
const POND: f32 = 30.0;
/// How full one is when it overflows, or how many blocks of water may be missing, as waves and the like make it hard to
/// tell near the player.
const FULL: f32 = 0.97;
const MISSING: f32 = 20.0;
const LOW: f32 = 0.25;
/// How deep water is where it runs over the edge of one, in blocks.
const OVER: f32 = 0.12;
/// How far from changed land what's left of a flood is looked for, in chunks.
const FLOODS: i32 = 12;
/// How often water can part ways.
const MOST_SPLITS: usize = 4;
/// How far a pond rises before that's shown, in blocks.
const SHOWN: f32 = 0.25;
/// What's left in a bed that no water comes to anymore soaks in this fast near the player, in blocks per second.
const SOAKS: f32 = 0.01;
/// How many chunks are changed at a time.
const CHUNKS: usize = 4;

/// An open space in a column, named by its lowest cell.
type Space = IVec3;

fn column(p: IVec3) -> IVec2 {
    IVec2::new(p.x, p.z)
}

fn chunk_of(c: IVec2) -> ChunkPos {
    ChunkPos::of_block(c.x, c.y)
}

fn passes(block: Block) -> bool {
    block.lets_water_by() || block.is_snow()
}

/// The land as it is now.
struct Ground {
    land: Arc<Land>,
    /// All that there are.
    chunks: HashMap<ChunkPos, Stored>,
    known: HashMap<ChunkPos, Known>,
}

struct Known {
    /// The floor and ceiling of each open space, and the top of the water in it, by column.
    spaces: Vec<Vec<(i32, i32, i32)>>,
    lakes: Vec<bool>,
}

impl Known {
    /// Where there's no chunk yet.
    fn guess(land: &Land, pos: ChunkPos) -> Self {
        let columns = pos.columns().map(|(x, z)| {
            let (ground, level) = (land.ground(x, z), land.level(x, z));
            (open_over(ground, level), land.is_wet(x, z) && level == WATER_LEVEL)
        });
        let (spaces, lakes) = columns.unzip();
        Self { spaces, lakes }
    }
}

/// The only open space in a column where nothing is known but how high the ground is, and the water if that's higher.
fn open_over(ground: i32, level: i32) -> Vec<(i32, i32, i32)> {
    vec![(ground + 1, HEIGHT, ground.max(level) + 1)]
}

impl Ground {
    fn known(&mut self, pos: ChunkPos) -> &Known {
        let Self { land, chunks, known } = self;
        known.entry(pos).or_insert_with(|| {
            let Some(chunk) = chunks.get(&pos).map(Stored::chunk) else { return Known::guess(land, pos) };
            let spaces = all_columns().map(|(x, z)| {
                let (mut spaces, mut y) = (Vec::new(), 0);
                for part in chunk.whole_column(x, z).chunk_by(|a, b| passes(*a) == passes(*b)) {
                    let end = y + part.len() as i32;
                    if passes(part[0]) {
                        let wet = part.iter().rposition(|b| b.is_wet()).map_or(y, |i| y + i as i32 + 1);
                        spaces.push((y, end, wet));
                    }
                    y = end;
                }
                spaces
            });
            Known { spaces: spaces.collect(), lakes: all_columns().map(|(x, z)| chunk.is_lake(x, z)).collect() }
        })
    }

    fn spaces(&mut self, c: IVec2) -> &[(i32, i32, i32)] {
        &self.known(chunk_of(c)).spaces[nth_column(c.x, c.y)]
    }

    /// The ceiling of a space, and the top of the water in it.
    fn space(&mut self, s: Space) -> (i32, i32) {
        let found = self.spaces(column(s)).iter().find(|f| f.0 == s.y);
        found.map_or((s.y, s.y), |f| (f.1, f.2))
    }

    /// Whether it's part of a big lake.
    fn is_lake(&mut self, s: Space) -> bool {
        let is_lake = self.known(ChunkPos::of_block(s.x, s.z)).lakes[nth_column(s.x, s.z)];
        is_lake && s.y <= WATER_LEVEL && self.space(s).0 > WATER_LEVEL
    }

    fn beside(&mut self, s: Space) -> Vec<Space> {
        let ceiling = self.space(s).0;
        let mut beside = Vec::new();
        for side in FLAT_SIDES {
            let to = s + side;
            let open = self.spaces(column(to)).iter().filter(|f| f.0.max(s.y) < f.1.min(ceiling));
            beside.extend(open.map(|f| to.with_y(f.0)));
        }
        beside
    }

    /// The space at a height in a column, or else the highest below.
    fn under(&mut self, c: IVec2, y: i32) -> Option<Space> {
        let below = self.spaces(c).iter().rev().find(|f| f.0 <= y);
        below.map(|f| IVec3::new(c.x, f.0, c.y))
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum To {
    Run(usize),
    Pond(usize),
    Lake,
}

struct Run {
    stretch: Stretch,
    down: Option<usize>,
    /// Whether land was changed by it, so that it's not known to be a river anymore.
    altered: bool,
    /// Where its water goes instead of on down.
    to: Option<To>,
    /// Its columns, without those in ponds.
    bed: Vec<IVec2>,
    /// In parts.
    flow: f32,
    was_dry: Option<bool>,
}

/// Where water that's followed gets to the level that it goes on at. Most are no bigger than a step down.
struct Pond {
    level: i32,
    spaces: Vec<Space>,
    /// How much it holds, and has.
    room: f32,
    water: f32,
    full: bool,
    /// Where it goes on to, which share of it, and how it gets there.
    outs: Vec<(To, f32, Vec<Space>)>,
    /// What comes in, in parts, and whether it was let through.
    comes: f32,
    ran: bool,
    /// The level that's been shown.
    shown: Option<f32>,
    /// If it's part of another now.
    merged: Option<usize>,
}

impl Pond {
    fn is_filled(&self) -> bool {
        self.lacks() < MISSING.max(self.room * (1.0 - FULL))
    }

    /// How much there's still room for. The topmost blocks of water aren't quite full.
    fn lacks(&self) -> f32 {
        if self.spaces.len() > BIGGEST {
            return f32::INFINITY;
        }
        let wide = self.spaces.iter().filter(|s| s.y < self.level).count() as f32;
        self.room - self.water - wide * LOW
    }

    fn goes(&self) -> f32 {
        if self.full { self.comes } else { 0.0 }
    }

    /// How high some amount of water stands in it.
    fn height(&self, water: f32) -> f32 {
        // It's only as deep as this, so there's no need to be clever.
        let holds = |h: f32| self.spaces.iter().map(|s| (h - s.y as f32).max(0.0)).sum::<f32>();
        let lowest = self.spaces.iter().map(|s| s.y).min().unwrap_or(self.level) as f32;
        let (mut low, mut high) = (lowest, self.level as f32);
        for _ in 0..14 {
            let middle = (low + high) / 2.0;
            if holds(middle) < water { low = middle } else { high = middle }
        }
        high
    }
}

/// Where all the water goes, in the basins where that's changed.
#[derive(Default)]
struct Model {
    runs: Vec<Run>,
    ponds: Vec<Pond>,
    /// From the springs down.
    order: Vec<To>,
    /// Runs by where they start and end.
    named: Named,
    /// The columns of ponds that are big enough to matter, and how high those get.
    in_ponds: Places<IVec2, i32>,
    /// Everything that water's on the way through.
    spaces: PlaceSet<Space>,
    /// What's to be drained, and down to where.
    drains: Vec<(Space, i32)>,
}

/// By where they begin and end, in quarters of a block.
#[derive(Default)]
struct Named(HashMap<[i32; 4], usize>);

impl Named {
    fn name(from: Vec2, to: Vec2, aside: f32) -> [i32; 4] {
        [from.x, from.y, to.x, to.y].map(|v| ((v + aside) * 4.0).floor().rem_euclid((4 * AROUND) as f32) as i32)
    }

    fn insert(&mut self, (from, to): (Vec2, Vec2), run: usize) {
        self.0.insert(Self::name(from, to, 0.0), run);
    }

    /// It's rounded differently from another way around.
    fn get(&self, from: Vec2, to: Vec2) -> Option<usize> {
        [0.0, 0.01, -0.01].into_iter().find_map(|aside| self.0.get(&Self::name(from, to, aside)).copied())
    }
}

struct Builder {
    ground: Ground,
    model: Model,
    basins: PlaceSet<(i32, i32)>,
    /// The run that a column is of.
    run_of: Places<IVec2, usize>,
    pond_of: Places<Space, usize>,
    above: HashMap<usize, Vec<usize>>,
    /// Where water leaves ponds, yet to be followed, with the run it came from.
    next: Vec<(usize, usize)>,
    splits: usize,
    outlets: HashMap<usize, Vec<(Vec<Space>, f32)>>,
}

impl Builder {
    fn build(ground: Ground, altered: &PlaceSet<IVec2>, old: PlaceSet<Space>) -> Model {
        let mut b = Self {
            ground,
            model: Model::default(),
            basins: PlaceSet::default(),
            run_of: Places::default(),
            pond_of: Places::default(),
            above: HashMap::default(),
            next: Vec::new(),
            splits: 0,
            outlets: HashMap::default(),
        };
        let mut altered: Vec<IVec2> = altered.iter().copied().collect();
        altered.sort_by_key(|c| (c.x, c.y));
        for &c in &altered {
            b.add_basin(c);
        }
        for c in altered {
            b.alter(c);
        }
        b.follow_all();
        b.drain(old);
        b.finish()
    }

    fn add_basin(&mut self, c: IVec2) {
        let id = self.ground.land.terrain.basin(c.x, c.y);
        if !self.basins.insert(id) {
            return;
        }
        let first = self.model.runs.len();
        let mut nearest: Places<IVec2, f32> = Places::default();
        for (i, stretch) in self.ground.land.terrain.stretches(id).into_iter().enumerate() {
            let Stretch { from, to, half, .. } = stretch;
            let wide = half + ragged_by(half) + 0.5;
            let (low, high) = ((from.min(to) - wide).floor().as_ivec2(), (from.max(to) + wide).ceil().as_ivec2());
            for c in (low.x..=high.x).flat_map(|x| (low.y..=high.y).map(move |z| IVec2::new(x, z))) {
                let away = away(c, &stretch) - half;
                if away < wide - half && nearest.get(&c).is_none_or(|n| away < *n) {
                    nearest.insert(c, away);
                    self.run_of.insert(c, first + i);
                }
            }
            self.model.named.insert((from, to), first + i);
            let down = stretch.down.map(|d| first + d);
            let bed = Vec::new();
            self.model.runs.push(Run { stretch, down, altered: false, to: None, bed, flow: 0.0, was_dry: None });
        }
        for c in nearest.into_keys() {
            if !self.ground.land.terrain.in_pond(id, c.x, c.y) {
                self.model.runs[self.run_of[&c]].bed.push(c);
            }
        }
    }

    /// Note what land that was changed means for rivers.
    fn alter(&mut self, c: IVec2) {
        let mut close = false;
        for run in &mut self.model.runs {
            if away(c, &run.stretch) < run.stretch.half + CLOSE {
                run.altered = true;
                close = true;
            }
        }
        if close {
            return;
        }
        // It may be by a pond that one runs through.
        let mut next: Vec<IVec2> = (-3..=3).flat_map(|x| (-3..=3).map(move |z| c + IVec2::new(x, z))).collect();
        let mut seen: PlaceSet<IVec2> = PlaceSet::default();
        let mut i = 0;
        while let Some(&c) = next.get(i).filter(|_| seen.len() < 4000) {
            i += 1;
            if !self.ground.spaces(c).iter().any(|s| s.2 > s.0) || !seen.insert(c) {
                continue;
            }
            if let Some(&run) = self.run_of.get(&c) {
                self.model.runs[run].altered = true;
                return;
            }
            next.extend(FLAT_SIDES.map(|s| c + column(s)));
        }
    }

    fn follow_all(&mut self) {
        // Basins can be added on the way.
        for i in 0..self.model.runs.len() {
            let run = &self.model.runs[i];
            let Stretch { from, level, gives, .. } = run.stretch;
            let at = from.floor().as_ivec2();
            let comes_to = !run.altered && run.down.is_some_and(|d| self.model.runs[d].altered);
            let start = if comes_to && gives == 0 {
                self.ground.under(at, level)
            } else if comes_to || run.altered && gives > 0 {
                let spring = FLAT_SIDES.map(|s| at + column(s)).map(|c| self.ground.under(c, level));
                spring.into_iter().flatten().filter(|s| s.y >= level - 3).min_by_key(|s| s.y)
            } else {
                continue;
            };
            let Some(start) = start else { continue };
            let to = self.classify(start, i, None);
            self.model.runs[i].to = Some(to);
            while let Some((pond, origin)) = self.next.pop() {
                self.go_on(pond, origin);
            }
        }
    }

    /// Where water gets to that comes to a space from a pond.
    fn classify(&mut self, s: Space, origin: usize, from: Option<usize>) -> To {
        if self.ground.is_lake(s) {
            return To::Lake;
        }
        if let Some(run) = self.river_at(s).filter(|r| *r != origin && from.is_some()) {
            return To::Run(run);
        }
        To::Pond(self.fill(s, origin, from))
    }

    /// The river as it was generated that a space is in.
    fn river_at(&mut self, s: Space) -> Option<usize> {
        self.add_basin(column(s));
        let &run = self.run_of.get(&column(s))?;
        let r = &self.model.runs[run];
        // From right above changed land, it's followed anyway.
        let altered = r.altered || r.down.is_some_and(|d| self.model.runs[d].altered);
        (!altered && s.y <= r.stretch.level).then_some(run)
    }

    /// Whether a space is in the bed of any river, whatever became of that.
    fn is_in_bed(&mut self, s: Space) -> bool {
        self.add_basin(column(s));
        self.run_of.get(&column(s)).is_some_and(|&run| s.y <= self.model.runs[run].stretch.level)
    }

    /// Whether a river comes back to where these columns are.
    fn comes_back(&self, mut run: usize, origin: usize, filled: &PlaceSet<IVec2>) -> bool {
        loop {
            if self.model.runs[run].down == Some(origin) {
                return true;
            }
            let r = &self.model.runs[run];
            if r.altered {
                let c = r.stretch.from.floor().as_ivec2();
                return (-2..=2).any(|x| (-2..=2).any(|z| filled.contains(&(c + IVec2::new(x, z)))));
            }
            let Some(down) = r.down else { return false };
            run = down;
        }
    }

    fn current(&self, mut pond: usize) -> usize {
        // The last may still be being filled.
        while let Some(merged) = self.model.ponds.get(pond).and_then(|p| p.merged) {
            pond = merged;
        }
        pond
    }

    /// Fill a hollow, or just a step down, from a space in it, until it spills.
    fn fill(&mut self, start: Space, origin: usize, from: Option<usize>) -> usize {
        if let Some(&pond) = self.pond_of.get(&start) {
            let pond = self.current(pond);
            if let Some(from) = from {
                self.above.entry(pond).or_default().push(from);
            }
            return pond;
        }
        let mut upstream: HashSet<usize> = HashSet::default();
        let mut todo: Vec<usize> = from.into_iter().collect();
        while let Some(pond) = todo.pop() {
            if upstream.insert(pond) {
                todo.extend(self.above.get(&pond).into_iter().flatten());
            }
        }
        let id = self.model.ponds.len();
        let mut came: Places<Space, Space> = Places::default();
        came.insert(start, start);
        let mut next = BinaryHeap::from([Reverse((start.y, 0, 0, start.to_array()))]);
        let (mut level, mut count, mut past) = (start.y, 0, 0);
        let (mut spaces, mut columns) = (Vec::new(), PlaceSet::default());
        let mut outlets: Vec<Space> = Vec::new();
        let mut merges = Vec::new();
        while let Some(Reverse((height, hops, _, s))) = next.pop() {
            let s = IVec3::from(s);
            if !outlets.is_empty() {
                past += 1;
                if height > level || past > 300 {
                    break;
                }
            }
            level = level.max(height);
            if s.y < level || self.ground.is_lake(s) {
                let pond = self.pond_of.get(&s).map(|&p| self.current(p)).filter(|p| upstream.contains(p));
                let river = self.river_at(s);
                if let Some(pond) = pond {
                    merges.push(pond);
                } else if !river.is_some_and(|r| self.comes_back(r, origin, &columns)) {
                    outlets.push(s);
                    continue;
                }
            }
            spaces.push(s);
            columns.insert(column(s));
            if spaces.len() > BIGGEST {
                break;
            }
            for to in self.ground.beside(s) {
                if let std::collections::hash_map::Entry::Vacant(new) = came.entry(to) {
                    new.insert(s);
                    count += 1;
                    next.push(Reverse((height.max(to.y), hops + 1, count, to.to_array())));
                }
            }
        }
        let (mut room, mut water) = (0.0, 0.0);
        for &s in &spaces {
            let (ceiling, wet) = self.ground.space(s);
            room += (level.min(ceiling) - s.y) as f32;
            water += (level.min(wet) - s.y).max(0) as f32;
            self.pond_of.insert(s, id);
        }
        for pond in merges {
            let pond = self.current(pond);
            if pond != id {
                self.model.ponds[pond].merged = Some(id);
                let above = self.above.remove(&pond).unwrap_or_default();
                self.above.entry(id).or_default().extend(above);
            }
        }
        if let Some(from) = from {
            self.above.entry(id).or_default().push(from);
        }
        // Those side by side are one way out.
        let mut ways: Vec<Vec<Space>> = Vec::new();
        for s in outlets {
            let close = |w: &Vec<Space>| w.iter().any(|o| off(*o, s).with_y(0).abs().max_element() <= 2);
            match ways.iter_mut().find(|w| close(w)) {
                Some(way) => way.push(s),
                None => ways.push(vec![s]),
            }
        }
        let most = if room >= POND && self.splits < MOST_SPLITS { 2 } else { 1 };
        if most > 1 {
            ways.sort_by_key(|w| Reverse(w.len()));
            let widest = ways.first().map_or(0, Vec::len);
            ways.retain(|w| w.len() * 4 >= widest);
        }
        ways.truncate(most);
        self.splits += usize::from(ways.len() > 1);
        let total: usize = ways.iter().map(Vec::len).sum();
        let ways = ways.into_iter().map(|way| {
            let mut path: Vec<Space> =
                std::iter::successors(Some(way[0]), |s| came.get(s).copied().filter(|c| c != s)).collect();
            path.reverse();
            (path, way.len() as f32 / total as f32)
        });
        let ways = ways.collect();
        self.outlets.insert(id, ways);
        let (outs, shown) = (Vec::new(), None);
        let mut pond =
            Pond { level, spaces, room, water, full: true, outs, comes: 0.0, ran: false, shown, merged: None };
        pond.full = room < POND || pond.is_filled();
        self.model.ponds.push(pond);
        self.next.push((id, origin));
        id
    }

    /// Follow water out of a pond.
    fn go_on(&mut self, pond: usize, origin: usize) {
        for (path, share) in self.outlets.remove(&pond).unwrap_or_default() {
            if self.model.ponds[pond].merged.is_some() {
                return;
            }
            let to = self.classify(*path.last().expect("it starts somewhere"), origin, Some(pond));
            self.model.ponds[pond].outs.push((to, share, path));
        }
    }

    /// Where water was on its way, but isn't now, it runs off.
    fn drain(&mut self, old: PlaceSet<Space>) {
        let mut left = old;
        left.retain(|s| !self.pond_of.contains_key(s));
        // But not out of rivers and lakes. Beds that nothing comes to dry up by themselves.
        left.retain(|s| !self.is_in_bed(*s) && !self.ground.is_lake(*s));
        let mut down: Places<Space, i32> = Places::default();
        let mut next = BinaryHeap::new();
        for &s in &left {
            for to in self.ground.beside(s).into_iter().filter(|to| !left.contains(to)) {
                let level = self.pond_of.get(&to).map_or(to.y, |&p| self.model.ponds[self.current(p)].level);
                next.push(Reverse((level.max(s.y), s.to_array())));
            }
        }
        while let Some(Reverse((level, s))) = next.pop() {
            let s = IVec3::from(s);
            if down.contains_key(&s) {
                continue;
            }
            down.insert(s, level);
            for to in self.ground.beside(s).into_iter().filter(|to| left.contains(to) && !down.contains_key(to)) {
                next.push(Reverse((level.max(to.y), to.to_array())));
            }
        }
        self.model.drains = down.into_iter().collect();
    }

    fn finish(mut self) -> Model {
        let current: Vec<usize> = (0..self.model.ponds.len()).map(|p| self.current(p)).collect();
        let fix = |to: &mut To| {
            if let To::Pond(p) = to {
                *p = current[*p];
            }
        };
        let model = &mut self.model;
        model.runs.iter_mut().flat_map(|r| &mut r.to).for_each(fix);
        for (i, pond) in model.ponds.iter_mut().enumerate() {
            if pond.merged.is_some() {
                (pond.spaces, pond.outs) = Default::default();
                continue;
            }
            pond.outs.iter_mut().for_each(|o| fix(&mut o.0));
            pond.outs.retain(|o| o.0 != To::Pond(i));
            model.spaces.extend(pond.spaces.iter().copied());
            if pond.room >= POND {
                model
                    .in_ponds
                    .extend(pond.spaces.iter().filter(|s| s.y < pond.level).map(|s| (column(*s), pond.level)));
            }
        }
        for run in 0..model.runs.len() {
            let followed = model.runs[run].altered || model.runs[run].down.is_some_and(|d| model.runs[d].altered);
            let run = &mut model.runs[run];
            run.bed.retain(|c| !model.in_ponds.contains_key(c));
            if followed {
                // Some of it may still be on the way.
                let near = |c: &IVec2| {
                    (-3..=3).any(|x| {
                        (-3..=3).any(|z| {
                            let c = *c + IVec2::new(x, z);
                            (run.stretch.level - 20..=run.stretch.level + 1)
                                .any(|y| model.spaces.contains(&IVec3::new(c.x, y, c.y)))
                        })
                    })
                };
                run.bed.retain(|c| !near(c));
            }
        }
        // Each after all that comes into it.
        let nexts = |model: &Model, at: To| -> Vec<To> {
            match at {
                To::Run(r) => {
                    let run = &model.runs[r];
                    run.to.or(run.down.map(To::Run)).into_iter().collect()
                }
                To::Pond(p) => model.ponds[p].outs.iter().map(|o| o.0).collect(),
                To::Lake => Vec::new(),
            }
        };
        let (mut seen, mut order): (Vec<HashSet<usize>>, Vec<To>) = (vec![HashSet::default(); 2], Vec::new());
        let mut visit = |to: To| match to {
            To::Run(r) => seen[0].insert(r),
            To::Pond(p) => seen[1].insert(p),
            To::Lake => false,
        };
        for run in 0..model.runs.len() {
            let mut stack = Vec::new();
            if visit(To::Run(run)) {
                stack.push((To::Run(run), nexts(model, To::Run(run))));
            }
            while let Some((at, left)) = stack.last_mut() {
                match left.pop() {
                    Some(to) if visit(to) => stack.push((to, nexts(model, to))),
                    Some(_) => {}
                    None => {
                        order.push(*at);
                        stack.pop();
                    }
                }
            }
        }
        order.reverse();
        model.order = order;
        model.prune();
        self.model
    }
}

/// How far a column is from the middle of a river.
fn away(c: IVec2, stretch: &Stretch) -> f32 {
    let near = stretch.from.floor().as_ivec2();
    stretch.away((near + off_flat(c, near)).as_vec2() + 0.5)
}

impl Model {
    /// Leave out ways that only lead around in circles. A river that has no other runs on as it was generated.
    fn prune(&mut self) {
        let places: HashMap<usize, usize> = (0..)
            .zip(&self.order)
            .filter_map(|(i, to)| if let To::Pond(p) = to { Some((*p, i)) } else { None })
            .collect();
        let runs: HashMap<usize, usize> = (0..)
            .zip(&self.order)
            .filter_map(|(i, to)| if let To::Run(r) = to { Some((*r, i)) } else { None })
            .collect();
        for (p, pond) in self.ponds.iter_mut().enumerate() {
            let Some(here) = places.get(&p) else { continue };
            pond.outs.retain(|o| match o.0 {
                To::Pond(to) => places.get(&to) > Some(here),
                To::Run(to) => runs.get(&to) > Some(here),
                To::Lake => true,
            });
        }
        let mut dead: HashSet<usize> = HashSet::default();
        // From the bottom up.
        for to in self.order.iter().rev() {
            let To::Pond(p) = *to else { continue };
            let pond = &mut self.ponds[p];
            pond.outs.retain(|o| !matches!(o.0, To::Pond(to) if dead.contains(&to)));
            let total: f32 = pond.outs.iter().map(|o| o.1).sum();
            pond.outs.iter_mut().for_each(|o| o.1 /= total);
            // One that's too big to ever be full has no way out either.
            if pond.outs.is_empty() && pond.spaces.len() <= BIGGEST {
                dead.insert(p);
            }
        }
        for run in &mut self.runs {
            run.to = run.to.filter(|to| !matches!(to, To::Pond(p) if dead.contains(p)));
        }
    }

    /// Let water run for so many seconds. Ponds that are near are only looked at.
    fn run(&mut self, seconds: f32, is_near: impl Fn(usize) -> bool) {
        for run in &mut self.runs {
            run.flow = run.stretch.gives as f32;
        }
        for pond in &mut self.ponds {
            pond.comes = 0.0;
        }
        for i in 0..self.order.len() {
            let mut goes: Vec<(To, f32)> = Vec::new();
            match self.order[i] {
                To::Run(r) => {
                    let run = &mut self.runs[r];
                    let flow = run.flow;
                    let to = run.to.or(run.down.map(To::Run));
                    goes.extend(to.filter(|_| flow > 0.0).map(|to| (to, flow)));
                }
                To::Pond(p) => {
                    let pond = &mut self.ponds[p];
                    if !pond.full && !is_near(p) {
                        pond.water += pond.comes * PART * seconds;
                        pond.full = pond.water >= pond.room && pond.spaces.len() <= BIGGEST;
                    }
                    goes.extend(pond.outs.iter().map(|o| (o.0, pond.goes() * o.1)));
                }
                To::Lake => {}
            }
            for (to, flow) in goes {
                match to {
                    To::Run(r) => self.runs[r].flow += flow,
                    To::Pond(p) => self.ponds[p].comes += flow,
                    To::Lake => {}
                }
            }
        }
    }
}

/// What's to be done about the water in a space, or a whole column of a bed.
#[derive(Clone, Copy)]
struct Todo {
    /// Up to where there's to be water, at least or at most.
    to: f32,
    raise: bool,
    lower: bool,
}

#[derive(Default)]
pub(crate) struct Courses {
    /// Columns where land was changed by water.
    pub altered: PlaceSet<IVec2>,
    /// When that last was, if it hasn't been looked at since.
    since: Option<f64>,
    job: Option<Receiver<Model>>,
    model: Model,
    /// The time that rivers have caught up with.
    time: Option<f64>,
    todo: HashMap<ChunkPos, Places<Space, Todo>>,
    /// Where water was still moving when the player left.
    left: PlaceSet<Space>,
}

impl Courses {
    /// Water was here when it stopped being near the player.
    pub fn leave(&mut self, s: Space, time: f64) {
        let pos = chunk_of(column(s));
        let close = |c: &IVec2| chunk_of(*c).distance_squared(pos) <= FLOODS * FLOODS;
        if !self.model.spaces.contains(&s) && self.altered.iter().any(close) {
            self.left.insert(s);
            self.since.get_or_insert(time);
        }
    }

    pub fn alter(&mut self, c: IVec2, time: f64) {
        self.altered.insert(c.wrapped());
        self.since = Some(time);
    }

    pub fn is_settled(&self, flow: &Flow) -> bool {
        self.job.is_none() && self.todo.keys().all(|pos| flow.near.contains(pos))
    }

    /// How much water goes from one end of a river to the other, in parts, if that may have changed.
    pub fn flow(&self, from: Vec2, to: Vec2) -> Option<f32> {
        let run = &self.model.runs[self.model.named.get(from, to)?];
        // Its water is followed from here on.
        Some(if run.to.is_some() { 0.0 } else { run.flow })
    }

    /// How high the pond that a column is in gets.
    pub fn in_pond(&self, column: IVec2) -> Option<f32> {
        self.model.in_ponds.get(&column).map(|&level| level as f32 + OVER)
    }

    /// Where water that's followed gets in or out of what's near: from where, to where, and how much, in parts.
    pub fn crossings(&self, is_near: impl Fn(Vec2) -> bool) -> Vec<(Space, Space, f32)> {
        let is_near = |s: Space| is_near(Vec2::new(s.x as f32 + 0.5, s.z as f32 + 0.5));
        let mut all: Vec<(Space, Space, f32)> = Vec::new();
        for pond in self.model.ponds.iter().filter(|p| p.comes > 0.0) {
            for (_, share, path) in &pond.outs {
                for step in path.windows(2).filter(|w| is_near(w[0]) != is_near(w[1])) {
                    // Not where it only just goes out and back in.
                    let close = |c: &(Space, Space, f32)| {
                        off(c.0, step[1]).with_y(0).length_squared() < 100 && is_near(c.0) && is_near(step[1])
                    };
                    match all.iter().position(close) {
                        Some(i) => drop(all.remove(i)),
                        None => all.push((step[0], step[1], pond.comes * share)),
                    }
                }
            }
        }
        all
    }

    fn add(&mut self, s: Space, to: f32, raise: bool, lower: bool) {
        self.todo.entry(chunk_of(column(s))).or_default().insert(s, Todo { to, raise, lower });
    }

    /// Note what's to be done where water now runs, or doesn't anymore.
    fn compare(&mut self, land: &Land) {
        let mut model = std::mem::take(&mut self.model);
        for run in &mut model.runs {
            // By a lake, there's always water.
            let dry = run.flow <= 0.0 && run.stretch.level > WATER_LEVEL + 1;
            let middle = run.stretch.from.midpoint(run.stretch.to).floor().as_ivec2();
            // A bed is as it was generated until then.
            let was_dry = run.was_dry.unwrap_or_else(|| land.has(chunk_of(middle)) && !land.is_wet(middle.x, middle.y));
            run.was_dry = Some(dry);
            if dry == was_dry {
                continue;
            }
            let level = run.stretch.level;
            for c in &run.bed {
                // From the bottom of the bed, wherever that is.
                self.add(IVec3::new(c.x, -1, c.y), level as f32 + 0.5, !dry, dry);
            }
        }
        for pond in model.ponds.iter_mut().filter(|p| p.merged.is_none()) {
            let over = if pond.room >= POND { OVER } else { 0.0 };
            let height = if pond.full { pond.level as f32 + over } else { pond.height(pond.water) };
            let shown =
                pond.shown.is_some_and(|shown| (shown - height).abs() < SHOWN && (!pond.full || shown == height));
            if pond.comes > 0.0 && !shown {
                pond.shown = Some(height);
                for s in pond.spaces.iter().filter(|s| (s.y as f32) < height) {
                    self.add(*s, height, true, false);
                }
            }
            let runs = pond.goes() > 0.0;
            if std::mem::replace(&mut pond.ran, runs) == runs {
                continue;
            }
            let spaces: PlaceSet<Space> = pond.spaces.iter().copied().collect();
            for (_, share, path) in &pond.outs {
                let half = rivers::half(pond.goes() * share);
                let wide = half as i32;
                for s in path.iter().filter(|s| s.y == pond.level) {
                    let around = (-wide..=wide).flat_map(|x| (-wide..=wide).map(move |z| IVec3::new(x, 0, z)));
                    let round = around.filter(|d| d.as_vec3().length() <= half).map(|d| *s + d);
                    for s in round.filter(|s| spaces.contains(s)) {
                        self.add(s, s.y as f32 + 0.5, runs, !runs);
                    }
                }
            }
        }
        self.model = model;
    }
}

impl World {
    /// Catch up with what rivers do. Returns whether what comes to the player may have changed.
    pub(crate) fn tick_courses(&mut self) -> bool {
        if self.courses.altered.is_empty() {
            return false;
        }
        let built = self.build_courses();
        let seconds = (self.time - self.courses.time.unwrap_or(self.time)).max(0.0) as f32;
        self.courses.time = Some(self.time);
        self.watch_ponds();
        let near = &self.flow.near;
        let model = &mut self.courses.model;
        let before: Vec<f32> = model.ponds.iter().map(Pond::goes).collect();
        // Those that spill near the player.
        let in_near = |s: &Space| near.contains(&chunk_of(column(*s)));
        let spills = |p: &Pond| p.outs.iter().any(|o| o.2.last().is_some_and(in_near));
        let are_near: Vec<bool> = model.ponds.iter().map(spills).collect();
        model.run(seconds, |p| are_near[p]);
        let changed = built || !model.ponds.iter().map(Pond::goes).eq(before);
        let land = self.land.clone();
        self.courses.compare(&land);
        self.soak_beds(seconds);
        self.flow.busy = true;
        self.show_courses();
        self.flow.busy = false;
        changed
    }

    /// Work out where water goes, once land has been changed. Returns whether that's just been done.
    fn build_courses(&mut self) -> bool {
        let waits = self.waits;
        let receive =
            |job: &Receiver<Model>| if waits { job.recv().map_err(TryRecvError::from) } else { job.try_recv() };
        match self.courses.job.as_ref().map(receive) {
            Some(Ok(model)) => {
                self.courses.job = None;
                for &(s, level) in &model.drains {
                    self.courses.add(s, level as f32, false, true);
                }
                // What's still the same is as full as it was.
                let old = std::mem::replace(&mut self.courses.model, model);
                let model = &mut self.courses.model;
                for run in &mut model.runs {
                    let same = old.named.get(run.stretch.from, run.stretch.to);
                    run.was_dry = same.and_then(|i| old.runs[i].was_dry);
                }
                let filled: Places<Space, &Pond> =
                    old.ponds.iter().filter(|p| p.room >= POND).filter_map(|p| Some((*p.spaces.first()?, p))).collect();
                for pond in &mut model.ponds {
                    let same = pond.spaces.first().and_then(|s| filled.get(s));
                    if let Some(old) = same.filter(|o| o.level == pond.level && o.spaces.len() == pond.spaces.len()) {
                        (pond.water, pond.full, pond.shown) = (old.water, old.full, old.shown);
                    }
                }
                return true;
            }
            Some(Err(TryRecvError::Empty)) => return false,
            // It failed. There's always the next change.
            Some(Err(TryRecvError::Disconnected)) => self.courses.job = None,
            None => {}
        }
        if self.courses.since.is_some_and(|t| self.time - t >= QUIET) {
            self.courses.since = None;
            let (send, receive) = channel();
            self.courses.job = Some(receive);
            let (land, chunks, altered) = (self.land.clone(), self.chunks.share_all(), self.courses.altered.clone());
            let mut old = self.courses.model.spaces.clone();
            old.extend(self.courses.left.drain());
            crate::background::spawn("courses", move || {
                let ground = Ground { land, chunks, known: HashMap::default() };
                // Nobody may be waiting for it anymore.
                let _ = send.send(Builder::build(ground, &altered, old));
            });
        }
        false
    }

    /// See how full ponds near the player are, and keep what's past the edge level with the rest.
    fn watch_ponds(&mut self) {
        let Self { flow, courses, .. } = self;
        for pond in courses.model.ponds.iter_mut().filter(|p| p.room >= POND && p.merged.is_none()) {
            let is_near = |s: &Space| flow.near.contains(&chunk_of(column(*s)));
            let near: Vec<(u32, Space)> =
                pond.spaces.iter().filter(|s| is_near(s)).filter_map(|s| Some((flow.pool_at(*s)?, *s))).collect();
            // Without where it spills, there's no telling.
            if !pond.outs.iter().any(|o| o.2.last().is_some_and(is_near)) {
                continue;
            }
            let wet: Vec<_> = near.iter().filter(|(i, _)| flow.pools[*i as usize].water > 0.1).collect();
            let depth = |level: f32, s: &Space| (level.min(pond.level as f32) - s.y as f32).max(0.0);
            let mut water: f32 = near.iter().map(|(i, s)| depth(flow.pools[*i as usize].level(), s)).sum();
            let far: Vec<Space> = pond.spaces.iter().filter(|s| !is_near(s)).copied().collect();
            if !far.is_empty() && !wet.is_empty() {
                let here = wet.iter().map(|(i, _)| flow.pools[*i as usize].level()).sum::<f32>() / wet.len() as f32;
                let there = pond.shown.unwrap_or_else(|| pond.height(pond.water));
                let area = far.iter().filter(|s| (s.y as f32) < there.max(here)).count() as f32;
                let level = (here * wet.len() as f32 + there * area) / (wet.len() as f32 + area);
                let by = (level - here).clamp(-0.2, 0.2);
                // What the rest gets is what's here less.
                for (i, _) in &wet {
                    let pool = &mut flow.pools[*i as usize];
                    if pool.kind == Kind::Free {
                        pool.water = (pool.water + by).max(0.0);
                    }
                }
                let moved = if area > 0.0 { by * wet.len() as f32 / area } else { 0.0 };
                let there = there - moved;
                water += far.iter().map(|s| depth(there, s)).sum::<f32>();
            } else {
                let there = pond.shown.unwrap_or_else(|| pond.height(pond.water));
                water += far.iter().map(|s| depth(there, s)).sum::<f32>();
            }
            pond.water = water.min(pond.room);
            let runs_over = |(_, _, path): &(To, f32, Vec<Space>)| {
                let pool = path.last().and_then(|s| flow.pool_at(*s)).map(|i| &flow.pools[i as usize]);
                pool.is_some_and(|p| p.kind == Kind::Free && p.through > 0.05)
            };
            let still = pond.full && pond.lacks() < pond.room * 0.1;
            pond.full = still || pond.is_filled() || pond.outs.iter().any(runs_over);
        }
    }

    /// Dry up beds near the player that no water comes to anymore.
    fn soak_beds(&mut self, seconds: f32) {
        let Self { flow, courses, .. } = self;
        for c in courses.model.runs.iter().filter(|r| r.flow <= 0.0).flat_map(|r| &r.bed) {
            for i in flow.pools_in(*c).to_vec() {
                let pool = &mut flow.pools[i as usize];
                if pool.kind == Kind::Free && pool.through < 0.02 {
                    pool.water = (pool.water - SOAKS * seconds).max(0.0);
                }
            }
        }
    }

    /// Change blocks to where water is, but not near the player.
    fn show_courses(&mut self) {
        let mut ready: Vec<ChunkPos> =
            self.courses.todo.keys().filter(|pos| !self.flow.near.contains(pos)).copied().collect();
        ready.sort_by_key(|pos| (pos.x, pos.z));
        for pos in ready.into_iter().take(CHUNKS) {
            let Some(todo) = self.courses.todo.remove(&pos) else { continue };
            // Where there's none yet, a river that's dammed would be generated as it was before.
            self.make_chunk(pos);
            let Some(chunk) = self.known_chunk(pos) else { continue };
            for (s, todo) in todo {
                if chunk.is_lake(s.x, s.z) {
                    continue;
                }
                let blocks = chunk.whole_column(s.x, s.z);
                let at = |y: i32| blocks.get(y as usize).copied().unwrap_or(Block::Stone);
                let mut top = todo.to.ceil() as i32;
                let mut y = s.y;
                let mut to = todo.to;
                if y < 0 {
                    // All of a bed, up to where water last was: there may be a waterfall.
                    if todo.raise {
                        to = to.min(chunk.level(s.x, s.z) as f32 + 0.5);
                    }
                    top = to.ceil() as i32;
                    y = top - 1;
                    while y > 0 && !passes(at(y)) && y > top - 4 {
                        y -= 1;
                    }
                    while y > 0 && passes(at(y - 1)) {
                        y -= 1;
                    }
                    if !passes(at(y)) || y < top - 12 {
                        continue;
                    }
                    if todo.lower {
                        to = y as f32;
                    }
                }
                // What it stood on may be gone.
                if y > 0 && passes(at(y - 1)) && todo.raise {
                    continue;
                }
                let mut highest = None;
                while passes(at(y)) && (y < top || at(y).is_wet()) {
                    let (p, block) = (IVec3::new(s.x, y, s.z), at(y));
                    if (y as f32) < to {
                        if block.is_wet() {
                            highest = Some(p);
                        } else if todo.raise && !block.is_opened() {
                            self.set(p, Block::Water);
                            highest = Some(p);
                        }
                    } else if block.is_wet() && todo.lower {
                        self.set_fill(p, None);
                        self.set(p, Block::Air);
                    }
                    y += 1;
                }
                if let Some(p) = highest {
                    let above = passes(at(p.y + 1)) && at(p.y + 1).is_wet() && !todo.lower;
                    let part = to - p.y as f32;
                    if !above && (0.0..=1.0).contains(&part) {
                        self.set_fill(p, Some((part * 16.0).round().clamp(1.0, 16.0) as u8));
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_column_is_as_far_from_a_river_from_either_side_of_the_seam() {
        let (from, to) = (Vec2::new(15_998.0, 4.0), Vec2::new(16_006.0, 4.0));
        let stretch = Stretch { from, to, level: 60, half: 2.0, gives: 1, down: None };
        for x in [16_003, 16_003 - AROUND] {
            assert_eq!(away(IVec2::new(x, 6), &stretch), 2.5);
        }
    }

    #[test]
    fn where_there_is_no_chunk_a_column_is_open_from_the_ground_up() {
        assert_eq!(open_over(60, 50), [(61, HEIGHT, 61)], "dry");
        assert_eq!(open_over(60, 63), [(61, HEIGHT, 64)], "with water over it");
    }
}
