//! Saving: what a saved world is made of. `store` has the file it's in.
//!
//! A world is its `State`, and a `Chunk` for each chunk there is, whole. A world that's played only has the chunks in memory
//! that someone is near, and reads others from its file once they're needed: see `Shelf`. For what someone only sees from afar,
//! there's a `Far` for each chunk, which is always written along with it. Each is MessagePack with the names of its fields,
//! compressed, so saves go on working when the game changes:
//!
//! - A field that's new has its default when an older save is loaded, and one that's gone is ignored. So add and remove
//!   them as needed, but never change what one means, or its type: add another instead.
//! - Blocks, items and the like are saved by their names. What's no longer in the game is left out when it's loaded.
//! - What takes more than that gets a new `VERSION`. Either saves of the one before are changed to it as they're loaded, or
//!   `OLDEST` goes up too.

mod format;

pub use format::*;

use crate::air::{self, Frame};
use crate::animals::{Animal, Kind};
use crate::boats::{Dragged, Hull, WIDEST};
use crate::character::checked_name;
use crate::chests::CHEST_SLOTS;
use crate::chunk::{HEIGHT, SIZE, in_chunk};
use crate::chunk_manager::{Packed, Stored as Kept};
use crate::climate::{Forced, YEAR};
use crate::cover;
use crate::currents;
use crate::food::{self, Hung};
use crate::generate::Species;
use crate::hash::HashSet;
use crate::heat;
use crate::ice::Melting;
use crate::kills::{Grip, Kill};
use crate::lairs::Lair;
use crate::land::Surveyed;
use crate::overview::share;
use crate::places::{PlaceSet, Places};
use crate::plants::Growth;
use crate::saplings::{self, Stage};
use crate::skies::{self, Skies};
use crate::sleds::{Puller, SledKind};
use crate::snow::is_work;
use crate::store::{Shelf, tell_left_out};
use crate::torches::{Placed, TorchKind};
use crate::torus::{settle, settle_chunk};
use crate::trains::{Link, Motor};
use crate::vitals::death_named;
use crate::water::{FULL, around_block, dry_under_water, kept, sixteenths};
use crate::wood::Wood;
use crate::world::{Restored, START};
use crate::{
    Block, ChunkPos, Inventory, Item, Land, Line, Person, Player, PlayerId, Rules, Sim, Sown, World, tables, young,
};
use glam::{DVec3, IVec3, Vec3};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// Of saves that older versions of the game can't make sense of. New fields, blocks and so on don't need a new one.
const VERSION: u32 = 6;
/// The oldest that can still be loaded.
const OLDEST: u32 = 6;
/// The same for a schematic, which has no chunks in it.
const OLDEST_SCHEMATIC: u32 = 4;

/// All of a saved world.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Save {
    pub state: State,
    /// By where they are in the middle of the world: see `torus`.
    pub chunks: BTreeMap<(i32, i32), Chunk>,
    /// Of the past year, in any order. Like the next two, it's empty if the world was never played since that's saved.
    pub air: Vec<SavedAir>,
    pub weather: SavedWeather,
    pub cover: SavedCover,
    /// A `SavedSquare` for each of the squares that regions are in, as `to_bytes` has it. There are none until those are set
    /// up. See `regions::squares`.
    pub squares: Squares,
}

/// By the number of the square.
pub(crate) type Squares = BTreeMap<u32, Arc<[u8]>>;

/// Whether this version of the game can load what was saved as that one.
pub(crate) fn check_version(version: u32) -> Result<(), String> {
    check_since(version, OLDEST)
}

fn check_since(version: u32, oldest: u32) -> Result<(), String> {
    if version < oldest {
        Err("it's of an older version of the game, which this one can't open".into())
    } else if version > VERSION {
        Err("it's of a newer version of the game".into())
    } else {
        Ok(())
    }
}

impl Save {
    /// Have it be another time, before or after. The weather is that of a new world then, and land gets the snow and ice of
    /// it once it's loaded: if it's later, as if nobody had been there meanwhile, or else as if a year had gone by.
    pub fn set_time(&mut self, time: f64) {
        let state = &mut self.state;
        (self.air, self.weather, self.cover) = Default::default();
        let caught_up: HashSet<_> = std::mem::take(&mut state.caught_up).into_iter().collect();
        for (pos, chunk) in &mut self.chunks {
            let snowed = if caught_up.contains(pos) { Some(state.caught_up_at) } else { chunk.snowed };
            chunk.snowed = snowed.map(|at| if at > time { time - YEAR } else { at });
            chunk.trees_at = chunk.trees_at.map(|at| at.min(saplings::steps(time)));
        }
        state.melting.iter_mut().for_each(|ice| ice.until = ice.until.min(time));
        state.time = time;
    }
}

/// What's to be written for a save, as of the moment it was taken. Taking one is quick: all that's slow is left to `write`.
pub struct Snapshot {
    /// Whether nothing else is to be left in the file, as it's of another world, or new.
    pub(crate) anew: bool,
    /// Then, the file of the world until now, which has its chunks that aren't in memory.
    pub(crate) rest: Option<Arc<Shelf>>,
    pub(crate) state: State,
    chunks: Vec<(ChunkPos, Parts)>,
    /// The air of steps that are new.
    air: Vec<(i64, Arc<Frame>)>,
    pub(crate) weather: SavedWeather,
    /// If it's time to save that again.
    pub(crate) cover: Option<SavedCover>,
    /// The squares that changed.
    pub(crate) squares: Squares,
}

impl Snapshot {
    /// The chunks that changed, and what they look like from afar.
    pub(crate) fn chunks(&self) -> impl Iterator<Item = ((i32, i32), Chunk, Far)> {
        self.chunks.iter().map(|(pos, parts)| ((pos.x, pos.z), parts.chunk(), parts.far(*pos)))
    }

    pub(crate) fn air(&self) -> impl Iterator<Item = SavedAir> {
        self.air.iter().map(|(step, frame)| SavedAir { step: *step, packed: frame.to_bytes() })
    }

    /// How many of those there are.
    pub fn chunks_to_write(&self) -> usize {
        self.chunks.len()
    }
}

/// What a `Chunk` is made from, shared with the world.
struct Parts {
    blocks: crate::chunk_manager::Stored,
    snowed: Option<f64>,
    waters: Option<Arc<Vec<heat::Water>>>,
    buried: Option<Arc<Places<IVec3, u8>>>,
    fills: Option<Arc<Places<IVec3, u8>>>,
    borders: Option<Arc<currents::Borders>>,
    currents: Option<Arc<currents::Within>>,
    stripped: Option<Arc<PlaceSet<IVec3>>>,
    growing: Option<Arc<Vec<saplings::Growing>>>,
    tended: Option<i64>,
    dens: Vec<Vec<IVec3>>,
    /// What it looks like from afar, unless it changed since that was last looked at.
    surveyed: Option<Surveyed>,
}

/// Where a block is in its chunk, as one number. Those up to a height of 256 are as they were when the world was that high.
pub(crate) fn within(p: IVec3) -> u32 {
    let (x, z) = in_chunk(p.x, p.z);
    ((p.y >> 8 << 16) | (x << 12) | (z << 8) | (p.y & 255)) as u32
}

/// The block that `within` is about.
pub(crate) fn out_of(pos: ChunkPos, at: u32) -> IVec3 {
    let at = at as i32;
    IVec3::new(pos.x * SIZE + (at >> 12 & 15), (at >> 16 << 8) | (at & 255), pos.z * SIZE + (at >> 8 & 15))
}

/// Where chunks are when they're loaded.
fn wrapped(p: IVec3) -> IVec3 {
    IVec3::new(settle(p.x), p.y, settle(p.z))
}

impl Parts {
    fn far(&self, pos: ChunkPos) -> Far {
        let trees = || self.growing.iter().flat_map(|all| all.iter()).filter_map(saplings::Growing::tree).collect();
        let anew = || Surveyed::new(pos, &self.blocks.chunk(), trees(), self.dens.clone());
        self.surveyed.as_ref().map_or_else(|| anew().saved(), Surveyed::saved)
    }

    fn chunk(&self) -> Chunk {
        fn sorted<V: Copy>(map: &Option<Arc<Places<IVec3, V>>>) -> Vec<(u32, V)> {
            let mut all: Vec<_> = map.iter().flat_map(|m| m.iter()).map(|(p, v)| (within(*p), *v)).collect();
            all.sort_unstable_by_key(|v| v.0);
            all
        }
        let mut chunk = Chunk { snowed: self.snowed, soaks: true, ..Chunk::default() };
        (chunk.blocks, chunk.lakes) = self.blocks.to_saved();
        for run in self.waters.iter().flat_map(|w| w.chunk_by(|a, b| a == b)) {
            let heat::Water { top, bottom, ice, warm } = run[0];
            chunk.waters.push(Water { columns: run.len() as u16, top, bottom, ice, warm });
        }
        chunk.buried = sorted(&self.buried);
        chunk.fills = sorted(&self.fills);
        chunk.currents = self.currents.as_deref().cloned().unwrap_or_default();
        let borders = (0..).zip(self.borders.iter().flat_map(|b| b.iter()));
        let numbered = borders.flat_map(|(side, all)| all.iter().map(move |c| (side, c)));
        let saved =
            |(side, c): (u8, &currents::Crossing)| Crossing { side, along: c.along as u8, y: c.y, flow: c.flow };
        chunk.borders = numbered.map(saved).collect();
        chunk.stripped = self.stripped.iter().flat_map(|s| s.iter()).map(|p| within(*p)).collect();
        chunk.stripped.sort_unstable();
        let growing = self.growing.iter().flat_map(|g| g.iter()).map(|g| Growing {
            ground: within(g.ground),
            species: g.species.grown_name().into(),
            stage: g.stage as u8,
            age: g.age,
            height: g.height,
            most: g.most,
        });
        chunk.growing = growing.collect();
        chunk.growing.sort_by_key(|g| g.ground);
        chunk.trees_at = self.tended;
        chunk.dens = self.dens.clone();
        chunk
    }
}

