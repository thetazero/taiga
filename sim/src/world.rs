use crate::Block;
use crate::Point;
use crate::by_chunk::ByChunk;
use crate::chunk::{Chunk, ChunkPos, HEIGHT, in_chunk};
use crate::courses::Courses;
use crate::forage::Forage;
use crate::generate::{Species, TREE_CELL, Tree, WATER_LEVEL};
use crate::hash::{HashMap, HashSet};
use crate::heat::{Far, Ground, Water};
use crate::ice::Melting;
use crate::land::{Land, LandNews};
use crate::places::{PlaceSet, Places};
use crate::players::chunks_from;
use crate::saplings::Growing;
use crate::turning::Turners;
use crate::water::Flow;
use glam::{IVec2, IVec3, Vec3};
use serde::{Deserialize, Serialize};
use std::cell::Cell;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

/// The loaded chunks around the players. Others are generated in the background.
pub struct World {
    /// The land as it was generated, and what it's like from afar now.
    pub land: Arc<Land>,
    /// Chunks that `land` is yet to be told about.
    pub(crate) unsurveyed: HashSet<ChunkPos>,
    load_radius: i32,
    pub(crate) chunks: HashMap<ChunkPos, Arc<Chunk>>,
    /// How often it changed which chunks are loaded, which of those have their grass and snow, or where the players are.
    pub(crate) turnover: u64,
    /// Asked of the generator threads, but not back yet.
    pending: HashSet<ChunkPos>,
    requests: Sender<ChunkPos>,
    generated: Receiver<(ChunkPos, Chunk)>,
    /// Wait for what other threads do, so that what happens doesn't depend on how fast they are. For tests.
    pub waits: bool,
    /// The chunks that the players are in. None of them are there until it's first streamed.
    pub(crate) centers: Vec<ChunkPos>,
    /// These stay loaded however far away the players are.
    pub(crate) kept: HashSet<ChunkPos>,
    /// Whether those are others since chunks were last asked for.
    pub(crate) keeps_others: bool,
    /// Still to be asked for, farthest first.
    wanted: Vec<ChunkPos>,
    /// The chunks that are saved, loaded or not: the rest would be generated the same again.
    pub(crate) changed: ByChunk<()>,
    /// Those of them that aren't loaded.
    pub(crate) unloaded: HashMap<ChunkPos, Arc<Chunk>>,
    /// Everywhere a block was changed, oldest first.
    log: Vec<Change>,
    /// Layers of loose snow around things that stand in it. Kept for loaded chunks, and those in `changed`.
    pub(crate) buried: ByChunk<Places<IVec3, u8>>,
    /// For how long plants have been growing everywhere, in seconds. See `grass_age_at`.
    pub grass_age: f64,
    /// For how much longer they have where it's warm enough, by `grass::climate`.
    pub(crate) warm_age: [f64; crate::grass::CLIMATES],
    /// How old grass was when loaded chunks last caught up with it.
    pub(crate) grown: HashMap<ChunkPos, f64>,
    /// What that was when grass was last cut somewhere, or dirt there was bared or overgrown, or a stage before snow last
    /// killed it. Kept like `buried`.
    pub(crate) cut_grass: ByChunk<Places<IVec3, f64>>,
    /// The `Sim`'s time, for snow.
    pub(crate) time: f64,
    /// When chunks that don't have the snow they should last had it. Kept like `buried`.
    pub(crate) snowed: ByChunk<f64>,
    /// Loaded chunks that have the snow they should.
    pub(crate) caught_up: HashSet<ChunkPos>,
    /// Snow that may have nothing under it any more.
    pub(crate) unsettled: PlaceSet<IVec3>,
    /// Chunks as they were before snow that isn't in the log yet: their blocks, and what was buried.
    pub(crate) before_snow: HashMap<ChunkPos, (Arc<Chunk>, Places<IVec3, u8>)>,
    /// Loaded chunks where snow is yet to slide off steep ground.
    pub(crate) unslid: HashSet<ChunkPos>,
    /// The ground in front of openings in and around loaded chunks, as of when it last snowed. See `World::openings`.
    pub(crate) windswept: HashMap<ChunkPos, PlaceSet<IVec3>>,
    /// Loaded chunks whose berries and mushrooms are gone for the winter.
    pub(crate) withered: HashSet<ChunkPos>,
    /// The columns of water in chunks, if there are any. Kept like `buried`.
    pub(crate) waters: ByChunk<Vec<Water>>,
    /// The ground in loaded chunks, and in columns that aren't loaded but have something on or in them.
    pub(crate) grounds: HashMap<ChunkPos, Ground>,
    pub(crate) far_grounds: Places<IVec2, Far>,
    /// All ice that isn't on water.
    pub(crate) melting: Places<IVec3, Melting>,
    /// How warm the air is in rooms, in the cells where there may be water below.
    pub(crate) air_over_water: Places<IVec3, f32>,
    /// How full the topmost blocks of water are, in sixteenths, unless it's as usual. Kept like `buried`.
    pub(crate) fills: ByChunk<Places<IVec3, u8>>,
    /// The water near the player.
    pub(crate) flow: Flow,
    /// And what rivers do farther off, where land was changed.
    pub(crate) courses: Courses,
    /// Where something may not be held up anymore, as blocks or snow changed.
    pub(crate) disturbed: HashSet<ChunkPos>,
    /// Ladders whose wall may be gone.
    pub(crate) unhung: PlaceSet<IVec3>,
    /// What broke because something took its place, or the floor under it is gone, and where. See `small`.
    pub(crate) broken: Vec<(IVec3, Block)>,
    /// What isn't as it was generated because of beavers, loaded or not. Chunks in `changed` have it already.
    pub(crate) beavers_work: HashMap<ChunkPos, Places<IVec3, Block>>,
    /// But for these, which are from an old save.
    pub(crate) unworked: HashSet<ChunkPos>,
    /// Trees that aren't as they were generated, by the chunk they stand in, loaded or not.
    pub(crate) growing: ByChunk<Vec<Growing>>,
    /// Their blocks, by the chunk those are in.
    pub(crate) grown_blocks: HashMap<ChunkPos, Places<IVec3, Block>>,
    /// How far along trees were when they were last brought up to date. Kept like `buried`, and with `growing`.
    pub(crate) tended: ByChunk<i64>,
    /// Where players, animals, frost walkers, sleds and boats are: trees don't grow into them.
    pub(crate) bodies: Vec<Point>,
    /// Where there are axles and wheels in loaded chunks.
    pub(crate) turners: Turners,
    /// Where there are beds for animals in loaded chunks: see `beds`.
    pub(crate) animal_beds: PlaceSet<IVec3>,
    /// What animals ate.
    pub(crate) forage: Forage,
    /// How fast the water goes where the player is, if a server told. Only it knows the rest.
    pub(crate) told_current: Vec3,
    /// What a server told of the land that `land` is yet to learn.
    pub(crate) land_news: LandNews,
}

