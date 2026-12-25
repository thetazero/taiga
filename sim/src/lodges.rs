//! Beavers' lodges: heaps of sticks and mud in the water, with a dry room that's only reached from underwater. Around
//! them are the stumps of trees that they felled, and in front, underwater, a pile of branches to eat in winter.
//!
//! They're put into the chunks they're in when they're built or change. Where there's none yet, that waits until there is.

use crate::animals::{Animal, Kind};
use crate::body::GAP;
use crate::burrows::toward;
use crate::chunk::{Chunk, SIZE, in_chunk};
use crate::climate::{AUTUMN, SPRING, Season, WINTER, YEAR, season};
use crate::digging::Dug;
use crate::drops::Drop;
use crate::ecology::UNSEEN;
use crate::food::Batch;
use crate::generate::{Species, TREE_CELL, Tree};
use crate::hash::{HashMap, HashSet};
use crate::noise::{hash01, place_hash01};
use crate::overview::share;
use crate::paths::{self, Aim, Through};
use crate::places::{PlaceSet, same};
use crate::players::Crowd;
use crate::saplings::blocks_of;
use crate::senses::Creature;
use crate::{
    Block, ChunkPos, DAY, FLAT_SIDES, Flat, Item, LOAD_RADIUS, Land, Point, Sim, Sound, TICK, World, fish, heading,
};
use glam::{IVec2, IVec3, Vec3, Vec3Swizzles};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::LazyLock;
use std::sync::atomic::AtomicBool;

/// How far from a lodge its beavers live, and how far apart lodges are, in blocks.
pub(crate) const HOME: f32 = 48.0;
const APART: f32 = 70.0;
/// How far off they look for a place for one.
const LOOKS: i32 = 48;
/// How many columns one that looks for a place gets to in a tick. It's slow.
const LOOKS_AT: usize = 16;
/// How far from a lodge they fell trees, and from water, in blocks.
const FELLS: i32 = 32;
const FROM_WATER: i32 = 12;
/// They go no farther than this for a tree, counting how much they dislike it.
const BOTHERS: f32 = 40.0;
/// How many trees they like there have to be around a new lodge.
const ENOUGH_TREES: usize = 6;
/// How far off a player could see a lodge turn up, or the trees by it fall: as far as land is loaded.
const SEEN: f32 = ((LOAD_RADIUS + 1) * SIZE + FELLS) as f32;
/// How many blocks of branches a beaver stores for the winter, which is enough if its lodge is as cold as outdoors; how
/// many a log makes, how many a tree that nobody sees them fell does, the twigs they gather in a step, and how many kcal
/// are in one.
const STORES: f32 = 2.3;
const LOG_GIVES: f32 = 0.75;
const TREE_GIVES: f32 = 8.0 * LOG_GIVES;
const TWIGS: f32 = 0.03;
const BRANCHES_FEED: f32 = 7300.0;
/// The most blocks that a pile is.
const BIGGEST_PILE: usize = 14;
/// How far out the way into a lodge starts.
const OUTSIDE: i32 = 6;
/// How fast beavers swim through it, and when they're scared.
const SWIMS: f32 = 1.8;
const DARTS: f32 = 4.0;
/// And how fast they move with a log.
const CARRIES: f32 = 1.5;
/// Seconds that they stay by the pile, and in between, in winter: the least and the most.
const EATS: f32 = 5.0;
const RESTS: (f32, f32) = (40.0, 120.0);
/// How far from the middle of a tree they gnaw at it, in blocks, and seconds between two.
const GNAWS_FROM: f32 = 1.4;
const UNTIL_NEXT: f32 = 45.0;
/// How many ticks it takes to pick up a log, about.
const PICKS_UP: u32 = 21;
/// How close they get to a log that's lying there to take it, in blocks.
const TAKES_FROM: f32 = 1.2;
/// And how far up or down: as high as two stumps, one on the other.
const TAKES_UP: f32 = 1.8;
/// How far off they flee into their lodge, in blocks.
const FLEES_HOME: f32 = 30.0;

pub struct Lodge {
    /// The bottom of the middle of the room.
    pub middle: IVec3,
    /// Which way its entrance is.
    pub out: IVec3,
    /// How many blocks of branches are stored.
    pub pile: f32,
    /// The columns of the trees they felled.
    pub felled: Vec<IVec2>,
    /// Whether its water is gone, so that nobody lives here.
    pub(crate) dry: bool,
    /// How many live here.
    pub(crate) residents: usize,
    /// Those they might fell, best first: the bottoms of their trunks.
    trees: Vec<IVec3>,
    /// The cells of the pile, in the order it grows.
    stack: Vec<IVec3>,
    /// What of it is in the world already, if any is.
    pub(crate) shown: Option<Shown>,
}

/// How many blocks of a lodge's pile are in the world, and how many of the trees that were felled for it are gone.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Shown {
    pub pile: usize,
    pub felled: usize,
}

/// How much farther they'd go for a tree they like best.
fn dislikes(species: Species) -> f32 {
    match species {
        Species::Birch | Species::YoungBirch => 0.0,
        Species::Larch | Species::YoungLarch => 8.0,
        Species::YoungSpruce | Species::BogSpruce => 18.0,
        Species::Spruce | Species::Pine | Species::YoungPine => 30.0,
        Species::Dead => f32::INFINITY,
    }
}

/// The same, for what it's made of.
fn dislikes_log(log: Block) -> f32 {
    match log {
        Block::BirchLog | Block::ThinBirchLog => dislikes(Species::Birch),
        Block::LarchLog | Block::ThinLarchLog => dislikes(Species::Larch),
        Block::ThinSpruceLog => dislikes(Species::YoungSpruce),
        Block::DeadLog => dislikes(Species::Dead),
        _ => dislikes(Species::Spruce),
    }
}

/// Whether something is close enough to water for beavers to go there.
fn is_by_water(land: &Land, p: IVec3) -> bool {
    let wet = |dx: i32, dz: i32| land.is_wet(p.x + dx, p.z + dz);
    (1..=3).any(|i| {
        let d = FROM_WATER * i / 3;
        [(d, 0), (-d, 0), (0, d), (0, -d), (d, d), (-d, -d), (d, -d), (-d, d)].iter().any(|d| wet(d.0, d.1))
    })
}

/// From where on they don't really like a tree.
const DISLIKED: f32 = 10.0;

/// The trees in some tree cells, and whether they're close enough to water, once that's known.
type Known = HashMap<(i32, i32), (Option<Tree>, Option<bool>)>;

/// The trees around a lodge that beavers would fell, best first, or only those they like.
fn trees_around(land: &Land, middle: IVec3, only_liked: bool) -> Vec<IVec3> {
    trees_around_by(land, middle, only_liked, &mut HashMap::default())
}

/// The same, with what's known already of whether trees are by the water.
fn trees_around_by(land: &Land, middle: IVec3, only_liked: bool, known: &mut Known) -> Vec<IVec3> {
    let cells = |v: i32| (v - FELLS).div_euclid(TREE_CELL)..=(v + FELLS).div_euclid(TREE_CELL);
    let mut trees = Vec::new();
    for (x, z) in cells(middle.x).flat_map(|x| cells(middle.z).map(move |z| (x, z))) {
        let (tree, by_water) = known.entry((x, z)).or_insert_with(|| (land.tree(x, z), None));
        let Some(tree) = *tree else { continue };
        let p = tree.foot();
        let far = (p - middle).with_y(0).as_vec3().length();
        let (dislikes, up) = (dislikes(tree.species), p.y - middle.y);
        if far > FELLS as f32 || far + dislikes > BOTHERS || up > 8 || (only_liked && dislikes >= DISLIKED) {
            continue;
        }
        if *by_water.get_or_insert_with(|| is_by_water(land, p)) {
            trees.push((far + dislikes, p));
        }
    }
    trees.sort_by(|a, b| a.0.total_cmp(&b.0));
    trees.into_iter().map(|t| t.1).collect()
}

/// Whether there's still a tree in a column.
fn stands(land: &Land, p: IVec3) -> bool {
    let tree = land.tree(p.x.div_euclid(TREE_CELL), p.z.div_euclid(TREE_CELL));
    tree.is_some_and(|t| t.is_at(p.x, p.z))
}

