//! Moving a house from one world to another: for when world generation has changed, and with it the land under the
//! house. See `docs/moving-houses.md`.

use crate::bees::Hive;
use crate::block::Torch;
use crate::chunk::{Chunk, ChunkPos, HEIGHT, SIZE, in_chunk};
use crate::climate::Weather;
use crate::engines::Engine;
use crate::forage::{Taken, whole};
use crate::generate::{TREE_CELL, WATER_LEVEL};
use crate::hash::{HashMap, HashSet};
use crate::nests::Nest;
use crate::places::{PlaceSet, Places};
use crate::saplings::blocks_of;
use crate::snow::is_work;
use crate::torus::{near, wrap_chunk};
use crate::young::Life;
use crate::{Animal, Block, Boat, Drop, Originals, Person, Player, Point, Sim, Sled, World};
use glam::{IVec3, Vec3};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// How far around a house land is compared, in blocks.
const AROUND: i32 = 16;
/// How far around a house the ground may be changed to meet it.
const SLOPE: i32 = 10;
/// Things that were built this close together are one place.
const TOGETHER: i32 = 6;
/// Spots are looked for this far apart, and those that are found are at least this far apart.
const STEP: i32 = 4;
const APART: i32 = 24;
/// About how many columns of the house, and around it, are compared for each spot.
const SAMPLES: usize = 64;
/// How far it is to the walls of a room, at most.
const ROOM: i32 = 10;
/// How far the branches of a tree reach.
const TREE_REACH: i32 = 4;

/// An x and a z.
type Xz = (i32, i32);

impl Block {
    pub(crate) fn is_ground(self) -> bool {
        use Block::*;
        matches!(self, Gravel | Clay) || self.is_tilled() || self.is_rock() || self.is_spring() || self.is_soft_ground()
    }

    /// What animals and time turn into each other.
    pub(crate) fn is_soft_ground(self) -> bool {
        use Block::*;
        (self.earth().is_some() && !self.is_tilled()) || matches!(self, BogMoss | Peat | Mud)
    }

    /// Whether it comes and goes without the player.
    pub(crate) fn is_wild(self) -> bool {
        (self == Block::Air || self.is_water() || self.is_frozen())
            || (self.lying_snow().is_some() && self != Block::PackedSnow)
            || (self.is_plant() && !self.is_crop() && self.lone().is_none())
            || self.is_dug_out()
            || matches!(self, Block::Lodge | Block::Branches | Block::Stump)
    }

    /// The same after some quarter turns to the right, seen from above.
    fn spun(self, turns: u8) -> Self {
        if let Some(bed) = self.bed() {
            return Block::of_bed(bed.is_head, spin(bed.way, turns));
        }
        if let Some(to_other) = self.large_bed() {
            return Block::of_large_bed(spin(to_other, turns));
        }
        if let Some(stairs) = self.stairs() {
            return self.up_to(spin(stairs.way, turns));
        }
        if let Some(axis) = self.rails() {
            return self.rails_along(spin(axis, turns));
        }
        if let Some(on) = self.ladder() {
            return self.hung_on(spin(on, turns));
        }
        if let Some(trapdoor) = self.trapdoor() {
            return self.hinged_on(spin(trapdoor.hinge, turns));
        }
        if let Some(back) = self.chair() {
            return self.backed_to(spin(back, turns));
        }
        if let Some(back) = self.shelf() {
            return self.shelf_on(spin(back, turns));
        }
        let torch = self.torch().and_then(|t| Torch { on: spin(t.on, turns), ..t }.block());
        torch.unwrap_or_else(|| self.turned(spin(self.axis(), turns)))
    }
}

/// Turn a direction to the right, seen from above.
fn spin(d: IVec3, turns: u8) -> IVec3 {
    (0..turns % 4).fold(d, |d, _| IVec3::new(-d.z, d.y, d.x))
}

/// Looks at a world as it is and as it was before anything was built, without loading any of it.
struct View<'a> {
    world: &'a World,
    originals: &'a Originals,
    chunks: HashMap<ChunkPos, Seen>,
}

struct Seen {
    now: Option<Arc<Chunk>>,
    before: Chunk,
    /// The blocks of trees that stand.
    trees: Places<IVec3, Block>,
}

impl<'a> View<'a> {
    fn new(world: &'a World, originals: &'a Originals) -> Self {
        Self { world, originals, chunks: HashMap::default() }
    }

    fn seen(&mut self, pos: ChunkPos) -> &Seen {
        let Self { world, originals, chunks } = self;
        chunks.entry(pos).or_insert_with(|| Seen {
            now: world.known_chunk(pos),
            before: originals.before_building(&world.land, pos),
            trees: world.trees_blocks_in(pos),
        })
    }

    /// A block as it was generated.
    fn land(&mut self, p: IVec3) -> Block {
        self.seen(ChunkPos::of_block(p.x, p.z)).before.at(p)
    }

    /// A block as it is.
    fn at(&mut self, p: IVec3) -> Block {
        let seen = self.seen(ChunkPos::of_block(p.x, p.z));
        seen.now.as_ref().map_or_else(|| seen.before.at(p), |now| now.at(p))
    }

    /// The y of the highest ground in a column, as it was generated.
    fn ground(&mut self, (x, z): Xz) -> i32 {
        ground_in(&self.seen(ChunkPos::of_block(x, z)).before, (x, z))
    }

    /// Whether there's water on ground this high, as it was generated.
    fn is_wet(&mut self, (x, z): Xz, ground: i32) -> bool {
        self.land(IVec3::new(x, ground + 1, z)).is_water()
    }

    /// Everything in some chunks that isn't as it was generated, as it is now.
    fn changes(&mut self, chunks: impl IntoIterator<Item = ChunkPos>) -> Vec<(IVec3, Block)> {
        let mut changes = Vec::new();
        for pos in chunks {
            let Seen { now: Some(now), before, .. } = self.seen(pos) else { continue };
            changes.extend(now.unlike(before).into_iter().map(|(i, _, block)| (Chunk::cell(pos, i), block)));
        }
        changes
    }

    /// Whether the player put this here, rather than an animal, the weather or time.
    fn is_made(&mut self, p: IVec3, block: Block) -> bool {
        let was = self.land(p);
        let grew = self.seen(ChunkPos::of_block(p.x, p.z)).trees.get(&p) == Some(&block);
        block != was && !grew && !block.is_wild() && !(block.is_soft_ground() && was.is_ground())
    }
}

/// The y of the highest ground in a column of a chunk.
fn ground_in(chunk: &Chunk, (x, z): Xz) -> i32 {
    let (x, z) = in_chunk(x, z);
    chunk.column(x, z).iter().rposition(|b| b.is_ground()).map_or(0, |y| y as i32)
}

