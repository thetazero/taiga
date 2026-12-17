//! The view beyond the loaded chunks: the same landscape in coarser cells the
//! farther away it is.

use crate::mesh::FACES;
use crate::textures;
use crate::workers::Workers;
use glam::{IVec3, Vec2, Vec3};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use taiga_sim::block::THIN_LOG;
use taiga_sim::chunk::HEIGHT;
use taiga_sim::generate::{Species, TREE_CELL};
use taiga_sim::torus::AROUND;
use taiga_sim::{Block, ChunkPos, Land};

/// How far you can see at most, in blocks.
pub const MAX_DISTANCE: f32 = 4096.0;
/// Cells along the side of a tile.
const CELLS: i32 = 64;
/// Width of the cells of the finest tiles, in blocks: as wide as a tree's, so each can show its tree.
const FINEST: i32 = TREE_CELL;
/// Each level's cells are twice as wide as the one before's.
const COARSEST_LEVEL: u32 = 3;
/// A tile nearer than this many times its width is split into four finer ones.
const SPLIT: f32 = 1.5;
/// The same with low graphics.
const LOW_SPLIT: f32 = 0.5;
/// Deep water freezes later: these are told apart, in blocks.
pub const DEPTHS: [i32; 3] = [1, 4, 8];
/// Ice looks different in stages: from how thick to how thick, in blocks, it starts to show, then carries, then turns white.
pub const ICE_THIN: [f32; 2] = [0.015, 0.03];
pub const ICE_CARRIES: [f32; 2] = [0.2, 0.3];
pub const ICE_THICK: [f32; 2] = [0.55, 0.85];
/// `color[3]` of trees that turn in autumn, and how much lower it is on the sides of any tree.
pub const TURNS: u8 = 200;
pub const TREE_SIDE: u8 = 64;
/// Added to water's `color[3]` where it steps down.
pub const WATER_SIDE: u8 = 4;
const THREADS: usize = 4;
/// Few enough that the nearest tiles still come first when the player moves.
const MAX_PENDING: usize = 8;
/// Uploading a lot at once would be felt.
const UPLOADS_PER_FRAME: usize = 2;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    /// sRGB, and for water, which of `DEPTHS` it's like, with `WATER_SIDE` added where it steps down, or for land, from 128 up to 255 for the more snow stays on it.
    /// Some of the values for trees also say that they turn in autumn: see the shader.
    pub color: [u8; 4],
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

    fn contains(self, chunk: ChunkPos) -> bool {
        // From whichever way around the chunk is known.
        let is_in =
            |v: i32, tile: i32| (v * taiga_sim::chunk::SIZE - tile * self.width()).rem_euclid(AROUND) < self.width();
        is_in(chunk.x, self.x) && is_in(chunk.z, self.z)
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
    land: Arc<Land>,
    /// How many of the land's edits are known, and the tiles that don't show them yet.
    edits: usize,
    stale: HashSet<TilePos>,
    meshes: Workers<TilePos, Vec<Vertex>>,
    center: Option<ChunkPos>,
    /// How far there are any, in blocks.
    distance: f32,
    /// `SPLIT` or `LOW_SPLIT`.
    split: f32,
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
            land,
            edits: 0,
            stale: HashSet::new(),
            meshes,
            center: None,
            distance: MAX_DISTANCE,
            split: SPLIT,
            wanted: Vec::new(),
            shown: Vec::new(),
        }
    }

    /// Catch up with where the player is, and how far they see. Doesn't block.
    pub fn update(&mut self, center: ChunkPos, distance: f32, low: bool, mut upload: impl FnMut(&[Vertex]) -> T) {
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
        for _ in 0..UPLOADS_PER_FRAME {
            let Some((pos, vertices)) = self.meshes.made() else { break };
            self.pending.remove(&pos);
            self.tiles.insert(pos, upload(&vertices));
            changed = true;
        }
        let edits = self.land.edits_unless_busy(self.edits);
        self.edits += edits.len();
        for chunk in edits {
            let made = self.tiles.keys().chain(&self.pending);
            self.stale.extend(made.filter(|tile| tile.contains(chunk)));
        }
        for &pos in &self.wanted {
            if self.pending.len() >= MAX_PENDING {
                break;
            }
            let missing = !self.tiles.contains_key(&pos) || self.stale.contains(&pos);
            if missing && self.pending.insert(pos) {
                self.stale.remove(&pos);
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
            self.shown = shown;
            let keep: HashSet<_> = self.wanted.iter().chain(&self.shown).copied().collect();
            self.tiles.retain(|pos, _| keep.contains(pos));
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

#[derive(Clone, Copy, PartialEq)]
struct Cell {
    top: f32,
    color: [u8; 4],
}

/// The color of a block from far away.
pub fn color(block: Block) -> [u8; 4] {
    let [r, g, b] = textures::average(block, 1);
    [r, g, b, if block == Block::Water { 0 } else { 255 }]
}

/// The color of water this deep over a bottom, and which of `DEPTHS` it's like.
pub fn water(deep: i32, block: Block) -> [u8; 4] {
    let [r, g, b, _] = match (block, textures::dark_water()) {
        (block, [r, g, b]) if block.darkens_water() => [r, g, b, 0],
        _ => color(Block::Water),
    };
    let depth = match deep {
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

fn mesh(land: &Land, tile: TilePos) -> Vec<Vertex> {
    let width = tile.cell();
    let origin = IVec3::new(tile.x, 0, tile.z) * tile.width();
    let fine = width == TREE_CELL;

    // One more cell on each side, to know how far down the edges go.
    let cells: Vec<Cell> = (-1..=CELLS)
        .flat_map(|x| (-1..=CELLS).map(move |z| (x, z)))
        .map(|(x, z)| {
            let (x, z) = (origin.x + x * width + width / 2, origin.z + z * width + width / 2);
            if !fine
                && let Some(tree) = land.tree(x.div_euclid(TREE_CELL), z.div_euclid(TREE_CELL))
                && tree.height >= FULL_GROWN
                && let Some(color) = leaves(tree.species)
            {
                // Not its full height, because it fills the cell.
                return Cell { top: (tree.y + 1) as f32 + tree.height as f32 * 0.75, color };
            }
            let (y, block) = land.top(x, z);
            let level = land.level(x, z);
            if y < level {
                Cell { top: level as f32 + 0.875, color: water(level - y, block) }
            } else {
                Cell { top: (y + 1) as f32, color: color(block) }
            }
        })
        .collect();
    let cell = |x: i32, z: i32| cells[((x + 1) * (CELLS + 2) + z + 1) as usize];
    let corner = |x: i32, z: i32, y: f32| Vec3::new((origin.x + x * width) as f32, y, (origin.z + z * width) as f32);

    let mut out = Vec::new();
    for x in 0..CELLS {
        // Tops: cells in a row that look the same are one face.
        let mut z = 0;
        while z < CELLS {
            let this = cell(x, z);
            let start = z;
            while z < CELLS && cell(x, z) == this {
                z += 1;
            }
            add_face(&mut out, 0, corner(x, start, this.top), corner(x + 1, z, this.top), this.color);
        }
        for z in 0..CELLS {
            let this = cell(x, z);
            for (face, (dir, ..)) in FACES.iter().enumerate().skip(2) {
                let (nx, nz) = (x + dir.x, z + dir.z);
                let mut bottom = cell(nx, nz).top;
                if !(0..CELLS).contains(&nx) || !(0..CELLS).contains(&nz) {
                    // The next tile may be coarser or finer, so reach down further than it could be.
                    bottom = bottom.min(this.top) - 3.0 * width as f32;
                }
                if bottom < this.top {
                    add_face(&mut out, face, corner(x, z, bottom), corner(x + 1, z + 1, this.top), this.color);
                }
            }
        }
    }

    if fine {
        let (tx, tz) = (origin.x / TREE_CELL, origin.z / TREE_CELL);
        for tree in (tx..tx + CELLS).flat_map(|x| (tz..tz + CELLS).filter_map(move |z| land.tree(x, z))) {
            let base = Vec3::new(tree.x as f32 + 0.5, (tree.y + 1) as f32, tree.z as f32 + 0.5);
            let height = tree.height as f32;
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

/// Trees that are shorter than this don't show from very far away.
pub const FULL_GROWN: i32 = 8;

/// The color of a tree's leaves, if it has any.
pub fn leaves(species: Species) -> Option<[u8; 4]> {
    // Up close, leaves shade each other.
    let [r, g, b, _] = shaded(color(species.leaves()?), 0.85);
    let kind = if species.loses_leaves() { TURNS } else { 205 };
    Some([r, g, b, kind])
}

/// Add one of the `FACES` of a box.
fn add_face(out: &mut Vec<Vertex>, face: usize, min: Vec3, max: Vec3, color: [u8; 4]) {
    let (dir, right, up, light) = FACES[face];
    let (center, half) = ((min + max) / 2.0, (max - min) / 2.0);
    let mut color = shaded(color, light);
    if dir != IVec3::Y && color[3] < 128 {
        color[3] += WATER_SIDE;
    } else if dir != IVec3::Y {
        // Snow hardly stays on the sides of trees; those of the ground are only steps in a slope.
        color[3] = match color[3] {
            255 => 220,
            tree => tree - TREE_SIDE,
        };
    }
    out.extend([(-1, -1), (1, -1), (1, 1), (-1, 1)].map(|(r, u)| {
        let pos = center + half * (dir + right * r + up * u).as_vec3();
        Vertex { pos: pos.to_array(), color }
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_contain_chunks_from_any_way_around() {
        for level in 0..=COARSEST_LEVEL {
            let at = |x: i32| TilePos { level, x: x.div_euclid(CELLS * (FINEST << level)), z: 0 };
            for x in [-15_900, 16_100, 40, -40] {
                let is_in = |lap: i32| at(x).contains(ChunkPos::of_block(x + lap * AROUND, 8));
                assert!(is_in(-1) && is_in(0) && is_in(1), "{level} {x}");
                assert!(!at(x).contains(ChunkPos::of_block(x + at(x).width(), 8)), "{level} {x}");
            }
        }
    }

    /// Walking along, whatever has been made so far, nothing is drawn twice and,
    /// once something has been drawn somewhere, there's never a hole there.
    #[test]
    fn covers_everything_once() {
        let mut far = Far::<()>::new(taiga_sim::made::land(1));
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
    fn stays_in_bounds() {
        let tile = TilePos { level: 1, x: -1, z: 2 };
        let (min, max) = tile.bounds();
        let vertices = mesh(&taiga_sim::made::land(1), tile);
        assert!(!vertices.is_empty() && vertices.len().is_multiple_of(4));
        for v in vertices {
            assert!((min.x..=max.x).contains(&v.pos[0]) && (min.z..=max.z).contains(&v.pos[2]));
            assert!(v.pos[1] <= max.y);
        }
    }
}
