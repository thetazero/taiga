use crate::Block;
use crate::Point;
use crate::by_chunk::ByChunk;
use crate::changes::{Change, LogReader};
use crate::chunk::{Chunk, ChunkPos, HEIGHT};
use crate::chunk_manager::{Arrived, ChunkEvent, ChunkListener, ChunkManager, gone};
use crate::cover::{self, Cover};
use crate::crops::Tilled;
use crate::currents::{Borders, Within};
use crate::footing::Footing;
use crate::forage::Forage;
use crate::hash::{HashMap, HashSet};
use crate::heat::{Far, Ground, Water};
use crate::ice::Melting;
use crate::land::{Land, LandNews, Made};
use crate::pace::Pace;
use crate::places::{PlaceSet, Places};
use crate::saplings::Growing;
use crate::skies::Skies;
use crate::sleep::is_bed_head;
use crate::soils::Soils;
use crate::turning::Turners;
use crate::water::{FULL, Flow};
use glam::{IVec2, IVec3, Vec3};
use std::sync::Arc;
use taiga_chunks::START;
use taiga_chunks::restored::Restored;

/// The chunks that someone can see, and what's known of them. Those around the players are loaded. All others there are, are
/// only in the world's file: see `let_go` and `fetch`. A world that isn't saved has all of them here.
pub struct World {
    /// What it's like from afar.
    pub land: Arc<Land>,
    pub(crate) chunks: ChunkManager,
    /// How often it changed which chunks are loaded, which of those have their grass and snow, or where the players are.
    pub(crate) turnover: u64,
    /// Wait for what other threads do, so that what happens doesn't depend on how fast they are. For tests.
    pub waits: bool,
    /// How many chunks may catch up in a tick.
    pub(crate) pace: Pace,
    /// Layers of loose snow around things that stand in it. Kept for all chunks there are.
    pub(crate) buried: ByChunk<Places<IVec3, u8>>,
    /// How often that changed, by chunk. See `rest`.
    pub(crate) stirred: HashMap<ChunkPos, u64>,
    /// When the grass in loaded chunks was last brought up to date.
    pub(crate) grown: HashMap<ChunkPos, f64>,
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
    /// The columns of water in chunks, if there are any. Kept like `buried`.
    pub(crate) waters: ByChunk<Vec<Water>>,
    /// The ground in loaded chunks, and in columns that aren't loaded but have something on or in them.
    pub(crate) grounds: HashMap<ChunkPos, Ground>,
    pub(crate) far_grounds: Places<IVec2, Far>,
    /// How warm the soil in loaded chunks was.
    pub(crate) soils: HashMap<ChunkPos, Soils>,
    /// All ice that isn't on water.
    pub(crate) melting: Places<IVec3, Melting>,
    /// How warm the air is in rooms, in the cells where there may be water below.
    pub(crate) air_over_water: Places<IVec3, f32>,
    /// How full the topmost blocks of water are, in sixteenths, unless it's as usual. Kept like `buried`.
    pub(crate) fills: ByChunk<Places<IVec3, u8>>,
    /// The water near the player.
    pub(crate) flow: Flow,
    /// How much of it goes over the borders of chunks. Kept like `buried`.
    pub(crate) borders: ByChunk<Borders>,
    /// How it goes in them, as of when it last stopped moving there. Kept like `buried`.
    pub(crate) currents: ByChunk<Within>,
    /// Where something may not be held up anymore, as blocks or snow changed.
    pub(crate) disturbed: HashSet<ChunkPos>,
    /// Ladders and signs whose wall may be gone.
    pub(crate) unhung: PlaceSet<IVec3>,
    /// What broke because something took its place, or the floor under it is gone, and where. See `small`.
    pub(crate) broken: Vec<(IVec3, Block)>,
    /// Where the heads of players' beds were that are gone since the last tick.
    pub(crate) beds_gone: Vec<IVec3>,
    /// All trees that stand, by the chunk they stand in, and saplings.
    pub(crate) growing: ByChunk<Vec<Growing>>,
    /// How far along trees were when they were last brought up to date. Kept like `buried`.
    pub(crate) tended: ByChunk<i64>,
    /// Where players, animals, sleds and boats are: trees don't grow into them.
    pub(crate) bodies: Vec<Point>,
    /// Where there are axles and wheels in loaded chunks.
    pub(crate) turners: Turners,
    pub(crate) tilled: Tilled,
    /// Where there are beds for animals in loaded chunks: see `beds`.
    pub(crate) animal_beds: PlaceSet<IVec3>,
    /// Where there are heaps of bones in loaded chunks: see `skeletons`.
    pub(crate) bones: PlaceSet<IVec3>,
    /// What animals ate.
    pub(crate) forage: Forage,
    /// How fast the water goes where the player is, if a server told. Only it knows the rest.
    pub(crate) told_current: Vec3,
    /// Where animals can walk in loaded chunks.
    pub(crate) footing: Footing,
    /// What's dark in loaded chunks.
    pub(crate) dark: crate::dark::Known,
    /// How bright northern lights are, as a server told: see `climate::aurora`.
    pub(crate) told_aurora: f32,
    /// What a server told of the land that `land` is yet to learn.
    pub(crate) land_news: LandNews,
    /// The column that new players start in: `START`, unless the save says another.
    pub(crate) start: IVec2,
    /// Its weather. See `keep_weather`.
    pub(crate) skies: Skies,
    /// How much snow and ice there is all over the world, as it's seen from afar.
    pub cover: Cover,
    /// What a server keeps to know that.
    pub(crate) covering: Option<cover::Kept>,
}

