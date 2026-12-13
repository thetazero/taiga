//! What a server tells a client after each tick, so that it knows as much of the world as it takes to draw and hear it:
//! what changed since the last time.

use crate::bees::Hive;
use crate::chunk::{Chunk, SIZE};
use crate::felled::Notch;
use crate::geese::Flock;
use crate::hash::{HashMap, HashSet};
use crate::heat::{Here, Rooms};
use crate::land::{LandNews, LandTold};
use crate::players::{Look, PlayerId, chunks_from};
use crate::structure::{Creak, FallingBlock};
use crate::water::{Flowing, Surface};
use crate::wind::Door;
use crate::world::Change;
use crate::{
    Animal, Block, Boat, Chest, ChunkPos, Drop, Hands, Inventory, Land, Line, Noise, Player, Sim, Sled, Sleep, Vitals,
    Walker, Waypoint, World, food, torches,
};
use glam::{IVec2, IVec3, Vec3};
use serde::{Deserialize, Serialize};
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

/// What a client is told of `Sim` as it is, under the same name.
macro_rules! same {
    ($($(#[$about:meta])* $field:ident: $kind:ty,)*) => {
        #[derive(Default, Serialize, Deserialize)]
        struct Same {
            $($(#[$about])* $field: New<$kind>,)*
        }

        #[derive(Default)]
        struct SameTold {
            $($field: Told<$kind>,)*
        }

        impl SameTold {
            fn news(&mut self, sim: &Sim) -> Same {
                Same { $($field: self.$field.news(&sim.$field),)* }
            }
        }

        #[cfg(test)]
        impl Same {
            fn parts(&self) -> Vec<(&'static str, Vec<u8>)> {
                let bytes = rmp_serde::to_vec(self).unwrap();
                let names = [$(stringify!($field)),*];
                debug_assert!(!bytes.is_empty());
                let one = |name: &'static str| {
                    $(if name == stringify!($field) {
                        let only = Same { $field: self.$field.clone(), ..Same::default() };
                        return (name, rmp_serde::to_vec(&only).unwrap(), self.$field.is_some());
                    })*
                    unreachable!()
                };
                names.map(one).into_iter().filter(|p| p.2).map(|p| (p.0, p.1)).collect()
            }
        }

        impl Same {
            fn learn(self, sim: &mut Sim) {
                $(if let Some((now,)) = self.$field {
                    sim.$field = now;
                })*
            }
        }
    };
}

same! {
    time: f64,
    id: PlayerId,
    moves: u64,
    player: Player,
    vitals: Vitals,
    since_hurt: f32,
    inventory: Inventory,
    hands: Hands,
    fires: HashMap<IVec3, f32>,
    blown: HashMap<IVec3, f32>,
    torches: HashMap<IVec3, torches::Placed>,
    crates: HashMap<IVec3, food::Stored>,
    open_chest: Option<IVec3>,
    sleds: Vec<Sled>,
    walkers: Vec<Walker>,
    hives: Vec<Hive>,
    line: Option<Line>,
    boats: Vec<Boat>,
    drops: Vec<Drop>,
    falling_blocks: Vec<FallingBlock>,
    creaks: Vec<Creak>,
    winters: u32,
    won: bool,
    #[serde(with = "crate::wire::death")]
    death: Option<&'static str>,
    sleep: Option<Sleep>,
    waypoints: Vec<Waypoint>,
    deaths: Vec<IVec2>,
}

/// A field of `Sim` that's new has to be told of too, unless clients needn't know it. Then it goes to the latter here.
const _: fn(Sim) = |sim| {
    let Sim {
        // Told in their own ways.
        world: _,
        heat: _,
        animals: _,
        noises: _,
        chests: _,
        others: _,
        moved: _,
        // As they are.
        time: _,
        id: _,
        moves: _,
        player: _,
        vitals: _,
        since_hurt: _,
        inventory: _,
        hands: _,
        fires: _,
        blown: _,
        torches: _,
        crates: _,
        open_chest: _,
        sleds: _,
        walkers: _,
        hives: _,
        line: _,
        boats: _,
        drops: _,
        falling_blocks: _,
        creaks: _,
        winters: _,
        won: _,
        death: _,
        sleep: _,
        waypoints: _,
        deaths: _,
        // Not at all.
        crops: _,
        searched: _,
        away: _,
        is_empty: _,
        goes_on: _,
        hurt_by: _,
        steps: _,
        held: _,
        doing: _,
        falling: _,
        left_at: _,
        last_fall: _,
        collapses: _,
        flows: _,
        stride: _,
        bed: _,
        treading: _,
        window: _,
        ticks: _,
    } = sim;
};

/// All that's drawn of a chunk, shared with the server if that's in the same place.
#[derive(Serialize, Deserialize)]
struct ChunkNews {
    pos: ChunkPos,
    #[serde(with = "crate::land::packed")]
    blocks: Arc<Chunk>,
    /// Whether it has the snow it should have.
    snowed: bool,
    buried: Option<Arc<HashMap<IVec3, u8>>>,
    fills: Option<Arc<HashMap<IVec3, u8>>>,
    notches: Vec<(IVec3, Notch)>,
    stripped: HashSet<IVec3>,
}

impl World {
    fn tell_chunk(&self, pos: ChunkPos) -> Option<ChunkNews> {
        let is_here = |p: &IVec3| ChunkPos::of_block(p.x, p.z) == pos;
        Some(ChunkNews {
            pos,
            blocks: self.chunks.get(&pos)?.clone(),
            snowed: self.is_snowed(pos),
            buried: self.buried.shared(&pos),
            fills: self.fills.shared(&pos),
            notches: self.notches.iter().filter(|(p, _)| is_here(p)).map(|(p, n)| (*p, *n)).collect(),
            stripped: self.forage.stripped.get(&pos).cloned().unwrap_or_default(),
        })
    }

    fn learn_chunk(&mut self, news: ChunkNews) {
        let pos = news.pos;
        self.forget_chunk(pos);
        self.chunks.insert(pos, news.blocks);
        // When its grass last grew is nothing to a client.
        self.grown.insert(pos, 0.0);
        if news.snowed {
            self.caught_up.insert(pos);
        }
        self.buried.share(pos, news.buried);
        self.fills.share(pos, news.fills);
        self.notches.extend(news.notches);
        self.forage.stripped.insert(pos, news.stripped);
    }

    fn forget_chunk(&mut self, pos: ChunkPos) {
        self.chunks.remove(&pos);
        self.grown.remove(&pos);
        self.caught_up.remove(&pos);
        self.buried.share(pos, None);
        self.fills.share(pos, None);
        self.notches.retain(|p, _| ChunkPos::of_block(p.x, p.z) != pos);
        self.forage.stripped.remove(&pos);
    }
}

/// Something a client asks that would be too much to always tell.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Question {
    /// How warm what's in each cell of a cube is, as in `Heat::seen`.
    Warmth(IVec3),
    /// How warm a cell is.
    Temperature(IVec3),
    /// How close to breaking the blocks of a chunk are.
    Stress(ChunkPos),
    /// The same of what the player is about to place.
    StressOfPlacing,
    /// All the water that moves.
    Surfaces,
    /// What the water in a cell does, or else in one of the two below.
    Flowing(IVec3),
    /// Where water can be heard running around the player, and how loud it is, 0 to 1.
    RunningWater,
    /// Where the player's bed is.
    Bed,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Answer {
    Warmth(IVec3, Option<Vec<Option<f32>>>),
    Temperature(f32),
    Stress(ChunkPos, HashMap<IVec3, f32>),
    StressOfPlacing(Vec<(IVec3, Block)>, f32),
    Surfaces(Vec<Surface>),
    Flowing(Option<Flowing>),
    RunningWater(Vec<(IVec3, f32)>),
    Bed(Option<IVec3>),
}

impl Sim {
    pub fn answer(&self, question: &Question) -> Answer {
        match *question {
            Question::Warmth(s) => Answer::Warmth(s, self.heat.seen(&self.world, &self.weather(), s)),
            Question::Temperature(p) => Answer::Temperature(self.temperature(p)),
            Question::Stress(pos) => Answer::Stress(pos, self.world.stresses(pos)),
            Question::StressOfPlacing => {
                let blocks = self.placing();
                let stress = if blocks.is_empty() { 0.0 } else { self.world.stress_with(&blocks) };
                Answer::StressOfPlacing(blocks, stress)
            }
            Question::Surfaces => Answer::Surfaces(self.world.surfaces().collect()),
            Question::Flowing(p) => {
                // Snow may lie on the ice.
                Answer::Flowing((0..3).find_map(|down| self.world.flowing(p - IVec3::Y * down)))
            }
            Question::RunningWater => Answer::RunningWater(self.world.running_water(self.player.pos)),
            Question::Bed => Answer::Bed(self.bed()),
        }
    }
}

#[derive(Serialize, Deserialize)]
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
    same: Same,
    /// What's in the open chest, if there's anything.
    chest: New<Option<(IVec3, Chest)>>,
    rooms: New<Rooms>,
    here: New<Here>,
    /// How fast the water goes where the player is.
    current: Vec3,
    /// These hardly ever stay the same.
    animals: Vec<Animal>,
    flocks: Vec<Flock>,
    noises: Vec<Noise>,
    /// Other players.
    others: Vec<Look>,
    /// Doors that the wind has swung.
    swung: Vec<(IVec3, Door)>,
    /// Where the middle of what's loaded is.
    centers: Vec<ChunkPos>,
    chunks: Vec<ChunkNews>,
    unloaded: Vec<ChunkPos>,
    changes: Vec<Change>,
    land: LandNews,
}

/// Tells a client the news. It knows what it told before.
#[derive(Default)]
pub struct Teller {
    same: SameTold,
    chest: Told<Option<(IVec3, Chest)>>,
    rooms: Told<Rooms>,
    here: Told<Here>,
    /// The chunks that the client has, and whether those had their snow.
    chunks: HashMap<ChunkPos, bool>,
    /// How much of the world's log of changes it was told.
    log: usize,
    land: LandTold,
}

impl Teller {
    /// Tell the client of the player whose turn it is. `noises` is what's been heard since the last time, and `most` is how
    /// many chunks it can be told of that it doesn't have yet.
    pub fn tell(&mut self, sim: &Sim, noises: Vec<Noise>, most: usize) -> News {
        let chest = sim.open_chest.and_then(|p| Some((p, sim.chests.get(&p)?.clone())));
        // None are loaded before the world has run.
        let is_first = sim.world.centers.is_empty();
        let centers = if is_first { Vec::new() } else { vec![ChunkPos::containing(sim.player.pos)] };
        let near = (sim.world.load_radius() + 2).pow(2);
        let is_near = |pos: ChunkPos| is_first || chunks_from(&centers, pos) <= near;
        let is_seen = |p: Vec3| is_near(ChunkPos::containing(p));
        // First, or what a client learns of a chunk could be older than its land.
        let land = sim.world.land.news(&mut self.land, most);
        let (chunks, unloaded, changes) = self.tell_chunks(&sim.world, &centers, is_near, most);
        News {
            heard: 0,
            answers: Vec::new(),
            not_saved: None,
            finished: None,
            opened: None,
            same: self.same.news(sim),
            chest: self.chest.news(&chest),
            rooms: self.rooms.news(sim.heat.shared_rooms()),
            here: self.here.news(&sim.heat.here),
            current: sim.player.current(&sim.world),
            animals: sim.animals.all.iter().filter(|a| is_seen(a.pos)).cloned().collect(),
            flocks: sim.animals.flocks.clone(),
            noises,
            others: sim.looks(),
            centers,
            swung: sim.moved.swung(),
            chunks,
            unloaded,
            changes,
            land,
        }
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
        let unloaded: Vec<_> =
            self.chunks.keys().copied().filter(|pos| !world.chunks.contains_key(pos) || !is_near(*pos)).collect();
        for pos in &unloaded {
            self.chunks.remove(pos);
        }
        let known = |change: &&Change| self.chunks.contains_key(&ChunkPos::of_block(change.at.x, change.at.z));
        let changes: Vec<_> = world.log()[self.log..].iter().filter(known).copied().collect();
        self.log = world.log().len();
        let changed: HashSet<_> = changes.iter().map(|c| ChunkPos::of_block(c.at.x, c.at.z)).collect();
        let (mut chunks, mut new) = (Vec::new(), Vec::new());
        for &pos in world.chunks.keys().filter(|pos| is_near(**pos)) {
            let is_news = match self.chunks.get(&pos) {
                Some(&snowed) => changed.contains(&pos) || snowed != world.is_snowed(pos),
                // It would soon be told anew once it gets its grass and snow.
                None => world.is_grown(pos) && world.is_snowed_if_ever(pos),
            };
            if is_news && self.chunks.contains_key(&pos) {
                chunks.push(pos);
            } else if is_news {
                new.push(pos);
            }
        }
        if new.len() > most {
            new.sort_unstable_by_key(|pos| (chunks_from(centers, *pos), pos.x, pos.z));
            new.truncate(most);
        }
        chunks.extend(new);
        self.chunks.extend(chunks.iter().map(|pos| (*pos, world.is_snowed(*pos))));
        let chunks = chunks.into_iter().filter_map(|pos| world.tell_chunk(pos)).collect();
        (chunks, unloaded, changes)
    }
}

#[cfg(test)]
impl News {
    /// What it's made of, in bytes, to find out what takes the most.
    pub(crate) fn parts(&self) -> Vec<(&'static str, Vec<u8>)> {
        fn bytes(part: &impl Serialize) -> Vec<u8> {
            rmp_serde::to_vec(part).unwrap()
        }
        let mut parts = self.same.parts();
        parts.extend([
            ("answers", bytes(&self.answers)),
            ("chest", bytes(&self.chest)),
            ("rooms", bytes(&self.rooms)),
            ("here", bytes(&self.here)),
            ("animals", bytes(&self.animals)),
            ("flocks", bytes(&self.flocks)),
            ("noises", bytes(&self.noises)),
            ("others", bytes(&self.others)),
            ("swung", bytes(&self.swung)),
            ("chunks", bytes(&self.chunks)),
            ("unloaded", bytes(&self.unloaded)),
            ("changes", bytes(&self.changes)),
            ("land", bytes(&self.land)),
            ("rest", bytes(&(self.heard, self.current, &self.centers))),
        ]);
        parts
    }
}

impl News {
    /// Leave out what isn't seen, for a client elsewhere.
    pub(crate) fn thin(&mut self) {
        let geese = self.flocks.iter_mut().flat_map(|flock| &mut flock.geese);
        self.animals.iter_mut().chain(geese).for_each(|animal| *animal = animal.shown());
    }

    /// Bring a client's `seen` up to date.
    pub(crate) fn learn(self, seen: &mut Sim) {
        seen.world.land.learn(self.land);
        for pos in self.unloaded {
            seen.world.forget_chunk(pos);
        }
        for chunk in self.chunks {
            let pos = chunk.pos;
            if !seen.world.chunks.contains_key(&pos) {
                // What's around it may have been drawn when it was here before, and it was different then.
                seen.world.log_change(IVec3::new(pos.x * SIZE + SIZE / 2, 0, pos.z * SIZE + SIZE / 2), true);
            }
            seen.world.learn_chunk(chunk);
        }
        for change in self.changes {
            seen.world.log_change(change.at, change.relit);
        }
        seen.world.centers = self.centers;
        seen.others = self.others.into_iter().map(Look::person).collect();
        self.same.learn(seen);
        seen.world.time = seen.time;
        if let Some((chest,)) = self.chest {
            seen.chests = chest.into_iter().collect();
        }
        seen.heat.learn(self.rooms.map(|new| new.0), self.here.map(|new| new.0));
        seen.world.told_current = self.current;
        (seen.animals.all, seen.animals.flocks, seen.noises) = (self.animals, self.flocks, self.noises);
        seen.moved.learn(self.swung);
    }
}

impl Sim {
    /// What a client knows before it's told anything: whose land it is.
    pub(crate) fn unknown(seed: u32, load_radius: i32) -> Self {
        let land = Arc::new(Land::new(seed));
        let mut sim = Self::empty(World::seen(land, load_radius), Player::at(glam::Vec3::ZERO));
        // Not where the server has them, whatever it says.
        sim.moves = u64::MAX;
        sim
    }
}
