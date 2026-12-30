//! Deer, geese and sheep live in herds. A herd is a size and a yearly route: it goes out along it in autumn, and back
//! later. They go south until spring. Geese also go over water, and as far as it takes to where it's warm enough for
//! them. Where a herd is on a day, it counts as that region's deer, so it eats and is hunted there. Its size stays with
//! it. Sheep stay in their mountains all year. Where it stays, it moves on once there's too little left to live on, or
//! too many hunters.
//!
//! In its region, a herd is around one chunk, its spot, and goes to another each day. That's where those of it that load are,
//! and where the real ones walk to: see `herding`. It goes by how much is left to eat there, whether that's loaded or not. The
//! real ones also look for another as soon as they find too little. Once they're hungry, they go off south instead, to where
//! nothing is loaded.
//!
//! Routes drift at random. Herds that get too big split, and small ones that meet become one.

use super::kinds::{DEER, Food, GOOSE, SHEEP, layer_of};
use super::{CHUNKS, KINDS, NONE_LEFT, Regions, SIDE, STEPS, YEAR_DAYS, chunk, index, warmth};
use crate::DAY;
use crate::Flat;
use crate::chunk::SIZE;
use crate::hash::{HashMap, HashSet};
use glam::Vec2;
use std::collections::VecDeque;

/// How a kind goes in herds.
struct Habits {
    kind: usize,
    /// How many regions from its summer place a herd goes at most, how much warmer than at the start of the world it has to
    /// be for it to stop before that, in degrees, how many regions it goes in a day, and on which days of the year it
    /// leaves.
    long: usize,
    warm: Option<f32>,
    a_day: usize,
    leaves: usize,
    returns: usize,
    /// Above how many a herd splits, and below how many two that meet become one.
    splits: f32,
    merges: f32,
    /// How many chunks that it can live in there are for each herd in a new world.
    room: u32,
    /// Whether it only lives on mountain meadows: see `Fits::meadow`.
    high: bool,
}

const ALL_HABITS: [Habits; 3] = [
    Habits {
        kind: DEER,
        long: 10,
        warm: None,
        a_day: 2,
        leaves: 5,
        returns: 19,
        splits: 50.0,
        // Well below half of that, or those that just split would become one again.
        merges: 10.0,
        room: 5100,
        high: false,
    },
    Habits {
        kind: GOOSE,
        long: 100,
        warm: Some(12.0),
        a_day: 16,
        leaves: 5,
        returns: 19,
        splits: 100.0,
        merges: 15.0,
        room: 4100,
        high: false,
    },
    Habits {
        kind: SHEEP,
        long: 0,
        warm: None,
        a_day: 1,
        leaves: 5,
        returns: 19,
        splits: 24.0,
        merges: 5.0,
        room: 800,
        high: true,
    },
];
/// How good the meadows are, on average, in a region where a herd that keeps to them lives, and in a chunk it goes to.
const HOME: f32 = 0.1;
const SPOT: f32 = 0.5;
/// By how many regions its summer place moves in a year, at most.
const DRIFTS: usize = 2;
/// How many chunks from its spot a herd reaches.
const GATHERS: i32 = 2;
/// Within how many blocks of its spot those of a herd may be in another region: farther than it reaches.
const BORDER: f32 = ((GATHERS + 1) * SIZE * 2) as f32;
/// The best of how many chunks is a herd's next spot.
const LOOKS: usize = 4;
/// How likely a herd stays in each region that's warm enough for it. Others go on, or all would be at the edge of those.
const STAYS: f32 = 0.2;
/// How often it goes to one that's no nearer to where it's headed.
const ASIDE: f32 = 0.25;

/// Through how many regions a herd goes at most to get to where nothing is loaded.
const FLEES: usize = 6;

/// Whether a kind only lives in herds.
pub(super) fn is_in_herds(kind: usize) -> bool {
    ALL_HABITS.iter().any(|h| h.kind == kind)
}

fn habits(kind: usize) -> &'static Habits {
    ALL_HABITS.iter().find(|h| h.kind == kind).expect("it goes in herds")
}

#[derive(Clone)]
pub struct Herd {
    pub kind: usize,
    /// It keeps this for as long as there is any of it.
    pub tag: u32,
    pub size: f32,
    /// The regions it goes through, from its summer place to where it is in winter.
    pub route: Vec<u32>,
    /// Where it is on that.
    pub(super) along: usize,
    /// The chunk that it's around, and the one that it was around before.
    pub(crate) spot: usize,
    pub(super) from: usize,
    /// How many of it are real, so not in `size`.
    pub(super) here: u32,
}

impl Herd {
    pub fn at(&self) -> usize {
        self.route[self.along] as usize
    }
}

/// The middle of a chunk.
pub(super) fn middle(i: usize) -> Flat {
    let pos = chunk(i);
    (Vec2::new(pos.x as f32 + 0.5, pos.z as f32 + 0.5) * SIZE as f32).into()
}

/// Whether a chunk is among those that a herd around a spot is in, if its kind can be there: see `gathers_in`.
pub(super) fn reaches(spot: usize, i: usize) -> bool {
    chunk(spot).distance_squared(chunk(i)) <= GATHERS * GATHERS
}

/// The day that herds move by after so many steps, at a time. Until all had their turn it stays the same, or some would miss
/// the day that they leave on.
pub(super) fn day_of(steps: usize, time: f64) -> usize {
    (time / DAY - (steps % STEPS) as f64 / STEPS as f64) as usize
}

impl Regions {
    /// Give a new world its herds.
    pub fn add_herds(&mut self) {
        self.add_herds_of(|_| true);
        self.count_herds();
    }