impl World {
    /// What's to be saved of a chunk, if it's in memory.
    fn parts(&self, pos: ChunkPos) -> Option<Parts> {
        Some(Parts {
            blocks: self.chunks.share(&pos)?,
            snowed: self.snowed.get(&pos).copied(),
            waters: self.waters.shared(&pos),
            buried: self.buried.shared(&pos),
            fills: self.fills.shared(&pos),
            borders: self.borders.shared(&pos),
            currents: self.currents.shared(&pos),
            stripped: self.forage.stripped.shared(&pos),
            growing: self.growing.shared(&pos),
            tended: self.tended.get(&pos).copied(),
            dens: self.land.dens_in(pos),
            surveyed: self.land.surveyed(pos).filter(|_| !self.is_unsurveyed(&pos)),
        })
    }

    /// The chunks that are to be saved, by what changed there.
    pub(crate) fn unsaved(&mut self) -> [&mut HashSet<ChunkPos>; 10] {
        [
            self.chunks.unsaved(),
            self.snowed.dirty(),
            self.waters.dirty(),
            self.buried.dirty(),
            self.fills.dirty(),
            self.borders.dirty(),
            self.currents.dirty(),
            self.forage.stripped.dirty(),
            self.growing.dirty(),
            self.tended.dirty(),
        ]
    }

    /// All of those, as they're about to be saved.
    fn take_dirty(&mut self) -> HashSet<ChunkPos> {
        self.unsaved().into_iter().flat_map(std::mem::take).collect()
    }
}

impl World {
    fn saved_weather(&self) -> SavedWeather {
        let Some(kept) = self.skies.kept() else { return SavedWeather::default() };
        let conjured =
            kept.conjured().iter().map(|c| Conjured { name: c.name.into(), at: c.at, since: c.since, eased: c.eased });
        SavedWeather { states: kept.states().iter().map(|s| s.to_bytes()).collect(), conjured: conjured.collect() }
    }

    /// Have the weather, and the snow and ice all over the world, go on as they were saved, if they were.
    fn load_weather(&mut self, save: &Save) {
        let frames = save.air.iter().filter_map(|air| Some((air.step, Frame::from_bytes(&air.packed)?))).collect();
        let states: Option<Vec<_>> = save.weather.states.iter().map(|state| air::State::from_bytes(state)).collect();
        let conjured = save.weather.conjured.iter().filter_map(|c| {
            let name = Forced::NAMES.into_iter().find(|name| *name == c.name)?;
            Some(skies::Conjured { name, at: c.at, since: c.since, eased: c.eased })
        });
        if let Some(states) = states.and_then(|states| states.try_into().ok())
            && let Some(kept) = skies::Kept::saved(self.seed(), save.state.time, frames, states, conjured.collect())
        {
            self.skies = Skies::Kept(Box::new(kept));
        }
        if let Some(kept) = cover::Kept::of_numbers(&save.cover.until, &save.cover.numbers) {
            self.cover = kept.cover();
            self.covering = Some(kept);
        }
    }
}

fn batches(pile: &food::Pile) -> Vec<Batch> {
    pile.batches().iter().map(|b| Batch { rot: b.rot, count: b.count }).collect()
}

fn stored(s: &food::Stored) -> Stored {
    Stored {
        item: s.item.name().into(),
        batches: batches(&s.pile),
        room: s.room,
        worn: s.worn.clone(),
        smoked: s.smoked,
        dried: s.dried,
        ground: s.ground,
        hung_under_roof: s.hung.map(|h| h == Hung::UnderRoof),
        charcoal: s.charcoal,
        temperature: s.temperature,
        from_ore: s.from_ore,
    }
}

fn slots(inventory: &Inventory) -> Slots {
    let food = |(item, b): (Item, food::Batch)| OldFood { item: item.name().into(), rot: b.rot, count: b.count };
    let filled = inventory.slots().iter().zip(inventory.worn()).enumerate().filter_map(|(slot, (s, &worn))| {
        let (item, count) = (*s)?;
        Some(Slot { slot: slot as u32, item: item.name().into(), count, worn, bait: inventory.bait(slot).map(food) })
    });
    Slots { slots: filled.collect(), old: inventory.old_food().map(food).collect() }
}

fn life(life: young::Life) -> Life {
    let young::Life { age, id, mother, tame, milk, shorn, saddled, hearts, sated } = life;
    Life { age, id, mother, tame, milk, shorn, saddled, hearts, sated }
}

/// Nothing is left of those that were eaten.
fn animals(all: &[Animal], names: &BTreeMap<u32, String>) -> Vec<SavedAnimal> {
    let left: Vec<_> = all.iter().filter(|a| !a.eaten).collect();
    let kill = |kill: Kill| {
        let animal = left.iter().position(|a| a.tag == kill.tag && a.is_dead())? as u32;
        Some(SavedKill { animal, grip: kill.grip.name().into() })
    };
    let saved = left.iter().map(|a| SavedAnimal {
        kind: a.kind.name().into(),
        pos: a.pos.into(),
        yaw: a.yaw,
        health: a.health,
        food: a.food,
        hibernating: a.hibernating,
        asleep: a.asleep,
        bed: a.bed,
        life: life(a.life),
        name: names.get(&a.life.id).cloned().unwrap_or_default(),
        carries: a.carries.map(|b| b.name().into()),
        dead_for: a.dead_for,
        cut: a.cut,
        kill: a.kill.and_then(kill),
        lair: a.lair.map(|l| l.middle().into()),
        herd: a.herd,
    });
    saved.collect()
}

impl Sim {
    /// All but the chunks.
    pub(crate) fn state(&self) -> State {
        let mut drops = Vec::new();
        let dropped = |item: Item, b: food::Batch, pos: DVec3| Dropped {
            item: item.name().into(),
            rot: b.rot,
            count: b.count,
            pos,
            ..Dropped::default()
        };
        let mut saved = |p: &Person| {
            let (guest, inventory) = guest(p);
            drops.extend(inventory.spilled().iter().map(|&(item, b)| dropped(item, b, guest.pos)));
            guest
        };
        let me = saved(&self.as_person());
        let mut guests: Vec<_> = self.others.iter().chain(&self.away).map(saved).collect();
        guests.sort_by_key(|g| g.id);
        drops.extend(self.drops.iter().map(|d| Dropped {
            age: d.age.max(0.0),
            worn: d.worn,
            points: d.points.filter(|_| !d.flying),
            ..dropped(d.item, d.batch, d.pos.into())
        }));
        // What blocks that are falling will give. Leaves may give no sticks.
        let falling = self.falling_blocks.iter().flat_map(|f| f.gives.iter().map(move |g| (f.middle(), g)));
        drops.extend(falling.filter(|(_, (_, b))| b.count > 0).map(|(p, &(item, b))| dropped(item, b, p.into())));

        let ecology = &self.animals.ecology;
        let roamers = ecology.dragons.iter().map(roamer).collect();
        // Those on their way are there.
        let mut all = self.animals.all.clone();
        for flock in &self.animals.flocks {
            if let Some(pos) = flock.goal {
                all.extend(flock.geese.iter().cloned().map(|mut goose| {
                    goose.pos = pos;
                    goose
                }));
            }
        }
        let world = &self.world;
        let lairs = world.land.known_lairs();
        // The rest have when that was in `Chunk::snowed`.
        let caught_up = world.caught_up.iter().filter(|pos| world.chunks.has(pos));
        let caught_up = caught_up.map(|pos| settle_chunk(*pos)).map(|pos| (pos.x, pos.z)).collect();
        State {
            version: VERSION,
            seed: world.seed(),
            hardcore: self.rules.hardcore,
            cheats: self.rules.cheats,
            time: self.time,
            chair: self.player.chair,
            rides: self.player.rides,
            start: Some(world.start),
            ecology_time: ecology.time,
            fires: self.fires.iter().map(|(&at, &fuel)| Fire { at, fuel }).collect(),
            engines: self.engines.iter().map(|(&at, e)| Engine { at, way: e.way, fuel: e.fuel }).collect(),
            torches: self
                .torches
                .iter()
                .map(|(&at, t)| Torch { at, kind: t.kind.name().into(), left: t.left, lit: t.lit })
                .collect(),
            crops: self
                .crops
                .iter()
                .map(|(&at, c)| Crop {
                    at,
                    sown: c.sown.name().into(),
                    grown: c.growth.grown,
                    chill: c.growth.chill,
                    indoors: c.indoors,
                    dark: c.sky.is_none(),
                    shade: c.sky.map_or(0.0, |sky| 1.0 - sky),
                    ground: c.ground.map(|b| b.name().into()),
                })
                .collect(),
            crates: self.crates.iter().map(|(&at, s)| Crate { at, stored: stored(s) }).collect(),
            chests: self.chests.iter().map(|(&at, c)| Chest { at, items: slots(&c.items), room: c.room }).collect(),
            tables: self
                .tables
                .iter()
                .flat_map(|(&at, laid)| {
                    laid.0.iter().enumerate().filter_map(move |(slot, thing)| {
                        let tables::Thing { stored: s, candle } = thing.as_ref()?;
                        let (left, lit) = (candle.map(|c| c.left), candle.is_some_and(|c| c.lit));
                        Some(Laid { at, slot: slot as u32, stored: stored(s), left, lit })
                    })
                })
                .collect(),
            signs: self.signs.iter().map(|(&at, text)| Written { at, text: text.clone() }).collect(),
            sleds: self
                .sleds
                .iter()
                .map(|s| Sled {
                    pos: s.pos.into(),
                    yaw: s.yaw,
                    kind: Some(s.item().name().into()),
                    coupled: s.links.map(|link| link == Link::Coupled).into(),
                    fuel: s.motor.map(|motor| motor.fuel),
                    rolling: s.rolling,
                    // Others come back later, with nothing in their hands.
                    pulled: s.pulled == Some(Puller::Player(self.id)),
                    puller: if let Some(Puller::Animal(id)) = s.pulled { id } else { 0 },
                    ridden: s.rider == Some(self.id),
                    crates: s.crates.iter().map(|c| c.as_ref().map(loaded)).collect(),
                })
                .collect(),
            boats: self.boats.iter().map(|b| boat(b, self.id)).collect(),
            drops,
            heat: (self.heat.saved())
                .map(|(section, t, extra)| Heat { section, temperatures: t.to_vec(), extra })
                .collect(),
            smoke: self.heat.saved_smoke().map(|(room, smoky, amount)| Smoke { room, smoky, amount }).collect(),
            animals: animals(&all, &self.names),
            roamers,
            all_dragons: ecology.has_dragons,
            lairs: lairs.map(|all| all.iter().map(|l| SavedLair { at: l.at, age: l.age }).collect()),
            numbers: self.saved_numbers(),
            burrows: self
                .animals
                .burrows
                .iter()
                .map(|b| Burrow {
                    kind: b.kind.name().into(),
                    way: b.way.clone(),
                    cave: Some(b.cave),
                    tunnel: b.tunnel,
                })
                .collect(),
            lodges: ecology
                .lodges
                .all
                .iter()
                .map(|l| Lodge {
                    middle: l.middle,
                    out: l.out,
                    eaten: Some(l.eaten),
                    unfinished: l.unfinished,
                    left: l.left,
                    ..Lodge::default()
                })
                .collect(),
            nests: ecology
                .nests
                .iter()
                .map(|n| Nest {
                    kind: n.kind.name().into(),
                    mother: n.mother,
                    pos: n.pos.into(),
                    y: n.place.map(|p| p.y),
                    built: n.built,
                    clutch: n.eggs.iter().map(|e| Egg { warmed: e.warmed, cold: e.cold, tame: e.tame }).collect(),
                })
                .collect(),
            hives: self
                .hives
                .iter()
                .map(|h| Hive {
                    place: h.place,
                    side: h.side,
                    honey: h.honey,
                    bees: h.bees,
                    gone: h.gone,
                    flowers: h.flowers,
                })
                .collect(),
            melting: world.melting.iter().map(|(&at, m)| Ice { at, heat: m.heat, until: m.until }).collect(),
            caught_up,
            caught_up_at: world.time,
            guests,
            ..State::of(me)
        }
    }