/// A field of `World` that's new has to be told of in `News` too, unless clients needn't know it. Then it goes to the latter
/// here, and nothing that clients call may go by it: they'd have to ask a `Question`.
const _: fn(World) = |world| {
    let World {
        // Told.
        land: _,
        chunks: _,
        centers: _,
        log: _,
        buried: _,
        grown: _,
        time: _,
        caught_up: _,
        fills: _,
        forage: _,
        told_current: _,
        // The client's own.
        load_radius: _,
        land_news: _,
        // Not at all.
        unsurveyed: _,
        turnover: _,
        pending: _,
        requests: _,
        generated: _,
        waits: _,
        kept: _,
        keeps_others: _,
        wanted: _,
        changed: _,
        unloaded: _,
        unworked: _,
        grass_age: _,
        warm_age: _,
        cut_grass: _,
        snowed: _,
        unslid: _,
        windswept: _,
        unsettled: _,
        before_snow: _,
        withered: _,
        waters: _,
        grounds: _,
        far_grounds: _,
        melting: _,
        air_over_water: _,
        flow: _,
        courses: _,
        disturbed: _,
        unhung: _,
        broken: _,
        beavers_work: _,
        growing: _,
        grown_blocks: _,
        tended: _,
        bodies: _,
        turners: _,
        animal_beds: _,
    } = world;
};