impl Lodge {
    pub(crate) fn new(middle: IVec3, out: IVec3) -> Self {
        Self {
            middle,
            out,
            pile: 0.0,
            felled: Vec::new(),
            dry: false,
            residents: 0,
            trees: Vec::new(),
            stack: Vec::new(),
            shown: None,
        }
    }

    /// Find out what's around it.
    pub(crate) fn look_around(&mut self, land: &Land) {
        let (middle, out) = (self.middle, self.out);
        let side = IVec3::new(-out.z, 0, out.x);
        let mut stack = Vec::new();
        for y in 1..=3 {
            for (far, aside) in [(6, 2), (7, 2), (6, 3), (7, 3), (5, 3), (8, 2)] {
                let p = middle + out * far + side * aside;
                let p = p.with_y(land.bare_ground(p.x, p.z) + y);
                // Under the ice.
                if p.y <= middle.y - 3 {
                    stack.push(p);
                }
            }
        }
        stack.truncate(BIGGEST_PILE);
        self.stack = stack;
        self.look_at_water(land);
        self.trees = trees_around(land, middle, false);
    }

    /// Find out whether there's still water to come and go by.
    fn look_at_water(&mut self, land: &Land) {
        let way_in = self.surface();
        let level = land.level(way_in.x, way_in.z);
        self.dry = !fish::is_deep(land, way_in.x, way_in.z) || level < self.middle.y - 2;
    }

    /// The middle of one in a column, and which way out of it is, if the water is right for it.
    fn fits(land: &Land, x: i32, z: i32) -> Option<(IVec3, IVec3)> {
        let level = land.level(x, z);
        let middle = IVec3::new(x, level + 1, z);
        // Where a river steps down or up isn't good.
        let uneven = |p: IVec3| land.is_wet(p.x, p.z) && land.level(p.x, p.z) != level;
        let depth = |p: IVec3| if uneven(p) { -1 } else { level - land.ground(p.x, p.z) };
        if !(2..=4).contains(&depth(middle)) {
            return None;
        }
        // Not in the pools of bogs.
        if land.top(x, z).1.darkens_water() {
            return None;
        }
        let around = (-2..=2).flat_map(|x| (-2..=2).map(move |z| IVec3::new(x, 0, z)));
        if !around.into_iter().all(|d| depth(middle + d) >= 0) {
            return None;
        }
        let ways = FLAT_SIDES;
        let out = ways.into_iter().find(|&out| {
            let side = IVec3::new(-out.z, 0, out.x);
            let open = (1..=8).all(|i| depth(middle + out * i) >= if i < 5 { 2 } else { 3 });
            let wide = || (5..=7).all(|i| depth(middle + out * i + side) >= 3);
            let by_land = || (4..=10).any(|i| depth(middle - out * i) <= 0);
            open && wide() && by_land()
        });
        Some((middle, out?))
    }

    /// One there, if it's a good place.
    fn at(land: &Land, (middle, out): (IVec3, IVec3), known: &mut Known) -> Option<Self> {
        let enough = trees_around_by(land, middle, true, known).len() >= ENOUGH_TREES;
        let mut lodge = enough.then(|| Self::new(middle, out))?;
        lodge.look_around(land);
        (lodge.stack.len() >= 5).then_some(lodge)
    }

    pub(crate) fn xz(&self) -> Flat {
        Flat::from(self.middle.as_vec3().xz() + 0.5)
    }

    /// Whether beavers here could live in it.
    pub(crate) fn is_home(&self, pos: Flat) -> bool {
        self.xz().distance(pos) < HOME
    }

    /// The next tree they'd fell.
    fn next_tree(&self, spared: impl Fn(IVec3) -> bool) -> Option<IVec3> {
        self.trees.iter().copied().find(|p| !self.felled.contains(&IVec2::new(p.x, p.z)) && !spared(*p))
    }

    /// Whether they need more branches before winter.
    pub(crate) fn lacks_branches(&self, time: f64) -> bool {
        let day = time.rem_euclid(YEAR);
        (AUTUMN - DAY..WINTER).contains(&day)
            && self.residents > 0
            && self.pile < (self.residents as f32 * STORES).min(self.stack.len() as f32)
    }

    /// The blocks that it's made of.
    fn blocks(&self, land: &Land) -> Vec<(IVec3, Block)> {
        let mut blocks = Vec::new();
        for (dx, dz) in (-4..=4).flat_map(|x| (-4..=4).map(move |z| (x, z))) {
            let squared = dx * dx + dz * dz;
            if squared > 17 {
                continue;
            }
            let (x, z) = (self.middle.x + dx, self.middle.z + dz);
            // Ragged where that doesn't open the room.
            let ragged = place_hash01(land.seed() ^ 0x10D6E, x, z) - if squared > 8 { 0.5 } else { 0.0 };
            let top = self.middle.y - 1 + (3.7 - 0.28 * squared as f32 + 0.9 * ragged).floor() as i32;
            for y in land.bare_ground(x, z) + 1..=top {
                let p = IVec3::new(x, y, z);
                let d = p - self.middle;
                let room = d.x.abs() <= 1 && d.z.abs() <= 1 && (0..=1).contains(&d.y);
                if room {
                    blocks.push((p, Block::Air));
                } else if !self.tunnel().contains(&p) {
                    blocks.push((p, Block::Lodge));
                }
            }
        }
        blocks
    }

    /// The water in the floor of the room, and from there out.
    fn tunnel(&self) -> [IVec3; 5] {
        std::array::from_fn(|i| match i {
            0 => self.middle + self.out - IVec3::Y,
            _ => self.middle + self.out * i as i32 - IVec3::Y * 2,
        })
    }

    /// How many blocks of the pile there are.
    fn stacked(&self) -> usize {
        (self.pile.ceil().max(0.0) as usize).min(self.stack.len())
    }

    /// The way from where a beaver sleeps to the pile, or else up to the surface.
    fn way(&self, habit: f32, to_pile: bool) -> [Point; 5] {
        let (out, side) = (self.out.as_vec3(), Vec3::new(-self.out.z as f32, 0.0, self.out.x as f32));
        let middle = self.middle.as_vec3() + Vec3::new(0.5, GAP, 0.5);
        let outside = middle + out * OUTSIDE as f32;
        let end = if to_pile {
            outside - Vec3::Y * 2.9 + side * 0.9 + out * (habit - 0.5) * 1.6
        } else {
            outside + Vec3::Y * -0.46
        };
        [
            Point::from(middle - out * 0.65 + side * (habit - 0.5) * 2.0),
            Point::from(middle + out),
            Point::from(middle + out - Vec3::Y * 1.9),
            Point::from(outside - Vec3::Y * 1.9),
            end.into(),
        ]
    }

    /// Where they come up, at the top of the water.
    fn surface(&self) -> IVec3 {
        self.middle + self.out * OUTSIDE - IVec3::Y
    }

    /// Where ice would close their way in and out: in the floor of the room, and where they come up.
    fn holes(&self) -> [IVec3; 2] {
        [self.tunnel()[0], self.surface()]
    }
}

fn length(way: &[Point]) -> f32 {
    way.windows(2).map(|w| w[0].distance(w[1])).sum()
}

fn along(way: &[Point], mut far: f32) -> Point {
    for w in way.windows(2) {
        let long = w[0].distance(w[1]);
        if far <= long {
            return w[0].lerp(w[1], (far / long).max(0.0));
        }
        far -= long;
    }
    way[way.len() - 1]
}

/// Where a beaver is that's in its lodge, or on the way in or out.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(crate) struct Den {
    /// The lodge's `middle`.
    lodge: IVec3,
    /// How far along `Lodge::way` it is.
    far: f32,
    /// Whether that's the one to the pile.
    to_pile: bool,
    /// Seconds until it goes to the pile, or back.
    wait: f32,
}

/// Where beavers look for a place for a lodge, from where they are, the closest first.
static PLACES: LazyLock<Vec<IVec2>> = LazyLock::new(|| {
    let range = || (-LOOKS / 2..=LOOKS / 2).map(|i| i * 2);
    let mut places: Vec<_> = range().flat_map(|x| range().map(move |z| IVec2::new(x, z))).collect();
    places.retain(|d| d.length_squared() <= LOOKS * LOOKS);
    places.sort_by_key(|d| d.length_squared());
    places
});