    /// All of it. That's a lot for a big world, as it has all of the chunks at once.
    pub fn save(&self) -> Save {
        let shelf = self.world.chunks.shelf();
        let mut chunks = shelf.map(|shelf| shelf.all().expect("the world's file can be read")).unwrap_or_default();
        // They're newer than those.
        chunks.extend(self.world.chunks.in_memory().filter_map(|&pos| {
            let parts = self.world.parts(pos)?;
            let pos = settle_chunk(pos);
            Some(((pos.x, pos.z), parts.chunk()))
        }));
        let world = &self.world;
        let air = world.skies.kept().into_iter().flat_map(|kept| kept.frames());
        let (until, numbers) = world.covering.as_ref().map(cover::Kept::numbers).unwrap_or_default();
        Save {
            state: self.state(),
            chunks,
            air: air.map(|(step, frame)| SavedAir { step, packed: frame.to_bytes() }).collect(),
            weather: world.saved_weather(),
            cover: SavedCover { until, numbers },
            squares: self.populations.all_squares(shelf),
        }
    }

    /// What changed since the last one, or everything that's in memory: once it can't be known what the last ones wrote.
    pub fn snapshot(&mut self, everything: bool) -> Snapshot {
        self.finish_step();
        let mut dirty = self.world.take_dirty();
        if everything {
            dirty.extend(self.world.chunks.in_memory());
        }
        self.world.saving.extend(&dirty);
        let air = self.world.skies.kept_mut().map(|kept| kept.take_unsaved(everything)).unwrap_or_default();
        let cover = self.world.covering.as_mut().and_then(|covering| covering.take_unsaved(everything));
        let cover = cover.map(|(until, numbers)| SavedCover { until, numbers });
        let squares = self.populations.take_squares();
        let world = &self.world;
        let chunks = dirty.into_iter().filter_map(|pos| Some((settle_chunk(pos), world.parts(pos)?))).collect();
        let (state, weather) = (self.state(), world.saved_weather());
        Snapshot { anew: false, rest: None, chunks, state, air, weather, cover, squares }
    }

    pub fn load(save: &Save, load_radius: i32) -> Result<Self, String> {
        Self::load_on(save, load_radius, None)
    }

    /// The same, where what isn't there yet is like that.
    pub(crate) fn load_on(save: &Save, load_radius: i32, land: Option<Arc<Land>>) -> Result<Self, String> {
        let (mut sim, unclear) = Self::load_noting(save, load_radius, land, None)?;
        sim.prepare_here();
        unclear.iter().for_each(|what| tell_left_out(what));
        Ok(sim)
    }

    /// Have what's in a schematic be here, where it is in that. Returns what's no longer in the game, and is left out.
    pub(crate) fn load_things(&mut self, things: &State) -> Result<Vec<String>, String> {
        check_since(things.version, OLDEST_SCHEMATIC)?;
        let mut unclear = Vec::new();
        self.load_state(things, &mut unclear);
        Ok(unclear)
    }

    /// The player is yet to arrive. Also returns what's in it that's no longer in the game, and is left out. The chunks that
    /// the save doesn't have may be on a `shelf`.
    pub(crate) fn load_noting(
        save: &Save,
        load_radius: i32,
        land: Option<Arc<Land>>,
        shelf: Option<Arc<Shelf>>,
    ) -> Result<(Self, Vec<String>), String> {
        let state = &save.state;
        check_version(state.version)?;
        if land.as_ref().is_some_and(|l| l.seed() != state.seed) {
            return Err("the land has another seed".into());
        }
        let land = land.unwrap_or_else(|| Arc::new(Land::new(state.seed)));
        if let Some(lairs) = &state.lairs {
            land.have_lairs(lairs.iter().map(|l| Lair { at: l.at, age: l.age }).collect());
        }
        let mut sim = Self::empty(World::on_land(land, load_radius), Player::at(state.pos));
        if let Some(shelf) = shelf {
            sim.world.chunks.keep_on(shelf.clone());
            sim.world.chunks.atlas.read(shelf);
        }
        let mut unclear = Vec::new();
        sim.load_state(state, &mut unclear);
        sim.world.load_weather(save);
        sim.populations.have_squares(save.squares.clone());
        sim.load_chunks(save, &mut unclear);
        sim.loaded();
        Ok((sim, unclear))
    }

    /// Once everything has been loaded.
    fn loaded(&mut self) {
        self.world.time = self.time;
        self.clear_cursor();
        self.keep_loaded();
        self.world.survey(usize::MAX);
        // Not all land of some in older saves was made yet, so they aren't whole.
        let exists = |l: &crate::lodges::Lodge| l.chunks().all(|pos| self.world.exists(pos));
        self.animals.ecology.lodges.all.retain(exists);
        // What's as it was saved took nothing's place just now.
        self.world.broken.clear();
        self.world.beds_gone.clear();
        self.lose_missing_beds();
        self.arriving = true;
        self.world.chunks.pack(usize::MAX);
    }

    fn load_life(&mut self, saved: &Life) -> young::Life {
        let Life { age, id, mother, tame, milk, shorn, saddled, hearts, sated } = *saved;
        let life = young::Life { age, id, mother, tame, milk, shorn, saddled, hearts, sated };
        let last = &mut self.animals.ecology.last_id;
        *last = life.id.max(life.mother).max(*last);
        life
    }

