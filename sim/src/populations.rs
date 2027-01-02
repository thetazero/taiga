//! Where the game and `Regions` meet: animals become real as land loads, and numbers again as it unloads, with as many
//! calories before and after: see `newcomers`. Numbers have no eggs: what's in those on land that unloads is part of the
//! number, and birds on land that loads lay new ones.

use crate::animals::{Animal, Animals, DECIDES, Kind, TURNS_UP};
use crate::bees::{Hive, honey_by_chunk};
use crate::chunk::{Chunk, ChunkPos, SIZE};
use crate::chunk_manager::{ChunkEvent, ChunkListener, ChunkManager};
use crate::climate::{self, Season, Weather, season};
use crate::dark::bears_fungus;
use crate::ecology::Ecology;
use crate::forage::{Eaten, Plant};
use crate::generate::WATER_LEVEL;
use crate::hash::{HashMap, HashSet};
use crate::jobs::Job;
use crate::metrics::count_far_animals;
use crate::newcomers::{Body, Place, newcomer};
use crate::overview::Progress;
use crate::players::Crowd;
use crate::regions::caves::is_dusk;
use crate::regions::fares::Fares;
use crate::regions::kinds::{FOOD, Food, KINDS};
use crate::regions::real::{Head, REAL, goes_in_herds, grows_as, number};
use crate::regions::{Passed, Regions};
use crate::save::{SavedHead, SavedNumbers, Squares};
use crate::store::Shelf;
use crate::sun::{beam, sun};
use crate::tally::Why;
use crate::ways::{CHUNKS, Look, Seen};
use crate::{DAY, Flat, Land, Point, Sim, World};
use glam::{IVec3, Vec2};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::JoinHandle;

/// How many spots in a chunk are tried for one that turns up there.
const SPOTS: usize = 8;

/// How far off chunks may load before what was eaten there is next looked at, in chunks.
const SOON: i32 = 16;
/// How near the edge of loaded land one leaves it, in blocks, if it's going on there.
const EDGE: f32 = 8.0;
/// How much of setting them up in a new world is done before ice dragons get their nests, about.
const SET_UP: f32 = 0.9;
/// Who's around in the view behind the main menu, and how far from its middle, in blocks.
const IN_VIEW: [(Kind, usize); 11] = [
    (Kind::Deer, 4),
    (Kind::Moose, 1),
    (Kind::Hare, 4),
    (Kind::Chipmunk, 3),
    (Kind::Squirrel, 2),
    (Kind::Grouse, 2),
    (Kind::Jay, 2),
    (Kind::GreatTit, 3),
    (Kind::Warbler, 3),
    (Kind::Chaffinch, 3),
    (Kind::Robin, 3),
];
const VIEW: (f32, f32) = (10.0, 36.0);
/// How many chunks are looked at in a tick for whether animals can still go the same ways.
const LOOKS: usize = 4;

/// The kinds that there used to be the most of. The land feeds half as many of them as it did: see `Sim::halve_animals`.
pub(crate) const NOW_HALF: [Kind; 4] = [Kind::Hare, Kind::Squirrel, Kind::Chipmunk, Kind::Robin];

/// Whether those of a kind that aren't on loaded land are numbers: all but ice dragons, which come with their lairs, and
/// frost walkers, which come with the cold.
pub(crate) fn is_number(kind: Kind) -> bool {
    number(kind).is_some()
}

fn middle_of(pos: ChunkPos) -> Flat {
    (Vec2::new(pos.x as f32 + 0.5, pos.z as f32 + 0.5) * SIZE as f32).into()
}

/// Whether those of a kind stay where they are now, if it's this warm outside: they sleep, keep out of the cold, or live
/// under the ice. Then none come to loaded land, or they'd pile up there, as none get off it.
fn stays_in(kind: Kind, time: f64, warmth: f32) -> bool {
    let winter = season(time) == Season::Winter && kind.hibernates();
    // Herds go together, by their own rules.
    !goes_in_herds(kind) && (winter || kind.sleeps(climate::hour(time), USUAL) || kind.keeps_in_at(warmth))
}

/// All that's in a chunk, with so much honey.
fn with_honey(mut foods: [f32; FOOD], honey: f32) -> [f32; FOOD] {
    foods[Food::Honey as usize] = honey;
    foods
}

/// How late most do everything: see `Kind::sleeps`.
const USUAL: f32 = 0.5;
/// How many geese come together, at most.
const FLOCK: usize = 15;

/// How many of those are read from the world's file at a time, at most. Few stay in memory that nobody sees.
const READS: usize = 16;

/// Chunks, each only once, in the order that they came in, and those of them that are being read from the world's file.
#[derive(Default)]
struct Looks {
    next: VecDeque<ChunkPos>,
    coming: Vec<ChunkPos>,
    all: HashSet<ChunkPos>,
}

impl Looks {
    fn add(&mut self, pos: ChunkPos) {
        if self.all.insert(pos) {
            self.next.push_back(pos);
        }
    }

    /// Up to so many that can be looked at now. `known` gives one if it's in memory, and `bring` has it read, and tells whether
    /// that's done, or there's no such chunk. Those that were read come first, before they're let go of again.
    fn take<T, C>(
        &mut self,
        most: usize,
        from: &mut C,
        known: impl Fn(&C, ChunkPos) -> Option<T>,
        bring: impl Fn(&mut C, ChunkPos) -> bool,
    ) -> Vec<(ChunkPos, T)> {
        let mut found = Vec::new();
        for pos in std::mem::take(&mut self.coming) {
            let chunk = if found.len() < most { known(from, pos) } else { None };
            if let Some(chunk) = chunk {
                self.all.remove(&pos);
                found.push((pos, chunk));
            } else if found.len() >= most || !bring(from, pos) {
                self.coming.push(pos);
            } else {
                self.all.remove(&pos);
            }
        }
        for _ in found.len()..most {
            if self.coming.len() >= READS {
                break;
            }
            let Some(pos) = self.next.pop_front() else { break };
            if let Some(chunk) = known(from, pos) {
                self.all.remove(&pos);
                found.push((pos, chunk));
            } else if bring(from, pos) {
                self.all.remove(&pos);
            } else {
                self.coming.push(pos);
            }
        }
        found
    }

    /// All that are left, to save them.
    fn left(&self) -> impl Iterator<Item = ChunkPos> {
        self.coming.iter().chain(&self.next).copied()
    }
}

/// The animals of a whole world that's being played.
pub struct Populations {
    land: Arc<Land>,
    /// There are none behind the main menu, which only has the few that are in view, in most tests, and in tools that don't need them. A world that's played has them
    /// from the start: see `Sim::set_up_animals`.
    regions: Option<Regions>,
    /// Where what's found out about the land for them is kept.
    file: PathBuf,
    /// Working out what happens in their next step takes longer than there's time for in a tick.
    step: Option<JoinHandle<Passed>>,
    /// What's left to do of the last one.
    left: Option<Left>,
    /// The chunks that loaded, or unloaded, since that was last seen to: those have what they were like.
    changed: Vec<(ChunkPos, Option<Arc<Chunk>>)>,
    /// The chunks that are yet to be looked at for where animals can go now.
    looks: Looks,
    /// The squares that regions are in that the world's file doesn't have as they are, but for those that `regions` has, and
    /// those of them that a save was begun with.
    squares: Squares,
    saving: Squares,
    /// Those that are real, but have no room where they'd be yet.
    waiting: Vec<Head>,
    /// How many of the first of those are yet to be tried. Only one that walks is in each tick: the land around it has to be
    /// looked at to tell whether it would be shut in there, which takes long where nobody did yet.
    untried: usize,
    /// Until when they've lived, and those on loaded land.
    time: Option<f64>,
    passed: Option<f64>,
    /// What a save had, if they aren't set up. Tools change such worlds too, and save them again.
    saved: Option<SavedNumbers>,
    /// Whether some land that was loaded when it was saved is yet to load.
    loading: bool,
    /// How those on loaded land fared in the last step.
    fares: Fares,
    /// What's left to look at of the land, if it's being looked at.
    reading: Option<Reading>,
}

/// What's left to do of a step that passed, each in a tick of its own: all of it at once makes one long.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Left {
    /// Herds go on, and then the rest.
    Herds,
    /// Those on loaded land fare as the numbers do: see `Sim::fare`.
    Fare,
}

/// Looking at the land, some of it in each tick: all at once takes longer than there's time for.
struct Reading {
    chunks: Vec<ChunkPos>,
    /// The chunks around players, also those that may load soon, and how much was eaten in those that were looked at.
    around: Vec<ChunkPos>,
    /// It's `None` once that's done.
    shares: Option<HashMap<ChunkPos, Eaten>>,
    /// How many of those around players are looked at in a tick, and then of loaded land.
    each: [usize; 2],
}

/// Over how many ticks what's around players is looked at, however much there is, and then loaded land. It has to be done long
/// before the next step, and the first before anyone gets through `SOON`.
const SPREAD: [usize; 2] = [60, 240];

impl Populations {
    pub fn new(land: Arc<Land>) -> Self {
        Self {
            file: Regions::unsaved(land.origin_if_known()),
            land,
            regions: None,
            step: None,
            left: None,
            changed: Vec::new(),
            looks: Looks::default(),
            reading: None,
            squares: Squares::new(),
            saving: Squares::new(),
            waiting: Vec::new(),
            untried: 0,
            time: None,
            passed: None,
            saved: None,
            loading: false,
            fares: Fares::default(),
        }
    }

    /// The world is saved in this file, so keep what's found out about its land beside that.
    pub(crate) fn keep_beside(&mut self, world: &Path) {
        self.file = Regions::beside(world);
    }

    /// A herd goes to another spot: see `Regions::move_on`.
    pub(crate) fn move_on(&mut self, tag: u32, was_there: bool) {
        if let Some(regions) = &mut self.regions {
            regions.move_on(tag, was_there);
        }
    }

    pub fn regions(&self) -> Option<&Regions> {
        self.regions.as_ref()
    }

    pub(crate) fn regions_mut(&mut self) -> Option<&mut Regions> {
        self.regions.as_mut()
    }

    /// Have these from now on.
    pub fn set(&mut self, mut regions: Regions, chunks: &ChunkManager) {
        self.changed = chunks.loaded().map(|pos| (*pos, None)).collect();
        self.changed.iter().for_each(|(pos, _)| self.looks.add(*pos));
        if let Some(saved) = self.saved.take() {
            regions.restore(&saved);
            (self.time, self.passed, self.loading) = (saved.time, saved.time, true);
            for head in saved.heads {
                let Some(kind) = Kind::named(&head.kind) else { continue };
                regions.leave(Head::number(kind, head.pos.into(), head.herd, head.grown));
            }
        }
        // Until the first step, which only passes while someone is there.
        count_far_animals(&regions.counts());
        (self.regions, self.step, self.left) = (Some(regions), None, None);
    }

    /// Have those of a save, once they're set up.
    pub(crate) fn restore(&mut self, mut saved: Option<SavedNumbers>) {
        let looks = saved.iter_mut().flat_map(|saved| std::mem::take(&mut saved.looks));
        looks.for_each(|i| self.looks.add(ChunkPos::new(i as i32 % CHUNKS, i as i32 / CHUNKS)));
        self.saved = saved;
    }

    /// These are the squares of a save that isn't in the world's file.
    pub(crate) fn have_squares(&mut self, squares: Squares) {
        self.squares = squares;
    }

    /// The squares that changed since the last save. Those that it was begun with are among them if it's yet to succeed.
    pub(crate) fn take_squares(&mut self) -> Squares {
        self.saving.append(&mut self.squares);
        self.saving.extend(self.regions.iter_mut().flat_map(Regions::take_changed));
        self.saving.clone()
    }

    /// Those are in the world's file now.
    pub(crate) fn squares_are_saved(&mut self) {
        self.saving.clear();
    }

    /// All squares, if they're set up. The rest are in the world's file.
    pub(crate) fn all_squares(&self, shelf: Option<&Arc<Shelf>>) -> Squares {
        let mut all = read_squares(shelf);
        all.extend(self.saving.clone());
        all.extend(self.squares.clone());
        all.extend(self.regions.iter().flat_map(Regions::changed_squares));
        all
    }

    /// Look at some of the chunks that changed: where animals can go, and so which regions there are, goes by that.
    fn look(&mut self, chunks: &mut ChunkManager) {
        // What passes in a step is for the regions as they were when it was begun, until all of it is done. What just loaded is
        // to be real first.
        let is_ready = self.step.is_none() && self.left.is_none() && self.changed.is_empty();
        let Some(regions) = self.regions.as_mut().filter(|_| is_ready) else { return };
        for (pos, chunk) in self.looks.take(LOOKS, chunks, |chunks, pos| chunks.share(&pos), ChunkManager::bring) {
            self.fares.forget(&regions.look_at(pos, Look::at_stored(&chunk)));
        }
    }

    /// One is only a number from now on.
    pub(crate) fn leave(&mut self, animal: &Animal) {
        match (&mut self.regions, &mut self.saved) {
            (Some(regions), _) => regions.leave(animal.head()),
            // It's counted when it's played.
            (None, Some(saved)) => saved.heads.push(animal.head().saved()),
            // A new world gets all of its animals only then.
            (None, None) => {}
        }
    }

    /// Some grown ones become real around here once there's room.
    #[cfg(test)]
    pub(crate) fn let_come(&mut self, kind: Kind, at: Flat, count: usize) {
        let body = Body::usual(kind, &mut crate::noise::Random(1));
        self.waiting.extend(std::iter::repeat_n(Head::real(kind, at, None, body), count));
    }

    /// Whether a save has numbers that aren't set up yet.
    pub(crate) fn are_yet_to_come(&self) -> bool {
        self.regions.is_none() && self.saved.is_some()
    }

    /// Where those of a kind are that are real, but have no room yet.
    pub(crate) fn waiting_for_room(&self, kind: Kind) -> impl Iterator<Item = Flat> {
        self.waiting.iter().filter(move |head| head.kind == kind).flat_map(|head| head.each()).map(|head| head.at)
    }

    /// How much is left where one is of what its kind eats that isn't really there, 0 to 1.
    pub(crate) fn left(&self, at: Flat, kind: Kind) -> f32 {
        let Some(regions) = &self.regions else { return 1.0 };
        // What lives in caves finds nothing outside of them.
        let nowhere = if kind.lives_in_caves() { 0.0 } else { 1.0 };
        kind.unseen().and_then(|food| regions.left_at(at, food)).unwrap_or(nowhere)
    }

    /// A real animal eats up to so many kcal of what its kind eats that isn't really there. Returns how much it got. What's
    /// gone is what it gets from that.
    pub(crate) fn take_food(&mut self, kind: Kind, at: Flat, kcal: f32) -> f32 {
        let (Some(regions), Some(food)) = (&mut self.regions, kind.unseen()) else { return kcal };
        let uses = kind.species().efficiency;
        regions.eaten_at(at, food, kcal * uses) / uses
    }

    /// Whether these places are in the same cave, once that's known.
    pub(crate) fn is_same_cave(&self, a: Flat, b: Flat) -> Option<bool> {
        self.regions.as_ref().map(|regions| regions.is_same_place(Kind::Beetle, a, b))
    }

    /// Look at what grows on loaded land, and at the honey in the nests there: see `regions::reading`. `searched` is where
    /// nests were looked for.
    #[cfg(test)]
    pub(crate) fn read_land(&mut self, world: &World, hives: &[Hive], searched: &HashSet<ChunkPos>) {
        let all: Vec<_> = world.chunks.loaded().copied().collect();
        self.read_chunks(&all, world, hives, searched);
        self.regions.iter_mut().for_each(Regions::sum_up);
    }