/// A beaver without a lodge that looks for a place for one.
pub(crate) struct Search {
    pub pos: Flat,
    /// Whether it'll be as if it had long lived there.
    pub old: bool,
    /// How many of `PLACES` it looked at.
    looked_at: usize,
    /// The trees there, as it takes long to look at those again and again.
    known: Known,
}

impl Search {
    pub fn new(pos: Flat, old: bool) -> Self {
        Self { pos, old, looked_at: 0, known: Known::default() }
    }
}

/// Beavers' colonies, as far as they can be known without the world.
#[derive(Default)]
pub struct Lodges {
    pub all: Vec<Lodge>,
    /// Beavers that look for a place for one. The first in line goes on until it's done.
    pub(crate) searches: VecDeque<Search>,
    /// What's yet to be put into the world: the lodges that are new or changed.
    pub(crate) dirty: PlaceSet<IVec3>,
    /// Those that need more branches, and are yet to see to it.
    lacking: VecDeque<IVec3>,
}

impl Lodges {
    /// The columns of all the trees that they felled.
    fn felled(&self) -> PlaceSet<IVec2> {
        self.all.iter().flat_map(|l| l.felled.iter().copied()).collect()
    }

    /// Find out what's around all of them. They may be far apart, on land that's yet to be read, so several are looked at at
    /// once.
    pub(crate) fn look_around(&mut self, land: &Land) {
        let look = |i: usize| {
            let mut lodge = Lodge::new(self.all[i].middle, self.all[i].out);
            lodge.look_around(land);
            lodge
        };
        let looked = share(self.all.len(), &AtomicBool::new(false), look).expect("nobody cancels it");
        for (lodge, Lodge { dry, trees, stack, .. }) in self.all.iter_mut().zip(looked) {
            (lodge.dry, lodge.trees, lodge.stack) = (dry, trees, stack);
        }
    }

    /// The lodge where a beaver here lives.
    pub(crate) fn home(&self, pos: Flat) -> Option<usize> {
        let near = (0..self.all.len()).filter(|&i| !self.all[i].dry && self.all[i].is_home(pos));
        near.min_by(|&a, &b| self.all[a].xz().distance(pos).total_cmp(&self.all[b].xz().distance(pos)))
    }

    /// Land has changed in a chunk: there may be no water for one anymore, or again.
    pub(crate) fn notice_edit(&mut self, land: &Land, pos: ChunkPos) {
        let middle = IVec2::new(pos.x, pos.z) * SIZE + SIZE / 2;
        for lodge in self.all.iter_mut().filter(|l| l.xz().distance(middle.as_vec2()) < 2.0 * SIZE as f32) {
            lodge.look_at_water(land);
        }
    }

    /// Let the next beaver that searches look for a bit. If it finds a place, it builds a lodge, unless a player would see
    /// that turn up.
    pub(crate) fn search(&mut self, land: &Land, time: f64, players: &Crowd) {
        let Some(mut search) = self.searches.pop_front() else { return };
        if self.home(search.pos).is_some() {
            return;
        }
        let from = search.pos.floor().as_ivec2();
        for &d in PLACES.iter().skip(search.looked_at).take(LOOKS_AT) {
            search.looked_at += 1;
            let p = from + d;
            let far = self.all.iter().all(|l| l.dry || l.xz().distance(p.as_vec2()) > APART);
            let Some(fits) = far.then(|| Lodge::fits(land, p.x, p.y)).flatten() else { continue };
            if let Some(lodge) = Lodge::at(land, fits, &mut search.known) {
                if players.distance(lodge.xz()) >= SEEN {
                    self.build(land, time, lodge, search.old);
                }
                return;
            }
            // Looking at trees is the slowest.
            break;
        }
        if search.looked_at < PLACES.len() {
            self.searches.push_front(search);
        }
    }

    /// The same at once, for many, in a world that nobody has seen yet.
    pub(crate) fn search_all(&mut self, land: &Land, time: f64, searches: Vec<Search>) {
        self.searches.extend(searches);
        while !self.searches.is_empty() {
            self.search(land, time, &Crowd::default());
        }
    }

    /// Beavers build a lodge. `old` is whether it's as if they'd long lived there.
    fn build(&mut self, land: &Land, time: f64, mut lodge: Lodge, old: bool) {
        let mut count = 2;
        if old {
            count = 3 + (place_hash01(land.seed() ^ 0xBEA, lodge.middle.x, lodge.middle.z) * 6.0) as usize;
            // Some are left.
            count = count.min(lodge.trees.len() / 2);
        }
        for _ in 0..count {
            let Some(tree) = lodge.next_tree(|p| !stands(land, p)) else { break };
            lodge.felled.push(IVec2::new(tree.x, tree.z));
        }
        let day = time.rem_euclid(YEAR);
        // No more than fits there.
        let full = (4.0 * STORES).min(lodge.stack.len() as f32);
        lodge.pile = match season(time) {
            Season::Autumn => full * ((day - AUTUMN) / (WINTER - AUTUMN)) as f32,
            Season::Winter => full * ((SPRING - day) / (SPRING - WINTER)) as f32,
            _ => 0.0,
        };
        self.dirty.insert(lodge.middle);
        self.all.push(lodge);
    }

    /// Find out who needs more branches, to `stock` them.
    pub(crate) fn lack(&mut self, time: f64) {
        let lacking = self.all.iter().filter(|lodge| lodge.lacks_branches(time)).map(|lodge| lodge.middle);
        self.lacking = lacking.collect();
    }

    /// The next that needs them fells a tree, if nobody sees it. Where there are none left, they gather twigs. Returns false
    /// if there's no next, or if it has to wait for chunks: `bring` returns whether one is there, and has it read if not.
    fn stock_next(
        &mut self,
        land: &Land,
        unseen: impl Fn(Flat) -> bool,
        mut random: impl FnMut() -> f32,
        mut bring: impl FnMut(ChunkPos) -> bool,
    ) -> bool {
        let Some(middle) = self.lacking.front().copied() else { return false };
        let Some(lodge) = self.all.iter_mut().find(|lodge| lodge.middle == middle) else {
            self.lacking.pop_front();
            return true;
        };
        let mut next = None;
        for tree in lodge.trees.iter().filter(|p| !lodge.felled.contains(&p.xz())) {
            if !bring(ChunkPos::of_block(tree.x, tree.z)) {
                return false;
            }
            if stands(land, *tree) {
                next = Some(*tree);
                break;
            }
        }
        self.lacking.pop_front();
        match next {
            None => lodge.pile += TWIGS,
            Some(_) if !unseen(lodge.xz()) || random() > 0.1 => return true,
            Some(tree) => lodge.brought(tree),
        }
        self.dirty.insert(middle);
        true
    }

    /// Branches left over from winter rot.
    pub(crate) fn rot(&mut self, time: f64) {
        let day = time.rem_euclid(YEAR);
        if !(DAY..=SPRING + DAY).contains(&day) {
            for lodge in self.all.iter_mut().filter(|l| l.pile > 0.0) {
                lodge.pile = 0.0;
                self.dirty.insert(lodge.middle);
            }
        }
    }

    /// A beaver brought a log to a lodge's pile.
    pub(crate) fn store_log(&mut self, i: usize) {
        self.all[i].pile += LOG_GIVES;
        self.dirty.insert(self.all[i].middle);
    }

    pub(crate) fn eat(&mut self, i: usize, wanted: f32) -> f32 {
        let lodge = &mut self.all[i];
        let before = lodge.stacked();
        let eaten = wanted.min(lodge.pile * BRANCHES_FEED);
        lodge.pile -= eaten / BRANCHES_FEED;
        if lodge.stacked() != before {
            self.dirty.insert(lodge.middle);
        }
        eaten
    }
}