    /// The same, but only those of some kinds, as many more herds as it takes for the animals that are missing, and
    /// without counting them.
    pub(super) fn add_herds_of(&mut self, some: impl Fn(usize) -> bool) {
        for habits in ALL_HABITS.iter().filter(|h| KINDS[h.kind].starts > 0.0 && some(h.kind)) {
            let places: Vec<_> = (0..self.all.len()).filter(|&i| self.is_home(habits.kind, i)).collect();
            let chunks: u32 = places.iter().map(|&i| self.all[i].size).sum();
            // None come to loaded land: all of a herd would be there at once.
            let places: Vec<_> = places.into_iter().filter(|&i| self.all[i].out() > 0).collect();
            if places.is_empty() {
                continue;
            }
            // Not by how many herds there are: those of a new world soon split.
            let its = self.herds.iter().filter(|h| h.kind == habits.kind);
            let there: f32 = its.map(|h| h.size + h.here as f32).sum();
            let missing = (chunks / habits.room) as f32 - there / KINDS[habits.kind].starts;
            for _ in 0..missing.round() as u32 {
                let at = places[(self.random.next() * places.len() as f32) as usize];
                self.add_herd(habits.kind, at as u32, KINDS[habits.kind].starts);
                self.keep_off_loaded_land(self.herds.len() - 1);
            }
        }
    }

    /// On a day when herds of its kind are away, a new one is too: as far as it goes, but not where all is loaded.
    pub(super) fn send_out(&mut self, i: usize, day: usize) {
        let (kind, at) = (self.herds[i].kind, self.herds[i].at());
        if !(habits(kind).leaves..habits(kind).returns).contains(&day) {
            return;
        }
        let mut route = self.find_route(kind, at as u32);
        if day == habits(kind).leaves {
            // It has yet to leave, now or when it's its turn, or it would take where it gets to for its summer place.
            self.herds[i].route = route;
            return;
        }
        while route.len() > 1 && self.all[route[route.len() - 1] as usize].out() == 0 {
            route.pop();
        }
        let spot = self.find_spot(kind, route[route.len() - 1] as usize);
        let herd = &mut self.herds[i];
        (herd.along, herd.route, herd.spot, herd.from) = (route.len() - 1, route, spot, spot);
        self.keep_off_loaded_land(i);
    }

    /// If a herd is on loaded land, it's elsewhere in its region instead.
    fn keep_off_loaded_land(&mut self, i: usize) {
        let (kind, at) = (self.herds[i].kind, self.herds[i].at());
        if self.real.contains(&self.herds[i].spot) {
            let real = self.real.clone();
            if let Some(spot) = self.other_spot(kind, at, |i| !real.contains(&i)) {
                (self.herds[i].spot, self.herds[i].from) = (spot, spot);
            }
        }
    }

    /// Whether herds of a kind start out from here in a new world.
    fn is_home(&self, kind: usize, at: usize) -> bool {
        let region = &self.all[at];
        let grows = |food: Food| region.full[food as usize] > 0.0;
        region.suits(kind)
            && self.grows[region.row()].iter().any(|grows| *grows > 0.5)
            && self.is_high_enough(kind, at)
            && match kind {
                GOOSE => grows(Food::ShorePlants),
                _ => region.size * 2 >= (SIDE * SIDE) as u32,
            }
    }

    /// Whether there are enough mountain meadows in a region, if a kind only lives on those.
    fn is_high_enough(&self, kind: usize, at: usize) -> bool {
        !habits(kind).high || {
            let its = self.square_around(at).filter(|&i| self.land_of(kind, i) == Some(at));
            its.map(|i| (self.fits.meadow)(i)).sum::<f32>() >= HOME * self.all[at].size as f32
        }
    }

    pub(super) fn add_herd(&mut self, kind: usize, at: u32, size: f32) {
        let spot = self.find_spot(kind, at as usize);
        self.herds.push(Herd { kind, tag: self.next_tag, size, route: vec![at], along: 0, spot, from: spot, here: 0 });
        self.next_tag += 1;
    }

    /// The region of a chunk that a kind can be in. None of those in herds swim.
    pub(super) fn land_of(&self, kind: usize, i: usize) -> Option<usize> {
        self.region_of(layer_of(kind), (i, 0))
    }

    /// The chunks of the square that a region is in, from its corner.
    fn square_around(&self, at: usize) -> impl Iterator<Item = usize> + use<> {
        let (square, across) = (self.all[at].square as i32, CHUNKS / SIDE);
        let corner = (square % across * SIDE, square / across * SIDE);
        (0..SIDE * SIDE).map(move |i| index(corner.0 + i % SIDE, corner.1 + i / SIDE))
    }

    /// Where in a region a herd goes: where the most is left to eat, of some chunks.
    pub(super) fn find_spot(&mut self, kind: usize, at: usize) -> usize {
        let corner = self.square_around(at).next().expect("squares have chunks");
        self.other_spot(kind, at, |_| true).unwrap_or(corner)
    }

    /// The same, but only of those that suit it, if there are any.
    fn other_spot(&mut self, kind: usize, at: usize, suits: impl Fn(usize) -> bool) -> Option<usize> {
        let all = self.square_around(at);
        let all = all.filter(|&i| self.land_of(kind, i) == Some(at) && suits(i));
        let all: Vec<_> = all.map(|i| i as u32).collect();
        let is_meadow = |i: &u32| (self.fits.meadow)(*i as usize) >= SPOT;
        let meadows: Vec<_> = all.iter().copied().filter(|i| habits(kind).high && is_meadow(i)).collect();
        let all = if meadows.is_empty() { all } else { meadows };
        let some: Vec<_> = (0..LOOKS).filter_map(|_| self.pick(&all)).map(|i| i as usize).collect();
        let finds = some.into_iter().map(|i| (i, self.finds_around(kind, i)));
        finds.max_by(|a, b| a.1.total_cmp(&b.1)).map(|best| best.0)
    }