    /// Begin to do that, and to look at how much was eaten in the chunks around players while they weren't loaded.
    pub(crate) fn begin_reading(&mut self, world: &World, players: &Crowd) {
        let near = |p: &Flat| chunk_of(*p).within(world.load_radius() + SOON);
        // Those who are together have the same around them.
        let around: HashSet<_> = players.0.iter().flat_map(near).collect();
        let around: Vec<_> = if self.regions.is_some() { around.into_iter().collect() } else { Vec::new() };
        let chunks: Vec<_> = world.chunks.loaded().copied().collect();
        let each = [around.len().div_ceil(SPREAD[0]), chunks.len().div_ceil(SPREAD[1])];
        self.reading = Some(Reading { chunks, around, shares: Some(HashMap::default()), each });
    }

    /// Go on with it for a tick, or until it's done, if `all`. Returns how much was eaten, once that's known.
    pub(crate) fn read_on(
        &mut self,
        world: &World,
        hives: &[Hive],
        searched: &HashSet<ChunkPos>,
        all: bool,
    ) -> Option<HashMap<ChunkPos, Eaten>> {
        let mut reading = self.reading.take()?;
        let some = |left: &mut Vec<ChunkPos>, most: usize| {
            let most = if all { usize::MAX } else { most };
            left.split_off(left.len().saturating_sub(most))
        };
        // What's around players comes first: some of them may be fast.
        let mut done = None;
        if let Some(mut shares) = reading.shares.take() {
            shares.extend(self.shares(&some(&mut reading.around, reading.each[0])));
            if !reading.around.is_empty() {
                reading.shares = Some(shares);
                self.reading = Some(reading);
                return None;
            }
            done = Some(shares);
            if !all {
                self.reading = Some(reading);
                return done;
            }
        }
        let chunks = some(&mut reading.chunks, reading.each[1]);
        self.read_chunks(&chunks, world, hives, searched);
        if reading.chunks.is_empty() {
            self.regions.iter_mut().for_each(Regions::sum_up);
        } else {
            self.reading = Some(reading);
        }
        done
    }

    fn read_chunks(&mut self, all: &[ChunkPos], world: &World, hives: &[Hive], searched: &HashSet<ChunkPos>) {
        let Some(regions) = &mut self.regions else { return };
        let honey = honey_by_chunk(hives);
        // What was eaten before it was loaded is only gone once it has caught up.
        for &pos in all.iter().filter(|pos| world.is_snowed(**pos) && searched.contains(*pos)) {
            let Some(chunk) = world.chunk(pos) else { continue };
            let (has, holds) = honey.get(&pos).copied().unwrap_or_default();
            let borne = || with_honey(world.borne_in(pos, chunk), holds);
            regions.read_chunk(pos, with_honey(world.standing_in(pos, chunk), has), borne);
        }
    }

    /// How much was eaten in these chunks while they weren't loaded, if anything was.
    pub(crate) fn shares(&self, chunks: &[ChunkPos]) -> HashMap<ChunkPos, Eaten> {
        let Some(regions) = &self.regions else { return HashMap::default() };
        // In those that were read, all that was eaten is gone already.
        let near = chunks.iter().copied().filter(|pos| !regions.is_read(*pos));
        let time = self.time.unwrap_or(0.0);
        let eaten = |pos, food| 1.0 - regions.left_as_it_loads(pos, food, time);
        let of_chunk = |pos| Eaten {
            plants: Plant::ALL.map(|plant| eaten(pos, grows_as(Some(plant)))),
            bark: eaten(pos, grows_as(None)),
            trees: eaten(pos, Food::Trees),
        };
        near.map(|pos| (pos, of_chunk(pos))).collect()
    }

    /// How much animals left of the honey in the nests of a chunk where none were found yet, 0 to 1.
    pub(crate) fn honey_left(&self, pos: ChunkPos) -> f32 {
        let time = self.time.unwrap_or(0.0);
        self.regions.as_ref().map_or(1.0, |regions| regions.left_as_it_loads(pos, Food::Honey, time))
    }

    /// Set them up: those of the save, or of a new world. That takes long the first time. It's `None` if it was cancelled.
    fn set_up(&mut self, chunks: &ChunkManager, progress: &Progress) -> Option<()> {
        let opened = self.saved.as_ref().filter(|saved| saved.mapped).and_then(|saved| {
            Regions::opened(&self.land, &self.file, progress, saved, &self.all_squares(chunks.shelf()))
        });
        let regions = opened.or_else(|| {
            Regions::on(&self.land, &self.file, progress, |ways, holes| {
                let seen = Seen::of(chunks);
                seen.change(ways);
                seen.change_holes(self.land.seed(), holes);
            })
        })?;
        if self.saved.as_ref().is_none_or(|saved| !saved.mapped) {
            // All chunks that there are were looked at now.
            self.looks = Looks::default();
        }
        progress.reach(SET_UP)?;
        self.set(regions, chunks);
        Some(())
    }

    /// Let time pass on land that isn't loaded, and herds go on after that, in a tick each, unless it `waits`. Returns whether
    /// those on loaded land are to fare the same now.
    fn go_on(&mut self, weather: Weather, near: &[Animal], animals: &Animals, waits: bool) -> bool {
        if self.left.is_none() {
            if !self.pass(weather, waits) {
                return false;
            }
            self.left = Some(Left::Herds);
            if !waits {
                return false;
            }
        }
        if self.left == Some(Left::Herds) {
            self.pass_herds(near, animals);
            self.left = Some(Left::Fare);
            if !waits {
                return false;
            }
        }
        self.left = None;
        true
    }

    fn pass_herds(&mut self, near: &[Animal], animals: &Animals) {
        self.count_real(near, animals);
        self.regions.iter_mut().for_each(Regions::pass_herds);
    }

    /// Have the regions know how many are real, there and of each herd.
    fn count_real(&mut self, near: &[Animal], animals: &Animals) {
        let Some(regions) = &mut self.regions else { return };
        let mut here = HashMap::default();
        let flying = animals.flocks.iter().flat_map(|flock| &flock.geese);
        let real = near.iter().chain(flying).filter(|a| is_wild(a)).map(|a| a.herd);
        let real = real.chain(self.waiting.iter().flat_map(|h| h.each()).map(|h| h.herd));
        real.flatten().for_each(|tag| *here.entry(tag).or_default() += 1);
        regions.count_here(&here);
        // Some left since they were last read, and herds would count those twice.
        regions.read_animals(who_is_real(near, &self.waiting));
    }

    /// Look at all the chunks that changed right now, wherever they are, for tools. The game still does so later, as it knows
    /// more about loaded land.
    fn look_at_all(&mut self, chunks: &ChunkManager) {
        let Some(regions) = &mut self.regions else { return };
        for pos in self.looks.left() {
            if let Some(chunk) = chunks.blocks(&pos) {
                self.fares.forget(&regions.look_at(pos, Look::at(&chunk)));
            }
        }
    }

    /// Let time pass on land that isn't loaded. A step only passes once it's worked out, some ticks later, unless it `waits`.
    /// Returns whether one did.
    fn pass(&mut self, weather: Weather, waits: bool) -> bool {
        let time = weather.time;
        let Some(regions) = &mut self.regions else { return false };
        regions.note_season(time);
        let last = self.time.get_or_insert(time);
        *last = passed_until(*last, time);
        let step = DAY / crate::regions::STEPS as f64;
        if time < *last + step {
            return false;
        }
        let job = self.step.take().unwrap_or_else(|| {
            let next = regions.next_step(weather);
            // It starts threads of its own.
            crate::background::lead("animals", move || next.work_out())
        });
        if !waits && !job.is_finished() {
            self.step = Some(job);
            return false;
        }
        // Until now, it's saved as if that hadn't been begun.
        *last += step;
        regions.pass_numbers(&job.join().expect("it's only sums"));
        true
    }
}

/// Until when time has passed on land that isn't loaded, if it last had until `last`. That's now if the clock isn't within a
/// day after that, as when the date was changed.
fn passed_until(last: f64, now: f64) -> f64 {
    if (last..=last + DAY).contains(&now) { last } else { now }
}

impl ChunkListener for Populations {
    fn hear(&mut self, events: &[ChunkEvent]) {
        events.iter().filter_map(ChunkEvent::looks_new).for_each(|pos| self.looks.add(pos));
        if self.regions.is_none() {
            return;
        }
        self.changed.extend(events.iter().filter_map(|event| match event {
            ChunkEvent::Loaded(pos) => Some((*pos, None)),
            ChunkEvent::Evicted { pos, chunk, .. } => Some((*pos, Some(chunk.clone()))),
            ChunkEvent::Generated(_) | ChunkEvent::Noted { .. } | ChunkEvent::Changed(_) => None,
        }));
    }
}

fn read_squares(shelf: Option<&Arc<Shelf>>) -> Squares {
    shelf.map(|shelf| shelf.squares().expect("the world's file can be read")).unwrap_or_default()
}

fn chunk_of(at: Flat) -> ChunkPos {
    ChunkPos::of_block(at.x.floor() as i32, at.z.floor() as i32)
}

impl Head {
    fn saved(self) -> SavedHead {
        SavedHead { kind: self.kind.name().into(), pos: self.at.into(), herd: self.herd, grown: self.makes }
    }
}

impl Animal {
    fn head(&self) -> Head {
        Head::real(self.kind, self.pos.xz(), self.herd, self.body_now())
    }

    fn chunk(&self) -> ChunkPos {
        chunk_of(self.pos.xz())
    }
}

/// Whether one becomes a number once its land isn't loaded.
fn is_wild(animal: &Animal) -> bool {
    is_number(animal.kind) && !animal.life.is_kept() && !animal.is_dead()
}

/// Take the wild eggs from land that isn't `here` out of their nests, which are gone then. Returns what they are as numbers:
/// see `Kind::egg_makes`.
fn clear_nests(all: &[Animal], ecology: &mut Ecology, is_here: impl Fn(ChunkPos) -> bool) -> Vec<Head> {
    let mut heads = Vec::new();
    let left = ecology.nests.extract_if(.., |nest| {
        if !nest.is_wild() || is_here(chunk_of(nest.pos)) {
            return false;
        }
        let (birds, bad) = (nest.birds(), nest.eggs.iter().filter(|egg| !egg.tame && !egg.is_alive()).count());
        ecology.tally.note_some(nest.kind, Why::Counted, birds);
        ecology.tally.note_some(nest.kind, Why::Spoiled, bad);
        if birds > 0 {
            let mother = all.iter().find(|a| nest.mother > 0 && a.life.id == nest.mother);
            let makes = birds as f32 * nest.kind.egg_makes();
            heads.push(Head::number(nest.kind, nest.pos, mother.and_then(|m| m.herd), makes));
        }
        nest.eggs.retain(|egg| egg.tame);
        nest.eggs.is_empty()
    });
    ecology.old_nests.extend(left.filter_map(|nest| nest.place));
    heads
}

/// Every second one of each kind that `goes`.
fn is_second(goes: impl Fn(Kind) -> bool) -> impl FnMut(Kind) -> bool {
    let mut seen: HashMap<Kind, usize> = HashMap::default();
    move |kind| {
        let seen = seen.entry(kind).or_default();
        *seen += 1;
        seen.is_multiple_of(2) && goes(kind)
    }
}

/// All that are real, and how much of a number each is, with those that wait for room. Eggs are nothing yet.
fn who_is_real(near: &[Animal], waiting: &[Head]) -> impl Iterator<Item = (Kind, Flat, f32)> {
    let all = near.iter().filter(|a| is_wild(a)).map(Animal::head).chain(waiting.iter().copied());
    all.map(|h| (h.kind, h.at, h.makes))
}

impl Sim {
    /// Have the wild animals of the whole world be there. In a new world, it takes long to find out where they can live, so
    /// `progress` tells how far that is. It's `None` if it was cancelled. Nobody plays in a world before that.
    pub fn set_up_animals(&mut self, progress: &Progress) -> Option<()> {
        let has_banks = self.populations.saved.as_ref().is_none_or(SavedNumbers::has_banks);
        self.around.populations.set_up(&self.around.world.chunks, progress)?;
        if !has_banks && let Some(regions) = &mut self.around.populations.regions {
            let real = self.entities.living().filter(|a| a.kind.has_lodge() && is_wild(a));
            regions.fill_banks(real.map(|a| a.pos.xz()));
        }
        self.settle_dragons();
        progress.reach(1.0)
    }

    /// As many of a kind come to the land that isn't loaded as are missing there of those in a new world: see
    /// `Regions::fill_up`. For tools: that's set up first, which takes long. Returns how many there were on it, and how many
    /// there are, or `None` for those that aren't numbers.
    pub fn fill_up(&mut self, kind: Kind) -> Option<[f64; 2]> {
        let k = number(kind)?;
        self.tell_of_chunks();
        if self.populations.regions.is_none() {
            self.set_up_animals(&Progress::default()).expect("nobody cancels it");
        }
        // A step that's underway is for the regions as they were when it was begun.
        if self.populations.step.is_some() || self.populations.left.is_some() {
            self.pass_time(true);
            // It's still there if the clock was moved far ahead since.
            self.populations.step = None;
        }
        // Before that too, or herds that are all real would be taken for gone.
        self.around.populations.count_real(&self.entities.animals, &self.around.animals);
        self.around.populations.look_at_all(&self.around.world.chunks);
        self.around.populations.count_real(&self.entities.animals, &self.around.animals);
        let regions = self.around.populations.regions.as_mut().expect("they're set up");
        let before = regions.count(k);
        let last = self.around.populations.time.unwrap_or(self.around.time);
        regions.fill_up(k, passed_until(last, self.around.time));
        Some([before, regions.count(k)])
    }

    /// Half of all wild animals of some kinds are gone, in a world from when the land fed twice as many of `those`. Otherwise
    /// they'd eat it bare first, and starve.
    pub(crate) fn halve_animals(&mut self, those: impl Fn(Kind) -> bool) {
        if let Some(saved) = &mut self.populations.saved {
            let halved = |name: &str| KINDS.iter().position(|k| k.saved_as == name).is_some_and(|k| those(REAL[k]));
            let halved_kinds: Vec<_> = saved.kinds.iter().map(|name| halved(name)).collect();
            for region in &mut saved.regions {
                let counts = region.animals.iter_mut().zip(&halved_kinds).filter(|(_, halved)| **halved);
                counts.for_each(|(count, _)| *count /= 2.0);
            }
            saved.herds.iter_mut().filter(|herd| halved(&herd.kind)).for_each(|herd| herd.size /= 2.0);
            let mut goes = is_second(&those);
            saved.heads.retain(|head| Kind::named(&head.kind).is_none_or(|kind| !goes(kind)));
            (saved.halved, saved.halved_small) = (true, true);
        }
        let mut goes = is_second(&those);
        self.entities.animals.retain(|a| a.is_dead() || a.life.is_kept() || !goes(a.kind));
    }

    /// Put a few animals around the player right now, for a view of a world that nobody plays. The rest of it has none.
    pub(crate) fn put_some_in_view(&mut self) {
        self.prepare_here();
        let middle = self.entities.me.player.pos.xz();
        for kind in IN_VIEW.iter().flat_map(|&(kind, count)| std::iter::repeat_n(kind, count)) {
            let place = (0..SPOTS).find_map(|_| {
                let random = &mut self.around.animals.random;
                let way = Vec2::from_angle(random.between(0.0, std::f32::consts::TAU));
                let at = middle + way * random.between(VIEW.0, VIEW.1);
                let new = newcomer(kind, &Body::pick(kind, &Place::usual(self.around.time), random), at);
                self.give_place(&new, at)
            });
            self.entities.animals.extend(place);
        }
    }

