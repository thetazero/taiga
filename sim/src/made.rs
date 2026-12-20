//! Land that was made up, for tests of what happens on it: it stays like this however worlds are generated. The same
//! always happens on it, however fast or busy the computer is.
//!
//! The player starts in a flat, grassy clearing at the origin, with woods around it. The same round lake lies in the
//! middle of every square of `LAKES`. The rest is there once: `RIVER`, `HOT_SPRING`, `POND`, `BOG`, `HILL`, with a cave
//! in it, and `MOUNTAIN`.

use crate::caves::{Cave, Floor, Hollow};
use crate::chunk::{Chunk, ChunkPos, HEIGHT, SIZE, all_columns};
use crate::chunk_manager::Trees;
use crate::depths::SpiderNest;
use crate::generate::{BERRIES_RICH, BERRIES_SPARSE, Species, TREE_CELL, Tree, WATER_LEVEL};
use crate::hash::HashMap;
use crate::lairs::Lair;
use crate::land::Land;
use crate::noise::{hash, hash01};
use crate::rivers::{Run, Spring, Stretch, Tier};
use crate::terrain::Terrain;
use crate::torus::{laps, wrap, wrap_chunk};
use crate::{Berry, Block, Save, Sim, World};
use glam::{IVec2, IVec3, Vec2, Vec3Swizzles};
use std::rc::Rc;
use std::sync::{Arc, LazyLock, RwLock};

/// The lowland's ground.
pub const GROUND: i32 = WATER_LEVEL + 8;
/// How wide the squares are that have a lake in their middle, and from the middle of that to its shore.
pub const LAKES: i32 = 400;
pub const LAKE: f32 = 70.0;
/// The middles of what there's one of.
pub const POND: IVec2 = IVec2::new(0, 200);
pub const BOG: IVec2 = IVec2::new(0, -200);
pub const HILL: IVec2 = IVec2::new(-200, 0);
pub const MOUNTAIN: IVec2 = IVec2::new(400, 0);
const POND_REACH: f32 = 15.0;
const BOG_REACH: f32 = 40.0;
const HILL_REACH: f32 = 40.0;
const MOUNTAIN_REACH: f32 = 90.0;
/// The river winds along -z around this x, from one z to the other, where it gets to a lake. It's in a valley, with another
/// one to the west of it.
pub const RIVER: i32 = 200;
pub const RIVER_START: i32 = 60;
pub const RIVER_END: i32 = -130;
/// It's this wide to each side of its middle, and goes down a block every so often.
pub const RIVER_HALF: i32 = 3;
pub const RIVER_STEP: i32 = 16;
/// Where the ridge between the two valleys is low, along z, and how far that is above the river at the start of it.
pub const SADDLE: std::ops::Range<i32> = -40..-28;
pub const SADDLE_UP: i32 = 6;
/// The bottom of the other valley, from the river.
pub const NEXT_VALLEY: i32 = -57;
/// The springs in the river, by z.
const SPRINGS: [(i32, Tier); 3] = [(59, Tier::Large), (20, Tier::Medium), (-20, Tier::Small)];
/// A hot spring, and how far its short stream reaches along -z from there, into the lake that's nearest to it.
pub const HOT_SPRING: IVec3 = IVec3::new(200, WATER_LEVEL + 1, 284);
const HOT_STREAM: i32 = 14;
/// Within this of the lake's shore, the stream is level with that.
const HOT_STEP: f32 = 6.0;
/// How long the stretches are that the river is made of.
const STRETCH: usize = 8;

/// How random things are is the same in all of them.
const SALT: u32 = 0x3A5E;

/// The seed is for all but the land itself: the weather, and what animals do.
pub fn land(seed: u32) -> Arc<Land> {
    Arc::new(Land::on(seed, Box::new(Around)))
}

pub fn world(seed: u32, load_radius: i32) -> World {
    let mut world = World::on_land(land(seed), load_radius);
    world.waits = true;
    world
}

pub fn sim(seed: u32, load_radius: i32) -> Sim {
    let mut sim = Sim::on_land(land(seed), load_radius);
    sim.world.waits = true;
    sim
}

/// Load a save of a world on such land.
pub fn load(save: &Save, load_radius: i32) -> Result<Sim, String> {
    let mut sim = Sim::load_on(&save.reread()?, load_radius, Some(land(save.state.seed)))?;
    sim.world.waits = true;
    Ok(sim)
}