/// A field of `World` that's new has to be told of in `News` too, unless clients needn't know it. Then it goes to the latter
/// here, and nothing that clients call may go by it: they'd have to ask a `Question`.
///
/// If it's kept by chunk, it also goes in `World::tell_of_chunks`, to be let go of with those.
const _: fn(World) = |world| {
    let World {
        // Told.
        land: _,
        chunks: _,
        buried: _,
        grown: _,
        time: _,
        caught_up: _,
        fills: _,
        forage: _,
        told_current: _,
        told_aurora: _,
        skies: _,
        cover: _,
        // Worked out anew from the chunks.
        dark: _,
        footing: _,
        // The client's own.
        land_news: _,
        // Not at all.
        turnover: _,
        stirred: _,
        waits: _,
        pace: _,
        start: _,
        snowed: _,
        unslid: _,
        windswept: _,
        unsettled: _,
        before_snow: _,
        waters: _,
        grounds: _,
        far_grounds: _,
        soils: _,
        melting: _,
        air_over_water: _,
        flow: _,
        borders: _,
        currents: _,
        disturbed: _,
        unhung: _,
        broken: _,
        beds_gone: _,
        growing: _,
        tended: _,
        bodies: _,
        turners: _,
        tilled: _,
        animal_beds: _,
        bones: _,
        covering: _,
    } = world;
};

/// How many changed chunks are looked at from afar at a time.
const SURVEYS: usize = 2;
impl World {
    pub fn new(seed: u32, load_radius: i32) -> Self {
        Self::on_land(Arc::new(Land::new(seed)), load_radius)
    }

    pub(crate) fn on_land(land: Arc<Land>, load_radius: i32) -> Self {
        let skies = Skies::Usual(land.seed());
        Self::with(ChunkManager::new(land.clone(), load_radius), land, skies)
    }

    /// One that a client is told about. Nothing is ever generated in it.
    pub(crate) fn seen(land: Arc<Land>, load_radius: i32) -> Self {
        Self::with(ChunkManager::told(land.clone(), load_radius), land, Skies::Told(Vec::new()))
    }

    fn with(chunks: ChunkManager, land: Arc<Land>, skies: Skies) -> Self {
        Self {
            skies,
            cover: Cover::default(),
            covering: None,
            land,
            chunks,
            turnover: 0,
            waits: false,
            pace: Pace::default(),
            buried: ByChunk::default(),
            stirred: HashMap::default(),
            grown: HashMap::default(),
            time: 0.0,
            snowed: ByChunk::default(),
            caught_up: HashSet::default(),
            unsettled: PlaceSet::default(),
            unhung: PlaceSet::default(),
            broken: Vec::new(),
            beds_gone: Vec::new(),
            before_snow: HashMap::default(),
            unslid: HashSet::default(),
            windswept: HashMap::default(),
            waters: ByChunk::default(),
            grounds: HashMap::default(),
            far_grounds: Places::default(),
            soils: HashMap::default(),
            melting: Places::default(),
            air_over_water: Places::default(),
            fills: ByChunk::default(),
            flow: Flow::default(),
            borders: ByChunk::default(),
            currents: ByChunk::default(),
            disturbed: HashSet::default(),
            growing: ByChunk::default(),
            tended: ByChunk::default(),
            bodies: Vec::new(),
            turners: Turners::default(),
            tilled: Tilled::default(),
            animal_beds: PlaceSet::default(),
            bones: PlaceSet::default(),
            forage: Forage::default(),
            told_current: Vec3::ZERO,
            dark: Default::default(),
            footing: Footing::default(),
            told_aurora: 0.0,
            land_news: LandNews::default(),
            start: START,
        }
    }