    fn load_state(&mut self, state: &State, unclear: &mut Vec<String>) {
        self.rules = Rules { cheats: state.cheats, hardcore: state.hardcore };
        self.time = state.time;
        self.trade(&mut unguest(&state.me(), unclear));
        (self.player.chair, self.player.rides) = (state.chair, state.rides);
        self.player.seated = state.chair.is_some() || state.rides.is_some();
        self.world.start = state.start.unwrap_or(START);
        self.away = state.guests.iter().map(|g| unguest(g, unclear)).collect();
        self.fires.extend(state.fires.iter().map(|f| (f.at, f.fuel)));
        self.engines.extend(state.engines.iter().map(|e| (e.at, crate::engines::Engine::new(e.way, e.fuel))));
        for t in &state.torches {
            let Some(kind) = known(TorchKind::named(&t.kind), &t.kind, unclear) else { continue };
            self.torches.insert(t.at, Placed { kind, left: t.left, lit: t.lit });
        }
        for c in &state.crops {
            let Some(sown) = known(Sown::named(&c.sown), &c.sown, unclear) else { continue };
            let sky = (!c.dark).then_some(1.0 - c.shade);
            let growth = Growth { grown: c.grown, chill: c.chill };
            let ground = c.ground.as_ref().and_then(|name| known(Block::named(name), name, unclear));
            let crop = crate::Crop { sown, growth, indoors: c.indoors, sky, ground };
            self.crops.insert(c.at, crop);
        }
        for c in &state.crates {
            self.crates.extend(unstored(&c.stored, unclear).map(|stored| (c.at, stored)));
        }
        for c in &state.chests {
            let mut chest = crate::Chest { room: c.room, ..Default::default() };
            fill(&mut chest.items, &c.items, CHEST_SLOTS, unclear);
            self.chests.insert(c.at, chest);
        }
        for l in &state.tables {
            let Some(stored) = unstored(&l.stored, unclear) else { continue };
            let candle = stored.item.torch().zip(l.left).map(|((kind, _), left)| Placed { kind, left, lit: l.lit });
            if let Some(slot) = self.tables.entry(l.at).or_default().0.get_mut(l.slot as usize) {
                *slot = Some(tables::Thing { stored, candle });
            }
        }
        self.signs.extend(state.signs.iter().map(|s| (s.at, s.text.clone())));
        for s in &state.sleds {
            let animal = (s.puller > 0).then_some(Puller::Animal(s.puller));
            let pulled = animal.or(s.pulled.then_some(Puller::Player(self.id)));
            let kind = sled_kind(s, unclear);
            let links = [s.coupled.0, s.coupled.1].map(|is| if is { Link::Coupled } else { Link::Open });
            let mut sled = crate::Sled {
                pulled,
                kind,
                links,
                motor: s.fuel.map(Motor::new),
                rolling: s.rolling,
                ..crate::Sled::at(s.pos, s.yaw)
            };
            for (place, saved) in sled.crates.iter_mut().zip(&s.crates) {
                *place = saved.as_ref().map(|l| unloaded(l, unclear));
            }
            sled.rider = (s.ridden && kind.has_wheels()).then_some(self.id);
            self.player.seated |= sled.rider.is_some();
            self.sleds.push(sled);
        }
        for b in &state.boats {
            let boat = unboat(b, self.id, unclear);
            self.player.seated |= !boat.rowers.is_empty();
            self.boats.push(boat);
        }
        for d in &state.drops {
            let Some(item) = known(Item::named(&d.item), &d.item, unclear) else { continue };
            // Tools that there was no room for are saved as one heap.
            let (heaps, count) = if item.is_single() { (d.count, 1) } else { (1, d.count) };
            for i in (0..heaps).filter(|_| count > 0) {
                let mut drop = crate::Drop::at(item, food::Batch { rot: d.rot, count }, d.pos);
                drop.yaw += i as f32;
                (drop.age, drop.points) = (d.age, d.points.and_then(Vec3::try_normalize));
                drop.worn = item.durability().map_or(0, |most| d.worn.min(most - 1));
                self.drops.push(drop);
            }
        }
        for h in &state.heat {
            self.heat.restore(h.section, h.temperatures.clone(), &h.extra);
        }
        for s in &state.smoke {
            self.heat.restore_smoke(&s.room, &s.smoky, s.amount);
        }
        self.load_animals(state, unclear);
    }

    /// Where a dragon lives, if that's one of the world's lairs, or else just stays.
    fn saved_lair(&self, at: DVec3, state: &State) -> Lair {
        let land = &self.world.land;
        let at = crate::Point::from(at);
        if let Some(lair) = land.lair_near(at.xz(), 16.0) {
            return lair;
        }
        let mut at = at.floor().as_ivec3();
        if state.lairs.is_none() {
            // In older saves, the young lived in caves. Now they lie on top of the hill.
            at.y = at.y.max(land.rough_ground(at.x, at.z) + 1);
        }
        Lair { at, age: 0.0 }
    }

    fn load_animals(&mut self, state: &State, unclear: &mut Vec<String>) {
        // Where each of them is now, if it still is.
        let mut places = Vec::new();
        for a in &state.animals {
            places.push(None);
            let Some(kind) = known(Kind::named(&a.kind), &a.kind, unclear) else { continue };
            let mut animal = Animal::at(kind, a.pos);
            (animal.food, animal.hibernating, animal.asleep) = (a.food, a.hibernating, a.asleep);
            (animal.pos, animal.previous_pos, animal.yaw, animal.health) =
                (a.pos.into(), a.pos.into(), a.yaw, a.health);
            (animal.life, animal.bed) = (self.load_life(&a.life), a.bed);
            if !a.name.is_empty() && animal.life.id > 0 {
                self.names.insert(animal.life.id, a.name.clone());
            }
            animal.lair = a.lair.map(|at| self.saved_lair(at, state));
            if kind == Kind::IceDragon && state.lairs.is_none() {
                // Nor could it get out of there.
                let p = animal.pos.floor().as_ivec3();
                let top = self.world.land.rough_ground(p.x, p.z) + 1;
                animal.pos.y = animal.pos.y.max(top as f32);
                animal.previous_pos = animal.pos;
            }
            (animal.carries, animal.herd) = (carried(&a.carries, unclear), a.herd);
            // In older saves, they were still in one.
            animal.leave_herd_if_tame();
            (animal.dead_for, animal.cut) = (a.dead_for, a.cut);
            *places.last_mut().expect("it was just put there") = Some(self.animals.all.len());
            self.animals.all.push(animal);
        }
        for (a, &place) in state.animals.iter().zip(&places) {
            let (Some(place), Some(saved)) = (place, &a.kill) else { continue };
            let Some(grip) = known(Grip::named(&saved.grip), &saved.grip, unclear) else { continue };
            let Some(killed) = places.get(saved.animal as usize).copied().flatten() else { continue };
            let kill = Kill { grip, ..Kill::of(self.animals.tagged(killed)) };
            self.animals.all[place].kill = Some(kill);
        }
        for r in &state.roamers {
            let Some(kind) = known(Kind::named(&r.kind), &r.kind, unclear) else { continue };
            let mut animal = Animal::at(kind, DVec3::new(r.pos.x, 0.0, r.pos.y));
            (animal.food, animal.health, animal.life) = (r.food, r.health, self.load_life(&r.life));
            animal.lair = r.lair.map(|at| self.saved_lair(at, state));
            if let Some(prey) = r.prey.as_ref().and_then(|name| known(Kind::named(name), name, unclear)) {
                let mut prey = Animal::at(prey, animal.pos);
                prey.health = 0.0;
                animal.carcass = Some(Box::new(prey));
            }
            self.animals.ecology.dragons.push(animal);
        }
        for b in state.burrows.iter().filter(|b| !b.way.is_empty()) {
            let Some(kind) = known(Kind::named(&b.kind), &b.kind, unclear) else { continue };
            let mut burrow = crate::burrows::Burrow::new(kind, b.way.clone());
            (burrow.cave, burrow.tunnel) = (b.cave.unwrap_or(kind == Kind::Bear), b.tunnel);
            self.animals.burrows.push(burrow);
        }
        let ecology = &mut self.animals.ecology;
        for l in state.lodges.iter().filter(|l| l.out.length_squared() == 1) {
            if l.eaten.is_none() && l.shown.is_none() && l.outdated {
                // It was never put into the world.
                continue;
            }
            let mut lodge = crate::lodges::Lodge::new(l.middle, l.out);
            let not_there = || l.shown.map_or(0.0, |shown| shown.0 as f32 - l.pile);
            lodge.eaten = l.eaten.unwrap_or_else(not_there);
            lodge.unfinished = l.unfinished;
            // It looks around once its land is loaded.
            lodge.left = Some(l.left.unwrap_or(state.time));
            ecology.lodges.all.push(lodge);
        }
        for n in &state.nests {
            let Some(kind) = known(Kind::named(&n.kind).filter(|k| k.nests().is_some()), &n.kind, unclear) else {
                continue;
            };
            let mut nest = crate::nests::Nest::new(kind, n.mother, n.pos.into());
            nest.place = n.y.map(|y| IVec3::new(n.pos.x.floor() as i32, y, n.pos.y.floor() as i32));
            nest.built = n.built;
            let egg = |e: &Egg| crate::nests::Egg { warmed: e.warmed, cold: e.cold, tame: e.tame };
            nest.eggs = n.clutch.iter().map(egg).collect();
            ecology.last_id = ecology.last_id.max(n.mother);
            ecology.nests.push(nest);
        }
        (ecology.time, ecology.has_dragons) = (state.ecology_time, state.all_dragons);
        self.populations.restore(state.numbers.clone());
        if state.numbers.as_ref().is_some_and(|numbers| !numbers.halved) {
            self.halve_animals();
        }
        // Those that were built aren't on anything.
        for h in state.hives.iter().filter(|h| h.side.length_squared() <= 1) {
            let Hive { bees, gone, flowers, .. } = *h;
            let hive = crate::bees::Hive::new(h.place, h.side, h.honey);
            self.hives.push(crate::bees::Hive { bees, gone, flowers, ..hive });
        }
    }

