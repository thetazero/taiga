//! Beavers' lodges: heaps of sticks and mud in the water, with a dry room that's only reached from underwater. Around
//! them are the stumps of trees that they felled, and in front, underwater, a pile of branches to eat in winter.
//!
//! Beavers only do anything on loaded land. Elsewhere they're numbers, and lodges and trees stay as they are. As land
//! loads, all is as if they had lived there meanwhile: those that become real without a lodge near them get one that looks
//! long lived in, piles are as big as they'd be by then, and `World::fell_shares` fells the trees that they ate.

use crate::animals::{Animal, Animals, Doing, Kind, TURNS_UP};
use crate::body::GAP;
use crate::burrows::toward;
use crate::chunk::{SIZE, in_chunk};
use crate::climate::{AUTUMN, SPRING, Season, WINTER, YEAR, season};
use crate::digging::Dug;
use crate::drops::Drop;
use crate::ecology::{DAYS, Ecology, UNSEEN};
use crate::food::Batch;
use crate::generate::{Species, TREE_CELL, Tree};
use crate::hash::{HashMap, HashSet};
use crate::noise::{hash01, place_hash01};
use crate::paths::{self, Aim, Through};
use crate::players::Crowd;
use crate::senses::Creature;
use crate::snow::is_work;
use crate::{Block, ChunkPos, DAY, FLAT_SIDES, Flat, Item, Land, Point, Sim, Sound, TICK, World, fish, heading};
use glam::{IVec2, IVec3, Vec3, Vec3Swizzles};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::LazyLock;

/// How far from a lodge its beavers live, and how far apart lodges are, in blocks.
pub(crate) const HOME: f32 = 48.0;
const APART: f32 = 70.0;
/// How far off they look for a place for one.
const LOOKS: i32 = 48;
/// How many columns one that looks for a place gets to in a tick. It's slow.
const LOOKS_AT: usize = 64;
/// How far around a lodge its beavers live and fell trees, in chunks: as far as `HOME`. And how far one that looks for a place
/// for one has to know the land: `LOOKS`, and that around a lodge there.
const REACHES: i32 = 3;
const LOOKS_IN: i32 = 6;
/// How far from its middle no boat or sled may be, in blocks: one would be stuck in it.
const CLEAR: f32 = 9.0;
/// Seconds until one that found no place looks again, or one that had a lodge looks for another.
const LOOKS_AGAIN: f64 = DAY / 8.0;
/// How far from a lodge they fell trees, and from water, in blocks.
const FELLS: i32 = 32;
const FROM_WATER: i32 = 12;
/// They go no farther than this for a tree, counting how much they dislike it.
const BOTHERS: f32 = 40.0;
/// How many trees they like there have to be around a new lodge.
const ENOUGH_TREES: usize = 6;
/// How many blocks of branches a beaver stores for the winter, which is enough if its lodge is as cold as outdoors; how
/// many a log makes, how many a tree that nobody sees them fell does, the twigs they gather in a step, and how many kcal
/// are in one.
const STORES: f32 = 2.3;
const LOG_GIVES: f32 = 0.75;
const TREE_GIVES: f32 = 8.0 * LOG_GIVES;
/// How likely they fell one in a step while nobody sees it, if they need more branches.
const FELLS_ONE: f32 = 0.1;
/// How many blocks of branches that makes in a day.
const STOCKS: f32 = FELLS_ONE * TREE_GIVES / DAYS;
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
    /// Whether its water is gone, so that nobody lives here.
    pub(crate) dry: bool,
    /// How many live here.
    pub(crate) residents: usize,
    /// Those they might fell, best first: the bottoms of their trunks.
    trees: Vec<IVec3>,
    /// The cells of the pile, in the order it grows.
    stack: Vec<IVec3>,
    /// How many blocks of the pile are in the world.
    pub(crate) shown: usize,
    /// When its land was last loaded, if it isn't now.
    pub(crate) left: Option<f64>,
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