    /// The numbers, to save. Those that wait for room, or are flying off, are among them once they're loaded. There are none
    /// in a new world that wasn't played yet.
    pub(crate) fn saved_numbers(&self) -> Option<SavedNumbers> {
        let Populations { regions, waiting, saved, time, looks, .. } = &self.populations;
        let mut numbers = match regions {
            Some(regions) => SavedNumbers { time: *time, ..regions.saved() },
            None => saved.clone()?,
        };
        let leaving = self.animals.flocks.iter().filter(|flock| flock.lives_here).flat_map(|flock| &flock.geese);
        // Tools save without any ticks, so what they changed may not have been told yet.
        let untold = self.world.chunks.untold().filter(|pos| !looks.all.contains(pos));
        numbers.looks = looks
            .left()
            .chain(untold)
            .map(|pos| (pos.z.rem_euclid(CHUNKS) * CHUNKS + pos.x.rem_euclid(CHUNKS)) as u32)
            .collect();
        // As if their land were unloaded.
        for (region, blocks) in self.piles() {
            *numbers.regions[region].bank.get_or_insert_default() += blocks as f32;
        }
        numbers.heads.extend(waiting.iter().copied().chain(leaving.map(Animal::head)).map(Head::saved));
        Some(numbers)
    }

    /// What a step does to loaded land, by the same rules as to numbers: some go to where it's better, on it and off it.
    /// Once a step has `passed` elsewhere, some come from there. Real ones only starve by themselves, once they've no food
    /// left.
    fn fare(&mut self, passed: bool) {
        let (weather, time) = (self.weather(), self.time);
        let Populations { regions: Some(regions), waiting, .. } = &mut self.around.populations else { return };
        regions.read_animals(who_is_real(&self.entities.animals, waiting));
        let fares = regions.fares();
        let (dusk, sunny) = (passed && self.populations.time.is_some_and(is_dusk), beam(sun(time)) > 0.0);
        let Populations { regions: Some(regions), waiting, .. } = &mut self.around.populations else { return };
        let mut in_caves: Vec<_> =
            self.entities.animals.iter_mut().filter(|a| is_wild(a) && a.kind.lives_in_caves()).collect();
        for animal in &mut in_caves {
            // They're there, or it's too late for that.
            let is_in = || self.around.world.is_in_a_hole(animal.middle().floor().as_ivec3());
            let is_there = |to: &Flat| regions.is_in_cave(animal.pos.xz(), *to) && is_in();
            animal.bound = animal.bound.filter(|to| !sunny && !is_there(to));
        }
        if dusk {
            in_caves.retain(|a| a.bound.is_none() && !a.is_young());
            let all: Vec<_> = in_caves.iter().map(|a| (a.kind, a.pos.xz())).collect();
            in_caves.into_iter().zip(regions.leave_caves(&all)).for_each(|(animal, to)| animal.bound = to);
        }
        let with_chicks = self.entities.with_chicks();
        for animal in self.entities.animals.iter_mut().filter(|a| is_wild(a) && !a.kind.lives_in_caves()) {
            if animal.is_chick() || with_chicks.contains(&animal.life.id) {
                animal.bound = None;
                continue;
            }
            let at = animal.pos.xz();
            let stays = stays_in(animal.kind, self.around.time, weather.outdoors(at.with_y(WATER_LEVEL as f32)));
            animal.bound = match animal.bound {
                // It goes on once it's up. None come to loaded land meanwhile, so none set out either.
                bound if stays => bound,
                Some(to) => regions.goes_on(&fares, animal.kind, at, to),
                None => regions.sets_out(&fares, animal.kind, at),
            };
        }
        if passed {
            let warmth = |pos: ChunkPos| weather.outdoors(middle_of(pos).with_y(WATER_LEVEL as f32));
            let comes = |kind, pos| !stays_in(kind, time, warmth(pos));
            let arrived = regions.arrivals(&fares, dusk, |kind, pos| is_number(kind) && comes(kind, pos));
            let tally = &mut self.around.animals.ecology.tally;
            arrived.iter().for_each(|head| tally.note_some(head.kind, Why::Arrived, head.each().count()));
            let (geese, others): (Vec<_>, Vec<_>) = arrived.into_iter().partition(|h| h.kind == Kind::Goose);
            let geese: Vec<_> = geese.into_iter().flat_map(Head::each).collect();
            waiting.extend(others);
            self.populations.fares = fares;
            for herd in geese.chunk_by(|a, b| a.herd == b.herd) {
                herd.chunks(FLOCK).for_each(|flock| self.welcome_geese(flock));
            }
        } else {
            self.populations.fares = fares;
        }
    }

    /// Let time pass for numbers, and for real ones by the same rules.
    fn pass_time(&mut self, waits: bool) {
        let passed = self.around.populations.go_on(self.weather(), &self.entities.animals, &self.around.animals, waits);
        let Populations { left, passed: last, time, .. } = &mut self.populations;
        if passed || left.is_none() && last != time {
            *last = *time;
            self.fare(passed);
        }
        if passed {
            self.rob_nests();
        }
    }

    /// Do what's left of a step, if one is underway, so that nothing of it is missing from a save.
    pub(crate) fn finish_step(&mut self) {
        if self.populations.left.is_some() {
            self.pass_time(true);
        }
    }

    /// Let animals become real where land loaded, and numbers where it isn't loaded anymore.
    pub(crate) fn tick_numbers(&mut self) {
        self.pass_time(self.world.waits);
        self.around.populations.look(&mut self.around.world.chunks);
        if let Some(regions) = &mut self.around.populations.regions {
            for (pos, holes) in self.around.world.news_of_dark() {
                regions.set_holes(pos, &holes);
            }
        }
        for lodge in self.trade_places() {
            self.bank_log(lodge);
        }
    }

    /// Those on land that loaded are real from now on, and those that left it aren't. Returns the lodges that some of those had
    /// a log for.
    fn trade_places(&mut self) -> Vec<usize> {
        let mut logs = Vec::new();
        // To look at who leaves takes going over all of them. Where land came or went, that can't wait.
        if self.populations.changed.is_empty() && !self.ticks.is_multiple_of(DECIDES) {
            return logs;
        }
        let weather = self.weather();
        // Those that leave a cave are gone at once if no player would see them go.
        let leaves = |a: &&Animal| a.kind.lives_in_caves() && a.bound.is_some() && !self.would_see(a.middle());
        let slip_off: HashSet<_> = self.entities.animals.iter().filter(leaves).map(|a| a.id).collect();
        let tries_again = self.is_due(Job::TurnUp);
        let Populations { regions, changed, waiting, untried, loading, .. } = &mut self.around.populations;
        let changed = std::mem::take(changed);
        let Some(regions) = regions else { return logs };
        let (chunks, time) = (&self.around.world.chunks, self.around.time);
        let tally = &mut self.around.animals.ecology.tally;
        let tries = !changed.is_empty() || tries_again;
        let honey = if changed.is_empty() { HashMap::default() } else { honey_by_chunk(&self.around.hives) };
        for (pos, was) in changed {
            if was.is_none() && chunks.is_loaded(&pos) {
                let heads = regions.load(pos, |_| true);
                heads.iter().for_each(|head| tally.note_some(head.kind, Why::Loaded, head.each().count()));
                waiting.extend(heads);
            } else if let Some(was) = was {
                if regions.is_read(pos) {
                    let (world, has) = (&self.around.world, honey.get(&pos).map_or(0.0, |honey| honey.0));
                    regions
                        .read_chunk(pos, with_honey(world.standing_in(pos, &was), has), || world.borne_in(pos, &was));
                }
                regions.unload(pos, []);
            }
        }
        if *loading && self.around.world.is_settled() {
            *loading = false;
            regions.unload_but(|pos| chunks.is_loaded(&pos));
        }
        // Some may be back before the land is that they were on.
        let is_here = |pos: ChunkPos| chunks.is_loaded(&pos) || *loading && regions.is_real(pos);
        let herds = &self.around.animals.herds;
        let takes_off = |a: &Animal| {
            let herd = a.herd.and_then(|tag| herds.get(&tag));
            herd.is_some_and(|herd| herd.takes_off(a, |at| chunks.is_loaded(&chunk_of(at))))
        };
        // They can't walk where nothing is loaded.
        let goes_on = |a: &Animal| {
            let way = a.bound.map(|to| (to - a.pos.xz()).clamp_length_max(EDGE));
            way.is_some_and(|way| !chunks.is_loaded(&chunk_of(a.pos.xz() + way)))
        };
        // Nobody sees it when those that doze do that, so they're there at once, if they're up. Others still come meanwhile.
        let is_up = |a: &Animal| !stays_in(a.kind, time, weather.outdoors(a.pos.with_y(WATER_LEVEL as f32)));
        let is_off = |a: &Animal| a.dozes && a.bound.is_some_and(|to| !chunks.is_loaded(&chunk_of(to))) && is_up(a);
        let leaves = |a: &Animal| takes_off(a) || goes_on(a) || is_off(a) || slip_off.contains(&a.id);
        let is_gone = |a: &mut Animal| is_wild(a) && (!is_here(a.chunk()) || leaves(a));
        let eggs_left = clear_nests(&self.entities.animals, &mut self.around.animals.ecology, is_here);
        let tally = &mut self.around.animals.ecology.tally;
        let gone = self.entities.animals.extract_if(is_gone);
        let why = |a: &Animal| if is_here(a.chunk()) { Why::Left } else { Why::Unloaded };
        let gone: Vec<_> = gone.inspect(|a| tally.note(a.kind, why(a))).collect();
        eggs_left.into_iter().for_each(|head| regions.leave(head));
        for animal in gone {
            let at = animal.bound.unwrap_or(animal.pos.xz());
            if animal.kind.lives_in_caves() && chunks.is_loaded(&chunk_of(at)) {
                // It's in another cave right away.
                tally.note(animal.kind, Why::Arrived);
                waiting.push(Head { at, ..animal.head() });
            } else {
                regions.leave(Head { at, ..animal.head() });
            }
            // Nobody sees its log get to its pile.
            logs.extend(self.around.animals.ecology.lodges.home(animal.pos.xz()).filter(|_| animal.brings_log()));
        }
        if !tries && *untried == 0 {
            return logs;
        }
        // A cave may have been filled in before they got there.
        let is_shut = |h: &Head| {
            h.kind.lives_in_caves()
                && self.around.world.known_holes(chunk_of(h.at)).is_some_and(|holes| holes.is_empty())
        };
        for head in waiting.extract_if(.., |h| !chunks.is_loaded(&chunk_of(h.at)) || is_shut(h)) {
            tally.note_some(head.kind, Why::Unloaded, head.each().count());
            regions.leave(head);
        }
        let waiting = std::mem::take(waiting);
        let tried = if tries { waiting.len() } else { (*untried).min(waiting.len()) };
        let (mut later, mut roomless, mut has_walker) = (Vec::new(), Vec::new(), false);
        for (i, head) in waiting.into_iter().enumerate() {
            let walks = !head.kind.swims() && !head.kind.flies() && !head.kind.lives_in_caves();
            if i >= tried {
                roomless.push(head);
            } else if walks && std::mem::replace(&mut has_walker, true) {
                later.push(head);
            } else if let Some((family, left)) = self.turn_up(&head) {
                self.entities.animals.extend(family);
                roomless.extend(left);
            } else {
                roomless.push(head);
            }
        }
        // Those that found no room are tried last the next time, so that all get their turn.
        self.populations.untried = later.len();
        self.populations.waiting.extend(later.into_iter().chain(roomless));
        logs
    }

    /// One that just became real, somewhere in its chunk, if there's room and no player would see it appear.
    /// Its young turns up after it. A chick only does if there's a place for its nest, and stays a number otherwise, which is
    /// returned too.
    fn turn_up(&mut self, head: &Head) -> Option<(Vec<Animal>, Option<Head>)> {
        let has_chick = head.young.is_some_and(|young| head.kind.is_chick(&young.life));
        if has_chick && !self.knows_nest_sites(head.kind, head.at) {
            return None;
        }
        let (mut animal, at) = self.place_for(head)?;
        if animal.is_young() && animal.life.mother == 0 {
            let (all, Animals { ecology, .. }) = (&mut self.entities.animals, &mut self.around.animals);
            animal.life.mother = ecology.takes_to(all.iter_mut(), animal.kind, animal.pos.xz());
        }
        // Nests are looked for where all of the land around is known to be there.
        let near = if has_chick { head.at } else { at };
        let young = head.young.and_then(|young| self.place_beside(&mut animal, near, young));
        let left = head.young.filter(|_| young.is_none());
        let left = left.map(|young| Head::number(head.kind, at, head.herd, young.makes(head.kind)));
        Some((std::iter::once(animal).chain(young).collect(), left))
    }

    /// The young of one that just turned up around a place. Chicks are in their nest, if there's a place for one. Birds may be
    /// up in a tree, where those that just left it can't get.
    fn place_beside(&mut self, mother: &mut Animal, at: Flat, mut body: Body) -> Option<Animal> {
        body.life.mother = self.animals.ecology.name(&mut mother.life);
        let mut new = newcomer(mother.kind, &body, at);
        if new.is_chick() {
            let nest = self.nest_for_chick(new.kind, body.life.mother, at)?;
            new.settle_in(nest);
            new.herd = mother.herd;
            return Some(new);
        }
        // Those that sleep in burrows have one each.
        let is_apart = mother.kind.nests().is_some() || mother.home.is_some() && !new.shares_den();
        let found = if is_apart { self.give_place(&new, at) } else { None };
        let mut young = found.unwrap_or_else(|| {
            let mut young = Animal::beside(mother, new.life);
            young.asleep = mother.asleep;
            young
        });
        (young.food, young.health, young.life, young.hibernating) = (new.food, new.health, new.life, new.hibernating);
        young.herd = mother.herd;
        Some(young)
    }

    /// A place for it, and about where that is on the ground.
    fn place_for(&mut self, head: &Head) -> Option<(Animal, Flat)> {
        // Only what stays a number has no body.
        let body = head.body?;
        let corner = ChunkPos::of_block(head.at.x.floor() as i32, head.at.z.floor() as i32);
        let corner = Vec2::new((corner.x * SIZE) as f32, (corner.z * SIZE) as f32);
        let players = self.entities.me.whereabouts();
        if head.kind.lives_in_caves() {
            return self.place_in_cave_for(head, &body).map(|animal| (animal, head.at));
        }
        for i in 0..SPOTS {
            let random = &mut self.animals.random;
            let other = corner + Vec2::new(random.next(), random.next()) * SIZE as f32;
            let at = if i == 0 { head.at } else { other.into() };
            if players.distance(at) < TURNS_UP {
                continue;
            }
            let regions = self.populations.regions.as_ref();
            if regions.is_some_and(|r| !r.is_same_place(head.kind, head.at, at)) {
                continue;
            }
            if let Some(mut animal) = self.give_place(&newcomer(head.kind, &body, at), at) {
                animal.herd = head.herd;
                let (all, Animals { ecology, .. }) = (&mut self.entities.animals, &mut self.around.animals);
                if !animal.is_young() {
                    ecology.give_nest(&mut animal, all);
                }
                return Some((animal, at));
            }
        }
        None
    }