/// Somewhere that a block was changed.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Change {
    pub at: IVec3,
    /// Whether that also changes the light around it.
    pub relit: bool,
}

/// Looks up blocks like `World::at`. It's quicker for many that are near each other, as it goes by the last one's chunk.
pub(crate) struct Lookup<'a> {
    world: &'a World,
    /// Nothing's there if it isn't loaded.
    last: Cell<Option<(ChunkPos, Option<&'a Chunk>)>>,
}

impl<'a> Lookup<'a> {
    pub fn new(world: &'a World) -> Self {
        Self { world, last: Cell::default() }
    }

    #[inline]
    pub fn at(&self, p: IVec3) -> Option<Block> {
        let pos = ChunkPos::of_block(p.x, p.z);
        let chunk = match self.last.get() {
            Some((last, chunk)) if last == pos => chunk,
            _ => {
                let chunk = self.world.chunks.get(&pos).map(|c| &**c);
                self.last.set(Some((pos, chunk)));
                chunk
            }
        };
        chunk.map(|chunk| chunk.at(p))
    }
}

const GENERATOR_THREADS: usize = 3;
/// How many changed chunks are looked at from afar at a time.
const SURVEYS: usize = 2;
/// How much ground there is around some, at least, of a square this far out: else it's a wall, or a spire.
const WIDE: usize = 15;
const WIDE_REACH: i32 = 3;
/// Few enough that the nearest chunks still come first when the player moves.
const MAX_PENDING: usize = 24;

/// How high the trees are that a clearing is without, in blocks.
const SMALLEST: i32 = 3;

/// Whether it's flat around a column, without trees, and most of it is grass.
fn is_clearing(land: &Land, x: i32, z: i32) -> bool {
    let is_grass = |dx: i32, dz: i32| land.top(x + dx, z + dz).1.is_grassy();
    let around = (-2..=2).flat_map(|dx| (-2..=2).map(move |dz| (dx * 5, dz * 5)));
    let y = land.ground(x, z);
    let flat = (-4..=4).all(|dx| (-4..=4).all(|dz| (land.ground(x + dx, z + dz) - y).abs() <= 1));
    let cell = |v: i32| v.div_euclid(TREE_CELL);
    // What only just grew from a sapling doesn't count, as that didn't.
    let is_small = |t: &Tree| t.species != Species::Dead && t.height < SMALLEST;
    let free = |x: i32, z: i32| land.tree(x, z).is_none_or(|t| is_small(&t));
    let open = || (-3..=3).all(|dx| (-3..=3).all(|dz| free(cell(x) + dx, cell(z) + dz)));
    flat && is_grass(0, 0) && open() && around.filter(|&(dx, dz)| is_grass(dx, dz)).count() > 14
}

impl World {
    pub fn new(seed: u32, load_radius: i32) -> Self {
        Self::on_land(Arc::new(Land::new(seed)), load_radius)
    }

    pub(crate) fn on_land(land: Arc<Land>, load_radius: i32) -> Self {
        let (world, request_rx, generated_tx) = Self::unmade(land, load_radius);
        let request_rx = Arc::new(Mutex::new(request_rx));
        for _ in 0..GENERATOR_THREADS {
            let (rx, tx, land) = (request_rx.clone(), generated_tx.clone(), world.land.clone());
            crate::background::spawn("generator", move || {
                loop {
                    let Ok(pos) = rx.lock().unwrap().recv() else { break };
                    if tx.send((pos, land.make(pos))).is_err() {
                        break;
                    }
                }
            });
        }
        world
    }

    /// One that a client is told about. Nothing is ever loaded in it.
    pub(crate) fn seen(land: Arc<Land>, load_radius: i32) -> Self {
        Self::unmade(land, load_radius).0
    }