/// The x of the middle of the river.
pub fn river_x(z: i32) -> i32 {
    RIVER + (5.0 * (z as f32 / 15.0).sin()).round() as i32
}

/// The y of the highest water block of the river.
pub fn river_level(z: i32) -> i32 {
    WATER_LEVEL + 1 + (z.clamp(RIVER_END, RIVER_START) - RIVER_END).div_euclid(RIVER_STEP)
}

/// The springs of the river, the biggest first, and then the hot one.
pub fn springs() -> Vec<Spring> {
    let IVec3 { x, y, z } = HOT_SPRING;
    let river = SPRINGS.map(|(z, tier)| Spring { x: river_x(z), y: river_level(z), z, tier });
    river.into_iter().chain([Spring { x, y, z, tier: Tier::Hot }]).collect()
}

/// The level of the hot spring's pool and stream, and the ground under that, if they're here.
fn hot_stream(x: i32, z: i32) -> Option<(i32, i32)> {
    let from_spring = away(x, z, HOT_SPRING.xz());
    let level = if from_lake(x, z) < HOT_STEP { WATER_LEVEL } else { HOT_SPRING.y };
    let in_stream = (x - HOT_SPRING.x).abs() <= 1 && (HOT_SPRING.z - HOT_STREAM..HOT_SPRING.z).contains(&z);
    match from_spring {
        0.0 => Some((level, level)),
        _ if from_spring < Tier::Hot.pool() => Some((level, level - 2)),
        _ => in_stream.then_some((level, level - 1)),
    }
}

pub fn cave() -> Cave {
    let (x, floor) = (HILL.x + HILL_REACH as i32, GROUND + 1);
    let mut hollows = HashMap::default();
    // A tunnel, and then a hall.
    for (xs, half, height) in [(-18..=2, 2, 4), (-32..=-18, 5, 5)] {
        for (x, z) in xs.flat_map(|dx| (-half..=half).map(move |z| (x + dx, HILL.y + z))) {
            let ceiling = floor + height - 1;
            hollows.insert((x, z), Hollow { floor, ceiling, open: height_at(x, z) <= ceiling });
        }
    }
    let at = |x: i32| IVec3::new(x, floor, HILL.y);
    Cave { mouth: at(x), hall: at(x - 25), back: at(x - 25), hollows }
}

fn away(x: i32, z: i32, from: IVec2) -> f32 {
    ((x - from.x) as f32).hypot((z - from.y) as f32)
}

/// How far it is to the shore of the nearest lake, less than 0 in it.
fn from_lake(x: i32, z: i32) -> f32 {
    let along = |v: i32| v.rem_euclid(LAKES) - LAKES / 2;
    away(along(x), along(z), IVec2::ZERO) - LAKE
}

/// The ground in and around the valleys, if that's here.
fn valleys(x: i32, z: i32) -> Option<i32> {
    let dx = x - river_x(z);
    if !(-110..=65).contains(&dx) || !(RIVER_END - 25..=105).contains(&z) {
        return None;
    }
    let level = river_level(z);
    if dx.abs() <= RIVER_HALF && (RIVER_END..=RIVER_START).contains(&z) {
        if springs().iter().any(|s| (s.x, s.z) == (x, z)) {
            return Some(level);
        }
        let sill = river_level(z - 1) < level;
        return Some(level - if sill { 1 } else { 2 + i32::from(dx.abs() <= 2) });
    }
    let rise = |from: i32| (from.max(0) as f32 * 0.45) as i32;
    let up = match dx {
        ..-60 => rise(-60 - dx),
        -60..-54 => 0,
        -54..-30 => rise(dx + 54),
        _ => 1 + rise(dx.abs() - 8),
    };
    let up = if SADDLE.contains(&z) && (-54..-8).contains(&dx) {
        up.min(SADDLE_UP + river_level(SADDLE.start) - level)
    } else {
        up
    };
    // Closed off at its start, and down to the rest of the land around it.
    let up = up.max(rise(z - RIVER_START - 2)).min(14);
    let edge = (dx + 110).min(65 - dx).min(105 - z);
    Some((level + up).min(GROUND + edge.max(0)).max(WATER_LEVEL))
}