    /// The same on a dark floor of its cave, in the same chunk. Those that graze come where fungi grow: on others, some would
    /// be behind ledges that they don't get over, with nothing to eat.
    fn place_in_cave_for(&mut self, head: &Head, body: &Body) -> Option<Animal> {
        let pos = chunk_of(head.at);
        let regions = self.populations.regions.as_ref();
        // It waits until someone looked: all of those in a cave would take long to do that for in one tick.
        let holes = self.world.known_holes(pos)?.clone();
        let is_its = |nth: usize| regions.is_none_or(|r| r.is_in_cave_at(pos, nth, head.at));
        let its = holes.iter().enumerate().filter(|(nth, _)| is_its(*nth)).map(|(_, hole)| hole);
        let cell = |f: &[i16; 3]| IVec3::new(pos.x * SIZE, 0, pos.z * SIZE) + IVec3::from(f.map(i32::from));
        let mut floors: Vec<_> = its.flat_map(|hole| &hole.floors).map(cell).collect();
        let grown = |p: &IVec3| bears_fungus(self.world.seed(), *p);
        if head.kind.finds(Food::Fungi) && floors.iter().any(grown) {
            floors.retain(grown);
        }
        for _ in 0..SPOTS {
            let random = &mut self.animals.random;
            let floor = *floors.get((random.next() * floors.len() as f32) as usize)?;
            let new = newcomer(head.kind, body, Point::from(floor.as_vec3()).xz());
            if let Some(mut animal) = self.cave_comes(&new, floor) {
                (animal.food, animal.health, animal.life) = (new.food, new.health, new.life);
                return Some(animal);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ecology::Newborn;
    use crate::nests::{Egg, Nest};
    use crate::regions::GOOD_LAND;
    use crate::young::Life;
    use crate::{Block, Input};
    use glam::{IVec3, Vec3Swizzles};

    /// How many of a kind there are, as numbers in the whole world, and real.
    fn count(sim: &Sim, kind: Kind) -> (f64, usize) {
        let numbers = sim.populations.regions().unwrap().count(number(kind).unwrap());
        let waiting =
            sim.populations.waiting.iter().filter(|h| h.kind == kind).map(|h| f64::from(h.makes)).sum::<f64>();
        (numbers + waiting, sim.entities.living().filter(|a| a.kind == kind).count())
    }

    /// How much of a number all of a kind are in the whole world, by the calories in them and in their eggs.
    fn all_make(sim: &Sim, kind: Kind) -> f64 {
        let real = sim.entities.living().filter(|a| a.kind == kind).map(|a| f64::from(a.makes())).sum::<f64>();
        let eggs = sim.animals.ecology.nests.iter().filter(|n| n.kind == kind).map(Nest::birds).sum::<usize>();
        count(sim, kind).0 + real + eggs as f64 * f64::from(kind.egg_makes())
    }

    /// Let the land around a place load, and what's far from it unload.
    fn go(sim: &mut Sim, x: f32) {
        sim.entities.me.player.pos.x = x.into();
        for _ in 0..3 {
            sim.stream();
            while !sim.world.is_settled() {
                sim.stream();
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }
        // Land is only read once nests were looked for.
        while sim.find_hives() {}
        sim.tick_numbers();
        // Until all had their turn to turn up. In this tick, some do, but no new turn starts.
        let ticks = std::mem::take(&mut sim.ticks);
        while sim.populations.untried > 0 {
            sim.tick_numbers();
        }
        sim.ticks = ticks;
    }

    #[test]
    fn only_one_that_walks_turns_up_in_a_tick_and_the_rest_soon_after() {
        let mut sim = crate::made::sim(1, 1);
        sim.around.populations.set(GOOD_LAND.clone(), &sim.around.world.chunks);
        let x = sim.entities.me.player.pos.x.raw();
        go(&mut sim, x);
        sim.entities.animals.clear();
        sim.populations.waiting.clear();
        sim.entities.me.player.pos.x += 1000.0;
        let at = Point::from(glam::Vec3::new(x, 0.0, sim.entities.me.player.pos.z.raw())).xz();
        sim.populations.let_come(Kind::Hare, at, 3);
        sim.populations.let_come(Kind::Jay, at, 2);
        sim.ticks = 24;
        let there: Vec<_> = (0..3)
            .map(|_| {
                sim.tick_numbers();
                sim.ticks += DECIDES;
                [Kind::Hare, Kind::Jay].map(|kind| sim.entities.living().filter(|a| a.kind == kind).count())
            })
            .collect();
        assert_eq!(there, [[1, 2], [2, 2], [3, 2]]);
    }

    #[test]
    fn young_turn_up_beside_their_mother_and_chicks_on_the_ground() {
        let mut sim = crate::made::sim(1, 1);
        sim.entities.animals.clear();
        let at = sim.entities.me.player.pos.xz();
        sim.entities.me.player.pos.x += 1000.0;
        let young = Body { life: crate::young::Life::aged(0.1), food: 0.5, hibernating: false };
        // A jay may fly off to a tree near there.
        for kind in [Kind::Deer, Kind::Wolf, Kind::Jay] {
            let head = Head {
                young: Some(young),
                ..Head::real(kind, at, None, Body::usual(kind, &mut crate::noise::Random(1)))
            };
            let (family, _) = sim.turn_up(&head).expect("there's room");
            let [mother, young] = &family[..] else { panic!("{kind:?}") };
            assert!(young.life.mother > 0 && young.life.mother == mother.life.id, "{kind:?}");
            let far = young.pos.xz().distance(mother.pos.xz());
            assert!(young.is_young() && young.food == 0.5 && far < 32.0, "{kind:?} {} {far}", young.food);
        }
        // Grown owls are up in old trees.
        let mut high = |body| sim.give_place(&newcomer(Kind::Owl, &body, at), at).unwrap().pos.y;
        let (up, down) = (high(Body::usual(Kind::Owl, &mut crate::noise::Random(1))), high(young));
        assert!(up > down + 2.0, "{up} {down}");
    }

    #[test]
    fn chicks_turn_up_in_a_nest_or_stay_a_number_where_there_is_no_place_for_one() {
        let mut sim = crate::made::sim(1, 2);
        sim.entities.animals.clear();
        let ground = sim.entities.me.player.pos.floor().as_ivec3();
        let at = sim.entities.me.player.pos.xz();
        sim.entities.me.player.pos.x += 1000.0;
        let kind = Kind::Grouse;
        let young = Body { life: Life { age: 0.5, ..Life::default() }, food: 0.8, hibernating: false };
        let usual = Body::usual(kind, &mut crate::noise::Random(1));
        let head = Head { young: Some(young), ..Head::real(kind, at, None, usual) };
        sim.world.caught_up.clear();
        assert!(sim.turn_up(&head).is_none(), "its snow isn't there yet");
        sim.around.world.caught_up.extend(sim.around.world.chunks.loaded().copied());
        let (family, left) = sim.turn_up(&head).unwrap();
        let makes = left.map(|left| (left.body, left.makes));
        assert_eq!((family.len(), makes), (1, Some((None, young.makes(kind)))), "nothing is there to hide beside");

        sim.world.set(ground + IVec3::X * 4, Block::Shrub);
        let (family, left) = sim.turn_up(&head).unwrap();
        let [mother, chick] = &family[..] else { panic!("{}", family.len()) };
        let nests = &sim.animals.ecology.nests;
        assert!(left.is_none() && nests.len() == 1 && nests[0].mother == mother.life.id && nests[0].eggs.is_empty());
        assert_eq!((chick.life.mother, chick.food, chick.nest), (mother.life.id, 0.8, nests[0].place));
        let p = chick.nest.unwrap();
        assert!(chick.pos.floor().as_ivec3() == p && sim.world.at(p) == Some(Block::Nest));

        // It's hers, but in sight.
        let id = mother.life.id;
        sim.entities.me.player.pos = Point::from(p.as_vec3() + 3.0);
        assert_eq!(sim.nest_for_chick(kind, id, at), None);
        assert_eq!((sim.animals.ecology.nests.len(), sim.animals.ecology.nests[0].place), (1, Some(p)));
    }

    #[test]
    fn birds_with_chicks_do_not_leave_for_other_regions() {
        let mut sim = crate::made::sim(1, 1);
        sim.around.populations.set(GOOD_LAND.clone(), &sim.around.world.chunks);
        // Those that are asleep would go on in the morning.
        sim.time = 20.95 * DAY;
        let away = sim.entities.me.player.pos.xz() + glam::Vec2::X * 300.0;
        let mut birds = [(); 3].map(|_| Animal::at(Kind::Robin, sim.entities.me.player.pos));
        birds.iter_mut().zip([1, 2, 0]).for_each(|(bird, id)| (bird.life.id, bird.bound) = (id, Some(away)));
        birds[2].life = Life::born(1, false, None);
        sim.entities.animals = birds.into();
        sim.fare(false);
        assert_eq!([0, 1, 2].map(|i| sim.entities.animals[i].bound.is_some()), [false, true, false]);
    }

    #[test]
    fn looking_at_the_land_takes_as_long_however_much_there_is() {
        for around in [1, 6] {
            let mut sim = crate::made::sim(1, around);
            sim.around.populations.set(GOOD_LAND.clone(), &sim.around.world.chunks);
            let crowd = sim.entities.me.whereabouts();
            sim.around.populations.begin_reading(&sim.around.world, &crowd);
            let goes_on = |sim: &mut Sim| {
                let shares =
                    sim.around.populations.read_on(&sim.around.world, &sim.around.hives, &sim.around.searched, false);
                // Some of them, or nobody would eat far away.
                (shares.is_some_and(|shares| !shares.is_empty()), sim.populations.reading.is_none())
            };
            let all: Vec<_> = (0..=SPREAD.iter().sum()).map(|_| goes_on(&mut sim)).collect();
            let knows = all.iter().position(|(knows, _)| *knows);
            assert!(knows.is_some_and(|tick| tick < SPREAD[0]), "{around}: {knows:?}");
            assert_eq!(all.iter().filter(|(knows, _)| *knows).count(), 1);
            assert!(all.last().unwrap().1, "{around}");
        }
    }

    #[test]
    fn a_step_passes_over_a_few_ticks_as_it_would_in_one_also_if_its_saved_before_its_done() {
        let mut regions = GOOD_LAND.clone();
        for kind in [Kind::Hare, Kind::Deer].map(|kind| number(kind).unwrap()) {
            regions.all.iter_mut().take(300).for_each(|r| r.set_count(kind, 40.0));
        }
        regions.add_herds();
        // How it is after a step, if it's saved after so many ticks of that, or else all of it is done in one.
        let after = |ticks: Option<usize>| {
            let mut sim = crate::made::sim(1, 1);
            sim.time = 1.5 * DAY;
            sim.around.populations.set(regions.clone(), &sim.around.world.chunks);
            let x = sim.entities.me.player.pos.x.raw();
            go(&mut sim, x);
            // Some of a herd are real.
            let mut deer = Animal::at(Kind::Deer, sim.entities.me.player.pos);
            deer.herd = regions.herds.iter().find(|h| Some(h.kind) == number(Kind::Deer)).map(|h| h.tag);
            sim.entities.animals.extend([deer.clone(), deer]);
            // None turn up in this one, which would be by chance.
            sim.ticks = 1;
            sim.time += DAY / crate::regions::STEPS as f64;
            sim.world.waits = ticks.is_none();
            let begun = sim.populations.time;
            while sim.populations.time == begun {
                sim.tick_numbers();
            }
            assert_eq!(sim.populations.left, ticks.map(|_| Left::Herds));
            for left in [Some(Left::Fare), None].into_iter().take(ticks.unwrap_or(0)) {
                sim.tick_numbers();
                assert_eq!(sim.populations.left, left);
            }
            let saved = sim.snapshot(false).state.numbers;
            assert!(sim.populations.left.is_none(), "a save has all of it");
            // Which chunks it's yet to look at may differ.
            saved.map(|numbers| SavedNumbers { looks: Vec::new(), ..numbers })
        };
        let whole = after(None);
        assert!(whole.is_some() && after(Some(1)) == whole);
    }

    #[test]
    fn all_of_a_step_passes_while_everyone_sleeps() {
        let mut sim = crate::made::sim(1, 1);
        while !sim.is_night() {
            sim.time += DAY / 24.0;
        }
        sim.around.populations.set(GOOD_LAND.clone(), &sim.around.world.chunks);
        sim.tick_numbers();
        let bed = sim.entities.me.player.pos.floor().as_ivec3() + IVec3::Z * 2;
        sim.world.set(bed, Block::Bed);
        sim.world.set(bed - IVec3::Z, Block::BedHead);
        sim.go_to_sleep(bed);
        sim.time += DAY / crate::regions::STEPS as f64;
        sim.world.waits = false;
        let mut left = Vec::new();
        while left.last() != Some(&None) {
            sim.tick(&Input::default());
            assert!(sim.all_sleep());
            let now = sim.populations.left;
            if left.last().map_or(now.is_some(), |last| *last != now) {
                left.push(now);
            }
        }
        assert_eq!(left, [Some(Left::Herds), Some(Left::Fare), None]);
    }

    #[test]
    fn loading_a_world_doesnt_double_its_animals() {
        let mut regions = GOOD_LAND.clone();
        let mut sim = Sim::new(1, 2);
        sim.entities.me.player.pos.x = 8.0.into();
        let here = chunk_of(sim.entities.me.player.pos.xz());
        regions.at(here, false).unwrap().set_count(number(Kind::Hare).unwrap(), 400.0);
        let set = |sim: &mut Sim| {
            sim.around.populations.set(regions.clone(), &sim.around.world.chunks);
            go(sim, 8.0);
            count(sim, Kind::Hare)
        };
        let (numbers, real) = set(&mut sim);
        assert!(real > 0 && (all_make(&sim, Kind::Hare) - 400.0).abs() < 0.01, "{numbers} {real}");
        assert_eq!(set(&mut Sim::load(&sim.save(), 2).unwrap()), (numbers, real));
    }

    #[test]
    fn a_world_from_when_there_were_twice_as_many_animals_loses_half_of_them_once() {
        let mut sim = Sim::new(1, 2);
        sim.around.populations.set(GOOD_LAND.clone(), &sim.around.world.chunks);
        let at = sim.entities.me.player.pos;
        let tame = |mut animal: Animal| {
            animal.life.tame = true;
            animal
        };
        let of = |kind: Kind, count: usize| std::iter::repeat_with(move || Animal::at(kind, at)).take(count);
        sim.entities.animals = of(Kind::Hare, 7).chain(of(Kind::Deer, 4)).chain(of(Kind::Deer, 3).map(tame)).collect();
        sim.entities.animals.extend(of(Kind::IceDragon, 2));
        let mut save = sim.save();
        let numbers = save.state.numbers.as_mut().unwrap();
        numbers.regions[0].animals = vec![8.0];
        numbers.halved = false;
        let mut again = Sim::load(&save, 2).unwrap();
        for _ in 0..2 {
            let left = |kind: Kind| again.entities.animals.iter().filter(|a| a.kind == kind).count();
            assert_eq!([Kind::Hare, Kind::Deer, Kind::IceDragon].map(left), [4, 2 + 3, 2]);
            assert_eq!(again.populations.saved.as_ref().unwrap().regions[0].animals, [4.0]);
            again = Sim::load(&again.save(), 2).unwrap();
        }
    }

    #[test]
    fn a_world_from_when_there_were_twice_as_many_hares_loses_half_of_those_once_and_no_wolves() {
        let mut sim = Sim::new(1, 2);
        sim.around.populations.set(GOOD_LAND.clone(), &sim.around.world.chunks);
        let at = sim.entities.me.player.pos;
        let of = |kind: Kind, count: usize| std::iter::repeat_with(move || Animal::at(kind, at)).take(count);
        sim.entities.animals = of(Kind::Hare, 6).chain(of(Kind::Wolf, 4)).chain(of(Kind::Deer, 4)).collect();
        let mut save = sim.save();
        let numbers = save.state.numbers.as_mut().unwrap();
        numbers.regions[0].animals = vec![8.0; KINDS.len()];
        numbers.halved_small = false;
        let mut again = Sim::load(&save, 2).unwrap();
        for _ in 0..2 {
            let left = |kind: Kind| again.entities.animals.iter().filter(|a| a.kind == kind).count();
            assert_eq!([Kind::Hare, Kind::Wolf, Kind::Deer].map(left), [3, 4, 4]);
            let counts = &again.populations.saved.as_ref().unwrap().regions[0].animals;
            let expected = REAL.map(|kind| if NOW_HALF.contains(&kind) { 4.0 } else { 8.0 });
            assert_eq!(*counts, expected);
            again = Sim::load(&again.save(), 2).unwrap();
        }
    }

    #[test]
    fn a_dam_divides_the_fish_while_its_played_and_a_canal_adds_them_up_also_after_reopening() {
        let folder = std::env::temp_dir().join(format!("taiga-dam-{}", std::process::id()));
        let path = folder.join("world.taiga");
        let mut sim = crate::made::sim(1, 3);
        let mut regions = GOOD_LAND.clone();
        regions.all.iter_mut().for_each(|r| r.set_count(number(Kind::Perch).unwrap(), 0.0));
        sim.around.populations.set(regions, &sim.around.world.chunks);
        // A ditch through a few chunks around the player, but in one square.
        let (start, y) = (chunk_of(sim.entities.me.player.pos.xz()), crate::made::GROUND);
        let at = |x: i32| IVec3::new(start.x * SIZE + x, y, start.z * SIZE + 8);
        let x = sim.entities.me.player.pos.x.raw();
        go(&mut sim, x);
        let fill = |sim: &mut Sim, xs: std::ops::Range<i32>, block: Block| {
            let columns = xs.flat_map(|x| (0..3).map(move |up| at(x) - IVec3::Y * up));
            columns.for_each(|p| sim.world.set(p, block));
            // All chunks are looked at within some ticks, but nothing else happens here.
            (0..40).for_each(|_| (sim.tell_of_chunks(), sim.around.populations.look(&mut sim.around.world.chunks)).1);
        };
        let ends = [4, 60].map(|x| Flat::from(at(x).as_vec3().xz() + 0.5));
        let perch = |sim: &Sim| {
            let regions = sim.populations.regions().unwrap();
            let here = ends.map(|at| regions.count_at(Kind::Perch, at).unwrap());
            (regions.is_same_place(Kind::Perch, ends[0], ends[1]), here, count(sim, Kind::Perch).0)
        };
        fill(&mut sim, 0..64, Block::Water);
        sim.populations.regions_mut().unwrap().at(start, true).unwrap().set_count(number(Kind::Perch).unwrap(), 60.0);
        assert_eq!(perch(&sim), (true, [60.0; 2], 60.0));
        fill(&mut sim, 39..40, Block::Planks);
        let (joined, dammed, all) = perch(&sim);
        assert!(!joined && dammed.iter().all(|few| *few > 15.0) && (all - 60.0).abs() < 0.01, "{dammed:?} {all}");

        let mut saver = crate::worlds::Saver::new(path.clone(), None);
        saver.finish(&mut sim).unwrap();
        // The next save only has the squares that changed since.
        fill(&mut sim, 39..40, Block::Water);
        assert!((1..5).contains(&sim.populations.regions().unwrap().changed_squares().len()));
        fill(&mut sim, 39..40, Block::Planks);
        saver.finish(&mut sim).unwrap();
        assert!(sim.populations.saving.is_empty());
        drop(saver);
        let (mut again, saver) = crate::worlds::open(&path, 3).unwrap();
        let squares = again.populations.all_squares(again.world.chunks.shelf());
        let regions = Regions::on_good_land(again.populations.saved.as_ref().unwrap(), &squares).unwrap();
        again.around.populations.set(regions, &again.around.world.chunks);
        let (joined, now, all) = perch(&again);
        assert!(!joined && (all - 60.0).abs() < 0.01, "{all}");
        assert!(now.iter().zip(dammed).all(|(now, before)| (now - before).abs() < 0.01), "{now:?} {dammed:?}");
        go(&mut again, x);
        fill(&mut again, 39..40, Block::Water);
        let (joined, _, all) = perch(&again);
        assert!(joined && (all - 60.0).abs() < 0.01, "{all}");
        drop(saver);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_tool_brings_salmon_through_a_canal_that_was_just_dug() {
        let mut sim = crate::made::sim(1, 3);
        sim.around.populations.set(GOOD_LAND.clone(), &sim.around.world.chunks);
        let x = sim.entities.me.player.pos.x.raw();
        go(&mut sim, x);
        let (start, y) = (chunk_of(sim.entities.me.player.pos.xz()), crate::made::GROUND);
        let at = |x: i32| IVec3::new(start.x * SIZE + x, y, start.z * SIZE + 8);
        let dig = |sim: &mut Sim, xs: std::ops::Range<i32>| {
            let all = xs.flat_map(|x| (0..3).map(move |up| at(x) - IVec3::Y * up));
            all.for_each(|p| sim.world.set(p, Block::Water));
        };
        let there = |sim: &Sim| {
            let regions = sim.populations.regions().unwrap();
            [4, 60].map(|x| regions.count_at(Kind::Salmon, at(x).as_vec3().xz().into()).unwrap())
        };
        // Two ditches.
        dig(&mut sim, 0..30);
        dig(&mut sim, 40..64);
        assert_eq!(sim.fill_up(Kind::Salmon), Some([0.0; 2]));
        sim.populations.regions_mut().unwrap().at(start, true).unwrap().set_count(number(Kind::Salmon).unwrap(), 5.0);
        sim.fill_up(Kind::Salmon);
        assert_eq!(there(&sim), [5.0, 0.0]);
        dig(&mut sim, 30..40);
        sim.fill_up(Kind::Salmon);
        assert!(there(&sim)[1] >= 5.0, "{:?}", there(&sim));
    }

    #[test]
    fn time_has_passed_until_now_once_the_date_was_changed() {
        assert_eq!(passed_until(3.0 * DAY, 3.5 * DAY), 3.0 * DAY);
        assert_eq!(passed_until(3.0 * DAY, 12.0 * DAY), 12.0 * DAY);
        assert_eq!(passed_until(3.0 * DAY, 2.0 * DAY), 2.0 * DAY);
    }

    #[test]
    fn geese_that_a_tool_brings_are_where_they_would_be_on_the_new_date() {
        let mut sim = crate::made::sim(1, 3);
        sim.around.populations.set(GOOD_LAND.clone(), &sim.around.world.chunks);
        // As saved in spring, and the date was changed to one in winter.
        (sim.populations.time, sim.time) = (Some(0.0), 12.5 * DAY);
        sim.fill_up(Kind::Goose);
        let herds = &sim.populations.regions().unwrap().herds;
        assert!(herds.iter().any(|herd| herd.route.len() > 1), "some went south");
        assert!(herds.iter().all(|herd| Some(&(herd.at() as u32)) == herd.route.last()), "all are where they go");
    }

    #[test]
    fn a_tool_only_splits_regions_once_the_step_that_is_underway_is_done() {
        let mut sim = crate::made::sim(1, 3);
        sim.around.populations.set(GOOD_LAND.clone(), &sim.around.world.chunks);
        for ahead in [0.2, 3.0] {
            sim.world.waits = false;
            sim.tick_numbers();
            sim.time += 0.2 * DAY;
            sim.tick_numbers();
            assert!(sim.populations.step.is_some() || sim.populations.left.is_some());
            sim.time += ahead * DAY;
            sim.fill_up(Kind::Hare);
            assert!(sim.populations.step.is_none() && sim.populations.left.is_none());
        }
    }

    #[test]
    fn a_tool_that_changed_the_land_keeps_a_herd_that_is_all_real() {
        let mut sim = crate::made::sim(1, 3);
        sim.around.populations.set(GOOD_LAND.clone(), &sim.around.world.chunks);
        let pos = sim.entities.me.player.pos;
        go(&mut sim, pos.x.raw());
        // As right after a world is opened, nobody has counted them yet.
        let tag = sim.populations.regions_mut().unwrap().add_real_herd(Kind::Deer, chunk_of(pos.xz()), 0);
        sim.entities.animals = std::iter::repeat_with(|| Animal::at(Kind::Deer, pos)).take(20).collect();
        sim.entities.animals.iter_mut().for_each(|deer| deer.herd = Some(tag));
        // Nobody can walk through the chunk beside theirs any more, as its trees are gone and it's all water.
        let lake = ChunkPos::new(chunk_of(pos.xz()).x + 1, chunk_of(pos.xz()).z);
        for (x, z) in lake.columns() {
            (1..30).for_each(|up| sim.world.set(IVec3::new(x, crate::made::GROUND + up, z), Block::Air));
            (0..3).for_each(|down| sim.world.set(IVec3::new(x, crate::made::GROUND - down, z), Block::Water));
        }
        sim.fill_up(Kind::Deer);
        let regions = sim.populations.regions().unwrap();
        assert!(!regions.ways.can_walk(lake), "the land was split");
        assert!(regions.herd_spot(tag).is_some());
    }

    #[test]
    fn many_chunks_that_were_let_go_of_are_each_read_once() {
        let mut looks = Looks::default();
        (0..300).for_each(|x| looks.add(ChunkPos::new(x, 0)));
        // What was asked for is there a few ticks later, and only the last 20 of those stay in memory.
        let mut file: (Vec<(ChunkPos, u32)>, u32) = Default::default();
        let mut seen = Vec::new();
        for tick in 0..2000 {
            file.1 = tick;
            let known = |file: &(Vec<_>, u32), pos| {
                file.0.iter().rev().take(20).find(|(p, since)| *p == pos && since + 5 < file.1).map(|_| ())
            };
            let bring = |file: &mut (Vec<(ChunkPos, u32)>, u32), pos| {
                if !file.0.iter().rev().take(20).any(|(p, _)| *p == pos) {
                    file.0.push((pos, file.1));
                }
                // There's no such chunk.
                pos.x == 7
            };
            seen.extend(looks.take(4, &mut file, known, bring));
        }
        assert_eq!((seen.len(), file.0.len()), (299, 300));
        assert!(looks.left().next().is_none() && looks.all.is_empty());
    }

    #[test]
    fn what_changed_is_looked_at_after_reopening_if_there_was_no_time_before() {
        let mut sim = crate::made::sim(1, 3);
        let far = ChunkPos::containing(sim.entities.me.player.pos).x + 20;
        let far = ChunkPos::new(far, 3);
        sim.world.make_chunk(far);
        // It's in memory, but not loaded, and there are no regions yet, as in a tool that only edits.
        sim.tell_of_chunks();
        sim.populations.looks = Looks::default();
        let numbers = SavedNumbers { mapped: true, ..GOOD_LAND.saved() };
        sim.populations.restore(Some(numbers));
        let p = IVec3::new(far.x * SIZE + 4, crate::made::GROUND, far.z * SIZE + 4);
        sim.world.set(p, Block::Water);
        let saved = sim.saved_numbers().unwrap();
        assert_eq!(saved.looks.len(), 1);
        let mut again = Populations::new(sim.world.land.clone());
        again.restore(Some(saved));
        assert!(again.looks.left().eq([far]));
        // Nothing is made up of what's still to be told.
        sim.tell_of_chunks();
        assert_eq!(sim.saved_numbers().unwrap().looks.len(), 1);
    }

    #[test]
    fn going_away_and_back_keeps_the_calories_of_birds_and_their_eggs() {
        let regions = GOOD_LAND.clone();
        let mut sim = crate::made::sim(1, 3);
        sim.time = 20.5 * DAY;
        sim.around.populations.set(regions, &sim.around.world.chunks);
        let here = chunk_of(sim.entities.me.player.pos.xz());
        let jays = number(Kind::Jay).unwrap();
        sim.populations.regions_mut().unwrap().at(here, false).unwrap().set_count(jays, 3000.0);
        let all = |sim: &Sim| all_make(sim, Kind::Jay);
        let eggs = |sim: &Sim| sim.animals.ecology.nests.iter().map(Nest::birds).sum::<usize>();
        let x = sim.entities.me.player.pos.x.raw();
        go(&mut sim, x);
        assert!(eggs(&sim) == 0 && count(&sim, Kind::Jay).1 > 0, "none are laid yet");
        assert!((all(&sim) - 3000.0).abs() < 0.01, "{}", all(&sim));

        // One hatches, one is from a tame goose, and another died.
        let nest = |kind, eggs| Nest { eggs, ..Nest::new(kind, 0, sim.entities.me.player.pos.xz()) };
        let mut dead = Egg::warmed(0.0);
        dead.pass(false, DAY);
        let nests = [nest(Kind::Goose, vec![Egg::tame(None)]), nest(Kind::Jay, vec![dead])];
        sim.around.animals.ecology.nests.extend(nests);
        sim.around.animals.ecology.nests.push(nest(Kind::Jay, vec![Egg::default(); 3]));
        let hatching = sim.animals.ecology.nests.iter_mut().find(|n| n.birds() > 0).unwrap();
        hatching.eggs.pop();
        let new = Newborn {
            kind: Kind::Jay,
            pos: sim.entities.me.player.pos.xz(),
            life: Life { age: 0.0, ..Life::default() },
            bed: None,
        };
        sim.bear(&new);
        let there = 3000.0 + 3.0 * f64::from(Kind::Jay.egg_makes());
        assert!((all(&sim) - there).abs() < 0.01, "what was in the egg is in the chick: {}", all(&sim));
        go(&mut sim, x + 2000.0);
        assert_eq!((eggs(&sim), count(&sim, Kind::Jay).1), (0, 0));
        assert!((all(&sim) - there).abs() < 0.01, "{}", all(&sim));
        let left: Vec<_> = sim.animals.ecology.nests.iter().filter(|n| !n.eggs.is_empty()).map(|n| n.kind).collect();
        assert_eq!(left, [Kind::Goose], "it waits there");
        go(&mut sim, x);
        assert!(eggs(&sim) == 0 && (all(&sim) - there).abs() < 0.01, "{}", all(&sim));
    }

    #[test]
    fn land_that_loads_or_unloads_in_winter_neither_loses_sleepers_nor_adds_any() {
        let mut sim = crate::made::sim(1, 3);
        sim.time = 12.5 * DAY;
        sim.around.populations.set(GOOD_LAND.clone(), &sim.around.world.chunks);
        let (here, x) = (chunk_of(sim.entities.me.player.pos.xz()), sim.entities.me.player.pos.x.raw());
        let kinds = [Kind::Bear, Kind::Chipmunk];
        let regions = sim.populations.regions_mut().unwrap();
        kinds.iter().for_each(|k| regions.at(here, false).unwrap().set_count(number(*k).unwrap(), 400.0));
        for (to, are_real) in [(x, true), (x + 2000.0, false), (x, true)] {
            go(&mut sim, to);
            for kind in kinds {
                assert!((all_make(&sim, kind) - 400.0).abs() < 0.01, "{kind:?}: {}", all_make(&sim, kind));
                let sleep = sim.entities.living().filter(|a| a.kind == kind && a.hibernating).count();
                assert_eq!(sleep > 0, are_real, "{kind:?}");
            }
        }
    }

    #[test]
    fn dragons_find_no_bears_as_soon_as_its_winter() {
        let mut sim = Sim::new(1, 2);
        let mut regions = GOOD_LAND.clone();
        let far = ChunkPos::new(400, 400);
        regions.at(far, false).unwrap().set_count(number(Kind::Bear).unwrap(), 50.0);
        sim.around.populations.set(regions, &sim.around.world.chunks);
        // As after the date was changed.
        for (day, found) in [(20.5, true), (12.5, false), (20.5, true)] {
            sim.time = day * DAY;
            sim.around.populations.pass(sim.weather(), false);
            let caught = sim.populations.regions_mut().unwrap().lose_game(middle_of(far));
            assert_eq!(caught.is_some(), found, "day {day}");
        }
    }

    #[test]
    fn grass_that_someone_cuts_is_missing_while_its_land_is_loaded_and_after() {
        let mut sim = crate::made::sim(1, 3);
        sim.time = 20.5 * DAY;
        sim.around.populations.set(GOOD_LAND.clone(), &sim.around.world.chunks);
        let x = sim.entities.me.player.pos.x.raw();
        go(&mut sim, x);
        let here = chunk_of(sim.entities.me.player.pos.xz());
        let has = |sim: &Sim| sim.populations.regions().unwrap().food_at(here, Food::Grass);
        sim.around.populations.read_land(&sim.around.world, &sim.around.hives, &sim.around.searched);
        // The numbers know what the land bears after that.
        go(&mut sim, x + 2000.0);
        let uncut = has(&sim);
        go(&mut sim, x);
        sim.around.populations.read_land(&sim.around.world, &sim.around.hives, &sim.around.searched);
        let before = has(&sim);
        // What stands on the land of its region.
        let grass = |sim: &Sim| {
            let its = sim.world.chunks.loaded().filter(|p| sim.world.is_snowed(**p) && p.x >= 0 && p.z >= 0);
            let kcal = its.map(|pos| sim.world.standing_in(*pos, &sim.world.chunks[pos])[Food::Grass as usize]);
            kcal.sum::<f32>()
        };
        let stood = grass(&sim);
        for pos in here.within(3) {
            sim.world.graze(pos, Food::Grass);
        }
        sim.around.populations.read_land(&sim.around.world, &sim.around.hives, &sim.around.searched);
        let cut = stood - grass(&sim);
        assert!(cut > 1000.0 && ((before - has(&sim)) / cut - 1.0).abs() < 0.1, "{cut} {before} {}", has(&sim));
        go(&mut sim, x + 2000.0);
        let missing = uncut - has(&sim);
        assert!(!sim.world.chunks.is_loaded(&here) && (missing / cut - 1.0).abs() < 0.1, "{cut} {missing}");
    }

    #[test]
    fn cones_that_are_eaten_are_gone_near_and_far_and_going_back_and_forth_changes_nothing() {
        const CONES: usize = Food::Cones as usize;
        let mut sim = crate::made::sim(1, 3);
        // In winter, which takes none.
        sim.time = 14.5 * DAY;
        sim.animals.spawning = false;
        sim.around.populations.set(GOOD_LAND.clone(), &sim.around.world.chunks);
        let x = sim.entities.me.player.pos.x.raw();
        let here = chunk_of(sim.entities.me.player.pos.xz());
        let there = ChunkPos::of_block((x + 2000.0) as i32, 0);
        let comes = |sim: &mut Sim, x: f32| {
            go(sim, x);
            sim.around.populations.read_land(&sim.around.world, &sim.around.hives, &sim.around.searched);
        };
        // How many hang there of how many can.
        let hang = |sim: &Sim, around: ChunkPos| {
            let chunks = around.within(1).into_iter().map(|pos| (pos, &sim.world.chunks[&pos]));
            let all = |of: &dyn Fn(ChunkPos, &crate::chunk::Chunk) -> [f32; FOOD]| {
                chunks.clone().map(|(pos, chunk)| of(pos, chunk)[CONES]).sum::<f32>()
            };
            (all(&|pos, chunk| sim.world.standing_in(pos, chunk)), all(&|pos, chunk| sim.world.borne_in(pos, chunk)))
        };
        let has = |sim: &Sim| sim.populations.regions().unwrap().food_at(here, Food::Cones);
        comes(&mut sim, x);
        let (stood, borne) = hang(&sim, here);
        assert!(stood > 100.0 && stood == borne, "{stood} of {borne}");
        go(&mut sim, x + 2000.0);
        let whole = has(&sim);
        // Some are eaten where the player is.
        comes(&mut sim, x);
        for pos in here.within(1) {
            sim.world.graze(pos, Food::Cones);
        }
        assert_eq!(hang(&sim, here).0, 0.0);
        sim.around.populations.read_land(&sim.around.world, &sim.around.hives, &sim.around.searched);
        go(&mut sim, x + 2000.0);
        assert!(((whole - has(&sim)) / stood - 1.0).abs() < 0.1, "{stood} eaten: {whole} {}", has(&sim));
        // None of that changes by coming and going.
        let left = has(&sim);
        for _ in 0..2 {
            comes(&mut sim, x);
            assert_eq!(hang(&sim, here).0, 0.0);
            go(&mut sim, x + 2000.0);
            assert!((has(&sim) / left - 1.0).abs() < 0.01, "{left} {}", has(&sim));
        }
        // And what's eaten far away is missing where a player gets to.
        let mut sim = crate::made::sim(1, 3);
        (sim.time, sim.animals.spawning) = (14.5 * DAY, false);
        let mut regions = GOOD_LAND.clone();
        // Its whole region is eaten from.
        let bite = regions.food_at(there, Food::Cones);
        while regions.left(there, Food::Cones).unwrap() > 0.5 {
            regions.eaten(there, Food::Cones, bite);
        }
        sim.around.populations.set(regions, &sim.around.world.chunks);
        // As ticks do for the land around players.
        sim.world.forage.shares = sim.populations.shares(&there.within(4));
        go(&mut sim, x + 2000.0);
        let (some, all) = hang(&sim, there);
        assert!(all > 100.0 && (0.3..0.7).contains(&(some / all)), "{some} of {all}");
    }

    #[test]
    fn honey_is_only_missing_from_a_nest_and_the_numbers_if_someone_ate_it() {
        let mut sim = crate::made::sim(1, 3);
        sim.time = 1.5 * DAY;
        let x = sim.entities.me.player.pos.x.raw();
        let here = chunk_of(sim.entities.me.player.pos.xz());
        let mut regions = GOOD_LAND.clone();
        regions.at(here, false).unwrap().set_count(number(Kind::Bear).unwrap(), 5000.0);
        sim.around.populations.set(regions, &sim.around.world.chunks);
        // Fuller than the numbers have it.
        let nest = IVec3::new(here.x * SIZE + 3, 70, here.z * SIZE + 3);
        sim.hives = vec![Hive::new(nest, IVec3::X, 25.0)];
        let read = |sim: &mut Sim| {
            sim.around.populations.read_land(&sim.around.world, &sim.around.hives, &sim.around.searched)
        };
        let has = |sim: &Sim| sim.populations.regions().unwrap().food_at(here, Food::Honey);
        let bears_eat = |sim: &mut Sim| {
            let regions = sim.populations.regions_mut().unwrap();
            let passed = regions.next_step(Weather::new(1, 1.5 * DAY)).work_out();
            regions.pass_step(&passed);
            sim.rob_nests();
        };
        go(&mut sim, x);
        read(&mut sim);
        bears_eat(&mut sim);
        assert_eq!(sim.hives[0].honey, 25.0, "those are far away, and it's loaded");
        go(&mut sim, x + 2000.0);
        let before = has(&sim);
        go(&mut sim, x);
        read(&mut sim);
        assert_eq!(sim.hives[0].honey, 25.0, "nobody took any");
        sim.hives[0].honey -= 5.0;
        read(&mut sim);
        go(&mut sim, x + 2000.0);
        let missing = (before - has(&sim)) / crate::Item::Honey.feeds();
        assert!((missing - 5.0).abs() < 0.1, "5 combs: {missing}");
        bears_eat(&mut sim);
        let (left, robbed) = (sim.hives[0].honey / 20.0, sim.populations.regions().unwrap().robbed(here));
        assert!(robbed > 0.001 && (1.0 - robbed - left).abs() < 1e-3, "{robbed} was eaten, and {left} is left");
    }

    #[test]
    fn some_animals_are_in_view_at_once() {
        let mut sim = Sim::new(1, 2);
        sim.put_some_in_view();
        let all: usize = IN_VIEW.iter().map(|some| some.1).sum();
        assert!(sim.entities.animals.len() * 10 >= all * 9, "{} of {all}", sim.entities.animals.len());
    }

    #[test]
    fn a_new_world_has_no_wild_animals_unless_theyre_set_up() {
        let mut sim = crate::made::sim(1, 2);
        for _ in 0..200 {
            sim.tick(&Input::default());
        }
        assert!(sim.populations.regions().is_none());
        assert!(!sim.entities.animals.iter().any(is_wild));
        assert!(sim.save().state.numbers.is_none());
    }

    #[test]
    fn geese_that_leave_while_a_tool_has_the_world_are_still_counted() {
        let regions = GOOD_LAND.clone();
        let mut sim = Sim::new(1, 2);
        let kind = number(Kind::Goose).unwrap();
        let before = regions.count(kind);
        sim.populations.restore(Some(regions.saved()));
        let goose = Animal::at(Kind::Goose, sim.entities.me.player.pos);
        // One is gone already, and one still flies.
        sim.populations.leave(&goose);
        sim.add_flock(goose.pos, 1, true, None);
        sim.animals.flocks[0].lives_here = true;
        let mut again = Sim::load(&sim.save(), 2).unwrap();
        again.around.populations.set(regions, &again.around.world.chunks);
        let [left, flies] = [&goose, &sim.animals.flocks[0].geese[0]].map(|g| f64::from(g.makes()));
        let there = before + left + flies;
        assert!((again.populations.regions().unwrap().count(kind) - there).abs() < 0.01);
    }

    #[test]
    fn birds_that_are_in_a_region_in_winter_are_there_once_it_loads() {
        let mut sim = Sim::new(1, 2);
        sim.time = 12.5 * DAY;
        sim.entities.me.player.pos.x = 8.0.into();
        let here = chunk_of(sim.entities.me.player.pos.xz());
        let mut regions = GOOD_LAND.clone();
        regions.at(here, false).unwrap().set_count(number(Kind::Robin).unwrap(), 4000.0);
        let tag = regions.add_real_herd(Kind::Goose, here, 0);
        regions.herds.last_mut().unwrap().size = 40.0;
        sim.around.populations.set(regions, &sim.around.world.chunks);
        go(&mut sim, 8.0);
        assert!(count(&sim, Kind::Robin).1 > 0);
        let geese: Vec<_> = sim.entities.living().filter(|a| a.kind == Kind::Goose).collect();
        assert!(!geese.is_empty() && geese.iter().all(|a| a.herd == Some(tag)));
    }

    #[test]
    fn a_herd_of_geese_that_comes_to_loaded_land_flies_in() {
        let mut sim = crate::made::sim(1, 3);
        sim.time = 20.5 * DAY;
        sim.around.populations.set(GOOD_LAND.clone(), &sim.around.world.chunks);
        let x = sim.entities.me.player.pos.x.raw();
        go(&mut sim, x);
        let here = chunk_of(sim.entities.me.player.pos.xz());
        let regions = sim.populations.regions_mut().unwrap();
        let tag = regions.add_real_herd(Kind::Goose, here, 0);
        regions.herds.last_mut().unwrap().size = 20.0;
        regions.at(here, false).unwrap().set_count(number(Kind::Goose).unwrap(), 20.0);
        sim.fare(true);
        let flocks = &sim.animals.flocks;
        assert!(flocks.len() == 2 && flocks[0].geese.len() == FLOCK && flocks.iter().all(|f| f.goal.is_some()));
        let makes = flocks.iter().flat_map(|f| &f.geese).map(Animal::makes).sum::<f32>();
        assert!((19.5..20.001).contains(&makes), "{makes}");
        assert!(sim.animals.flocks.iter().flat_map(|f| &f.geese).all(|g| g.herd == Some(tag)));
    }

    #[test]
    fn a_dark_hole_that_a_player_dug_is_a_cave_with_animals_that_come_to_it() {
        let mut sim = crate::made::sim(1, 3);
        sim.around.populations.set(GOOD_LAND.clone(), &sim.around.world.chunks);
        let x = sim.entities.me.player.pos.x.raw();
        go(&mut sim, x);
        let middle = sim.entities.me.player.pos.floor().as_ivec3().with_y(20);
        let at = Point::from(middle.as_vec3()).xz();
        let is_cave = |sim: &Sim| sim.populations.regions().unwrap().left_at(at, Food::Gnats).is_some();
        let looks = |sim: &mut Sim, is_there: bool| {
            (0..600).any(|_| {
                sim.world.look_for_dark();
                sim.tick_numbers();
                is_cave(sim) == is_there
            })
        };
        assert!(!is_cave(&sim));
        let hall = || crate::body::cells_between(middle - IVec3::new(4, 0, 4), middle + IVec3::new(4, 3, 4));
        hall().for_each(|p| _ = sim.world.set(p, crate::Block::Air));
        assert!(looks(&mut sim, true));
        // As from another cave at dusk.
        let head = Animal::at(Kind::Beetle, middle.as_vec3()).head();
        let (come, _) = sim.turn_up(&head).expect("there's room");
        assert!(sim.world.is_in_a_hole(come[0].pos.floor().as_ivec3()));
        let under = middle - IVec3::Y * 3;
        sim.world.set(under, crate::Block::Air);
        assert!(!sim.world.is_in_a_hole(under), "that's under its floor");
        sim.world.set(under, crate::Block::Stone);
        // At night, one only gets out if it's bound for another cave, and not for elsewhere in its own.
        sim.time = 20.95 * DAY;
        let mut beetle = Animal::at(Kind::Beetle, (middle.as_vec3() + 0.5).with_y(20.001));
        beetle.bound = Some(at + glam::Vec2::X * 3.0);
        assert_eq!(sim.wants_out(&beetle), None);
        beetle.bound = Some(at + glam::Vec2::X * 300.0);
        assert_eq!(sim.wants_out(&beetle), Some(true));
        hall().for_each(|p| _ = sim.world.set(p, crate::Block::Stone));
        assert!(looks(&mut sim, false));
        // Bats that are left there find no gnats.
        assert_eq!(sim.populations.left(at, Kind::Bat), 0.0);
    }

    #[test]
    fn those_that_sleep_or_keep_out_of_the_cold_neither_come_nor_go() {
        let [winter, summer, night] = [12.5, 20.5, 21.0].map(|day| day * DAY);
        for kind in [Kind::Chipmunk, Kind::Bear] {
            assert!(stays_in(kind, winter, 0.0) && !stays_in(kind, summer, 0.0), "{kind:?}");
        }
        for kind in [Kind::Beaver, Kind::Hare] {
            assert!(!stays_in(kind, winter, 0.0) && stays_in(kind, winter, -100.0), "{kind:?}");
        }
        assert!(stays_in(Kind::Hare, night, 0.0) && !stays_in(Kind::Rat, night, 0.0));
        assert!(!stays_in(Kind::Deer, night, 0.0), "herds have their own rules");
    }

    #[test]
    fn those_that_doze_get_to_land_elsewhere_at_once() {
        let regions = GOOD_LAND.clone();
        let mut sim = Sim::new(1, 2);
        sim.entities.me.player.pos.x = 8.0.into();
        sim.around.populations.set(regions, &sim.around.world.chunks);
        go(&mut sim, 8.0);
        let here = sim.entities.me.player.pos;
        // Not while they sleep.
        let day = std::mem::replace(&mut sim.time, 1.0 / 24.0 * DAY);
        let mut asleep = Animal::at(Kind::Hare, here);
        (asleep.dozes, asleep.bound) = (true, Some((here + glam::Vec3::X * 1000.0).xz()));
        sim.entities.animals.push(asleep);
        sim.tick_numbers();
        assert!(sim.entities.animals.pop().is_some_and(|a| a.bound.is_some()));
        sim.time = day;
        for (dozes, away) in [(true, 1000.0), (true, 5.0), (false, 1000.0)] {
            let mut hare = Animal::at(Kind::Hare, here);
            (hare.dozes, hare.bound) = (dozes, Some((here + glam::Vec3::X * away).xz()));
            sim.entities.animals.push(hare);
        }
        let is_one = f64::from(sim.entities.animals.last().unwrap().makes());
        let before = count(&sim, Kind::Hare);
        sim.tick_numbers();
        assert_eq!(sim.entities.animals.iter().filter(|a| a.bound.is_some()).count(), 2);
        let after = count(&sim, Kind::Hare);
        assert!(after.1 == before.1 - 1 && (after.0 - before.0 - is_one).abs() < 0.01, "{before:?} {after:?}");
    }

    /// One is bound for land that isn't loaded, east of a place in a made-up world. It has to get to the edge itself.
    fn gets_off_loaded_land(kind: Kind, from: Flat) {
        let mut sim = crate::made::sim(1, 3);
        sim.time = 20.5 * DAY;
        sim.around.populations.set(GOOD_LAND.clone(), &sim.around.world.chunks);
        sim.entities.me.player.pos.z = from.z;
        go(&mut sim, from.x.raw());
        // The last chunk to the east.
        let ahead = |sim: &Sim, far: i32| (sim.entities.me.player.pos + glam::Vec3::X * far as f32).xz();
        let off = (0..200).find(|far| !sim.world.chunks.is_loaded(&chunk_of(ahead(&sim, *far)))).unwrap();
        let start = ahead(&sim, off - 15);
        let start = match kind.swims() {
            true => start.with_y(WATER_LEVEL as f32 - 3.0),
            false => sim.world.place_to_stand(start.with_y(0.0)).unwrap(),
        };
        let mut animal = Animal::at(kind, start);
        animal.bound = Some(middle_of(chunk_of(ahead(&sim, off))));
        sim.entities.animals = vec![animal].into();
        let mut last = start;
        for _ in 0..240 * crate::TICK_RATE as u32 {
            sim.heal();
            // No others are in its way.
            sim.entities.animals.truncate(1);
            let Some(animal) = sim.entities.animals.first() else { break };
            last = animal.pos;
            sim.tick(&Input::default());
        }
        assert_eq!(sim.animals.ecology.tally.count(kind, Why::Left), 1, "{kind:?}");
        assert!(last.distance(start) > 3.0, "{kind:?}: {last:?} from {start:?}");
    }

    #[test]
    fn one_that_leaves_loaded_land_walks_to_its_edge_before_its_a_number() {
        gets_off_loaded_land(Kind::Hare, Flat::new(0.0, 0.0));
    }

    #[test]
    fn a_bird_that_leaves_loaded_land_gets_to_its_edge_itself() {
        gets_off_loaded_land(Kind::Jay, Flat::new(0.0, 0.0));
    }

    #[test]
    fn a_fish_that_leaves_loaded_land_swims_to_its_edge() {
        let lake = crate::made::LAKES as f32 / 2.0;
        gets_off_loaded_land(Kind::Perch, Flat::new(lake, lake));
    }

    #[test]
    fn real_animals_use_up_food_that_isnt_really_there() {
        let mut sim = crate::made::sim(1, 2);
        sim.around.populations.set(GOOD_LAND.clone(), &sim.around.world.chunks);
        let (at, regions) = (sim.entities.me.player.pos, sim.populations.regions_mut().unwrap());
        chunk_of(at.xz()).within(1).into_iter().for_each(|pos| _ = regions.load(pos, |_| false));
        let left = |sim: &Sim| sim.populations.left(at.xz(), Kind::Chaffinch);
        let mut hungry = Animal::at(Kind::Chaffinch, at);
        hungry.food = 0.5;
        sim.entities.animals = vec![hungry; 50].into();
        sim.tick_populations();
        let before = left(&sim);
        sim.time += crate::ecology::STEP;
        sim.tick_populations();
        assert!(left(&sim) < before, "{before}");
    }

    /// In a real world, with real regions, which takes a while:
    /// `cargo test --release report_accounts -- --ignored --nocapture`.
    #[test]
    #[ignore = "it's a report"]
    fn report_accounts() {
        let mut sim = Sim::new(1, crate::LOAD_RADIUS);
        sim.around.populations.set(Regions::new(&sim.around.world.land), &sim.around.world.chunks);
        go(&mut sim, 0.0);
        let kinds: Vec<_> = Kind::ALL.into_iter().filter(|k| is_number(*k)).collect();
        let all = |sim: &Sim| kinds.iter().map(|k| (all_make(sim, *k), count(sim, *k).1)).collect::<Vec<_>>();
        let start = std::time::Instant::now();
        const TICKS: u32 = 1200;
        for _ in 0..TICKS {
            sim.heal();
            sim.tick(&Input::default());
        }
        println!("{:.2} ms a tick", start.elapsed().as_secs_f32() * 1000.0 / TICKS as f32);
        go(&mut sim, 0.0);
        let before = all(&sim);
        let mut killed = vec![0.0; kinds.len()];
        sim.entities.animals.retain(|a| {
            let Some(k) = kinds.iter().position(|k| *k == a.kind).filter(|k| killed[*k] < 10.0) else { return true };
            killed[k] += f64::from(a.makes());
            false
        });
        let real = |sim: &Sim| all(sim).into_iter().map(|c| c.1).collect::<Vec<_>>();
        go(&mut sim, 2000.0);
        let there = real(&sim);
        go(&mut sim, 0.0);
        let after = all(&sim);
        println!("{:12} {:>9} {:>6} {:>6} {:>6} {:>8}", "", "all", "real", "2 km", "killed", "missing");
        for (k, kind) in kinds.iter().enumerate() {
            let missing = before[k].0 - after[k].0;
            let (numbers, real) = (before[k].0, before[k].1);
            println!("{:12} {numbers:>9.0} {real:>6} {:>6} {:>6} {missing:>8.2}", kind.name(), there[k], killed[k]);
        }
        let mut again = Sim::load(&sim.save(), crate::LOAD_RADIUS).unwrap();
        again.around.populations.set(Regions::new(&again.around.world.land), &again.around.world.chunks);
        go(&mut again, 0.0);
        for (kind, (was, is)) in kinds.iter().zip(after.iter().zip(all(&again))) {
            println!("{:12} {:>9.2} {:>6}, and {:>9.2} {:>6} once it's loaded", kind.name(), was.0, was.1, is.0, is.1);
        }
    }

    /// How many wild animals and eggs are real, with those that wait for room or fly. Those that died in the last tick
    /// are only noted in the next.
    fn all_real(sim: &Sim, kind: Kind) -> (i64, i64) {
        let is_there = |a: &Animal| is_wild(a) || a.is_dead() && a.dead_for == 0.0 && !a.life.is_kept();
        let flocks = sim.animals.flocks.iter().filter(|f| f.lives_here || f.goal.is_some()).flat_map(|f| &f.geese);
        let waiting = sim.populations.waiting.iter().filter(|h| h.kind == kind).flat_map(|h| h.each()).count();
        let real = sim.entities.animals.iter().chain(flocks).filter(|a| a.kind == kind && is_there(a)).count();
        let nests = sim.animals.ecology.nests.iter().filter(|n| n.kind == kind);
        let eggs = nests.flat_map(|n| &n.eggs).filter(|egg| !egg.tame).count();
        ((real + waiting) as i64, eggs as i64)
    }

    #[test]
    fn what_becomes_of_real_animals_adds_up() {
        let regions = GOOD_LAND.clone();
        let mut sim = crate::made::sim(1, 3);
        sim.time = 20.5 * DAY;
        sim.around.populations.set(regions, &sim.around.world.chunks);
        let here = chunk_of(sim.entities.me.player.pos.xz());
        // Far too many hares and wolves for what grows there, and enough jays that some lay.
        let all = [(Kind::Jay, 2000.0), (Kind::Hare, 3000.0), (Kind::Wolf, 3000.0)];
        for (kind, count) in all {
            let region = sim.populations.regions_mut().unwrap().at(here, false).unwrap();
            region.set_count(number(kind).unwrap(), count);
        }
        let x = sim.entities.me.player.pos.x.raw();
        go(&mut sim, x);
        sim.entities.animals.iter_mut().find(|a| a.kind == Kind::Jay).unwrap().life.age = 1e6;
        // They leave while there's a living egg: later, all may have spoiled.
        let has_egg = |sim: &Sim| sim.animals.ecology.nests.iter().any(|n| n.kind == Kind::Jay && n.birds() > 0);
        for step in 0..120 {
            if step >= 40 && has_egg(&sim) {
                break;
            }
            sim.heal();
            sim.time += DAY / 120.0;
            // No bird gets back to its nest while time jumps like that, and some eggs are to be left.
            let time = sim.time;
            sim.animals.ecology.nests.iter_mut().for_each(|nest| nest.warm_at = time);
            sim.tick(&Input::default());
        }
        // Whether any jay kept hers warm is up to chance.
        let kept = sim.animals.ecology.nests.iter_mut().find_map(|n| n.eggs.first_mut()).expect("some laid");
        kept.cold = 0.0;
        go(&mut sim, x + 2000.0);
        let tally = &sim.animals.ecology.tally;
        for (kind, _) in all {
            assert_eq!(tally.adds_up_to(kind), all_real(&sim, kind), "{kind:?} {tally:?}");
            // They're all still fed.
            assert_eq!(tally.count(kind, Why::Starved), 0, "{kind:?} {tally:?}");
        }
        let jays = |why| tally.count(Kind::Jay, why);
        assert!(
            [Why::Loaded, Why::Laid, Why::Counted, Why::Aged, Why::Unloaded].map(jays).iter().all(|n| *n > 0),
            "{tally:?}"
        );
    }

    /// What became of all animals over some days near a player, as `Tally` has it, which takes a while:
    /// `DAYS=2 SEED=1 cargo test --release report_tally -- --ignored --nocapture`.
    #[test]
    #[ignore = "it's a report"]
    fn report_tally() {
        let number_of = |name: &str, or: f64| std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
        let mut sim = Sim::new(number_of("SEED", 1.0) as u32, number_of("RADIUS", 10.0) as i32);
        sim.time = number_of("FROM", 22.0) * DAY;
        sim.around.populations.set(Regions::new(&sim.around.world.land), &sim.around.world.chunks);
        let x = sim.entities.me.player.pos.x.raw();
        go(&mut sim, x);
        let (days, start) = (number_of("DAYS", 2.0), std::time::Instant::now());
        for _ in 0..(days * DAY * f64::from(crate::TICK_RATE)) as u32 {
            sim.heal();
            sim.tick(&Input::default());
        }
        println!("{:.1} s for {days} days", start.elapsed().as_secs_f32());
        let tally = &sim.animals.ecology.tally;
        let happened = |why: &Why| Kind::ALL.into_iter().any(|kind| tally.count(kind, *why) > 0);
        let whys: Vec<_> = Why::ALL.into_iter().filter(happened).collect();
        let heads: Vec<_> = whys.iter().map(|why| format!("{:>8}", format!("{why:?}"))).collect();
        println!("{:14} {:>5} {:>5} {}", "", "now", "eggs", heads.join(" "));
        for kind in Kind::ALL.into_iter().filter(|k| is_number(*k)) {
            let counts: Vec<_> = whys.iter().map(|why| format!("{:>8}", tally.count(kind, *why))).collect();
            let (now, eggs) = all_real(&sim, kind);
            println!("{:14} {now:>5} {eggs:>5} {}", kind.name(), counts.join(" "));
            assert_eq!(tally.adds_up_to(kind), (now, eggs), "{kind:?}");
        }
    }

    /// What becomes of the animals and plants on land that stays loaded, in a new world or in `WORLD`, which takes a
    /// while: `DAYS=3 cargo test --release report_loaded_land -- --ignored --nocapture`. Of those that go alone, it tells how many would be there if it was as crowded as `around`
    /// it, and if `nobody` was in the world, so that all were only numbers. Of plants, it tells how much is left by the
    /// numbers, and how much is `really` there of what the ground bears. `beside` is what's left where the same regions
    /// aren't loaded. With `CAVE=1` it's around the nearest cave, and with `HERD=sheep` where their nearest herd is.
    /// With `ROW=20`, it's in that row of squares, where the most hares live.
    /// `FROM` is the day it starts on. Lines with `count` are how many of a kind there are then, and eggs. `HUNTERS` is
    /// how many of each kind that hunts are put there at first, as there are few. Lines with `full` are how many of
    /// those there are then, and of those that graze in herds, and how full they are, on average.
    /// Lines with `young` are how many of those there are, how much of the time they had enough food to grow, how old they
    /// are in days, and how full, on average.
    /// Lines with `beavers` are how those there live: see `about_beavers`.
    #[test]
    #[ignore = "it's a report"]
    fn report_loaded_land() {
        use std::time::Duration;
        let env = |name: &str| std::env::var(name).ok();
        let number_of = |name: &str, or: f32| env(name).and_then(|v| v.parse().ok()).unwrap_or(or);
        let (days, radius) = (number_of("DAYS", 2.0), number_of("RADIUS", 10.0) as i32);
        let (mut sim, regions) = match env("WORLD") {
            Some(path) => {
                let path = std::path::PathBuf::from(path);
                let sim = crate::worlds::read(&path, radius).unwrap();
                let regions =
                    Regions::on(&sim.world.land.clone(), &Regions::beside(&path), &Progress::default(), |_, _| ())
                        .unwrap();
                (sim, regions)
            }
            None => {
                let mut sim = Sim::new(number_of("SEED", 1.0) as u32, radius);
                if let Some(day) = env("FROM") {
                    sim.time = day.parse::<f64>().unwrap() * DAY;
                    // With the snow there is by then.
                    sim = Sim::load(&sim.save(), radius).unwrap();
                }
                let regions = Regions::new(&sim.world.land);
                (sim, regions)
            }
        };
        // Or it would all stop once something kills the player.
        sim.goes_on = true;
        let mut nobody = regions.clone();
        sim.around.populations.set(regions, &sim.around.world.chunks);
        if number_of("CAVE", 0.0) > 0.0 {
            let beetles = number(Kind::Beetle).unwrap();
            let here = chunk_of(sim.entities.me.player.pos.xz());
            let caves = (0..100).flat_map(|far| here.within(far));
            let cave = caves.into_iter().find(|pos| nobody.would_be_in(beetles, std::iter::once(*pos)) > 1.0);
            let ChunkPos { x, z } = cave.expect("there's a cave");
            println!("a cave in chunk {x} {z}");
            (sim.entities.me.player.pos.x, sim.entities.me.player.pos.z) =
                (((x * SIZE) as f32).into(), ((z * SIZE) as f32).into());
        }
        if let Ok(name) = std::env::var("HERD") {
            let its = nobody.herds.iter().filter(|h| KINDS[h.kind].saved_as == name);
            let start = sim.entities.me.player.pos.xz();
            let spots = its.filter_map(|h| Some((h.size, nobody.herd_spot(h.tag)?)));
            let near = spots.min_by(|a, b| a.1.distance(start).total_cmp(&b.1.distance(start)));
            let (size, at) = near.expect("there's a herd of them");
            println!("{size} {name} at {at:?}");
            (sim.entities.me.player.pos.x, sim.entities.me.player.pos.z) = (at.x, at.z);
        }
        if let Some(row) = env("ROW") {
            let z = row.parse::<i32>().unwrap() * crate::regions::SIDE;
            let hares = number(Kind::Hare).unwrap();
            let most = |x: &i32| nobody.would_be_in(hares, ChunkPos::new(*x, z).within(radius).into_iter());
            let x = (0..CHUNKS).step_by(16).max_by(|a, b| most(a).total_cmp(&most(b))).unwrap();
            println!("chunk {x} {z}, {:.0} hares", most(&x));
            (sim.entities.me.player.pos.x, sim.entities.me.player.pos.z) =
                (((x * SIZE) as f32).into(), ((z * SIZE) as f32).into());
        }
        let x = sim.entities.me.player.pos.x.raw();
        go(&mut sim, x);
        let hunters: Vec<_> = Kind::ALL.into_iter().filter(|k| is_number(*k) && k.species().hunts.is_some()).collect();
        for kind in hunters.iter().flat_map(|k| std::iter::repeat_n(*k, number_of("HUNTERS", 0.0) as usize)) {
            let place = (0..1000).find_map(|_| {
                let random = &mut sim.around.animals.random;
                let way = Vec2::from_angle(random.between(0.0, std::f32::consts::TAU));
                let at = sim.entities.me.player.pos.xz() + way * random.between(30.0, 130.0);
                let new = newcomer(kind, &Body::pick(kind, &Place::usual(sim.around.time), random), at);
                sim.give_place(&new, at)
            });
            sim.entities.animals.extend(place);
        }
        // Those of a save were there before anything was counted.
        let since = |sim: &Sim, kind| {
            let ((now, eggs), (more, laid)) = (all_real(sim, kind), sim.animals.ecology.tally.adds_up_to(kind));
            (now - more, eggs - laid)
        };
        let first = Kind::ALL.map(|kind| since(&sim, kind));
        // The longest tick since that was last told, and of all.
        let (mut last, mut longest, mut of_all) = (sim.populations.time, Duration::ZERO, Duration::ZERO);
        let roams = |k: &Kind| is_number(*k) && !k.lives_in_caves() && !goes_in_herds(*k);
        let kinds: Vec<_> = Kind::ALL.into_iter().filter(roams).collect();
        let would_be = |sim: &Sim, regions: &Regions, kind: Kind| {
            let chunks = sim.world.chunks.loaded().copied();
            regions.would_be_in(number(kind).unwrap(), chunks)
        };
        let real = |sim: &Sim, kind: Kind| {
            let all = who_is_real(&sim.entities.animals, &sim.populations.waiting);
            all.filter(|a| a.0 == kind).map(|a| a.2).sum::<f32>()
        };
        let start = std::time::Instant::now();
        println!(
            "caves: day, then of each of {:?} how many there are and would be if nobody was there",
            Kind::in_caves().collect::<Vec<_>>()
        );
        println!(
            "{:>5} {:>6} {:>6} {:>6} {:>6} {:>6} {:>6} | {:>7} {:>7} {:>7} {:>7} {:>7} {:>7} {:>7} {:>7} {:>7} | {:>7}",
            "day",
            "alone",
            "around",
            "nobody",
            "others",
            "young",
            "bound",
            "grass",
            "really",
            "beside",
            "twigs",
            "really",
            "beside",
            "berries",
            "really",
            "beside",
            "ms/tick"
        );
        // How often it's shown in a day, and how many steps are between.
        const SHOWN: f32 = 2.0;
        let every = (DAY as f32 * crate::TICK_RATE as f32 / SHOWN) as u32;
        for step in 0..=(days * SHOWN) as u32 * every {
            if step % every == 0 {
                let all = || sim.entities.living().filter(|a| is_wild(a));
                let regions = sim.populations.regions().unwrap();
                // As the numbers have it, and of what the ground bears.
                let left = |food| {
                    let left = sim.world.chunks.loaded().filter_map(|pos| regions.left(*pos, food));
                    let left: Vec<_> = left.collect();
                    left.iter().sum::<f32>() / left.len().max(1) as f32
                };
                let really = |food| {
                    let snowed = sim.world.chunks.loaded().filter(|pos| sim.world.is_snowed(**pos));
                    let (stands, borne) = snowed.fold((0.0, 0.0), |(stands, borne), pos| {
                        let (chunk, food) = (&sim.world.chunks[pos], food as usize);
                        let [some, most] = [sim.world.standing_in(*pos, chunk), sim.world.borne_in(*pos, chunk)];
                        (stands + some[food], borne + most[food])
                    });
                    stands / f32::max(borne, 1.0)
                };
                let caves = Kind::in_caves().map(|k| format!("{:.0},{:.0}", real(&sim, k), would_be(&sim, &nobody, k)));
                println!("caves,{:.2},{}", sim.time / DAY, caves.collect::<Vec<_>>().join(","));
                let sum = |of: &dyn Fn(Kind) -> f32| kinds.iter().map(|k| of(*k)).sum::<f32>();
                println!(
                    "{:>5.2} {:>6.0} {:>6.0} {:>6.0} {:>6} {:>6} {:>6} | {:>7.2} {:>7.2} {:>7.2} {:>7.2} {:>7.2} {:>7.2} {:>7.2} {:>7.2} {:>7.2} | {:>7.2}",
                    sim.time / DAY,
                    sum(&|k| real(&sim, k)),
                    sum(&|k| would_be(&sim, regions, k)),
                    sum(&|k| would_be(&sim, &nobody, k)),
                    all().filter(|a| !roams(&a.kind)).count(),
                    all().filter(|a| a.is_young()).count(),
                    all().filter(|a| a.bound.is_some()).count(),
                    left(Food::Grass),
                    really(Food::Grass),
                    regions.left_beside(Food::Grass),
                    left(Food::Twigs),
                    really(Food::Twigs),
                    regions.left_beside(Food::Twigs),
                    left(Food::Berries),
                    really(Food::Berries),
                    regions.left_beside(Food::Berries),
                    start.elapsed().as_secs_f32() * 1000.0 / step.max(1) as f32
                );
            }
            if step % every == 0 {
                println!("longest {:.2} {:.1} ms", sim.time / DAY, longest.as_secs_f32() * 1000.0);
                longest = Duration::ZERO;
                println!("beavers {:.2} {}", sim.time / DAY, sim.about_beavers());
                for kind in Kind::ALL.into_iter().filter(|k| is_number(*k)) {
                    let (now, eggs) = all_real(&sim, kind);
                    println!("count {:.2} {} {now} {eggs}", sim.time / DAY, kind.name().replace(' ', "_"));
                }
                for kind in Kind::ALL.into_iter().filter(|k| is_number(*k)) {
                    let its = sim.entities.living().filter(|a| is_wild(a) && a.kind == kind && a.is_young());
                    let its: Vec<_> = its.collect();
                    let usual =
                        |of: fn(&Animal) -> f32| its.iter().map(|a| of(a)).sum::<f32>() / its.len().max(1) as f32;
                    let [grew, age, full] =
                        [usual(|a| a.life.grew_for() / a.life.age.max(0.01)), usual(|a| a.life.age), usual(|a| a.food)];
                    println!(
                        "young {:.2} {} {} {grew:.2} {age:.1} {full:.2}",
                        sim.time / DAY,
                        kind.name().replace(' ', "_"),
                        its.len()
                    );
                }
                let graze = Kind::ALL.into_iter().filter(|k| k.walks_in_herds());
                for kind in hunters.iter().copied().chain(graze) {
                    let its = sim.entities.living().filter(|a| is_wild(a) && a.kind == kind);
                    let full: Vec<_> = its.map(|a| a.food).collect();
                    let usual = full.iter().sum::<f32>() / full.len().max(1) as f32;
                    println!("full {:.2} {} {} {usual:.2}", sim.time / DAY, kind.name().replace(' ', "_"), full.len());
                }
            }
            sim.heal();
            let start = std::time::Instant::now();
            sim.tick(&Input::default());
            // The world is still being set up at first.
            if step > crate::TICK_RATE as u32 * 10 {
                longest = longest.max(start.elapsed());
                of_all = of_all.max(longest);
            }
            if last.is_some() && sim.populations.time != last {
                let passed = nobody.next_step(sim.weather()).work_out();
                nobody.pass_step(&passed);
            }
            last = sim.populations.time;
        }
        println!("the longest tick took {:.1} ms, but for the first 10 seconds", of_all.as_secs_f32() * 1000.0);
        let nests: Vec<_> = sim.hives.iter().filter(|h| !h.gone).map(|h| format!("{:.1}", h.honey)).collect();
        println!("combs in each bees' nest: {}", nests.join(" "));
        let tally = &sim.animals.ecology.tally;
        let happened = |why: &Why| Kind::ALL.into_iter().any(|kind| tally.count(kind, *why) > 0);
        let whys: Vec<_> = Why::ALL.into_iter().filter(happened).collect();
        let heads: Vec<_> = whys.iter().map(|why| format!("{:>8}", format!("{why:?}"))).collect();
        println!("{:14} {:>6} {:>6} {:>6} {}", "", "now", "around", "nobody", heads.join(" "));
        for kind in Kind::ALL.into_iter().filter(|k| is_number(*k)) {
            let regions = sim.populations.regions().unwrap();
            let (now, around, nobody) =
                (real(&sim, kind), would_be(&sim, regions, kind), would_be(&sim, &nobody, kind));
            let counts: Vec<_> = whys.iter().map(|why| format!("{:>8}", tally.count(kind, *why))).collect();
            println!("{:14} {now:>6.0} {around:>6.0} {nobody:>6.0} {}", kind.name(), counts.join(" "));
            let was = Kind::ALL.into_iter().position(|k| k == kind).map(|i| first[i]);
            assert_eq!(Some(since(&sim, kind)), was, "{kind:?}");
        }
    }

    /// How many birds and eggs there are over some days, with a player who stays, or with `AWAY=1` is
    /// 2 km off for half of each day. All numbers in it are to be compared: `more` is how many more there are in the whole
    /// world than if nobody was in it, and all were only numbers. It takes a while:
    /// `DAYS=3 cargo test --release report_birds -- --ignored --nocapture`.
    #[test]
    #[ignore = "it's a report"]
    fn report_birds() {
        let number_of = |name: &str, or: f64| std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
        let (seed, days, away) = (number_of("SEED", 1.0) as u32, number_of("DAYS", 3.0), number_of("AWAY", 0.0) > 0.0);
        let mut sim = Sim::new(seed, number_of("RADIUS", 10.0) as i32);
        sim.time = number_of("FROM", 20.0) * DAY;
        let mut nobody = Regions::new(&sim.world.land);
        sim.around.populations.set(nobody.clone(), &sim.around.world.chunks);
        let home = sim.entities.me.player.pos.x.raw();
        go(&mut sim, home);
        let kinds = Kind::ALL.into_iter().filter(|k| is_number(*k) && k.nests().is_some());
        let kinds: Vec<_> = kinds.collect();
        let show = |sim: &Sim, nobody: &Regions, what: &str| {
            for &kind in &kinds {
                let all = || sim.entities.living().filter(|a| a.kind == kind);
                let young = all().filter(|a| a.is_young()).count();
                let eggs = sim.animals.ecology.nests.iter().filter(|n| n.kind == kind).map(Nest::birds).sum::<usize>();
                let there = |regions: &Regions| regions.count(number(kind).unwrap());
                let numbers = there(sim.populations.regions().unwrap());
                let more = numbers + (all_real(sim, kind).0 + eggs as i64) as f64 - there(nobody);
                let (day, grown) = (sim.time / DAY, all().count() - young);
                println!(
                    "birds {seed} {day:.2} {what} {} {grown} {young} {eggs} {more:.2}",
                    kind.name().replace(' ', "_")
                );
            }
        };
        println!("birds seed day what kind grown young eggs more");
        show(&sim, &nobody, "loads");
        // A step may also pass as they go somewhere.
        let mut last = sim.populations.time;
        let mut catch_up = |sim: &Sim, nobody: &mut Regions| {
            if last.is_some() && sim.populations.time != last {
                let passed = nobody.next_step(sim.weather()).work_out();
                nobody.pass_step(&passed);
            }
            last = sim.populations.time;
        };
        let half = (DAY as f32 * crate::TICK_RATE as f32 / 2.0) as u32;
        for step in 1..=(days * 2.0) as u32 * half {
            sim.heal();
            sim.tick(&Input::default());
            catch_up(&sim, &mut nobody);
            if step % half == 0 {
                show(&sim, &nobody, "later");
                if away {
                    let x = if (step / half) % 2 == 1 { home + 2000.0 } else { home };
                    go(&mut sim, x);
                    catch_up(&sim, &mut nobody);
                    show(&sim, &nobody, "loads");
                }
            }
        }
        let whys =
            |kind| Why::ALL.map(|why| format!("{why:?}={}", sim.animals.ecology.tally.count(kind, why))).join(" ");
        kinds.iter().for_each(|kind| println!("tally {seed} {} {}", kind.name().replace(' ', "_"), whys(*kind)));
    }

    /// What deer in a real world do over some days with a player by their nearest herd, and what became of them, which
    /// takes a while: `SEED=1 FROM=9 DAYS=10 FOLLOW=1 cargo test --release report_herds -- --ignored --nocapture`.
    /// `FROM` is the day it starts on. With `FOLLOW` the player goes where the herd goes.
    #[test]
    #[ignore = "it's a report"]
    fn report_herds() {
        let env = |name: &str| std::env::var(name).ok().and_then(|v| v.parse::<f32>().ok());
        let (days, radius) = (env("DAYS").unwrap_or(1.0), env("RADIUS").unwrap_or(10.0) as i32);
        let mut sim = Sim::new(env("SEED").unwrap_or(1.0) as u32, radius);
        if let Some(day) = env("FROM") {
            sim.time = f64::from(day) * DAY;
            // With the snow there is by then.
            sim = Sim::load(&sim.save(), radius).unwrap();
        }
        sim.goes_on = true;
        let regions = Regions::new(&sim.world.land);
        let start = sim.entities.me.player.pos.xz();
        let deer = regions.herds.iter().filter(|h| h.kind == number(Kind::Deer).unwrap());
        let far = |tag: u32| regions.herd_spot(tag).unwrap().distance(start);
        let tag = deer.map(|h| h.tag).min_by(|a, b| far(*a).total_cmp(&far(*b))).unwrap();
        let at = regions.herd_spot(tag).unwrap();
        sim.around.populations.set(regions, &sim.around.world.chunks);
        let go_by = |sim: &mut Sim, at: Flat| {
            (sim.entities.me.player.pos.x, sim.entities.me.player.pos.z) = ((at.x.raw() - 90.0).into(), at.z);
            let x = sim.entities.me.player.pos.x.raw();
            sim.entities.me.player.pos.y = sim.world.land.ground(x as i32, at.z.raw() as i32) as f32 + 1.0;
            go(sim, x);
        };
        go_by(&mut sim, at);
        let is_deer = |a: &&Animal| a.kind == Kind::Deer && is_wild(a) && !a.is_dead();
        let mut did: std::collections::BTreeMap<String, u32> = Default::default();
        let (mut were, mut ate, mut used) = (HashMap::<u32, f32>::default(), 0.0, 0.0);
        for s in 0..=(f64::from(days) * DAY) as u32 {
            for a in sim.entities.animals.iter().filter(is_deer) {
                *did.entry(a.doing.map_or("Nothing".into(), |d| format!("{d:?}"))).or_default() += 1;
                let more = a.food - were.insert(a.id, a.food).unwrap_or(a.food);
                (ate, used) = (ate + more.max(0.0), used - more.min(0.0));
            }
            if s % (DAY / 8.0) as u32 == 0 {
                let all = did.values().sum::<u32>().max(1) as f32;
                let list: Vec<_> = did.iter().map(|(d, n)| format!("{d} {:.0}%", 100.0 * *n as f32 / all)).collect();
                let each = DAY as f32 / all;
                println!("   ate {:.3} used {:.3} a day; {}", ate * each, used * each, list.join(", "));
                (ate, used) = (0.0, 0.0);
                did.clear();
                let mut herds: std::collections::BTreeMap<Option<u32>, Vec<&Animal>> = Default::default();
                sim.entities.animals.iter().filter(is_deer).for_each(|a| herds.entry(a.herd).or_default().push(a));
                for (tag, all) in herds {
                    let middle = Point::middle_of(all.iter().map(|a| a.pos)).unwrap();
                    let spot = tag.and_then(|tag| sim.populations.regions().unwrap().herd_spot(tag));
                    println!(
                        "{:.2} herd {tag:?}: {} deer, full {:.2} least {:.2}, {} find nothing, {:.0} wide, {:.0} to spot",
                        sim.time / DAY,
                        all.len(),
                        all.iter().map(|a| a.food).sum::<f32>() / all.len() as f32,
                        all.iter().map(|a| a.food).fold(1.0, f32::min),
                        all.iter().filter(|a| a.finds_nothing).count(),
                        all.iter().map(|a| a.pos.distance(middle)).fold(0.0, f32::max),
                        spot.map_or(-1.0, |spot| spot.distance(middle.xz())),
                    );
                }
            }
            if env("FOLLOW").is_some() && s % 10 == 0 {
                let its = sim.entities.animals.iter().filter(|a| a.herd == Some(tag) && !a.is_dead()).map(|a| a.pos);
                let to = Point::middle_of(its).map(|p| p.xz()).or(sim.populations.regions().unwrap().herd_spot(tag));
                if let Some(to) = to.filter(|to| to.distance(sim.entities.me.player.pos.xz()) > 120.0) {
                    go_by(&mut sim, to);
                }
            }
            for _ in 0..crate::TICK_RATE as u32 {
                sim.heal();
                sim.tick(&Input::default());
            }
        }
        let why = |why| (why, sim.animals.ecology.tally.count(Kind::Deer, why));
        println!("{:?}", Why::ALL.map(why));
    }
}