    /// Also returns what it asks of generators, and where those send it.
    fn unmade(land: Arc<Land>, load_radius: i32) -> (Self, Receiver<ChunkPos>, Sender<(ChunkPos, Chunk)>) {
        let (requests, request_rx) = channel();
        let (generated_tx, generated) = channel();
        let world = Self {
            land,
            unsurveyed: HashSet::default(),
            load_radius,
            chunks: HashMap::default(),
            turnover: 0,
            pending: HashSet::default(),
            requests,
            generated,
            waits: false,
            centers: Vec::new(),
            kept: HashSet::default(),
            keeps_others: false,
            wanted: Vec::new(),
            changed: ByChunk::default(),
            unloaded: HashMap::default(),
            log: Vec::new(),
            buried: ByChunk::default(),
            grass_age: 0.0,
            warm_age: [0.0; crate::grass::CLIMATES],
            grown: HashMap::default(),
            cut_grass: ByChunk::default(),
            time: 0.0,
            snowed: ByChunk::default(),
            caught_up: HashSet::default(),
            unsettled: PlaceSet::default(),
            unhung: PlaceSet::default(),
            broken: Vec::new(),
            before_snow: HashMap::default(),
            unslid: HashSet::default(),
            windswept: HashMap::default(),
            withered: HashSet::default(),
            waters: ByChunk::default(),
            grounds: HashMap::default(),
            far_grounds: Places::default(),
            melting: Places::default(),
            air_over_water: Places::default(),
            fills: ByChunk::default(),
            flow: Flow::default(),
            courses: Courses::default(),
            disturbed: HashSet::default(),
            beavers_work: HashMap::default(),
            unworked: HashSet::default(),
            growing: ByChunk::default(),
            grown_blocks: HashMap::default(),
            tended: ByChunk::default(),
            bodies: Vec::new(),
            turners: Turners::default(),
            animal_beds: PlaceSet::default(),
            forage: Forage::default(),
            told_current: Vec3::ZERO,
            land_news: LandNews::default(),
        };
        (world, request_rx, generated_tx)
    }

    pub fn seed(&self) -> u32 {
        self.land.seed
    }

    pub fn load_radius(&self) -> i32 {
        self.load_radius
    }

    pub fn chunk(&self, pos: ChunkPos) -> Option<&Arc<Chunk>> {
        self.chunks.get(&pos)
    }

    /// The block at a position; `None` where the world isn't loaded.
    pub fn block(&self, x: i32, y: i32, z: i32) -> Option<Block> {
        self.at(IVec3::new(x, y, z))
    }

    /// The y of the highest block of the water in a column, or of what there was, or of water close by.
    pub(crate) fn level(&self, x: i32, z: i32) -> i32 {
        let chunk = self.chunks.get(&ChunkPos::of_block(x, z));
        chunk.map_or(WATER_LEVEL, |c| c.level(x, z))
    }

    /// The y of the highest solid block in a column, as `Chunk::top`, if it's loaded.
    pub(crate) fn top(&self, x: i32, z: i32) -> Option<i32> {
        Some(self.chunks.get(&ChunkPos::of_block(x, z))?.top(x, z))
    }

    /// Tell `land` about this many of the chunks that changed.
    pub(crate) fn survey(&mut self, most: usize) {
        for pos in self.unsurveyed.iter().copied().take(most).collect::<Vec<_>>() {
            self.unsurveyed.remove(&pos);
            let chunk = self.chunk_now(pos);
            self.land.resurvey(pos, &chunk, self.grown_trees(pos));
        }
    }

    /// Whether this is part of the ground, rather than of a wall or a roof: there's more of it below and around.
    pub(crate) fn is_ground(&self, p: IVec3) -> bool {
        let blocks = Lookup::new(self);
        let ground = |p: IVec3| blocks.at(p).is_none_or(Block::is_ground);
        let deep = || (1..=2).all(|y| blocks.at(p - IVec3::Y * y).is_none_or(Block::is_solid));
        let range = || -WIDE_REACH..=WIDE_REACH;
        let around = || range().flat_map(|x| range().map(move |z| IVec3::new(x, 0, z)));
        let wide = || around().filter(|d| ground(p + *d)).take(WIDE).count() == WIDE;
        blocks.at(p).is_some_and(Block::is_ground) && deep() && wide()
    }

    /// The y of the highest ground in a column, if it's loaded.
    pub(crate) fn ground(&self, x: i32, z: i32) -> Option<i32> {
        let column = self.chunks.get(&ChunkPos::of_block(x, z))?.under_sky(x, z);
        (0..column.len() as i32).rev().find(|&y| column[y as usize].is_ground() && self.is_ground(IVec3::new(x, y, z)))
    }