/// How many blocks of branches so many beavers usually have at a time of year, if there's room for so many.
fn usual_pile(time: f64, residents: usize, room: usize) -> f32 {
    let full = (residents as f32 * STORES).min(room as f32);
    let day = time.rem_euclid(YEAR);
    match season(time) {
        Season::Autumn => full * ((day - AUTUMN) / (WINTER - AUTUMN)) as f32,
        Season::Winter => full * ((SPRING - day) / (SPRING - WINTER)) as f32,
        _ => 0.0,
    }
}

/// What a pile became while its land wasn't loaded, from one time to another: so many beavers added to it and ate from it as
/// they usually do. If there was less than usual, they made up for it in autumn, as fast as they do. What's left after a
/// winter rots.
fn caught_up(pile: f32, (from, to): (f64, f64), residents: usize, room: usize) -> f32 {
    let usual = |time| usual_pile(time, residents, room);
    let year = from.div_euclid(YEAR) * YEAR;
    if year != to.div_euclid(YEAR) * YEAR {
        return usual(to);
    }
    // The part of autumn that passed.
    let (began, ended) = (from.max(year + AUTUMN), to.min(year + WINTER));
    let (mut pile, mut from) = (pile, from);
    if began < ended {
        let brought = STOCKS * ((ended - began) / DAY) as f32;
        (pile, from) = (pile.max(usual(ended).min(pile + brought)), ended);
    }
    (pile + usual(to) - usual(from)).clamp(0.0, room as f32)
}

