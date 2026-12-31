//! Beavers' lodges: heaps of sticks and mud in the water, with a dry room that's only reached from underwater. Around
//! them are the stumps of trees that they felled, and in front, underwater, a pile of branches to eat when they find too little.
//!
//! Beavers only do anything on loaded land. Elsewhere they're numbers, and lodges and trees stay as they are. As land
//! loads, all is as if they had lived there meanwhile. The land decides where lodges go: a square of it has one place for
//! one at most, and if beavers live there as it loads, there's a lodge that looks long lived in. `World::fell_shares` fells
//! the trees that they ate.
//!
//! Those that settle near such a place on loaded land build one there: they fell trees, carry the logs there one by one, and
//! it grows with each.
//!
//! What's on a pile is the blocks of branches that are in the world: a log adds one, and a meal takes one. While its land
//! isn't loaded, they're part of the number that beavers of its region banked, and what's still in the world there counts for
//! nothing: see `regions::bank`. Real beavers near the edge of loaded land, whose lodge isn't there yet, eat from that number.
//! Those without a lodge have neither.

use crate::animals::{Animal, Doing, Kind, RESTLESS, TURNS_UP};
use crate::block::is_work;
use crate::body::GAP;
use crate::burrows::toward;
use crate::chunk::{SIZE, in_chunk};
use crate::digging::Dug;
use crate::drops::Drop;
use crate::eating::eat_from_bank;
use crate::ecology::HUNGRY;
use crate::food::Batch;
use crate::generate::{Species, TREE_CELL, Tree};
use crate::hash::{HashMap, HashSet};
use crate::noise::{hash01, place_hash, place_hash01};
use crate::paths::{self, Aim, Through};
use crate::players::Crowd;
use crate::ranks::Sorts;
use crate::regions::bank::{BRANCHES_FEED, STORES};
use crate::senses::Creature;
use crate::torus::settle_chunk;
use crate::turn::AllOthers;
use crate::{
    Block, Boat, ChunkPos, DAY, FLAT_SIDES, Flat, Item, Land, Players, Point, Setting, Sim, Sled, Sound, TICK, Turn,
    World, fish, heading,
};
use glam::{IVec2, IVec3, Vec3, Vec3Swizzles};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

/// How far from a lodge its beavers live, and how far apart lodges are at least, in blocks.
pub(crate) const HOME: f32 = 48.0;

/// How many chunks wide a square is that has one lodge at most, and how far around its middle land has to be loaded to know:
/// that around a lodge anywhere in it.
const SQUARE: i32 = 4;
const SQUARE_REACHES: i32 = 6;
const _: () = assert!(crate::torus::AROUND % (SQUARE * SIZE) == 0);
/// How far around a lodge its beavers live and fell trees, in chunks: as far as `HOME`.
const REACHES: i32 = 3;
/// How far from its middle no boat or sled may be, in blocks: one would be stuck in it.
const CLEAR: f32 = 9.0;
/// How far from a lodge they fell trees, and from water, in blocks.
const FELLS: i32 = 32;
const FROM_WATER: i32 = 12;
/// They go no farther than this for a tree, counting how much they dislike it.
const BOTHERS: f32 = 40.0;
/// How many trees they like there have to be around a new lodge.
const ENOUGH_TREES: usize = 6;
/// How many blocks of a lodge beavers make of a log, with mud and sticks: all of it takes about 13 logs, which even a lake
/// with few trees has. And how many they build in a day while nobody sees it.
const LOG_BUILDS: usize = 16;
const BUILT_IN_A_DAY: f64 = 410.0;
/// How close to a block that they add nothing that moves may be, in blocks.
const BUILDS_FROM: f32 = 2.0;
/// The most blocks that a pile is.
const BIGGEST_PILE: usize = 14;
/// How far out the way into a lodge starts.
const OUTSIDE: i32 = 6;
/// How fast beavers swim through it, and when they're scared.
const SWIMS: f32 = 1.8;
const DARTS: f32 = 4.0;
/// Seconds that they stay by the pile to eat, and in between: the least and the most.
const EATS: f32 = 5.0;
const RESTS: (f32, f32) = (40.0, 120.0);
/// How far from the middle of a tree they gnaw at it, in blocks, and seconds between two.
const GNAWS_FROM: f32 = 1.4;
/// How much fuller it is once it gnawed through a trunk, 0 to 1.
pub(crate) const GNAWED: f32 = 0.2;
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
    /// Whether it's yet to be built, or only partly. Until then, nobody can be in it, and it has no pile.
    pub unfinished: bool,
    /// Whether its water is gone, so that nobody lives here.
    pub(crate) dry: bool,
    /// How many live here.
    pub(crate) residents: usize,
    /// Those they might fell, best first: the bottoms of their trunks.
    trees: Vec<IVec3>,
    /// The cells of the pile, in the order it grows.
    stack: Vec<IVec3>,
    /// When its land was last loaded, if it isn't now. Then the region has what's on its pile.
    pub(crate) left: Option<f64>,
}