    pub fn at(&self, p: IVec3) -> Option<Block> {
        Some(self.chunks.get(&ChunkPos::of_block(p.x, p.z))?.at(p))
    }

    /// Change a block, whether it's loaded or not. If that lets water in, it comes.
    pub fn set(&mut self, p: IVec3, block: Block) {
        if !(0..HEIGHT).contains(&p.y) {
            return;
        }
        if block.ice_layers().is_some() {
            self.melting.entry(p).or_insert(Melting { heat: 0.0, until: self.time });
        } else {
            self.melting.remove(&p);
        }
        self.touch_water(p, self.at(p), block);
        let seen_from_afar = |b: Block| b.is_water() || (b.is_solid() && !b.is_snow());
        if self.at(p).is_none_or(|b| b != block && seen_from_afar(b)) || seen_from_afar(block) {
            let pos = ChunkPos::of_block(p.x, p.z);
            // Flowing water changes all the time.
            if !self.flow.put_off_survey(pos) {
                self.unsurveyed.insert(pos);
            }
        }
        self.disturb(p, self.at(p), block);
        let bed = self.other_half(p).filter(|_| self.at(p) != Some(block));
        // One that's opened or closed is still there.
        let door = self.door_at(p).filter(|_| !block.is_door());
        // Snow that was there lies around what's put in it.
        let around = block.stands_in_snow() && !block.has_step();
        let snow = self.at(p).filter(|b| b.is_thin_snow() && around).and_then(Block::snow);
        let new_step = block.has_step() && self.at(p) != Some(block);
        if let Some((layers, _)) = snow {
            self.bury(p, layers);
        } else if !block.stands_in_snow() || new_step {
            self.bury(p, 0);
        }
        let pos = ChunkPos::of_block(p.x, p.z);
        self.keep_changes(pos);
        let before = self.at(p);
        self.put(p, block);
        if let Some(before) = before {
            self.log_change(p, before.lit_differently(block));
        }
        self.unsettle(p);
        self.cut_grass(p);
        self.drop_grass_top(p);
        self.lower_sticks(p);
        // Half a bed is no bed.
        if let Some(other) = bed.filter(|&other| self.at(other).is_some_and(|b| b.to_other_half().is_some())) {
            self.set(other, self.left_without(other));
        }
        // Nor is half a door.
        if let Some(other) = door.filter(|&other| self.at(other).is_some_and(Block::is_door)) {
            self.set(other, self.left_without(other));
        }
    }

    /// The other half of the player's bed that has one here.
    pub(crate) fn bed_at(&self, p: IVec3) -> Option<IVec3> {
        self.at(p)?.bed()?;
        self.other_half(p)
    }

    /// The other half of the bed, of players or of animals, that has one here.
    pub(crate) fn other_half(&self, p: IVec3) -> Option<IVec3> {
        let to_other = self.at(p)?.to_other_half()?;
        (self.at(p + to_other)?.to_other_half()? == -to_other).then_some(p + to_other)
    }

    /// The other half of the door that has one here.
    pub(crate) fn door_at(&self, p: IVec3) -> Option<IVec3> {
        let is_top = self.at(p).filter(|b| b.is_door())?.is_door_top();
        let other = if is_top { p - IVec3::Y } else { p + IVec3::Y };
        self.at(other).filter(|b| b.is_door() && b.is_door_top() != is_top).map(|_| other)
    }

    /// Like `set`, for falling snow and sticks: chunks aren't saved because of it, so elsewhere it's gone once it's far
    /// away. Doesn't go in the log.
    pub(crate) fn set_snow(&mut self, p: IVec3, block: Block) {
        // It may have been snow that kept water out.
        self.touch_water(p, self.at(p), block);
        self.bury(p, 0);
        let is_snow = |b: Block| b.lying_snow().is_some();
        if is_snow(block) || self.at(p).is_some_and(is_snow) {
            self.snow_kills_grass(p);
        }
        self.put(p, block);
        self.unsettle(p);
        self.drop_grass_top(p);
        self.lower_sticks(p);
    }