impl Lodge {
    /// The chunks that may have to change for what isn't shown of it yet, and those beside them, whose trees matter.
    fn outdated_chunks(&self) -> HashSet<ChunkPos> {
        let shown = self.shown.map_or(0, |shown| shown.felled);
        let trees = self.felled.iter().skip(shown).map(|tree| (*tree, 3 * TREE_CELL));
        let pile = self.stack.iter().map(|p| (p.xz(), 0));
        let around = |(at, far): (IVec2, i32)| {
            let from = move |v: i32| (v - far).div_euclid(SIZE)..=(v + far).div_euclid(SIZE);
            from(at.x).flat_map(move |x| from(at.y).map(move |z| ChunkPos::new(x, z)))
        };
        std::iter::once((self.middle.xz(), 4)).chain(pile).chain(trees).flat_map(around).collect()
    }

    /// A tree was felled for the pile.
    fn brought(&mut self, tree: IVec3) {
        self.felled.push(IVec2::new(tree.x, tree.z));
        self.pile += TREE_GIVES;
    }
}

/// Whether beavers' work can be where this is.
fn gives_way(here: Block, work: Block) -> bool {
    let tree = here.is_leaves() || here.is_log();
    match work {
        Block::Air => tree || here.is_plant(),
        Block::Stump => here.is_log(),
        Block::Water => here == Block::Branches,
        _ => !here.is_solid() || here.is_leaves() || here.is_ice() || here.is_snow(),
    }
}

/// What's different where beavers felled a tree. `others` are the blocks of those around it, which stay.
fn without_tree(seed: u32, tree: &Tree, others: &PlaceSet<IVec3>) -> Vec<(IVec3, Block)> {
    let cells = blocks_of(seed, tree).into_iter().filter(|(p, b)| b.is_log() || !others.contains(p));
    cells.map(|(p, _)| (p, if same(p, tree.foot()) { Block::Stump } else { Block::Air })).collect()
}

/// Do a beaver's work on a block of a chunk, if it can be there.
fn rework_in(chunk: &mut Chunk, p: IVec3, work: Block) {
    let (x, z) = in_chunk(p.x, p.z);
    if gives_way(chunk.get(x, p.y, z), work) {
        chunk.set(x, p.y, z, work);
        chunk.drop_reeds_top(x, p.y, z);
    }
}

impl World {
    /// Put what beavers did into a chunk that was just generated. Returns whether there was any.
    pub(crate) fn add_unmade(&mut self, pos: ChunkPos, chunk: &mut Chunk) -> bool {
        let Some(work) = self.unmade.remove(&pos) else { return false };
        work.into_iter().for_each(|(p, block)| rework_in(chunk, p, block));
        true
    }

    /// Beavers change a block, whether it's loaded or not. Where there's no chunk yet, that's done once there is.
    fn rework(&mut self, p: IVec3, block: Block) {
        let pos = ChunkPos::of_block(p.x, p.z);
        if !self.fetch(pos) {
            self.unmade.entry(pos).or_default().insert(p, block);
            return;
        }
        let Some(here) = self.known_block(p).filter(|&b| gives_way(b, block)) else { return };
        self.break_up(p, here);
        let (x, z) = in_chunk(p.x, p.z);
        let Some(chunk) = self.chunk_mut(pos) else { return };
        rework_in(chunk, p, block);
        let mut above = p + IVec3::Y;
        while block != Block::Lodge && here != Block::Branches && chunk.get(x, above.y, z).is_snow() {
            chunk.set(x, above.y, z, Block::Air);
            above.y += 1;
        }
        self.unsurveyed.insert(pos);
        self.chunks.note_change(pos, here, block);
        self.tread(p, here, block);
        if self.chunks.is_loaded(&pos) {
            self.log_change(p, here.lit_differently(block));
            self.touch_water(p, Some(here), block);
        }
    }

    /// Whether the chunks that are to change for a lodge are in memory, or not there yet. If not, they're on their way.
    fn has_lodge(&mut self, lodge: &Lodge) -> bool {
        let chunks = lodge.outdated_chunks();
        chunks.into_iter().fold(true, |all, pos| self.chunks.bring(pos) && all)
    }

    /// The logs near a lodge that a beaver would gnaw through, in a tree or in a house: the lowest of those on top of
    /// each other, where it can get to it, but for those `taken` by other beavers.
    fn logs_to_gnaw(&self, middle: IVec3, taken: &[IVec3]) -> Vec<IVec3> {
        let at = |p: IVec3| self.at(p).unwrap_or(Block::Stone);
        let range = || -FELLS..=FELLS;
        let mut logs = Vec::new();
        for (dx, dz) in range().flat_map(|x| range().map(move |z| (x, z))) {
            let far = IVec2::new(dx, dz).as_vec2().length();
            if far > FELLS as f32 {
                continue;
            }
            let column = middle + IVec3::new(dx, 0, dz);
            for p in (-2..=8).map(|y| column + IVec3::Y * y) {
                let block = at(p);
                if !block.is_log() || block.axis() != IVec3::Y {
                    continue;
                }
                let cost = far + dislikes_log(block);
                let stands = at(p - IVec3::Y).is_solid() && !at(p - IVec3::Y).is_log();
                let reached = |side: &IVec3| {
                    let beside = p + *side;
                    !at(beside).is_solid() && at(beside - IVec3::Y).is_solid()
                };
                if cost <= BOTHERS
                    && stands
                    && !taken.contains(&p)
                    && FLAT_SIDES.iter().any(reached)
                    && is_by_water(&self.land, p)
                {
                    logs.push(p);
                }
            }
        }
        logs
    }

    /// Put a lodge, its pile and its stumps into the world, or what changed about them. `felled` are all trees that beavers
    /// felled. If it's from a save, the chunks that were in that have it already: then it only goes into the rest.
    fn show_lodge(&mut self, lodge: &mut Lodge, felled: &PlaceSet<IVec2>, only: impl Fn(&Self, ChunkPos) -> bool) {
        let land = self.land.clone();
        let now = Shown { pile: lodge.stacked(), felled: lodge.felled.len() };
        let before = lodge.shown.replace(now);
        let mut work = if before.is_none() { lodge.blocks(&land) } else { Vec::new() };
        let before = before.unwrap_or(Shown { pile: 0, felled: 0 });
        let pile = lodge.stack.iter().enumerate().take(now.pile.max(before.pile));
        work.extend(pile.map(|(i, &p)| (p, if i < now.pile { Block::Branches } else { Block::Water })));
        for column in lodge.felled.iter().skip(before.felled) {
            let pos = ChunkPos::of_block(column.x, column.y);
            if !only(self, pos) {
                continue;
            }
            let exists = self.fetch(pos);
            // One that a player saw them fell is gone already.
            let tree = if exists { self.tree_in(column.x, column.y) } else { land.tree_in(column.x, column.y) };
            let Some(tree) = tree else { continue };
            let is_other = |t: &Tree| !same((t.x, t.z), (tree.x, tree.z)) && !felled.contains(&IVec2::new(t.x, t.z));
            let others = land.trees_near(tree.x, tree.z, 2).filter(is_other);
            let others = others.flat_map(|t| blocks_of(land.tree_seed(), &t).into_keys()).collect();
            work.extend(without_tree(land.tree_seed(), &tree, &others));
            self.forget_tree(tree.x, tree.z);
        }
        for (p, block) in work {
            if only(self, ChunkPos::of_block(p.x, p.z)) {
                self.rework(p, block);
            }
        }
    }
}

impl Sim {
    /// A beaver breaks the ice in a cell, if there is any. Returns whether there's none left: what carries something takes
    /// it a while.
    fn break_through(&mut self, animal: &mut Animal, p: IVec3) -> bool {
        match self.world.at(p) {
            Some(Block::ThinIce) => {
                self.block_noise(Sound::Break, Block::ThinIce, p);
                self.world.break_ice(p);
                true
            }
            Some(block) if block.is_ice() => self.dig_and(animal, p, |sim, p| sim.world.break_ice(p)) == Dug::Through,
            _ => true,
        }
    }

    /// Beavers keep their ways in and out open.
    fn keep_open(&mut self) {
        let lodges = &self.animals.ecology.lodges;
        let beavers = self.animals.living().filter(|a| a.kind.has_lodge());
        let lived_in: HashSet<_> = beavers.filter_map(|a| lodges.home(a.pos.xz())).collect();
        let holes: Vec<_> = lived_in.into_iter().flat_map(|i| lodges.all[i].holes()).collect();
        for p in holes {
            if self.world.at(p).is_some_and(Block::is_frozen) {
                self.world.open_ice(p);
            }
        }
    }