    /// The chunks that it has.
    fn load_chunks(&mut self, save: &Save, unclear: &mut Vec<String>) {
        let world = &mut self.world;
        let saved: Vec<_> = chunks(save).collect();
        let all = share(saved.len(), &AtomicBool::new(false), |i| {
            let (pos, chunk) = saved[i];
            let mut unclear = Vec::new();
            (pos, Restored::of(pos, chunk, true, true, &mut unclear), unclear)
        });
        for (pos, restored, left_out) in all.expect("nobody cancels it") {
            for what in left_out {
                if !unclear.contains(&what) {
                    unclear.push(what);
                }
            }
            if let Some(restored) = restored {
                world.restore(pos, restored);
            }
        }
        // Those that had their snow only say so here, and may be let go of before they have it again.
        for &(x, z) in &save.state.caught_up {
            let pos = ChunkPos::new(x, z);
            if world.fetch(pos) {
                world.snowed.insert(pos, save.state.caught_up_at);
            }
        }
        for m in &save.state.melting {
            let p = wrapped(m.at);
            // If it isn't in memory, whether it's still ice is known once it's loaded: see `Sim::melt_ice`.
            let there = world.chunks.known(&ChunkPos::of_block(p.x, p.z));
            let here = there.map(|c| c.at(p.with_y(p.y.clamp(0, HEIGHT - 1))));
            if here.is_none_or(|b| b.ice_layers().is_some()) {
                world.melting.insert(p, Melting { heat: m.heat, until: m.until });
            }
        }
    }
}

/// What goes over the borders of a chunk.
fn borders(chunk: &Chunk) -> currents::Borders {
    let mut borders = currents::Borders::default();
    for c in chunk.borders.iter().filter(|c| c.side < 4 && i32::from(c.along) < SIZE) {
        borders[c.side as usize].push(currents::Crossing { along: c.along.into(), y: c.y, flow: c.flow });
    }
    borders
}

impl Restored {
    /// What a save has of a chunk, unless it's not whole. It's packed if it `packs`. What it looks like is only worked out if it's
    /// `new` to `Land`.
    fn of(pos: ChunkPos, chunk: &Chunk, packs: bool, new: bool, unclear: &mut Vec<String>) -> Option<Self> {
        let blocks = packed_of(pos, chunk, unclear)?;
        let trees: Vec<_> = growing(pos, chunk, unclear).collect();
        let mut within = chunk.currents.clone();
        within.sort_unstable();
        let water = |w: &Water| heat::Water { top: w.top, bottom: w.bottom, ice: w.ice, warm: w.warm };
        let runs = chunk.waters.iter().map(|w| (w.columns, water(w)));
        let waters: Vec<_> = runs.flat_map(|(n, water)| std::iter::repeat_n(water, n.into())).collect();
        let buried = chunk.buried.iter().filter(|(_, layers)| *layers > 0);
        // With the ice around blocks: under a roof, nothing else would put that back.
        let fill = |saved: u8| kept(sixteenths(saved).min(16), around_block(saved));
        let mut fills: Places<_, _> = chunk.fills.iter().map(|&(at, saved)| (out_of(pos, at), fill(saved))).collect();
        if !chunk.soaks && blocks.may_have(Block::holds_water) {
            let whole = blocks.chunk();
            let corner = IVec3::new(pos.x, 0, pos.z) * SIZE;
            fills.extend(dry_under_water(&whole).map(|p| (corner + p, (FULL * 16.0) as u8)));
        }
        Some(Self {
            surveyed: new.then(|| surveyed(pos, &blocks.chunk(), &trees, chunk)),
            has_work: blocks.may_have(|b| b != Block::Air && is_work(b)),
            blocks: if packs { blocks } else { Kept::Whole(blocks.chunk()) },
            trees,
            tended: chunk.trees_at,
            stripped: chunk.stripped.iter().map(|&at| out_of(pos, at)).collect(),
            snowed: chunk.snowed,
            borders: borders(chunk),
            currents: within,
            waters: (waters.len() == (SIZE * SIZE) as usize).then_some(waters),
            buried: buried.map(|&(at, layers)| (out_of(pos, at), layers.min(8))).collect(),
            fills,
        })
    }
}

impl Shelf {
    /// A chunk that's in the file, to put it in the world. It's packed if it `packs`.
    pub fn restored(&self, pos: ChunkPos, packs: bool, new: bool) -> Result<Option<Restored>, String> {
        self.look(pos, |pos, chunk, unclear| Restored::of(pos, chunk, packs, new, unclear))
    }

    /// Only its blocks.
    pub fn blocks(&self, pos: ChunkPos) -> Result<Option<Arc<crate::chunk::Chunk>>, String> {
        self.look(pos, blocks_of)
    }

    /// Only what goes over its borders.
    pub fn borders(&self, pos: ChunkPos) -> Result<Option<currents::Borders>, String> {
        self.look(pos, |_, chunk, _| Some(borders(chunk)))
    }

    /// What it's like from afar. Its blocks are only read if something that shows is no longer in the game.
    pub fn far(&self, pos: ChunkPos) -> Result<Option<Surveyed>, String> {
        let saved = self.saved_far(pos)?.and_then(|far| Surveyed::of_saved(pos, far));
        saved.map_or_else(|| self.surveyed(pos), |surveyed| Ok(Some(surveyed)))
    }

    /// The same, from its blocks.
    fn surveyed(&self, pos: ChunkPos) -> Result<Option<Surveyed>, String> {
        self.look(pos, |pos, chunk, unclear| {
            let whole = blocks_of(pos, chunk, unclear)?;
            let trees: Vec<_> = growing(pos, chunk, unclear).collect();
            Some(surveyed(pos, &whole, &trees, chunk))
        })
    }

    fn look<T>(
        &self,
        pos: ChunkPos,
        look: impl FnOnce(ChunkPos, &Chunk, &mut Vec<String>) -> Option<T>,
    ) -> Result<Option<T>, String> {
        let Some(chunk) = self.chunk(pos)? else { return Ok(None) };
        let mut unclear = Vec::new();
        let seen = look(settle_chunk(pos), &chunk, &mut unclear);
        self.leave_out(unclear);
        Ok(seen)
    }

    /// All chunks in the file, as they're saved.
    pub fn all(&self) -> Result<BTreeMap<(i32, i32), Chunk>, String> {
        let (mut all, mut last) = (BTreeMap::new(), None);
        loop {
            let some = self.next(last, BATCH)?;
            let Some((pos, _)) = some.last() else { return Ok(all) };
            last = Some(*pos);
            for (pos, bytes) in some {
                all.insert(pos, from_bytes(&bytes)?);
            }
        }
    }

    /// Look at the blocks of all chunks in the file but some, several at once, though only a few are ever in memory. Then
    /// `take` what was seen of some of them, in order by x and then by z.
    pub fn look_at_all<T: Send>(
        &self,
        but: impl Fn(ChunkPos) -> bool,
        look: impl Fn(ChunkPos, Arc<crate::chunk::Chunk>) -> T + Sync,
        mut take: impl FnMut(Vec<T>),
    ) -> Result<(), String> {
        let mut last = None;
        loop {
            let mut some = self.next(last, BATCH)?;
            let Some((pos, _)) = some.last() else { return Ok(()) };
            last = Some(*pos);
            some.retain(|((x, z), _)| !but(ChunkPos::new(*x, *z)));
            let seen = share(some.len(), &AtomicBool::new(false), |i| {
                let ((x, z), bytes) = &some[i];
                let (pos, mut unclear) = (ChunkPos::new(*x, *z), Vec::new());
                let blocks = blocks_of(pos, &from_bytes(bytes)?, &mut unclear);
                self.leave_out(unclear);
                Ok(blocks.map(|blocks| look(pos, blocks)))
            });
            let seen: Vec<Result<Option<T>, String>> = seen.expect("nobody cancels it");
            take(seen.into_iter().filter_map(Result::transpose).collect::<Result<_, _>>()?);
        }
    }
}

/// How many chunks are read from the file at a time when all of them are gone through.
const BATCH: usize = 256;

fn surveyed(pos: ChunkPos, whole: &crate::chunk::Chunk, trees: &[saplings::Growing], chunk: &Chunk) -> Surveyed {
    Surveyed::new(pos, whole, trees.iter().filter_map(saplings::Growing::tree).collect(), chunk.dens.clone())
}

/// The blocks of a chunk, unless it's not whole.
fn packed_of(pos: ChunkPos, chunk: &Chunk, unclear: &mut Vec<String>) -> Option<Kept> {
    let packed = Packed::of_saved(&chunk.blocks, &chunk.lakes, |name| _ = known(None::<Block>, name, unclear));
    if packed.is_none() {
        unclear.push(format!("the chunk at {}, {}", pos.x, pos.z));
    }
    Some(Kept::Packed(Arc::new(packed?)))
}

fn blocks_of(pos: ChunkPos, chunk: &Chunk, unclear: &mut Vec<String>) -> Option<Arc<crate::chunk::Chunk>> {
    Some(packed_of(pos, chunk, unclear)?.chunk())
}

fn chunks(save: &Save) -> impl Iterator<Item = (ChunkPos, &Chunk)> {
    save.chunks.iter().map(|(&(x, z), chunk)| (ChunkPos::new(x, z), chunk))
}

fn growing(pos: ChunkPos, chunk: &Chunk, unclear: &mut Vec<String>) -> impl Iterator<Item = saplings::Growing> {
    chunk.growing.iter().filter_map(move |g| {
        let species = known(Species::grown_named(&g.species), &g.species, unclear)?;
        let stage = [Stage::Sapling, Stage::Young, Stage::Full, Stage::Giant].get(usize::from(g.stage)).copied();
        let (ground, stage) = (out_of(pos, g.ground), stage.unwrap_or(Stage::Full));
        Some(saplings::Growing { ground, species, stage, age: g.age, height: g.height, most: g.most })
    })
}