    pub fn seed(&self) -> u32 {
        self.land.seed()
    }

    pub fn load_radius(&self) -> i32 {
        self.chunks.load_radius()
    }

    pub fn chunk(&self, pos: ChunkPos) -> Option<&Arc<Chunk>> {
        self.chunks.get(&pos)
    }

    /// The block at a position; `None` where the world isn't loaded.
    pub fn block(&self, x: i32, y: i32, z: i32) -> Option<Block> {
        self.at(IVec3::new(x, y, z))
    }

    /// The highest y that water ever had in a column, or water close by, as `Chunk::level`.
    pub(crate) fn level(&self, x: i32, z: i32) -> i32 {
        self.chunks.level(x, z)
    }

    /// The y of the highest solid block in a column, as `Chunk::top`, if it's loaded.
    pub(crate) fn top(&self, x: i32, z: i32) -> Option<i32> {
        self.chunks.top(x, z)
    }

    /// Tell `land` about this many of the chunks that changed.
    pub(crate) fn survey(&mut self, most: usize) {
        for pos in self.chunks.take_unsurveyed(most) {
            let trees = self.trees_in_chunk(pos);
            self.chunks.survey(pos, trees);
        }
    }

    /// Whether this is part of the ground, rather than of a wall or a roof: there's more of it below and around.
    pub(crate) fn is_ground(&self, p: IVec3) -> bool {
        self.chunks.is_ground(p)
    }

    /// The y of the highest ground in a column, if it's loaded.
    pub(crate) fn ground(&self, x: i32, z: i32) -> Option<i32> {
        self.chunks.ground(x, z)
    }

    /// Whether that's in a cell or anywhere above it.
    pub(crate) fn has_ground_from(&self, p: IVec3) -> bool {
        self.chunks.has_ground_from(p)
    }

    pub fn at(&self, p: IVec3) -> Option<Block> {
        self.chunks.at(p)
    }

    /// Everywhere that there's such a block, in all chunks there are. It takes a moment.
    pub fn find(&self, is: impl Fn(Block) -> bool + Sync) -> Vec<(IVec3, Block)> {
        self.chunks.all().find(is)
    }

    /// The same, if there's a chunk, loaded or not.
    #[cfg(test)]
    pub(crate) fn known_block(&self, p: IVec3) -> Option<Block> {
        self.chunks.known_block(p)
    }