    /// How much there is to eat for a herd around a chunk, loaded or not, in kcal × how well it eats that.
    fn finds_around(&self, kind: usize, i: usize) -> f32 {
        let around = chunk(i).within(GATHERS).into_iter().map(|pos| index(pos.x, pos.z));
        let finds = |i: usize| {
            let left = self.left_in(i);
            KINDS[kind].eats.iter().map(|(food, well)| well * left(*food)).sum::<f32>()
        };
        around.map(finds).sum()
    }

    /// The chunks that a herd is in, if its kind can be there.
    pub(super) fn gathers_in(&self, herd: &Herd) -> Vec<usize> {
        let around = chunk(herd.spot).within(GATHERS).into_iter().map(|pos| index(pos.x, pos.z));
        around.filter(|&i| self.land_of(herd.kind, i).is_some()).collect()
    }

    /// The middle of where the herd with this tag is, or is going.
    pub fn herd_spot(&self, tag: u32) -> Option<Flat> {
        self.herds.iter().find(|h| h.tag == tag).map(|h| middle(h.spot))
    }

    /// Where the herd with this tag was before it went to its spot.
    pub(crate) fn herd_from(&self, tag: u32) -> Option<Flat> {
        self.herds.iter().find(|h| h.tag == tag).map(|h| middle(h.from))
    }

    /// Where the herd with this tag went, if it left one of its own behind on loaded land: it's in another region, and not
    /// just around the border.
    pub(crate) fn left_behind(&self, tag: u32, at: Flat) -> Option<Flat> {
        let herd = self.herds.iter().find(|h| h.tag == tag)?;
        let spot = middle(herd.spot);
        let is_near = spot.distance(at) < BORDER || self.real.contains(&herd.spot);
        (!is_near && self.region_near(herd.kind, at) != Some(herd.at())).then_some(spot)
    }

    /// The last herd that was added was around this chunk before.
    #[cfg(test)]
    pub(crate) fn herd_came_from(&mut self, from: crate::chunk::ChunkPos) {
        self.herds.last_mut().expect("there's one").from = index(from.x, from.z);
    }

    /// Have a herd that's all real, and goes to a chunk.
    #[cfg(test)]
    pub(crate) fn add_real_herd(&mut self, kind: crate::animals::Kind, to: crate::chunk::ChunkPos, here: u32) -> u32 {
        let spot = index(to.x, to.z);
        let kind = super::real::number(kind).expect("it goes in herds");
        let at = self.land_of(kind, spot).expect("it's land");
        self.add_herd(kind, at as u32, 0.0);
        let herd = self.herds.last_mut().expect("it was just added");
        (herd.spot, herd.from, herd.here) = (spot, spot, here);
        herd.tag
    }

    /// The herd with this tag goes to another spot in its region, if there's any. If it never `was_there`, at the last one, it
    /// still comes from where it did.
    pub(crate) fn move_on(&mut self, tag: u32, was_there: bool) {
        self.move_to(tag, was_there, |_| true);
    }

    /// The same, but only to a spot that suits it. Returns whether there's one.
    pub(crate) fn move_to(&mut self, tag: u32, was_there: bool, suits: impl Fn(Flat) -> bool) -> bool {
        let Some(i) = self.herds.iter().position(|h| h.tag == tag) else { return false };
        let (kind, at, last) = (self.herds[i].kind, self.herds[i].at(), self.herds[i].spot);
        let Some(spot) = self.other_spot(kind, at, |i| i != last && suits(middle(i))) else { return false };
        self.herds[i].spot = spot;
        if was_there {
            self.herds[i].from = last;
        }
        true
    }

    /// The herd with this tag goes to the nearest region further south that none of is loaded, where it's only a number. If
    /// there's no way to one, it stays in its region. Returns whether there is.
    pub(crate) fn go_south(&mut self, tag: u32) -> bool {
        let Some(i) = self.herds.iter().position(|h| h.tag == tag) else { return false };
        let kind = self.herds[i].kind;
        // Sheep keep to their mountains.
        if habits(kind).long == 0 {
            return false;
        }
        let Herd { route, along, .. } = &self.herds[i];
        // If its own way leads to one, it only goes on along that.
        let ahead = (along + 1..route.len()).find(|&n| !self.loaded.contains_key(&(route[n] as usize)));
        let way = if ahead.is_none() { self.way_south(kind, route[*along]) } else { None };
        let was = self.herds[i].at();
        let herd = &mut self.herds[i];
        match (ahead, way) {
            (Some(ahead), _) => herd.along = ahead,
            (None, Some(way)) => {
                herd.route.truncate(herd.along + 1);
                herd.route.extend(&way);
                herd.along = herd.route.len() - 1;
            }
            (None, None) => return false,
        }
        let at = self.herds[i].at();
        // Those of it that are numbers go too: what's left of them there.
        let others = self.herds.iter().filter(|h| h.kind == kind && h.tag != tag && h.at() == was);
        let (size, others) = (self.herds[i].size, others.map(|h| h.size).sum::<f32>());
        let its = if size > 0.0 { self.all[was].count(kind) * size / (size + others) } else { 0.0 };
        self.herds[i].size = its;
        for (region, more) in [(was, -its), (at, its)] {
            let count = self.all[region].count(kind) + more;
            self.all[region].set_count(kind, count.max(0.0));
        }
        let spot = self.find_spot(kind, at);
        self.herds[i].from = std::mem::replace(&mut self.herds[i].spot, spot);
        true
    }