/// Notes what's no longer in the game.
fn known<T>(found: Option<T>, name: &str, unclear: &mut Vec<String>) -> Option<T> {
    if found.is_none() && !unclear.iter().any(|u| u == name) {
        unclear.push(name.into());
    }
    found
}

/// The log that a beaver carries, or the cone that a squirrel does.
fn carried(name: &Option<Name>, unclear: &mut Vec<String>) -> Option<Block> {
    name.as_ref().and_then(|name| known(Block::named(name), name, unclear))
}

fn roamer(of: &Animal) -> SavedRoamer {
    SavedRoamer {
        kind: of.kind.name().into(),
        pos: of.pos.xz().into(),
        food: of.food,
        health: of.health,
        life: life(of.life),
        lair: of.lair.map(|l| l.middle().into()),
        prey: of.carcass.as_ref().map(|c| c.kind.name().into()),
    }
}

fn sled_kind(s: &Sled, unclear: &mut Vec<String>) -> SledKind {
    let named = s.kind.as_ref().and_then(|name| known(Item::named(name), name, unclear)).and_then(SledKind::of);
    named.unwrap_or_default()
}

fn loaded(l: &crate::sleds::Loaded) -> Loaded {
    let (chest, room) = (l.chest.as_ref().map(|chest| slots(&chest.items)), l.chest.as_ref().and_then(|c| c.room));
    let planks = (l.wood != Wood::Spruce).then(|| l.wood.planks().name().into());
    Loaded { stored: l.stored.as_ref().map(stored), chest, room, planks }
}

fn unloaded(l: &Loaded, unclear: &mut Vec<String>) -> crate::sleds::Loaded {
    let chest = l.chest.as_ref().map(|items| {
        let mut chest = crate::Chest { room: l.room, ..Default::default() };
        fill(&mut chest.items, items, CHEST_SLOTS, unclear);
        Box::new(chest)
    });
    let planks = l.planks.as_ref().and_then(|name| known(Block::named(name), name, unclear));
    crate::sleds::Loaded {
        stored: l.stored.as_ref().and_then(|s| unstored(s, unclear)),
        chest,
        wood: planks.and_then(Block::wood).unwrap_or_default(),
    }
}

fn unstored(s: &Stored, unclear: &mut Vec<String>) -> Option<food::Stored> {
    let item = known(Item::named(&s.item), &s.item, unclear)?;
    let mut stored = food::Stored {
        room: s.room,
        smoked: s.smoked,
        dried: s.dried,
        ground: s.ground,
        charcoal: s.charcoal,
        temperature: s.temperature,
        from_ore: s.from_ore,
        ..food::Stored::new(item)
    };
    s.batches.iter().for_each(|b| stored.pile.add(food::Batch { rot: b.rot, count: b.count }));
    stored.hung = s.hung_under_roof.map(|roof| if roof { Hung::UnderRoof } else { Hung::InTheOpen });
    if let Some(durability) = item.durability() {
        stored.worn = s.worn.iter().map(|&w| w.min(durability - 1)).collect();
    }
    (stored.pile.count() > 0).then_some(stored)
}

fn fill(inventory: &mut Inventory, saved: &Slots, size: usize, unclear: &mut Vec<String>) {
    for s in saved.slots.iter().filter(|s| (s.slot as usize) < size) {
        let Some(item) = known(Item::named(&s.item), &s.item, unclear) else { continue };
        if !inventory.put(s.slot as usize, item, s.count) {
            // Such as what's in a slot that now only takes something else.
            inventory.pick_up(item, food::Batch { rot: 0.0, count: s.count }, s.worn);
        } else if s.worn > 0 {
            inventory.set_worn_in(s.slot as usize, s.worn);
        }
        if let Some(b) = s.bait.as_ref().filter(|b| b.count > 0)
            && let Some(bait) = known(Item::named(&b.item), &b.item, unclear)
            && bait.is_bait()
            && inventory.at(s.slot as usize).is_some_and(|s| s.0 == Item::FishingRod)
        {
            inventory.set_bait(s.slot as usize, Some((bait, food::Batch { rot: b.rot, count: b.count })));
        }
    }
    for old in &saved.old {
        if let Some(item) = Item::named(&old.item) {
            inventory.set_old(item, food::Batch { rot: old.rot, count: old.count });
        }
    }
}

fn waypoints(all: &[crate::Waypoint]) -> Vec<Waypoint> {
    let saved = |w: &crate::Waypoint| Waypoint {
        at: w.at,
        sign: w.sign.name().into(),
        name: w.name.trim().into(),
        public: w.public,
    };
    all.iter().map(saved).collect()
}

fn waypoint(w: &Waypoint) -> crate::Waypoint {
    let sign = crate::Sign::named(&w.sign).unwrap_or_default();
    crate::Waypoint { at: w.at, sign, name: w.name.clone(), public: w.public }
}

/// As if the fishing line were taken in.
fn without_line(inventory: &Inventory, line: Option<&Line>) -> Inventory {
    let mut inventory = inventory.clone();
    if let Some(line) = line {
        inventory.take_off_line(line);
    }
    inventory
}

/// `State` has the same for who's right here as a `Guest` has. All of those fields go here, or it doesn't compile.
macro_rules! shared {
    ($($field:ident)*) => {
        impl State {
            /// With only what's of a player in it.
            fn of(me: Guest) -> Self {
                Self { player: me.id, $($field: me.$field,)* ..Self::default() }
            }

            fn me(&self) -> Guest {
                Guest { id: self.player, $($field: self.$field.clone(),)* }
            }
        }
    };
}

shared! {
    pos yaw pitch falling health warmth food death killer died_at winters won bed inventory selected called waypoints
    deaths times_died
}

/// What's saved of any player. Also returns all that they have. There may have been no room for some of it.
fn guest(p: &Person) -> (Guest, Inventory) {
    let inventory = without_line(&p.inventory, p.line.as_ref());
    let guest = Guest {
        id: p.id.0,
        pos: p.player.body.unwrap_or(p.player.pos).into(),
        yaw: p.player.yaw,
        pitch: p.player.pitch,
        // So that loading doesn't break a fall.
        falling: p.player.velocity.y.min(0.0),
        health: p.vitals.health,
        warmth: p.vitals.warmth,
        food: p.vitals.food,
        death: p.death.map(Into::into),
        killer: p.killer.clone().filter(|_| p.death.is_some()),
        died_at: p.died_at,
        winters: p.winters,
        won: p.won,
        bed: p.bed,
        inventory: slots(&inventory),
        selected: p.inventory.selected() as u32,
        called: p.character.name.clone(),
        waypoints: waypoints(&p.waypoints),
        deaths: p.deaths.clone(),
        times_died: Some(p.times_died),
    };
    (guest, inventory)
}

/// At least as often as it's on their map, if it wasn't counted yet.
fn times_died(g: &Guest) -> u32 {
    g.times_died.unwrap_or(g.deaths.len() as u32)
}

fn unguest(g: &Guest, unclear: &mut Vec<String>) -> Person {
    let mut p = Person::new(PlayerId(g.id), g.pos);
    // That's a bit over the ground already.
    (p.player.pos, p.player.previous_pos) = (g.pos.into(), g.pos.into());
    (p.player.yaw, p.player.pitch, p.player.velocity.y) = (g.yaw, g.pitch, g.falling);
    (p.vitals.health, p.vitals.warmth, p.vitals.food) = (g.health, g.warmth, g.food);
    if let Some(death) = &g.death {
        p.vitals.health = 0.0;
        (p.death, p.killer, p.died_at) = (Some(death_named(death)), g.killer.clone(), g.died_at);
    }
    (p.winters, p.won, p.bed) = (g.winters, g.won, g.bed);
    fill(&mut p.inventory, &g.inventory, usize::MAX, unclear);
    p.inventory.clear_cursor();
    p.inventory.select(g.selected as usize);
    // The rest of how they look is told when they're back.
    p.character.name = checked_name(&g.called);
    p.waypoints = g.waypoints.iter().map(waypoint).collect();
    p.deaths = g.deaths.clone();
    p.times_died = times_died(g);
    p
}

/// `player` is who's in `State::player`.
fn boat(b: &crate::Boat, player: PlayerId) -> Boat {
    use crate::boats::Fitting as Has;
    let fitting = |f: &Has| match f {
        Has::Seat => Fitting { seat: true, ..Fitting::default() },
        Has::Crate(l) => Fitting { loaded: Some(loaded(l)), ..Fitting::default() },
    };
    let section = |s: &crate::boats::Section| Section {
        width: s.width as u32,
        hull: s.hull.map(|h| h.name().into()),
        room: s.room.iter().map(|f| f.as_ref().map(fitting)).collect(),
    };
    Boat {
        pos: b.pos.into(),
        yaw: b.yaw,
        dragged_by_bow: b.dragged.filter(|d| d.0 == player).map(|d| d.1 == Dragged::ByBow),
        water: b.water,
        sections: b.sections.iter().map(section).collect(),
        rower: b.rowers.iter().find(|r| r.0 == player).map(|(_, (s, n))| (*s as u32, *n as u32)),
    }
}