    /// Put what beavers did into the world.
    pub(crate) fn show_lodges(&mut self) {
        let lodges = &mut self.animals.ecology.lodges;
        if lodges.dirty.is_empty() {
            return;
        }
        let felled = lodges.felled();
        // Where nobody is, there may be a lot of them, whose chunks are yet to be read: one after the other.
        let mut is_busy = false;
        for lodge in &mut lodges.all {
            let at = lodge.middle;
            if !lodges.dirty.contains(&at) {
                continue;
            }
            let is_loaded = self.world.chunks.is_loaded(&ChunkPos::of_block(at.x, at.z));
            if !is_loaded && self.world.land.shelf().is_some() {
                if is_busy {
                    continue;
                }
                is_busy = true;
                if !self.world.has_lodge(lodge) {
                    continue;
                }
            }
            self.world.show_lodge(lodge, &felled, |_, _| true);
            lodges.dirty.remove(&at);
        }
    }

    /// Once a world is loaded: what goes in chunks that there aren't yet.
    pub(crate) fn show_lodges_loaded(&mut self) {
        let lodges = &mut self.animals.ecology.lodges;
        let felled = lodges.felled();
        for lodge in &mut lodges.all {
            let shown = lodge.shown.take();
            self.world.show_lodge(lodge, &felled, |world, pos| !world.exists(pos));
            if lodges.dirty.contains(&lodge.middle) {
                // The other chunks are as they were.
                lodge.shown = shown;
            }
        }
    }

    /// The branches that the player took are gone.
    fn check_pile(&mut self, i: usize) {
        let lodge = &mut self.animals.ecology.lodges.all[i];
        let missing = |p: &&IVec3| self.world.at(**p).is_some_and(|b| b != Block::Branches);
        // What was only just brought isn't there yet.
        let there = lodge.stacked().min(lodge.shown.map_or(0, |shown| shown.pile));
        let taken = lodge.stack.iter().take(there).filter(missing).count();
        if taken > 0 {
            lodge.pile = (lodge.pile - taken as f32).max(0.0);
            let middle = lodge.middle;
            self.animals.ecology.lodges.dirty.insert(middle);
        }
    }

    /// Notice what players took from piles, and show what changed.
    pub(crate) fn tick_lodges(&mut self) {
        let players = self.whereabouts();
        for i in 0..self.animals.ecology.lodges.all.len() {
            if players.distance(self.animals.ecology.lodges.all[i].xz()) < 24.0 {
                self.check_pile(i);
            }
        }
        let (world, ecology) = (&mut self.world, &mut self.animals.ecology);
        let (land, random) = (world.land.clone(), &mut ecology.random);
        let mut stock = || {
            let unseen = |at| players.distance(at) > UNSEEN;
            ecology.lodges.stock_next(&land, unseen, || random.next(), |pos| world.chunks.bring(pos))
        };
        // Where chunks may have to be read, one at a time.
        while stock() && land.shelf().is_none() {}
        self.show_lodges();
        self.keep_open();
    }

    /// Whether nothing is in the way into a lodge, but for ice, which they break.
    fn is_open(&self, lodge: &Lodge) -> bool {
        let clear = |p: IVec3| self.world.at(p).is_some_and(|b| !b.is_solid() || b.is_ice());
        lodge.tunnel().into_iter().all(clear) && clear(lodge.middle) && clear(lodge.middle + lodge.out)
    }

    /// Where a beaver that's come near a player is, if it's in its lodge: which it is if it's asleep, and in winter.
    pub(crate) fn in_lodge(&self, animal: &Animal) -> Option<(Den, Point)> {
        let lodges = &self.animals.ecology.lodges;
        let lodge = &lodges.all[lodges.home(animal.pos.xz())?];
        let in_bed = self.season() == Season::Winter || animal.kind.sleeps(self.hour(), animal.habit);
        let den = Den { lodge: lodge.middle, far: 0.0, to_pile: false, wait: RESTS.1 * animal.habit };
        (in_bed && self.is_open(lodge)).then(|| (den, lodge.way(animal.habit, false)[0]))
    }

    /// What a beaver does that's in its lodge. Returns whether it is.
    fn tick_den(&mut self, animal: &mut Animal) -> bool {
        let lodges = &self.animals.ecology.lodges.all;
        // It may have been loaded there.
        if animal.den.is_none()
            && let Some(lodge) = lodges.iter().find(|l| !l.dry && animal.pos.distance(l.middle.as_vec3()) < 8.0)
        {
            let way = lodge.way(animal.habit, false);
            let inside = length(&way[..4]) as i32 * 4;
            let distance = |far: f32| along(&way, far).distance(animal.pos);
            let nearest = (0..=inside).map(|i| i as f32 / 4.0).min_by(|a, b| distance(*a).total_cmp(&distance(*b)));
            let from = animal.pos - lodge.middle.as_vec3().into() - Vec3::new(0.5, 0.0, 0.5);
            let in_room = from.with_y(0.0).abs().max_element() < 1.6 && (-0.8..2.0).contains(&from.y);
            let far = nearest.filter(|&far| in_room || (far > 2.0 && distance(far) < 0.7));
            animal.den = far.map(|far| Den { lodge: lodge.middle, far, to_pile: false, wait: RESTS.0 });
        }
        let Some(mut den) = animal.den else { return false };
        let home = lodges.iter().position(|l| l.middle == den.lodge && !l.dry && self.is_open(l));
        let Some(home) = home else {
            animal.den = None;
            return false;
        };
        let lodge = &lodges[home];
        let winter = self.season() == Season::Winter;
        let tired = animal.kind.sleeps(self.hour(), animal.habit);
        let scared = animal.fear > 0.0;
        let (way, to_surface) = (lodge.way(animal.habit, den.to_pile), lodge.way(animal.habit, false));
        let out = lodge.out;
        let shared = length(&way[..4]);
        let end = length(&way);
        den.wait -= TICK;
        // Whoever breaks in finds that they've left underwater.
        let brings = animal.carries.is_some();
        // It gets up to break ice, unless that's on its way back in.
        let [inner, outer] = lodge.holes().map(|p| self.world.at(p).is_some_and(Block::is_ice));
        let is_inside = den.far < length(&way[..3]) - 0.5;
        let iced = outer || (inner && is_inside);
        let wants_pile = scared || brings || iced || (winter && !tired && den.wait <= 0.0);
        let leaves = !winter && !tired && !scared && !brings && animal.fear < -3.0;
        // Where the two ways part, it can take the other.
        if den.far <= shared && (wants_pile || leaves) {
            den.to_pile = wants_pile;
        }
        let target = match () {
            _ if den.to_pile && wants_pile => end,
            _ if leaves && !den.to_pile => end,
            _ => 0.0,
        };
        if den.to_pile && den.far >= end - 0.05 && den.wait < -EATS - end / SWIMS && !scared {
            // It's been long enough. It goes back.
            den.wait = RESTS.0 + (RESTS.1 - RESTS.0) * hash01(self.ticks, animal.pos.x.raw() as i32, 0);
        }
        let way = if den.to_pile { way } else { to_surface };
        let speed = if scared { DARTS } else { SWIMS } * TICK;
        let far = den.far + (target - den.far).clamp(-speed, speed);
        // It breaks the ice that it gets to, and what's right over it as it comes by.
        let cell = along(&way, far).floor().as_ivec3();
        if self.break_through(animal, cell) && (scared || self.break_through(animal, cell + IVec3::Y)) {
            den.far = far;
        }
        let pos = along(&way, den.far);
        let moved = pos - animal.pos;
        animal.previous_pos = animal.pos;
        (animal.pos, animal.velocity) = (pos, Vec3::ZERO);
        animal.since_hit += TICK;
        animal.walked += moved.length();
        if moved.with_y(0.0).length() > 0.2 * TICK {
            animal.turn_to(moved);
        }
        animal.asleep = tired && !scared && den.far <= 0.0;
        animal.den = Some(den);
        if !den.to_pile && leaves && den.far >= end - 0.01 {
            animal.heading = heading::yaw(out.as_vec3());
            animal.den = None;
        }
        if den.to_pile && den.far >= end - 0.05 {
            self.store_log(animal, home);
        }
        true
    }