    /// So many real ones of the herd with this tag are stuck around here, so they're a herd that lives here from now on. If it
    /// has none but those, it's the same herd. Returns its tag.
    pub(crate) fn settle(&mut self, tag: u32, stuck: u32, others: bool, here: Flat) -> Option<u32> {
        let i = self.herds.iter().position(|h| h.tag == tag)?;
        let kind = self.herds[i].kind;
        let region = self.region_near(kind, here)? as u32;
        let is_all = !others && self.herds[i].size < NONE_LEFT;
        let is_home = self.is_high_enough(kind, region as usize);
        let (i, tag) = if is_all {
            (i, tag)
        } else {
            self.herds[i].here = self.herds[i].here.saturating_sub(stuck);
            let tag = self.split_off(i, 0.0, stuck);
            (self.herds.len() - 1, tag)
        };
        let pos = crate::chunk::ChunkPos::of_block(here.x.floor() as i32, here.z.floor() as i32);
        let herd = &mut self.herds[i];
        // It still has the rest of its way before it, if this is on that.
        match herd.route.iter().position(|r| *r == region) {
            Some(along) => herd.along = along,
            // Sheep that strayed from their mountains still live there.
            None if !is_home => {}
            None => (herd.route, herd.along) = (vec![region], 0),
        }
        (herd.spot, herd.from) = (index(pos.x, pos.z), index(pos.x, pos.z));
        Some(tag)
    }

    /// The regions on the way to that one, without the first.
    fn way_south(&self, kind: usize, from: u32) -> Option<Vec<u32>> {
        let mut ways = VecDeque::from([vec![from]]);
        let mut seen = HashSet::from_iter([from]);
        while let Some(way) = ways.pop_front() {
            let here = way[way.len() - 1];
            if self.nearer(here, from) > 0.0 && !self.loaded.contains_key(&(here as usize)) {
                return Some(way[1..].to_vec());
            }
            if way.len() > FLEES {
                continue;
            }
            for &(to, _) in self.all[here as usize].ways(kind) {
                if self.is_high_enough(kind, to as usize) && seen.insert(to) {
                    ways.push_back([&way[..], &[to]].concat());
                }
            }
        }
        None
    }

    /// How many of each herd are real, by its tag.
    pub fn count_here(&mut self, real: &HashMap<u32, u32>) {
        self.herds.iter_mut().for_each(|h| h.here = real.get(&h.tag).copied().unwrap_or(0));
    }

    /// The biggest herd in a region.
    pub(super) fn biggest_herd(&self, kind: usize, at: usize) -> Option<usize> {
        let here = |h: &usize| (self.herds[*h].kind, self.herds[*h].at()) == (kind, at) && self.herds[*h].size > 0.0;
        (0..self.herds.len()).filter(here).max_by(|a, b| self.herds[*a].size.total_cmp(&self.herds[*b].size))
    }

    /// One is back with its herd, wherever that is, which is returned. If there's none like that, it's with one that's here,
    /// or starts it again.
    pub(super) fn give_to_herd(&mut self, kind: usize, at: usize, tag: Option<u32>, grown: f32) -> usize {
        let all = &mut self.herds;
        let its = all.iter().position(|h| h.kind == kind && Some(h.tag) == tag);
        if let Some(i) = its.or_else(|| all.iter().position(|h| (h.kind, h.at()) == (kind, at))) {
            all[i].size += grown;
            all[i].here = all[i].here.saturating_sub(1);
            return all[i].at();
        }
        self.add_herd(kind, at as u32, grown);
        if let (Some(herd), Some(tag)) = (self.herds.last_mut(), tag) {
            herd.tag = tag;
        }
        at
    }

    /// One of them, at random.
    fn pick(&mut self, from: &[u32]) -> Option<u32> {
        from.get((self.random.next() * from.len() as f32) as usize).copied()
    }

    /// How much nearer to where herds are headed one region is than another: south is where it's usually warmer.
    fn nearer(&self, to: u32, from: u32) -> f32 {
        let warm = |r: u32| warmth(self.all[r as usize].row());
        warm(to) - warm(from)
    }

    /// Whether herds of a kind go on from a region in autumn because it isn't warm enough there. Those that go only so far
    /// always do.
    pub(super) fn is_cold(&self, kind: usize, region: u32) -> bool {
        habits(kind).warm.is_none_or(|warm| warmth(self.all[region as usize].row()) < warm)
    }

    /// A way to where a kind goes in autumn from a region, at random.
    fn find_route(&mut self, kind: usize, from: u32) -> Vec<u32> {
        let mut route = vec![from];
        while route.len() <= habits(kind).long {
            let here = route[route.len() - 1];
            if !self.is_cold(kind, here) && self.random.next() < STAYS {
                break;
            }
            let new = self.all[here as usize].ways(kind).iter().map(|b| b.0).filter(|to| !route.contains(to));
            let (on, others): (Vec<_>, Vec<_>) = new.partition(|&to| self.nearer(to, here) > 0.0);
            let aside: Vec<_> = others.into_iter().filter(|&to| self.nearer(to, here) == 0.0).collect();
            let goes_aside = !aside.is_empty() && (on.is_empty() || self.random.next() < ASIDE);
            let Some(to) = self.pick(if goes_aside { &aside } else { &on }) else { break };
            route.push(to);
        }
        route
    }

    /// Herds get as big as what's left of their kind where they are.
    pub(super) fn size_herds(&mut self) {
        let mut were: HashMap<(usize, usize), f32> = HashMap::default();
        self.herds.iter().for_each(|h| *were.entry((h.kind, h.at())).or_default() += h.size);
        for herd in &mut self.herds {
            let were = were[&(herd.kind, herd.at())];
            if were > 0.0 {
                herd.size *= self.all[herd.at()].count(herd.kind) / were;
            }
        }
    }

    /// Once a step has passed: herds are as big as what's left of them, and those whose turn it is move on. Each does so once
    /// a day, but all at once would make a tick long.
    pub(super) fn move_herds(&mut self, step: usize) {
        let is_time = |herd: &Herd| herd.tag as usize % STEPS == step % STEPS;
        self.size_herds();
        let day = self.day % YEAR_DAYS;
        for i in (0..self.herds.len()).filter(|i| is_time(&self.herds[*i])).collect::<Vec<_>>() {
            let kind = self.herds[i].kind;
            let habits = habits(kind);
            if day == habits.leaves {
                let from = self.drift(kind, self.herds[i].at() as u32);
                (self.herds[i].route, self.herds[i].along) = (self.find_route(kind, from), 0);
            }
            (0..habits.a_day).for_each(|_| self.step(i, (habits.leaves..habits.returns).contains(&day)));
            let spot = self.find_spot(kind, self.herds[i].at());
            self.herds[i].from = std::mem::replace(&mut self.herds[i].spot, spot);
        }
        self.split_herds();
        self.merge_herds();
        self.count_herds();
    }