fn unboat(b: &Boat, player: PlayerId, unclear: &mut Vec<String>) -> crate::Boat {
    use crate::boats::Fitting as Has;
    let mut boat = crate::Boat { water: b.water, ..crate::Boat::at(b.pos, b.yaw) };
    boat.dragged = b.dragged_by_bow.map(|bow| (player, if bow { Dragged::ByBow } else { Dragged::ByStern }));
    for s in &b.sections {
        let hull = s.hull.as_ref().and_then(|n| Hull::ALL.into_iter().find(|h| h.name() == n));
        let width = (s.width as usize).min(WIDEST);
        let mut section = crate::boats::Section { width, hull, ..Default::default() };
        for (place, saved) in section.room.iter_mut().zip(&s.room) {
            *place = match saved {
                Some(Fitting { loaded: Some(l), .. }) => Some(Has::Crate(unloaded(l, unclear))),
                Some(Fitting { seat: true, .. }) => Some(Has::Seat),
                _ => None,
            };
        }
        boat.sections.push(section);
    }
    let seat = b.rower.map(|(s, n)| (s as usize, n as usize));
    let is_seat = |&(s, n): &(usize, usize)| {
        boat.sections.get(s).is_some_and(|s| s.room.get(n).is_some_and(|f| *f == Some(Has::Seat)))
    };
    boat.rowers = seat.filter(is_seat).map(|seat| (player, seat)).into_iter().collect();
    boat
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::DVec2;

    use crate::climate::WINTER;
    use crate::{DAY, made};

    #[test]
    fn older_saves_have_as_many_deaths_as_are_on_the_map() {
        let old = Guest { deaths: vec![glam::IVec2::ZERO; 2], ..Guest::default() };
        assert_eq!(times_died(&old), 2);
        assert_eq!(times_died(&Guest { times_died: Some(5), ..old }), 5);
    }

    /// Something of everything.
    fn everything() -> (State, Chunk) {
        let at = IVec3::new(3, 80, 5);
        let n = |name: &str| Name::from(name.to_string());
        let stored =
            Stored { item: n("blueberries"), batches: vec![Batch { rot: 0.25, count: 4 }], ..Stored::default() };
        let items = Slots {
            slots: vec![
                Slot { slot: 0, item: n("hatchet"), count: 1, worn: 9, bait: None },
                Slot { slot: 2, item: n("blueberries"), count: 7, worn: 0, bait: None },
            ],
            old: vec![OldFood { item: n("blueberries"), rot: 0.5, count: 3 }],
        };
        let loaded = Loaded { stored: Some(stored.clone()), ..Loaded::default() };
        let seat = Fitting { seat: true, loaded: None };
        let section = Section { width: 2, hull: Some(n(Hull::Hide.name())), room: vec![Some(seat), None] };
        let out = IVec3::X;
        let life = Life {
            age: 30.0,
            id: 5,
            mother: 2,
            tame: false,
            milk: 0.0,
            shorn: 0.5,
            saddled: true,
            hearts: 2.5,
            sated: 0.25,
        };
        let state = State {
            version: VERSION,
            seed: 1,
            hardcore: false,
            cheats: false,
            time: 12_345.5,
            pos: DVec3::new(8.5, 90.0, 8.5),
            yaw: 1.0,
            pitch: -0.5,
            falling: -3.0,
            health: 50.0,
            warmth: 60.0,
            food: 70.0,
            death: None,
            killer: None,
            died_at: None,
            winters: 2,
            won: true,
            bed: Some(at),
            chair: None,
            rides: None,
            inventory: items.clone(),
            selected: 2,
            start: None,
            ecology_time: Some(12_300.0),
            called: "Zoë".into(),
            waypoints: vec![Waypoint {
                at: at.truncate(),
                sign: n("house"),
                name: "home sweet home".into(),
                public: true,
            }],
            deaths: vec![at.truncate()],
            times_died: Some(3),
            fires: vec![Fire { at, fuel: 100.0 }],
            engines: vec![],
            torches: vec![Torch { at, kind: n("torch"), left: 50.0, lit: true }],
            crops: vec![Crop { at, sown: n("barley"), grown: 0.5, chill: 1.0, ..Crop::default() }],
            crates: vec![Crate { at, stored }],
            chests: vec![Chest { at, items, room: Some(12.0) }],
            tables: vec![],
            signs: vec![Written { at, text: "Keep out".into() }],
            sleds: vec![Sled { pos: at.as_dvec3(), yaw: 1.0, crates: vec![Some(loaded), None], ..Sled::default() }],
            boats: vec![Boat { pos: at.as_dvec3(), water: 0.5, sections: vec![section; 3], ..Boat::default() }],
            drops: vec![Dropped { item: n("stick"), count: 3, pos: at.as_dvec3(), age: 4.0, ..Dropped::default() }],
            heat: vec![Heat { section: IVec3::new(0, 5, 0), temperatures: vec![7; 4096], extra: vec![512; 4096] }],
            smoke: Vec::new(),
            animals: vec![SavedAnimal {
                kind: n("deer"),
                pos: at.as_dvec3(),
                life: life.clone(),
                ..Default::default()
            }],
            // `regions::kept` tests them.
            numbers: None,
            roamers: vec![SavedRoamer { kind: n("ice dragon"), pos: DVec2::splat(900.0), life, ..Default::default() }],
            burrows: vec![Burrow { kind: n("rat"), way: vec![at], cave: Some(false), tunnel: true }],
            lodges: vec![Lodge {
                middle: at + IVec3::X * 500,
                out,
                pile: 2.0,
                outdated: false,
                shown: Some((1, 0)),
                eaten: Some(0.5),
                unfinished: true,
                left: Some(300.0),
            }],
            nests: vec![Nest { kind: n("goose"), mother: 7, pos: DVec2::splat(700.0), y: Some(70), ..Nest::default() }],
            hives: vec![Hive { place: at, side: out, honey: 2.0, gone: true, ..Hive::default() }],
            melting: vec![Ice { at: at + IVec3::Y, heat: 5.0, until: 12_000.0 }],
            all_dragons: false,
            lairs: Some(vec![SavedLair { at, age: 90.0 }]),
            caught_up: vec![(0, 0)],
            caught_up_at: 12_345.5,
            guests: vec![],
            player: 0,
        };
        let chunk = Chunk {
            blocks: vec![1, 200],
            lakes: vec![3],
            snowed: Some(12_000.0),
            waters: vec![Water { columns: 256, top: 4.0, bottom: 5.0, ice: 0.25, ..Water::default() }],
            buried: vec![(within(at + IVec3::X * 2), 3)],
            fills: vec![(within(at + IVec3::X * 3), 5)],
            growing: vec![Growing {
                ground: within(IVec3::new(9, 60, 9)),
                species: n("spruce"),
                stage: 0,
                age: 9.0,
                height: 0,
                most: 0,
            }],
            trees_at: Some(1),
            ..Chunk::default()
        };
        (state, chunk)
    }

    #[test]
    fn ice_around_blocks_is_still_there_under_what_is_built_on_it() {
        let mut sim = crate::made::sim(1, 1);
        sim.world.prepare(0, 0);
        let p = IVec3::Y * (crate::made::GROUND + 20);
        sim.world.set(p - IVec3::Y, Block::Stone);
        sim.world.set(p, Block::Water);
        sim.world.set(p, Block::Ladder);
        sim.world.freeze(p, Block::Ice);
        sim.world.set(p + IVec3::Y, Block::Planks);
        let pos = ChunkPos::new(0, 0);
        let saved = sim.world.parts(pos).unwrap().chunk();
        let again = Restored::of(pos, &saved, false, false, &mut Vec::new()).unwrap();
        assert_eq!(again.fills.get(&p).map(|&fill| (sixteenths(fill), around_block(fill))), Some((14, Block::Ice)));
        // What isn't from the game doesn't overflow the cell.
        let odd = Chunk { fills: vec![(within(p), 31)], ..saved };
        let odd = Restored::of(pos, &odd, false, false, &mut Vec::new()).unwrap();
        assert_eq!(odd.fills.get(&p), Some(&16));
    }

    #[test]
    fn dragons_still_have_their_kills() {
        let mut sim = Sim::empty(World::on_land(made::land(1), 1), Player::at(Vec3::new(8.0, 200.0, 8.0)));
        let at = Vec3::new(8.0, 220.0, 8.0);
        let mut eaten = Animal::at(Kind::Hare, at);
        (eaten.health, eaten.eaten, eaten.tag) = (0.0, true, 1);
        let mut deer = Animal::at(Kind::Deer, at);
        (deer.health, deer.tag) = (0.0, 2);
        let mut dragon = Animal::at(Kind::IceDragon, at);
        (dragon.life, dragon.tag) = (young::Life::aged(100.0), 3);
        for grip in [Grip::Lies, Grip::Held, Grip::Eaten] {
            dragon.kill = Some(Kill { grip, ..Kill::of(&deer) });
            sim.animals.all = vec![eaten.clone(), dragon.clone(), deer.clone()];
            let mut save = sim.save().reread().unwrap();
            // What's no longer in the game doesn't mix them up.
            save.state.animals.insert(0, SavedAnimal { kind: "no such animal".into(), ..SavedAnimal::default() });
            save.state.animals[1].kill.as_mut().unwrap().animal += 1;
            let mut again = Sim::load_noting(&save, 1, Some(made::land(1)), None).unwrap().0;
            let mut all = std::mem::take(&mut again.animals.all);
            again.tend_kills(&mut all);
            let [dragon, deer] = &all[..] else { panic!("{} animals", all.len()) };
            assert!(dragon.has_in_grip(grip) && dragon.kill.unwrap().tag == deer.tag, "{grip:?}");
        }
    }

    #[test]
    fn dragons_that_nobody_sees_keep_their_lair_and_their_kill() {
        let mut sim = made::sim(1, 1);
        let mut dragon = Animal::at(Kind::IceDragon, Vec3::new(3000.0, 0.0, 500.0));
        let stays = Lair { at: IVec3::new(4000, 70, -7000), age: 0.0 };
        (dragon.life, dragon.lair) = (young::Life::aged(100.0), Some(stays));
        dragon.carcass = Some(Box::new(Animal::at(Kind::Bear, dragon.pos)));
        sim.animals.ecology.dragons = vec![dragon.clone()];
        sim.animals.ecology.has_dragons = true;
        let again = Sim::load_on(&sim.save(), 1, Some(made::land(1))).unwrap().animals.ecology;
        let [d] = &again.dragons[..] else { panic!("{} dragons", again.dragons.len()) };
        assert!(again.has_dragons && d.lair.unwrap().middle() == stays.middle() && d.pos.xz() == dragon.pos.xz());
        assert!(d.carcass.as_ref().is_some_and(|c| c.kind == Kind::Bear && c.is_dead()));
    }

    #[test]
    fn lairs_stay_where_they_were_picked() {
        let mut sim = made::sim(1, 1);
        let mut dragon = Animal::at(Kind::IceDragon, Vec3::new(3000.0, 0.0, -7000.0));
        let stays = Lair { at: IVec3::new(4000, 5, -7000), age: 0.0 };
        dragon.lair = Some(stays);
        sim.animals.all = vec![Animal::at(Kind::IceDragon, stays.middle())];
        sim.animals.ecology.dragons = vec![dragon];
        let mut save = sim.save();
        let lair = Lair { at: IVec3::new(1000, 150, -8000), age: 90.0 };
        save.state.lairs = Some(vec![SavedLair { at: lair.at, age: lair.age }]);
        let load = |save: &Save| Sim::load_on(save, 1, Some(made::land(1))).unwrap();
        let again = load(&save);
        assert_eq!(again.world.land.lairs()[..], [lair]);
        assert_eq!(again.save().state.lairs, save.state.lairs);
        assert!(again.animals.ecology.dragons[0].lair.unwrap().middle() == stays.middle());

        assert_eq!(again.animals.all[0].pos.y.floor() as i32, stays.at.y);

        // Older saves had none, and dragons in caves.
        save.state.lairs = None;
        let older = load(&save);
        let at = older.animals.ecology.dragons[0].lair.unwrap().at;
        let y = older.world.land.ground(at.x, at.z) + 1;
        assert!(Lair { at, age: 0.0 }.middle() == Lair { at: stays.at.with_y(y), age: 0.0 }.middle());
        assert_eq!(older.animals.all[0].pos.y.floor() as i32, y);
    }

    #[test]
    fn a_dragon_flies_on_home_with_its_kill() {
        let mut sim = Sim::empty(World::on_land(made::land(1), 1), Player::at(Vec3::new(8.0, 200.0, 8.0)));
        let mut deer = Animal::at(Kind::Deer, Vec3::new(8.0, 220.0, 8.0));
        (deer.health, deer.tag) = (0.0, 1);
        let mut dragon = Animal::at(Kind::IceDragon, deer.pos);
        // It's so hungry that it would hunt, if it had nothing.
        (dragon.life, dragon.food, dragon.tag) = (young::Life::aged(100.0), 0.3, 2);
        dragon.health = dragon.life.health(dragon.kind);
        dragon.kill = Some(Kill { grip: Grip::Held, ..Kill::of(&deer) });
        sim.animals.all = vec![dragon, deer];
        let mut sim = Sim::load_on(&sim.save().reread().unwrap(), 1, Some(made::land(1))).unwrap();
        sim.animals.spawning = false;
        let home = crate::lairs::Lair { at: IVec3::new(60, 220, 8), age: 0.0 };
        sim.animals.all[0].lair = Some(home);
        let far = |sim: &Sim| sim.animals.all[0].pos.distance(home.middle());
        let before = far(&sim);
        (0..60).for_each(|_| sim.tick_animals());
        let [dragon, deer] = &sim.animals.all[..] else { panic!("one is gone") };
        assert!(dragon.has_in_grip(Grip::Held) && deer.pos.distance(dragon.pos) < 4.0);
        assert!(far(&sim) < before - 2.0, "{} of {before} left", far(&sim));
    }

    #[test]
    fn only_wild_ones_are_still_in_their_herd() {
        let mut sim = made::sim(1, 1);
        let mut wild = Animal::at(Kind::Deer, sim.player.pos);
        wild.herd = Some(3);
        let mut tame = wild.clone();
        tame.life.tame = true;
        sim.animals.all = vec![wild, tame];
        let again = made::load(&sim.save(), 1).unwrap();
        assert_eq!(again.animals.all.iter().map(|a| a.herd).collect::<Vec<_>>(), [Some(3), None]);
    }

    #[test]
    fn things_stay_on_tables() {
        let mut sim = made::sim(1, 1);
        let p = sim.player.pos.floor().as_ivec3() + IVec3::Y * 20;
        sim.world.set(p, Block::LarchTable);
        let rotten = food::Batch { rot: 0.5, count: 1 };
        assert!(sim.lay_on_table(p, 1, crate::LIT_CANDLE, food::Batch { rot: 0.0, count: 1 }, 100));
        assert!(sim.lay_on_table(p, 2, Item::Turnip, rotten, 0));
        let again = made::load(&sim.save(), 1).unwrap();
        assert_eq!(again.tables, sim.tables);
        assert_eq!(again.world.at(p), Some(Block::LarchLitTable));
    }

    #[test]
    fn crates_and_chests_on_sleds_keep_their_wood() {
        for block in [Block::Crate, Block::PineCrate, Block::DeadChest] {
            let mut unclear = Vec::new();
            let put = crate::sleds::Loaded::of(block).unwrap();
            let again = unloaded(&loaded(&put), &mut unclear);
            assert_eq!((again.block(), unclear.len()), (block, 0));
        }
    }

    #[test]
    fn everyone_keeps_the_same_whoever_is_here() {
        let mut state = everything().0;
        // It isn't in that world.
        state.bed = None;
        state.guests = vec![Guest { id: state.player + 1, ..state.me() }];
        let save = Save { state, ..Save::default() };
        let (sim, _) = Sim::load_noting(&save, 1, Some(made::land(1)), None).unwrap();
        let now = sim.save().state;
        assert_eq!((now.guests.len(), &now.guests[0]), (1, &save.state.guests[0]));
        assert_eq!(Guest { id: now.player + 1, ..now.me() }, now.guests[0]);
    }

    #[test]
    fn places_are_known_by_one_number() {
        let pos = ChunkPos::new(-2, 3);
        for y in [0, 80, 255, 256, 300, 511] {
            let p = IVec3::new(-2 * SIZE + 15, y, 3 * SIZE + 9);
            assert_eq!(out_of(pos, within(p)), p);
        }
    }

    #[test]
    fn the_game_can_change() {
        #[derive(serde::Serialize)]
        struct OtherChunk {
            #[serde(with = "format::bytes")]
            blocks: Vec<u8>,
            something_else: Vec<Option<String>>,
        }
        // Fields that this version doesn't know, and without some that it does.
        let at = IVec3::new(3, 80, 5);
        let mut chunk = crate::chunk::Chunk::default();
        chunk.set(at.x, at.y, at.z, Block::Stone);
        chunk.set(at.x, at.y + 1, at.z, Block::Planks);
        let mut packed = crate::land::pack(&chunk);
        let name = packed.windows(6).position(|name| name == b"\x05stone").unwrap();
        packed[name + 1..][..5].copy_from_slice(b"stine");
        let blocks = zstd::encode_all(&packed[..], 1).unwrap();
        let other = OtherChunk { blocks, something_else: vec![Some("new".into()), None] };
        let chunk: Chunk = from_bytes(&to_bytes(&other).unwrap()).unwrap();
        let mut state = everything().0;
        state.inventory.slots[1].item = "no such item".into();
        state.animals[0].kind = "no such animal".into();
        let save = Save { state, chunks: [((0, 0), chunk)].into(), ..Save::default() };
        let (mut sim, unclear) = Sim::load_noting(&save, 1, Some(made::land(1)), None).unwrap();
        assert_eq!(unclear, ["no such item", "no such animal", "stine"]);
        assert_eq!(sim.inventory.count(Item::Hatchet), 1);
        sim.world.prepare(at.x, at.z);
        assert_eq!([at, at + IVec3::Y].map(|p| sim.world.at(p)), [Some(Block::Air), Some(Block::Planks)]);

        assert!(check_version(OLDEST).is_ok() && check_version(VERSION).is_ok());
        assert!(check_version(OLDEST - 1).unwrap_err().contains("older"));
        assert!(check_version(VERSION + 1).unwrap_err().contains("newer"));
    }

    #[test]
    fn schematics_are_pasted_from_versions_whose_worlds_are_too_old() {
        for (version, is_world, is_schematic) in
            [(3, false, false), (4, false, true), (5, false, true), (6, true, true), (7, false, false)]
        {
            assert_eq!(check_version(version).is_ok(), is_world, "{version}");
            assert_eq!(check_since(version, OLDEST_SCHEMATIC).is_ok(), is_schematic, "{version}");
        }
    }

    #[test]
    fn the_time_can_be_set_and_the_snow_is_as_it_should_be_then() {
        let mut sim = made::sim(1, 2);
        let mut snowy = Vec::new();
        for time in [WINTER + 5.0 * DAY, 2.0 * DAY] {
            let mut save = sim.save();
            save.set_time(time);
            sim = made::load(&save, 2).unwrap();
            assert_eq!(sim.time, time);
            snowy.push(!sim.world.find(Block::is_snow).is_empty());
        }
        assert_eq!(snowy, [true, false]);
    }
}