fn height_at(x: i32, z: i32) -> i32 {
    let shore = from_lake(x, z);
    if shore < 0.0 {
        // There's a shelf along the shore.
        let deep = (-shore / 2.0).min(2.0) + ((-shore - 14.0) / 2.0).clamp(0.0, 9.0);
        return WATER_LEVEL - 1 - deep as i32;
    }
    if let Some((_, y)) = hot_stream(x, z) {
        return y;
    }
    if let Some(y) = valleys(x, z) {
        return y;
    }
    let pond = away(x, z, POND);
    if pond < POND_REACH {
        return GROUND - 2 - ((POND_REACH - pond) / 2.0).min(3.0) as i32;
    }
    let hill = away(x, z, HILL);
    if hill < HILL_REACH {
        return GROUND + ((HILL_REACH - hill) * 3.0).min(22.0) as i32;
    }
    let mountain = away(x, z, MOUNTAIN);
    if mountain < MOUNTAIN_REACH {
        return GROUND + ((MOUNTAIN_REACH - mountain) * 2.0).min(144.0) as i32;
    }
    let fades = [(away(x, z, IVec2::ZERO), 60.0), (pond, 30.0), (hill, 55.0), (away(x, z, BOG), BOG_REACH)];
    let hilly = fades.iter().map(|(far, flat)| ((far - flat) / 30.0).clamp(0.0, 1.0)).fold(1.0, f32::min);
    let hills = (3.0 * hilly * (x as f32 / 23.0).sin() * (z as f32 / 29.0).sin()).round() as i32;
    (GROUND + hills).min(WATER_LEVEL + (shore / 5.0) as i32)
}

/// The tree cells that trees in or around a chunk are in.
fn cells_of(pos: ChunkPos) -> impl Iterator<Item = (i32, i32)> {
    let cells =
        |v: i32| (v * SIZE - TREE_CELL).div_euclid(TREE_CELL)..=(v * SIZE + SIZE + TREE_CELL).div_euclid(TREE_CELL);
    cells(pos.x).flat_map(move |x| cells(pos.z).map(move |z| (x, z)))
}

/// Trees are shaped as in a world with this seed, so that in that their leaves grow back where they were.
pub const SEED: u32 = SALT;

struct Made;

impl Made {
    fn surface(&self, x: i32, z: i32, y: i32) -> Block {
        if let Some((_, tier)) = SPRINGS.into_iter().find(|s| (river_x(s.0), s.0) == (x, z)) {
            return tier.block();
        }
        if (x, z) == (HOT_SPRING.x, HOT_SPRING.z) {
            return Block::HotSpring;
        }
        let patch = hash01(SALT ^ 0xA7, x.div_euclid(12), z.div_euclid(12));
        let bank = match patch {
            p if p < 0.2 => Block::Clay,
            p if p < 0.4 => Block::Gravel,
            _ => Block::Mud,
        };
        if y < self.level(x, z) || from_lake(x, z) < 5.0 {
            return bank;
        }
        if y > GROUND + 1 && (away(x, z, HILL) < HILL_REACH || away(x, z, MOUNTAIN) < MOUNTAIN_REACH) {
            return Block::Stone;
        }
        if away(x, z, BOG) < BOG_REACH {
            return Block::BogMoss;
        }
        match patch {
            _ if away(x, z, IVec2::ZERO) < 34.0 => Block::Grass,
            p if p < 0.3 => Block::Grass,
            p if p < 0.65 => Block::Moss,
            p if p < 0.85 => Block::Needles,
            _ => Block::Lichen,
        }
    }
}