    /// Where a herd that was here leaves from this year.
    fn drift(&mut self, kind: usize, mut at: u32) -> u32 {
        for _ in 0..DRIFTS {
            let mut to = vec![at];
            let near = self.all[at as usize].ways(kind).iter().map(|b| b.0);
            to.extend(near.filter(|&r| self.is_high_enough(kind, r as usize)));
            at = self.pick(&to).unwrap_or(at);
        }
        at
    }

    /// A herd goes on to the next region: out along its route or back if it isn't there yet, or else to where it's better,
    /// if it would get smaller here.
    fn step(&mut self, i: usize, out: bool) {
        let herd = &self.herds[i];
        let last = herd.route.len() - 1;
        if out && herd.along < last {
            self.herds[i].along += 1;
        } else if !out && herd.along > 0 {
            self.herds[i].along -= 1;
        } else if let Some(to) = self.better(herd.kind, herd.at(), out) {
            let herd = &mut self.herds[i];
            // In summer that's where it leaves from. In winter it has to find its way back, but not in circles.
            herd.route.truncate(if out { herd.route.iter().position(|r| *r == to).unwrap_or(last + 1) } else { 0 });
            herd.route.push(to);
            herd.along = herd.route.len() - 1;
        }
    }

    /// Which region beside this one is the best for a kind, if there'd be fewer of them each day here and it's better there.
    /// In `winter`, those that went to where it's warm stay where it is.
    fn better(&self, kind: usize, here: usize, winter: bool) -> Option<u32> {
        let good = |r: u32| match self.loaded.contains_key(&(r as usize)) {
            true => self.whole(r as usize).good(kind, self.winter),
            false => self.all[r as usize].good(kind, self.winter),
        };
        let stays_warm = winter && !self.is_cold(kind, here as u32);
        let near = self.all[here].ways(kind).iter().map(|b| b.0);
        let near = near.filter(|to| !(stays_warm && self.is_cold(kind, *to)));
        let here = good(here as u32);
        if here >= 0.0 {
            return None;
        }
        let near = near.filter(|to| self.is_high_enough(kind, *to as usize));
        let best = near.map(|to| (to, good(to))).max_by(|a, b| a.1.total_cmp(&b.1))?;
        (best.1 > here).then_some(best.0)
    }

    /// So many of a herd, and so many real ones, are another from now on, at another spot. It goes the same way for now.
    /// Returns its tag.
    fn split_off(&mut self, i: usize, size: f32, here: u32) -> u32 {
        let herd = self.herds[i].clone();
        let spot = self.other_spot(herd.kind, herd.at(), |i| i != herd.spot).unwrap_or(herd.spot);
        // Its turn to move is the same, or it could move twice in a day, or not at all.
        let turns = STEPS as u32;
        let tag = self.next_tag + (herd.tag % turns + turns - self.next_tag % turns) % turns;
        self.herds.push(Herd { tag, size, here, spot, from: herd.spot, ..herd });
        self.next_tag = tag + 1;
        tag
    }

    /// If so many real ones are too many for the herd with this tag, half of them are another from now on, with the tag
    /// that's returned.
    pub(crate) fn split_real(&mut self, tag: u32, real: u32) -> Option<u32> {
        let i = self.herds.iter().position(|h| h.tag == tag)?;
        if real as f32 <= habits(self.herds[i].kind).splits {
            return None;
        }
        self.herds[i].here = real - real / 2;
        Some(self.split_off(i, 0.0, real / 2))
    }

    pub(super) fn split_herds(&mut self) {
        for i in 0..self.herds.len() {
            let Herd { kind, size, here, .. } = self.herds[i];
            // Those that are real count too, but only the others leave here: see `split_real` for them.
            let (here, all) = (here as f32, size + here as f32);
            let parts = (all / habits(kind).splits).ceil();
            if parts <= 1.0 || size <= 0.0 {
                continue;
            }
            let stays = (all / parts - here).max(0.0);
            self.herds[i].size = stays;
            for _ in 1..parts as u32 {
                self.split_off(i, (size - stays) / (parts - 1.0), 0);
            }
        }
    }

    fn merge_herds(&mut self) {
        let mut beside: HashMap<(usize, usize), Vec<usize>> = HashMap::default();
        for i in 0..self.herds.len() {
            let its = beside.entry((self.herds[i].kind, self.herds[i].at())).or_default();
            for &j in its.iter() {
                let (a, b) = (&self.herds[i], &self.herds[j]);
                let few = NONE_LEFT..habits(a.kind).merges;
                if a.here + b.here == 0 && few.contains(&a.size) && few.contains(&b.size) {
                    // The bigger one leads.
                    let (from, to) = if a.size > b.size { (j, i) } else { (i, j) };
                    self.herds[to].size += std::mem::take(&mut self.herds[from].size);
                }
            }
            its.push(i);
        }
    }

    /// Those that are left are the deer, geese or sheep where they are. Herds that hardly have any left are gone,
    /// unless others of them are real.
    pub(super) fn count_herds(&mut self) {
        self.herds.retain(|h| h.size >= NONE_LEFT || h.here > 0);
        self.all.iter_mut().for_each(|r| ALL_HABITS.iter().for_each(|h| r.set_count(h.kind, 0.0)));
        for herd in &self.herds {
            let here = &mut self.all[herd.at()];
            here.set_count(herd.kind, here.count(herd.kind) + herd.size);
        }
    }