impl World {
    /// The blocks in a chunk of trees that stand.
    fn trees_blocks_in(&self, pos: ChunkPos) -> Places<IVec3, Block> {
        let around = (-1..=1).flat_map(|x| (-1..=1).map(move |z| ChunkPos::new(pos.x + x, pos.z + z)));
        let trees = around.flat_map(|pos| self.trees_in_chunk(pos));
        let blocks = trees.flat_map(|t| blocks_of(self.land.tree_seed(), &t));
        blocks.filter(|(p, _)| ChunkPos::of_block(p.x, p.z) == pos).collect()
    }

    /// A block as it is, where a house is to go: there's a chunk from now on.
    fn block_there(&mut self, p: IVec3) -> Block {
        self.make_chunk(ChunkPos::of_block(p.x, p.z));
        self.known_block(p).unwrap_or_default()
    }

    /// The y of the highest ground in a column there.
    fn ground_there(&mut self, (x, z): Xz) -> i32 {
        let pos = ChunkPos::of_block(x, z);
        self.make_chunk(pos);
        self.known_chunk(pos).map_or(0, |chunk| ground_in(&chunk, (x, z)))
    }
}

/// Where animals dug.
fn burrowed(sim: &Sim) -> PlaceSet<IVec3> {
    sim.animals.burrows.iter().flat_map(|b| b.dug.iter().map(|(p, _)| *p)).collect()
}

/// Somewhere that the player built.
pub struct Built {
    pub min: IVec3,
    pub max: IVec3,
    /// What's there, and how many.
    pub blocks: BTreeMap<&'static str, u32>,
}

impl Built {
    pub fn contains(&self, p: IVec3) -> bool {
        let p = near(p, self.min);
        p.cmpge(self.min).all() && p.cmple(self.max).all()
    }
}

impl Sim {
    /// Everywhere that the player built something, the most first.
    pub fn built(&self, originals: &Originals) -> Vec<Built> {
        let mut view = View::new(&self.world, originals);
        let mut made = view.changes(self.world.chunks.all().copied());
        made.retain(|&(p, block)| view.is_made(p, block));
        let mut columns: Places<Xz, Vec<(IVec3, Block)>> = Places::default();
        for (p, block) in made {
            columns.entry((p.x, p.z)).or_default().push((p, block));
        }
        let mut all = Vec::new();
        loop {
            let start = columns.keys().next().copied();
            let Some(start) = start else { break };
            let mut place = Built { min: IVec3::MAX, max: IVec3::MIN, blocks: BTreeMap::new() };
            let mut next = vec![start];
            while let Some((x, z)) = next.pop() {
                let Some(blocks) = columns.remove(&(x, z)) else { continue };
                for (p, block) in blocks {
                    let p = near(p, IVec3::new(x, 0, z));
                    (place.min, place.max) = (place.min.min(p), place.max.max(p));
                    *place.blocks.entry(block.name()).or_default() += 1;
                }
                next.extend(square((x, z), (x, z), TOGETHER).filter(|c| columns.contains_key(c)));
            }
            all.push(place);
        }
        all.sort_by_key(|b| (std::cmp::Reverse(b.blocks.values().sum::<u32>()), b.min.to_array()));
        all
    }

    /// How much of what should lie on something does, out of 1, if there's enough to tell. Less if the land isn't what
    /// the world was played on.
    pub fn fits_land(&self, originals: &Originals) -> Option<f32> {
        let mut view = View::new(&self.world, originals);
        let lies = |b: Block| b.lying_snow().is_some() || b.is_crop() || b.is_campfire() || b.bed().is_some();
        let mut lying = view.changes(self.world.chunks.all().copied());
        lying.retain(|&(_, b)| lies(b) && !b.is_grass_top());
        let held = lying.iter().filter(|(p, _)| {
            let under = view.at(p - IVec3::Y);
            // Snow also lies around what stands in it, and above grass.
            under.is_solid() || lies(under) || under.stands_in_snow()
        });
        let held = held.count() as f32;
        (lying.len() >= 20).then_some(held / lying.len() as f32)
    }
}

/// All columns from one to another, and so many around them.
fn square(min: Xz, max: Xz, around: i32) -> impl Iterator<Item = Xz> {
    let (xs, zs) = (min.0 - around..=max.0 + around, min.1 - around..=max.1 + around);
    xs.flat_map(move |x| zs.clone().map(move |z| (x, z)))
}

struct Column {
    /// The top of the ground that was generated there.
    ground: i32,
    /// What the house has there, by y. None if it's only a yard.
    cells: BTreeMap<i32, Block>,
}

/// A house in the world that it's to be moved out of, with what's around it.
pub struct House {
    pub min: Xz,
    pub max: Xz,
    columns: BTreeMap<Xz, Column>,
    /// The ground here and around it, as it was generated.
    ground: BTreeMap<Xz, i32>,
    /// Where that was under water.
    wet: HashSet<Xz>,
    /// How many trees there are around it, in as much land as could have one.
    wooded: f32,
    /// Bushes and stubble where none grew wild, and what's known of those that aren't full-grown.
    planted: Vec<(IVec3, Block, Option<Taken>)>,
}