impl Terrain for Made {
    fn made_up(&self, pos: ChunkPos, trees: &Trees) -> Option<Chunk> {
        let mut chunk = Chunk::default();
        let (ox, oz) = (pos.x * SIZE, pos.z * SIZE);
        for (x, z) in all_columns() {
            let (top, surface) = self.top(ox + x, oz + z);
            let under = if surface == Block::Stone { Block::Stone } else { Block::Dirt };
            for y in 0..=top {
                let block = match top - y {
                    0 => surface,
                    1..=3 => under,
                    _ => Block::Stone,
                };
                chunk.set(x, y, z, block);
            }
            let level = self.level(ox + x, oz + z);
            chunk.set_level(x, z, level);
            (top + 1..=level).for_each(|y| chunk.set(x, y, z, Block::Water));
        }
        let inside = |x: i32, z: i32| (0..SIZE).contains(&x) && (0..SIZE).contains(&z);
        for cave in self.caves(ox, oz, SIZE) {
            for (&(x, z), hollow) in cave.hollows.iter().filter(|((x, z), _)| inside(x - ox, z - oz)) {
                let top = if hollow.open { height_at(x, z) } else { 0 };
                for y in hollow.floor..=hollow.ceiling.max(top) {
                    chunk.set(x - ox, y, z - oz, Block::Air);
                }
            }
            for Floor { at, .. } in cave.floors(SALT, ox, oz, SIZE).filter(|f| f.fungi) {
                chunk.set(at.x - ox, at.y, at.z - oz, Block::CaveFungus);
            }
        }
        // Those outside of it can reach into it.
        for tree in cells_of(pos).flat_map(|(x, z)| trees(x, z)) {
            tree.put(SEED, &mut |x, y, z, block| {
                let (x, z) = (x - ox, z - oz);
                if inside(x, z) && (0..HEIGHT).contains(&y) {
                    let old = chunk.get(x, y, z);
                    if old == Block::Air || (old.is_leaves() && !block.is_leaves()) {
                        chunk.set(x, y, z, block);
                    }
                }
            });
        }
        for (x, z) in all_columns() {
            let (wx, wz) = (ox + x, oz + z);
            let (y, ground) = self.top(wx, wz);
            if chunk.get(x, y, z) != ground || chunk.get(x, y + 1, z) != Block::Air {
                continue;
            }
            let wooded = || (y + 2..HEIGHT).any(|y| chunk.get(x, y, z).is_leaves());
            let sticks = || (hash01(SALT ^ 0x57C, wx, wz) < 0.05 && wooded()).then_some(Block::Sticks);
            if let Some(plant) = self.plant(wx, wz, (ground, y), false).or_else(sticks) {
                chunk.set(x, y + 1, z, plant);
            }
        }
        Some(chunk)
    }

    fn top(&self, x: i32, z: i32) -> (i32, Block) {
        let y = height_at(x, z);
        (y, self.surface(x, z, y))
    }

    fn ground(&self, x: i32, z: i32) -> i32 {
        height_at(x, z)
    }

    fn level(&self, x: i32, z: i32) -> i32 {
        let by_river = (x - river_x(z)).abs() <= RIVER_HALF + 2 && (RIVER_END..=RIVER_START + 2).contains(&z);
        if from_lake(x, z) >= 0.0 && by_river {
            river_level(z)
        } else if away(x, z, POND) < POND_REACH + 3.0 {
            GROUND - 1
        } else {
            hot_stream(x, z).map_or(WATER_LEVEL, |s| s.0)
        }
    }

    fn is_wet(&self, x: i32, z: i32) -> bool {
        height_at(x, z) < self.level(x, z)
    }

    fn tree(&self, cell_x: i32, cell_z: i32) -> Option<Tree> {
        let h = hash(SALT ^ 0x7EE, cell_x, cell_z);
        let (x, z) = (cell_x * TREE_CELL + (h % 2) as i32, cell_z * TREE_CELL + (h / 2 % 2) as i32);
        let (y, ground) = self.top(x, z);
        let soil = matches!(ground, Block::Grass | Block::Moss | Block::Needles | Block::Lichen | Block::BogMoss);
        let open = x.abs().max(z.abs()) < 18
            || from_lake(x, z) < 8.0
            || away(x, z, POND) < POND_REACH + 8.0
            || away(x, z, HILL) < HILL_REACH + 20.0
            || away(x, z, HOT_SPRING.xz()) < 20.0
            || valleys(x, z).is_some();
        if !soil || open || hash01(SALT ^ 0xB1, cell_x, cell_z) > 0.5 {
            return None;
        }
        let bog = ground == Block::BogMoss;
        let species = match hash(SALT ^ 0xBB, cell_x, cell_z) % 20 {
            0..2 => Species::Dead,
            2..4 => Species::Larch,
            _ if bog => Species::BogSpruce,
            4..8 => Species::Birch,
            8..10 => Species::Pine,
            10..12 => Species::YoungSpruce,
            _ => Species::Spruce,
        };
        Some(Tree { x, y, z, height: species.height(SALT, (h >> 12) as i32 & 0xFF, (x, y, z)), species })
    }

    fn plant(&self, x: i32, z: i32, (ground, y): (Block, i32), _: bool) -> Option<Block> {
        let chance = hash01(SALT ^ 0xF00D, x, z);
        let wooded = matches!(ground, Block::Needles | Block::Moss | Block::Lichen);
        let on_shore = (0..=2).contains(&(y - self.level(x, z)));
        match ground {
            _ if y < self.level(x, z) => None,
            _ if chance < self.berries(x, z, ground) => Berry::on(ground).map(|b| b.bush(true)),
            _ if wooded && (0.06..0.07).contains(&chance) => Some(Block::Mushroom),
            Block::Gravel if chance > 0.93 => Some(Block::Pebbles),
            Block::Grass | Block::Needles | Block::Moss | Block::Lichen | Block::Mud if chance > 0.985 => {
                Some(Block::Pebbles)
            }
            Block::BogMoss | Block::Mud if chance > 0.8 && (on_shore || ground == Block::BogMoss) => Some(Block::Sedge),
            Block::Moss | Block::Needles if (0.1..0.35).contains(&chance) => Some(Block::Shrub),
            Block::Lichen | Block::BogMoss if (0.1..0.2).contains(&chance) => Some(Block::Shrub),
            _ => None,
        }
    }