    /// The regions aren't the same anymore: `now` is what each became, if there's anything left of it.
    pub(super) fn keep_herds(&mut self, now: impl Fn(u32) -> Option<u32>) {
        for i in 0..self.herds.len() {
            let herd = &self.herds[i];
            let stays = |r: &u32| now(*r);
            // Where it is, or else the nearest place on its route that's still there.
            let near = (0..herd.route.len()).filter(|&at| stays(&herd.route[at]).is_some());
            let Some(at) = near.min_by_key(|at| at.abs_diff(herd.along)) else {
                (self.herds[i].size, self.herds[i].here) = (0.0, 0);
                continue;
            };
            let still = |a: u32, b: u32| self.all[a as usize].ways(herd.kind).iter().any(|x| x.0 == b);
            let route: Vec<_> = herd.route.iter().map(stays).collect();
            // It can only go as far as the way is still open.
            let open = |a: usize, b: usize| route[a].zip(route[b]).is_some_and(|(a, b)| a == b || still(a, b));
            let first = (0..at).rev().take_while(|&n| open(n, n + 1)).last().unwrap_or(at);
            let last = (at + 1..route.len()).take_while(|&n| open(n - 1, n)).last().unwrap_or(at);
            let mut route: Vec<_> = route[first..=last].iter().flatten().copied().collect();
            let here = route[at - first];
            route.dedup();
            self.herds[i].along = route.iter().position(|r| *r == here).unwrap_or(0);
            self.herds[i].route = route;
            let (kind, at) = (self.herds[i].kind, self.herds[i].at());
            if self.land_of(kind, self.herds[i].spot) != Some(at) {
                self.herds[i].spot = self.find_spot(kind, at);
            }
        }
        self.count_herds();
    }
}

const _: () = assert!(CHUNKS / SIDE > 40 && KINDS.len() > SHEEP);

#[cfg(test)]
mod tests {
    use super::super::kinds::WOLF;
    use super::super::*;
    use super::*;
    use crate::regions::GOOD_LAND;
    use crate::regions::reading::woods;

    const GRASS: usize = Food::Grass as usize;
    const TWIGS: usize = Food::Twigs as usize;

    #[test]
    fn a_herd_reaches_the_chunks_that_it_gathers_in() {
        // Also around the edge of the world.
        for spot in [chunk(0), ChunkPos::new(-1, 0), ChunkPos::new(40, -70)] {
            let gathers: Vec<_> = spot.within(GATHERS).into_iter().map(|p| index(p.x, p.z)).collect();
            let spot_at = index(spot.x, spot.z);
            for i in spot.within(GATHERS + 3).into_iter().map(|p| index(p.x, p.z)) {
                assert_eq!(reaches(spot_at, i), gathers.contains(&i), "{spot:?} {i}");
            }
        }
    }

    /// A strip of good land, from the start's latitude south, with a herd at its northern end.
    fn strip(size: f32) -> Regions {
        let mut world = GOOD_LAND.clone();
        world.all = world.all.iter().take(20 * (CHUNKS / SIDE) as usize).cloned().collect();
        let is_gone = |region: &&mut u32| **region >= world.all.len() as u32;
        world.of_chunk[0].iter_mut().filter(is_gone).for_each(|region| *region = super::super::NONE);
        for (i, region) in world.all.iter_mut().enumerate() {
            region.beside = [i.checked_sub(100), Some(i + 100).filter(|i| *i < 2000)]
                .into_iter()
                .flatten()
                .map(|to| (to as u32, 20))
                .collect();
        }
        world.all.iter_mut().for_each(|r| r.around.clear());
        world.add_herd(DEER, 0, size);
        world.count_herds();
        world
    }

    #[test]
    fn sheep_never_stray_from_the_regions_with_meadows() {
        let mut world = strip(0.0);
        // Elsewhere there's always a bit.
        let its = |i: usize| chunk(i).z.rem_euclid(CHUNKS) / SIDE;
        world.fits.meadow = std::sync::Arc::new(move |i| if (4..7).contains(&its(i)) { 1.0 } else { 0.05 });
        let rows = |world: &Regions| its(world.herds[0].spot);
        let there: Vec<_> = (0..world.all.len()).filter(|&i| world.is_home(SHEEP, i)).collect();
        assert!(!there.is_empty() && there.len() < world.all.len() / 2, "{}", there.len());
        world.herds.clear();
        world.add_herd(SHEEP, there[there.len() / 2] as u32, 10.0);
        world.count_herds();
        // They'd find more elsewhere.
        there.iter().for_each(|&i| world.all[i].has[GRASS] = 0.0);
        for day in 0..2 * YEAR_DAYS {
            world.day = day;
            move_all(&mut world);
            assert!(there.contains(&world.herds[0].at()) && (4..7).contains(&rows(&world)), "day {day}");
        }
    }

    fn move_all(world: &mut Regions) {
        (0..STEPS).for_each(|step| world.move_herds(step));
    }

    #[test]
    fn a_herd_goes_south_in_autumn_and_back_in_spring() {
        let mut world = strip(10.0);
        let mut on = |day: usize| {
            while world.day < day {
                world.pass();
            }
            world.herds[0].at() / 100
        };
        assert_eq!(on(habits(DEER).leaves - 1), 0);
        let winter = on(habits(DEER).returns - 1);
        assert!(winter >= habits(DEER).long - DRIFTS, "{winter}");
        assert!(on(habits(DEER).returns + 1) < winter);
        assert!(on(YEAR_DAYS + habits(DEER).leaves - 1) <= DRIFTS);
    }

    #[test]
    fn a_herd_moves_in_one_step_of_a_day() {
        let mut world = strip(10.0);
        world.day = habits(DEER).leaves;
        let mut went = Vec::new();
        for step in 0..STEPS {
            let before = world.herds[0].along;
            world.move_herds(step);
            went.extend(Some(world.herds[0].along - before).filter(|far| *far > 0));
        }
        assert_eq!(went, [habits(DEER).a_day]);
    }

