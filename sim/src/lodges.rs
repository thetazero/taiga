//! Beavers' lodges: heaps of sticks and mud in the water, with a dry room that's only reached from underwater. Around
//! them are the stumps of trees that they felled, and in front, underwater, a pile of branches to eat in the cold.
//!
//! All of that is only blocks. Beavers near players fell real trees, and put branches on the pile or eat them, by the rules in
//! `bank`. While its land isn't loaded, what was on the pile is in the bank of the region. Beavers bring their share of that
//! along as they become real. Trees that they felled meanwhile are gone once the land is loaded: see `Sim::catch_up_lodge`.

use crate::animals::{Animal, Kind, TURNS_UP};
use crate::bank::{BRANCHES_FEED, STORES, block_kcal, full_for_one};
use crate::body::GAP;
use crate::burrows::toward;
use crate::chunk::SIZE;
use crate::climate::{YEAR, under_clouds};
use crate::digging::Dug;
use crate::drops::Drop;
use crate::food::Batch;
use crate::generate::{Species, TREE_CELL, Tree};
use crate::hash::{HashMap, HashSet};
use crate::noise::{hash01, place_hash01};
use crate::paths::{self, Aim, Through};
use crate::players::Crowd;
use crate::regions::real::whole;
use crate::senses::Creature;
use crate::torus::settle_chunk;
use crate::{
    Block, ChunkPos, FLAT_SIDES, Flat, Item, LOAD_RADIUS, Land, Point, Sim, Sound, TICK, World, fish, heading,
};
use glam::{IVec2, IVec3, Vec3, Vec3Swizzles};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::LazyLock;

/// How far from a lodge its beavers live, and how far apart lodges are, in blocks.
pub(crate) const HOME: f32 = 48.0;
const APART: f32 = 70.0;
/// And from a place where none could be built.
const BESIDE: f32 = 16.0;
/// For how many seconds after its land is loaded one may still turn up right by a player.
const SOON: f64 = 5.0;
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
/// How many blocks of branches a tree makes that nobody sees them fell.
const TREE_GIVES: f32 = 8.0;
/// How many beavers live in a lodge, as long as it isn't known how many there are in the world.
const FAMILY: usize = 2;
/// How long beavers have lived in a lodge that's in new land. It's never caught up by more than that.
const LIVED: f64 = 10.0 * YEAR;
/// How far from its middle a lodge reaches, in blocks.
const REACH: i32 = 4;
/// The most blocks that a pile is.
const BIGGEST_PILE: usize = 14;
/// How far out the way into a lodge starts.
const OUTSIDE: i32 = 6;
/// How fast beavers swim through it, and when they're scared.
const SWIMS: f32 = 1.8;
const DARTS: f32 = 4.0;
/// And how fast they move with a log.
const CARRIES: f32 = 1.5;
/// Seconds that they stay by the pile, and in between, in the cold: the least and the most.
const EATS: f32 = 5.0;
const RESTS: (f32, f32) = (40.0, 120.0);
/// How far from the middle of a tree they gnaw at it, in blocks, and seconds between two.
const GNAWS_FROM: f32 = 1.4;
const UNTIL_NEXT: f32 = 45.0;
/// How many ticks it takes to pick up a log, about.
const PICKS_UP: u32 = 21;
/// How close they get to a log that's lying there to take it, in blocks.
const TAKES_FROM: f32 = 1.2;
/// How far off they flee into their lodge, in blocks.
const FLEES_HOME: f32 = 30.0;