impl House {
    /// What was built between two columns, at any height.
    pub fn new(sim: &Sim, originals: &Originals, a: Xz, b: Xz) -> Self {
        let a = IVec3::new(a.0, 0, a.1);
        let b = near(IVec3::new(b.0, 0, b.1), a);
        let (min, max) = ((a.x.min(b.x), a.z.min(b.z)), (a.x.max(b.x), a.z.max(b.z)));
        let mut view = View::new(&sim.world, originals);
        let burrowed = burrowed(sim);
        let ground: BTreeMap<_, _> = square(min, max, AROUND).map(|c| (c, view.ground(c))).collect();
        let wet = ground.iter().filter(|&(&c, &y)| view.is_wet(c, y)).map(|(&c, _)| c).collect();
        let trees = ground.iter().filter(|&(&(x, z), &y)| {
            let mut log = |up| view.land(IVec3::new(x, y + up, z)).is_log();
            log(1) && log(2)
        });
        let wooded = (trees.count() as i32 * TREE_CELL * TREE_CELL) as f32 / ground.len() as f32;

        // Those that the player put somewhere, and those they dug away.
        let mut made: HashMap<Xz, Vec<i32>> = HashMap::default();
        let (mut dug, mut planted) = (Vec::new(), Vec::new());
        let chunks: BTreeSet<Xz> = square(min, max, 0).map(|(x, z)| (x.div_euclid(SIZE), z.div_euclid(SIZE))).collect();
        let changes = view.changes(chunks.into_iter().map(|(x, z)| wrap_chunk(ChunkPos::new(x, z))));
        for (p, block) in changes {
            let p = near(p, a);
            if !(min.0..=max.0).contains(&p.x) || !(min.1..=max.1).contains(&p.z) {
                continue;
            }
            if whole(block).is_some() && whole(view.land(p)) != whole(block) {
                planted.push((p, block, sim.world.forage.taken_at(p).copied()));
            }
            if view.is_made(p, block) {
                made.entry((p.x, p.z)).or_default().push(p.y);
            } else if block.is_wild() && view.land(p).is_ground() && !burrowed.contains(&p) {
                made.entry((p.x, p.z)).or_default().push(p.y);
                dug.push(p);
            }
        }
        let mut columns = BTreeMap::new();
        for (&(x, z), ys) in &made {
            let ground = ground[&(x, z)];
            let low = ys.iter().copied().fold(ground + 1, i32::min);
            let high = ys.iter().copied().fold(low, i32::max);
            // Whatever is wild comes back by itself, as it should be in the other world.
            let mut kept = |y| Some(view.at(IVec3::new(x, y, z))).filter(|b| !b.is_wild()).unwrap_or_default();
            let mut cells: BTreeMap<i32, Block> = (low..=high).map(|y| (y, kept(y))).collect();
            // Doors were once one block high, so two made a doorway.
            for y in low..high {
                let top = match (cells[&y], cells[&(y + 1)]) {
                    (Block::Door, Block::Door) => Block::DoorTop,
                    (Block::OpenDoor, Block::OpenDoor) => Block::OpenDoorTop,
                    _ => continue,
                };
                cells.insert(y + 1, top);
            }
            columns.insert((x, z), Column { ground, cells });
        }
        // The walls of what was dug.
        for p in dug {
            for side in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z, IVec3::NEG_Y] {
                let p = p + side;
                let block = view.at(p);
                if block.is_ground() {
                    let ground = *ground.get(&(p.x, p.z)).expect("it's next to the house");
                    let column = columns.entry((p.x, p.z)).or_insert(Column { ground, cells: BTreeMap::new() });
                    column.cells.entry(p.y).or_insert(block);
                }
            }
        }
        // Yards: whatever can't be got to from outside.
        let mut outside = HashSet::default();
        let mut next = vec![(min.0 - 2, min.1 - 2)];
        while let Some((x, z)) = next.pop() {
            let near = (min.0 - 2..=max.0 + 2).contains(&x) && (min.1 - 2..=max.1 + 2).contains(&z);
            if near && !columns.contains_key(&(x, z)) && outside.insert((x, z)) {
                next.extend([(x + 1, z), (x - 1, z), (x, z + 1), (x, z - 1)]);
            }
        }
        for c in square(min, max, 0).filter(|c| !outside.contains(c)) {
            columns.entry(c).or_insert(Column { ground: ground[&c], cells: BTreeMap::new() });
        }
        Self { min, max, columns, ground, wet, wooded, planted }
    }

    pub fn is_empty(&self) -> bool {
        self.columns.is_empty()
    }

    fn middle(&self) -> Xz {
        ((self.min.0 + self.max.0).div_euclid(2), (self.min.1 + self.max.1).div_euclid(2))
    }

    /// The coordinates of a cell that are next to the house's.
    fn beside(&self, p: IVec3) -> IVec3 {
        let (x, z) = self.middle();
        near(p, IVec3::new(x, 0, z))
    }

    pub fn contains(&self, p: IVec3) -> bool {
        let p = self.beside(p);
        (self.min.0..=self.max.0).contains(&p.x) && (self.min.1..=self.max.1).contains(&p.z)
    }

    /// Where a column goes.
    fn to(&self, spot: &Spot, (x, z): Xz) -> Xz {
        let p = self.to_cell(spot, IVec3::new(x, 0, z));
        (p.x, p.z)
    }

    fn to_cell(&self, spot: &Spot, p: IVec3) -> IVec3 {
        let (x, z) = self.middle();
        let middle = IVec3::new(x, 0, z);
        spin(self.beside(p) - middle, spot.turns) + IVec3::new(spot.at.0, spot.up, spot.at.1)
    }

    fn to_place(&self, spot: &Spot, p: Point) -> Vec3 {
        let cell = p.floor();
        let half = Vec3::new(0.5, 0.0, 0.5);
        let within = (0..spot.turns % 4).fold(p - cell.into() - half, |d, _| Vec3::new(-d.z, d.y, d.x));
        self.to_cell(spot, cell.as_ivec3()).as_vec3() + within + half
    }

    /// A spot for it, with how far up it has to go to be level with most of the ground there.
    pub fn spot(&self, world: &mut World, at: Xz, turns: u8) -> Spot {
        let mut spot = Spot { at, turns, ..Spot::default() };
        let mut ups: Vec<_> =
            self.columns.iter().map(|(&c, col)| world.ground_there(self.to(&spot, c)) - col.ground).collect();
        ups.sort_unstable();
        spot.up = ups[ups.len() / 2];
        spot
    }

    /// The spots in a world with the land that's most like that around the house, the best first: those within so many
    /// blocks of somewhere.
    pub fn find_spots(&self, world: &World, near: Xz, radius: i32) -> Vec<Spot> {
        let land = &world.land;
        let size = (self.max.0 - self.min.0).max(self.max.1 - self.min.1);
        let reach = radius + size + AROUND + 1;
        let width = 2 * reach + 1;
        let corner = (near.0 - reach, near.1 - reach);
        // How high it is, and whether that's under water.
        let grounds: Vec<(i32, bool)> = (0..width * width)
            .map(|i| (corner.0 + i % width, corner.1 + i / width))
            .map(|(x, z)| (land.ground(x, z), land.is_wet(x, z)))
            .collect();
        let ground = |(x, z): Xz| grounds[((z - corner.1) * width + x - corner.0) as usize];
        // Cells that trees grow in.
        let cell = |c: Xz| (c.0.div_euclid(TREE_CELL), c.1.div_euclid(TREE_CELL));
        let trees: HashSet<Xz> = square(cell(corner), cell((near.0 + reach, near.1 + reach)), 0)
            .filter(|&(x, z)| land.tree(x, z).is_some_and(|t| t.height > 1))
            .collect();
        let taken: PlaceSet<Xz> = world.chunks.find(is_work).into_iter().map(|(p, _)| (p.x, p.z)).collect();
        let springs = land.terrain.springs(near.0, near.1);

        let every = |n: usize| n.div_ceil(SAMPLES).max(1);
        let house: Vec<_> = self
            .columns
            .iter()
            .step_by(every(self.columns.len()))
            .map(|(c, l)| (*c, (l.ground, self.wet.contains(c))))
            .collect();
        let around: Vec<_> = self
            .ground
            .iter()
            .step_by(every(self.ground.len()))
            .map(|(c, y)| (*c, (*y, self.wet.contains(c))))
            .collect();
        let lowest = self.columns.values().filter_map(|c| c.cells.keys().next()).min().copied().unwrap_or(HEIGHT);

        let mut spots = Vec::new();
        let steps = radius / STEP;
        for (x, z) in square((-steps, -steps), (steps, steps), 0).map(|(x, z)| (x * STEP, z * STEP)) {
            let far = (x as f32).hypot(z as f32);
            let at = (near.0 + x, near.1 + z);
            if far > radius as f32 || ground(at).0 < land.level(at.0, at.1) - 2 {
                continue;
            }
            let half = (size / 2 + AROUND) / TREE_CELL;
            let cells = square(cell(at), cell(at), half);
            let wooded = cells.filter(|c| trees.contains(c)).count() as f32 / (2 * half + 1).pow(2) as f32;
            for turns in 0..4 {
                let mut spot = Spot { at, turns, wooded, ..Spot::default() };
                let has_spring = springs.iter().any(|s| {
                    let (dx, dz) = ((s.x - at.0).abs(), (s.z - at.1).abs());
                    dx.max(dz) <= size / 2 + 2
                });
                if has_spring || house.iter().any(|&(c, _)| taken.contains(&self.to(&spot, c))) {
                    continue;
                }
                let under: Vec<_> = house.iter().map(|&(c, was)| (ground(self.to(&spot, c)), was)).collect();
                let beside: Vec<_> = around.iter().map(|&(c, was)| (ground(self.to(&spot, c)), was)).collect();
                let mut ups: Vec<_> = under.iter().map(|(is, was)| is.0 - was.0).collect();
                ups.sort_unstable();
                spot.up = ups[ups.len() / 2];
                type Ground = (i32, bool);
                let share = |of: &[(Ground, Ground)], f: &dyn Fn(Ground, Ground) -> f32| {
                    of.iter().map(|&(is, was)| f(is, was)).sum::<f32>() / of.len() as f32
                };
                let off = |is: Ground, was: Ground| (is.0 - was.0 - spot.up).abs().min(8) as f32;
                let wet = |is: Ground, was: Ground| f32::from(u8::from(is.1 != was.1));
                let uneven = share(&under, &off);
                let floods = lowest > WATER_LEVEL && lowest + spot.up <= land.level(at.0, at.1);
                spot.cost = 4.0 * uneven
                    + share(&beside, &off)
                    + 20.0 * share(&under, &wet)
                    + 8.0 * share(&beside, &wet)
                    + 4.0 * (wooded - self.wooded).abs()
                    + if floods { 5.0 } else { 0.0 }
                    + far / 1000.0;
                spot.uneven = uneven;
                spot.water = share(&beside, &|is, _| f32::from(u8::from(is.1)));
                spots.push(spot);
            }
        }
        // What kind of ground it is takes longer to find out, so only for the best.
        spots.sort_by(|a, b| a.cost.total_cmp(&b.cost));
        spots.truncate(2000);
        for spot in &mut spots {
            spot.top = land.top(spot.at.0, spot.at.1).1;
            let bad = house.iter().step_by(4).filter(|&&(c, _)| {
                let (x, z) = self.to(spot, c);
                let top = land.top(x, z).1;
                top.is_rock() || matches!(top, Block::Gravel | Block::BogMoss | Block::Peat)
            });
            spot.cost += 6.0 * bad.count() as f32 / house.len().div_ceil(4) as f32;
        }
        spots.sort_by(|a, b| a.cost.total_cmp(&b.cost));
        let mut best: Vec<Spot> = Vec::new();
        for spot in spots {
            let apart = |b: &Spot| (b.at.0 - spot.at.0).abs().max((b.at.1 - spot.at.1).abs()) >= APART;
            if best.len() < 8 && best.iter().all(apart) {
                best.push(spot);
            }
        }
        best
    }

    /// How much of the land around it is under water, and how wooded it is.
    pub fn surroundings(&self) -> (f32, f32) {
        (self.wet.len() as f32 / self.ground.len() as f32, self.wooded)
    }

    /// What to change about land before the house is put on it: make the ground fit, and remove trees in the way.
    fn prepare_land(&self, world: &mut World, spot: &Spot) -> Places<IVec3, Block> {
        let house: HashMap<Xz, i32> =
            self.columns.iter().map(|(&c, column)| (self.to(spot, c), column.ground + spot.up)).collect();
        let wet_before: HashSet<Xz> = self.wet.iter().map(|&c| self.to(spot, c)).collect();
        // The lowest and the highest that the ground may be: level next to the house, then a block up or down for each
        // block away from it.
        let mut bounds: Places<Xz, (i32, i32)> = Places::default();
        for (&(x, z), &y) in &house {
            for c in square((x, z), (x, z), SLOPE) {
                let slack = ((c.0 - x).abs().max((c.1 - z).abs()) - 1).max(0);
                let bound = bounds.entry(c).or_insert((i32::MIN, i32::MAX));
                *bound = (bound.0.max(y - slack), bound.1.min(y + slack));
            }
        }
        let mut edits = Places::default();
        let mut regraded = PlaceSet::default();
        for (&(x, z), &(low, high)) in &bounds {
            let is = world.ground_there((x, z));
            let over = world.block_there(IVec3::new(x, is + 1, z));
            let wet = over.is_water() || over.is_frozen();
            // Springs stay.
            if world.block_there(IVec3::new(x, is, z)).is_spring() {
                continue;
            }
            let becomes = match house.get(&(x, z)) {
                Some(&y) => y,
                // By the water, as it was.
                None if wet && wet_before.contains(&(x, z)) => is,
                None if low > high => (low + high) / 2,
                None => is.clamp(low, high),
            };
            let at = |y| IVec3::new(x, y, z);
            if becomes != is {
                regraded.insert((x, z));
                let (top, under) = (world.block_there(at(is)), world.block_there(at(is - 1)));
                let under = if under.is_ground() { under } else { Block::Dirt };
                // What's on the bottom of a lake isn't what's on land.
                let top = if wet && becomes >= world.land.level(x, z) { Block::Dirt } else { top };
                for y in is..becomes {
                    edits.insert(at(y), under);
                }
                for y in becomes + 1..=is {
                    edits.insert(at(y), Block::Air);
                }
                edits.insert(at(becomes), top);
            }
            // Snow that's in a world the player was in.
            for y in becomes..if house.contains_key(&(x, z)) { HEIGHT } else { becomes } {
                if world.block_there(at(y)).lying_snow().is_some() {
                    edits.entry(at(y)).or_insert(Block::Air);
                }
            }
            if becomes != is || house.contains_key(&(x, z)) {
                // What grows or lies there. It may be a fallen log.
                let above = at(is.max(becomes) + 1);
                let block = world.block_there(above);
                if block.is_plant() || block.axis() != IVec3::Y {
                    edits.insert(above, Block::Air);
                }
            }
        }
        // Trees, along with the branches that only they have.
        let close: HashSet<Xz> = house.keys().flat_map(|&c| square(c, c, 1)).collect();
        let (mut felled, mut left) = (Vec::new(), HashSet::default());
        let cells: BTreeSet<Xz> = bounds
            .keys()
            .flat_map(|&c| square(c, c, TREE_REACH))
            .map(|(x, z)| (x.div_euclid(TREE_CELL), z.div_euclid(TREE_CELL)))
            .collect();
        for (x, z) in cells {
            let Some(tree) = world.land.tree(x, z) else { continue };
            let parts: Vec<_> = blocks_of(world.land.tree_seed(), &tree).into_keys().collect();
            if regraded.contains(&(tree.x, tree.z)) || parts.iter().any(|p| close.contains(&(p.x, p.z))) {
                felled.extend(parts);
            } else {
                left.extend(parts);
            }
        }
        for p in felled {
            let block = world.block_there(p);
            if (block.is_log() || block.is_leaves()) && !left.contains(&p) {
                edits.entry(p).or_insert(Block::Air);
            }
        }
        // Snow doesn't stay where something was taken from under it.
        let lost: Vec<_> = edits.iter().filter(|(_, b)| **b == Block::Air).map(|(p, _)| p + IVec3::Y).collect();
        for mut p in lost {
            while world.block_there(p).is_snow() && !edits.contains_key(&p) {
                edits.insert(p, Block::Air);
                p.y += 1;
            }
        }
        edits
    }

    /// Put the house from `old` into a world, with everything in it.
    fn put(&self, old: &Sim, sim: &mut Sim, spot: &Spot) {
        for (p, block) in self.prepare_land(&mut sim.world, spot) {
            sim.world.set(p, block);
        }
        let place = |&(x, z): &Xz, y| self.to_cell(spot, IVec3::new(x, y, z));
        let columns = self.columns.iter();
        let house: BTreeMap<_, _> = columns
            .flat_map(|(c, column)| column.cells.iter().map(move |(&y, block)| (place(c, y), block.spun(spot.turns))))
            .map(|(p, block)| (p.to_array(), block))
            .collect();
        for (&p, &block) in &house {
            sim.world.set(p.into(), block);
        }
        // Now that the house is there, it and the land get the snow they should have.
        let chunks: BTreeSet<Xz> = self
            .columns
            .keys()
            .flat_map(|&c| square(self.to(spot, c), self.to(spot, c), SLOPE).step_by(SLOPE as usize))
            .map(|(x, z)| (x.div_euclid(SIZE), z.div_euclid(SIZE)))
            .collect();
        for (x, z) in chunks {
            sim.world.prepare(x * SIZE + SIZE / 2, z * SIZE + SIZE / 2);
        }

        // Nor is there snow indoors, even where some would get in.
        let grounds: HashMap<Xz, i32> =
            self.columns.iter().map(|(&c, column)| (self.to(spot, c), column.ground + spot.up)).collect();
        let is_wall = |p: IVec3| {
            house.get(&p.to_array()).is_some_and(|b| !b.is_wild())
                || grounds.get(&(p.x, p.z)).is_some_and(|&y| p.y <= y)
        };
        let sides = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z];
        for p in house.keys().map(|&p| IVec3::from(p)) {
            let walls = sides.iter().filter(|&&side| (1..=ROOM).any(|far| is_wall(p + side * far))).count();
            if walls >= 5 && sim.world.snow_at(p).is_some_and(|(_, packed)| !packed) {
                sim.world.bury(p, 0);
                if sim.world.at(p).is_some_and(Block::is_wild) {
                    sim.world.set(p, Block::Air);
                }
            }
        }

        let here = |p: &IVec3| self.contains(*p);
        let to = |p: &IVec3| self.to_cell(spot, *p);
        sim.fires.extend(old.fires.iter().filter(|(p, _)| here(p)).map(|(p, fuel)| (to(p), *fuel)));
        for (p, engine) in old.engines.iter().filter(|(p, _)| here(p)) {
            sim.engines.insert(to(p), Engine::new(spin(engine.way, spot.turns), engine.fuel));
        }
        sim.torches.extend(old.torches.iter().filter(|(p, _)| here(p)).map(|(p, torch)| (to(p), *torch)));
        for (p, crop) in old.crops.iter().filter(|(p, _)| here(p)) {
            sim.crops.insert(to(p), *crop);
        }
        // Unlike crops, they look like wild ones, which stay behind.
        for (p, block, taken) in self.planted.iter().filter(|(p, ..)| here(p)) {
            sim.world.set(to(p), *block);
            sim.world.forage.bring(to(p), *taken);
        }
        sim.crates.extend(old.crates.iter().filter(|(p, _)| here(p)).map(|(p, food)| (to(p), food.clone())));
        sim.chests.extend(old.chests.iter().filter(|(p, _)| here(p)).map(|(p, chest)| (to(p), chest.clone())));
        for (p, laid) in old.tables.iter().filter(|(p, _)| here(p)) {
            // The slots of a shelf go by where its back is.
            let is_shelf = house.get(&to(p).to_array()).is_some_and(|b| b.shelf().is_some());
            sim.tables.insert(to(p), laid.clone().turned(if is_shelf { 0 } else { spot.turns }));
        }
        for drop in old.drops.iter().filter(|d| here(&d.pos.floor().as_ivec3())) {
            let mut new = Drop::at(drop.item, drop.batch, self.to_place(spot, drop.pos));
            new.worn = drop.worn;
            sim.drops.push(new);
        }
        for sled in old.sleds.iter().filter(|s| here(&s.cell())) {
            let yaw = sled.yaw + f32::from(spot.turns) * std::f32::consts::FRAC_PI_2;
            let new = Sled::at(self.to_place(spot, sled.pos), yaw);
            sim.sleds.push(Sled {
                crates: sled.crates.clone(),
                kind: sled.kind,
                links: sled.links,
                motor: sled.motor,
                ..new
            });
        }
        for boat in old.boats.iter().filter(|b| here(&b.pos.floor().as_ivec3())) {
            let yaw = boat.yaw + f32::from(spot.turns) * std::f32::consts::FRAC_PI_2;
            let new = Boat::at(self.to_place(spot, boat.pos), yaw);
            sim.boats.push(Boat { sections: boat.sections.clone(), ..new });
        }
        let is_near = |p: IVec3| {
            let p = self.beside(p);
            let around = (self.min.0 - SIZE..=self.max.0 + SIZE, self.min.1 - SIZE..=self.max.1 + SIZE);
            around.0.contains(&p.x) && around.1.contains(&p.z)
        };
        let weather = Weather::new(sim.world.seed(), sim.time);
        sim.heat.bring(&old.heat, is_near, |p| to(&p), &sim.world, &weather);
        for hive in old.hives.iter().filter(|h| h.is_built() && !h.gone && here(&h.place)) {
            sim.hives.push(Hive { bees: hive.bees, honey: hive.honey, ..Hive::built(to(&hive.place)) });
        }
        for animal in old.animals.all.iter().filter(|a| a.life.tame && !a.is_dead() && here(&a.pos.floor().as_ivec3()))
        {
            let mut new = Animal::at(animal.kind, self.to_place(spot, animal.pos));
            (new.food, new.health) = (animal.food, animal.health);
            // What its young know it by may be another's there.
            new.life = Life { id: 0, mother: 0, ..animal.life };
            if let Some(name) = old.names.get(&animal.life.id) {
                sim.names.insert(sim.animals.ecology.name(&mut new.life), name.clone());
            }
            new.bed = animal.bed.filter(|p| here(p)).map(|p| to(&p));
            sim.animals.all.push(new);
        }
        for nest in &old.animals.ecology.nests {
            let in_bed = |p: &IVec3| here(p) && old.world.at(*p).is_some_and(Block::is_small_bed);
            if let Some(p) = nest.place.filter(in_bed).map(|p| to(&p)) {
                let pos = crate::paths::center(p).xz();
                // Whoever has the bed there sees to them.
                let moved = Nest { mother: 0, pos, place: Some(p), shown: false, ..nest.clone() };
                sim.animals.ecology.nests.push(moved);
            }
        }
        sim.keep_loaded();
    }

    /// A new world with the house from `old` in it, the date, and everyone who ever played there, with what they have.
    pub fn move_to_new(&self, old: &mut Sim, world: World, spot: &Spot) -> Sim {
        let mut sim = Sim::empty(world, Player::at(Vec3::ZERO));
        sim.rules = old.rules;
        (sim.time, sim.world.time) = (old.time, old.time);
        self.put(old, &mut sim, spot);

        for was in old.others.iter().chain(&old.away) {
            let mut person = Person::new(was.id, was.player.pos);
            person.player.look(was.player.yaw, was.player.pitch);
            (person.winters, person.won, person.death) = (was.winters, was.won, was.death);
            person.died_at = was.died_at;
            (person.vitals, person.inventory, person.bed) = (was.vitals, was.inventory.clone(), was.bed);
            sim.trade(&mut person);
            self.settle(&mut sim, spot);
            sim.trade(&mut person);
            sim.away.push(person);
        }
        sim.id = old.id;
        (sim.winters, sim.won, sim.death) = (old.winters, old.won, old.death);
        sim.died_at = old.died_at;
        (sim.vitals, sim.inventory, sim.bed) = (old.vitals, std::mem::take(&mut old.inventory), old.bed);
        sim.player = Player::at(old.player.pos);
        sim.player.look(old.player.yaw, old.player.pitch);
        self.settle(&mut sim, spot);
        sim
    }

    /// Puts the player, who's still where they were in the old world, and their bed, where that is in the new one.
    fn settle(&self, sim: &mut Sim, spot: &Spot) {
        sim.bed = sim.bed.filter(|p| self.contains(*p)).map(|p| self.to_cell(spot, p));
        let (was, yaw, pitch) = (sim.player.pos, sim.player.yaw, sim.player.pitch);
        let cell = self.beside(was.floor().as_ivec3());
        let to = self.to_place(spot, was);
        sim.player.pos = to.into();
        let indoors = self.columns.get(&(cell.x, cell.z)).is_some_and(|c| !c.cells.is_empty());
        let pos = if indoors {
            to.into()
        } else {
            let beside =
                self.to(spot, if self.contains(cell) { (cell.x, cell.z) } else { (self.min.0 - 2, self.max.1) });
            sim.by_bed().unwrap_or_else(|| sim.world.prepare(beside.0, beside.1))
        };
        sim.player = Player::at(pos);
        sim.player.look(yaw + f32::from(spot.turns) * std::f32::consts::FRAC_PI_2, pitch);
    }

    /// The house from `old` in a world that there already is.
    pub fn move_into(&self, old: &Sim, sim: &mut Sim, spot: &Spot) {
        self.put(old, sim, spot);
    }
}

