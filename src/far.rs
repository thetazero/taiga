//! The view beyond the loaded chunks: the same landscape in coarser cells the
//! farther away it is. It's drawn from what the server told of it. Where that's nothing yet, there's nothing.

use crate::mesh::FACES;
use crate::textures;
use crate::workers::Workers;
use glam::{IVec3, Vec2, Vec3};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};
use taiga_sim::block::THIN_LOG;
use taiga_sim::chunk::HEIGHT;
use taiga_sim::generate::{Species, TREE_CELL, WATER_LEVEL};
use taiga_sim::land::{Afar, Rock};
use taiga_sim::rivers::STANDS;
use taiga_sim::torus::wrap_cell;
use taiga_sim::{Block, ChunkPos, FAR_VIEW, Land};

/// How far you can see at most, in blocks.
pub const MAX_DISTANCE: f32 = FAR_VIEW as f32;
/// Cells along the side of a tile: few enough that little of what's drawn is out of sight.
const CELLS: i32 = 32;
/// Width of the cells of the finest tiles, in blocks: as wide as a tree's, so each can show its tree.
const FINEST: i32 = TREE_CELL;
/// Each level's cells are twice as wide as the one before's.
const COARSEST_LEVEL: u32 = 3;
/// Where land is steep, cells are split into this many along each side, or cliffs would look like slabs.
const PARTS: i32 = 4;
/// How much higher land must be than next to it for that, in widths of a cell.
const STEEP: f32 = 1.0;
/// A tile nearer than this many times its width is split into four finer ones.
const SPLIT: f32 = 3.0;
/// The same with low graphics.
const LOW_SPLIT: f32 = 1.0;
/// Within this many blocks of where it starts, some of the far view shows between chunks: see `near_samples` in the shader.
pub const OVERLAP: f32 = 40.0;
/// Ice looks different in stages: from how thick to how thick, in blocks, it starts to show, then carries, then turns white.
pub const ICE_THIN: [f32; 2] = [0.015, 0.03];
pub const ICE_CARRIES: [f32; 2] = [0.2, 0.3];
pub const ICE_THICK: [f32; 2] = [0.55, 0.85];
/// `color[3]` of trees that turn in autumn, and how much lower it is on the sides of any tree.
pub const TURNS: u8 = 200;
pub const TREE_SIDE: u8 = 64;
/// `color[3]` of rock on cliffs, where no snow stays, and what that is on their sides.
const ROCK: u8 = 254;
pub const ROCK_SIDE: u8 = 215;
/// `color[3]` of lava, on its sides too: no snow stays on it, and it glows.
pub const LAVA: u8 = 240;
/// Added to water's `color[3]` where it steps down.
pub const WATER_SIDE: u8 = 4;
/// Water of a river that's one block deep. That has less water in it than other blocks, and no more ice than that.
pub const SHALLOW: u8 = 3;
const THREADS: usize = 4;
/// Few enough that the nearest tiles still come first when the player moves, and that uploading all of them in a frame, after
/// a long one, isn't felt.
const MAX_PENDING: usize = 16;
/// How many tiles are uploaded each second at most: as many as there can be at 30 frames per second, with `MAX_PENDING`.
const UPLOADS: f32 = 480.0;
/// A tile is drawn anew at most this often: while land is generated, more of it is known in every frame.
const REDRAW: Duration = Duration::from_millis(700);

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    /// sRGB, and for water, which of `cover::DEPTHS` it's like, with `WATER_SIDE` added where it steps down, or for land, from 128 up to 255 for the more snow stays on it.
    /// Some of the values for trees also say that they turn in autumn: see the shader.
    pub color: [u8; 4],
}

/// What's drawn of a tile, by which of `FACES` it is, so that what faces away from the eye can be left out.
#[derive(Default)]
pub struct Mesh([Vec<Vertex>; FACES.len()]);

impl Mesh {
    pub fn vertices(&self) -> Vec<Vertex> {
        self.0.concat()
    }

    /// How many faces there are of each of `FACES`, one after another.
    pub fn counts(&self) -> [u32; FACES.len()] {
        std::array::from_fn(|i| self.0[i].len() as u32 / 4)
    }
}

