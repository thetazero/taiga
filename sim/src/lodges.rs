//! Beavers' lodges: heaps of sticks and mud in the water, with a dry room that's only reached from underwater. Around
//! them are the stumps of trees that they felled, and in front, underwater, a pile of branches for when they don't find
//! enough to eat.
//!
//! Beavers only do anything on loaded land. Elsewhere they're numbers, and lodges and trees stay as they are. As land
//! loads, all is as if they had lived there meanwhile. The land decides where lodges go: a square of it has one place for
//! one at most, and if beavers live there as it loads, there's a lodge that looks long lived in. `World::fell_shares` fells
//! the trees that they ate.
//!
//! Those that settle near such a place on loaded land build one there: they fell trees, carry the logs there one by one, and
//! it grows with each.
//!
//! What's on a pile is the branches that are in the world, which beavers bring and eat by the rules in `bank`. While its land
//! isn't loaded, that's in the bank of the region, and beavers bring their share of it along as they become real.

use crate::animals::{Animal, Doing, Kind, RESTLESS, TURNS_UP};
use crate::bank::{STORES, block_kcal, full_for_one};
use crate::block::is_work;
use crate::body::GAP;
use crate::burrows::toward;
use crate::chunk::{SIZE, in_chunk};
use crate::digging::Dug;
use crate::drops::Drop;
use crate::ecology::{DAYS, HUNGRY, UNSEEN};
use crate::food::Batch;
use crate::generate::{Species, TREE_CELL, Tree};
use crate::hash::{HashMap, HashSet};
use crate::noise::{hash01, place_hash, place_hash01};
use crate::paths::{self, Aim, Through};
use crate::players::Crowd;
use crate::ranks::Sorts;
use crate::senses::Creature;
use crate::torus::settle_chunk;
use crate::{Block, ChunkPos, DAY, FLAT_SIDES, Flat, Item, Land, Point, Sim, Sound, TICK, World, fish, heading};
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
/// How likely they fell a tree for a lodge that they build in a step while nobody sees it.
const FELLS_ONE: f32 = 0.1;
/// How many logs a tree is that nobody sees them fell, and how many blocks of a lodge they make of one, with mud and sticks:
/// all of it takes about 13 logs, which even a lake with
/// few trees has.
const TREE_LOGS: usize = 8;
const LOG_BUILDS: usize = 16;
/// How close to a block that they add nothing that moves may be, in blocks.
const BUILDS_FROM: f32 = 2.0;
/// The most blocks that a pile is.
const BIGGEST_PILE: usize = 14;
/// How far out the way into a lodge starts.
const OUTSIDE: i32 = 6;
/// How fast beavers swim through it, and when they're scared.
const SWIMS: f32 = 1.8;
const DARTS: f32 = 4.0;
/// And how fast they move with a log.
const CARRIES: f32 = 1.5;
/// Seconds that they stay by the pile, and in between, when they live on it: the least and the most.
const EATS: f32 = 5.0;
const RESTS: (f32, f32) = (40.0, 120.0);
/// How far from the middle of a tree they gnaw at it, in blocks, and seconds between two.
const GNAWS_FROM: f32 = 1.4;
/// How much fuller it is once it gnawed through a trunk, 0 to 1.
pub(crate) const GNAWED: f32 = 0.2;
pub(crate) const UNTIL_NEXT: f32 = 45.0;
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
    /// Whether its pile is loaded, how many blocks were on it when it was last looked at, and whether they're to add more.
    has_pile_here: bool,
    pile: usize,
    has_room: bool,
    /// Whether what's on it counts as banked by those that are only numbers, as it isn't loaded.
    pub(crate) is_banked: bool,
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