    /// A chunk that's loaded, or that's saved.
    pub(crate) fn known_chunk(&self, pos: ChunkPos) -> Option<&Arc<Chunk>> {
        self.chunks.get(&pos).or_else(|| self.unloaded.get(&pos))
    }

    /// The same, to change it.
    pub(crate) fn chunk_mut(&mut self, pos: ChunkPos) -> Option<&mut Chunk> {
        let chunk = self.chunks.get_mut(&pos).or_else(|| self.unloaded.get_mut(&pos))?;
        // It's to be saved again.
        self.changed.get_mut(&pos);
        Some(Arc::make_mut(chunk))
    }

    /// Change a block and nothing else.
    pub(crate) fn put(&mut self, p: IVec3, block: Block) {
        if let Some(before) = self.at(p) {
            self.turners.change(p, before, block);
            self.change_animal_bed(p, before, block);
            self.unhang(p, before, block);
            self.crush(p, before, block);
        }
        let before = self.at(p);
        if let Some(chunk) = self.chunk_mut(ChunkPos::of_block(p.x, p.z)) {
            let (x, z) = in_chunk(p.x, p.z);
            chunk.set(x, p.y, z, block);
        }
        if let Some(before) = before {
            self.match_reeds_top(p, before, block);
        }
    }

    /// A chunk as it is, or else as it would be without what grew in it.
    pub(crate) fn chunk_now(&self, pos: ChunkPos) -> Arc<Chunk> {
        if let Some(chunk) = self.known_chunk(pos).filter(|_| self.changed.contains_key(&pos)) {
            return chunk.clone();
        }
        let mut chunk = self.land.make(pos);
        self.add_beavers_work(pos, &mut chunk);
        Arc::new(chunk)
    }

    /// From a chunk that was just generated, the one that should be there.
    fn made_of(&mut self, pos: ChunkPos, generated: Chunk) -> Arc<Chunk> {
        if let Some(mut saved) = self.unloaded.remove(&pos) {
            let chunk = Arc::make_mut(&mut saved);
            self.forage_in(pos, &generated, chunk);
            self.root_saplings(pos, chunk);
            return saved;
        }
        let mut chunk = generated.clone();
        self.forage_in(pos, &generated, &mut chunk);
        self.add_beavers_work(pos, &mut chunk);
        self.grown_in(pos, &mut chunk);
        Arc::new(chunk)
    }

    fn add_chunk(&mut self, pos: ChunkPos, generated: Chunk) {
        let chunk = self.made_of(pos, generated);
        self.withered.remove(&pos);
        self.turnover += 1;
        // They're never generated.
        if self.changed.contains_key(&pos) {
            self.turners.find_in(pos, &chunk);
            self.find_animal_beds(pos, &chunk);
        }
        self.chunks.insert(pos, chunk);
        if self.beavers_work.contains_key(&pos) {
            self.unsurveyed.insert(pos);
        }
    }

    /// Let go of the other chunks.
    fn unload(&mut self, keep: impl Fn(&ChunkPos) -> bool) {
        self.turnover += 1;
        self.turners.forget(|pos| !keep(&pos));
        self.animal_beds.retain(|p| keep(&ChunkPos::of_block(p.x, p.z)));
        let gone = self.chunks.extract_if(|pos, _| !keep(pos));
        self.unloaded.extend(gone.filter(|(pos, _)| self.changed.contains_key(pos)));
    }

    /// From now on, a chunk is saved.
    pub(crate) fn keep_changes(&mut self, pos: ChunkPos) {
        if !self.changed.contains_key(&pos) {
            if !self.chunks.contains_key(&pos) {
                let chunk = self.land.make(pos);
                let chunk = self.made_of(pos, chunk);
                self.unloaded.insert(pos, chunk);
            }
            self.changed.insert(pos, ());
        }
    }

    /// All the blocks in chunks that are saved, but air.
    pub fn saved_blocks(&self) -> impl Iterator<Item = (IVec3, Block)> {
        let chunks = self.changed.keys().filter_map(|&pos| Some((pos, self.known_chunk(pos)?)));
        chunks.flat_map(|(pos, c)| c.filled().map(move |(i, b)| (Chunk::cell(pos, i), b)))
    }