    #[test]
    fn the_day_is_the_same_until_all_herds_had_their_turn() {
        // Whatever time of day the first of them have it.
        for start in [0.0, 0.3, 0.99] {
            let days = (0..3 * STEPS).map(|steps| day_of(steps, (4.0 + start + steps as f64 / STEPS as f64) * DAY));
            assert!(days.enumerate().all(|(steps, day)| day == 4 + steps / STEPS), "{start}");
        }
    }

    #[test]
    fn a_herd_that_splits_off_has_the_same_turn() {
        let mut world = strip(2.5 * habits(DEER).splits);
        world.split_herds();
        world.next_tag += 3;
        world.herds[0].size = 2.5 * habits(DEER).splits;
        world.split_herds();
        let turn = |herd: &Herd| herd.tag as usize % STEPS;
        assert!(world.herds.len() > 4 && world.herds.iter().all(|herd| turn(herd) == turn(&world.herds[0])));
        let tags: std::collections::HashSet<_> = world.herds.iter().map(|herd| herd.tag).collect();
        assert_eq!(tags.len(), world.herds.len());
    }

    #[test]
    fn geese_from_the_far_north_get_to_where_its_warm_before_winter_and_back() {
        let mut world = GOOD_LAND.clone();
        let warm = |world: &Regions| warmth(world.all[world.herds[0].at()].row());
        let winter = (crate::climate::WINTER / crate::DAY) as usize;
        let north = (0..world.all.len()).find(|&i| warmth(world.all[i].row()) < -17.0).unwrap();
        world.add_herd(GOOSE, north as u32, 100.0);
        world.count_herds();
        for day in 0..=habits(GOOSE).leaves {
            (world.day = day, move_all(&mut world));
        }
        for day in habits(GOOSE).leaves + 1..YEAR_DAYS {
            (world.day = day, move_all(&mut world));
            if (winter..habits(GOOSE).returns).contains(&day) {
                assert!(warm(&world) >= habits(GOOSE).warm.unwrap(), "{day}: {}", warm(&world));
            }
        }
        (world.day = 0, move_all(&mut world));
        assert!(warm(&world) < -15.0);
    }

    #[test]
    fn a_herd_moves_on_from_where_theres_too_little_to_eat_or_too_many_wolves() {
        let mut world = strip(10.0);
        assert_eq!(world.better(DEER, 500, true), None);
        world.all[500].has[GRASS] = 0.0;
        world.all[500].has[TWIGS] = 0.0;
        world.all[400].has[GRASS] *= 0.8;
        assert_eq!(world.better(DEER, 500, true), Some(600));
        (world.herds[0].route, world.herds[0].along) = (vec![300, 400, 500], 2);
        world.step(0, true);
        assert_eq!(world.herds[0].route, [300, 400, 500, 600]);
        world.all[300].set_count(WOLF, 1000.0);
        assert!(world.better(DEER, 300, true).is_some());
        world.all[300].set_count(WOLF, 0.0);
        assert!(world.better(DEER, 300, true).is_none());
        // It doesn't go in circles.
        for food in [GRASS, TWIGS] {
            world.all[600].has[food] = 0.0;
            world.all[700].has[food] = 0.0;
            world.all[500].has[food] = world.all[500].full[food];
        }
        world.step(0, true);
        assert_eq!(world.herds[0].route, [300, 400, 500]);
    }

    /// The first square, the west half of which is loaded, with so much left to eat there and in the other.
    fn half(here: f32, there: f32) -> Regions {
        let mut world = GOOD_LAND.clone();
        for pos in (0..SIDE / 2).flat_map(|x| (0..SIDE).map(move |z| ChunkPos { x, z })) {
            world.load(pos, |_| false);
            let all = |share: f32| std::array::from_fn(|food| most(food) * share);
            world.read_chunk(pos, all(here), woods(1.0), |_| all(1.0));
        }
        world.sum_up();
        world.all[0].has[..FOOD].iter_mut().for_each(|has| *has *= there);
        world
    }

    #[test]
    fn herds_go_where_the_most_is_left_loaded_or_not() {
        let goes_here = |here, there| {
            let mut world = half(here, there);
            (0..200).filter(|_| chunk(world.find_spot(DEER, 0)).x < SIDE / 2).count()
        };
        let (bare_here, alike, bare_there) = (goes_here(0.0, 0.7), goes_here(0.7, 0.7), goes_here(0.7, 0.0));
        assert!(bare_here < 40 && (60..140).contains(&alike) && bare_there > 160, "{bare_here} {alike} {bare_there}");
    }

    #[test]
    fn a_herd_goes_south_past_all_regions_with_loaded_land_and_keeps_its_way_back() {
        let mut world = strip(10.0);
        let tag = world.herds[0].tag;
        // The first and the second region from its own on are loaded in part.
        for z in [SIDE - 1, SIDE] {
            world.load(ChunkPos { x: 0, z }, |_| false);
        }
        assert!(world.go_south(tag));
        let herd = &world.herds[0];
        assert_eq!((herd.at(), &herd.route[..]), (200, &[0, 100, 200][..]));
        assert_eq!(world.land_of(DEER, herd.spot), Some(200));
        // Those that are numbers are still there after that.
        assert_eq!([0, 200].map(|region| world.all[region].count(DEER)), [0.0, 10.0]);
        world.size_herds();
        assert_eq!(world.herds[0].size, 10.0);
        // It keeps the rest of its way.
        (world.herds[0].route, world.herds[0].along) = (vec![0, 100, 200, 300], 0);
        world.count_herds();
        assert!(world.go_south(tag));
        assert_eq!((world.herds[0].at(), world.herds[0].route.len()), (200, 4));
        // From the southern end there's no way on.
        (world.herds[0].route, world.herds[0].along) = (vec![1900], 0);
        world.count_herds();
        assert!(!world.go_south(tag) && world.herds[0].at() == 1900);
        world.add_herd(SHEEP, 0, 10.0);
        assert!(!world.go_south(world.herds[1].tag), "sheep stay in their mountains");
    }