/// How many blocks of a lodge they build in so many days while nobody sees it.
fn builds(days: f32) -> usize {
    (days * FELLS_ONE / DAYS * (TREE_LOGS * LOG_BUILDS) as f32) as usize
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
            has_pile_here: false,
            pile: 0,
            has_room: false,
            is_banked: false,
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

    /// Whether its land is loaded.
    fn is_here(&self) -> bool {
        self.left.is_none()
    }

    /// Whether there's a pile that beavers can bring branches to.
    fn takes_branches(&self) -> bool {
        self.has_pile_here && !self.unfinished && !self.dry
    }

    /// Whether the bank of those that live here isn't full, if so much is on the pile, and there's `room` for so many more.
    fn lacks_branches(&self, pile: usize, room: usize) -> bool {
        room > 0 && (pile as f32) < self.residents.max(1) as f32 * STORES
    }

    /// Whether a beaver that lives here is to eat from its pile, and there's any.
    fn feeds(&self, animal: &Animal) -> bool {
        animal.lives_on_bank() && self.takes_branches() && self.pile > 0
    }

    /// The chunks that it and its pile are in.
    pub(crate) fn chunks(&self) -> impl Iterator<Item = ChunkPos> {
        self.chunks_within(8)
    }

    /// Those that it's in itself.
    pub(crate) fn own_chunks(&self) -> impl Iterator<Item = ChunkPos> {
        self.chunks_within(4)
    }

    fn chunks_within(&self, far: i32) -> impl Iterator<Item = ChunkPos> {
        let sides = [-far, far];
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
    /// Where all animals are, by their `tag`, while some build one: each of them is on its own as it's its turn.
    others: Vec<(u32, Flat)>,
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

    /// Whether the bank isn't full of a beaver at a place, that has so many kcal with it. Without a pile, that's all it has.
    pub(crate) fn has_room_for_more(&self, pos: Flat, banked: f32) -> bool {
        match self.home(pos).map(|i| &self.all[i]).filter(|l| l.takes_branches()) {
            Some(lodge) => lodge.has_room,
            None => banked < full_for_one(),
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

    /// How many blocks of branches are in a lodge's pile.
    fn pile_of(&self, lodge: &Lodge) -> usize {
        lodge.stack.iter().filter(|p| self.at(**p) == Some(Block::Branches)).count()
    }

    /// Where more can go on it.
    fn room_on_pile(&self, lodge: &Lodge) -> impl Iterator<Item = IVec3> {
        lodge.stack.iter().copied().filter(|p| self.at(*p).is_some_and(Block::is_water))
    }

    /// Whether beavers there are to bring more.
    fn lacks_branches(&self, lodge: &Lodge) -> bool {
        lodge.takes_branches() && lodge.lacks_branches(self.pile_of(lodge), self.room_on_pile(lodge).count())
    }

    /// Put a block of branches on a lodge's pile. Returns whether there was room.
    fn add_branches(&mut self, lodge: &Lodge) -> bool {
        let free = self.room_on_pile(lodge).next();
        free.map(|p| self.rework(p, Block::Branches)).is_some()
    }

    /// Take one off. Returns whether there was any.
    pub(crate) fn take_branches(&mut self, lodge: &Lodge) -> bool {
        let top = lodge.stack.iter().rfind(|p| self.at(**p) == Some(Block::Branches));
        top.map(|&p| self.rework(p, Block::Water)).is_some()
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

impl Sim {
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

    /// Beavers keep their ways in and out open.
    fn keep_open(&mut self) {
        let lodges = &self.animals.ecology.lodges;
        let beavers = self.animals.living().filter(|a| a.kind.has_lodge());
        let lived_in: HashSet<_> =
            beavers.filter_map(|a| lodges.home(a.pos.xz())).filter(|&i| !lodges.all[i].unfinished).collect();
        let holes: Vec<_> = lived_in.into_iter().flat_map(|i| lodges.all[i].holes()).collect();
        for p in holes {
            if self.world.ice_in(p).is_some() {
                self.world.open_ice(p);
            }
        }
    }

    /// The lodge that a beaver brings logs to: the one that it felled a tree for, or picked one up for, or else its home.
    fn works_on(&self, animal: &Animal) -> Option<usize> {
        let lodges = &self.animals.ecology.lodges;
        let same = |l: &Lodge| !l.dry && Some(l.middle) == animal.works_on;
        lodges.all.iter().position(same).or_else(|| lodges.home(animal.pos.xz()))
    }

    /// How many beavers live in a lodge, or would in a new one: also those that are yet to have room.
    fn beavers_by(&self, lodge: &Lodge) -> usize {
        let lodges = &self.animals.ecology.lodges;
        let living = self.animals.living().filter(|a| a.kind.has_lodge()).map(|a| a.pos.xz());
        living
            .chain(self.populations.waiting_for_room(Kind::Beaver))
            .filter(|at| lodges.could_live_in(lodge, *at))
            .count()
    }

    /// See whether there's a lodge in the next square whose land was loaded.
    pub(crate) fn look_at_squares(&mut self) {
        // It's to be known how many live there.
        if !self.animals.are_aside()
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
        self.animals.all = (0..count).map(|_| Animal::at(Kind::Beaver, at)).collect();
        self.look_at_square(square);
    }

    /// There's a lodge if beavers live where the place for one is, unless there's one near, or a player is or has been. If
    /// there's none, some can build one later.
    fn look_at_square(&mut self, square: Square) {
        let Some(mut lodge) = place_in(&self.world.land, square) else { return };
        let at = lodge.xz();
        let residents = self.beavers_by(&lodge);
        let players = self.whereabouts();
        let mut left = self.boats.iter().map(|b| b.pos.xz()).chain(self.sleds.iter().map(|s| s.pos.xz()));
        let is_free = players.distance(at) >= TURNS_UP
            && left.all(|p| p.distance(at) >= CLEAR)
            && self.animals.ecology.lodges.is_apart(&lodge);
        let lived_in = residents > 0 && is_free && self.world.build_lodge(&mut lodge, residents, &players);
        let lodges = &mut self.animals.ecology.lodges;
        if lived_in { lodges.all.push(lodge) } else { lodges.places.push(lodge) }
    }

    /// Grown beavers without a lodge begin to build one if there's a place for it near them, unless they're on their way
    /// elsewhere.
    fn begin_lodges(&mut self) {
        let lodges = &mut self.animals.ecology.lodges;
        let is_homeless = |a: &&Animal| a.kind.has_lodge() && !a.is_dead() && !a.is_young() && a.bound.is_none();
        for beaver in self.animals.all.iter().filter(is_homeless) {
            let at = beaver.pos.xz();
            if lodges.home(at).is_some() {
                continue;
            }
            let near = |l: &Lodge| l.is_home(at) && lodges.is_apart(l);
            if let Some(i) = lodges.places.iter().position(near) {
                // If something is in the way, it's looked at again once its land is.
                let mut lodge = lodges.places.swap_remove(i);
                lodge.look_at_water(&self.world.land);
                if !lodge.dry && self.world.has_room_for(&lodge) {
                    (lodge.unfinished, lodge.residents) = (true, 1);
                    lodges.all.push(lodge);
                }
            }
        }
    }

    /// All that moves about, which nothing is to be built into.
    fn those_around(&self) -> Crowd {
        let mut all = self.whereabouts();
        // Those that doze are aside while everyone sleeps.
        all.0.extend(self.animals.all.iter().chain(&self.animals.aside).map(|a| a.pos.xz()));
        // They're long.
        let sections = self.boats.iter().flat_map(|b| (0..b.len()).map(|i| b.place(b.room_at(i, 0)).xz()));
        all.0.extend(sections);
        all.0.extend(self.sleds.iter().map(|s| s.pos.xz()));
        all
    }

    /// Before animals have their turns: where all of them are, if any build a lodge.
    pub(crate) fn note_who_is_by_lodges(&mut self) {
        let builds = self.animals.ecology.lodges.all.iter().any(|l| l.unfinished && l.is_here());
        let all = self.animals.all.iter().filter(|_| builds).map(|a| (a.tag(), a.pos.xz()));
        self.animals.ecology.lodges.others = all.collect();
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

    /// The land of a lodge was loaded again: how much of it is built by now.
    fn come_back_to(&mut self, i: usize, left: f64) {
        // Nobody lives there anymore if it's dry by now.
        self.animals.ecology.lodges.all[i].look_around(&self.world.land);
        let residents = self.beavers_by(&self.animals.ecology.lodges.all[i]);
        let around = self.those_around();
        let lodge = &mut self.animals.ecology.lodges.all[i];
        (lodge.left, lodge.residents) = (None, residents);
        // Not from nothing, if there's no wood.
        if lodge.unfinished && residents > 0 && lodge.standing(&self.world).next().is_some() {
            let days = ((self.time - left) / DAY) as f32;
            self.world.raise(lodge, builds(days), &around);
        }
    }

    /// Those that live by a lodge put on its pile what they banked before they were real, in whole blocks. The rest is still
    /// theirs, each as much.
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
        self.animals.all = all;
    }

    /// What was on the pile of a lodge that isn't loaded anymore goes to those that live there and are still real, each as much.
    /// Returns whether there are any.
    fn share_out(&mut self, i: usize, kcal: f32) -> bool {
        let lodges = &self.animals.ecology.lodges;
        let lives_here = |a: &&mut Animal| a.kind.has_lodge() && !a.is_dead() && lodges.home(a.pos.xz()) == Some(i);
        let mut residents: Vec<_> = self.animals.all.iter_mut().filter(lives_here).collect();
        let each = kcal / residents.len().max(1) as f32;
        residents.iter_mut().for_each(|a| a.banked += each);
        !residents.is_empty()
    }

    /// See to the pile of a lodge as it's loaded, or have what was on it be banked elsewhere if it isn't anymore: by those that
    /// still live there, or else by the region.
    fn see_to_pile(&mut self, i: usize) {
        let lodge = &mut self.animals.ecology.lodges.all[i];
        let is_here = lodge.chunks().all(|pos| self.world.is_snowed(pos));
        let was_here = std::mem::replace(&mut lodge.has_pile_here, is_here);
        if !is_here {
            let (at, kcal) = (lodge.xz(), std::mem::take(&mut lodge.pile) as f32 * block_kcal());
            if was_here && !lodge.unfinished {
                let is_banked = self.share_out(i, kcal) || self.populations.bank(at, kcal);
                self.animals.ecology.lodges.all[i].is_banked = is_banked;
            }
            return;
        }
        if !was_here {
            lodge.look_around(&self.world.land);
            // Beavers have that with them, or it went to the bank of the region, and they bring it back.
            if std::mem::take(&mut lodge.is_banked) {
                while self.world.take_branches(lodge) {}
            }
        }
        self.fill_pile(i);
        let lodge = &mut self.animals.ecology.lodges.all[i];
        (lodge.pile, lodge.has_room) = (self.world.pile_of(lodge), self.world.lacks_branches(lodge));
    }

    /// Beavers without a pile have one bank between them in each region, as those have that are only numbers: the young, which
    /// start without anything, live on it too. What one had that died goes to those that it lived with.
    fn share_banks(&mut self) {
        let of_dead = self.animals.all.iter_mut().filter(|a| a.is_dead() && a.banked > 0.0);
        let mut left: Vec<_> = of_dead.map(|a| (a.pos.xz(), std::mem::take(&mut a.banked))).collect();
        left.retain(|&(at, kcal)| {
            let home = self.animals.ecology.lodges.home(at);
            let home = home.filter(|&i| self.animals.ecology.lodges.all[i].takes_branches());
            !home.is_some_and(|i| self.share_out(i, kcal))
        });
        let Some(regions) = self.populations.regions_mut() else { return };
        let lodges = &self.animals.ecology.lodges;
        let has_pile = |a: &Animal| lodges.home(a.pos.xz()).is_some_and(|i| lodges.all[i].takes_branches());
        let mut banks = HashMap::<usize, (f32, Vec<&mut Animal>)>::default();
        for beaver in self.animals.all.iter_mut().filter(|a| a.kind.has_lodge() && !a.is_dead()) {
            if !has_pile(beaver)
                && let Some(region) = regions.bank_near(beaver.pos.xz())
            {
                let (kcal, beavers) = banks.entry(region).or_default();
                *kcal += beaver.banked;
                beavers.push(beaver);
            }
        }
        for (at, more) in left {
            match regions.bank_near(at).and_then(|region| banks.get_mut(&region)) {
                Some((kcal, _)) => *kcal += more,
                None => regions.add_to_bank(at, more),
            }
        }
        for (kcal, mut beavers) in banks.into_values() {
            let each = kcal / beavers.len() as f32;
            beavers.iter_mut().for_each(|a| a.banked = each);
        }
    }

    /// Tell the numbers how much beavers banked on loaded land.
    fn read_banks(&mut self) {
        let Some(regions) = self.populations.regions_mut() else { return };
        let here = self.animals.ecology.lodges.all.iter().filter(|l| l.has_pile_here);
        let piles = here.map(|l| (l.xz(), l.pile as f32 * block_kcal()));
        let beavers = self.animals.living().filter(|a| a.banked > 0.0).map(|a| (a.pos.xz(), a.banked));
        regions.read_banks(piles.chain(beavers));
    }

    /// Let a step of `ecology` pass for lodges that are being built: if no player sees them, beavers fell a tree nearby.
    pub(crate) fn build_unseen(&mut self) {
        let players = self.whereabouts();
        for i in 0..self.animals.ecology.lodges.all.len() {
            let lodge = &self.animals.ecology.lodges.all[i];
            let builds = lodge.unfinished && lodge.is_here() && lodge.residents > 0;
            if !builds || players.distance(lodge.xz()) <= UNSEEN {
                continue;
            }
            let Some(tree) = lodge.standing(&self.world).next() else { continue };
            if self.animals.ecology.random.next() > FELLS_ONE {
                continue;
            }
            let around = self.those_around();
            self.world.fell(&tree);
            self.world.raise(&mut self.animals.ecology.lodges.all[i], TREE_LOGS * LOG_BUILDS, &around);
        }
    }

    /// See to the lodges on loaded land.
    pub(crate) fn tick_lodges(&mut self) {
        // Those that doze aren't known while they're aside.
        let is_aside = self.animals.are_aside();
        for i in 0..self.animals.ecology.lodges.all.len() {
            let lodge = &mut self.animals.ecology.lodges.all[i];
            match (self.world.has_land_around(lodge.middle.xz(), REACHES), lodge.left) {
                (true, Some(left)) if !is_aside => self.come_back_to(i, left),
                (false, None) => lodge.left = Some(self.time),
                _ => {}
            }
            // It would seem that nobody lives there.
            if !is_aside {
                self.see_to_pile(i);
            }
        }
        if !is_aside {
            self.share_banks();
            self.read_banks();
        }
        self.keep_open();
    }

    /// Whether a lodge is built, and nothing is in the way into it, but for ice, which they break.
    fn is_open(&self, lodge: &Lodge) -> bool {
        let clear = |p: IVec3| self.world.at(p).is_some_and(|b| !b.is_solid() || b.is_ice());
        !lodge.unfinished
            && lodge.tunnel().into_iter().all(clear)
            && clear(lodge.middle)
            && clear(lodge.middle + lodge.out)
    }

    /// Where a beaver that's come near a player is, if it's in its lodge: which it is if it's asleep, or it's too cold out
    /// for it.
    pub(crate) fn in_lodge(&self, animal: &Animal) -> Option<(Den, Point)> {
        let lodges = &self.animals.ecology.lodges;
        let lodge = &lodges.all[lodges.home(animal.pos.xz())?];
        let in_bed = self.is_too_cold_out(animal.kind, animal.pos) || animal.kind.sleeps(self.hour(), animal.habit);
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
        let tired = animal.kind.sleeps(self.hour(), animal.habit);
        let stays_in = tired || animal.waits_for_warmth();
        let hungry = lodge.feeds(animal);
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
        let wants_pile = scared || brings || iced || (hungry && !tired && den.wait <= 0.0);
        let leaves = !stays_in && !hungry && !scared && !brings && animal.fear < -3.0;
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
            if !scared {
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
            animal.fear -= animal.since_it_decided();
        }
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

    /// An animal lets go of the log or the cone that it carries, if it does.
    pub(crate) fn drop_log(&mut self, animal: &mut Animal) {
        if let Some(log) = animal.carries.take() {
            let item = if log.cones().is_some() { Item::Cone } else { Item::Block(log) };
            self.drop_item(item, Batch { rot: 0.0, count: 1 }, animal.middle());
        }
    }

    /// Or puts it on the pile, where it is, or on the lodge that it builds. If there's no room there yet, it keeps it, but it
    /// lets go of what doesn't fit on the pile.
    fn store_log(&mut self, animal: &mut Animal, i: usize) {
        let Some(log) = animal.carries else { return };
        if self.animals.ecology.lodges.all[i].unfinished {
            let mut around = self.those_around();
            let others = self.animals.ecology.lodges.others.iter().filter(|(tag, _)| *tag != animal.tag());
            around.0.extend(others.map(|(_, at)| *at));
            if !self.world.raise(&mut self.animals.ecology.lodges.all[i], LOG_BUILDS, &around) {
                return;
            }
        } else if !(animal.banks_log(&self.animals.ecology.lodges.all[i])
            || self.world.add_branches(&self.animals.ecology.lodges.all[i]))
        {
            return self.drop_log(animal);
        }
        animal.carries = None;
        self.block_noise(Sound::Place, log, animal.pos.floor().as_ivec3());
    }

    /// One at the pile eats a block of it, if it didn't find enough elsewhere. There's none while its land isn't all loaded,
    /// as that's banked elsewhere then.
    fn eat_branches(&mut self, animal: &mut Animal, i: usize) {
        let has_pile = self.animals.ecology.lodges.all[i].takes_branches();
        if has_pile && animal.lives_on_bank() {
            animal.eats(self.world.eat_branches(&self.animals.ecology.lodges.all[i]));
        }
    }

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
        let rests = (animal.waits_for_warmth() || lodge.feeds(animal)) && animal.fear <= 0.0;
        let brings = animal.carries.is_some() && animal.fear <= 0.0 && animal.keeps_log <= 0.0;
        let open = self.is_open(lodge);
        if !(brings || (open && (flees || tired || rests))) {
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
        let i = self.works_on(animal)?;
        // The young don't.
        let fears = animal.is_young() || animal.fear > 0.0 || animal.kind.sleeps(self.hour(), animal.habit);
        let lodge = &self.animals.ecology.lodges.all[i];
        let middle = lodge.middle;
        // What it needs comes first, and once the bank is full, that's all it cuts.
        let banks = animal.food >= HUNGRY && self.world.lacks_branches(lodge);
        let lacks = banks || lodge.unfinished && lodge.is_here();
        // It brings what it has first.
        if fears || animal.carries.is_some() || !lacks {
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
            return Some(animal.walk(&self.world, 1.5));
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
    /// Whether it spends the cold in a lodge.
    pub(crate) fn has_lodge(self) -> bool {
        self == Kind::Beaver
    }
}

impl Animal {
    /// Whether it's on its way to the pile of its lodge with a log. Squirrels carry cones.
    pub(crate) fn brings_log(&self) -> bool {
        self.kind.has_lodge() && self.carries.is_some()
    }

    /// Whether it rather stays in its lodge, as it's too cold outside, and it isn't starving.
    fn waits_for_warmth(&self) -> bool {
        self.keeps_in && self.food > RESTLESS
    }

    /// It keeps what's in its log for the pile of a lodge, if that's banked elsewhere now, as not all of its land is loaded.
    /// Returns whether it does.
    fn banks_log(&mut self, lodge: &Lodge) -> bool {
        let banks = !lodge.unfinished && !lodge.dry && !lodge.has_pile_here;
        if banks {
            self.banked += block_kcal();
        }
        banks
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
        sim.animals.all = (0..count).map(|_| Animal::at(Kind::Beaver, at.with_y(65.0))).collect();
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

    #[test]
    fn beavers_that_become_real_have_a_lodge_as_if_they_had_long_lived_there() {
        let mut sim = lake(12.5, 0);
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
        assert_eq!(lodge.residents, 3, "they fell trees right away if they need to");
        assert!(stumps >= 3, "{stumps}");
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
        sim.animals.all[0].pos += Vec3::X * 12.0;
        sim.find_squares();
        sim
    }

    /// A beaver gets to the lodge with a log. Returns whether there was room for it.
    fn bring_log(sim: &mut Sim) -> bool {
        let mut beaver = sim.animals.all[0].clone();
        beaver.carries = Some(Block::BirchLog);
        sim.store_log(&mut beaver, 0);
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
        sim.player.pos = Point::from(middle.as_vec3() + 0.5);
        assert!((0..100).any(|_| !bring_log(&mut sim)), "it keeps its log if somebody is there");
        assert!(built(&sim) > 0 && lodges(&mut sim)[0].unfinished);
        sim.player.pos += Vec3::X * 20.0;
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
        let by = sim.animals.all[0].pos.xz();
        assert!(sim.those_around().distance(by) < 1.0);
        sim.animals.aside = std::mem::take(&mut sim.animals.all);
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
    fn nothing_is_built_into_other_animals() {
        let mut sim = begun();
        beavers(&mut sim, 2);
        let by = sim.animals.all[1].pos.xz();
        sim.animals.all.iter_mut().zip(1..).for_each(|(a, tag)| a.tag = tag);
        sim.note_who_is_by_lodges();
        // As in a turn of the first.
        let mut beaver = sim.animals.all[0].clone();
        sim.animals.all.clear();
        for _ in 0..100 {
            beaver.carries = Some(Block::BirchLog);
            sim.store_log(&mut beaver, 0);
        }
        assert!(beaver.carries.is_some() && built(&sim) > 0);
        let is_by = |p: IVec3| Flat::from(p.as_vec3().xz() + 0.5).distance(by) < BUILDS_FROM;
        let blocks = sim.animals.ecology.lodges.all[0].blocks(&sim.world.land);
        assert!(!blocks.iter().any(|&(p, block)| is_by(p) && block == Block::Lodge && sim.world.at(p) == Some(block)));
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
    fn what_players_put_where_a_pile_goes_stays() {
        let mut sim = lake(1.5, 1);
        let lodge = lodges(&mut sim).remove(0);
        assert!(lodge.stack.len() > 4);
        let put = [Block::Ladder, Block::Sign, Block::Stone];
        put.iter().zip(&lodge.stack).for_each(|(&block, &p)| sim.world.set(p, block));
        while sim.world.add_branches(&lodge) {}
        assert!(put.iter().zip(&lodge.stack).all(|(&block, &p)| sim.world.at(p) == Some(block)));
        assert!(sim.world.pile_of(&lodge) > 0);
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
        // Its walls go around what grew there, but its room has to be open.
        assert!([Block::SpruceLog, Block::Stump, Block::Mud].iter().all(|b| makes_room(*b, Block::Lodge)));
        assert!(!makes_room(Block::Mud, Block::Air));
    }

    #[test]
    fn snow_lies_on_a_lodge_that_turns_up_in_winter() {
        for (day, snowy) in [(1.5, false), (14.5, true)] {
            let mut sim = lake(day, 1);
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
        sim.animals.ecology.lodges.squares.clear();
        settle(&mut sim);
        assert!(lodges(&mut sim).iter().all(|l| l.xz().distance(first.xz()) >= TURNS_UP));
    }

    #[test]
    fn they_build_while_nobody_sees_it() {
        assert_eq!(builds(0.0), 0);
        assert!(builds(1.0) > 100);
    }

    #[test]
    fn a_pile_has_room_for_the_banks_of_a_family() {
        assert!(4.0 * STORES < BIGGEST_PILE as f32);
    }

    #[test]
    fn beavers_without_a_pile_bank_as_much_by_themselves() {
        let mut lodges = Lodges { all: vec![Lodge::new(IVec3::ZERO, IVec3::X)], ..Default::default() };
        lodges.all[0].has_pile_here = true;
        let (home, away) = (lodges.all[0].xz(), lodges.all[0].xz() + Vec2::X * 5000.0);
        // With one, it goes by what's on that.
        assert!(!lodges.has_room_for_more(home, 0.0));
        assert!(lodges.has_room_for_more(away, 0.9 * full_for_one()));
        assert!(!lodges.has_room_for_more(away, full_for_one()));
        lodges.all[0].unfinished = true;
        assert!(lodges.has_room_for_more(home, 0.0));
    }

    #[test]
    fn what_is_banked_goes_from_the_numbers_to_a_pile_and_back() {
        let mut sim = lake(4.0, 1);
        sim.populations.set(crate::regions::GOOD_LAND.clone(), &sim.world.chunks);
        // What was on it before is in the bank of the region already.
        assert!(sim.world.add_branches(&sim.animals.ecology.lodges.all[0]));
        let lodge = &mut lodges(&mut sim)[0];
        (lodge.is_banked, lodge.has_pile_here) = (true, false);
        let pos = lodge.chunks().next().expect("it's somewhere");
        sim.animals.all[0].banked = 2.5 * block_kcal();
        sim.tick_lodges();
        let left = sim.animals.all[0].banked / block_kcal();
        assert!(branches(&sim) == 2 && (left - 0.5).abs() < 1e-3, "{left}");
        let banked = |sim: &Sim| sim.populations.regions().unwrap().all.iter().map(|r| r.bank).sum::<f32>();
        let before = banked(&sim);
        sim.world.fall_behind(pos);
        sim.tick_lodges();
        // Only once.
        sim.tick_lodges();
        let (more, with_it) = ((banked(&sim) - before) / block_kcal(), sim.animals.all[0].banked / block_kcal());
        assert!(more.abs() < 0.01 && (with_it - 2.5).abs() < 0.01, "it's still there, and keeps it: {more} {with_it}");
        sim.world.catch_up(&[pos]);
        sim.tick_lodges();
        assert_eq!(branches(&sim), 2, "it puts it back");
        // Once it's gone too, it's for others to bring.
        sim.animals.all.clear();
        sim.world.fall_behind(pos);
        sim.tick_lodges();
        sim.tick_lodges();
        let more = (banked(&sim) - before) / block_kcal();
        assert!(lodges(&mut sim)[0].is_banked && (more - 2.0).abs() < 0.01, "{more}");
        sim.world.catch_up(&[pos]);
        sim.tick_lodges();
        assert_eq!((branches(&sim), lodges(&mut sim).len()), (0, 1));
    }

    /// How many blocks each beaver has with it.
    fn with_them(sim: &Sim) -> Vec<f32> {
        sim.animals.all.iter().map(|a| a.banked / block_kcal()).collect()
    }

    #[test]
    fn beavers_without_a_lodge_share_what_they_banked_with_the_young_and_leave_it_to_the_others() {
        let mut sim = lake(4.0, 3);
        sim.populations.set(crate::regions::GOOD_LAND.clone(), &sim.world.chunks);
        lodges(&mut sim).clear();
        sim.animals.all[0].banked = 2.1 * block_kcal();
        sim.share_banks();
        assert!(with_them(&sim).iter().all(|b| (b - 0.7).abs() < 1e-3), "{:?}", with_them(&sim));
        sim.animals.all[2].health = 0.0;
        sim.share_banks();
        sim.share_banks();
        let left = with_them(&sim);
        assert!(left[2] == 0.0 && left[..2].iter().all(|b| (b - 1.05).abs() < 1e-3), "{left:?}");
        // Those that come next get it once nobody is left.
        let banked = |sim: &Sim| sim.populations.regions().unwrap().all.iter().map(|r| r.bank).sum::<f32>();
        let before = banked(&sim);
        sim.animals.all.iter_mut().for_each(|a| a.health = 0.0);
        sim.share_banks();
        let more = (banked(&sim) - before) / block_kcal();
        assert!(with_them(&sim) == [0.0; 3] && (more - 2.1).abs() < 0.01, "{more}");
    }

    #[test]
    fn what_a_beaver_had_with_it_is_left_to_those_of_its_lodge() {
        let mut sim = lake(4.0, 2);
        sim.populations.set(crate::regions::GOOD_LAND.clone(), &sim.world.chunks);
        // Its pile was loaded.
        sim.tick_lodges();
        sim.animals.all[0].banked = 0.5 * block_kcal();
        sim.share_banks();
        assert_eq!(with_them(&sim), [0.5, 0.0], "they share their pile");
        sim.animals.all[0].health = 0.0;
        sim.share_banks();
        assert_eq!(with_them(&sim), [0.0, 0.5]);
    }

    #[test]
    fn beavers_only_fell_trees_for_the_pile_once_they_have_what_they_need() {
        let mut sim = lake(14.5, 1);
        sim.tick_lodges();
        assert!(sim.world.lacks_branches(&sim.animals.ecology.lodges.all[0]));
        let wants = |sim: &mut Sim, food: f32| {
            let mut beaver = sim.animals.all[0].clone();
            (beaver.food, beaver.habit, beaver.until_fell) = (food, 0.5, 1.0);
            sim.time = 14.5 * DAY;
            sim.fell_for(&mut beaver, &[]);
            beaver.works_on.is_some()
        };
        assert!(!wants(&mut sim, HUNGRY - 0.01) && wants(&mut sim, HUNGRY), "also in winter");
        while sim.world.lacks_branches(&sim.animals.ecology.lodges.all[0]) {
            assert!(sim.world.add_branches(&sim.animals.ecology.lodges.all[0]));
        }
        assert!(!wants(&mut sim, 1.0), "it's full");
    }

    #[test]
    fn a_beaver_eats_from_its_pile_only_if_it_did_not_find_enough() {
        let mut lodge = Lodge::new(IVec3::ZERO, IVec3::X);
        (lodge.has_pile_here, lodge.pile) = (true, 1);
        let mut beaver = Animal::at(Kind::Beaver, Vec3::ZERO);
        beaver.food = HUNGRY;
        assert!(!lodge.feeds(&beaver));
        beaver.food = 0.3;
        assert!(lodge.feeds(&beaver));
        lodge.pile = 0;
        assert!(!lodge.feeds(&beaver), "it has to go and look for food");
    }

    #[test]
    fn a_beaver_waits_for_warmth_until_it_starves() {
        let mut beaver = Animal::at(Kind::Beaver, Vec3::ZERO);
        let waits = |beaver: &mut Animal, keeps_in, food| {
            (beaver.keeps_in, beaver.food) = (keeps_in, food);
            beaver.waits_for_warmth()
        };
        assert!(waits(&mut beaver, true, 0.8) && !waits(&mut beaver, false, 0.8));
        assert!(!waits(&mut beaver, true, RESTLESS - 0.01));
    }

    #[test]
    fn a_log_brought_while_the_pile_is_banked_elsewhere_is_kept() {
        let mut sim = lake(4.0, 1);
        sim.tick_lodges();
        for (is_here, with_it, on_pile) in [(true, 0.0, 1), (false, 1.0, 1)] {
            lodges(&mut sim)[0].has_pile_here = is_here;
            let mut beaver = Animal::at(Kind::Beaver, Vec3::ZERO);
            beaver.carries = Some(Block::BirchLog);
            sim.store_log(&mut beaver, 0);
            assert_eq!((beaver.carries, beaver.banked / block_kcal(), branches(&sim)), (None, with_it, on_pile));
        }
    }

    #[test]
    fn a_lodge_reaches_less_far_than_its_pile() {
        // In the middle of a chunk.
        let count = |x: i32| {
            let lodge = Lodge::new(IVec3::new(x, 64, 8), IVec3::X);
            [lodge.own_chunks().collect::<HashSet<_>>().len(), lodge.chunks().collect::<HashSet<_>>().len()]
        };
        assert!(count(8)[0] == 1 && count(8)[1] > 1);
    }

    #[test]
    fn beavers_stop_once_their_bank_is_full_or_their_pile_has_no_room() {
        let lodge = Lodge::new(IVec3::ZERO, IVec3::X);
        let lacks = |pile, room| lodge.lacks_branches(pile, room);
        assert!(lacks(0, 3) && lacks(2, 3) && !lacks(3, 3) && !lacks(1, 0));
    }

    #[test]
    fn hungry_beavers_eat_blocks_of_their_pile() {
        let mut sim = lake(14.5, 1);
        sim.tick_lodges();
        assert!(sim.world.add_branches(&sim.animals.ecology.lodges.all[0]));
        let mut beaver = Animal::at(Kind::Beaver, Point::from(Vec3::ZERO));
        beaver.food = 0.9;
        sim.eat_branches(&mut beaver, 0);
        assert_eq!((beaver.food, branches(&sim)), (0.9, 1));
        beaver.food = 0.1;
        sim.eat_branches(&mut beaver, 0);
        assert!(beaver.food > 0.5 && branches(&sim) == 0, "{}", beaver.food);
        beaver.food = 0.1;
        sim.eat_branches(&mut beaver, 0);
        assert_eq!(beaver.food, 0.1, "there's none left");
    }

    #[test]
    fn a_tree_that_became_a_giant_is_not_felled() {
        for (stage, falls) in [(crate::saplings::Stage::Full, 1), (crate::saplings::Stage::Giant, 0)] {
            let mut sim = made::sim(1, 2);
            let p = sim.player.pos.floor().as_ivec3();
            let ground = p.with_y(sim.world.ground(p.x, p.z).unwrap());
            sim.clear_trees(p.x, p.z, 20);
            assert!(sim.grow_at(ground, Block::LarchSapling, stage));
            let lodge = Lodge { trees: vec![ground + IVec3::Y], ..Lodge::new(ground, IVec3::X) };
            assert_eq!(lodge.standing(&sim.world).count(), falls);
        }
    }
}