    /// Everything that isn't as it was generated, in chunks that are saved. It's slow: only to find houses to move.
    pub fn changes(&self) -> impl Iterator<Item = (IVec3, Block)> {
        self.changed.keys().filter_map(|&pos| Some((pos, self.known_chunk(pos)?))).flat_map(|(pos, chunk)| {
            let cells = chunk.unlike(&self.land.chunk(pos)).into_iter();
            cells.map(move |(i, _, now)| (Chunk::cell(pos, i), now))
        })
    }

    /// Everywhere that a loaded block was changed, oldest first. Only ever grows.
    pub fn log(&self) -> &[Change] {
        &self.log
    }

    /// Take back what was logged since it was this long, before anyone saw that.
    pub(crate) fn unlog(&mut self, from: usize) -> Vec<Change> {
        self.log.split_off(from)
    }

    pub(crate) fn log_change(&mut self, at: IVec3, relit: bool) {
        self.log.push(Change { at, relit });
    }

    /// Whether there's nothing above a cell.
    pub fn sees_sky(&self, p: IVec3) -> bool {
        (p.y + 1..HEIGHT).all(|y| !self.block(p.x, y, p.z).is_some_and(|b| b.is_solid() || b.is_open_door()))
    }

    /// How much of a cell stops the player, from the bottom. What isn't loaded, and
    /// what's below the world, stops them, so they can't fall out of it.
    pub fn standing_height(&self, x: i32, y: i32, z: i32) -> f32 {
        self.standing_height_with(IVec3::new(x, y, z), 0)
    }

    /// The same, for someone who sinks this many more layers into loose snow.
    pub(crate) fn standing_height_with(&self, p: IVec3, sinks: u8) -> f32 {
        match self.at(p) {
            Some(block) if p.y >= 0 => {
                // Only into the topmost.
                let sinks = if sinks > 0 && self.snow_at(p + IVec3::Y).is_some() { 0 } else { sinks };
                let snow = Block::of_snow(self.buried(p), false);
                block.standing_height_with(sinks).max(snow.standing_height_with(sinks))
            }
            _ => 1.0,
        }
    }

    /// How far the sides of what stops the player are from those of its cell.
    pub(crate) fn inset(&self, p: IVec3) -> Vec3 {
        // Snow around it fills the cell.
        self.at(p).filter(|_| self.buried(p) == 0).map_or(Vec3::ZERO, Block::inset)
    }

    /// Whether some player is so close to a chunk that it's loaded.
    pub(crate) fn is_near(&self, pos: ChunkPos) -> bool {
        chunks_from(&self.centers, pos) <= self.load_radius.pow(2)
    }