/// How much farther they'd go for a tree they like best.
fn dislikes(species: Species) -> f32 {
    match species {
        Species::Birch | Species::YoungBirch => 0.0,
        Species::Larch | Species::YoungLarch => 8.0,
        Species::YoungSpruce | Species::BogSpruce => 18.0,
        Species::Spruce | Species::Pine | Species::YoungPine => 30.0,
        // Giants are too thick for them.
        Species::Dead | Species::GiantPine | Species::GiantLarch => f32::INFINITY,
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
    trees.sort_by_rank(|a| a.0);
    trees.into_iter().map(|t| t.1).collect()
}

/// How many blocks of a lodge they build from one time to another while nobody sees it.
fn builds((from, to): (f64, f64)) -> usize {
    ((to - from).max(0.0) / DAY * BUILT_IN_A_DAY) as usize
}

/// How many blocks so many beavers want on a pile with room for so many.
fn full_pile(beavers: usize, room: usize) -> usize {
    ((beavers as f32 * STORES).ceil() as usize).min(room)
}

/// Whether a beaver that's this full eats a block of branches: once there's room for all of it, so that none is wasted. That
/// takes days without finding enough.
fn eats_from_pile(food: f32) -> bool {
    food + Kind::Beaver.filled_by(BRANCHES_FEED) <= 1.0
}

impl Lodge {
    pub(crate) fn new(middle: IVec3, out: IVec3) -> Self {
        Self {
            middle,
            out,
            unfinished: false,
            dry: false,
            residents: 0,
            trees: Vec::new(),
            stack: Vec::new(),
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

    fn square(&self) -> Square {
        square_of(ChunkPos::of_block(self.middle.x, self.middle.z))
    }

    /// Whether beavers here could live in it.
    pub(crate) fn is_home(&self, pos: Flat) -> bool {
        self.xz().distance(pos) < HOME
    }

    /// The trees around it that still stand, those they'd fell first in front. Not those that became giants since.
    fn standing(&self, world: &World) -> impl Iterator<Item = Tree> {
        self.trees
            .iter()
            .filter_map(|p| world.tree_in(p.x, p.z))
            .filter(|tree| !tree.species.is_giant() && world.stands(tree))
    }

    /// Whether all that it's made of is loaded right now, and its pile.
    fn is_loaded(&self, world: &World) -> bool {
        self.chunks().all(|pos| world.chunks.is_loaded(&pos)) && self.stack.iter().all(|p| world.at(*p).is_some())
    }

    /// Whether its land is loaded, and so what's on its pile is in the world.
    fn is_here(&self) -> bool {
        self.left.is_none()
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

/// A square of land, `SQUARE` chunks wide.
type Square = (i32, i32);

fn square_of(pos: ChunkPos) -> Square {
    let pos = settle_chunk(pos);
    (pos.x.div_euclid(SQUARE), pos.z.div_euclid(SQUARE))
}

fn middle_of((x, z): Square) -> IVec2 {
    (IVec2::new(x, z) * SQUARE + SQUARE / 2) * SIZE
}

/// The place for a lodge in a square, if there is one: the first that's good, in an order that's always the same there.
fn place_in(land: &Land, square: Square) -> Option<Lodge> {
    let far = SQUARE * SIZE / 4;
    let range = || (-far..far).map(|i| i * 2);
    let mut spots: Vec<_> = range().flat_map(|x| range().map(move |z| middle_of(square) + IVec2::new(x, z))).collect();
    spots.sort_by_rank(|p| place_hash(land.seed() ^ 0x10D6, p.x, p.y));
    let mut known = Known::default();
    let good = |p: IVec2| Lodge::at(land, Lodge::fits(land, p.x, p.y)?, &mut known);
    spots.into_iter().find_map(good)
}

/// Beavers' colonies.
#[derive(Default)]
pub struct Lodges {
    pub all: Vec<Lodge>,
    /// The squares whose land is loaded.
    squares: HashSet<Square>,
    /// Those of them where it's yet to be seen whether there's a lodge.
    unseen: VecDeque<Square>,
    /// The places for one in the others, where there's none.
    places: Vec<Lodge>,
}

impl Lodges {
    /// The lodge where a beaver here lives.
    pub(crate) fn home(&self, pos: Flat) -> Option<usize> {
        let near = (0..self.all.len()).filter(|&i| !self.all[i].dry && self.all[i].is_home(pos));
        // Rather one that's done.
        let rank = |i: usize| (self.all[i].unfinished, self.all[i].xz().distance(pos));
        near.min_by(|&a, &b| rank(a).0.cmp(&rank(b).0).then(rank(a).1.total_cmp(&rank(b).1)))
    }

    /// Whether a beaver here has no lodge, or lives in this one and not in another that's nearer.
    fn could_live_in(&self, lodge: &Lodge, pos: Flat) -> bool {
        !lodge.dry && lodge.is_home(pos) && self.home(pos).is_none_or(|i| self.all[i].middle == lodge.middle)
    }

    /// Whether it's known of all land that a beaver here could live on whether there's a lodge.
    fn is_known_around(&self, at: Flat) -> bool {
        let (middle, reach) = (IVec2::new(at.x.floor() as i32, at.z.floor() as i32), HOME as i32);
        let corners = [-reach, reach].into_iter().flat_map(|x| [-reach, reach].map(|z| middle + IVec2::new(x, z)));
        corners.map(|p| square_of(ChunkPos::of_block(p.x, p.y))).all(|square| self.squares.contains(&square))
    }

    /// Whether there may be a new lodge: beavers live in no other so close, nor in one in the same square.
    fn is_apart(&self, new: &Lodge) -> bool {
        self.all.iter().all(|l| l.dry || !l.is_home(new.xz()) && l.square() != new.square())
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
}

/// The same for a new lodge, which isn't built over what somebody made or planted. Its walls go around trunks, stumps and
/// the bank.
fn makes_room(here: Block, work: Block) -> bool {
    !is_work(here) && (work == Block::Lodge || here == work || gives_way(here, work))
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

/// Whether branches can be on a pile where this is now, or are there already. What players put in the water stays.
fn takes_branches(here: Block) -> bool {
    here == Block::Branches || (gives_way(here, Block::Branches) && !is_work(here))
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
        self.chunks.survey_later(pos);
        self.chunks.note_change(pos, here, block);
        self.footing.block_changed(&self.chunks, p, here, block);
        self.log_change(p, here.lit_differently(block));
        self.touch_water(p, Some(here), block);
    }

    /// Whether all land within so many chunks of a column is loaded, as it is by now.
    fn has_land_around(&self, p: IVec2, chunks: i32) -> bool {
        let pos = ChunkPos::of_block(p.x, p.y);
        // For most, that's enough to know.
        self.is_snowed(pos) && pos.within(chunks).into_iter().all(|pos| self.is_snowed(pos))
    }

    /// Whether nothing is in the way of a new lodge.
    fn has_room_for(&self, lodge: &Lodge) -> bool {
        let blocks = lodge.blocks(&self.land);
        let is_free = |here: Block| !is_work(here) && (!here.is_solid() || here.is_ice());
        lodge.tunnel().iter().all(|p| self.at(*p).is_some_and(is_free))
            && blocks.iter().all(|&(p, block)| self.at(p).is_some_and(|here| makes_room(here, block)))
    }

    /// Beavers add so many blocks to a lodge that they build, from the bottom up, but not right by those that are here. It's
    /// done once all is there, but for what somebody's work is in the way of. Returns whether there was room for any.
    fn raise(&mut self, lodge: &mut Lodge, count: usize, around: &Crowd) -> bool {
        let mut left = count;
        let mut blocks = lodge.blocks(&self.land);
        if blocks.iter().any(|(p, _)| self.at(*p).is_none()) {
            // Not all of its land is loaded, so there's no telling what's missing.
            return false;
        }
        // From the sides, as it's hollow.
        blocks.sort_by_rank(|(p, _)| (p.y, -(*p - lodge.middle).with_y(0).length_squared()));
        lodge.unfinished = false;
        for (p, block) in blocks {
            if self.at(p).is_some_and(|here| here == block || is_work(here) || !gives_way(here, block)) {
                continue;
            }
            if left == 0 || around.distance(Flat::from(p.as_vec3().xz() + 0.5)) < BUILDS_FROM {
                lodge.unfinished = true;
                continue;
            }
            self.rework(p, block);
            left -= 1;
        }
        left < count
    }

    /// Beavers build a lodge, and it's as if they had long lived there, but for trees right by a player. Returns whether
    /// nothing was in its way.
    fn build_lodge(&mut self, lodge: &mut Lodge, residents: usize, players: &Crowd) -> bool {
        if !self.has_room_for(lodge) {
            return false;
        }
        let blocks = lodge.blocks(&self.land);
        // The snow that lay there lies on top of it.
        let mut tops: HashMap<(i32, i32), i32> = HashMap::default();
        for (p, _) in blocks.iter().filter(|b| b.1 == Block::Lodge) {
            let top = tops.entry((p.x, p.z)).or_insert(p.y);
            *top = p.y.max(*top);
        }
        let layers = |x: i32, z: i32| -> i32 {
            let cells = (lodge.middle.y - 1..lodge.middle.y + 8).filter_map(|y| self.snow_at(IVec3::new(x, y, z)));
            cells.map(|(layers, _)| i32::from(layers)).sum()
        };
        let snow: Vec<_> = tops.into_iter().map(|((x, z), y)| (IVec3::new(x, y, z), layers(x, z))).collect();
        blocks.into_iter().for_each(|(p, block)| self.rework(p, block));
        for (top, layers) in snow {
            if layers == 0 || self.at(top) != Some(Block::Lodge) {
                continue;
            }
            for up in 0..=layers / 8 {
                let p = top + IVec3::Y * (up + 1);
                if self.at(p).is_some_and(|b| b == Block::Air || b.is_snow()) {
                    self.set_layers(p, (layers - up * 8).min(8) as u8);
                }
            }
        }
        let luck = place_hash01(self.seed() ^ 0xBEA, lodge.middle.x, lodge.middle.z);
        // Some are left.
        let count = (3 + (luck * 6.0) as usize).min(lodge.trees.len() / 2);
        let trees: Vec<_> = lodge.standing(self).filter(|t| is_unseen(t.foot(), players)).take(count).collect();
        trees.iter().for_each(|tree| self.fell(tree));
        lodge.residents = residents;
        true
    }

    /// How many blocks of branches are on a lodge's pile. Its land may just have unloaded, but if that was noticed, its region
    /// has them.
    pub(crate) fn on_pile(&self, lodge: &Lodge) -> usize {
        let block = |p: IVec3| self.at(p).or_else(|| Some(self.chunks.blocks(&ChunkPos::of_block(p.x, p.z))?.at(p)));
        let is_there = |p: &&IVec3| block(**p) == Some(Block::Branches);
        if lodge.is_here() { lodge.stack.iter().filter(is_there).count() } else { 0 }
    }

    /// Where branches can be on a pile, from the bottom up, or are already.
    fn room_for_pile(&self, lodge: &Lodge) -> Vec<IVec3> {
        lodge.stack.iter().copied().filter(|&p| self.at(p).is_some_and(takes_branches)).collect()
    }

    /// Have so many blocks of branches be on a pile.
    fn lay(&mut self, lodge: &Lodge, blocks: usize) {
        for (i, p) in self.room_for_pile(lodge).into_iter().enumerate() {
            let block = if i < blocks { Block::Branches } else { Block::Water };
            if (self.at(p) == Some(Block::Branches)) != (i < blocks) {
                self.rework(p, block);
            }
        }
    }

    /// Beavers put a block on a pile. Returns whether there was room.
    fn add_to_pile(&mut self, lodge: &Lodge) -> bool {
        let free = self.room_for_pile(lodge).into_iter().find(|&p| self.at(p) != Some(Block::Branches));
        free.is_some_and(|p| {
            self.rework(p, Block::Branches);
            true
        })
    }

    /// Or take one off it. Returns whether there was one.
    pub(crate) fn take_from_pile(&mut self, lodge: &Lodge) -> bool {
        let last = lodge.stack.iter().rev().find(|p| self.at(**p) == Some(Block::Branches)).copied();
        last.is_some_and(|p| {
            self.rework(p, Block::Water);
            true
        })
    }

    /// Whether beavers need logs: to build their lodge, or for its pile.
    fn needs_logs(&self, lodge: &Lodge) -> bool {
        lodge.is_here()
            && (lodge.unfinished || self.on_pile(lodge) < full_pile(lodge.residents, self.room_for_pile(lodge).len()))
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
                    && !self.tree_at(p).is_some_and(|t| t.species.is_giant())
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

impl Turn<'_> {
    /// A beaver breaks the ice in a cell, if there is any. Returns whether there's none left: what carries something takes
    /// it a while.
    fn break_through(&mut self, animal: &mut Animal, p: IVec3) -> bool {
        match self.world.ice_in(p) {
            Some(Block::ThinIce) => {
                self.block_noise(Sound::Break, Block::ThinIce, p);
                self.world.break_ice(p);
                true
            }
            Some(_) => self.dig_ice(animal, p) == Dug::Through,
            _ => true,
        }
    }
}

/// Where all of these are, along x and z.
fn crowd<'a>(players: &Players, animals: impl Iterator<Item = &'a Animal>, boats: &[Boat], sleds: &[Sled]) -> Crowd {
    let mut all = players.whereabouts();
    all.0.extend(animals.map(|a| a.pos.xz()));
    // They're long.
    all.0.extend(boats.iter().flat_map(|b| (0..b.len()).map(|i| b.place(b.room_at(i, 0)).xz())));
    all.0.extend(sleds.iter().map(|s| s.pos.xz()));
    all
}

impl Sim {
    /// Beavers keep their ways in and out open.
    fn keep_open(&mut self) {
        let lodges = &self.animals.ecology.lodges;
        let beavers = self.entities.living().filter(|a| a.kind.has_lodge());
        let lived_in: HashSet<_> =
            beavers.filter_map(|a| lodges.home(a.pos.xz())).filter(|&i| !lodges.all[i].unfinished).collect();
        let holes: Vec<_> = lived_in.into_iter().flat_map(|i| lodges.all[i].holes()).collect();
        for p in holes {
            if self.world.ice_in(p).is_some() {
                self.world.open_ice(p);
            }
        }
    }
}

impl Setting {
    /// The lodge that a beaver brings logs to: the one that it felled a tree for, or picked one up for, or else its home.
    fn works_on(&self, animal: &Animal) -> Option<usize> {
        let lodges = &self.animals.ecology.lodges;
        let same = |l: &Lodge| !l.dry && Some(l.middle) == animal.works_on;
        lodges.all.iter().position(same).or_else(|| lodges.home(animal.pos.xz()))
    }
}

impl Sim {
    /// How many beavers live in a lodge, or would in a new one.
    fn beavers_by(&self, lodge: &Lodge) -> usize {
        let lodges = &self.animals.ecology.lodges;
        self.beavers().filter(|at| lodges.could_live_in(lodge, *at)).count()
    }

    /// See whether there's a lodge in the next square whose land was loaded.
    pub(crate) fn look_at_squares(&mut self) {
        // It's to be known how many live there.
        if !self.entities.are_aside()
            && !self.populations.are_yet_to_come()
            && let Some(square) = self.animals.ecology.lodges.unseen.pop_front()
        {
            self.look_at_square(square);
        }
    }

    /// So many beavers live at the place for a lodge in the square of a column, whose land is loaded just now, as far as the
    /// lodge needs it: for tests, which would otherwise wait for all of the square's.
    pub(crate) fn settle_beavers(&mut self, near: IVec2, count: usize) {
        // As a tick would.
        self.world.time = self.time;
        let square = square_of(ChunkPos::of_block(near.x, near.y));
        let place = place_in(&self.world.land, square).expect("there's a place").middle;
        for pos in ChunkPos::of_block(place.x, place.z).within(REACHES) {
            self.world.prepare(pos.x * SIZE, pos.z * SIZE);
        }
        let at = Point::from(place.as_vec3());
        self.entities.animals = (0..count).map(|_| Animal::at(Kind::Beaver, at)).collect();
        self.look_at_square(square);
        // No numbers have it.
        for lodge in &self.around.animals.ecology.lodges.all {
            let blocks = full_pile(lodge.residents, self.world.room_for_pile(lodge).len());
            self.around.world.lay(lodge, blocks);
        }
    }

    /// There's a lodge if beavers live where the place for one is, unless there's one near, or a player is or has been. If
    /// there's none, some can build one later.
    fn look_at_square(&mut self, square: Square) {
        let Some(mut lodge) = place_in(&self.world.land, square) else { return };
        let at = lodge.xz();
        let residents = self.beavers_by(&lodge);
        let players = self.entities.me.whereabouts();
        let mut left =
            self.entities.boats.iter().map(|b| b.pos.xz()).chain(self.entities.sleds.iter().map(|s| s.pos.xz()));
        let is_free = players.distance(at) >= TURNS_UP
            && left.all(|p| p.distance(at) >= CLEAR)
            && self.animals.ecology.lodges.is_apart(&lodge);
        let lived_in = residents > 0 && is_free && self.world.build_lodge(&mut lodge, residents, &players);
        let lodges = &mut self.animals.ecology.lodges;
        if !lived_in {
            lodges.places.push(lodge);
            return;
        }
        lodges.all.push(lodge);
        self.take_share(self.animals.ecology.lodges.all.len() - 1);
    }

    /// The land of a lodge just loaded: its beavers' share of what's banked in the region is on its pile from now on, in whole
    /// blocks, and nothing else is. If there are no numbers, it's as it was left.
    fn take_share(&mut self, i: usize) {
        let lodges = &self.animals.ecology.lodges;
        let lodge = &lodges.all[i];
        let Some(regions) = &self.populations.regions() else { return };
        let Some(region) = regions.bank_at(lodge.xz()) else { return };
        // Those with another pile have had their share.
        let has_pile = |l: &Lodge| l.is_here() && !l.unfinished;
        let shares = |at: &Flat| {
            let home = lodges.home(*at);
            home != Some(i) && !home.is_some_and(|i| has_pile(&lodges.all[i])) && regions.bank_at(*at) == Some(region)
        };
        let others = self.beavers().filter(shares).count();
        let (beavers, room) = (lodge.residents, self.world.room_for_pile(lodge).len());
        let blocks = self.populations.regions_mut().map_or(0, |r| r.take_from_bank(region, beavers, others, room));
        self.around.world.lay(&self.around.animals.ecology.lodges.all[i], blocks);
    }

    /// The land of a lodge isn't loaded anymore: what's on its pile goes to its region's bank.
    fn give_back(&mut self, i: usize) {
        let lodge = &mut self.around.animals.ecology.lodges.all[i];
        let blocks = self.around.world.on_pile(lodge);
        lodge.left = Some(self.around.time);
        self.bank_blocks(i, blocks);
    }
}

impl Setting {
    /// So many blocks go to the bank of a lodge's region.
    fn bank_blocks(&mut self, i: usize, blocks: usize) {
        let at = self.animals.ecology.lodges.all[i].xz();
        if let Some(regions) = self.populations.regions_mut()
            && let Some(region) = regions.bank_at(at)
        {
            regions.add_to_bank(region, blocks);
        }
    }
}

impl Sim {
    /// A beaver with a log for a lodge leaves loaded land. Nobody sees the log get there.
    pub(crate) fn bank_log(&mut self, i: usize) {
        let lodge = &self.around.animals.ecology.lodges.all[i];
        if !lodge.unfinished && !(lodge.is_here() && self.around.world.add_to_pile(lodge)) {
            self.bank_blocks(i, 1);
        }
    }

    /// The blocks on all piles that are loaded, by region.
    pub(crate) fn piles(&self) -> Vec<(usize, usize)> {
        let Some(regions) = self.populations.regions() else { return Vec::new() };
        let lodges = self.animals.ecology.lodges.all.iter().filter(|l| l.is_here());
        lodges.filter_map(|l| Some((regions.bank_at(l.xz())?, self.world.on_pile(l)))).collect()
    }

    /// Where all beavers are that are real, also those that are yet to have room.
    fn beavers(&self) -> impl Iterator<Item = Flat> {
        let living = self.entities.living().filter(|a| a.kind.has_lodge()).map(|a| a.pos.xz());
        living.chain(self.populations.waiting_for_room(Kind::Beaver))
    }

    /// Grown beavers without a lodge begin to build one if there's a place for it near them, unless they're on their way
    /// elsewhere.
    fn begin_lodges(&mut self) {
        let lodges = &mut self.around.animals.ecology.lodges;
        let is_homeless = |a: &&Animal| a.kind.has_lodge() && !a.is_dead() && !a.is_young() && a.bound.is_none();
        for beaver in self.entities.animals.iter().filter(is_homeless) {
            let at = beaver.pos.xz();
            if lodges.home(at).is_some() {
                continue;
            }
            let near = |l: &Lodge| l.is_home(at) && lodges.is_apart(l);
            if let Some(i) = lodges.places.iter().position(near) {
                // If something is in the way, it's looked at again once its land is.
                let mut lodge = lodges.places.swap_remove(i);
                lodge.look_at_water(&self.around.world.land);
                if !lodge.dry && self.around.world.has_room_for(&lodge) {
                    (lodge.unfinished, lodge.residents) = (true, 1);
                    lodges.all.push(lodge);
                }
            }
        }
    }

    /// All that moves about, which nothing is to be built into.
    fn those_around(&self) -> Crowd {
        // Those that doze are aside while everyone sleeps.
        let animals = self.entities.animals.iter().chain(&self.entities.aside);
        crowd(&self.entities.me, animals, &self.entities.boats, &self.entities.sleds)
    }

    /// Find out which squares have their land loaded by now.
    pub(crate) fn find_squares(&mut self) {
        let mut here: HashSet<_> = self.world.chunks.loaded().map(|pos| square_of(*pos)).collect();
        here.retain(|square| self.world.has_land_around(middle_of(*square), SQUARE_REACHES));
        let lodges = &mut self.animals.ecology.lodges;
        lodges.unseen.retain(|square| here.contains(square));
        let new: Vec<_> = here.difference(&lodges.squares).copied().collect();
        lodges.unseen.extend(new);
        let in_square = |l: &Lodge| square_of(ChunkPos::of_block(l.middle.x, l.middle.z));
        lodges.places.retain(|l| here.contains(&in_square(l)));
        lodges.squares = here;
        self.begin_lodges();
    }

    /// The land of a lodge was loaded again: how much of it is built, and what's on its pile by now.
    fn come_back_to(&mut self, i: usize, left: f64) {
        // Nobody lives there anymore if it's dry by now.
        self.around.animals.ecology.lodges.all[i].look_around(&self.around.world.land);
        let residents = self.beavers_by(&self.animals.ecology.lodges.all[i]);
        let around = self.those_around();
        let lodge = &mut self.around.animals.ecology.lodges.all[i];
        (lodge.left, lodge.residents) = (None, residents);
        // Not from nothing, if there's no wood.
        if lodge.unfinished && residents > 0 && lodge.standing(&self.around.world).next().is_some() {
            self.around.world.raise(lodge, builds((left, self.around.time)), &around);
        }
        if !lodge.unfinished {
            self.take_share(i);
        }
    }

    /// See to the lodges on loaded land.
    pub(crate) fn tick_lodges(&mut self) {
        // Those that doze aren't known while they're aside.
        let is_known = !self.entities.are_aside() && !self.populations.are_yet_to_come();
        for i in 0..self.animals.ecology.lodges.all.len() {
            let lodge = &self.animals.ecology.lodges.all[i];
            match lodge.left {
                Some(left) if is_known && self.world.has_land_around(lodge.middle.xz(), REACHES) => {
                    self.come_back_to(i, left);
                }
                // As long as its own land is there, beavers can get to it.
                None if !lodge.is_loaded(&self.world) => self.give_back(i),
                _ => {}
            }
        }
        self.keep_open();
    }
}

impl Setting {
    /// Whether a lodge is built, and nothing is in the way into it, but for ice, which they break.
    fn is_open(&self, lodge: &Lodge) -> bool {
        let clear = |p: IVec3| self.world.at(p).is_some_and(|b| !b.is_solid() || b.is_ice());
        !lodge.unfinished
            && lodge.tunnel().into_iter().all(clear)
            && clear(lodge.middle)
            && clear(lodge.middle + lodge.out)
    }

    /// Whether it lives in a lodge that it can get into.
    pub(crate) fn has_open_lodge(&self, animal: &Animal) -> bool {
        let lodges = &self.animals.ecology.lodges;
        let home = if animal.kind.has_lodge() { lodges.home(animal.pos.xz()) } else { None };
        home.is_some_and(|i| self.is_open(&lodges.all[i]))
    }
}

impl Sim {
    /// Where a beaver that's come near a player is, if it's in its lodge: which it is if it's asleep, or it's too cold out.
    pub(crate) fn in_lodge(&self, animal: &Animal) -> Option<(Den, Point)> {
        let lodges = &self.animals.ecology.lodges;
        let lodge = &lodges.all[lodges.home(animal.pos.xz())?];
        let is_cold = self.weather().outdoors(animal.pos) < animal.stands_cold();
        let in_bed = is_cold || animal.kind.sleeps(self.hour(), animal.habit);
        let den = Den { lodge: lodge.middle, far: 0.0, to_pile: false, wait: RESTS.1 * animal.habit };
        (in_bed && self.is_open(lodge)).then(|| (den, lodge.way(animal.habit, false)[0]))
    }
}

impl Turn<'_> {
    /// What a beaver does that's in its lodge. Returns whether it is.
    fn tick_den(&mut self, animal: &mut Animal) -> bool {
        let lodges = &self.around.animals.ecology.lodges.all;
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
        let tired = animal.kind.sleeps(self.hour(), animal.habit);
        let hungry = self.wants_from_pile(animal, lodge);
        let scared = animal.fear > 0.0;
        let (way, to_surface) = (lodge.way(animal.habit, den.to_pile), lodge.way(animal.habit, false));
        let out = lodge.out;
        let shared = length(&way[..4]);
        let end = length(&way);
        den.wait -= TICK;
        // Whoever breaks in finds that they've left underwater.
        let brings = animal.carries.is_some();
        // It gets up to break ice, unless that's on its way back in.
        let [inner, outer] = lodge.holes().map(|p| self.world.ice_in(p).is_some_and(Block::is_ice));
        let is_inside = den.far < length(&way[..3]) - 0.5;
        let iced = outer || (inner && is_inside);
        let wants_pile = scared || brings || iced || (hungry && den.wait <= 0.0);
        let leaves = !hungry && !tired && !animal.waits_for_warmth() && !scared && !brings && animal.fear < -3.0;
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
            if hungry {
                animal.eats(self.around.world.eat_branches(lodge));
            }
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
        animal.hold_still();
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
        self.eat_from_afar(animal);
        if self.tick_den(animal) {
            animal.felling = None;
            return;
        }
        if self.works_on(animal).is_none() {
            // There's no pile for it anymore.
            self.drop_log(animal);
        }
        animal.until_fell -= animal.since_it_decided();
        animal.keeps_log -= animal.since_it_decided();
        self.tick_among(animal, threats, felling);
        if animal.doing != Some(Doing::FellsTree) {
            animal.felling = None;
            animal.works_on = animal.works_on.filter(|_| animal.brings_log());
        }
    }
}

impl Setting {
    /// The region whose bank a real beaver at a place eats from: near the edge of loaded land, what's on the pile of its lodge
    /// is still part of that, or it isn't known yet whether there's a lodge.
    fn bank_from_afar(&self, at: Flat) -> Option<usize> {
        let lodges = &self.animals.ecology.lodges;
        let is_far = match lodges.home(at) {
            Some(i) => !lodges.all[i].is_here() && !lodges.all[i].unfinished,
            None => !lodges.is_known_around(at),
        };
        self.populations.regions().filter(|_| is_far)?.bank_at(at)
    }

    /// If it's hungry, it eats what it would from a pile.
    fn eat_from_afar(&mut self, animal: &mut Animal) {
        if eats_from_pile(animal.food)
            && let Some(region) = self.bank_from_afar(animal.pos.xz())
            && let Some(regions) = self.populations.regions_mut()
        {
            animal.eats(eat_from_bank(regions, region));
        }
    }
}

impl Turn<'_> {
    /// An animal lets go of the log or the cone that it carries, if it does.
    pub(crate) fn drop_log(&mut self, animal: &mut Animal) {
        if let Some(log) = animal.carries.take() {
            let item = if log.cones().is_some() { Item::Cone } else { Item::Block(log) };
            self.drop_item(item, Batch { rot: 0.0, count: 1 }, animal.middle());
        }
    }

    /// Or puts it on the pile, where it is, or on the lodge that it builds. If there's no room there yet, it keeps it.
    fn store_log(&mut self, animal: &mut Animal, i: usize) {
        let AllOthers { me, animals, aside, boats, sleds, .. } = &self.entities;
        let around = crowd(me, animals.iter().chain(*aside), boats, sleds);
        let lodge = &mut self.around.animals.ecology.lodges.all[i];
        let was_unfinished = lodge.unfinished;
        if animal.carries.is_none() || was_unfinished && !self.around.world.raise(lodge, LOG_BUILDS, &around) {
            return;
        }
        if !was_unfinished && !lodge.is_here() {
            self.bank_blocks(i, 1);
        } else if !was_unfinished && !self.around.world.add_to_pile(lodge) {
            // It got full meanwhile.
            self.drop_log(animal);
        }
        if let Some(log) = animal.carries.take() {
            self.block_noise(Sound::Place, log, animal.pos.floor().as_ivec3());
        }
    }
}

impl Setting {
    /// Whether a beaver found so little that it eats from the pile of its lodge, and there's any.
    fn wants_from_pile(&self, animal: &Animal, lodge: &Lodge) -> bool {
        !lodge.unfinished && eats_from_pile(animal.food) && self.world.on_pile(lodge) > 0
    }
}

impl Turn<'_> {
    /// Get to its lodge, if it should, or to the pile with a log: how it moves.
    pub(crate) fn go_home(&mut self, animal: &mut Animal) -> Option<Vec3> {
        let i = match animal.brings_log() {
            true => self.works_on(animal),
            false => self.animals.ecology.lodges.home(animal.pos.xz()),
        }?;
        let lodge = &self.animals.ecology.lodges.all[i];
        let surface = lodge.surface();
        let to = toward(animal, surface);
        let swims = self.world.is_swimming(animal.pos);
        let flees = animal.fear > 0.0 && swims && to.length() < FLEES_HOME;
        let tired = animal.kind.sleeps(self.hour(), animal.habit) && animal.fear <= 0.0;
        let stays = animal.fear <= 0.0 && (animal.waits_for_warmth() || self.wants_from_pile(animal, lodge));
        let brings = animal.carries.is_some() && animal.fear <= 0.0 && animal.keeps_log <= 0.0;
        let open = self.is_open(lodge);
        if !(brings || (open && (flees || tired || stays))) {
            return None;
        }
        if to.length() < 0.9 && (animal.pos.y - surface.y as f32).abs() < 2.5 {
            if !open {
                // It sinks from there.
                self.store_log(animal, i);
                if animal.carries.is_some() {
                    // It eats or sleeps meanwhile.
                    animal.keeps_log = UNTIL_NEXT;
                    return None;
                }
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
            _ => animal.heads_on(&self.world),
        };
        let goals = || paths::columns([surface], 2, 2);
        if self.finds_way(animal, Aim::Home, (Through::Nothing, true), goals) != Some(true) {
            return None;
        }
        Some(animal.walk(&self.world, speed))
    }

    /// Fell a tree for the pile, if it should, but for those `taken` by other beavers: how it moves.
    pub(crate) fn fell_for(&mut self, animal: &mut Animal, taken: &[IVec3]) -> Option<Vec3> {
        let i = self.works_on(animal)?;
        // The young don't, nor those that have yet to eat themselves.
        let cannot = animal.is_young()
            || animal.food < HUNGRY
            || animal.fear > 0.0
            || animal.kind.sleeps(self.hour(), animal.habit);
        let lodge = &self.animals.ecology.lodges.all[i];
        let middle = lodge.middle;
        let lacks = self.world.needs_logs(lodge);
        // It brings what it has first.
        if cannot || animal.carries.is_some() || !lacks {
            animal.felling = None;
            return None;
        }
        animal.works_on = Some(middle);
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
            return Some(animal.walk(&self.world, animal.heads_on(&self.world)));
        }
        let Some(log) = self.world.at(tree).filter(|b| b.is_log()) else {
            animal.felling = None;
            return None;
        };
        animal.turn_to(to);
        let eaten = self.eat_trunk(animal, tree);
        animal.eats(eaten);
        if self.world.at(tree) == Some(Block::Stump) {
            animal.felling = None;
            // First comes what falls.
            animal.until_fell = UNTIL_NEXT;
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
        if let Some(n) = self.entities.drops.iter().position(|d| wanted(d) && near(d)) {
            // It takes a moment.
            if self.ticks % PICKS_UP > animal.went_on() {
                return Some(Vec3::ZERO);
            }
            self.entities.drops[n].batch.count -= 1;
            let at = self.entities.drops[n].cell();
            if let Item::Block(log) = self.entities.drops[n].item {
                self.block_noise(Sound::Dig, log, at);
                animal.carries = Some(log);
            }
            if self.entities.drops[n].batch.count == 0 {
                self.entities.drops.remove(n);
            }
            return Some(Vec3::ZERO);
        }
        if !self.entities.drops.iter().any(wanted) {
            return None;
        }
        let goals = || self.entities.drops.iter().filter(|d| wanted(d)).flat_map(|d| takes_from(d.pos)).collect();
        if self.finds_way(animal, Aim::Store, (Through::Nothing, false), goals) != Some(true) {
            return None;
        }
        Some(animal.walk(&self.world, animal.heads_on(&self.world)))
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
    /// Whether it's too cold out for one with a lodge, unless it has to look for food.
    fn waits_for_warmth(&self) -> bool {
        self.keeps_in && self.food > RESTLESS
    }

    /// Whether it's on its way to the pile of its lodge with a log. Squirrels carry cones.
    pub(crate) fn brings_log(&self) -> bool {
        self.kind.has_lodge() && self.carries.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::climate::{SPRING, WINTER};
    use crate::made;
    use crate::regions::GOOD_LAND;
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

    impl Sim {
        /// For a report: how many beavers live by a lodge that's done, by one that they build, near a place for one, where it
        /// isn't known yet as too little land around is loaded, and where there's no place, how full they are on average, and how many blocks are on piles, of so many that they want.
        pub(crate) fn about_beavers(&self) -> String {
            let lodges = &self.animals.ecology.lodges;
            let mut live = [0; 5];
            for at in self.beavers() {
                let by_place = lodges.places.iter().any(|l| l.is_home(at) && lodges.is_apart(l));
                let home = lodges.home(at).map(|i| usize::from(lodges.all[i].unfinished));
                let is_known = lodges.is_known_around(at);
                live[home.unwrap_or(if by_place { 2 } else { 3 + usize::from(is_known) })] += 1;
            }
            let food: Vec<_> = self.entities.living().filter(|a| a.kind.has_lodge()).map(|a| a.food).collect();
            let done = lodges.all.iter().filter(|l| l.is_here() && !l.unfinished);
            let piles =
                done.map(|l| (self.world.on_pile(l), full_pile(l.residents, self.world.room_for_pile(l).len())));
            let (blocks, full) = piles.fold((0, 0), |all, pile| (all.0 + pile.0, all.1 + pile.1));
            let [done, building, could, unknown, nowhere] = live;
            let fed = food.iter().sum::<f32>() / food.len().max(1) as f32;
            format!(
                "lodge={done} building={building} could={could} unknown={unknown} nowhere={nowhere} fed={fed:.2} pile={blocks}/{full}"
            )
        }
    }

    /// On the shore of a lake.
    fn shore() -> Flat {
        Vec2::new(made::LAKES as f32 / 2.0 + made::LAKE - 4.0, made::LAKES as f32 / 2.0).into()
    }

    fn load(sim: &mut Sim, chunks: i32) {
        let middle = middle_of(square_of(chunk_at(shore())));
        for pos in ChunkPos::of_block(middle.x, middle.y).within(chunks) {
            sim.world.prepare(pos.x * SIZE, pos.z * SIZE);
        }
    }

    fn chunk_at(at: Flat) -> ChunkPos {
        let at = at.floor().as_ivec2();
        ChunkPos::of_block(at.x, at.y)
    }

    /// So many beavers live where the place for a lodge is.
    fn beavers(sim: &mut Sim, count: usize) {
        let at = place_in(&sim.world.land, square_of(chunk_at(shore()))).expect("there's a place").xz();
        sim.entities.animals = (0..count).map(|_| Animal::at(Kind::Beaver, at.with_y(65.0))).collect();
    }

    /// The land around the lake is loaded at some time, with the player far off and so many beavers.
    fn lake(day: f64, count: usize) -> Sim {
        let mut sim = made::sim(1, 3);
        sim.time = day * DAY;
        sim.world.time = sim.time;
        load(&mut sim, SQUARE_REACHES);
        beavers(&mut sim, count);
        settle(&mut sim);
        sim
    }

    /// A lodge at the lake with so many beavers, and only the land around it that it needs.
    fn lived_in(day: f64, count: usize) -> Sim {
        let mut sim = made::sim(1, 3);
        sim.time = day * DAY;
        sim.settle_beavers(shore().floor().as_ivec2(), count);
        sim
    }

    /// See to the lodges, and to all squares that were loaded.
    fn settle(sim: &mut Sim) {
        sim.tick_lodges();
        sim.find_squares();
        while !sim.animals.ecology.lodges.unseen.is_empty() {
            sim.look_at_squares();
        }
    }

    fn lodges(sim: &mut Sim) -> &mut Vec<Lodge> {
        &mut sim.animals.ecology.lodges.all
    }

    fn branches(sim: &Sim) -> usize {
        let lodge = &sim.animals.ecology.lodges.all[0];
        lodge.stack.iter().filter(|p| sim.world.at(**p) == Some(Block::Branches)).count()
    }

    /// The land around a lake in a world with numbers, where all of a region's bank is this many blocks, and so many beavers
    /// live by the lodge.
    fn lake_with_bank(count: usize, bank: usize) -> (Sim, usize) {
        let mut sim = lake(1.5, 0);
        sim.around.populations.set(GOOD_LAND.clone(), &sim.around.world.chunks);
        beavers(&mut sim, count);
        let at = sim.animals.ecology.lodges.places[0].xz();
        let regions = sim.populations.regions_mut().unwrap();
        let region = regions.bank_at(at).expect("there's land by it");
        regions.empty_bank(region);
        regions.add_to_bank(region, bank);
        // As if the land loads now.
        sim.animals.ecology.lodges.squares.clear();
        sim.animals.ecology.lodges.places.clear();
        settle(&mut sim);
        assert_eq!(lodges(&mut sim).len(), 1);
        (sim, region)
    }

    fn banked(sim: &Sim, region: usize) -> f32 {
        sim.populations.regions().unwrap().banked(region)
    }

    /// The land of the lodge unloads, and once `meanwhile` happened, it's loaded again.
    fn go_and_come_back(sim: &mut Sim, meanwhile: impl Fn(&mut Sim)) {
        sim.give_back(0);
        meanwhile(sim);
        sim.tick_lodges();
    }

    #[test]
    fn beavers_that_become_real_have_a_lodge_as_if_they_had_long_lived_there() {
        let mut sim = lake(1.5, 0);
        assert!(lodges(&mut sim).is_empty(), "nobody lives there");
        beavers(&mut sim, 3);
        // As if the land loads again: what was known of it went with it, or they'd build one.
        sim.animals.ecology.lodges.squares.clear();
        sim.animals.ecology.lodges.places.clear();
        settle(&mut sim);
        let [lodge] = &sim.animals.ecology.lodges.all[..] else { panic!("they share one") };
        let middle = lodge.middle;
        let stumps = lodge.trees.iter().filter(|p| sim.world.at(**p) == Some(Block::Stump)).count();
        assert!(sim.is_open(lodge) && sim.world.at(middle + IVec3::Y * 2) == Some(Block::Lodge));
        let around = (-1..=1).flat_map(|x| (-1..=1).map(move |z| middle + IVec3::new(x, 0, z)));
        assert!(around.flat_map(|p| [p, p + IVec3::Y]).all(|p| sim.world.at(p) == Some(Block::Air)), "it's dry inside");
        assert!(lodge.tunnel().iter().all(|p| sim.world.at(*p) == Some(Block::Water)), "they come in from underwater");
        assert_eq!(lodge.residents, 3, "they fell trees right away if they need to");
        assert!(stumps >= 3, "{stumps} stumps");
    }

    #[test]
    fn a_lodge_waits_for_its_land_and_no_more_is_loaded_for_it() {
        let mut sim = made::sim(1, 3);
        load(&mut sim, 3);
        beavers(&mut sim, 1);
        let count = |sim: &Sim| sim.world.chunks.loaded().count();
        let before = count(&sim);
        settle(&mut sim);
        assert!(lodges(&mut sim).is_empty() && count(&sim) == before);
        load(&mut sim, SQUARE_REACHES);
        settle(&mut sim);
        assert_eq!(lodges(&mut sim).len(), 1);
    }

    #[test]
    fn the_land_decides_where_a_lodge_goes_and_only_as_it_loads() {
        let mut sim = lake(1.5, 1);
        let middle = lodges(&mut sim)[0].middle;
        lodges(&mut sim).clear();
        settle(&mut sim);
        assert!(lodges(&mut sim).is_empty(), "nothing was loaded");
        sim.animals.ecology.lodges.squares.clear();
        settle(&mut sim);
        assert!(lodges(&mut sim).iter().any(|l| l.middle == middle), "it's always the same place");
    }

    /// How many of its blocks are there.
    fn built(sim: &Sim) -> usize {
        let blocks = sim.animals.ecology.lodges.all[0].blocks(&sim.world.land);
        blocks.iter().filter(|(p, block)| *block == Block::Lodge && sim.world.at(*p) == Some(*block)).count()
    }

    /// One that nobody lived near as its land was loaded, until a beaver came just now.
    fn begun() -> Sim {
        let mut sim = lake(1.5, 0);
        beavers(&mut sim, 1);
        // Not where it builds.
        sim.entities.animals[0].pos += Vec3::X * 12.0;
        sim.find_squares();
        sim
    }

    /// A beaver gets to the lodge with a log. Returns whether there was room for it.
    fn bring_log(sim: &mut Sim) -> bool {
        let mut beaver = sim.entities.animals[0].clone();
        beaver.carries = Some(Block::BirchLog);
        sim.turn().store_log(&mut beaver, 0);
        beaver.carries.is_none()
    }

    #[test]
    fn beavers_that_settle_on_loaded_land_build_a_lodge_log_by_log() {
        let mut sim = begun();
        assert!(lodges(&mut sim)[0].unfinished && built(&sim) == 0);
        let mut logs = 0;
        while lodges(&mut sim)[0].unfinished && logs < 100 {
            let before = built(&sim);
            assert!(bring_log(&mut sim));
            logs += 1;
            assert!(before < built(&sim) && built(&sim) <= before + LOG_BUILDS, "{logs}");
        }
        assert!((10..50).contains(&logs), "{logs}");
        let lodge = &sim.animals.ecology.lodges.all[0];
        assert!(sim.is_open(lodge) && sim.world.at(lodge.middle + IVec3::Y * 2) == Some(Block::Lodge));
        assert!(lodge.blocks(&sim.world.land).iter().all(|&(p, block)| sim.world.at(p) == Some(block)));
    }

    #[test]
    fn a_beaver_swims_to_the_lodge_that_it_builds_with_its_log() {
        let mut sim = begun();
        sim.entities.animals.clear();
        let lodge = &sim.animals.ecology.lodges.all[0];
        let from = lodge.surface() + lodge.out * 6;
        let mut beaver = Animal::at(Kind::Beaver, sim.world.place_to_float(Flat::from(from.as_vec3().xz())).unwrap());
        beaver.carries = Some(Block::BirchLog);
        let brings_it = (0..30 * 60).any(|_| {
            sim.ticks += 1;
            sim.turn().tick_beaver(&mut beaver, &[], &[]);
            beaver.carries.is_none()
        });
        assert!(brings_it && built(&sim) > 0 && sim.entities.drops.is_empty(), "it's at {}", beaver.pos);
    }

    #[test]
    fn a_saved_lodge_and_the_log_that_a_beaver_brings_are_still_there() {
        let mut sim = lived_in(1.5, 1);
        sim.entities.animals[0].carries = Some(Block::BirchLog);
        let again = made::load(&sim.save(), 1).unwrap();
        let [lodge] = &again.animals.ecology.lodges.all[..] else { panic!("there's one") };
        let before = &lodges(&mut sim)[0];
        assert_eq!((lodge.middle, lodge.out, lodge.unfinished), (before.middle, before.out, false));
        assert!(again.entities.animals.iter().any(|a| a.carries == Some(Block::BirchLog)));
    }

    #[test]
    fn a_lodge_goes_on_while_its_land_is_not_loaded() {
        for (days, done) in [(0.1, false), (4.0, true)] {
            let mut sim = begun();
            sim.animals.ecology.lodges.all[0].left = Some(sim.time);
            sim.time += days * DAY;
            sim.tick_lodges();
            assert!(built(&sim) > 0 && lodges(&mut sim)[0].unfinished != done, "{days}");
        }
    }

    #[test]
    fn beavers_build_around_those_that_are_there_and_what_somebody_made() {
        let mut sim = begun();
        let middle = lodges(&mut sim)[0].middle;
        let planks = middle + IVec3::Y * 2;
        sim.world.set(planks, Block::Planks);
        sim.entities.me.player.pos = Point::from(middle.as_vec3() + 0.5);
        assert!((0..100).any(|_| !bring_log(&mut sim)), "it keeps its log if somebody is there");
        assert!(built(&sim) > 0 && lodges(&mut sim)[0].unfinished);
        sim.entities.me.player.pos += Vec3::X * 20.0;
        while lodges(&mut sim)[0].unfinished {
            assert!(bring_log(&mut sim));
        }
        assert!(!lodges(&mut sim)[0].unfinished && sim.world.at(planks) == Some(Block::Planks));
    }

    #[test]
    fn no_lodge_is_begun_where_the_water_is_gone() {
        let mut sim = lake(1.5, 0);
        let way_in = sim.animals.ecology.lodges.places[0].surface();
        for (x, z) in (-3..=3).flat_map(|x| (-3..=3).map(move |z| (x, z))) {
            (-4..=0).for_each(|y| sim.world.set(way_in + IVec3::new(x, y, z), Block::Dirt));
        }
        sim.world.survey(usize::MAX);
        beavers(&mut sim, 1);
        sim.find_squares();
        assert!(lodges(&mut sim).is_empty());
    }

    #[test]
    fn animals_that_doze_are_still_in_the_way() {
        let mut sim = begun();
        let by = sim.entities.animals[0].pos.xz();
        assert!(sim.those_around().distance(by) < 1.0);
        sim.entities.aside = std::mem::take(&mut sim.entities.animals);
        assert!(sim.those_around().distance(by) < 1.0);
    }

    #[test]
    fn nothing_is_built_where_land_is_not_loaded() {
        let mut sim = begun();
        let mut lodge = Lodge::new(sim.animals.ecology.lodges.all[0].middle + IVec3::X * 2000, IVec3::X);
        lodge.unfinished = true;
        assert!(!sim.world.raise(&mut lodge, 1000, &Crowd::default()) && lodge.unfinished);
    }

    #[test]
    fn nothing_is_built_into_other_animals_even_if_they_doze() {
        for dozes in [false, true] {
            let mut sim = begun();
            beavers(&mut sim, 2);
            let by = sim.entities.animals[1].pos.xz();
            sim.entities.animals.iter_mut().zip(1..).for_each(|(a, tag)| a.tag = tag);
            if dozes {
                let other = sim.entities.animals.remove(1);
                sim.entities.aside.push(other);
            }
            for _ in 0..100 {
                let (beaver, mut turn) = sim.turn_of(0);
                beaver.carries = Some(Block::BirchLog);
                turn.store_log(beaver, 0);
            }
            assert!(sim.entities.animals[0].carries.is_some() && built(&sim) > 0);
            let is_by = |p: IVec3| Flat::from(p.as_vec3().xz() + 0.5).distance(by) < BUILDS_FROM;
            let blocks = sim.animals.ecology.lodges.all[0].blocks(&sim.world.land);
            let is_built = |p: IVec3, block| block == Block::Lodge && sim.world.at(p) == Some(block);
            assert!(!blocks.iter().any(|&(p, block)| is_by(p) && is_built(p, block)), "dozes: {dozes}");
        }
    }

    #[test]
    fn a_way_in_that_somebody_built_in_leaves_no_room_for_a_lodge() {
        let mut sim = lake(1.5, 0);
        let place = sim.animals.ecology.lodges.places.remove(0);
        assert!(sim.world.has_room_for(&place));
        sim.world.set(place.tunnel()[4], Block::Planks);
        assert!(!sim.world.has_room_for(&place));
    }

    #[test]
    fn nobody_lives_in_a_dry_lodge() {
        let mut lodges = Lodges { all: vec![Lodge::new(IVec3::ZERO, IVec3::X)], ..Default::default() };
        assert!(lodges.could_live_in(&lodges.all[0], lodges.all[0].xz()));
        lodges.all[0].dry = true;
        assert!(!lodges.could_live_in(&lodges.all[0], lodges.all[0].xz()));
    }

    #[test]
    fn a_beaver_brings_a_log_to_the_lodge_that_it_took_it_for() {
        let mut sim = begun();
        let new = lodges(&mut sim)[0].middle;
        let done = new + IVec3::X * 60;
        lodges(&mut sim).push(Lodge::new(done, IVec3::X));
        let mut beaver = Animal::at(Kind::Beaver, Point::from((new + IVec3::X * 30).as_vec3()));
        assert_eq!(sim.works_on(&beaver), Some(1), "it lives in the one that's done");
        beaver.works_on = Some(new);
        assert_eq!(sim.works_on(&beaver), Some(0));
    }

    #[test]
    fn lodges_are_apart_but_for_dry_ones() {
        let middle = middle_of(square_of(chunk_at(shore())));
        let at = |x: i32| Lodge::new(IVec3::new(middle.x + x, 60, middle.y), IVec3::X);
        let mut lodges = Lodges { all: vec![at(-30)], ..Default::default() };
        assert!(!lodges.is_apart(&at(10)), "it's near");
        assert!(!lodges.is_apart(&at(29)), "it's in the same square");
        assert!(lodges.is_apart(&at(40)));
        lodges.all[0].dry = true;
        assert!(lodges.is_apart(&at(10)));
    }

    #[test]
    fn a_beaver_between_two_lodges_lives_in_the_nearer_one() {
        let at = |x: i32| Lodge::new(IVec3::new(x, 60, 0), IVec3::X);
        let mut lodges = Lodges { all: vec![at(0), at(60)], ..Default::default() };
        let beaver = Flat::from(glam::Vec2::new(25.0, 0.0));
        assert!(lodges.could_live_in(&at(0), beaver) && !lodges.could_live_in(&at(60), beaver));
        assert!(!lodges.could_live_in(&at(30), beaver), "it has one already");
        lodges.all[0].dry = true;
        assert!(lodges.could_live_in(&at(60), beaver));
    }

    #[test]
    fn a_square_is_the_same_from_anywhere_in_it() {
        for square in [(0, 0), (7, 3)] {
            let middle = middle_of(square);
            let far = SQUARE * SIZE / 2;
            for d in [IVec2::splat(-far), IVec2::ZERO, IVec2::splat(far - 1)] {
                assert_eq!(square_of(ChunkPos::of_block(middle.x + d.x, middle.y + d.y)), square);
            }
        }
    }

    #[test]
    fn beavers_live_where_there_is_water_now() {
        let mut sim = lived_in(1.5, 1);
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
    fn a_beaver_eats_from_the_pile_only_once_none_of_a_block_is_wasted() {
        assert!(!eats_from_pile(1.0) && !eats_from_pile(HUNGRY) && eats_from_pile(RESTLESS));
    }

    #[test]
    fn a_log_adds_a_block_to_a_pile_and_a_meal_takes_one() {
        let mut sim = lived_in(1.5, 1);
        sim.around.world.lay(&sim.around.animals.ecology.lodges.all[0], 0);
        let mut beaver = sim.entities.animals[0].clone();
        beaver.food = RESTLESS;
        let wants = |sim: &Sim, beaver: &Animal| sim.wants_from_pile(beaver, &sim.animals.ecology.lodges.all[0]);
        assert!(!wants(&sim, &beaver), "there's none");
        for pile in 1..=2 {
            beaver.carries = Some(Block::BirchLog);
            sim.turn().store_log(&mut beaver, 0);
            assert_eq!((beaver.carries, branches(&sim)), (None, pile));
        }
        assert!(wants(&sim, &beaver));
        beaver.food = HUNGRY;
        assert!(!wants(&sim, &beaver));
        for (pile, eats) in [(1, true), (0, true), (0, false)] {
            let eaten = sim.around.world.eat_branches(&sim.around.animals.ecology.lodges.all[0]).kcal();
            assert_eq!((eaten, branches(&sim)), (if eats { BRANCHES_FEED } else { 0.0 }, pile));
        }
        // What a full one has no room for isn't lost.
        sim.around.world.lay(&sim.around.animals.ecology.lodges.all[0], BIGGEST_PILE);
        let before = branches(&sim);
        beaver.carries = Some(Block::BirchLog);
        sim.turn().store_log(&mut beaver, 0);
        assert_eq!((beaver.carries, branches(&sim), sim.entities.drops.len()), (None, before, 1));
    }

    /// A beaver that's just come up in front of its lodge goes about until something is so. Returns whether it is.
    fn goes_about(sim: &mut Sim, beaver: &mut Animal, seconds: u32, is: impl Fn(&Sim, &Animal) -> bool) -> bool {
        (0..seconds * 60).any(|_| {
            sim.ticks += 1;
            sim.turn().tick_beaver(beaver, &[], &[]);
            is(sim, beaver)
        })
    }

    /// A lake with a lodge, and its beaver in front of that.
    fn at_home(day: f64) -> (Sim, Animal) {
        let mut sim = lived_in(day, 1);
        sim.entities.animals.clear();
        let at = sim.animals.ecology.lodges.all[0].way(0.5, false)[4];
        (sim, Animal::at(Kind::Beaver, at))
    }

    #[test]
    fn beavers_sleep_in_their_lodge_and_come_out() {
        let (mut sim, mut beaver) = at_home(1.0);
        let middle = sim.animals.ecology.lodges.all[0].middle.as_vec3();
        assert!(goes_about(&mut sim, &mut beaver, 60, |_, beaver| beaver.asleep), "it's at {}", beaver.pos);
        assert!(beaver.pos.distance(middle) < 2.5);
        // As after loading: a save doesn't have it.
        beaver.den = None;
        sim.time = 1.5 * DAY;
        assert!(goes_about(&mut sim, &mut beaver, 60, |_, beaver| beaver.den.is_none()), "it's at {}", beaver.pos);
        assert!(beaver.pos.distance(middle) > 2.6);
    }

    #[test]
    fn a_hungry_beaver_eats_from_the_pile() {
        let (mut sim, mut beaver) = at_home(1.5);
        sim.around.world.lay(&sim.around.animals.ecology.lodges.all[0], 3);
        beaver.food = 0.3;
        assert!(goes_about(&mut sim, &mut beaver, 180, |sim, _| branches(sim) < 3), "it's at {}", beaver.pos);
        assert!(branches(&sim) == 2 && beaver.food > 0.8, "a meal is a block: {}", beaver.food);
    }

    #[test]
    fn beavers_gnaw_at_houses_by_the_water() {
        let mut sim = made::sim(1, 1);
        let by = shore().floor().as_ivec2();
        // On the land beside it.
        let post = sim.world.prepare(by.x + 10, by.y).floor().as_ivec3();
        sim.clear_trees(post.x, post.z, 6);
        let gnaws = |sim: &Sim, taken: &[IVec3]| sim.world.logs_to_gnaw(post, taken).contains(&post);
        assert!(!gnaws(&sim, &[]));
        (0..3).for_each(|y| sim.world.set(post + IVec3::Y * y, Block::BirchLog));
        assert!(gnaws(&sim, &[]) && !gnaws(&sim, &[post]), "one is enough for it");
        assert!(!sim.world.logs_to_gnaw(post, &[]).contains(&(post + IVec3::Y)), "only the lowest");
    }

    #[test]
    fn a_killed_beaver_drops_its_log() {
        let mut sim = made::sim(1, 1);
        sim.animals.spawning = false;
        let mut beaver = Animal::at(Kind::Beaver, sim.entities.me.player.pos + Vec3::X * 5.0);
        (beaver.carries, beaver.health) = (Some(Block::BirchLog), 0.0);
        sim.entities.animals = vec![beaver];
        sim.tick(&crate::Input::default());
        assert_eq!(sim.entities.animals[0].carries, None);
        assert!(sim.entities.drops.iter().any(|d| d.item == Item::Block(Block::BirchLog) && d.batch.count == 1));
    }

    #[test]
    fn beavers_need_logs_until_there_are_enough_for_each_or_no_more_room() {
        assert_eq!([0, 1, 2, 100].map(|beavers| full_pile(beavers, BIGGEST_PILE)), [0, 3, 5, BIGGEST_PILE]);
        let mut sim = lived_in(1.5, 1);
        let needs = |sim: &mut Sim, blocks: usize| {
            let lodge = &sim.around.animals.ecology.lodges.all[0];
            sim.around.world.lay(lodge, blocks);
            sim.world.needs_logs(lodge)
        };
        assert!(needs(&mut sim, 2) && !needs(&mut sim, 3));
        // A player put stones where the rest would go.
        for p in lodges(&mut sim)[0].stack.split_off(2) {
            sim.world.set(p, Block::Stone);
        }
        assert!(needs(&mut sim, 1) && !needs(&mut sim, 2));
    }

    #[test]
    fn the_bank_is_on_the_pile_while_its_land_is_loaded() {
        let (mut sim, region) = lake_with_bank(2, 4);
        assert_eq!((branches(&sim), banked(&sim, region)), (4, 0.0));
        let saved = sim.saved_numbers().expect("it has numbers");
        assert_eq!(saved.regions[region].bank, Some(4.0), "a save has what's on piles");
        // A player takes one.
        let first = lodges(&mut sim)[0].stack[0];
        sim.world.set(first, Block::Water);
        go_and_come_back(&mut sim, |sim| {
            assert_eq!((banked(sim, region), sim.world.on_pile(&sim.animals.ecology.lodges.all[0])), (3.0, 0));
            // They ate most of it.
            sim.populations.regions_mut().unwrap().empty_bank(region);
            sim.populations.regions_mut().unwrap().add_to_bank(region, 1);
        });
        assert_eq!((branches(&sim), banked(&sim, region)), (1, 0.0));
        let near = sim.entities.animals[0].pos.xz();
        go_and_come_back(&mut sim, |sim| {
            sim.populations.regions_mut().unwrap().add_to_bank(region, 3);
            // Only one lives by it now. Another is on the same shore, but too far from the lodge.
            let regions = sim.populations.regions().unwrap();
            let ways = (0..64).map(|i| Vec2::from_angle(i as f32 / 10.0) * (HOME + 2.0));
            let at = ways.map(|way| near + way).find(|at| regions.bank_at(*at) == Some(region)).expect("there's one");
            sim.entities.animals[1] = Animal::at(Kind::Beaver, at.with_y(65.0));
        });
        assert_eq!((branches(&sim), banked(&sim, region)), (2, 2.0), "those without a pile leave their share");
        go_and_come_back(&mut sim, |sim| sim.entities.animals.clear());
        assert_eq!((branches(&sim), banked(&sim, region)), (0, 4.0), "nobody lives by it anymore");
    }

    #[test]
    fn beavers_whose_lodge_isnt_loaded_use_the_bank() {
        let (mut sim, region) = lake_with_bank(1, 1);
        let mut beaver = sim.entities.animals[0].clone();
        let at = beaver.pos.xz();
        assert_eq!(sim.bank_from_afar(at), None, "it has a pile");
        // A log that leaves loaded land with its beaver.
        sim.bank_log(0);
        assert_eq!((branches(&sim), banked(&sim, region)), (2, 0.0), "its pile is still there");
        sim.give_back(0);
        sim.bank_log(0);
        assert_eq!(banked(&sim, region), 3.0);
        beaver.carries = Some(Block::BirchLog);
        sim.turn().store_log(&mut beaver, 0);
        assert_eq!((beaver.carries, banked(&sim, region)), (None, 4.0));
        for (food, bank) in [(1.0, 4.0), (0.3, 3.0), (0.3, 2.0), (0.3, 1.0), (0.3, 0.0)] {
            beaver.food = food;
            sim.eat_from_afar(&mut beaver);
            assert_eq!(banked(&sim, region), bank);
        }
        assert!(beaver.food > 0.3);
        beaver.food = 0.3;
        sim.eat_from_afar(&mut beaver);
        assert_eq!(beaver.food, 0.3, "there's none left");
        // Nor do they where it's known that there's no lodge.
        sim.animals.ecology.lodges.all.clear();
        assert_eq!(sim.bank_from_afar(at).is_some(), !sim.animals.ecology.lodges.is_known_around(at));
        sim.animals.ecology.lodges.squares.clear();
        assert_eq!(sim.bank_from_afar(at), Some(region));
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
    fn a_block_in_a_pile_takes_nothing_from_what_is_above_it() {
        assert!(takes_branches(Block::Water) && takes_branches(Block::Branches));
        assert!(![Block::Ladder, Block::Sign, Block::OpenDoor, Block::Stone].into_iter().any(takes_branches));
        let mut sim = lived_in(1.5, 1);
        let lodge = lodges(&mut sim).remove(0);
        assert!(lodge.stack.len() > 4);
        sim.world.set(lodge.stack[1], Block::Stone);
        for _ in 0..5 {
            sim.world.lay(&lodge, 3);
        }
        assert_eq!((sim.world.on_pile(&lodge), sim.world.at(lodge.stack[1])), (3, Some(Block::Stone)));
    }

    #[test]
    fn a_pile_goes_by_the_ground_as_it_is_now() {
        let mut sim = lived_in(1.5, 1);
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
        // Its walls go around what grew there, but its room has to be open.
        assert!([Block::SpruceLog, Block::Stump, Block::Mud].iter().all(|b| makes_room(*b, Block::Lodge)));
        assert!(!makes_room(Block::Mud, Block::Air));
    }

    #[test]
    fn snow_lies_on_a_lodge_that_turns_up_in_winter() {
        for (day, snowy) in [(1.5, false), (14.5, true)] {
            let mut sim = lived_in(day, 1);
            let lodge = lodges(&mut sim).remove(0);
            let blocks = lodge.blocks(&sim.world.land);
            let tops = blocks.iter().filter(|(p, b)| {
                *b == Block::Lodge && !blocks.contains(&(*p + IVec3::Y, Block::Lodge)) && p.y >= lodge.middle.y
            });
            let (all, under) =
                tops.fold((0, 0), |(all, under), (p, _)| (all + 1, under + i32::from(sim.world.snow_above(*p) > 0)));
            assert!(if snowy { under > all / 2 } else { under == 0 }, "day {day}: snow on {under} of {all}");
        }
    }

    #[test]
    fn there_is_no_snow_or_ice_in_the_room_of_a_new_lodge() {
        for block in [Block::Snow, Block::Snow5, Block::ThickIce, Block::BirchLog] {
            assert!(gives_way(block, Block::Air) && !gives_way(Block::Stone, Block::Air), "{block:?}");
        }
    }

    /// A lodge at a lake in deep winter that nobody lives in anymore, with its way in and out.
    fn in_winter() -> (Sim, [IVec3; 2]) {
        let mut sim = lived_in(14.5, 1);
        sim.entities.animals.clear();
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
        sim.entities.animals.push(beaver);
        sim.tick_lodges();
        assert_eq!(holes.map(|p| sim.world.at(p)), [Some(Block::Water); 2]);
        sim.entities.animals.clear();
        // At night, as the sun could keep it open.
        sim.time = 14.0 * DAY;
        let weather = sim.weather();
        let chunks: HashSet<_> = holes.into_iter().map(|p| ChunkPos::of_block(p.x, p.z)).collect();
        // Days later.
        for (_, &pos) in (0..150).flat_map(|i| chunks.iter().map(move |pos| (i, pos))) {
            sim.around.world.pass_heat(pos, &weather, &sim.around.heat, 100.0);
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
                assert!(sim.turn().tick_den(&mut beaver));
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
        sim.entities.me.player.pos = first.xz().with_y(66.0);
        sim.animals.ecology.lodges.squares.clear();
        settle(&mut sim);
        assert!(lodges(&mut sim).iter().all(|l| l.xz().distance(first.xz()) >= TURNS_UP));
    }

    #[test]
    fn a_tree_that_became_a_giant_is_not_felled() {
        for (stage, falls) in [(crate::saplings::Stage::Full, 1), (crate::saplings::Stage::Giant, 0)] {
            let mut sim = made::sim(1, 2);
            let p = sim.entities.me.player.pos.floor().as_ivec3();
            let ground = p.with_y(sim.world.ground(p.x, p.z).unwrap());
            sim.clear_trees(p.x, p.z, 20);
            assert!(sim.grow_at(ground, Block::LarchSapling, stage));
            let lodge = Lodge {
                middle: ground,
                out: IVec3::X,
                unfinished: false,
                dry: false,
                residents: 1,
                trees: vec![ground + IVec3::Y],
                stack: Vec::new(),
                left: None,
            };
            assert_eq!(lodge.standing(&sim.world).count(), falls);
        }
    }
}
