//! What a server tells a client after each tick, so that it knows as much of the world as it takes to draw and hear it:
//! what changed since the last time. How that's turned into bytes is in `told`.

mod roll;
mod told;

use crate::ranks::Sorts;
pub(crate) use roll::Roll;
use roll::{RollNews, RollTold};
#[cfg(test)]
pub(crate) use told::NewsKnown;

use crate::advancements::Feats;
use crate::air::Near;
use crate::atlas::{SheetNews, SheetPlace};
use crate::bees::Hive;
use crate::changes::Change;
use crate::changes::LogReader;
use crate::chat::Said;
use crate::chunk::chunks_from;
use crate::chunk::{Chunk, SIZE};
use crate::climate;
use crate::cover::{CoverTold, RowNews};
use crate::death::Death;
use crate::dragons::Bolt;
use crate::engines::Engine;
use crate::geese::Flock;
use crate::hash::{HashMap, HashSet};
use crate::heat::{Here, Rooms};
use crate::land::{LandNews, LandTold};
use crate::ops::Names;
use crate::places::{PlaceSet, Places};
use crate::players::{Look, PlayerId};
use crate::skies::SkiesTold;
use crate::stress::{Creak, FallingBlock};
use crate::torus::wrap;
use crate::turning::Shaft;
use crate::water::{Flowing, Surface};
use crate::wind::Door;
use crate::wire::{In, Out};
use crate::{
    Animal, Block, Boat, Character, Chest, ChunkPos, Drop, Entities, FADES, FAR_VIEW, Hands, Inventory, Land, Line,
    List, Noise, OpenChest, Person, Player, Point, Rules, Setting, Sim, Sled, Sleep, Theirs, Vitals, Waypoint, World,
    food, tables, torches, water,
};
use glam::{IVec2, IVec3, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

/// What something is now, if that's news. It's wrapped, as in bytes, a `None` that's news would be the same as no news.
type New<T> = Option<(T,)>;

/// What was last told of something.
struct Told<T>(Option<T>);

impl<T> Default for Told<T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<T: Clone + PartialEq> Told<T> {
    /// What it is now, if that's different.
    fn news(&mut self, now: &T) -> New<T> {
        if self.0.as_ref() == Some(now) {
            return None;
        }
        self.0 = Some(now.clone());
        Some((now.clone(),))
    }
}

/// What a client is told of `Sim` as it is, and where that's kept.
macro_rules! same {
    ($($field:ident: $kind:ty = $($at:ident).+,)*) => {
        #[derive(Default)]
        struct Same {
            $($field: New<$kind>,)*
        }

        #[derive(Default)]
        struct SameTold {
            $($field: Told<$kind>,)*
        }

        /// The same for `Message`: what each was last, in bytes.
        #[derive(Default)]
        struct SameKnown {
            $($field: Vec<u8>,)*
        }

        impl SameTold {
            fn news(&mut self, sim: &Sim) -> Same {
                Same { $($field: self.$field.news(&sim.$($at).+),)* }
            }
        }

        impl Same {
            fn learn(self, sim: &mut Sim) {
                $(if let Some((now,)) = self.$field {
                    sim.$($at).+ = now;
                })*
            }

            /// `count` is called with the name and length of each, to find out what takes the most.
            fn write(&self, out: &mut Out, known: &mut SameKnown, mut count: impl FnMut(&'static str, usize)) {
                let is_new = [$(self.$field.is_some()),*];
                out.uint(is_new.iter().enumerate().map(|(i, is)| u64::from(*is) << i).sum());
                $(if let Some((now,)) = &self.$field {
                    out.news(now, &mut known.$field);
                    count(stringify!($field), out.0.len());
                })*
            }

            fn read(from: &mut In, known: &mut SameKnown) -> Option<Self> {
                let mut is_new = from.uint()?;
                let mut next = || {
                    let is = is_new & 1 == 1;
                    is_new >>= 1;
                    is
                };
                Some(Self { $($field: if next() { Some((from.news(&mut known.$field)?,)) } else { None },)* })
            }
        }
    };
}

same! {
    time: f64 = time,
    id: PlayerId = entities.me.id,
    character: Character = entities.me.character,
    is_op: bool = entities.me.is_op,
    moves: u64 = entities.me.moves,
    player: Player = entities.me.player,
    vitals: Vitals = entities.me.vitals,
    since_hurt: f32 = entities.me.since_hurt,
    inventory: Inventory = entities.me.inventory,
    hands: Hands = entities.me.hands,
    fires: Places<IVec3, f32> = fires,
    blown: Places<IVec3, Vec<crate::bellows::Blow>> = blown,
    torches: Places<IVec3, torches::Placed> = torches,
    crates: Places<IVec3, food::Stored> = crates,
    pots: Places<IVec3, f32> = pots,
    tables: Places<IVec3, tables::Laid> = tables,
    signs: Places<IVec3, String> = signs,
    open_chest: Option<OpenChest> = entities.me.open_chest,
    sleds: List<Sled> = entities.sleds,
    bolts: Vec<Bolt> = entities.bolts,
    hives: Vec<Hive> = hives,
    line: Option<Line> = entities.me.line,
    boats: List<Boat> = entities.boats,
    drops: Vec<Drop> = entities.drops,
    falling_blocks: Vec<FallingBlock> = entities.falling_blocks,
    creaks: Vec<Creak> = creaks,
    shafts: Vec<Shaft> = shafts,
    engines: Places<IVec3, Engine> = engines,
    names: BTreeMap<u32, String> = names,
    winters: u32 = entities.me.winters,
    won: bool = entities.me.won,
    out_for: u32 = entities.me.out_for,
    rules: Rules = rules,
    sleep: Option<Sleep> = entities.me.sleep,
    waypoints: Vec<Waypoint> = entities.me.waypoints,
    most_public: u32 = most_public,
    deaths: Vec<IVec2> = entities.me.deaths,
    times_died: u32 = entities.me.times_died,
    killer: Option<String> = entities.me.killer,
}

/// What's new in any of these has to be told of too, unless clients needn't know it. Then it goes to the latter here.
const _: fn(Sim) = |sim| {
    let Entities { me: _, animals: _, sleds: _, boats: _, drops: _, falling_blocks: _, bolts: _, aside: _ } =
        sim.entities;
    let Setting {
        // Told in their own ways.
        world: _,
        heat: _,
        full_heat: _,
        animals: _,
        noises: _,
        chests: _,
        theirs: _,
        moved: _,
        // As they are.
        time: _,
        fires: _,
        blown: _,
        torches: _,
        crates: _,
        pots: _,
        tables: _,
        signs: _,
        hives: _,
        creaks: _,
        shafts: _,
        engines: _,
        names: _,
        rules: _,
        most_public: _,
        // Not at all.
        crops: _,
        embers: _,
        searched: _,
        away: _,
        is_empty: _,
        goes_on: _,
        past: _,
        collapses: _,
        flows: _,
        forced_weather: _,
        ticks: _,
        late_noises: _,
        fights: _,
        heard: _,
        // It works that out by itself.
        drifted: _,
        populations: _,
        // The server says these to everyone.
        to_say: _,
        // See `Question::Stats`.
        advancements: _,
    } = sim.around;
};

/// The same for what's a player's own.
const _: fn(Person) = |person| {
    let Person {
        // Told in their own ways.
        here: _,
        death: _,
        // As they are.
        id: _,
        character: _,
        is_op: _,
        moves: _,
        player: _,
        vitals: _,
        since_hurt: _,
        inventory: _,
        hands: _,
        open_chest: _,
        line: _,
        winters: _,
        won: _,
        out_for: _,
        sleep: _,
        waypoints: _,
        deaths: _,
        times_died: _,
        killer: _,
        // Not at all.
        died_at: _,
        steps: _,
        told_uses: _,
        held: _,
        doing: _,
        falling: _,
        left_at: _,
        arriving: _,
        stride: _,
        bed: _,
        stats: _,
        earned: _,
        treks: _,
    } = person;
};

/// All that's drawn of a chunk, shared with the server if that's in the same place.
#[derive(Clone)]
pub(crate) struct ChunkNews {
    pub pos: ChunkPos,
    blocks: Arc<Chunk>,
    /// Whether it has the snow it should have.
    snowed: bool,
    buried: Option<Arc<Places<IVec3, u8>>>,
    fills: Option<Arc<Places<IVec3, u8>>>,
    stripped: PlaceSet<IVec3>,
}

impl World {
    /// Have the land be as a server told, as soon as it isn't in use.
    pub(crate) fn learn_land(&mut self) {
        self.land.learn(&mut self.land_news);
    }

    pub(crate) fn tell_chunk(&self, pos: ChunkPos) -> Option<ChunkNews> {
        Some(ChunkNews {
            pos,
            blocks: self.chunks.get(&pos)?.clone(),
            snowed: self.is_snowed(pos),
            buried: self.chunks.buried.shared(&pos),
            fills: self.chunks.fills.shared(&pos),
            stripped: self.forage.stripped.get(&pos).cloned().unwrap_or_default(),
        })
    }

    pub(crate) fn learn_chunk(&mut self, news: ChunkNews) {
        let pos = news.pos;
        self.chunks.load(pos, news.blocks);
        if news.snowed {
            self.caught_up.insert(pos);
        } else {
            self.caught_up.remove(&pos);
        }
        self.chunks.buried.share(pos, news.buried);
        self.chunks.fills.share(pos, news.fills);
        self.forage.stripped.share(pos, Some(Arc::new(news.stripped)));
    }

    fn forget_chunk(&mut self, pos: ChunkPos) {
        self.chunks.evict(&pos);
        // Even if the player did something there, a client saves nothing.
        self.chunks.buried.share(pos, None);
        self.chunks.fills.share(pos, None);
    }
}

/// Something a client asks that would be too much to always tell.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Question {
    /// How warm what's in each cell of a cube is, as in `Heat::seen`.
    Warmth(IVec3),
    /// How warm what's in a cell is, also if that's a fire.
    Temperature(IVec3),
    /// How close to breaking the blocks of a chunk are.
    Stress(ChunkPos),
    /// The same of what the player is about to place.
    StressOfPlacing,
    /// All the water that moves, as far from the player as that's shown.
    Surfaces,
    /// What the water in a cell does, or else in one of the two below.
    Flowing(IVec3),
    /// Where water can be heard running around the player, and how loud it is, 0 to 1.
    RunningWater,
    /// Where the player's bed is.
    Bed,
    /// Where dragons live, on land that's on the map.
    DragonNests,
    /// What's on some sheets of the map, no more than `MOST_SHEETS`, if it's not as it was by these numbers: those that the
    /// last `SheetNews` came with, or 0.
    Map(Vec<(SheetPlace, u64)>),
    /// What the player has done, and the advancements that they have.
    Stats,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Answer {
    Warmth(IVec3, Option<Vec<Option<f32>>>),
    Temperature(f32),
    Stress(ChunkPos, Places<IVec3, f32>),
    StressOfPlacing(Vec<(IVec3, Block)>, f32),
    Surfaces(Vec<Surface>),
    Flowing(Option<Flowing>),
    RunningWater(Vec<(IVec3, f32)>),
    Bed(Option<IVec3>),
    /// Along x and z.
    DragonNests(Vec<IVec2>),
    Map(Vec<SheetNews>),
    Stats(Feats),
}

impl Sim {
    pub fn answer(&self, question: &Question) -> Answer {
        match *question {
            Question::Warmth(s) => Answer::Warmth(s, self.world.warmth_in(&self.weather(), s)),
            Question::Temperature(p) => Answer::Temperature(self.looks_warm(p)),
            Question::Stress(pos) => Answer::Stress(pos, self.world.stresses(pos)),
            Question::StressOfPlacing => {
                let blocks = self.placing();
                let stress = if blocks.is_empty() { 0.0 } else { self.world.stress_with(&blocks) };
                Answer::StressOfPlacing(blocks, stress)
            }
            Question::Surfaces => {
                let here = self.entities.me.player.pos.floor().as_ivec3();
                let is_seen =
                    |at: IVec2| wrap(at.x - here.x).abs().max(wrap(at.y - here.z).abs()) <= water::SHOWN as i32 / 2;
                Answer::Surfaces(self.world.surfaces_in(is_seen).collect())
            }
            Question::Flowing(p) => {
                // Snow may lie on the ice.
                Answer::Flowing((0..3).find_map(|down| self.world.flowing(p - IVec3::Y * down)))
            }
            Question::RunningWater => Answer::RunningWater(self.world.running_water(self.entities.me.player.pos)),
            Question::Bed => Answer::Bed(self.bed()),
            Question::DragonNests => Answer::DragonNests(self.dragon_nests_on_map()),
            Question::Stats => Answer::Stats(self.feats()),
            Question::Map(ref known) => Answer::Map(self.world.chunks.atlas.news(known)),
        }
    }
}

/// The animals that a client sees.
pub(crate) enum Shown {
    /// All of them, as they are, for one in the same place.
    Whole(Vec<Animal>),
    /// For one elsewhere, only what's new of them.
    New(RollNews),
}

impl Shown {
    /// What a client learns. What's new of them was made whole when it was read.
    fn all(self) -> Vec<Animal> {
        match self {
            Self::Whole(all) => all,
            Self::New(_) => unreachable!("only the bytes of these are sent"),
        }
    }
}

pub struct News {
    /// How many of the client's actions have been done.
    pub(crate) heard: u64,
    pub answers: Vec<Answer>,
    /// What went wrong with saving in the background.
    pub(crate) not_saved: Option<String>,
    /// How saving went that the client waits for.
    pub(crate) finished: Option<Result<(), String>>,
    /// Where friends can join now, or why they can't.
    pub(crate) opened: Option<Result<String, String>>,
    /// Whom commands can be about, if the client asked.
    pub(crate) names: Option<Names>,
    /// Why they have to go, if this is the last that they're told.
    pub(crate) sent_away: Option<String>,
    /// What was said since the last time.
    pub(crate) said: Vec<Said>,
    /// How far the client is with loading, of 100. None once it has enough to play, and the player is there.
    pub(crate) loading: Option<u8>,
    /// How many ticks a second the server runs, if that's news.
    pub(crate) ticks_per_second: Option<u32>,
    same: Same,
    death: New<Option<Death>>,
    /// What's in the open chest, if there's anything.
    chest: New<Option<(IVec3, Chest)>>,
    rooms: New<Rooms>,
    here: New<Here>,
    /// How fast the water goes where the player is.
    current: Vec3,
    /// As `climate::aurora`.
    aurora: f32,
    /// These hardly ever stay the same.
    animals: Shown,
    flocks: Vec<Flock>,
    noises: Vec<Noise>,
    /// Other players.
    others: Vec<Look>,
    /// Their public waypoints, also of those who aren't here.
    theirs: New<Vec<Theirs>>,
    /// Doors that the wind has swung.
    swung: Vec<(IVec3, Door)>,
    /// Where the middle of what's loaded is.
    centers: Vec<ChunkPos>,
    chunks: Vec<ChunkNews>,
    unloaded: Vec<ChunkPos>,
    changes: Vec<Change>,
    land: LandNews,
    /// The air around the player, now and soon.
    skies: Vec<Near>,
    /// The snow and ice all over the world, where that changed.
    cover: Vec<RowNews>,
}

/// Tells a client the news. It knows what it told before.
#[derive(Default)]
pub struct Teller {
    same: SameTold,
    death: Told<Option<Death>>,
    chest: Told<Option<(IVec3, Chest)>>,
    rooms: Told<Rooms>,
    here: Told<Here>,
    theirs: Option<Vec<Theirs>>,
    /// The chunks that the client has, and whether those had their snow.
    chunks: HashMap<ChunkPos, bool>,
    /// The `World::turnover` when it was last looked whether there are others to tell of, and where the client was. None if
    /// some were left.
    looked: Option<(u64, Vec<ChunkPos>)>,
    log: LogReader,
    land: LandTold,
    skies: SkiesTold,
    cover: CoverTold,
    roll: RollTold,
}

/// How far around the player a client needs the chunks before they can play, in chunks. The rest comes while they do, nearest
/// first, and faster than anyone runs.
const NEEDED: i32 = 2;

impl Teller {
    /// How many of the chunks that the client needs to play it has, and how many those are. With them, and how much snow and
    /// ice there is all over the world, it has enough.
    pub fn loaded(&self, sim: &Sim) -> (usize, usize) {
        let center = ChunkPos::containing(sim.entities.me.player.pos);
        let needed = center.within(NEEDED.min(sim.world.load_radius()));
        (needed.iter().filter(|pos| self.chunks.contains_key(pos)).count(), needed.len())
    }

    /// Whether it does.
    pub fn has_enough(&self, sim: &Sim) -> bool {
        let (has, all) = self.loaded(sim);
        let world = &sim.world;
        has == all && (world.covering.is_none() || world.cover.is_known()) && self.cover.has_all(&world.cover)
    }

    /// Whether it's yet to be told what some land looks like that the player can see from afar. Land around others is told of
    /// too, but there's no hurry.
    pub(crate) fn lacks_far(&self) -> bool {
        self.land.lacks_within(FAR_VIEW / SIZE)
    }

    /// The client is told nothing in this tick.
    pub(crate) fn miss(&mut self, roll: &Roll) {
        self.roll.miss(roll);
    }

    /// Tell the client of the player whose turn it is. `noises` is what's been heard since the last time, and `most` is how
    /// many chunks it can be told of that it doesn't have yet.
    pub fn tell(&mut self, sim: &Sim, noises: Vec<Noise>, most: usize) -> News {
        self.tell_with(sim, noises, (most, most), None)
    }

    /// The same, with what's known of the animals elsewhere, if the client is. The second of `most` is in the time of how many
    /// chunks it can be told what land looks like from afar.
    pub(crate) fn tell_with(
        &mut self,
        sim: &Sim,
        noises: Vec<Noise>,
        (most, far): (usize, usize),
        roll: Option<&Roll>,
    ) -> News {
        // Those on sleds are told of with them.
        let chest = sim.entities.me.open_chest.and_then(|open| match open {
            OpenChest::At(p) => Some((p, sim.chests.get(&p)?.clone())),
            OpenChest::On(..) => None,
        });
        // None are loaded before the world has run.
        let is_first = sim.world.chunks.centers().is_empty();
        let centers = if is_first { Vec::new() } else { vec![ChunkPos::containing(sim.entities.me.player.pos)] };
        let near = (sim.world.load_radius() + 2).pow(2);
        let is_near = |pos: ChunkPos| is_first || chunks_from(&centers, pos) <= near;
        let is_seen = |p: Point| is_near(ChunkPos::containing(p));
        let (chunks, unloaded, changes) = self.tell_chunks(&sim.world, &centers, is_near, most);
        // That comes with how it was made, as it's mostly still the same.
        let here = ChunkPos::containing(sim.entities.me.player.pos);
        let land = sim.world.land.news(
            &mut self.land,
            chunks.iter().map(|chunk| chunk.pos),
            here,
            far.saturating_mul(SUMMARIES),
        );
        News {
            heard: 0,
            answers: Vec::new(),
            not_saved: None,
            finished: None,
            opened: None,
            names: None,
            sent_away: None,
            said: Vec::new(),
            loading: None,
            ticks_per_second: None,
            same: self.same.news(sim),
            death: self.death.news(&sim.entities.me.death),
            chest: self.chest.news(&chest),
            rooms: self.rooms.news(&sim.world.chunks.heated.rooms),
            here: self.here.news(&sim.entities.me.here),
            current: sim.entities.me.player.current(&sim.world),
            aurora: climate::aurora(sim.world.seed(), sim.time),
            animals: match roll {
                Some(roll) => Shown::New(self.roll.news(roll, here, is_seen)),
                None => Shown::Whole(sim.entities.animals.iter().filter(|a| is_seen(a.pos)).cloned().collect()),
            },
            flocks: sim.animals.flocks.clone(),
            noises,
            others: sim.looks(),
            theirs: self.tell_theirs(sim),
            centers,
            swung: sim.moved.swung(),
            chunks,
            unloaded,
            changes,
            land,
            skies: self.skies.news(&sim.world.skies, sim.time, sim.entities.me.player.pos),
            cover: self.cover.news(&sim.world.cover, sim.entities.me.player.pos, most),
        }
    }

    fn tell_theirs(&mut self, sim: &Sim) -> New<Vec<Theirs>> {
        let now = sim.waypoints_of_others();
        // They hardly ever change, so they aren't copied to find out.
        let told = self.theirs.as_ref().map(|told| told.iter().map(|w| (w.by.as_str(), &w.waypoint)));
        if told.is_some_and(|told| told.eq(now.iter().copied())) {
            return None;
        }
        let now: Vec<_> = now.into_iter().map(|(by, w)| Theirs { by: by.into(), waypoint: w.clone() }).collect();
        self.theirs = Some(now.clone());
        Some((now,))
    }

    /// The chunks that are new or changed, those that are gone, and where the former did.
    ///
    /// Only what's in the log counts as a change: it's what has to be drawn anew. So snow that's still falling on a chunk
    /// isn't told of right away, just like it isn't drawn.
    fn tell_chunks(
        &mut self,
        world: &World,
        centers: &[ChunkPos],
        // Others are loaded for what's in them, or for other players.
        is_near: impl Fn(ChunkPos) -> bool,
        most: usize,
    ) -> (Vec<ChunkNews>, Vec<ChunkPos>, Vec<Change>) {
        let looked = Some((world.turnover, centers.to_vec()));
        let is_same = self.looked == looked;
        let gone = self.chunks.keys().copied().filter(|pos| !world.chunks.is_loaded(pos) || !is_near(*pos));
        let unloaded: Vec<_> = if is_same { Vec::new() } else { gone.collect() };
        for pos in &unloaded {
            self.chunks.remove(pos);
        }
        let known = |change: &&Change| self.chunks.contains_key(&ChunkPos::of_block(change.at.x, change.at.z));
        let changes: Vec<_> = world.changes_for(&mut self.log).iter().filter(known).copied().collect();
        let changed: HashSet<_> = changes.iter().map(|c| ChunkPos::of_block(c.at.x, c.at.z)).collect();
        if is_same {
            let chunks = changed.into_iter().filter_map(|pos| world.tell_chunk(pos)).collect();
            return (chunks, unloaded, changes);
        }
        self.looked = looked;
        let (mut chunks, mut new) = (Vec::new(), Vec::new());
        for &pos in world.chunks.loaded().filter(|pos| is_near(**pos)) {
            let is_news = match self.chunks.get(&pos) {
                Some(&snowed) => changed.contains(&pos) || snowed != world.is_snowed(pos),
                // It would soon be told anew once it gets its grass and snow.
                None => world.is_snowed_if_ever(pos),
            };
            if is_news && self.chunks.contains_key(&pos) {
                chunks.push(pos);
            } else if is_news {
                new.push(pos);
            }
        }
        if new.len() > most {
            new.sort_by_rank(|pos| chunks_from(centers, *pos));
            new.truncate(most);
            self.looked = None;
        }
        chunks.extend(new);
        self.chunks.extend(chunks.iter().map(|pos| (*pos, world.is_snowed(*pos))));
        let chunks = chunks.into_iter().filter_map(|pos| world.tell_chunk(pos)).collect();
        (chunks, unloaded, changes)
    }
}

/// How many summaries of chunks to tell of in the time of a whole chunk: they're a lot shorter.
const SUMMARIES: usize = 4;
/// How exact a client elsewhere knows how long flames last, a part of a second, and how the player is, of 100.
const FLAME_STEPS: f32 = 8.0;
pub(crate) const VITALS_STEPS: f32 = 32.0;
/// The same for how long they haven't breathed, in seconds.
const BREATH_STEPS: f32 = 2.0;
/// The same for how much fuel is in an engine, in seconds.
const ENGINE_STEP: f32 = 30.0;

/// A number as exact as so many steps to one, and never less than it is: nobody who's alive has no health left.
pub(crate) fn part(v: f32, steps: f32) -> f32 {
    (v * steps).ceil() / steps
}

impl News {
    /// Leave out what isn't seen, for a client elsewhere, and what changes all the time though nobody sees it.
    pub(crate) fn thin(&mut self) {
        let same = &mut self.same;
        // Their flames no longer grow with this much left to burn.
        let burns = |left: f32, fades: f32| part(left.min(fades), FLAME_STEPS);
        for fuel in same.fires.iter_mut().flat_map(|fires| fires.0.values_mut()) {
            *fuel = burns(*fuel, FADES + 1.0);
        }
        for torch in same.torches.iter_mut().flat_map(|torches| torches.0.values_mut()) {
            torch.left = burns(torch.left, torches::FADES);
        }
        for laid in same.tables.iter_mut().flat_map(|tables| tables.0.values_mut()) {
            for candle in laid.0.iter_mut().flatten().filter_map(|thing| thing.candle.as_mut()) {
                candle.left = burns(candle.left, torches::FADES);
            }
        }
        for engine in same.engines.iter_mut().flat_map(|engines| engines.0.values_mut()) {
            engine.fuel = part(engine.fuel, 1.0 / ENGINE_STEP);
        }
        same.hands.iter_mut().for_each(|hands| hands.0.thin());
        same.drops.iter_mut().flat_map(|drops| &mut drops.0).for_each(|drop| drop.age = 0.0);
        same.player.iter_mut().for_each(|player| player.0.thin());
        if let Some((vitals,)) = &mut same.vitals {
            for v in [&mut vitals.warmth, &mut vitals.food] {
                *v = part(*v, VITALS_STEPS);
            }
            vitals.without_air = part(vitals.without_air, BREATH_STEPS);
        }
        self.others.iter_mut().for_each(Look::thin);
    }

    /// Bring a client's `seen` up to date.
    pub(crate) fn learn(self, seen: &mut Sim) {
        seen.world.trim_log();
        seen.world.land_news.add(self.land);
        seen.world.learn_land();
        for pos in self.unloaded {
            seen.world.forget_chunk(pos);
        }
        // Before any of them are back.
        seen.world.tell_of_chunks();
        for chunk in self.chunks {
            let pos = chunk.pos;
            if !seen.world.chunks.is_loaded(&pos) {
                // What's around it may have been drawn when it was here before, and it was different then.
                seen.world.log_change(IVec3::new(pos.x * SIZE + SIZE / 2, 0, pos.z * SIZE + SIZE / 2), true);
            }
            seen.world.learn_chunk(chunk);
        }
        seen.world.tell_of_chunks();
        for change in self.changes {
            seen.world.log_change(change.at, change.relit);
        }
        seen.world.chunks.tell_centers(self.centers);
        seen.tell_of_chunks();
        seen.entities.me.set_others(self.others.into_iter().map(Look::person));
        if let Some((theirs,)) = self.theirs {
            seen.theirs = theirs;
        }
        let before = seen.time;
        self.same.learn(seen);
        seen.entities.me.death = self.death.map_or(seen.entities.me.death, |new| new.0);
        let time = seen.time;
        seen.world.time = time;
        seen.world.skies.learn(self.skies, time);
        seen.world.cover.learn(self.cover);
        seen.drift_on(seen.time - before);
        if let Some((chest,)) = self.chest {
            seen.chests = chest.into_iter().collect();
        }
        // First, as the other says which of them the player is in.
        if let Some(rooms) = self.rooms {
            seen.world.chunks.heated.rooms = rooms.0;
        }
        if let Some((here,)) = self.here {
            seen.entities.me.here = here;
        }
        (seen.world.told_current, seen.world.told_aurora) = (self.current, self.aurora);
        (seen.entities.animals, seen.animals.flocks, seen.noises) =
            (self.animals.all().into(), self.flocks, self.noises);
        seen.moved.learn(self.swung);
    }
}

impl Sim {
    /// What a client knows before it's told anything.
    pub(crate) fn unknown(load_radius: i32) -> Self {
        let land = Arc::new(Land::told());
        let mut sim = Self::empty(World::seen(land, load_radius), Player::at(glam::Vec3::ZERO));
        // Not where the server has them, whatever it says.
        sim.entities.me.moves = u64::MAX;
        sim
    }
}