    /// Load and unload chunks around the players, who are in these. Doesn't block, unless it `waits`.
    pub fn stream(&mut self, centers: &[ChunkPos]) {
        // A margin, so that going back and forth doesn't regenerate chunks.
        let keep = (self.load_radius + 2).pow(2);
        let mut generated: Vec<_> = if self.waits {
            self.generated.iter().take(self.pending.len()).collect()
        } else {
            self.generated.try_iter().collect()
        };
        generated.sort_by_key(|(pos, _)| (chunks_from(centers, *pos), pos.x, pos.z));
        for (pos, chunk) in generated {
            self.pending.remove(&pos);
            let wanted = chunks_from(centers, pos) <= keep || self.kept.contains(&pos);
            if wanted && !self.chunks.contains_key(&pos) {
                self.add_chunk(pos, chunk);
                self.fall_behind(pos);
                if !self.changed.contains_key(&pos) {
                    self.snowed.remove(&pos);
                }
            }
        }
        self.survey(SURVEYS);
        self.grow_grass(centers);
        self.catch_up_near(centers);
        // Tame animals also go somewhere while the players stay where they are.
        if self.centers != centers || self.keeps_others {
            self.keeps_others = false;
            self.centers = centers.to_vec();
            let kept = std::mem::take(&mut self.kept);
            self.unload(|pos| chunks_from(centers, *pos) <= keep || kept.contains(pos));
            self.kept = kept;
            self.windswept.retain(|pos, _| self.chunks.contains_key(pos));
            self.unslid.retain(|pos| self.chunks.contains_key(pos));
            for pos in self.caught_up.iter().copied().filter(|pos| !self.chunks.contains_key(pos)).collect::<Vec<_>>() {
                self.fall_behind(pos);
            }
            self.grounds.retain(|pos, _| self.chunks.contains_key(pos));
            self.grown.retain(|pos, _| self.chunks.contains_key(pos));
            self.buried.retain(|pos| self.chunks.contains_key(pos) || self.changed.contains_key(pos));
            self.fills.retain(|pos| self.chunks.contains_key(pos) || self.changed.contains_key(pos));
            self.snowed.retain(|pos| self.chunks.contains_key(pos) || self.changed.contains_key(pos));
            self.withered.retain(|pos| self.chunks.contains_key(pos));
            self.waters.retain(|pos| self.chunks.contains_key(pos) || self.changed.contains_key(pos));
            self.cut_grass.retain(|pos| self.chunks.contains_key(pos) || self.changed.contains_key(pos));
            let (chunks, changed) = (&self.chunks, &self.changed);
            self.forage.unload(|pos| chunks.contains_key(pos), |pos| changed.contains_key(pos));
            let growing = &self.growing;
            self.tended.retain(|p| chunks.contains_key(p) || changed.contains_key(p) || growing.contains_key(p));
            self.wanted = centers.iter().flat_map(|center| center.within(self.load_radius)).collect();
            if centers.len() > 1 {
                self.wanted.sort_by_key(|pos| chunks_from(centers, *pos));
            }
            self.wanted.extend(&self.kept);
            self.wanted.reverse();
        }
        while self.pending.len() < MAX_PENDING {
            let Some(pos) = self.wanted.pop() else { break };
            if !self.chunks.contains_key(&pos) && self.pending.insert(pos) {
                self.requests.send(pos).expect("the generator threads outlive the world");
            }
        }
    }

    /// Whether everything within the load radius is loaded, and has its grass and snow.
    pub fn is_settled(&self) -> bool {
        // Until it's first streamed, nothing is wanted yet.
        let asked = !self.centers.is_empty() && self.wanted.is_empty();
        asked
            && self.pending.is_empty()
            && self.unsurveyed.is_empty()
            // Those without grass don't get snow yet.
            && self.chunks.keys().all(|pos| self.is_grown(*pos))
            && self.behind().next().is_none()
            && self.courses.is_settled(&self.flow)
    }

    /// Load the chunks around a column right now, and return where to stand in it.
    pub fn prepare(&mut self, x: i32, z: i32) -> Point {
        let center = ChunkPos::of_block(x, z);
        let mut loaded = center.within(2);
        loaded.retain(|pos| !self.chunks.contains_key(pos));
        for &pos in &loaded {
            let chunk = self.land.make(pos);
            self.add_chunk(pos, chunk);
        }
        for pos in loaded {
            self.grow(pos);
        }
        let behind: Vec<_> = self.behind().collect();
        self.catch_up(&behind);
        let top = self.chunks[&center].top(x, z);
        Vec3::new(x as f32 + 0.5, top as f32 + 1.0, z as f32 + 0.5).into()
    }

    /// Find somewhere to start: dry, open ground near a column.
    pub(crate) fn prepare_spawn(&mut self, near: IVec2) -> Point {
        for i in 0..10000 {
            // A spiral outwards.
            let (angle, r) = (i as f32 * 2.4, (i as f32).sqrt() * 8.0);
            let (x, z) = (near.x + (angle.cos() * r) as i32, near.y + (angle.sin() * r) as i32);
            let ground = self.land.ground(x, z);
            let level = self.land.level(x, z);
            // Not up in the hills, if there's a clearing by a lake.
            if !(level + 2..WATER_LEVEL + if i < 6000 { 12 } else { 30 }).contains(&ground) {
                continue;
            }
            // In a clearing, if there is one, where there's grass to start with.
            if i <= 8000 && !is_clearing(&self.land, x, z) {
                continue;
            }
            let spawn = self.prepare(x, z).floor();
            let mut top = spawn.as_ivec3() - IVec3::Y;
            while self.at(top).is_some_and(Block::is_snow) {
                top.y -= 1;
            }
            if top.y == ground {
                return self.prepare(x, z);
            }
        }
        self.prepare(near.x, near.y)
    }
}