/// Where a house could go.
#[derive(Clone, Debug)]
pub struct Spot {
    /// Where the column in the middle of it goes.
    pub at: Xz,
    /// Quarter turns to the right, seen from above.
    pub turns: u8,
    /// How far up, in blocks.
    pub up: i32,
    /// How unlike the land around the house that is.
    pub cost: f32,
    /// How many blocks the ground has to be raised or lowered under the house, on average.
    pub uneven: f32,
    /// As `House::surroundings`.
    pub water: f32,
    pub wooded: f32,
    /// What's on the ground in the middle of it.
    pub top: Block,
}

impl Default for Spot {
    fn default() -> Self {
        Self { at: (0, 0), turns: 0, up: 0, cost: 0.0, uneven: 0.0, water: 0.0, wooded: 0.0, top: Block::Air }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::EngineSize;
    use crate::food::{Batch, Hung, Stored};
    use crate::places::same;
    use crate::torches::{Placed, TorchKind};
    use crate::{Crop, DAY, Item, PlayerId, Season, made};

    /// A world with a furnished hut on its land, and the corner of that.
    fn furnished(time: f64) -> (Sim, IVec3) {
        let mut sim = made::sim(1, 2);
        (sim.time, sim.world.time) = (time, time);
        let spawn = sim.player.pos.floor().as_ivec3();
        let floor = IVec3::new(spawn.x, sim.world.land.ground(spawn.x, spawn.z), spawn.z);
        for x in 0..6 {
            for z in 0..5 {
                sim.world.set(floor + IVec3::new(x, 0, z), Block::Planks);
                let wall = x == 0 || x == 5 || z == 0 || z == 4;
                for y in 1..4 {
                    let block = if wall { Block::SpruceLogX } else { Block::Air };
                    sim.world.set(floor + IVec3::new(x, y, z), block);
                }
                sim.world.set(floor + IVec3::new(x, 4, z), Block::Planks);
            }
        }
        let mut put = |x, y, z, block| sim.world.set(floor + IVec3::new(x, y, z), block);
        // As they were when doors were one block high.
        put(5, 1, 2, Block::Door);
        put(5, 2, 2, Block::Door);
        put(1, 1, 1, Block::of_bed(false, IVec3::X));
        put(2, 1, 1, Block::of_bed(true, IVec3::X));
        put(1, 1, 3, Block::Rack);
        put(2, 1, 3, Block::Crate);
        put(3, 1, 3, Block::LitCampfire);
        put(4, 1, 3, Block::BirchShelf.shelf_on(IVec3::Z));
        put(3, 2, 1, Block::LitTorchNorth);
        put(4, 0, 1, Block::Soil);
        put(4, 1, 1, Block::Barley2);
        put(3, 0, 1, Block::Dirt);
        put(3, 1, 1, crate::Berry::Raspberry.bush(false));
        sim.world.root(floor + IVec3::new(3, 1, 1), crate::Berry::Raspberry.bush(true));
        sim.torches.insert(floor + IVec3::new(3, 2, 1), Placed { kind: TorchKind::Torch, left: 99.0, lit: true });
        sim.fires.insert(floor + IVec3::new(3, 1, 3), 500.0);
        sim.put_engine(floor + IVec3::new(1, 5, 1), EngineSize::Large, Engine::new(IVec3::Z, 70.0));
        sim.crops.insert(
            floor + IVec3::new(4, 1, 1),
            Crop { growth: crate::Sown::Barley.grown(700.0, 0.0), sky: Some(1.0), ..Crop::default() },
        );
        for (x, item) in [(1, Item::Mushroom), (2, Item::Berries(crate::Berry::Blueberry))] {
            let mut stored = Stored::new(item);
            stored.pile.add(Batch { rot: 0.25, count: 7 });
            if x == 1 {
                (stored.smoked, stored.dried, stored.hung) = (0.5, 0.25, Some(Hung::UnderRoof));
            }
            sim.crates.insert(floor + IVec3::new(x, 1, 3), stored);
        }
        assert!(sim.lay_on_table(floor + IVec3::new(4, 1, 3), 1, Item::Rock, Batch { rot: 0.0, count: 1 }, 0));
        sim.bed = Some(floor + IVec3::new(2, 1, 1));
        sim.drops.push(Drop::at(
            Item::Stick,
            Batch { rot: 0.0, count: 3 },
            floor.as_vec3() + Vec3::new(3.25, 1.0, 2.5),
        ));
        let mut goose = Animal::at(crate::animals::Kind::Goose, floor.as_vec3() + Vec3::new(3.5, 1.0, 2.5));
        goose.life.tame = true;
        sim.animals.all.push(goose);
        sim.give_name(sim.animals.all.len() - 1, "Ada");
        sim.inventory.add(Item::Hatchet, 1);
        sim.vitals.health = 61.0;
        sim.player = Player::at(floor.as_vec3() + Vec3::new(3.5, 1.0, 2.5));
        (sim, floor)
    }

    fn house_of(sim: &Sim, floor: IVec3) -> House {
        House::new(sim, &Originals::new(sim.world.seed()), (floor.x - 1, floor.z - 1), (floor.x + 6, floor.z + 5))
    }

    #[test]
    fn a_house_is_moved_with_everything_in_it() {
        for turns in 0..4 {
            let (mut old, floor) = furnished(2.5 * DAY);
            let house = house_of(&old, floor);
            let spot = house.find_spots(&made::world(7, 2), (0, 0), 60).remove(0);
            let spot = house.spot(&mut made::world(7, 2), spot.at, turns);
            let new = house.move_to_new(&mut old, made::world(7, 2), &spot);
            let new = made::load(&new.save(), 2).unwrap();
            let to = |x, y, z| house.to_cell(&spot, floor + IVec3::new(x, y, z));
            let at = |x, y, z| new.world.at(to(x, y, z)).unwrap();

            assert_eq!((new.time, new.vitals.health), (old.time, 61.0));
            assert_eq!(new.inventory.count(Item::Hatchet), 1);
            assert_eq!(new.names.values().collect::<Vec<_>>(), ["Ada"], "the goose keeps it");
            assert!(same(new.player.pos.floor().as_ivec3(), to(3, 1, 2)));
            let log = if turns % 2 == 0 { Block::SpruceLogX } else { Block::SpruceLogZ };
            assert_eq!((at(0, 1, 0), at(3, 4, 2), at(3, 0, 2)), (log, Block::Planks, Block::Planks));
            assert_eq!((at(5, 1, 2), at(5, 2, 2)), (Block::Door, Block::DoorTop));
            assert_eq!(new.world.bed_at(to(1, 1, 1)), Some(to(2, 1, 1)));
            assert!(new.bed.is_some_and(|bed| same(bed, to(2, 1, 1))));
            assert_eq!((at(1, 1, 3), at(2, 1, 3)), (Block::Rack, Block::Crate));
            for x in 1..3 {
                assert_eq!(new.crates[&to(x, 1, 3)], old.crates[&(floor + IVec3::new(x, 1, 3))]);
            }
            let way = spin(IVec3::Z, turns);
            assert_eq!(at(4, 1, 3), Block::BirchShelf.shelf_on(way));
            assert_eq!(new.tables[&to(4, 1, 3)], old.tables[&(floor + IVec3::new(4, 1, 3))]);
            assert_eq!(new.engines[&to(1, 5, 1)], Engine::new(way, 70.0));
            assert!(same(new.engine_at(to(2, 6, 1)).unwrap().0, to(1, 5, 1)));
            assert_eq!((at(3, 1, 3), new.fires[&to(3, 1, 3)]), (Block::LitCampfire, 500.0));
            let on = to(3, 2, 0) - to(3, 2, 1);
            assert_eq!(at(3, 2, 1).torch(), Some(Torch { kind: TorchKind::Torch, lit: true, on }));
            assert_eq!(new.torches[&to(3, 2, 1)].left, 99.0);
            assert_eq!(
                (at(4, 1, 1), new.crops[&to(4, 1, 1)].growth),
                (Block::Barley2, crate::Sown::Barley.grown(700.0, 0.0))
            );
            let bush = |sim: &Sim, p| (sim.world.at(p), sim.world.forage.taken_at(p).copied());
            assert_eq!(bush(&new, to(3, 1, 1)), bush(&old, floor + IVec3::new(3, 1, 1)));
            assert!(same(new.drops[0].pos.floor().as_ivec3(), to(3, 1, 2)));
        }
    }

    #[test]
    fn a_house_across_the_seam_is_one_house() {
        let mut sim = made::sim(1, 2);
        let seam = crate::torus::AROUND / 2;
        sim.world.prepare(seam, 0);
        for x in -5..5 {
            sim.world.set(IVec3::new(seam + x, 120, 0), Block::Planks);
        }
        // As after loading: each chunk has the coordinates that are in the middle of the world.
        let sim = made::load(&sim.save(), 2).unwrap();
        let built = sim.built(&Originals::new(sim.world.seed()));
        let [place] = &built[..] else { panic!("{} places", built.len()) };
        assert_eq!((place.max.x - place.min.x, place.blocks.values().sum::<u32>()), (9, 10));
        let house =
            House::new(&sim, &Originals::new(sim.world.seed()), (seam - 5, 0), (crate::torus::wrap(seam + 4), 0));
        assert_eq!((house.max.0 - house.min.0, house.columns.len()), (9, 10));
        for x in [seam - 5, seam + 4, -seam - 5, 4 - seam] {
            assert!(house.contains(IVec3::new(x, 120, 0)) && place.contains(IVec3::new(x, 120, 0)), "{x}");
        }
        // Both ends go next to each other, from whichever way around they're known.
        let spot = Spot::default();
        let [a, b] = [seam - 1, -seam].map(|x| house.to_cell(&spot, IVec3::new(x, 120, 0)));
        assert_eq!(b - a, IVec3::X);
    }

    #[test]
    fn everyone_who_played_there_comes_along() {
        let (mut old, floor) = furnished(2.5 * DAY);
        old.id = PlayerId(1);
        let house = house_of(&old, floor);
        // One left indoors, and another far away.
        for (id, pos) in [(2, old.player.pos), (3, old.player.pos + Vec3::new(40.0, 0.0, 0.0))] {
            let mut guest = Person::new(PlayerId(id), pos);
            guest.inventory.add(Item::Spear, id as u32);
            guest.vitals.health = 10.0 * id as f32;
            guest.bed = old.bed;
            old.away.push(guest);
        }
        let spot = house.spot(&mut made::world(7, 2), (0, 0), 1);
        let new = house.move_to_new(&mut old, made::world(7, 2), &spot);
        let new = made::load(&new.save(), 2).unwrap();

        assert_eq!((new.id, new.inventory.count(Item::Hatchet)), (PlayerId(1), 1));
        let guests: Vec<_> =
            new.away.iter().map(|p| (p.id.0, p.inventory.count(Item::Spear), p.vitals.health)).collect();
        assert_eq!(guests, [(2, 2, 20.0), (3, 3, 30.0)]);
        let bed = house.to_cell(&spot, floor + IVec3::new(2, 1, 1));
        assert!(new.away.iter().all(|p| p.bed == Some(bed)));
        assert_eq!(new.away[0].player.pos.floor().as_ivec3(), house.to_cell(&spot, floor + IVec3::new(3, 1, 2)));
        assert!(new.away[1].player.pos.distance(bed.as_vec3()) < 6.0);
    }

    #[test]
    fn the_ground_is_made_to_fit() {
        let (mut old, floor) = furnished(2.5 * DAY);
        let house = house_of(&old, floor);
        // On the steepest land around.
        let land = made::land(7);
        let steep = |&(x, z): &Xz| (land.ground(x + 4, z) - land.ground(x - 4, z)).abs();
        let dry = |&(x, z): &Xz| land.ground(x, z) > WATER_LEVEL + 4;
        let at = square((-20, -20), (20, 20), 0).map(|(x, z)| (x * 5, z * 5)).filter(dry).max_by_key(steep).unwrap();
        let spot = house.spot(&mut made::world(7, 2), at, 0);
        let new = house.move_to_new(&mut old, made::world(7, 2), &spot);
        for x in -1..7 {
            for z in -1..6 {
                let p = house.to_cell(&spot, floor + IVec3::new(x, 0, z));
                let indoors = (1..5).contains(&x) && (1..4).contains(&z);
                assert!(new.world.at(p - IVec3::Y * 2).is_some_and(Block::is_solid), "there's a hole under {x},{z}");
                assert!(!indoors || !new.world.at(p + IVec3::Y * 2).is_some_and(Block::is_solid));
            }
        }
    }

    #[test]
    fn snow_leaves_the_house_whole() {
        let (mut old, floor) = furnished(13.5 * DAY);
        let house = house_of(&old, floor);
        assert_eq!(old.season(), Season::Winter);
        let spot = house.find_spots(&made::world(7, 2), (0, 0), 60).remove(0);
        let new = house.move_to_new(&mut old, made::world(7, 2), &spot);
        assert!(!new.world.find(Block::is_snow).is_empty());
        for (x, z) in square((0, 0), (5, 4), 0) {
            let roof = house.to_cell(&spot, floor + IVec3::new(x, 4, z));
            assert_eq!(new.world.at(roof), Some(Block::Planks));
            let indoors = (1..5).contains(&x) && (1..4).contains(&z);
            assert!(!indoors || (1..4).all(|y| new.world.snow_at(roof - IVec3::Y * y).is_none()));
        }
    }

    #[test]
    fn a_second_house_goes_elsewhere() {
        let (mut old, floor) = furnished(2.5 * DAY);
        let house = house_of(&old, floor);
        let spot = house.find_spots(&made::world(7, 2), (0, 0), 60).remove(0);
        let mut new = house.move_to_new(&mut old, made::world(7, 2), &spot);
        let second = house.find_spots(&new.world, (0, 0), 60).remove(0);
        assert_ne!(second.at, spot.at);
        house.move_into(&old, &mut new, &second);
        for spot in [spot, second] {
            assert_eq!(new.world.at(house.to_cell(&spot, floor + IVec3::new(2, 1, 3))), Some(Block::Crate));
        }
        assert_eq!(new.crates.len(), 4);
    }

    #[test]
    fn old_worlds_are_on_their_own_land() {
        let column = "60*stone,1*no such block\n";
        let land = format!("land 1\nchunk 0 0\n{}", column.repeat((SIZE * SIZE) as usize));
        let land = Originals::parse(&land).unwrap();
        assert_eq!(land.unknown.len(), 1);
        let save = "taiga 1\nseed 1\nplayer 0 70 0 0 0\nblock 3 61 3 planks\nblock 4 61 3 plonks\nend\n";
        let (mut sim, unclear) = Sim::load_old(save, 2, Some(&land)).unwrap();
        assert_eq!(unclear, ["block 4 61 3 plonks"]);
        sim.world.prepare(0, 0);
        assert_eq!(sim.world.block(3, 60, 3), Some(Block::Dirt));
        let built = sim.built(&land);
        assert_eq!((built.len(), built[0].min), (1, IVec3::new(3, 61, 3)));
        assert!(Sim::load_old("taiga 1\nseed 2\nend\n", 2, Some(&land)).is_err());
        assert!(Sim::load_old("taiga 1\nseed 1\n", 2, Some(&land)).is_err(), "it's incomplete");
    }
}