/// Which of `FACES` can be seen on anything inside of a box.
pub fn facing((min, max): (Vec3, Vec3), eye: Vec3) -> [bool; FACES.len()] {
    FACES.map(|(dir, ..)| {
        let dir = dir.as_vec3();
        // Of the planes that face this way, the eye is most in front of the one farthest back.
        let back = if dir.element_sum() > 0.0 { min } else { max };
        (eye - back).dot(dir) > 0.0
    })
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct TilePos {
    level: u32,
    x: i32,
    z: i32,
}

impl TilePos {
    fn cell(self) -> i32 {
        FINEST << self.level
    }

    fn width(self) -> i32 {
        CELLS * self.cell()
    }

    fn children(self) -> [Self; 4] {
        [(0, 0), (0, 1), (1, 0), (1, 1)].map(|(x, z)| Self {
            level: self.level - 1,
            x: self.x * 2 + x,
            z: self.z * 2 + z,
        })
    }

    /// The box it's inside.
    pub fn bounds(self) -> (Vec3, Vec3) {
        let min = IVec3::new(self.x, 0, self.z) * self.width();
        (min.as_vec3(), (min + IVec3::new(self.width(), HEIGHT, self.width())).as_vec3())
    }

    /// The tiles that a chunk shows in, of each level, the way around the world that's the closest to another. Those that it's
    /// right next to are among them: how far down their edges go is up to it. Some may be there several times.
    fn over(chunk: ChunkPos, center: ChunkPos) -> impl Iterator<Item = Self> {
        let size = taiga_sim::chunk::SIZE;
        let near = |v: i32, to: i32| (to + wrap_cell(v - to, size)) * size;
        let (x, z) = (near(chunk.x, center.x), near(chunk.z, center.z));
        (0..=COARSEST_LEVEL).flat_map(move |level| {
            let any = Self { level, x: 0, z: 0 };
            let sides = [-any.cell(), size - 1 + any.cell()];
            let at = move |v: i32| v.div_euclid(any.width());
            sides.into_iter().flat_map(move |dx| sides.map(|dz| Self { level, x: at(x + dx), z: at(z + dz) }))
        })
    }

    fn distance(self, from: Vec2) -> f32 {
        let (min, max) = self.bounds();
        from.distance(from.clamp(Vec2::new(min.x, min.z), Vec2::new(max.x, max.z)))
    }

    fn splits(self, from: Vec2, split: f32) -> bool {
        self.level > 0 && self.distance(from) < split * self.width() as f32
    }

    /// The tiles that cover everything within this distance.
    fn roots(from: Vec2, distance: f32) -> Vec<Self> {
        let level = COARSEST_LEVEL;
        let width = (CELLS * (FINEST << level)) as f32;
        let range = |v: f32| ((v - distance) / width).floor() as i32..=((v + distance) / width).floor() as i32;
        range(from.x)
            .flat_map(|x| range(from.y).map(move |z| Self { level, x, z }))
            .filter(|tile| tile.distance(from) < distance)
            .collect()
    }

    fn add_wanted(self, from: Vec2, split: f32, wanted: &mut Vec<Self>) {
        if self.splits(from, split) {
            self.children().iter().for_each(|child| child.add_wanted(from, split, wanted));
        } else {
            wanted.push(self);
        }
    }
}

/// The tiles to draw; `T` is what they're uploaded as.
pub struct Far<T> {
    tiles: HashMap<TilePos, T>,
    pending: HashSet<TilePos>,
    /// When those that there are were last asked for.
    asked: HashMap<TilePos, Instant>,
    land: Arc<Land>,
    /// Which of the land's edits are known, and the tiles that don't show them yet.
    edits: u64,
    stale: HashSet<TilePos>,
    meshes: Workers<TilePos, Mesh>,
    center: Option<ChunkPos>,
    /// How far there are any, in blocks.
    distance: f32,
    /// `SPLIT` or `LOW_SPLIT`.
    split: f32,
    /// The part of an upload that there was time for, but that's still to come.
    left_over: f32,
    /// What there should be, nearest first.
    wanted: Vec<TilePos>,
    /// What there is to draw for now: covers everything once, as finely as it can.
    shown: Vec<TilePos>,
}

impl<T> Far<T> {
    pub fn new(land: Arc<Land>) -> Self {
        let maker = land.clone();
        let meshes = Workers::new("far view", THREADS, move |&pos| mesh(&maker, pos));
        Self {
            tiles: HashMap::new(),
            pending: HashSet::new(),
            asked: HashMap::new(),
            land,
            edits: 0,
            stale: HashSet::new(),
            meshes,
            center: None,
            distance: MAX_DISTANCE,
            split: SPLIT,
            left_over: 0.0,
            wanted: Vec::new(),
            shown: Vec::new(),
        }
    }

    /// Catch up with where the player is, and how far they see, so many seconds after the last time. Doesn't block.
    pub fn update(
        &mut self,
        center: ChunkPos,
        distance: f32,
        low: bool,
        passed: f32,
        mut upload: impl FnMut(&Mesh) -> T,
    ) {
        let from = Vec2::new(center.x as f32 + 0.5, center.z as f32 + 0.5) * taiga_sim::chunk::SIZE as f32;
        let split = if low { LOW_SPLIT } else { SPLIT };
        let mut changed = self.center != Some(center) || self.distance != distance || self.split != split;
        if changed {
            self.center = Some(center);
            self.distance = distance;
            self.split = split;
            self.wanted.clear();
            for root in TilePos::roots(from, distance) {
                root.add_wanted(from, split, &mut self.wanted);
            }
            self.wanted.sort_by(|a, b| a.distance(from).total_cmp(&b.distance(from)));
        }
        let (uploads, left_over) = uploads(passed, self.left_over);
        self.left_over = left_over;
        for _ in 0..uploads {
            let Some((pos, mesh)) = self.meshes.made() else { break };
            self.pending.remove(&pos);
            self.tiles.insert(pos, upload(&mesh));
            changed = true;
        }
        let edits = self.land.edits_unless_busy(&mut self.edits);
        for chunk in edits {
            let made = |tile: &TilePos| self.tiles.contains_key(tile) || self.pending.contains(tile);
            self.stale.extend(TilePos::over(chunk, center).filter(made));
        }
        for &pos in &self.wanted {
            if self.pending.len() >= MAX_PENDING {
                break;
            }
            let is_due = || self.asked.get(&pos).is_none_or(|at| at.elapsed() >= REDRAW);
            let missing = !self.tiles.contains_key(&pos) || (self.stale.contains(&pos) && is_due());
            if missing && self.pending.insert(pos) {
                self.stale.remove(&pos);
                self.asked.insert(pos, Instant::now());
                self.meshes.ask(pos);
            }
        }
        if changed {
            let mut shown = Vec::new();
            for root in TilePos::roots(from, distance) {
                self.show(root, from, &mut shown);
            }
            // Those are big: much of one can be out of sight.
            shown.retain(|tile| tile.distance(from) < distance);
            // Nearest first, so that the GPU can skip what they hide.
            shown.sort_by(|a, b| a.distance(from).total_cmp(&b.distance(from)));
            self.shown = shown;
            let keep: HashSet<_> = self.wanted.iter().chain(&self.shown).copied().collect();
            self.tiles.retain(|pos, _| keep.contains(pos));
            self.asked.retain(|pos, _| keep.contains(pos) || self.pending.contains(pos));
            self.stale.retain(|pos| keep.contains(pos) || self.pending.contains(pos));
        }
    }

    /// Add what to draw for a tile's area. While the right tiles are being made,
    /// that's coarser or finer ones left from before. Returns whether the area is
    /// covered; if not, only what's there of it was added.
    fn show(&self, tile: TilePos, from: Vec2, shown: &mut Vec<TilePos>) -> bool {
        let here = self.tiles.contains_key(&tile);
        let splits = tile.splits(from, self.split);
        if here && !splits {
            shown.push(tile);
            return true;
        }
        let start = shown.len();
        let mut covered = tile.level > 0;
        if tile.level > 0 {
            for child in tile.children() {
                covered &= self.show(child, from, shown);
            }
        }
        if !covered && here {
            shown.truncate(start);
            shown.push(tile);
            covered = true;
        }
        covered
    }

    pub fn shown(&self) -> impl Iterator<Item = (TilePos, &T)> {
        self.shown.iter().map(|pos| (*pos, &self.tiles[pos]))
    }

    pub fn is_settled(&self) -> bool {
        let current = self.stale.is_empty() && self.pending.is_empty();
        self.center.is_some() && current && self.wanted.iter().all(|pos| self.tiles.contains_key(pos))
    }
}

/// How many tiles may be uploaded in a frame, so many seconds after the last, and what part of one is left over for the
/// next.
fn uploads(passed: f32, left_over: f32) -> (usize, f32) {
    let due = left_over + UPLOADS * passed;
    (due as usize, due.fract())
}

#[derive(Clone, Copy, PartialEq)]
struct Cell {
    top: f32,
    color: [u8; 4],
    /// How high the land is, without the tree on it.
    ground: f32,
}

impl Cell {
    /// What's in the middle of a square, given its lowest corner, if that's known. Trees fill it, unless they're drawn by
    /// themselves.
    fn new(land: &Land, x: i32, z: i32, width: i32, trees: bool) -> Option<Self> {
        let (x, z) = (x + width / 2, z + width / 2);
        if trees
            && let Some(tree) = land.tree(x.div_euclid(TREE_CELL), z.div_euclid(TREE_CELL))
            && tree.shows_afar()
            && let Some(color) = leaves(tree.species)
        {
            let ground = (tree.y + 1) as f32;
            // Not its full height, because it fills the cell.
            return Some(Self { top: ground + tree.height as f32 * 0.75, color, ground });
        }
        let Afar { y, top: block, level } = land.seen(x, z)?;
        let (top, color) = if y < level {
            (level as f32 + 0.875, water(level, level - y, block))
        } else {
            ((y + 1) as f32, color(block))
        };
        Some(Self { top, color, ground: top })
    }

    /// With land only as high as whole blocks that are this wide, so that there are fewer steps, and none are thin.
    fn snapped(self, width: i32) -> Self {
        let width = width as f32;
        if self.is_land() { Self { top: (self.top / width).round() * width, ..self } } else { self }
    }

    /// Whether what's under it shows where it's steep.
    fn is_land(&self) -> bool {
        self.color[3] == 255
    }
}

/// Whether land with this next to it, as wide, is drawn in smaller parts.
fn is_steep(ground: f32, beside: f32, width: i32) -> bool {
    (ground - beside).abs() >= STEEP * width as f32
}

/// A tile's cells, with one more on each side, to know how far down the edges go.
struct Cells {
    whole: Vec<Option<Cell>>,
    /// Those that are steep, in parts.
    split: Vec<Option<[Option<Cell>; (PARTS * PARTS) as usize]>>,
}

impl Cells {
    fn new(land: &Land, origin: IVec3, width: i32) -> Self {
        let trees = width != TREE_CELL;
        let all = || (-1..=CELLS).flat_map(|x| (-1..=CELLS).map(move |z| (x, z)));
        let corner = |x: i32, z: i32| (origin.x + x * width, origin.z + z * width);
        let sample = |(x, z)| {
            let (x, z) = corner(x, z);
            Cell::new(land, x, z, width, trees)
        };
        let mut cells = Self { whole: all().map(sample).collect(), split: Vec::new() };
        let part = width / PARTS;
        let split = |(x, z)| {
            let ground = cells.whole(x, z)?.ground;
            let mut beside = [(-1, 0), (1, 0), (0, -1), (0, 1)].iter().map(|(dx, dz)| (x + dx, z + dz));
            let is_split = beside.any(|(x, z)| {
                is_inside(x, z, 1) && cells.whole(x, z).is_some_and(|beside| is_steep(ground, beside.ground, width))
            });
            let (x, z) = corner(x, z);
            is_split.then(|| {
                std::array::from_fn(|i| {
                    let i = i as i32;
                    Cell::new(land, x + i / PARTS * part, z + i % PARTS * part, part, trees)
                        .map(|cell| cell.snapped(part))
                })
            })
        };
        cells.split = all().map(split).collect();
        cells
    }

    fn index(x: i32, z: i32) -> usize {
        ((x + 1) * (CELLS + 2) + z + 1) as usize
    }

    fn whole(&self, x: i32, z: i32) -> Option<Cell> {
        self.whole[Self::index(x, z)]
    }

    fn is_split(&self, x: i32, z: i32) -> bool {
        self.split[Self::index(x, z)].is_some()
    }

    /// What's at a part, counted from the tile's corner.
    fn part(&self, x: i32, z: i32) -> Option<Cell> {
        let index = Self::index(x.div_euclid(PARTS), z.div_euclid(PARTS));
        let part = x.rem_euclid(PARTS) * PARTS + z.rem_euclid(PARTS);
        self.split[index].as_ref().map_or(self.whole[index], |parts| parts[part as usize])
    }
}

/// Whether a cell is in the tile, or this close to it.
fn is_inside(x: i32, z: i32, margin: i32) -> bool {
    let range = -margin..CELLS + margin;
    range.contains(&x) && range.contains(&z)
}

/// The color of a block from far away.
pub fn color(block: Block) -> [u8; 4] {
    let [r, g, b] = textures::average(block, 1);
    let kind = match block {
        Block::Water => 0,
        Block::Lava => LAVA,
        _ => 255,
    };
    [r, g, b, kind]
}

/// How thick the ice is on water of a kind, as in the last number of `water`, by how thick it is on each of `cover::DEPTHS`.
pub fn ice_on(kind: u8, ice: [f32; 3]) -> f32 {
    if kind == SHALLOW { ice[0].min(STANDS) } else { ice[usize::from(kind)] }
}

/// The color of water with its topmost block this high up and so deep over a bottom, and which of `cover::DEPTHS` it's like,
/// or `SHALLOW`.
pub fn water(level: i32, deep: i32, block: Block) -> [u8; 4] {
    let [r, g, b, _] = match (block, textures::dark_water()) {
        (block, [r, g, b]) if block.darkens_water() => [r, g, b, 0],
        _ => color(Block::Water),
    };
    let depth = match deep {
        ..=1 if level > WATER_LEVEL => SHALLOW,
        ..=2 => 0,
        3..=5 => 1,
        _ => 2,
    };
    [r, g, b, depth]
}

fn color_of_side(block: Block) -> [u8; 4] {
    let [r, g, b] = textures::average(block, 0);
    [r, g, b, 255]
}

fn shaded([r, g, b, a]: [u8; 4], light: f32) -> [u8; 4] {
    // The shader for blocks squares light in linear color; this is about the same in sRGB.
    let [r, g, b] = [r, g, b].map(|c| (c as f32 * light.powf(2.0 / 2.2)) as u8);
    [r, g, b, a]
}

fn mesh(land: &Land, tile: TilePos) -> Mesh {
    let width = tile.cell();
    let origin = IVec3::new(tile.x, 0, tile.z) * tile.width();
    let fine = width == TREE_CELL;

    let cells = Cells::new(land, origin, width);
    let part = width / PARTS;
    // Of a part, or of a whole cell, where that's `PARTS` times as much.
    let corner = |x: i32, z: i32, y: f32| Vec3::new((origin.x + x * part) as f32, y, (origin.z + z * part) as f32);

    let mut out = Mesh::default();
    for x in 0..CELLS {
        // Tops: cells in a row that look the same are one face.
        let whole = |z: i32| cells.whole(x, z).filter(|_| !cells.is_split(x, z));
        for (start, end) in runs(CELLS, whole) {
            let Some(this) = whole(start) else { continue };
            let (min, max) =
                (corner(x * PARTS, start * PARTS, this.top), corner((x + 1) * PARTS, end * PARTS, this.top));
            add_face(&mut out, 0, min, max, this.color);
        }
    }
    for x in 0..CELLS * PARTS {
        let is_split = |z: i32| cells.is_split(x.div_euclid(PARTS), z.div_euclid(PARTS));
        let split = |z: i32| cells.part(x, z).filter(|_| is_split(z));
        for (start, end) in runs(CELLS * PARTS, split) {
            let Some(this) = split(start) else { continue };
            add_face(&mut out, 0, corner(x, start, this.top), corner(x + 1, end, this.top), this.color);
        }
    }
    for face in 2..FACES.len() {
        for row in 0..CELLS * PARTS {
            add_sides(&mut out, land, &cells, (face, row), width, corner);
        }
    }

    if fine {
        let (tx, tz) = (origin.x / TREE_CELL, origin.z / TREE_CELL);
        for tree in (tx..tx + CELLS).flat_map(|x| (tz..tz + CELLS).filter_map(move |z| land.tree(x, z))) {
            let base = Vec3::new(tree.x as f32 + 0.5, (tree.y + 1) as f32, tree.z as f32 + 0.5);
            let height = tree.height as f32;
            // A thick trunk isn't in the middle of a block.
            let stems = tree.stems().map(|(x, z, _)| Vec3::new(x as f32 + 0.5, base.y, z as f32 + 0.5));
            let stems: Vec<_> = stems.collect();
            let base = stems.iter().sum::<Vec3>() / stems.len() as f32;
            let mut tier = |radius: f32, from: f32, to: f32, color: [u8; 4]| {
                let side = Vec3::new(radius, 0.0, radius);
                let (min, max) = (base + Vec3::Y * from - side, base + Vec3::Y * to + side);
                for face in [0, 2, 3, 4, 5] {
                    add_face(&mut out, face, min, max, color);
                }
            };
            let [r, g, b, _] = shaded(color_of_side(tree.species.log()), 0.85);
            let bark = [r, g, b, 205];
            let Some(leaves) = leaves(tree.species) else {
                tier(0.5, 0.0, height, bark);
                continue;
            };
            match tree.species {
                Species::Birch => {
                    tier(THIN_LOG / 2.0, 0.0, height - 4.0, bark);
                    tier(1.4, height - 5.0, height, leaves);
                    tier(0.5, height, height + 1.0, leaves);
                }
                Species::Pine => {
                    tier(0.5, 0.0, height - 6.0, bark);
                    tier(1.5, height - 7.0, height - 4.5, leaves);
                    tier(0.5, height - 4.5, height - 4.0, bark);
                    tier(2.0, height - 4.0, height - 1.0, leaves);
                    tier(1.2, height - 1.0, height + 2.0, leaves);
                }
                Species::GiantPine => {
                    tier(1.0, 0.0, height - 2.0, bark);
                    tier(3.4, height * 0.5, height * 0.5 + 2.0, leaves);
                    tier(4.6, height * 0.5 + 4.0, height * 0.5 + 6.5, leaves);
                    tier(4.0, height - 4.0, height + 0.5, leaves);
                    tier(2.2, height + 0.5, height + 2.5, leaves);
                }
                Species::GiantLarch => {
                    tier(1.0, 0.0, height * 0.7, bark);
                    // With gaps, as between its limbs.
                    for (from, radius) in [(0.27, 4.2), (0.39, 3.8), (0.51, 3.2), (0.63, 2.5), (0.75, 1.8)] {
                        tier(radius, height * from, height * (from + 0.07), leaves);
                    }
                    tier(1.0, height * 0.7, height * 0.92, leaves);
                    tier(0.5, height * 0.92, height + 1.0, leaves);
                }
                Species::YoungSpruce | Species::BogSpruce => {
                    tier(1.0, 0.0, height * 0.6, leaves);
                    tier(0.5, height * 0.6, height + 1.0, leaves);
                }
                Species::YoungBirch | Species::YoungPine | Species::YoungLarch => {
                    let crown = (height - 2.0).max(0.0);
                    tier(THIN_LOG / 2.0, 0.0, crown, bark);
                    tier(1.0, crown, height, leaves);
                    tier(0.5, height, height + 1.0, leaves);
                }
                Species::Larch => {
                    tier(0.5, 0.0, 5.0, bark);
                    tier(1.3, 5.0, height * 0.6, leaves);
                    tier(0.9, height * 0.6, height * 0.85, leaves);
                    tier(0.5, height * 0.85, height + 1.0, leaves);
                }
                _ => {
                    tier(0.5, 0.0, 3.0, bark);
                    tier(1.9, 3.0, height * 0.55, leaves);
                    tier(1.3, height * 0.55, height * 0.8, leaves);
                    tier(0.5, height * 0.8, height + 1.0, leaves);
                }
            }
        }
    }
    out
}

/// Where things in a row are the same: from which to before which. What's `None` is left out.
fn runs<T: PartialEq>(length: i32, of: impl Fn(i32) -> Option<T>) -> impl Iterator<Item = (i32, i32)> {
    let mut at = 0;
    std::iter::from_fn(move || {
        while at < length {
            let (start, this) = (at, of(at));
            at += 1;
            if this.is_some() {
                while at < length && of(at) == this {
                    at += 1;
                }
                return Some((start, at));
            }
        }
        None
    })
}

/// The sides of all parts in a row across a tile that face one way, down to what's next to them.
fn add_sides(
    out: &mut Mesh,
    land: &Land,
    cells: &Cells,
    (face, row): (usize, i32),
    width: i32,
    corner: impl Fn(i32, i32, f32) -> Vec3,
) {
    let dir = FACES[face].0;
    let ahead = dir.x + dir.z;
    // Only the outermost parts of whole cells have sides, and those at the edge of the tile are next to another tile.
    let is_outermost = row.rem_euclid(PARTS) == if ahead > 0 { PARTS - 1 } else { 0 };
    let is_edge = row == if ahead > 0 { CELLS * PARTS - 1 } else { 0 };
    // That may be coarser or finer, so reach down further than it could be.
    let deeper = if is_edge { 3.0 * width as f32 } else { 0.0 };
    let at = |along: i32| if dir.x == 0 { (along, row) } else { (row, along) };
    let side = |along: i32| {
        let (x, z) = at(along);
        let is_split = cells.is_split(x.div_euclid(PARTS), z.div_euclid(PARTS));
        if !is_split && !is_outermost {
            return None;
        }
        let (this, beside) = (cells.part(x, z)?, cells.part(x + dir.x, z + dir.z)?.top);
        if beside.min(this.top) - deeper >= this.top {
            return None;
        }
        let thick = if is_split { width / PARTS } else { width } as f32;
        // A slope looks like what's on it, and what's steeper like what's in it, which changes along it.
        let cliff = (this.is_land() && this.top - beside > thick).then_some(along.div_euclid(PARTS));
        Some((this.top, this.color, beside, thick, cliff))
    };
    for (start, end) in runs(CELLS * PARTS, side) {
        let Some((top, color, beside, thick, cliff)) = side(start) else { continue };
        let ((x0, z0), (x1, z1)) = (at(start), at(end - 1));
        let bottom = beside.min(top) - deeper;
        let mut add = |from: f32, to: f32, color: [u8; 4]| {
            add_face(out, face, corner(x0, z0, from), corner(x1 + 1, z1 + 1, to), color);
        };
        let middle = corner(x0, z0, 0.0).as_ivec3() + (thick / 2.0) as i32;
        let Some((ground, rock)) = cliff.and_then(|_| land.rock(middle.x, middle.z)) else {
            add(bottom, top, color);
            continue;
        };
        let layers = layers(top.min((ground + 1) as f32) - thick, beside, thick, &rock);
        add(layers.first().map_or(bottom, |layer| layer.1), top, color);
        for (from, to, block) in layers {
            let [r, g, b, _] = color_of_side(block);
            add(if from <= beside { bottom } else { from }, to, [r, g, b, ROCK]);
        }
    }
}

/// The layers of rock that show on a cliff, from the top down, in steps this thick: from where to where, and of what.
fn layers(top: f32, bottom: f32, thick: f32, rock: &Rock) -> Vec<(f32, f32, Block)> {
    let mut layers = Vec::new();
    let mut to = top;
    while to > bottom {
        let Some(block) = rock.at(to as i32 - 1) else { break };
        let mut from = to - thick;
        while from > bottom && rock.at(from as i32 - 1) == Some(block) {
            from -= thick;
        }
        layers.push((from.max(bottom), to, block));
        to = from;
    }
    layers
}

/// The color of a tree's leaves, if it has any.
pub fn leaves(species: Species) -> Option<[u8; 4]> {
    // Up close, leaves shade each other.
    let [r, g, b, _] = shaded(color(species.leaves()?), 0.85);
    let kind = if species.loses_leaves() { TURNS } else { 205 };
    Some([r, g, b, kind])
}

/// Add one of the `FACES` of a box.
fn add_face(out: &mut Mesh, face: usize, min: Vec3, max: Vec3, color: [u8; 4]) {
    let (dir, right, up, light) = FACES[face];
    let (center, half) = ((min + max) / 2.0, (max - min) / 2.0);
    let mut color = shaded(color, light);
    if dir != IVec3::Y && color[3] < 128 {
        color[3] += WATER_SIDE;
    } else if dir != IVec3::Y {
        // Snow hardly stays on the sides of trees; those of the ground are only steps in a slope.
        color[3] = match color[3] {
            255 => 220,
            ROCK => ROCK_SIDE,
            LAVA => LAVA,
            tree => tree - TREE_SIDE,
        };
    }
    out.0[face].extend([(-1, -1), (1, -1), (1, 1), (-1, 1)].map(|(r, u)| {
        let pos = center + half * (dir + right * r + up * u).as_vec3();
        Vertex { pos: pos.to_array(), color }
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use taiga_sim::made;
    use taiga_sim::torus::AROUND;

    #[test]
    fn shallow_rivers_have_no_more_ice_than_water() {
        let on = |level, deep| ice_on(water(level, deep, Block::Dirt)[3], [1.0, 0.9, 0.8]);
        assert_eq!([on(WATER_LEVEL + 5, 1), on(WATER_LEVEL + 5, 2), on(WATER_LEVEL, 1)], [STANDS, 1.0, 1.0]);
        assert_eq!([on(WATER_LEVEL, 4), on(WATER_LEVEL, 9)], [0.9, 0.8]);
    }

    #[test]
    fn tiles_show_chunks_from_any_way_around() {
        for level in 0..=COARSEST_LEVEL {
            let width = CELLS * (FINEST << level);
            // In the middle of a tile, as seen from some way off, by any coordinates.
            for tile in [-4, 0, 3] {
                let x = tile * width + width / 2;
                let over = |x: i32, by: i32| {
                    let over = TilePos::over(ChunkPos::of_block(x, width / 2), ChunkPos::of_block(by, 0));
                    over.filter(|tile| tile.level == level).map(|tile| (tile.x, tile.z)).collect::<HashSet<_>>()
                };
                for lap in [-1, 0, 1] {
                    assert_eq!(over(x + lap * AROUND, x + 100), HashSet::from([(tile, 0)]), "{level}");
                }
                // The first chunk of one is next to the one before.
                assert_eq!(over(tile * width, x), HashSet::from([(tile, 0), (tile - 1, 0)]), "{level}");
            }
        }
    }

    /// Walking along, whatever has been made so far, nothing is drawn twice and,
    /// once something has been drawn somewhere, there's never a hole there.
    #[test]
    fn covers_everything_once() {
        let mut far = Far::<()>::new(made::land(1));
        let area = |tile: &TilePos| i64::from(tile.width()).pow(2);
        for step in 0..60 {
            let center = ChunkPos::new(step * 7, step * 3);
            let from = Vec2::new(center.x as f32 + 0.5, center.z as f32 + 0.5) * 16.0;
            let mut wanted = Vec::new();
            TilePos::roots(from, MAX_DISTANCE).iter().for_each(|root| root.add_wanted(from, SPLIT, &mut wanted));
            // Only some of what's wanted gets made before moving on.
            for (i, &tile) in wanted.iter().enumerate() {
                if step == 0 || (i as i32 + step) % 3 == 0 {
                    far.tiles.insert(tile, ());
                }
            }
            for root in TilePos::roots(from, MAX_DISTANCE) {
                let mut shown = Vec::new();
                let covered = far.show(root, from, &mut shown);
                let total: i64 = shown.iter().map(area).sum();
                assert!(total <= area(&root));
                assert_eq!(covered, total == area(&root), "step {step}");
                let unique: HashSet<_> = shown.iter().collect();
                assert_eq!(unique.len(), shown.len());
            }
        }
    }

    #[test]
    fn as_much_is_uploaded_at_any_frame_rate() {
        for rate in [30, 60, 144, 500] {
            let mut left_over = 0.0;
            let mut sum = 0;
            for _ in 0..rate {
                let (count, left) = uploads(1.0 / rate as f32, left_over);
                left_over = left;
                sum += count;
            }
            assert!((sum as f32 - UPLOADS).abs() <= 1.0, "{sum} at {rate}");
        }
        const { assert!(UPLOADS <= 30.0 * MAX_PENDING as f32, "slow frames can keep up") };
    }

    #[test]
    fn cliffs_are_split_and_slopes_are_not() {
        assert!(is_steep(100.0, 80.0, 4) && is_steep(80.0, 100.0, 4));
        assert!(!is_steep(100.0, 98.0, 4) && !is_steep(100.0, 90.0, 16));
    }

    #[test]
    fn cliffs_show_their_layers() {
        let rock = Rock::from_layers(&[(90, Block::Limestone), (0, Block::Slate)]);
        let shown = layers(99.0, 81.0, 1.0, &rock);
        assert_eq!(shown, [(90.0, 99.0, Block::Limestone), (81.0, 90.0, Block::Slate)]);
        // Thick steps don't go on past the bottom.
        assert_eq!(layers(99.0, 92.0, 4.0, &rock), [(92.0, 99.0, Block::Limestone)]);
        assert_eq!(layers(80.0, 81.0, 1.0, &rock), []);
    }

    #[test]
    fn only_what_is_the_same_and_next_to_each_other_is_one_run() {
        let row = [None, Some(1), Some(1), Some(2), None, None, Some(2)];
        let found: Vec<_> = runs(row.len() as i32, |i| row[i as usize]).collect();
        assert_eq!(found, [(1, 3), (3, 4), (6, 7)]);
    }

    #[test]
    fn only_faces_that_could_face_the_eye_are_drawn() {
        let bounds = (Vec3::ZERO, Vec3::splat(100.0));
        // Above it, and off to its east.
        assert_eq!(facing(bounds, Vec3::new(200.0, 150.0, 50.0)), [true, false, true, false, true, true]);
        assert_eq!(facing(bounds, Vec3::splat(50.0)), [true; 6]);
    }

    #[test]
    fn stays_in_bounds_and_shows_only_what_is_known() {
        let tile = TilePos { level: 1, x: -1, z: 0 };
        let (min, max) = tile.bounds();
        let mut client = taiga_sim::client::Seen::new(2);
        assert!(mesh(&client.world.land, tile).vertices().is_empty(), "it wasn't told anything");
        client.learn(taiga_sim::news::Teller::default().tell(&made::sim(1, 2), Vec::new(), usize::MAX));
        let vertices = mesh(&client.world.land, tile).vertices();
        assert!(!vertices.is_empty() && vertices.len().is_multiple_of(4));
        // Only those around where the player starts are there.
        assert!(vertices.iter().all(|v| v.pos[0] > max.x - 100.0));
        for v in vertices {
            assert!((min.x..=max.x).contains(&v.pos[0]) && (min.z..=max.z).contains(&v.pos[2]));
            assert!(v.pos[1] <= max.y);
        }
    }
}