    fn berries(&self, x: i32, z: i32, ground: Block) -> f32 {
        match ground {
            Block::Grass | Block::Moss | Block::Lichen => {
                let in_patch = hash01(SALT ^ 0xBE, x.div_euclid(8), z.div_euclid(8)) < 0.01;
                if in_patch { BERRIES_RICH } else { BERRIES_SPARSE }
            }
            _ => 0.0,
        }
    }

    fn caves(&self, x: i32, z: i32, width: i32) -> Vec<Rc<Cave>> {
        let near = |from: i32, at: i32| (from - 44..=from + width + 44).contains(&at);
        if near(x, HILL.x) && near(z, HILL.y) { vec![Rc::new(cave())] } else { Vec::new() }
    }

    fn cave_floors(&self, x: i32, z: i32, width: i32) -> Vec<Floor> {
        self.caves(x, z, width).iter().flat_map(|c| c.floors(SALT, x, z, width)).collect()
    }

    fn lairs(&self, _: i32, _: i32) -> Arc<Vec<Lair>> {
        Arc::default()
    }

    fn nests(&self, _: i32, _: i32, _: i32) -> Vec<SpiderNest> {
        Vec::new()
    }

    fn springs(&self, x: i32, z: i32) -> Vec<Spring> {
        let mut springs = springs();
        springs.sort_by_key(|s| (s.x - x).pow(2) + (s.z - z).pow(2));
        springs
    }

    fn runs_near(&self, _: i32, _: i32, _: i32) -> Vec<Run> {
        let mut flow = 0;
        let run = |s: Stretch| {
            flow += s.gives;
            Run { from: s.from, to: s.to, of: [s.from, s.to], flow }
        };
        self.stretches((0, 0)).into_iter().map(run).collect()
    }

    fn basin(&self, _: i32, _: i32) -> (i32, i32) {
        (0, 0)
    }

    fn stretches(&self, _: (i32, i32)) -> Vec<Stretch> {
        let at = |z: i32| Vec2::new(river_x(z) as f32 + 0.5, z as f32 + 0.5);
        let starts: Vec<i32> = (RIVER_END..SPRINGS[0].0 + 1).rev().step_by(STRETCH).collect();
        let last = starts.len() - 1;
        let stretch = |(i, &z): (usize, &i32)| {
            let to = starts.get(i + 1).copied().unwrap_or(RIVER_END - 2);
            let here = SPRINGS.iter().filter(|s| (to + 1..=z).contains(&s.0));
            Stretch {
                from: at(z),
                to: at(to),
                level: river_level(z),
                half: RIVER_HALF as f32 + 0.5,
                gives: here.map(|s| s.1.gives()).sum(),
                down: (i < last).then_some(i + 1),
            }
        };
        starts.iter().enumerate().map(stretch).collect()
    }

    fn in_pond(&self, _: (i32, i32), x: i32, z: i32) -> bool {
        let pool = |s: &(i32, Tier)| away(x, z, IVec2::new(river_x(s.0), s.0)) < s.1.pool() + 1.0;
        away(x, z, POND) < POND_REACH + 1.0 || SPRINGS.iter().any(pool)
    }

    fn warm_in(&self, (x, z): (i32, i32), width: i32) -> (Vec<f32>, Vec<Spring>) {
        let columns = || (x..x + width).flat_map(|x| (z..z + width).map(move |z| (x, z)));
        let is_warm = |(x, z)| from_lake(x, z) >= 0.0 && hot_stream(x, z).is_some();
        if !columns().any(is_warm) {
            return Default::default();
        }
        let warm = columns().map(|c| if is_warm(c) { Tier::Hot.warm() } else { 0.0 }).collect();
        (warm, springs().into_iter().filter(|s| s.tier == Tier::Hot).collect())
    }
}

/// The same from all the way around the world, as what's generated is.
struct Around;