    #[test]
    fn a_herd_that_goes_south_takes_nothing_from_others() {
        let mut world = strip(10.0);
        // One that's a number too, and one that's all real, and wasn't counted yet as the world was just loaded.
        world.add_herd(DEER, 0, 20.0);
        world.add_herd(DEER, 0, 0.0);
        world.all[0].set_count(DEER, 30.0);
        assert!(world.go_south(world.herds[0].tag));
        assert_eq!(world.herds.iter().map(|h| h.size).collect::<Vec<_>>(), [10.0, 20.0, 0.0]);
        assert_eq!([0, world.herds[0].at()].map(|region| world.all[region].count(DEER)), [20.0, 10.0]);
    }

    #[test]
    fn stuck_ones_live_where_they_are_and_the_rest_of_their_herd_stays_where_it_went() {
        let mut world = strip(10.0);
        let tag = world.herds[0].tag;
        (world.herds[0].route, world.herds[0].along, world.herds[0].here) = (vec![0, 100, 200], 2, 5);
        world.count_herds();
        let here = middle(index(3, SIDE + 3));
        let new = world.settle(tag, 5, false, here).unwrap();
        let of = |world: &Regions, tag| world.herds.iter().find(|h| h.tag == tag).cloned().unwrap();
        let (old, stuck) = (of(&world, tag), of(&world, new));
        assert_eq!((old.at(), old.size, old.here), (200, 10.0, 0));
        assert_eq!((stuck.at(), stuck.size, stuck.here, middle(stuck.spot)), (100, 0.0, 5, here));
        // It has none elsewhere, so it's still the same one.
        assert!(world.go_south(new));
        assert_eq!(world.settle(new, 5, false, here), Some(new));
        assert_eq!((of(&world, new).at(), world.herds.len()), (100, 2));
    }

    #[test]
    fn a_herd_leaves_a_region_thats_eaten_bare_whether_its_loaded_or_not() {
        let leaves = |here, there| half(here, there).better(DEER, 0, false).is_some();
        let shares = [(1.0, 1.0), (0.0, 1.0), (1.0, 0.0), (0.0, 0.0)];
        assert_eq!(shares.map(|(here, there)| leaves(here, there)), [false, false, false, true]);
    }

    #[test]
    fn a_herd_comes_from_the_last_spot_that_it_was_at() {
        let mut world = GOOD_LAND.clone();
        world.add_herd(DEER, 0, 10.0);
        let (tag, first) = (world.herds[0].tag, world.herds[0].spot);
        let mut goes = |was_there| {
            let last = world.herds[0].spot;
            world.move_on(tag, was_there);
            assert_ne!(world.herds[0].spot, last);
            (world.herds[0].from, last)
        };
        assert_eq!([goes(true).0, goes(false).0], [first; 2]);
        let (from, last) = goes(true);
        assert_eq!(from, last);
    }

    #[test]
    fn the_deer_where_a_herd_is_are_that_herd() {
        let mut world = strip(10.0);
        for _ in 0..9 {
            world.pass();
            assert_eq!(world.herds.len(), 1);
            let herd = &world.herds[0];
            assert_eq!(world.all[herd.at()].count(DEER), herd.size);
            assert!((world.count(DEER) - f64::from(herd.size)).abs() < 0.01);
        }
        assert!(world.herds[0].at() > 500, "it went south");
        // Those that are killed are gone from the herd, wherever it is next.
        let at = world.herds[0].at();
        world.all[at].set_count(DEER, 5.0);
        world.pass();
        assert!((3.0..7.0).contains(&world.herds[0].size), "{}", world.herds[0].size);
    }

    #[test]
    fn big_herds_split_and_small_ones_that_meet_become_one() {
        let mut world = strip(2.5 * habits(DEER).splits);
        world.split_herds();
        let third = |h: &Herd| (h.size - 125.0 / 3.0).abs() < 0.01;
        assert!(world.herds.len() == 3 && world.herds.iter().all(third), "none is over the most");
        assert!(world.herds[1..].iter().all(|h| h.spot != world.herds[0].spot), "they part");
        // If some are real, only the others leave.
        world.herds.truncate(1);
        (world.herds[0].size, world.herds[0].here) = (30.0, 45);
        world.split_herds();
        assert_eq!(world.herds.iter().map(|h| (h.size, h.here)).collect::<Vec<_>>(), [(0.0, 45), (30.0, 0)]);
        (world.herds[0].size, world.herds[0].here) = (30.0, 0);
        world.merge_herds();
        world.count_herds();
        assert_eq!(world.herds.len(), 2);
        world.herds.iter_mut().for_each(|h| h.size = 7.5);
        world.merge_herds();
        world.count_herds();
        assert_eq!(world.herds.iter().map(|h| h.size).collect::<Vec<_>>(), [15.0]);
    }

    #[test]
    fn a_herd_goes_only_as_far_as_its_way_is_open() {
        let mut world = GOOD_LAND.clone();
        world.add_herd(DEER, 0, 100.0);
        world.herds[0].route = world.find_route(DEER, 0);
        world.count_herds();
        let mut ways = Ways::all_land();
        // A river all the way across, after 3 squares.
        (0..CHUNKS).for_each(|x| ways.set(ChunkPos { x, z: 3 * SIDE }, false, true));
        world.change(ways);
        let herd = &world.herds[0];
        assert!(herd.size == 100.0 && herd.route.iter().all(|r| world.all[*r as usize].row() < 3), "{:?}", herd.route);
    }
}