    pub(crate) fn tick_beaver(&mut self, animal: &mut Animal, threats: &[Creature], felling: &[IVec3]) {
        let hidden = animal.den.is_some();
        if let Some(threat) = animal.hears_any(threats) {
            animal.flees_from = threat.pos;
            animal.fear = animal.fear.max(3.0);
        }
        if hidden {
            animal.fear -= TICK;
        }
        if self.tick_den(animal) {
            animal.felling = None;
            return;
        }
        let home = self.animals.ecology.lodges.home(animal.pos.xz());
        if let Some(i) = home
            && let Some(wanted) = self.go_home(animal, i)
        {
            animal.asleep = false;
            animal.fear -= TICK;
            return animal.step(&self.world, wanted, animal.hops);
        }
        if home.is_none() {
            // There's no pile for it anymore.
            self.drop_log(animal);
        }
        if let Some(i) = home
            && let Some(wanted) = self.fell_for(animal, i, felling)
        {
            animal.asleep = false;
            return animal.step(&self.world, wanted, animal.hops);
        }
        self.tick_prey(animal, threats);
    }

    /// An animal lets go of the log or the cone that it carries, if it does.
    pub(crate) fn drop_log(&mut self, animal: &mut Animal) {
        if let Some(log) = animal.carries.take() {
            let item = if log.cones().is_some() { Item::Cone } else { Item::Block(log) };
            self.drop_item(item, Batch { rot: 0.0, count: 1 }, animal.middle());
        }
    }

    /// Or puts it on the pile, where it is.
    fn store_log(&mut self, animal: &mut Animal, i: usize) {
        if let Some(log) = animal.carries.take() {
            self.animals.ecology.lodges.store_log(i);
            self.block_noise(Sound::Place, log, animal.pos.floor().as_ivec3());
        }
    }

    /// Get to its lodge, if it should, or to the pile with a log: how it moves.
    fn go_home(&mut self, animal: &mut Animal, i: usize) -> Option<Vec3> {
        let lodge = &self.animals.ecology.lodges.all[i];
        let surface = lodge.surface();
        let to = toward(animal, surface);
        let swims = self.world.at((animal.pos + Vec3::Y * 0.3).floor().as_ivec3()).is_some_and(Block::is_water);
        let flees = animal.fear > 0.0 && swims && to.length() < FLEES_HOME;
        let tired = animal.kind.sleeps(self.hour(), animal.habit) && animal.fear <= 0.0;
        let winter = self.season() == Season::Winter && animal.fear <= 0.0;
        let brings = animal.carries.is_some() && animal.fear <= 0.0;
        let open = self.is_open(lodge);
        if !(brings || (open && (flees || tired || winter))) {
            return None;
        }
        if to.length() < 0.9 && (animal.pos.y - surface.y as f32).abs() < 2.5 {
            if !open {
                // It sinks from there.
                self.store_log(animal, i);
                return Some(Vec3::ZERO);
            }
            let far = length(&lodge.way(animal.habit, false));
            let den = Den { lodge: lodge.middle, far, to_pile: false, wait: RESTS.0 };
            if self.break_through(animal, surface) {
                animal.den = Some(den);
            }
            return Some(Vec3::ZERO);
        }
        let speed = match () {
            _ if flees => animal.speed(),
            _ if brings => CARRIES,
            _ => 2.0,
        };
        let goals = || paths::columns([surface], 2, 2);
        if self.finds_way(animal, Aim::Home, (Through::Nothing, true), goals) != Some(true) {
            return None;
        }
        Some(animal.walk(&self.world, speed))
    }

    /// Fell a tree for the pile, if it should, but for those `taken` by other beavers: how it moves.
    fn fell_for(&mut self, animal: &mut Animal, i: usize, taken: &[IVec3]) -> Option<Vec3> {
        animal.until_fell -= TICK;
        // The young don't.
        let fears = animal.is_young() || animal.fear > 0.0 || animal.kind.sleeps(self.hour(), animal.habit);
        let lodge = &self.animals.ecology.lodges.all[i];
        let middle = lodge.middle;
        // It brings what it has first.
        if fears || animal.carries.is_some() || !lodge.lacks_branches(self.time) {
            animal.felling = None;
            return None;
        }
        if animal.felling.is_none() {
            if let Some(wanted) = self.collect_log(animal, i) {
                return Some(wanted);
            }
            if animal.until_fell > 0.0 {
                return None;
            }
            animal.until_fell = UNTIL_NEXT * (0.5 + animal.habit);
            let logs = self.world.logs_to_gnaw(middle, taken);
            let goals = || logs.iter().flat_map(|p| paths::beside(*p)).collect();
            if self.finds_way(animal, Aim::Tree, (Through::Nothing, false), goals) != Some(true) {
                return None;
            }
            let end = animal.route.as_ref()?.goal()?;
            animal.felling = logs.iter().copied().find(|p| paths::beside(*p).contains(&end));
        }
        let tree = animal.felling?;
        let to = toward(animal, tree);
        if to.length() > GNAWS_FROM {
            if self.finds_way(animal, Aim::Tree, (Through::Nothing, true), || paths::beside(tree)) != Some(true) {
                animal.felling = None;
                return None;
            }
            return Some(animal.walk(&self.world, 1.5));
        }
        let Some(log) = self.world.at(tree).filter(|b| b.is_log()) else {
            animal.felling = None;
            return None;
        };
        animal.turn_to(to);
        // What was on it comes down.
        self.dig_and(animal, tree, |sim, p| sim.world.set(p, Block::Stump));
        if self.world.at(tree) == Some(Block::Stump) {
            animal.felling = None;
            // First comes what falls.
            animal.until_fell = UNTIL_NEXT;
            animal.food = (animal.food + 0.2).min(1.0);
            self.block_noise(Sound::Break, log, tree);
        }
        Some(Vec3::ZERO)
    }

    /// Get to a log that's lying near its lodge and pick it up, if there's one: how it moves.
    fn collect_log(&mut self, animal: &mut Animal, i: usize) -> Option<Vec3> {
        let middle = self.animals.ecology.lodges.all[i].xz();
        let is_log = |d: &Drop| matches!(d.item, Item::Block(b) if b.is_log());
        let wanted = |d: &Drop| is_log(d) && d.is_at_rest() && d.pos.xz().distance(middle) <= (FELLS + 8) as f32;
        let near = |d: &Drop| takes(animal.pos, d.pos, 0.0);
        if let Some(n) = self.drops.iter().position(|d| wanted(d) && near(d)) {
            // It takes a moment.
            if !self.ticks.is_multiple_of(PICKS_UP) {
                return Some(Vec3::ZERO);
            }
            self.drops[n].batch.count -= 1;
            let at = self.drops[n].cell();
            if let Item::Block(log) = self.drops[n].item {
                self.block_noise(Sound::Dig, log, at);
                animal.carries = Some(log);
            }
            if self.drops[n].batch.count == 0 {
                self.drops.remove(n);
            }
            return Some(Vec3::ZERO);
        }
        if !self.drops.iter().any(wanted) {
            return None;
        }
        let goals = || self.drops.iter().filter(|d| wanted(d)).flat_map(|d| takes_from(d.pos)).collect();
        if self.finds_way(animal, Aim::Store, (Through::Nothing, false), goals) != Some(true) {
            return None;
        }
        Some(animal.walk(&self.world, 1.5))
    }
}

/// Whether a beaver somewhere gets at a log that's lying there, with some room to spare.
fn takes(from: Point, log: Point, spare: f32) -> bool {
    let to = log - from;
    to.with_y(0.0).length() < TAKES_FROM - spare && to.y.abs() < TAKES_UP - spare
}

/// The cells to take a log from: where it's lying, or beside that, as it may be on a stump that's too high to jump on.
fn takes_from(log: Point) -> impl Iterator<Item = IVec3> {
    let cell = log.floor().as_ivec3();
    let beside = paths::beside(cell).into_iter().filter(move |p| takes(paths::center(*p), log, 0.2));
    std::iter::once(cell).chain(beside)
}