/// How many chunks are remembered, which is about all that the tests see.
const REMEMBERED: usize = 6000;

impl Terrain for Around {
    /// It's the same in every world, so tests that run together make each only once, unless there are other trees by it.
    fn made_up(&self, pos: ChunkPos, trees: &Trees) -> Option<Chunk> {
        static MADE: LazyLock<RwLock<HashMap<ChunkPos, Chunk>>> = LazyLock::new(RwLock::default);
        let pos = wrap_chunk(pos);
        if !cells_of(pos).all(|(x, z)| trees(x, z) == Vec::from_iter(self.tree(x, z))) {
            return Made.made_up(pos, trees);
        }
        if let Some(made) = MADE.read().unwrap().get(&pos) {
            return Some(made.copy());
        }
        let made = Made.made_up(pos, trees)?;
        let all = &mut *MADE.write().unwrap();
        if all.len() < REMEMBERED {
            all.insert(pos, made.copy());
        }
        Some(made)
    }

    fn top(&self, x: i32, z: i32) -> (i32, Block) {
        Made.top(wrap(x), wrap(z))
    }

    fn ground(&self, x: i32, z: i32) -> i32 {
        Made.ground(wrap(x), wrap(z))
    }

    fn level(&self, x: i32, z: i32) -> i32 {
        Made.level(wrap(x), wrap(z))
    }

    fn is_wet(&self, x: i32, z: i32) -> bool {
        Made.is_wet(wrap(x), wrap(z))
    }

    fn tree(&self, cell_x: i32, cell_z: i32) -> Option<Tree> {
        let by = laps(cell_x * TREE_CELL, cell_z * TREE_CELL);
        let tree = Made.tree(cell_x - by.x / TREE_CELL, cell_z - by.y / TREE_CELL)?;
        Some(tree.moved(by))
    }

    fn plant(&self, x: i32, z: i32, top: (Block, i32), slopes: bool) -> Option<Block> {
        Made.plant(wrap(x), wrap(z), top, slopes)
    }

    fn berries(&self, x: i32, z: i32, ground: Block) -> f32 {
        Made.berries(wrap(x), wrap(z), ground)
    }

    fn caves(&self, x: i32, z: i32, width: i32) -> Vec<Rc<Cave>> {
        let by = laps(x, z);
        Made.caves(x - by.x, z - by.y, width).iter().map(|cave| Rc::new(cave.moved(by))).collect()
    }

    fn cave_floors(&self, x: i32, z: i32, width: i32) -> Vec<Floor> {
        let by = laps(x, z);
        let floors = Made.cave_floors(x - by.x, z - by.y, width).into_iter();
        floors.map(|f| Floor { at: f.at + IVec3::new(by.x, 0, by.y), ..f }).collect()
    }

    fn lairs(&self, _: i32, _: i32) -> Arc<Vec<Lair>> {
        Arc::default()
    }

    fn nests(&self, _: i32, _: i32, _: i32) -> Vec<SpiderNest> {
        Vec::new()
    }

    fn springs(&self, x: i32, z: i32) -> Vec<Spring> {
        let by = laps(x, z);
        let springs = Made.springs(x - by.x, z - by.y).into_iter();
        springs.map(|s| s.moved(by)).collect()
    }

    fn runs_near(&self, x: i32, z: i32, far: i32) -> Vec<Run> {
        let by = laps(x, z).as_vec2();
        let runs = Made.runs_near(x, z, far).into_iter();
        runs.map(|r| Run { from: r.from + by, to: r.to + by, of: r.of.map(|end| end + by), ..r }).collect()
    }

    /// There's one, which is known by how far around the world it's seen from.
    fn basin(&self, x: i32, z: i32) -> (i32, i32) {
        laps(x, z).into()
    }

    fn stretches(&self, basin: (i32, i32)) -> Vec<Stretch> {
        let by = IVec2::from(basin).as_vec2();
        let all = Made.stretches(basin).into_iter();
        all.map(|s| Stretch { from: s.from + by, to: s.to + by, ..s }).collect()
    }

    fn in_pond(&self, basin: (i32, i32), x: i32, z: i32) -> bool {
        Made.in_pond(basin, wrap(x), wrap(z))
    }

    fn warm_in(&self, (x, z): (i32, i32), width: i32) -> (Vec<f32>, Vec<Spring>) {
        let by = laps(x, z);
        let (warm, springs) = Made.warm_in((x - by.x, z - by.y), width);
        (warm, springs.into_iter().map(|s| s.moved(by)).collect())
    }
}