    /// Change a block, whether it's loaded or not. If that lets water in, it comes.
    pub fn set(&mut self, p: IVec3, block: Block) {
        if !(0..HEIGHT).contains(&p.y) {
            return;
        }
        self.make_chunk(ChunkPos::of_block(p.x, p.z));
        let block = self.left_by(p, block);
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
                self.chunks.survey_later(pos);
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
        let before = self.at(p);
        self.put(p, block);
        if let Some(before) = before {
            self.log_change(p, before.lit_differently(block));
        }
        self.unsettle(p);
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

    /// Like `set`, for falling snow and sticks. Doesn't go in the log.
    pub(crate) fn set_snow(&mut self, p: IVec3, block: Block) {
        // It may have been snow that kept water out.
        self.touch_water(p, self.at(p), block);
        let was_floor = self.at(p) == Some(Block::Snow) && !block.is_level();
        self.bury(p, 0);
        self.put(p, block);
        self.unsettle(p);
        self.drop_grass_top(p);
        self.lower_sticks(p);
        // Deep snow holds up what needs a floor, until it melts.
        if was_floor && self.at(p + IVec3::Y).is_some_and(Block::needs_floor) {
            self.loosen(p + IVec3::Y);
        }
    }

    /// A chunk as it is now, loaded or not. It takes a moment to unpack one that isn't, or to read it.
    pub(crate) fn known_chunk(&self, pos: ChunkPos) -> Option<Arc<Chunk>> {
        self.chunks.blocks(&pos)
    }

    /// One that's in memory, to change it: see `fetch`.
    pub(crate) fn chunk_mut(&mut self, pos: ChunkPos) -> Option<&mut Chunk> {
        self.chunks.edit(&pos)
    }

    /// Change a block and nothing else.
    pub(crate) fn put(&mut self, p: IVec3, block: Block) {
        if let Some(before) = self.at(p) {
            self.turners.change(p, before, block);
            self.tilled.change(p, before, block);
            self.change_animal_bed(p, before, block);
            self.change_bones(p, before, block);
            if is_bed_head(before) && !is_bed_head(block) {
                self.beds_gone.push(p);
            }
            self.unhang(p, before, block);
            self.crush(p, before, block);
        }
        let before = self.at(p);
        // Loaded or not.
        if let Some(was) = self.chunks.set(p, block) {
            self.tread(p, was, block);
        }
        if let Some(before) = before {
            self.match_reeds_top(p, before, block);
        }
    }

    /// Have a chunk in memory, if there is one: it may only be in the world's file. Returns whether there is.
    pub(crate) fn fetch(&mut self, pos: ChunkPos) -> bool {
        if let Some(restored) = self.chunks.read(&pos) {
            self.restore(pos, restored);
        }
        self.chunks.has(&pos)
    }

    /// Whether there's a chunk, though it may only be in the world's file.
    pub(crate) fn exists(&self, pos: ChunkPos) -> bool {
        self.chunks.exists(&pos)
    }

    /// Have there be a chunk, if there's none yet: it's generated right now.
    pub(crate) fn make_chunk(&mut self, pos: ChunkPos) {
        if !self.fetch(pos)
            && let Some(made) = self.chunks.make(pos)
        {
            self.add_made(pos, made);
        }
    }

    /// A chunk was just generated, so there's one now.
    fn add_made(&mut self, pos: ChunkPos, mut made: Made) {
        self.chunks.know(pos, made.surveyed.take().expect("it's put in its place once"), true);
        self.add_trees(pos, &made);
        self.add_borders(pos, made.borders);
        self.currents.or_insert(pos, made.currents);
        self.chunks.add(pos, made.sown);
    }

    /// A chunk from a save. It needn't be saved again.
    pub(crate) fn restore(&mut self, pos: ChunkPos, restored: Restored) {
        let Restored { blocks, surveyed, has_work, trees, .. } = restored;
        if let Some(surveyed) = surveyed {
            self.chunks.know(pos, surveyed, false);
        }
        if has_work {
            // It may be from when less had to be held up.
            self.disturbed.insert(pos);
        }
        self.chunks.restore(pos, blocks);
        self.growing.share(pos, (!trees.is_empty()).then(|| Arc::new(trees)));
        self.tended.share(pos, restored.tended.map(Arc::new));
        self.snowed.share(pos, restored.snowed.map(Arc::new));
        self.borders.share(pos, Some(Arc::new(restored.borders)));
        self.currents.share(pos, Some(Arc::new(restored.currents)));
        self.waters.share(pos, crate::save::waters(&restored.waters).map(Arc::new));
        let Restored { stripped, buried, fills, .. } = restored;
        self.forage.stripped.share(pos, (!stripped.is_empty()).then(|| Arc::new(stripped)));
        self.buried.share(pos, (!buried.is_empty()).then(|| Arc::new(buried)));
        self.fills.share(pos, (!fills.is_empty()).then(|| Arc::new(fills)));
    }

    /// Whether memory has the only copy of a chunk as it is now: it changed since the last save, or that isn't done.
    pub(crate) fn is_only_here(&mut self, pos: &ChunkPos) -> bool {
        self.chunks.is_only_here(pos)
            || self.flow.is_unsurveyed(pos)
            || self.unsaved().iter().any(|some| some.contains(pos))
    }

    /// Whether a chunk changed since `land` was told what it looks like.
    pub(crate) fn is_unsurveyed(&self, pos: &ChunkPos) -> bool {
        self.chunks.is_unsurveyed(pos) || self.flow.is_unsurveyed(pos)
    }

    /// Let go of those of some chunks that nobody in these can see, and of all that's known of them. Those that are only here
    /// stay. Returns how many it let go of.
    fn let_go(&mut self, centers: &[ChunkPos], mut some: Vec<ChunkPos>) -> usize {
        some.retain(|pos| !self.is_only_here(pos));
        let count = self.chunks.let_go(centers, &some);
        self.tell_of_chunks();
        count
    }

    /// The same for a few chunks that nobody could see for the longest, as in each tick.
    fn let_go_of_some(&mut self, centers: &[ChunkPos]) {
        if self.chunks.shelf().is_some() {
            let some = self.chunks.find_unseen(centers);
            let gone = self.let_go(centers, some);
            let some = self.chunks.find_idle();
            let blocks = self.let_go_of_blocks(centers, some);
            self.chunks.give_back(gone + blocks);
        }
    }

    /// Let go of the blocks of some chunks that nobody in these is near, and of all that's kept by chunk of them, but not of
    /// what they look like from afar.
    fn let_go_of_blocks(&mut self, centers: &[ChunkPos], some: Vec<ChunkPos>) -> usize {
        let (stay, go): (Vec<_>, Vec<_>) = some.into_iter().partition(|pos| self.is_only_here(pos));
        self.chunks.stay_idle(stay);
        let count = self.chunks.let_go_of_blocks(centers, go);
        self.tell_of_chunks();
        count
    }

    /// The same for all chunks at once.
    pub(crate) fn let_go_of_all(&mut self, centers: &[ChunkPos]) {
        let all = self.chunks.not_loaded();
        let gone = self.let_go(centers, all.clone()) + self.let_go_of_blocks(centers, all);
        self.chunks.give_back(gone);
        self.chunks.give_back(0);
        self.chunks.look_far_again();
    }

    /// Load a chunk that there is.
    fn load_chunk(&mut self, pos: ChunkPos) {
        let Some(chunk) = self.chunks.take_stored(&pos) else { return };
        self.root_saplings(pos, &chunk);
        self.find_trees(pos);
        self.chunks.load(pos, chunk);
        self.find_plants(pos);
    }

    /// Bring what's kept by chunk up to date with which are loaded.
    pub(crate) fn tell_of_chunks(&mut self) {
        let events = self.chunks.events_for_world();
        if events.is_empty() {
            return;
        }
        for event in &events {
            if let ChunkEvent::Loaded(pos) = event {
                self.find_in(*pos);
            }
        }
        // First, as that's noted in `snowed`.
        gone(&events).for_each(|(pos, _)| self.fall_behind(pos));
        // What's kept for which chunks goes by its type.
        let kept: [&mut dyn ChunkListener; 20] = [
            &mut self.turners,
            &mut self.tilled,
            &mut self.animal_beds,
            &mut self.bones,
            &mut self.windswept,
            &mut self.unslid,
            &mut self.grounds,
            &mut self.soils,
            &mut self.grown,
            &mut self.buried,
            &mut self.stirred,
            &mut self.fills,
            &mut self.borders,
            &mut self.currents,
            &mut self.snowed,
            &mut self.waters,
            &mut self.forage,
            &mut self.tended,
            &mut self.growing,
            &mut self.footing,
        ];
        kept.into_iter().for_each(|kept| kept.hear(&events));
    }

    /// Look for what's to be known of in a chunk that was just loaded.
    fn find_in(&mut self, pos: ChunkPos) {
        self.turnover += 1;
        if let Some(chunk) = self.chunks.get(&pos).cloned() {
            self.turners.find_in(pos, &chunk);
            self.tilled.find_in(pos, &chunk);
            self.find_animal_beds(pos, &chunk);
            self.find_bones(pos, &chunk);
        }
    }

    /// Everywhere that a loaded block was changed, oldest first. The world lets go of what all have seen who read it, when
    /// the next tick starts.
    pub fn log(&self) -> &[Change] {
        self.chunks.log()
    }

    /// What's new in the log since they last asked, from the first time on.
    pub fn changes_for(&self, reader: &mut LogReader) -> &[Change] {
        self.chunks.changes_for(reader)
    }

    pub(crate) fn trim_log(&mut self) {
        self.chunks.trim_log();
    }

    /// Take back what was logged since it was this long, before anyone saw that.
    pub(crate) fn unlog(&mut self, from: usize) -> Vec<Change> {
        self.chunks.unlog(from)
    }

    pub(crate) fn log_change(&mut self, at: IVec3, relit: bool) {
        self.chunks.log_change(at, relit);
    }

    /// Whether there's nothing above a cell.
    pub fn sees_sky(&self, p: IVec3) -> bool {
        self.chunks.sees_sky(p)
    }

    /// Whether something over a cell keeps rain out of it.
    pub(crate) fn is_covered(&self, p: IVec3) -> bool {
        self.chunks.is_covered(p)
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
                let snow = Block::of_snow(self.buried(p));
                let ice = if self.is_iced_with(p, block) { FULL } else { 0.0 };
                block.standing_height_with(sinks).max(snow.standing_height_with(sinks)).max(ice)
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
        self.chunks.is_near(pos)
    }

    /// Load and unload chunks around the players, who are in these. Doesn't block, unless it `waits`.
    pub fn stream(&mut self, centers: &[ChunkPos]) {
        let Arrived { restored, new, wanted } = self.chunks.arrived(centers, self.waits);
        for (pos, chunk) in restored {
            self.restore(pos, chunk);
        }
        for (pos, made) in new {
            // One beside it may have needed it at once.
            if !self.chunks.has(&pos) {
                self.add_made(pos, made);
            }
        }
        wanted.into_iter().for_each(|pos| self.load_chunk(pos));
        self.tell_of_chunks();
        self.survey(SURVEYS);
        self.chunks.atlas.go_on();
        self.catch_up_near(centers);
        self.grow_near(centers);
        if self.chunks.move_to(centers) {
            self.turnover += 1;
            self.tell_of_chunks();
        }
        self.let_go_of_some(centers);
        self.chunks.ask();
    }

    /// How bright northern lights would be in a dark, clear sky, 0 to 1, for someone who was told.
    pub fn aurora(&self) -> f32 {
        self.told_aurora
    }

    /// Have there be land this far around the players, in chunks, for whoever sees it from afar. It's made in the
    /// background, nearest first.
    pub fn see_far(&mut self, radius: i32) {
        self.chunks.see_far(radius);
    }

    /// Whether everything within the load radius is loaded, and has its snow and what grew.
    pub fn is_settled(&self) -> bool {
        self.chunks.has_all() && !self.chunks.has_unsurveyed() && self.behind().next().is_none()
    }

    /// Load the chunks around a column right now, and return where to stand in it.
    pub fn prepare(&mut self, x: i32, z: i32) -> Point {
        let center = ChunkPos::of_block(x, z);
        let mut loaded = center.within(2);
        loaded.retain(|pos| !self.chunks.is_loaded(pos));
        for &pos in &loaded {
            self.make_chunk(pos);
            self.load_chunk(pos);
        }
        self.tell_of_chunks();
        let behind: Vec<_> = self.behind().collect();
        self.catch_up(&behind);
        let top = self.chunks[&center].top(x, z);
        Vec3::new(x as f32 + 0.5, top as f32 + 1.0, z as f32 + 0.5).into()
    }

    /// Where new players start: on the ground, not on the tree that may stand there, or on the water.
    pub(crate) fn start_point(&self) -> Point {
        let IVec2 { x, y: z } = self.start;
        let top = self.land.ground(x, z).max(self.land.level(x, z));
        Vec3::new(x as f32 + 0.5, top as f32 + 1.0, z as f32 + 0.5).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made;
    use glam::Vec3Swizzles;

    #[test]
    fn new_players_start_on_the_ground_at_the_start() {
        let sim = made::sim(1, 2);
        let below = sim.player.pos.floor().as_ivec3() - IVec3::Y;
        assert_eq!(below.xz(), START);
        assert_eq!(below.y, sim.world.land.ground(START.x, START.y));
    }

    #[test]
    fn a_saved_world_keeps_its_start() {
        let mut sim = made::sim(1, 2);
        sim.world.start = IVec2::new(20, -30);
        let again = made::load(&sim.save().reread().unwrap(), 2).unwrap();
        assert_eq!(again.world.start, sim.world.start);
    }
}