impl Kind {
    /// Whether it spends the winter in a lodge.
    pub(crate) fn has_lodge(self) -> bool {
        self == Kind::Beaver
    }
}

impl Animal {
    /// Whether it's on its way to the pile of its lodge with a log. Squirrels carry cones.
    pub(crate) fn brings_log(&self) -> bool {
        self.kind.has_lodge() && self.carries.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made;
    use glam::Vec2;

    #[test]
    fn it_takes_a_log_from_beside_two_stumps_but_not_from_farther() {
        // On top of the second one, near one side.
        let log = Point::from(Vec3::new(8.1, 52.501, 7.5));
        let from: Vec<_> = takes_from(log).collect();
        assert!(from.contains(&IVec3::new(8, 52, 7)) && from.contains(&IVec3::new(7, 51, 7)), "{from:?}");
        assert!(!from.contains(&IVec3::new(9, 51, 7)), "{from:?}");
        assert!(from.iter().skip(1).all(|p| takes(paths::center(*p), log, 0.0)));
    }

    #[test]
    fn only_logs_get_to_the_pile_of_a_lodge() {
        let carries = |kind, block| {
            let mut animal = Animal::at(kind, Vec3::ZERO);
            animal.carries = Some(block);
            animal.brings_log()
        };
        assert!(carries(Kind::Beaver, Block::BirchLog) && !carries(Kind::Squirrel, Block::Cones1));
    }

    /// How long it takes to go over lodges where nobody is, by season. `WORLD` is one that `cost_of_land` in
    /// `server/tests/cost.rs` made, with 2 far views. The lodges are in the one where nobody is:
    /// `WORLD=2.taiga cargo test --release -p taiga-sim --lib report_lodges -- --ignored --nocapture`.
    #[test]
    #[ignore = "it's a report"]
    fn report_lodges() {
        use std::time::{Duration, Instant};
        let folder = std::env::temp_dir().join(format!("taiga-lodges-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("world.taiga");
        std::fs::copy(std::env::var("WORLD").unwrap(), &path).unwrap();
        let (mut sim, mut saver) = crate::worlds::open(&path, 4).unwrap();
        let land = sim.world.land.clone();
        let far = sim.player.pos + Vec3::X * (2 * crate::FAR_VIEW + 200) as f32;
        let mut random = crate::animals::Random(1);
        let mut at = || far.xz() + Vec2::new(random.between(-1400.0, 1400.0), random.between(-1400.0, 1400.0));
        while sim.animals.ecology.lodges.all.len() < 30 {
            sim.animals.ecology.lodges.search_all(&land, 0.0, vec![Search::new(at(), true)]);
        }
        sim.show_lodges();
        saver.finish(&mut sim).unwrap();
        let mut time = |what: &str, day: f64, steps: usize| {
            let mut all = Vec::new();
            for i in 0..steps * 30 {
                let start = Instant::now();
                let lodges = &mut sim.animals.ecology.lodges;
                // As in a step of the ecology, with some ticks in between.
                if i % 30 == 0 {
                    lodges.all.iter_mut().for_each(|lodge| lodge.residents = 4);
                    lodges.lack(day);
                    lodges.rot(day);
                }
                sim.tick_lodges();
                sim.stream();
                all.push(start.elapsed().as_secs_f64() * 1000.0);
                std::thread::sleep(Duration::from_millis(2));
            }
            saver.finish(&mut sim).unwrap();
            all.sort_by(f64::total_cmp);
            let piles: f32 = sim.animals.ecology.lodges.all.iter().map(|lodge| lodge.pile).sum();
            println!("{what}: longest {:.2} ms, then {:.2}; {piles} in piles", all[all.len() - 1], all[all.len() - 2]);
        };
        time("summer, as the world starts", 3.0 * DAY, 2);
        time("summer", 3.0 * DAY, 2);
        time("autumn", AUTUMN + DAY, 20);
        time("winter", WINTER + DAY, 4);
        time("spring", SPRING + 2.0 * DAY, 4);
        drop((sim, saver));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn beavers_live_where_there_is_water_now() {
        let mut sim = made::sim(1, 2);
        let land = sim.world.land.clone();
        let lake = Vec2::new(made::LAKES as f32 / 2.0 + made::LAKE - 4.0, made::LAKES as f32 / 2.0);
        let mut lodges = Lodges::default();
        lodges.search_all(&land, 1.5 * DAY, vec![Search::new(lake.into(), false)]);
        let pos = lodges.all[0].xz();
        assert!(lodges.home(pos).is_some());

        let builds = |lodges: &mut Lodges| {
            let before = lodges.all.len();
            lodges.search_all(&land, 1.5 * DAY, vec![Search::new(pos, false)]);
            lodges.all.len() > before
        };
        let mut known = 0;
        land.edits(&mut known);
        let mut fill = |sim: &mut Sim, lodges: &mut Lodges, block: Block| {
            let middle = pos.floor().as_ivec2();
            for (x, z) in (-60..=60).flat_map(|x| (-60..=60).map(move |z| (middle.x + x, middle.y + z))) {
                if land.terrain.is_wet(x, z) {
                    sim.world.set(IVec3::new(x, land.terrain.level(x, z), z), block);
                }
            }
            sim.world.survey(usize::MAX);
            land.edits(&mut known).into_iter().for_each(|edit| lodges.notice_edit(&land, edit));
        };
        fill(&mut sim, &mut lodges, Block::Dirt);
        assert!(lodges.home(pos).is_none() && !builds(&mut lodges));
        fill(&mut sim, &mut lodges, Block::Water);
        assert!(lodges.home(pos).is_some());
        lodges.all.clear();
        assert!(builds(&mut lodges));
    }

    #[test]
    fn stores_last_a_beaver_through_a_winter() {
        let days = ((SPRING - WINTER) / DAY) as f32;
        let needs = Kind::Beaver.must_eat() * Kind::Beaver.burns(crate::cold::USUAL_WINTER) * days;
        let stores = STORES * BRANCHES_FEED;
        assert!((needs..needs * 1.1).contains(&stores), "{stores} for {needs}");
        assert!(4.0 * STORES < BIGGEST_PILE as f32);
    }

    #[test]
    fn a_pile_goes_by_the_ground_as_it_is_now() {
        let mut sim = made::sim(1, 2);
        let land = sim.world.land.clone();
        let lake = Vec2::new(made::LAKES as f32 / 2.0 + made::LAKE - 4.0, made::LAKES as f32 / 2.0);
        let mut lodges = Lodges::default();
        lodges.search_all(&land, 1.5 * DAY, vec![Search::new(lake.into(), false)]);
        let lodge = &mut lodges.all[0];
        let first = lodge.stack[0];
        let mut lowest_after = |y: i32, block: Block| {
            sim.world.make_chunk(ChunkPos::of_block(first.x, first.z));
            sim.world.set(first.with_y(y), block);
            sim.world.survey(usize::MAX);
            lodge.look_around(&land);
            let column = lodge.stack.iter().filter(|p| (p.x, p.z) == (first.x, first.z));
            column.map(|p| p.y).min()
        };
        let floor = first.y - 1;
        assert_eq!(lowest_after(floor, Block::Water), Some(floor));
        assert_eq!(lowest_after(floor, Block::Dirt), Some(first.y), "it was lower once");
        assert_eq!(lowest_after(first.y + 5, Block::Planks), Some(first.y), "a pier is over it");
    }

    #[test]
    fn trees_felled_before_there_was_a_chunk_are_known_to_be_gone_from_afar() {
        let mut world = made::world(1, 1);
        let land = world.land.clone();
        let mut trees = (100..200).flat_map(|x| (100..110).map(move |z| (x, z)));
        let tree = trees.find_map(|(x, z)| land.tree(x, z)).unwrap();
        let pos = ChunkPos::of_block(tree.x, tree.z);
        assert!(!world.exists(pos));
        for (p, block) in without_tree(land.tree_seed(), &tree, &PlaceSet::default()) {
            world.rework(p, block);
        }
        world.make_chunk(pos);
        world.survey(usize::MAX);
        assert!(land.edits(&mut 0).contains(&pos) && land.tree_in(tree.x, tree.z).is_none());
        assert_eq!(world.known_block(tree.foot()), Some(Block::Stump));
    }

    #[test]
    fn a_lodge_far_away_changes_once_its_land_is_read_even_if_the_world_is_loaded_in_between() {
        let folder = std::env::temp_dir().join(format!("taiga-far-lodge-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("world.taiga");
        let (mut sim, _) = in_winter();
        let land = sim.world.land.clone();
        let home = sim.player.pos.floor().as_ivec3();
        sim.player.pos = sim.world.prepare(home.x + 600, home.z);
        (0..3).for_each(|_| sim.stream());
        let mut saver = crate::worlds::Saver::new(path.clone(), None);
        saver.finish(&mut sim).unwrap();
        let lodge = &sim.animals.ecology.lodges.all[0];
        let (bottom, pos) = (lodge.stack[0], ChunkPos::of_block(lodge.stack[0].x, lodge.stack[0].z));
        assert!(!sim.world.chunks.has(&pos));

        // The branches are gone.
        sim.animals.ecology.lodges.all[0].pile = 0.0;
        sim.animals.ecology.lodges.dirty.insert(sim.animals.ecology.lodges.all[0].middle);
        let shown = |sim: &Sim| sim.world.known_block(bottom) != Some(Block::Branches);
        assert!(!shown(&sim));
        sim.show_lodges();
        assert!(!shown(&sim), "nothing waits for the file");
        saver.finish(&mut sim).unwrap();
        drop((sim, saver));
        let save = crate::Store::load(&path).unwrap();
        let mut sim = made::load(&save, 1).unwrap();
        assert!(!shown(&sim) && land.seed() == sim.world.seed());
        crate::worlds::Saver::new(folder.join("other.taiga"), None).finish(&mut sim).unwrap();
        for _ in 0..500 {
            sim.show_lodges();
            sim.stream();
            std::thread::sleep(std::time::Duration::from_millis(1));
            if sim.animals.ecology.lodges.dirty.is_empty() {
                break;
            }
        }
        assert!(shown(&sim));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn beavers_far_away_wait_for_their_trees_to_be_read_before_they_fell_one() {
        let land = made::land(1);
        let lake = Vec2::new(made::LAKES as f32 / 2.0 + made::LAKE - 4.0, made::LAKES as f32 / 2.0);
        let mut lodges = Lodges::default();
        lodges.search_all(&land, 0.0, vec![Search::new(lake.into(), false)]);
        lodges.all[0].residents = 4;
        let felled = lodges.all[0].felled.len();
        lodges.lack(AUTUMN + DAY);
        lodges.dirty.clear();
        let mut next = |is_there: bool| {
            let done = lodges.stock_next(&land, |_| true, || 0.0, |_| is_there);
            (done, lodges.all[0].felled.len() - felled, lodges.dirty.len())
        };
        assert_eq!(next(false), (false, 0, 0));
        assert_eq!(next(true), (true, 1, 1));
        assert_eq!(next(true), (false, 1, 1), "that was the last that needs any");
    }

    /// A lodge at a lake in deep winter, with the player by it, and its way in and out.
    fn in_winter() -> (Sim, [IVec3; 2]) {
        let mut sim = made::sim(1, 3);
        sim.time = 14.5 * DAY;
        sim.world.time = sim.time;
        let land = sim.world.land.clone();
        let lake = Vec2::new(made::LAKES as f32 / 2.0 + made::LAKE - 4.0, made::LAKES as f32 / 2.0);
        let mut lodges = Lodges::default();
        lodges.search_all(&land, sim.time, vec![Search::new(lake.into(), false)]);
        let (middle, holes) = (lodges.all[0].middle, lodges.all[0].holes());
        sim.animals.ecology.lodges = lodges;
        sim.show_lodges();
        sim.player.pos = sim.world.prepare(middle.x, middle.z);
        (sim, holes)
    }

    #[test]
    fn a_way_in_stays_open_only_where_beavers_live() {
        let (mut sim, holes) = in_winter();
        let frozen = |sim: &Sim| holes.map(|p| sim.world.at(p).is_some_and(Block::is_ice));
        sim.tick_lodges();
        assert_eq!(frozen(&sim), [true; 2], "nobody lives there");
        // One that isn't near enough to a player to be seen.
        let middle = sim.animals.ecology.lodges.all[0].middle;
        let beaver = Animal::at(Kind::Beaver, Point::from(middle.as_vec3()));
        sim.animals.all.push(beaver);
        sim.tick_lodges();
        assert_eq!(holes.map(|p| sim.world.at(p)), [Some(Block::Water); 2]);
        sim.animals.all.clear();
        // At night, as the sun could keep it open.
        sim.time = 14.0 * DAY;
        let weather = sim.weather();
        let chunks: HashSet<_> = holes.into_iter().map(|p| ChunkPos::of_block(p.x, p.z)).collect();
        // Days later.
        for (_, &pos) in (0..150).flat_map(|i| chunks.iter().map(move |pos| (i, pos))) {
            sim.world.pass_heat(pos, &weather, &sim.heat, 100.0);
        }
        assert_eq!(frozen(&sim), [true; 2], "they're gone");
    }

    #[test]
    fn a_beaver_breaks_the_ice_on_its_way() {
        let (mut sim, holes) = in_winter();
        let lodge = &sim.animals.ecology.lodges.all[0];
        let mut beaver = Animal::at(Kind::Beaver, lodge.way(0.5, false)[0]);
        beaver.den = Some(Den { lodge: lodge.middle, far: 0.0, to_pile: false, wait: RESTS.1 });
        // From inside, and then it gets back in from outside.
        for closed in [&holes[..], &holes[..1]] {
            closed.iter().for_each(|&p| sim.world.freeze(p, Block::Ice));
            let ticks = (1..90 * 60).find(|_| {
                sim.ticks += 1;
                assert!(sim.tick_den(&mut beaver));
                holes.iter().all(|&p| sim.world.at(p) == Some(Block::Water))
            });
            let seconds = ticks.expect("it breaks all of it") as f32 * TICK;
            assert!(seconds > Kind::Beaver.claws().time(Block::Ice).unwrap(), "{seconds} s");
        }
    }

    #[test]
    fn lodges_turn_up_only_out_of_sight() {
        let land = made::land(1);
        let lake = Vec2::new(made::LAKES as f32 / 2.0 + made::LAKE - 4.0, made::LAKES as f32 / 2.0);
        let builds = |away: f32| {
            let mut lodges = Lodges::default();
            lodges.searches.push_back(Search::new(lake.into(), false));
            while !lodges.searches.is_empty() {
                lodges.search(&land, 1.5 * DAY, &(lake + Vec2::X * away).into());
            }
            !lodges.all.is_empty()
        };
        assert!(!builds(0.0) && !builds((LOAD_RADIUS * SIZE) as f32));
        assert!(builds(SEEN + LOOKS as f32));
    }

    #[test]
    fn a_pile_grows_by_a_player_and_shrinks_by_what_they_take() {
        let mut sim = made::sim(1, 3);
        let land = sim.world.land.clone();
        let lake = Vec2::new(made::LAKES as f32 / 2.0 + made::LAKE - 4.0, made::LAKES as f32 / 2.0);
        let mut lodges = Lodges::default();
        lodges.search_all(&land, 1.5 * DAY, vec![Search::new(lake.into(), false)]);
        lodges.all.truncate(1);
        let (middle, first) = (lodges.all[0].middle, lodges.all[0].stack[0]);
        sim.player.pos = sim.world.prepare(middle.x, middle.z);
        lodges.dirty.insert(middle);
        sim.animals.ecology.lodges = lodges;
        for pile in [0.0, 0.75, 1.5] {
            sim.animals.ecology.lodges.all[0].pile = pile;
            sim.animals.ecology.lodges.dirty.insert(middle);
            (0..2).for_each(|_| sim.tick_lodges());
            assert_eq!(sim.animals.ecology.lodges.all[0].pile, pile);
            assert_eq!(sim.world.at(first) == Some(Block::Branches), pile > 0.0);
        }
        sim.world.set(first, Block::Water);
        sim.tick_lodges();
        assert_eq!(sim.animals.ecology.lodges.all[0].pile, 0.5);
    }
}