impl Lodge {
    pub(crate) fn new(middle: IVec3, out: IVec3) -> Self {
        Self {
            middle,
            out,
            pile: 0.0,
            dry: false,
            residents: 0,
            trees: Vec::new(),
            stack: Vec::new(),
            shown: 0,
            left: None,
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

    /// The trees around it that still stand, those they'd fell first in front.
    fn standing(&self, world: &World) -> impl Iterator<Item = Tree> {
        self.trees.iter().filter_map(|p| world.tree_in(p.x, p.z)).filter(|tree| world.stands(tree))
    }

    /// Whether its land is loaded.
    fn is_here(&self) -> bool {
        self.left.is_none()
    }

    /// Whether they need more branches before winter.
    pub(crate) fn lacks_branches(&self, time: f64) -> bool {
        let day = time.rem_euclid(YEAR);
        (AUTUMN - DAY..WINTER).contains(&day)
            && self.residents > 0
            && self.pile < (self.residents as f32 * STORES).min(self.stack.len() as f32)
    }

    /// The chunks that those are in that it's made of.
    pub(crate) fn chunks(&self) -> impl Iterator<Item = ChunkPos> {
        let sides = [-4, 4];
        let corners = sides.into_iter().flat_map(move |x| sides.map(|z| (x, z)));
        corners.map(|(x, z)| ChunkPos::of_block(self.middle.x + x, self.middle.z + z))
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
    /// Its `tag`.
    beaver: u32,
    /// Where it was when it began.
    pos: Flat,
    /// How many of `PLACES` it looked at.
    looked_at: usize,
    /// The trees there, as it takes long to look at those again and again.
    known: Known,
}

impl Search {
    fn new(beaver: u32, pos: Flat) -> Self {
        Self { beaver, pos, looked_at: 0, known: Known::default() }
    }

    /// Whether it's of this one, which still lives about where it was. If it's elsewhere, it begins anew from there.
    fn is_for(&self, animal: &Animal) -> bool {
        let is_there = animal.pos.xz().distance(self.pos) < LOOKS as f32 / 2.0;
        animal.tag() == self.beaver && is_there && animal.bound.is_none() && !animal.is_dead()
    }
}

/// Beavers' colonies.
#[derive(Default)]
pub struct Lodges {
    pub all: Vec<Lodge>,
    /// Beavers that look for a place for one. The first in line goes on until it's done.
    pub(crate) searches: VecDeque<Search>,
    /// When beavers that found no place, or have one, look again, by their tags.
    look_again: HashMap<u32, f64>,
    /// Those that need more branches, and are yet to see to it.
    lacking: Vec<IVec3>,
}

impl Lodges {
    /// The lodge where a beaver here lives.
    pub(crate) fn home(&self, pos: Flat) -> Option<usize> {
        let near = (0..self.all.len()).filter(|&i| !self.all[i].dry && self.all[i].is_home(pos));
        near.min_by(|&a, &b| self.all[a].xz().distance(pos).total_cmp(&self.all[b].xz().distance(pos)))
    }

    /// Land has changed in a chunk: there may be no water for one anymore, or again.
    pub(crate) fn notice_edit(&mut self, land: &Land, pos: ChunkPos) {
        let middle = IVec2::new(pos.x, pos.z) * SIZE + SIZE / 2;
        for lodge in
            self.all.iter_mut().filter(|l| l.is_here() && l.xz().distance(middle.as_vec2()) < 2.0 * SIZE as f32)
        {
            lodge.look_at_water(land);
        }
    }

    /// Find out who needs more branches, to `stock` them.
    pub(crate) fn lack(&mut self, time: f64) {
        let lacking =
            self.all.iter().filter(|lodge| lodge.is_here() && lodge.lacks_branches(time)).map(|lodge| lodge.middle);
        self.lacking = lacking.collect();
    }

    /// Branches left over from winter rot.
    pub(crate) fn rot(&mut self, time: f64) {
        let day = time.rem_euclid(YEAR);
        if !(DAY..=SPRING + DAY).contains(&day) {
            self.all.iter_mut().filter(|l| l.is_here()).for_each(|lodge| lodge.pile = 0.0);
        }
    }

    /// A beaver brought a log to a lodge's pile. If that isn't loaded, it's part of what `caught_up` adds.
    pub(crate) fn store_log(&mut self, i: usize) {
        if self.all[i].is_here() {
            self.all[i].pile += LOG_GIVES;
        }
    }

    pub(crate) fn eat(&mut self, i: usize, wanted: f32) -> f32 {
        let lodge = &mut self.all[i];
        if !lodge.is_here() {
            // The same: `caught_up` takes that off.
            return wanted;
        }
        let eaten = wanted.min(lodge.pile * BRANCHES_FEED);
        lodge.pile -= eaten / BRANCHES_FEED;
        eaten
    }
}

/// The same for a new lodge, which isn't built over what somebody made or planted.
fn makes_room(here: Block, work: Block) -> bool {
    !is_work(here) && (here == work || gives_way(here, work))
}

/// Whether a player isn't so close that what turns up or goes would be right by them.
fn is_unseen(p: IVec3, players: &Crowd) -> bool {
    players.distance(Flat::from(p.as_vec3().xz())) >= TURNS_UP
}

/// Whether beavers' work can be where this is.
fn gives_way(here: Block, work: Block) -> bool {
    let tree = here.is_leaves() || here.is_log();
    match work {
        // It may have snowed where a room is to be.
        Block::Air => tree || here.is_plant() || here.is_ice() || here.is_snow(),
        Block::Stump => here.is_log(),
        Block::Water => here == Block::Branches,
        _ => !here.is_solid() || here.is_leaves() || here.is_ice() || here.is_snow(),
    }
}

impl World {
    /// Beavers change a block, if their work can be there.
    fn rework(&mut self, p: IVec3, block: Block) {
        let pos = ChunkPos::of_block(p.x, p.z);
        let Some(here) = self.at(p).filter(|&b| gives_way(b, block)) else { return };
        self.break_up(p, here);
        let (x, z) = in_chunk(p.x, p.z);
        let Some(chunk) = self.chunk_mut(pos) else { return };
        chunk.set(x, p.y, z, block);
        chunk.drop_reeds_top(x, p.y, z);
        let mut above = p + IVec3::Y;
        while block != Block::Lodge && here != Block::Branches && chunk.get(x, above.y, z).is_snow() {
            chunk.set(x, above.y, z, Block::Air);
            above.y += 1;
        }
        self.unsurveyed.insert(pos);
        self.chunks.note_change(pos, here, block);
        self.tread(p, here, block);
        self.log_change(p, here.lit_differently(block));
        self.touch_water(p, Some(here), block);
    }

    /// Whether all land within so many chunks of a column is loaded, as it is by now.
    fn has_land_around(&self, p: IVec2, chunks: i32) -> bool {
        let pos = ChunkPos::of_block(p.x, p.y);
        // For most, that's enough to know.
        self.is_snowed(pos) && pos.within(chunks).into_iter().all(|pos| self.is_snowed(pos))
    }

    /// Beavers build a lodge, and it's as if they had long lived there, but for trees right by a player. Returns whether
    /// nothing was in its way.
    fn build_lodge(&mut self, lodge: &mut Lodge, residents: usize, players: &Crowd) -> bool {
        let blocks = lodge.blocks(&self.land);
        if !blocks.iter().all(|&(p, block)| self.at(p).is_some_and(|here| makes_room(here, block))) {
            return false;
        }
        blocks.into_iter().for_each(|(p, block)| self.rework(p, block));
        let luck = place_hash01(self.seed() ^ 0xBEA, lodge.middle.x, lodge.middle.z);
        // Some are left.
        let count = (3 + (luck * 6.0) as usize).min(lodge.trees.len() / 2);
        let trees: Vec<_> = lodge.standing(self).filter(|t| is_unseen(t.foot(), players)).take(count).collect();
        trees.iter().for_each(|tree| self.fell(tree));
        lodge.residents = residents;
        lodge.pile = usual_pile(self.time, residents, lodge.stack.len());
        self.show_pile(lodge);
        true
    }

    /// Have as many branches be in the world as there are on a lodge's pile.
    fn show_pile(&mut self, lodge: &mut Lodge) {
        let (before, now) = (lodge.shown, lodge.stacked());
        for (i, &p) in lodge.stack.iter().enumerate().take(now.max(before)).skip(now.min(before)) {
            self.rework(p, if i < now { Block::Branches } else { Block::Water });
        }
        lodge.shown = now;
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

    /// How many beavers live where a lodge is, or would be.
    fn beavers_by(&self, lodge: &Lodge) -> usize {
        self.animals.living().filter(|a| a.kind.has_lodge() && lodge.is_home(a.pos.xz())).count()
    }

    /// Beavers without a lodge near them look for a place for one, unless they're on their way elsewhere, or had one just now
    /// or found none.
    fn settle_beavers(&mut self) {
        let time = self.time;
        let Animals { all, tags, ecology: Ecology { lodges, .. }, .. } = &mut self.animals;
        lodges.look_again.retain(|_, again| (time..=time + LOOKS_AGAIN).contains(again));
        for beaver in all.iter_mut().filter(|a| a.kind.has_lodge() && !a.is_dead()) {
            beaver.tag_from(tags);
            let (tag, pos) = (beaver.tag(), beaver.pos.xz());
            let waits = lodges.look_again.contains_key(&tag) || lodges.searches.iter().any(|s| s.beaver == tag);
            if lodges.home(pos).is_some() {
                lodges.look_again.insert(tag, time + LOOKS_AGAIN);
            } else if !waits && beaver.bound.is_none() {
                lodges.searches.push_back(Search::new(tag, pos));
            }
        }
    }

    /// Go on with that for a tick, or until all are done where only animals live on: see `alone`.
    pub(crate) fn look_for_lodges(&mut self) {
        let all = self.animals.ecology.lodges.searches.len() * PLACES.len();
        for _ in 0..if self.animals.alone { all } else { 1 } {
            self.look_for_lodge();
        }
    }

    /// Let the next beaver without a lodge look for a bit, and build one if it finds a place, but not right by a player. It
    /// waits until all land is loaded that it looks at.
    fn look_for_lodge(&mut self) {
        if self.animals.are_aside() {
            // It's to be known how many live there.
            return;
        }
        let lodges = &mut self.animals.ecology.lodges;
        let Some(mut search) = lodges.searches.pop_front() else { return };
        let from = search.pos.floor().as_ivec2();
        let all = &self.animals.all;
        if lodges.home(search.pos).is_some() || !all.iter().any(|a| search.is_for(a)) {
            return;
        }
        if !self.world.has_land_around(from, LOOKS_IN) {
            return lodges.searches.push_back(search);
        }
        let players = self.whereabouts();
        let land = self.world.land.clone();
        let boats = self.boats.iter().map(|b| b.pos.xz());
        let left: Vec<Flat> = boats.chain(self.sleds.iter().map(|s| s.pos.xz())).collect();
        for &d in PLACES.iter().skip(search.looked_at).take(LOOKS_AT) {
            search.looked_at += 1;
            let p = from + d;
            let far = |l: &Lodge| l.dry || l.xz().distance(p.as_vec2()) > APART;
            let suits = left.iter().all(|at| at.distance(p.as_vec2()) >= CLEAR)
                && players.distance(p.as_vec2().into()) >= TURNS_UP
                && self.animals.ecology.lodges.all.iter().all(far);
            let Some(fits) = suits.then(|| Lodge::fits(&land, p.x, p.y)).flatten() else { continue };
            if let Some(mut lodge) = Lodge::at(&land, fits, &mut search.known) {
                let residents = self.beavers_by(&lodge);
                if self.world.build_lodge(&mut lodge, residents, &players) {
                    self.animals.ecology.lodges.all.push(lodge);
                    return;
                }
            }
            // Looking at trees is the slowest.
            break;
        }
        let lodges = &mut self.animals.ecology.lodges;
        if search.looked_at < PLACES.len() {
            lodges.searches.push_front(search);
        } else {
            lodges.look_again.insert(search.beaver, self.time + LOOKS_AGAIN);
        }
    }

    /// The land of a lodge was loaded again: what's on its pile by now.
    fn come_back_to(&mut self, i: usize, left: f64) {
        let residents = self.beavers_by(&self.animals.ecology.lodges.all[i]);
        let lodge = &mut self.animals.ecology.lodges.all[i];
        lodge.look_around(&self.world.land);
        (lodge.left, lodge.residents) = (None, residents);
        lodge.pile = caught_up(lodge.pile, (left, self.time), residents, lodge.stack.len());
    }

    /// One that needs more branches and that no player sees gets some of a tree nearby. Where none are left, they gather
    /// twigs.
    fn stock(&mut self, middle: IVec3, players: &Crowd) {
        let ecology = &mut self.animals.ecology;
        let Some(lodge) = ecology.lodges.all.iter_mut().find(|l| l.middle == middle) else { return };
        let tree = lodge.standing(&self.world).next();
        match tree {
            None => lodge.pile += TWIGS,
            Some(tree) if players.distance(lodge.xz()) > UNSEEN && ecology.random.next() <= FELLS_ONE => {
                self.world.fell(&tree);
                lodge.pile += TREE_GIVES;
            }
            Some(_) => {}
        }
    }

    /// The branches that the player took are gone.
    fn check_pile(&mut self, i: usize) {
        let lodge = &mut self.animals.ecology.lodges.all[i];
        let missing = |p: &&IVec3| self.world.at(**p).is_some_and(|b| b != Block::Branches);
        // What was only just brought isn't there yet.
        let there = lodge.stacked().min(lodge.shown);
        let taken = lodge.stack.iter().take(there).filter(missing).count();
        lodge.pile = (lodge.pile - taken as f32).max(0.0);
        if taken > 0 {
            // What's left lies at the bottom.
            let left = lodge.stacked();
            for (n, &p) in lodge.stack.iter().enumerate().take(lodge.shown) {
                self.world.rework(p, if n < left { Block::Branches } else { Block::Water });
            }
            lodge.shown = left;
        }
    }

    /// See to the lodges on loaded land.
    pub(crate) fn tick_lodges(&mut self) {
        let players = self.whereabouts();
        for i in 0..self.animals.ecology.lodges.all.len() {
            let lodge = &mut self.animals.ecology.lodges.all[i];
            let is_loaded = self.world.has_land_around(lodge.middle.xz(), REACHES);
            match (is_loaded, lodge.left) {
                (true, Some(left)) => self.come_back_to(i, left),
                (false, None) => lodge.left = Some(self.time),
                _ => {}
            }
            if is_loaded && players.distance(self.animals.ecology.lodges.all[i].xz()) < 24.0 {
                self.check_pile(i);
            }
        }
        for middle in std::mem::take(&mut self.animals.ecology.lodges.lacking) {
            self.stock(middle, &players);
        }
        for lodge in self.animals.ecology.lodges.all.iter_mut().filter(|l| l.is_here()) {
            self.world.show_pile(lodge);
        }
        self.settle_beavers();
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
            animal.fear -= animal.since_it_decided();
        }
        if self.tick_den(animal) {
            animal.felling = None;
            return;
        }
        if self.animals.ecology.lodges.home(animal.pos.xz()).is_none() {
            // There's no pile for it anymore.
            self.drop_log(animal);
        }
        animal.until_fell -= animal.since_it_decided();
        self.tick_among(animal, threats, felling);
        if animal.doing != Some(Doing::FellsTree) {
            animal.felling = None;
        }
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
    pub(crate) fn go_home(&mut self, animal: &mut Animal) -> Option<Vec3> {
        let i = self.animals.ecology.lodges.home(animal.pos.xz())?;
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
    pub(crate) fn fell_for(&mut self, animal: &mut Animal, taken: &[IVec3]) -> Option<Vec3> {
        let i = self.animals.ecology.lodges.home(animal.pos.xz())?;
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
            if self.ticks % PICKS_UP > animal.went_on() {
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

    /// On the shore of a lake.
    fn shore() -> Flat {
        Vec2::new(made::LAKES as f32 / 2.0 + made::LAKE - 4.0, made::LAKES as f32 / 2.0).into()
    }

    fn load(sim: &mut Sim, chunks: i32) {
        for pos in ChunkPos::of_block(shore().floor().x as i32, shore().floor().y as i32).within(chunks) {
            sim.world.prepare(pos.x * SIZE, pos.z * SIZE);
        }
    }

    /// The land around the lake is loaded at some time, with the player far off and so many beavers.
    fn lake(day: f64, beavers: usize) -> Sim {
        let mut sim = made::sim(1, 3);
        sim.time = day * DAY;
        sim.world.time = sim.time;
        load(&mut sim, LOOKS_IN);
        for i in 0..beavers {
            sim.animals.all.push(Animal::at(Kind::Beaver, shore().with_y(65.0)));
            sim.animals.tagged(i);
        }
        settle(&mut sim);
        sim
    }

    /// Let all beavers have lodges that find a place for one.
    fn settle(sim: &mut Sim) {
        sim.tick_lodges();
        for _ in 0..PLACES.len() {
            sim.look_for_lodge();
        }
    }

    fn lodges(sim: &mut Sim) -> &mut Vec<Lodge> {
        &mut sim.animals.ecology.lodges.all
    }

    fn branches(sim: &Sim) -> usize {
        let lodge = &sim.animals.ecology.lodges.all[0];
        lodge.stack.iter().filter(|p| sim.world.at(**p) == Some(Block::Branches)).count()
    }

    #[test]
    fn beavers_that_become_real_have_a_lodge_as_if_they_had_long_lived_there() {
        assert!(lodges(&mut lake(12.5, 0)).is_empty(), "nobody lives there");
        let sim = lake(12.5, 3);
        let [lodge] = &sim.animals.ecology.lodges.all[..] else { panic!("they share one") };
        let (middle, pile) = (lodge.middle, lodge.stacked());
        let stumps = lodge.trees.iter().filter(|p| sim.world.at(**p) == Some(Block::Stump)).count();
        assert!(sim.is_open(lodge) && sim.world.at(middle + IVec3::Y * 2) == Some(Block::Lodge));
        assert_eq!(lodge.residents, 3, "they fell trees right away if they need to");
        assert!(stumps >= 3 && pile > 0 && branches(&sim) == pile, "{stumps} stumps, {pile} branches");
    }

    #[test]
    fn a_lodge_waits_for_its_land_and_no_more_is_loaded_for_it() {
        let mut sim = made::sim(1, 3);
        load(&mut sim, 1);
        sim.animals.all.push(Animal::at(Kind::Beaver, shore().with_y(65.0)));
        sim.animals.tagged(0);
        let count = |sim: &Sim| sim.world.chunks.loaded().count();
        let before = count(&sim);
        settle(&mut sim);
        assert!(lodges(&mut sim).is_empty() && count(&sim) == before);
        load(&mut sim, LOOKS_IN);
        settle(&mut sim);
        assert_eq!(lodges(&mut sim).len(), 1);
    }

    #[test]
    fn beavers_that_lost_their_lodge_look_for_another_after_a_while() {
        let mut sim = lake(1.5, 1);
        sim.tick_lodges();
        lodges(&mut sim).clear();
        settle(&mut sim);
        assert!(lodges(&mut sim).is_empty(), "or one that only walks by leaves many behind");
        sim.time += 1.1 * LOOKS_AGAIN;
        settle(&mut sim);
        assert_eq!(lodges(&mut sim).len(), 1);
    }

    #[test]
    fn only_one_that_still_lives_there_gets_a_lodge() {
        let mut beaver = Animal::at(Kind::Beaver, shore().with_y(65.0));
        beaver.tag_from(&mut 6);
        let search = Search::new(7, shore());
        assert!(search.is_for(&beaver) && !Search::new(8, shore()).is_for(&beaver));
        let changed = |change: fn(&mut Animal)| {
            let mut beaver = beaver.clone();
            change(&mut beaver);
            search.is_for(&beaver)
        };
        assert!(!changed(|a| a.health = 0.0), "it's dead");
        assert!(!changed(|a| a.bound = Some(shore())), "it's on its way elsewhere");
        assert!(!changed(|a| a.pos = Vec3::ZERO.into()), "it's elsewhere");
    }

    #[test]
    fn a_pile_that_is_not_loaded_only_changes_once_it_is() {
        let mut sim = lake(12.5, 1);
        let lodges = &mut sim.animals.ecology.lodges;
        let pile = lodges.all[0].pile;
        lodges.all[0].left = Some(0.0);
        lodges.store_log(0);
        assert_eq!((lodges.eat(0, 100.0), lodges.all[0].pile), (100.0, pile));
        lodges.all[0].left = None;
        assert!(lodges.eat(0, 100.0) == 100.0 && lodges.all[0].pile < pile);
    }

    #[test]
    fn a_pile_is_as_big_as_if_they_had_been_there_once_its_land_is_loaded_again() {
        let day = |day: f64| day * DAY;
        let after = |pile, from, to, residents| caught_up(pile, (day(from), day(to)), residents, BIGGEST_PILE);
        let (autumn, winter) = (AUTUMN / DAY, WINTER / DAY);
        let full = 2.0 * STORES;
        assert_eq!(after(0.0, 1.0, winter, 2), full);
        assert_eq!(after(1.0, autumn, autumn, 2), 1.0, "it's as it was left");
        assert_eq!(after(1.0, autumn, winter, 0), 1.0, "nobody added to it");
        let (early, late) = (after(full, winter, winter + 1.0, 2), after(full, winter, winter + 3.0, 2));
        assert!(full > early && early > late && late > 0.0, "{early} {late}");
        // A player took all of it in autumn.
        assert_eq!(after(0.0, winter - 1.0, winter, 2), full);
        assert!((0.1..1.0).contains(&after(0.0, winter - 0.03, winter, 2)), "there was hardly time to make up for it");
        assert_eq!(after(0.0, winter - 1.0, winter + 1.0, 2), early);
        assert_eq!(after(0.0, winter, winter + 1.0, 2), 0.0, "not in winter");
        let year = YEAR / DAY;
        assert_eq!(after(full, winter, year + 2.0, 2), 0.0, "it rots");
        assert_eq!(after(0.0, winter, year + winter, 2), full, "a year passed");
        assert_eq!(after(0.0, 1.0, winter, 100), BIGGEST_PILE as f32);
    }

    #[test]
    fn nothing_happens_to_a_lodge_until_its_land_is_loaded_again() {
        let mut sim = lake(12.5, 3);
        let middle = lodges(&mut sim)[0].middle;
        let (pos, before) = (ChunkPos::of_block(middle.x, middle.z), branches(&sim));
        sim.world.fall_behind(pos);
        sim.tick_lodges();
        // It's summer.
        sim.time += 13.0 * DAY;
        sim.world.time = sim.time;
        sim.animals.ecology.lodges.rot(sim.time);
        sim.tick_lodges();
        assert!(before > 0 && branches(&sim) == before);
        sim.world.catch_up(&[pos]);
        sim.tick_lodges();
        assert_eq!((branches(&sim), lodges(&mut sim).len()), (0, 1));
    }

    #[test]
    fn beavers_live_where_there_is_water_now() {
        let mut sim = lake(1.5, 1);
        let land = sim.world.land.clone();
        let pos = lodges(&mut sim)[0].xz();
        let mut known = 0;
        land.edits(&mut known);
        let mut fill = |sim: &mut Sim, block: Block| {
            let middle = pos.floor().as_ivec2();
            for (x, z) in (-60..=60).flat_map(|x| (-60..=60).map(move |z| (middle.x + x, middle.y + z))) {
                if land.terrain.is_wet(x, z) {
                    sim.world.set(IVec3::new(x, land.terrain.level(x, z), z), block);
                }
            }
            sim.world.survey(usize::MAX);
            let lodges = &mut sim.animals.ecology.lodges;
            land.edits(&mut known).into_iter().for_each(|edit| lodges.notice_edit(&land, edit));
        };
        fill(&mut sim, Block::Dirt);
        assert!(sim.animals.ecology.lodges.home(pos).is_none());
        fill(&mut sim, Block::Water);
        assert!(sim.animals.ecology.lodges.home(pos).is_some());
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
        let mut sim = lake(1.5, 1);
        let land = sim.world.land.clone();
        let mut lodge = lodges(&mut sim).pop().unwrap();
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
    fn no_lodge_is_built_over_what_somebody_made() {
        for block in [Block::Torch, Block::Planks] {
            assert!(!makes_room(block, Block::Lodge) && !makes_room(block, Block::Air), "{block:?}");
        }
        assert!([Block::Air, Block::Water, Block::Snow, Block::Lodge].iter().all(|b| makes_room(*b, Block::Lodge)));
    }

    #[test]
    fn there_is_no_snow_or_ice_in_the_room_of_a_new_lodge() {
        for block in [Block::Snow, Block::Snow5, Block::ThickIce, Block::BirchLog] {
            assert!(gives_way(block, Block::Air) && !gives_way(Block::Stone, Block::Air), "{block:?}");
        }
    }

    /// A lodge at a lake in deep winter that nobody lives in anymore, with its way in and out.
    fn in_winter() -> (Sim, [IVec3; 2]) {
        let mut sim = lake(14.5, 1);
        sim.animals.all.clear();
        let holes = lodges(&mut sim)[0].holes();
        holes.iter().for_each(|&p| sim.world.freeze(p, Block::Ice));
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
    fn trees_right_by_a_player_do_not_go_as_a_lodge_turns_up() {
        let tree = IVec3::new(100, 70, 100);
        let from = |away: f32| Crowd::from(Vec2::new(100.0 + away, 100.0));
        assert!(!is_unseen(tree, &from(TURNS_UP - 1.0)) && is_unseen(tree, &from(TURNS_UP + 1.0)));
    }

    #[test]
    fn lodges_do_not_turn_up_right_by_a_player() {
        let mut sim = lake(1.5, 1);
        let first = lodges(&mut sim).pop().unwrap();
        sim.player.pos = first.xz().with_y(66.0);
        sim.animals.ecology.lodges.look_again.clear();
        settle(&mut sim);
        assert!(lodges(&mut sim).iter().all(|l| l.xz().distance(first.xz()) >= TURNS_UP));
    }

    #[test]
    fn a_pile_grows_by_a_player_and_shrinks_by_what_they_take() {
        let mut sim = lake(1.5, 1);
        let (middle, first) = (lodges(&mut sim)[0].middle, lodges(&mut sim)[0].stack[0]);
        sim.player.pos = Point::from(middle.as_vec3() + Vec3::Y * 4.0);
        for pile in [0.0, 0.75, 1.5] {
            sim.animals.ecology.lodges.all[0].pile = pile;
            sim.tick_lodges();
            assert_eq!(sim.animals.ecology.lodges.all[0].pile, pile);
            assert_eq!(sim.world.at(first) == Some(Block::Branches), pile > 0.0);
        }
        sim.world.set(first, Block::Water);
        sim.tick_lodges();
        assert_eq!(sim.animals.ecology.lodges.all[0].pile, 0.5);
    }
}