pub struct Lodge {
    /// The bottom of the middle of the room.
    pub middle: IVec3,
    /// Which way its entrance is.
    pub out: IVec3,
    /// Until when its land was loaded, if it was built.
    pub until: Option<f64>,
    /// Since when it's been loaded, if it is now.
    here_since: Option<f64>,
    /// Whether it is, and it's known how many beavers there are.
    is_here: bool,
    /// And all the land that its beavers go to.
    is_all_here: bool,
    /// Whether its water is gone, so that nobody lives here.
    pub(crate) dry: bool,
    /// How many live here.
    pub(crate) residents: usize,
    /// The cells of the pile, in the order it grows.
    pub stack: Vec<IVec3>,
    /// How many blocks were on it when that was last looked at, and whether they're to add more.
    pile: usize,
    pub(crate) has_room: bool,
    /// Whether what's on it counts as banked by those that are only numbers, as its land isn't loaded.
    pub(crate) is_banked: bool,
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

/// How many trees some beavers fell to fill their bank in some time, if nobody sees it: they eat all of it once a year.
fn felled(from: f64, to: f64, beavers: usize) -> f32 {
    let years = (to - from).clamp(0.0, LIVED) / YEAR;
    beavers as f32 * STORES * years as f32 / TREE_GIVES
}

impl Lodge {
    pub(crate) fn new(middle: IVec3, out: IVec3) -> Self {
        Self {
            middle,
            out,
            until: None,
            here_since: None,
            is_here: false,
            is_all_here: false,
            dry: false,
            residents: 0,
            stack: Vec::new(),
            pile: 0,
            has_room: false,
            is_banked: false,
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

    /// Whether it's there, or will be once its land is caught up, with water to come and go by.
    fn can_be_home(&self) -> bool {
        !self.dry && (self.until.is_some() || !self.is_here)
    }

    /// `until`, once what beavers did for real since the lodge was loaded is done, though it wasn't caught up: that time
    /// isn't to be caught up anymore.
    pub(crate) fn lived_until(&self, now: f64) -> Option<f64> {
        let real = |until: f64| self.here_since.map_or(0.0, |since| (now - since.max(until)).max(0.0));
        self.until.map(|until| until + real(until))
    }

    /// Whether beavers here could live in it.
    pub(crate) fn is_home(&self, pos: Flat) -> bool {
        self.xz().distance(pos) < HOME
    }

    /// Whether there's a pile that beavers can bring branches to.
    fn takes_branches(&self) -> bool {
        self.until.is_some() && !self.dry
    }

    /// Whether the bank of those that live here isn't full, if so much is on the pile, and there's `room` for so many more.
    fn lacks_branches(&self, pile: usize, room: usize) -> bool {
        room > 0 && (pile as f32) < self.residents.max(1) as f32 * STORES
    }

    /// The chunks that it and its pile are in.
    pub(crate) fn chunks(&self) -> impl Iterator<Item = ChunkPos> + use<> {
        let middle = self.middle;
        let sides = || [-2 * REACH, 2 * REACH];
        sides().into_iter().flat_map(move |x| sides().map(|z| ChunkPos::of_block(middle.x + x, middle.z + z)))
    }

    /// The blocks that it's made of.
    fn blocks(&self, land: &Land) -> Vec<(IVec3, Block)> {
        let mut blocks = Vec::new();
        for (dx, dz) in (-REACH..=REACH).flat_map(|x| (-REACH..=REACH).map(move |z| (x, z))) {
            let squared = dx * dx + dz * dz;
            if squared > 17 {
                continue;
            }
            let (x, z) = (self.middle.x + dx, self.middle.z + dz);
            // Ragged where that doesn't open the room.
            let ragged = place_hash01(land.seed ^ 0x10D6E, x, z) - if squared > 8 { 0.5 } else { 0.0 };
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
    /// How many of `PLACES` it looked at.
    looked_at: usize,
    /// The trees there, as it takes long to look at those again and again.
    known: Known,
}

impl Search {
    pub fn new(pos: Flat) -> Self {
        Self { pos, looked_at: 0, known: Known::default() }
    }
}

/// Where beavers' colonies are.
#[derive(Default)]
pub struct Lodges {
    pub all: Vec<Lodge>,
    /// Beavers that look for a place for one. The first in line goes on until it's done.
    pub(crate) searches: VecDeque<Search>,
}

impl Lodges {
    /// The lodge where a beaver here lives.
    pub(crate) fn home(&self, pos: Flat) -> Option<usize> {
        let near = (0..self.all.len()).filter(|&i| self.all[i].can_be_home() && self.all[i].is_home(pos));
        near.min_by(|&a, &b| self.all[a].xz().distance(pos).total_cmp(&self.all[b].xz().distance(pos)))
    }

    /// Whether a beaver at a place has a pile to bring branches to.
    pub(crate) fn has_pile(&self, pos: Flat) -> bool {
        self.home(pos).is_some_and(|i| self.all[i].takes_branches())
    }

    /// Whether the bank isn't full of a beaver at a place, that has so many kcal with it. Without a pile, that's all it has.
    pub(crate) fn has_room_for_more(&self, pos: Flat, banked: f32) -> bool {
        match self.home(pos).map(|i| &self.all[i]).filter(|l| l.takes_branches()) {
            Some(lodge) => lodge.has_room,
            None => banked < full_for_one(),
        }
    }

    /// Land has changed in a chunk: there may be no water for one anymore, or again.
    pub(crate) fn notice_edit(&mut self, land: &Land, pos: ChunkPos) {
        let middle = IVec2::new(pos.x, pos.z) * SIZE + SIZE / 2;
        for lodge in self.all.iter_mut().filter(|l| l.xz().distance(middle.as_vec2()) < 2.0 * SIZE as f32) {
            lodge.look_at_water(land);
        }
    }

    /// Let the next beaver that searches look for a bit. If it finds a place, there's a lodge once that's loaded, unless a
    /// player would see it turn up.
    pub(crate) fn search(&mut self, land: &Land, players: &Crowd) {
        let Some(mut search) = self.searches.pop_front() else { return };
        if self.home(search.pos).is_some() {
            return;
        }
        let from = search.pos.floor().as_ivec2();
        for &d in PLACES.iter().skip(search.looked_at).take(LOOKS_AT) {
            search.looked_at += 1;
            let p = from + d;
            let apart = |l: &Lodge| if l.can_be_home() { APART } else { BESIDE };
            let far = self.all.iter().all(|l| l.dry || l.xz().distance(p.as_vec2()) > apart(l));
            let Some(fits) = far.then(|| Lodge::fits(land, p.x, p.y)).flatten() else { continue };
            if let Some(lodge) = Lodge::at(land, fits, &mut search.known) {
                if players.distance(lodge.xz()) >= SEEN {
                    self.all.push(lodge);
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
    pub(crate) fn search_all(&mut self, land: &Land, searches: Vec<Search>) {
        self.searches.extend(searches);
        while !self.searches.is_empty() {
            self.search(land, &Crowd::default());
        }
    }
}

impl World {
    /// Change blocks of loaded chunks while nobody sees it. The snow on top of them is on what's there then, and at least
    /// as much as if that had always been there: there was none on open water, or under a tree.
    pub(crate) fn rework(&mut self, work: &[(IVec3, Block)]) {
        let Some(&(at, _)) = work.first() else { return };
        let least = self.past().cover(under_clouds(at.as_vec3())).round() as i32;
        let columns: HashSet<_> = work.iter().map(|(p, _)| (p.x, p.z)).collect();
        let mut snow = Vec::new();
        for (x, z) in columns {
            let top = IVec3::new(x, self.highest(x, z), z);
            let layers = self.snow_above(self.under_snow(top));
            self.pile(top, -layers);
            snow.push((x, z, layers.max(least)));
        }
        work.iter().for_each(|&(p, block)| self.set(p, block));
        for (x, z, layers) in snow {
            let top = IVec3::new(x, self.highest(x, z), z);
            // Some may have been under a tree already.
            let there = self.snow_above(self.under_snow(top));
            self.pile(top, (layers - there).max(0));
        }
    }

    /// Whether there's nothing where a lodge goes but what's there in the wild.
    fn has_room_for(&self, lodge: &Lodge) -> bool {
        let is_wild = |p: IVec3| {
            let is_tree = |b: Block| b.is_leaves() || self.tree_at(p).is_some();
            self.at(p).is_some_and(|b| b.is_wild() || is_tree(b))
        };
        lodge.blocks(&self.land).into_iter().all(|(p, _)| is_wild(p))
    }

    /// Build a lodge, and have the trees be gone that stand where it goes.
    fn put_lodge(&mut self, lodge: &Lodge) {
        let blocks = lodge.blocks(&self.land);
        for (p, _) in &blocks {
            if let Some(tree) = self.tree_at(*p) {
                self.take_away(&tree, Block::Air);
            }
        }
        self.rework(&blocks);
    }

    /// The trees around a lodge that beavers would fell, best first, of those that are loaded and stand.
    fn trees_to_fell(&self, lodge: &Lodge) -> Vec<Tree> {
        let trees = trees_around(&self.land, lodge.middle, false).into_iter();
        trees.filter_map(|p| self.tree_in(p.x, p.z)).filter(|tree| self.stands(tree)).collect()
    }

    /// How many blocks of branches are in a lodge's pile.
    pub fn pile_of(&self, lodge: &Lodge) -> usize {
        lodge.stack.iter().filter(|p| self.at(**p) == Some(Block::Branches)).count()
    }

    /// Where more can go on it.
    fn room_on_pile(&self, lodge: &Lodge) -> impl Iterator<Item = IVec3> {
        lodge.stack.iter().copied().filter(|p| self.at(*p).is_some_and(Block::is_water))
    }

    /// Put a block of branches on a lodge's pile. Returns whether there was room.
    fn add_branches(&mut self, lodge: &Lodge) -> bool {
        let free = self.room_on_pile(lodge).next();
        free.map(|p| self.set(p, Block::Branches)).is_some()
    }

    /// Take one off. Returns whether there was any.
    fn take_branches(&mut self, lodge: &Lodge) -> bool {
        let top = lodge.stack.iter().rfind(|p| self.at(**p) == Some(Block::Branches));
        top.map(|&p| self.set(p, Block::Water)).is_some()
    }

    /// Whether all is loaded that's so close to a lodge, with the snow there.
    fn has_land_of(&self, lodge: &Lodge, far: i32) -> bool {
        let IVec3 { x, z, .. } = lodge.middle;
        let chunks = |v: i32| (v - far).div_euclid(SIZE)..=(v + far).div_euclid(SIZE);
        // How far it is to the closest column of a chunk along an axis.
        let off = |v: i32, chunk: i32| (chunk * SIZE - v).max(v - (chunk * SIZE + SIZE - 1)).max(0);
        let is_close = |cx: i32, cz: i32| off(x, cx).pow(2) + off(z, cz).pow(2) <= far.pow(2);
        chunks(x).all(|cx| chunks(z).all(|cz| !is_close(cx, cz) || self.is_snowed(settle_chunk(ChunkPos::new(cx, cz)))))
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

    /// Where the beavers are that are real.
    fn beavers(&self) -> impl Iterator<Item = Flat> {
        let real = self.animals.living().filter(|a| a.kind.has_lodge()).map(|a| a.pos.xz());
        real.chain(self.populations.waiting_for_room(Kind::Beaver))
    }

    /// How many beavers live by a lodge whose land just loaded: those that did become real, unless there are no numbers yet.
    fn beavers_by(&self, i: usize) -> usize {
        let lodges = &self.animals.ecology.lodges;
        if self.populations.regions().is_none() {
            return FAMILY;
        }
        self.beavers().filter(|at| lodges.home(*at) == Some(i)).count()
    }

    /// Build a lodge that there's none of yet, if any beavers live around there, and nobody else built there. They've long
    /// lived in it then. If a player has been by it for a while, it's for the next time that its land loads.
    fn build_lodge(&mut self, i: usize) {
        let lodge = &self.animals.ecology.lodges.all[i];
        let lives_here =
            || self.populations.lives_near(Kind::Beaver, lodge.xz()) || self.beavers().any(|at| lodge.is_home(at));
        let is_late = lodge.here_since.is_some_and(|since| self.time - since > SOON);
        if is_late && self.whereabouts().distance(lodge.xz()) < TURNS_UP {
            return;
        }
        if lodge.until.is_none() && !lodge.dry && lives_here() && self.world.has_room_for(lodge) {
            self.world.put_lodge(lodge);
            self.animals.ecology.lodges.all[i].until = Some(self.time - LIVED);
        }
    }

    /// The land around a lodge was just loaded: do what the beavers there did from when it last was until the lodge itself
    /// was. Since then, they did it for real.
    fn catch_up_lodge(&mut self, i: usize) {
        let time = self.time;
        let beavers = self.beavers_by(i);
        let mut lodges = std::mem::take(&mut self.animals.ecology.lodges.all);
        let lodge = &mut lodges[i];
        lodge.residents = beavers;
        if let Some(from) = lodge.until.filter(|_| !lodge.dry) {
            let trees = self.world.trees_to_fell(lodge);
            let about = felled(from, lodge.here_since.unwrap_or(time), beavers);
            let felled = whole(about, self.animals.random.next()) as usize;
            // Some are left.
            let felled = felled.min(trees.len().div_ceil(2));
            trees.iter().take(felled).for_each(|tree| self.world.take_away(tree, Block::Stump));
            lodge.until = Some(time);
        }
        self.animals.ecology.lodges.all = lodges;
    }

    /// The land of a lodge was just loaded. What was on its pile went to the bank of the region, and beavers bring it back.
    fn empty_pile(&mut self, i: usize) {
        let lodge = &mut self.animals.ecology.lodges.all[i];
        lodge.look_around(&self.world.land);
        if std::mem::take(&mut lodge.is_banked) {
            while self.world.take_branches(lodge) {}
        }
    }

    /// Those that live by a lodge put on its pile what they banked before they were real, in whole blocks. The rest is still
    /// theirs, each as much. Without the rest of the game, they eat from it here too: see `alone`.
    fn fill_pile(&mut self, i: usize) {
        let mut all = std::mem::take(&mut self.animals.all);
        let lodges = &self.animals.ecology.lodges;
        let lives_here = |a: &&mut Animal| a.kind.has_lodge() && !a.is_dead() && lodges.home(a.pos.xz()) == Some(i);
        let mut residents: Vec<_> = all.iter_mut().filter(lives_here).collect();
        let lodge = &lodges.all[i];
        let mut banked: f32 = residents.iter().map(|a| a.banked).sum();
        if lodge.takes_branches() && banked >= block_kcal() {
            while banked >= block_kcal() && self.world.add_branches(lodge) {
                banked -= block_kcal();
            }
            let each = banked / residents.len() as f32;
            residents.iter_mut().for_each(|a| a.banked = each);
        }
        if self.animals.alone {
            residents.iter_mut().filter(|a| a.holes_up).for_each(|a| self.eat_branches(a, i));
        }
        self.animals.all = all;
    }

    /// Look at a pile, or if its land isn't loaded anymore, have what was on it be banked elsewhere.
    fn look_at_pile(&mut self, i: usize, is_here: bool) {
        let lodge = &self.animals.ecology.lodges.all[i];
        let (at, was_here, kcal) = (lodge.xz(), lodge.is_here, lodge.pile as f32 * block_kcal());
        if is_here {
            let (pile, room) = (self.world.pile_of(lodge), self.world.room_on_pile(lodge).count());
            let has_room = lodge.takes_branches() && lodge.lacks_branches(pile, room);
            let lodge = &mut self.animals.ecology.lodges.all[i];
            (lodge.pile, lodge.has_room) = (pile, has_room);
        } else if was_here {
            let is_banked = self.populations.bank(at, kcal);
            self.animals.ecology.lodges.all[i].is_banked = is_banked;
        }
    }

    /// Tell the numbers how much beavers banked on loaded land.
    fn read_banks(&mut self) {
        let Some(regions) = self.populations.regions_mut() else { return };
        let here = self.animals.ecology.lodges.all.iter().filter(|l| l.is_here);
        let piles = here.map(|l| (l.xz(), l.pile as f32 * block_kcal()));
        let beavers = self.animals.living().filter(|a| a.banked > 0.0).map(|a| (a.pos.xz(), a.banked));
        regions.read_banks(piles.chain(beavers));
    }

    /// Build lodges and catch up with them as their land loads, and see to their piles.
    pub(crate) fn tick_lodges(&mut self) {
        // It isn't known yet how many beavers there are.
        let waits = self.populations.are_to_be_restored();
        for i in 0..self.animals.ecology.lodges.all.len() {
            let lodge = &self.animals.ecology.lodges.all[i];
            // The pile is farther out than the lodge.
            let is_loaded = self.world.has_land_of(lodge, 2 * REACH);
            let is_here = is_loaded && !waits;
            // Their beavers and trees may be as far off as that.
            let is_all_here = is_here && self.world.has_land_of(lodge, HOME as i32);
            let (was_here, was_all_here) = (lodge.is_here, lodge.is_all_here);
            let since = is_loaded.then(|| lodge.here_since.unwrap_or(self.time));
            let until = if is_loaded { lodge.until } else { lodge.lived_until(self.time) };
            let lodge = &mut self.animals.ecology.lodges.all[i];
            (lodge.here_since, lodge.until) = (since, until);
            if is_here && !was_here {
                self.empty_pile(i);
            }
            if (is_here && !was_here) || (is_all_here && !was_all_here) {
                self.build_lodge(i);
            }
            if is_all_here && !was_all_here {
                self.catch_up_lodge(i);
            }
            if is_here {
                self.fill_pile(i);
            }
            self.look_at_pile(i, is_here);
            let lodge = &mut self.animals.ecology.lodges.all[i];
            (lodge.is_here, lodge.is_all_here) = (is_here, is_all_here);
            if is_all_here {
                lodge.until = lodge.until.map(|_| self.time);
            }
        }
        self.read_banks();
        self.keep_open();
    }

    /// Whether nothing is in the way into a lodge, but for ice, which they break.
    fn is_open(&self, lodge: &Lodge) -> bool {
        let clear = |p: IVec3| self.world.at(p).is_some_and(|b| !b.is_solid() || b.is_ice());
        lodge.tunnel().into_iter().all(clear) && clear(lodge.middle) && clear(lodge.middle + lodge.out)
    }

    /// Where a beaver that's come near a player is, if it's in its lodge: which it is if it's asleep, and in the cold.
    pub(crate) fn in_lodge(&self, animal: &Animal) -> Option<(Den, Point)> {
        let lodges = &self.animals.ecology.lodges;
        let lodge = &lodges.all[lodges.home(animal.pos.xz())?];
        let in_bed = animal.kind.lives_on_bank(self.weather().outdoors(animal.pos))
            || animal.kind.sleeps(self.hour(), animal.habit);
        let den = Den { lodge: lodge.middle, far: 0.0, to_pile: false, wait: RESTS.1 * animal.habit };
        (in_bed && self.is_open(lodge)).then(|| (den, lodge.way(animal.habit, false)[0]))
    }

    /// What a beaver does that's in its lodge. Returns whether it is.
    fn tick_den(&mut self, animal: &mut Animal) -> bool {
        let lodges = &self.animals.ecology.lodges.all;
        // It may have been loaded there.
        if animal.den.is_none()
            && let Some(lodge) =
                lodges.iter().find(|l| l.can_be_home() && animal.pos.distance(l.middle.as_vec3()) < 8.0)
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
        let home = lodges.iter().position(|l| l.middle == den.lodge && l.can_be_home() && self.is_open(l));
        let Some(home) = home else {
            animal.den = None;
            return false;
        };
        let lodge = &lodges[home];
        let cold = animal.holes_up;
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
        let wants_pile = scared || brings || iced || (cold && !tired && den.wait <= 0.0);
        let leaves = !cold && !tired && !scared && !brings && animal.fear < -3.0;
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
            if cold && !scared {
                self.eat_branches(animal, home);
            }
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
        let swims = self.world.at((animal.pos + Vec3::Y * 0.3).floor().as_ivec3()).is_some_and(Block::is_water);
        self.alarm(animal, Sound::Slap, swims);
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

    /// A beaver lets go of the log that it carries, if it does.
    pub(crate) fn drop_log(&mut self, animal: &mut Animal) {
        if let Some(log) = animal.carries.take() {
            self.drop_item(Item::Block(log), Batch { rot: 0.0, count: 1 }, animal.middle());
        }
    }

    /// Or puts it on the pile, where it is, if there's room.
    fn store_log(&mut self, animal: &mut Animal, i: usize) {
        let Some(log) = animal.carries else { return };
        if self.world.add_branches(&self.animals.ecology.lodges.all[i]) {
            (animal.carries, animal.fetches) = (None, false);
            self.block_noise(Sound::Place, log, animal.pos.floor().as_ivec3());
        } else {
            self.drop_log(animal);
        }
    }

    /// One at the pile eats a block of it, once it has room for that.
    fn eat_branches(&mut self, animal: &mut Animal, i: usize) {
        let fills = animal.kind.filled_by(BRANCHES_FEED);
        if animal.food + fills <= 1.0 && self.world.take_branches(&self.animals.ecology.lodges.all[i]) {
            animal.food += fills;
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
        let cold = animal.holes_up && animal.fear <= 0.0;
        let brings = animal.carries.is_some() && animal.fear <= 0.0;
        let open = self.is_open(lodge);
        if !(brings || (open && (flees || tired || cold))) {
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
        let (pile, room) = (self.world.pile_of(lodge), self.world.room_on_pile(lodge).count());
        // Once it's full, all that they cut is eaten.
        animal.fetches &= lodge.lacks_branches(pile, room);
        if fears || animal.carries.is_some() || animal.holes_up || !animal.fetches {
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
            let end = animal.route.as_ref()?.end()?;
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
        let near = |d: &Drop| {
            let to = d.pos - animal.pos;
            to.with_y(0.0).length() < TAKES_FROM && to.y.abs() < 1.5
        };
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
        let goals = || self.drops.iter().filter(|d| wanted(d)).map(Drop::cell).collect();
        if self.finds_way(animal, Aim::Store, (Through::Nothing, false), goals) != Some(true) {
            return None;
        }
        Some(animal.walk(&self.world, 1.5))
    }
}

impl Kind {
    /// Whether it spends the winter in a lodge.
    pub(crate) fn has_lodge(self) -> bool {
        self == Kind::Beaver
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DAY;
    use crate::made;
    use crate::places::same;
    use glam::Vec2;

    #[test]
    fn beavers_live_where_there_is_water_now() {
        let mut sim = made::sim(1, 2);
        let land = sim.world.land.clone();
        let lake = Vec2::new(made::LAKES as f32 / 2.0 + made::LAKE - 4.0, made::LAKES as f32 / 2.0);
        let mut lodges = Lodges::default();
        lodges.search_all(&land, vec![Search::new(lake.into())]);
        let pos = lodges.all[0].xz();
        assert!(lodges.home(pos).is_some());

        let builds = |lodges: &mut Lodges| {
            let before = lodges.all.len();
            lodges.search_all(&land, vec![Search::new(pos)]);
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
    fn a_pile_goes_by_the_ground_as_it_is_now() {
        let mut sim = made::sim(1, 2);
        let land = sim.world.land.clone();
        let lake = Vec2::new(made::LAKES as f32 / 2.0 + made::LAKE - 4.0, made::LAKES as f32 / 2.0);
        let mut lodges = Lodges::default();
        lodges.search_all(&land, vec![Search::new(lake.into())]);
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

    /// A lodge at a lake on some day, just as its land loaded, with the player by it.
    fn on_day(day: f64) -> Sim {
        let mut sim = made::sim(1, 3);
        sim.time = day * DAY;
        sim.world.time = sim.time;
        let land = sim.world.land.clone();
        let lake = Vec2::new(made::LAKES as f32 / 2.0 + made::LAKE - 4.0, made::LAKES as f32 / 2.0);
        let lodges = &mut sim.animals.ecology.lodges;
        lodges.search_all(&land, vec![Search::new(lake.into())]);
        let middle = lodges.all[0].middle;
        sim.player.pos = sim.world.prepare(middle.x, middle.z);
        sim.build_lodge(0);
        sim.catch_up_lodge(0);
        sim
    }

    /// The same in deep winter, and its way in and out.
    fn in_winter() -> (Sim, [IVec3; 2]) {
        let sim = on_day(14.5);
        let holes = sim.animals.ecology.lodges.all[0].holes();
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
            lodges.searches.push_back(Search::new(lake.into()));
            while !lodges.searches.is_empty() {
                lodges.search(&land, &(lake + Vec2::X * away).into());
            }
            !lodges.all.is_empty()
        };
        assert!(!builds(0.0) && !builds((LOAD_RADIUS * SIZE) as f32));
        assert!(builds(SEEN + LOOKS as f32));
    }

    #[test]
    fn beavers_fell_as_many_trees_as_they_eat_of_their_bank() {
        assert_eq!(felled(3.0 * YEAR, 3.0 * YEAR, 2), 0.0);
        assert!((felled(0.0, 2.0 * YEAR, 2) - 4.0 * STORES / TREE_GIVES).abs() < 1e-4);
        assert_eq!(felled(0.0, YEAR, 0), 0.0);
        // However long ago it was, it's not more than ten years' worth.
        assert_eq!(felled(-500.0 * YEAR, 0.0, 2), felled(-LIVED, 0.0, 2));
    }

    #[test]
    fn a_pile_has_room_for_the_banks_of_a_family() {
        assert!(4.0 * STORES < BIGGEST_PILE as f32);
    }

    fn stumps(sim: &Sim) -> usize {
        sim.world.find(|b| b == Block::Stump).len()
    }

    #[test]
    fn trees_that_were_felled_while_nobody_was_there_are_gone() {
        let mut sim = on_day(4.0);
        let before = stumps(&sim);
        assert!(before > 0);
        // Right after that, there's nothing to do.
        sim.catch_up_lodge(0);
        assert_eq!(stumps(&sim), before);
        sim.time += 8.0 * YEAR;
        sim.catch_up_lodge(0);
        assert!(stumps(&sim) > before);
    }

    #[test]
    fn beavers_without_a_pile_bank_as_much_by_themselves() {
        let mut sim = on_day(4.0);
        let lodges = &mut sim.animals.ecology.lodges;
        let (home, away) = (lodges.all[0].xz(), lodges.all[0].xz() + glam::Vec2::X * 5000.0);
        (lodges.all[0].until, lodges.all[0].dry, lodges.all[0].has_room) = (Some(0.0), false, false);
        assert!(lodges.has_pile(home) && !lodges.has_pile(away));
        // With one, it goes by what's on that.
        assert!(!lodges.has_room_for_more(home, 0.0));
        assert!(lodges.has_room_for_more(away, 0.9 * full_for_one()));
        assert!(!lodges.has_room_for_more(away, full_for_one()));
        lodges.all[0].dry = true;
        assert!(!lodges.has_pile(home) && lodges.has_room_for_more(home, 0.0));
    }

    #[test]
    fn what_is_banked_goes_from_the_numbers_to_a_pile_and_back() {
        let mut sim = on_day(4.0);
        sim.populations.set(crate::regions::GOOD_LAND.clone(), &sim.world.chunks);
        let at = sim.animals.ecology.lodges.all[0].xz();
        let mut beaver = Animal::at(Kind::Beaver, at.with_y(50.0));
        beaver.banked = 2.5 * block_kcal();
        sim.animals.all.push(beaver);
        // What was on it before is in the bank of the region already.
        sim.world.add_branches(&sim.animals.ecology.lodges.all[0]);
        sim.animals.ecology.lodges.all[0].is_banked = true;
        sim.empty_pile(0);
        sim.fill_pile(0);
        sim.look_at_pile(0, true);
        let left = sim.animals.all[0].banked / block_kcal();
        assert!(sim.animals.ecology.lodges.all[0].pile == 2 && (left - 0.5).abs() < 1e-3, "{left}");
        let banked = |sim: &Sim| sim.populations.regions().unwrap().all.iter().map(|r| r.bank).sum::<f32>();
        let before = banked(&sim);
        sim.animals.ecology.lodges.all[0].is_here = true;
        sim.look_at_pile(0, false);
        let more = (banked(&sim) - before) / block_kcal();
        assert!(sim.animals.ecology.lodges.all[0].is_banked && (more - 2.0).abs() < 0.01, "{more}");
    }

    #[test]
    fn a_lodge_is_caught_up_once_all_the_land_of_its_beavers_is_loaded() {
        let mut sim = on_day(9.0);
        unbuild(&mut sim);
        let middle = sim.animals.ecology.lodges.all[0].middle;
        let here = ChunkPos::of_block(middle.x, middle.z);
        let snow_in = |sim: &mut Sim, reach: i32| {
            let all = (-reach..=reach).flat_map(|x| (-reach..=reach).map(move |z| (x, z)));
            all.for_each(|(x, z)| _ = sim.world.caught_up.insert(ChunkPos::new(here.x + x, here.z + z)));
        };
        sim.world.caught_up.clear();
        snow_in(&mut sim, 1);
        sim.tick_lodges();
        let lodge = &sim.animals.ecology.lodges.all[0];
        // It's there, but what they did in all that time isn't.
        assert!(lodge.until.is_some_and(|until| until < 0.0) && lodge.is_here && !lodge.is_all_here);
        sim.time = 15.0 * DAY;
        sim.tick_lodges();
        snow_in(&mut sim, 4);
        sim.tick_lodges();
        let lodge = &sim.animals.ecology.lodges.all[0];
        assert_eq!(lodge.until, Some(sim.time));
    }

    #[test]
    fn what_beavers_did_for_real_is_not_caught_up() {
        let mut sim = on_day(9.0);
        let lodge = &mut sim.animals.ecology.lodges.all[0];
        // Nobody was there for two days, and then someone was, but not close enough to load all of its land.
        (lodge.until, lodge.here_since) = (Some(7.0), Some(9.0));
        assert_eq!([8.0, 9.0, 12.0].map(|now| lodge.lived_until(now)), [Some(7.0), Some(7.0), Some(10.0)]);
        // All of it was there until a while ago.
        lodge.until = Some(11.0);
        assert_eq!(lodge.lived_until(12.0), Some(12.0));
        // That's kept once it's unloaded.
        (lodge.until, lodge.here_since) = (Some(7.0 * DAY), Some(9.0 * DAY));
        sim.time = 12.0 * DAY;
        sim.world.caught_up.clear();
        for _ in 0..2 {
            sim.tick_lodges();
            assert_eq!(sim.animals.ecology.lodges.all[0].until, Some(10.0 * DAY));
        }
    }

    #[test]
    fn beavers_look_elsewhere_if_no_lodge_could_be_built() {
        let mut sim = on_day(1.5);
        unbuild(&mut sim);
        let land = sim.world.land.clone();
        let lodges = &mut sim.animals.ecology.lodges;
        lodges.all[0].is_here = true;
        let at = lodges.all[0].xz();
        lodges.search_all(&land, vec![Search::new(at)]);
        assert!(lodges.all.len() == 2 && lodges.all[1].xz().distance(at) > BESIDE);
    }

    /// How many layers of snow are on what's in a column, and how many are usual.
    fn snow_in(sim: &Sim, p: IVec3) -> (i32, i32) {
        let top = p.with_y(sim.world.highest(p.x, p.z));
        let usual = sim.world.past().cover(under_clouds(p.as_vec3()));
        (sim.world.snow_above(sim.world.under_snow(top)), usual.round() as i32)
    }

    #[test]
    fn a_new_lodge_is_as_snowed_in_as_the_land() {
        let sim = on_day(12.5);
        let middle = sim.animals.ecology.lodges.all[0].middle;
        let (snow, usual) = snow_in(&sim, middle);
        assert!(usual > 2 && (snow - usual).abs() <= 1, "{snow} {usual}");
    }

    #[test]
    fn nobody_builds_a_lodge_where_no_beavers_are() {
        let mut sim = on_day(1.5);
        let roof = |sim: &Sim| sim.world.at(sim.animals.ecology.lodges.all[0].middle + IVec3::Y * 2);
        assert_eq!(roof(&sim), Some(Block::Lodge));
        let middle = sim.animals.ecology.lodges.all[0].middle;
        unbuild(&mut sim);
        sim.populations.set(crate::regions::GOOD_LAND.clone(), &sim.world.chunks);
        sim.build_lodge(0);
        assert!(roof(&sim) == Some(Block::Air) && sim.animals.ecology.lodges.all[0].until.is_none());
        // Some come with land that loads later.
        sim.animals.ecology.lodges.all[0].is_here = true;
        sim.animals.all.push(Animal::at(Kind::Beaver, Point::from(middle.as_vec3() + Vec3::X * 30.0)));
        sim.build_lodge(0);
        assert_eq!(roof(&sim), Some(Block::Lodge));
    }

    /// Have the first lodge of a world be gone, as if it had never been built.
    fn unbuild(sim: &mut Sim) {
        let blocks = sim.animals.ecology.lodges.all[0].blocks(&sim.world.land);
        blocks.iter().filter(|b| b.1 == Block::Lodge).for_each(|(p, _)| sim.world.set(*p, Block::Air));
        sim.animals.ecology.lodges.all[0].until = None;
    }

    #[test]
    fn no_lodge_is_built_into_what_players_made() {
        let mut sim = on_day(1.5);
        unbuild(&mut sim);
        let middle = sim.animals.ecology.lodges.all[0].middle;
        sim.world.set(middle, Block::BirchLog);
        sim.build_lodge(0);
        assert!(sim.animals.ecology.lodges.all[0].until.is_none() && sim.world.at(middle) == Some(Block::BirchLog));
        sim.world.set(middle, Block::Air);
        sim.build_lodge(0);
        assert!(sim.animals.ecology.lodges.all[0].until.is_some());
    }

    #[test]
    fn a_tree_is_gone_where_a_lodge_is_built() {
        let mut sim = on_day(1.5);
        let tree = sim.world.trees_to_fell(&sim.animals.ecology.lodges.all[0])[0];
        let mut lodge = Lodge::new(tree.foot() - IVec3::X * 3, IVec3::Z);
        lodge.middle.y += 1;
        assert!(lodge.blocks(&sim.world.land).iter().any(|(p, _)| sim.world.tree_at(*p).is_some()));
        let cells: Vec<_> = tree.trunk().chain(sim.world.leaves_of(&tree)).collect();
        sim.world.put_lodge(&lodge);
        let is_left = |p: &IVec3| sim.world.at(*p).is_some_and(|b| b.is_log() || b.is_leaves());
        assert!(!cells.iter().any(is_left) && sim.world.tree_in(tree.x, tree.z).is_none());
    }

    #[test]
    fn nobody_sleeps_in_a_lodge_that_was_never_built() {
        let mut sim = on_day(1.0);
        let middle = sim.animals.ecology.lodges.all[0].middle;
        let beaver = || Animal::at(Kind::Beaver, Point::from(middle.as_vec3() + Vec3::new(0.5, 0.1, 0.5)));
        assert!(sim.tick_den(&mut beaver()));
        unbuild(&mut sim);
        sim.animals.ecology.lodges.all[0].is_here = true;
        assert!(!sim.tick_den(&mut beaver()));
    }

    #[test]
    fn lodges_wait_until_the_numbers_of_a_save_are_there() {
        let mut sim = on_day(1.5);
        unbuild(&mut sim);
        while !sim.world.is_settled() {
            sim.stream();
        }
        let is_built = |sim: &Sim| sim.animals.ecology.lodges.all[0].until.is_some();
        sim.populations.restore(Some(crate::save::SavedNumbers::default()));
        sim.tick_lodges();
        assert!(!is_built(&sim));
        sim.populations.restore(None);
        sim.tick_lodges();
        assert!(is_built(&sim));
    }

    #[test]
    fn no_lodge_turns_up_by_a_player_who_has_been_there() {
        let mut sim = on_day(1.5);
        unbuild(&mut sim);
        let is_built = |sim: &Sim| sim.animals.ecology.lodges.all[0].until.is_some();
        sim.animals.ecology.lodges.all[0].here_since = Some(sim.time - 2.0 * SOON);
        sim.build_lodge(0);
        assert!(!is_built(&sim));
        sim.player.pos = sim.player.pos + Vec3::X * 2.0 * TURNS_UP;
        sim.build_lodge(0);
        assert!(is_built(&sim));
    }

    #[test]
    fn beavers_stop_once_their_bank_is_full_or_their_pile_has_no_room() {
        let lodge = Lodge::new(IVec3::ZERO, IVec3::X);
        let lacks = |pile, room| lodge.lacks_branches(pile, room);
        assert!(lacks(0, 3) && lacks(2, 3) && !lacks(3, 3) && !lacks(1, 0));
    }

    #[test]
    fn hungry_beavers_eat_blocks_of_their_pile() {
        let (mut sim, _) = in_winter();
        let pile = |sim: &Sim| sim.world.pile_of(&sim.animals.ecology.lodges.all[0]);
        while sim.world.take_branches(&sim.animals.ecology.lodges.all[0]) {}
        assert!(sim.world.add_branches(&sim.animals.ecology.lodges.all[0]));
        let mut beaver = Animal::at(Kind::Beaver, Point::from(Vec3::ZERO));
        beaver.food = 0.9;
        sim.eat_branches(&mut beaver, 0);
        assert_eq!((beaver.food, pile(&sim)), (0.9, 1));
        beaver.food = 0.1;
        sim.eat_branches(&mut beaver, 0);
        assert!(beaver.food > 0.5 && pile(&sim) == 0, "{}", beaver.food);
        let left = beaver.food;
        beaver.food = 0.1;
        sim.eat_branches(&mut beaver, 0);
        assert!(beaver.food == 0.1 && left > 0.1, "there's none left");
    }

    #[test]
    fn snow_is_on_the_ground_where_a_tree_was_felled() {
        let mut sim = on_day(12.5);
        let trees = sim.world.trees_to_fell(&sim.animals.ecology.lodges.all[0]);
        // Snow falls past birches in winter.
        let holds_snow = |t: &&Tree| sim.world.highest(t.x, t.z) > t.y + 2;
        let tree = *trees.iter().find(holds_snow).expect("one does");
        sim.world.prepare(tree.x, tree.z);
        let cells: Vec<_> = tree.trunk().chain(sim.world.leaves_of(&tree)).collect();
        sim.world.take_away(&tree, Block::Stump);
        sim.world.settle_snow();
        assert_eq!(sim.world.at(tree.foot()), Some(Block::Stump));
        for p in cells {
            let block = sim.world.at(p).unwrap();
            let on_ground = || !sim.world.floats(p);
            assert!(same(p, tree.foot()) || block == Block::Air || (block.is_snow() && on_ground()), "{p} {block:?}");
        }
        assert!(sim.world.tree_in(tree.x, tree.z).is_none());
        let (snow, usual) = snow_in(&sim, tree.foot());
        assert!(usual > 2 && (snow - usual).abs() <= 1, "{snow} {usual}");
    }

    #[test]
    fn snow_that_blew_in_under_a_branch_counts_once_that_is_gone() {
        let mut sim = on_day(12.5);
        sim.clear_trees(8, 8, 12);
        let ground = sim.world.under_snow(IVec3::new(8, sim.world.highest(8, 8), 8));
        let branch = ground + IVec3::Y * 5;
        sim.world.pile_on(ground, 6 - sim.world.snow_above(ground));
        sim.world.set(branch, Block::SpruceLeaves);
        sim.world.pile_on(branch, 4);
        assert_eq!((sim.world.snow_above(ground), sim.world.snow_above(branch)), (6, 4));
        sim.world.rework(&[(branch, Block::Air)]);
        let (snow, usual) = snow_in(&sim, ground);
        assert!(usual > 6 && snow == usual, "{snow} {usual}");
    }
}
