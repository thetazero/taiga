//! Saving: what a saved world is made of. `store` has the file it's in, `old` reads what worlds were saved as
//! before, and `convert` puts chunks together that weren't saved whole.
//!
//! A world is its `State`, and a `Chunk` for each chunk there is, whole. Each is MessagePack with the names
//! of its fields, compressed, so saves go on working when the game changes:
//!
//! - A field that's new has its default when an older save is loaded, and one that's gone is ignored. So add and remove
//!   them as needed, but never change what one means, or its type: add another instead.
//! - Blocks, items and the like are saved by their names. What's no longer in the game is left out when it's loaded.

mod convert;
mod format;
mod old;

pub use format::*;
pub use old::old_day;

use crate::air::{self, Frame};
use crate::animals::{Animal, Kind};
use crate::boats::{Dragged, Hull, WIDEST};
use crate::chests::CHEST_SLOTS;
use crate::chunk::{HEIGHT, SIZE, in_chunk};
use crate::climate::{Forced, YEAR};
use crate::cover;
use crate::currents;
use crate::ecology::AreaPos;
use crate::food::{self, Hung};
use crate::generate::Species;
use crate::hash::{HashMap, HashSet};
use crate::heat;
use crate::ice::Melting;
use crate::kills::{Grip, Kill};
use crate::lairs::Lair;
use crate::places::{PlaceSet, Places};
use crate::saplings::{self, Stage};
use crate::skies::{self, Skies};
use crate::sleds::{Puller, SledKind};
use crate::torches::{Placed, TorchKind};
use crate::torus::{settle, settle_chunk};
use crate::trains::{Link, Motor};
use crate::vitals::death_named;
use crate::wood::Wood;
use crate::world::START;
use crate::{
    Block, ChunkPos, Inventory, Item, Land, Line, Originals, Person, Player, PlayerId, Rules, Sim, Sown, World, tables,
    young,
};
use glam::{DVec3, IVec3, Vec3};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Of saves that older versions of the game can't make sense of. New fields, blocks and so on don't need a new one.
const VERSION: u32 = 4;
/// The first where chunks are whole. Before that, see `convert`.
const WHOLE: u32 = 4;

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
    /// Whether it's all there is, so that nothing else is to be left in the file.
    pub(crate) everything: bool,
    pub(crate) state: State,
    chunks: Vec<(ChunkPos, Option<Parts>)>,
    /// The air of steps that are new.
    air: Vec<(i64, Arc<Frame>)>,
    pub(crate) weather: SavedWeather,
    /// If it's time to save that again.
    pub(crate) cover: Option<SavedCover>,
}

impl Snapshot {
    /// The chunks that changed. Those that are `None` aren't there.
    pub(crate) fn chunks(&self) -> impl Iterator<Item = ((i32, i32), Option<Chunk>)> {
        self.chunks.iter().map(|(pos, parts)| ((pos.x, pos.z), parts.as_ref().map(Parts::chunk)))
    }

    pub(crate) fn air(&self) -> impl Iterator<Item = SavedAir> {
        self.air.iter().map(|(step, frame)| SavedAir { step: *step, packed: frame.to_bytes() })
    }

    /// How many of those there are.
    pub fn chunks_to_write(&self) -> usize {
        self.chunks.iter().filter(|(_, parts)| parts.is_some()).count()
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
}

/// Where a block is in its chunk, as one number. Those up to a height of 256 are as they were when the world was that high.
fn within(p: IVec3) -> u32 {
    let (x, z) = in_chunk(p.x, p.z);
    ((p.y >> 8 << 16) | (x << 12) | (z << 8) | (p.y & 255)) as u32
}

/// The block that `within` is about.
fn out_of(pos: ChunkPos, at: u32) -> IVec3 {
    let at = at as i32;
    IVec3::new(pos.x * SIZE + (at >> 12 & 15), (at >> 16 << 8) | (at & 255), pos.z * SIZE + (at >> 8 & 15))
}

/// Where chunks are when they're loaded.
fn wrapped(p: IVec3) -> IVec3 {
    IVec3::new(settle(p.x), p.y, settle(p.z))
}

impl Parts {
    fn chunk(&self) -> Chunk {
        fn sorted<V: Copy>(map: &Option<Arc<Places<IVec3, V>>>) -> Vec<(u32, V)> {
            let mut all: Vec<_> = map.iter().flat_map(|m| m.iter()).map(|(p, v)| (within(*p), *v)).collect();
            all.sort_unstable_by_key(|v| v.0);
            all
        }
        let mut chunk = Chunk { snowed: self.snowed, ..Chunk::default() };
        let mut numbers: HashMap<Block, u16> = HashMap::default();
        let mut number = |block: Block, names: &mut Vec<Name>| {
            *numbers.entry(block).or_insert_with(|| {
                names.push(block.name().into());
                names.len() as u16 - 1
            })
        };
        let blocks = self.blocks.chunk();
        for (block, count) in blocks.runs() {
            let number = number(block, &mut chunk.names);
            let most = usize::from(u16::MAX);
            chunk.runs.extend((1..=count).rev().step_by(most).map(|left| (number, left.min(most) as u16)));
        }
        chunk.levels = blocks.levels().to_vec();
        chunk.lakes = blocks.lakes().to_vec();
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
    /// What's to be saved of a chunk, if there is one.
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
        })
    }

    /// The chunks that changed since this was last asked.
    fn take_dirty(&mut self) -> HashSet<ChunkPos> {
        let mut dirty = self.chunks.take_unsaved();
        dirty.extend(self.snowed.take_dirty());
        dirty.extend(self.waters.take_dirty());
        dirty.extend(self.buried.take_dirty());
        dirty.extend(self.fills.take_dirty());
        dirty.extend(self.borders.take_dirty());
        dirty.extend(self.currents.take_dirty());
        dirty.extend(self.forage.stripped.take_dirty());
        dirty.extend(self.growing.take_dirty());
        dirty.extend(self.tended.take_dirty());
        dirty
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
    Life { age: life.age, id: life.id, mother: life.mother, tame: life.tame, milk: life.milk }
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
        // The rest have when that was in `Chunk::snowed`.
        let caught_up = world.caught_up.iter().filter(|pos| world.chunks.exists(pos));
        let caught_up = caught_up.map(|pos| settle_chunk(*pos)).map(|pos| (pos.x, pos.z)).collect();
        State {
            version: VERSION,
            seed: world.seed(),
            hardcore: self.rules.hardcore,
            cheats: self.rules.cheats,
            time: self.time,
            chair: self.player.chair,
            grass_age: 0.0,
            warm_age: Vec::new(),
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
                    growth: 0.0,
                    grown: c.growth.grown,
                    chill: c.growth.chill,
                    indoors: c.indoors,
                    dark: c.sky.is_none(),
                    shade: c.sky.map_or(0.0, |sky| 1.0 - sky),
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
            sleds: self
                .sleds
                .iter()
                .map(|s| Sled {
                    pos: s.pos.into(),
                    yaw: s.yaw,
                    kind: Some(s.item().name().into()),
                    wheels: s.kind.has_wheels(),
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
            // They're among the animals.
            walkers: Vec::new(),
            heat: self.heat.saved().map(|(section, t)| Heat { section, temperatures: t.to_vec() }).collect(),
            smoke: self.heat.saved_smoke().map(|(room, smoky, amount)| Smoke { room, smoky, amount }).collect(),
            animals: animals(&all, &self.names),
            roamers,
            all_dragons: ecology.has_dragons,
            numbers: self.saved_numbers(),
            burrows: self
                .animals
                .burrows
                .iter()
                .map(|b| Burrow {
                    kind: b.kind.name().into(),
                    way: b.way.clone(),
                    dug: b.dug.iter().map(|(at, was)| Dug { at: *at, was: was.name().into() }).collect(),
                })
                .collect(),
            areas: ecology.known.iter().map(|pos| Area { at: pos.saved(), ..Area::default() }).collect(),
            lodges: ecology
                .lodges
                .all
                .iter()
                .map(|l| Lodge { middle: l.middle, out: l.out, pile: l.pile, felled: l.felled.clone() })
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
                    eggs: Vec::new(),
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
            bitten: Vec::new(),
            melting: world.melting.iter().map(|(&at, m)| Ice { at, heat: m.heat, until: m.until }).collect(),
            caught_up,
            caught_up_at: world.time,
            guests,
            ..State::of(me)
        }
    }

    /// All of it.
    pub fn save(&self) -> Save {
        let chunks = self.world.chunks.all().filter_map(|&pos| {
            let parts = self.world.parts(pos)?;
            let pos = settle_chunk(pos);
            Some(((pos.x, pos.z), parts.chunk()))
        });
        let world = &self.world;
        let air = world.skies.kept().into_iter().flat_map(|kept| kept.frames());
        let (until, numbers) = world.covering.as_ref().map(cover::Kept::numbers).unwrap_or_default();
        Save {
            state: self.state(),
            chunks: chunks.collect(),
            air: air.map(|(step, frame)| SavedAir { step, packed: frame.to_bytes() }).collect(),
            weather: world.saved_weather(),
            cover: SavedCover { until, numbers },
        }
    }

    /// What changed since the last one, or everything: once it can't be known what the last ones wrote.
    pub fn snapshot(&mut self, everything: bool) -> Snapshot {
        let mut dirty = self.world.take_dirty();
        if everything {
            dirty.extend(self.world.chunks.all());
        }
        let air = self.world.skies.kept_mut().map(|kept| kept.take_unsaved(everything)).unwrap_or_default();
        let cover = self.world.covering.as_mut().and_then(|covering| covering.take_unsaved(everything));
        let cover = cover.map(|(until, numbers)| SavedCover { until, numbers });
        let world = &self.world;
        let chunks = dirty.into_iter().map(|pos| (settle_chunk(pos), world.parts(pos))).collect();
        Snapshot { everything, chunks, state: self.state(), air, weather: world.saved_weather(), cover }
    }

    pub fn load(save: &Save, load_radius: i32) -> Result<Self, String> {
        Self::load_on(save, load_radius, None)
    }

    /// The same, where what isn't there yet is like that.
    pub(crate) fn load_on(save: &Save, load_radius: i32, land: Option<Arc<Land>>) -> Result<Self, String> {
        let (mut sim, unclear) = Self::load_noting(save, load_radius, land, None)?;
        sim.prepare_here();
        unclear.iter().for_each(|what| eprintln!("left out of the save, as it isn't in the game any more: {what}"));
        Ok(sim)
    }

    /// Have what's in a schematic be here, where it is in that. Returns what's no longer in the game, and is left out.
    pub(crate) fn load_things(&mut self, things: &State) -> Result<Vec<String>, String> {
        if things.version > VERSION {
            return Err("it's of a newer version of the game".into());
        }
        let mut unclear = Vec::new();
        self.load_state(things, &mut unclear);
        Ok(unclear)
    }

    /// The player is yet to arrive. Also returns what's in it that's no longer in the game, and is left out. Older saves need how their land was
    /// generated. What isn't in `originals` is generated anew.
    pub fn load_noting(
        save: &Save,
        load_radius: i32,
        land: Option<Arc<Land>>,
        originals: Option<&Originals>,
    ) -> Result<(Self, Vec<String>), String> {
        let state = &save.state;
        if state.version > VERSION {
            return Err("it's of a newer version of the game".into());
        }
        let is_other = land.as_ref().is_some_and(|l| l.seed != state.seed);
        if is_other || originals.is_some_and(|l| l.seed != state.seed) {
            return Err("the land has another seed".into());
        }
        let land = land.unwrap_or_else(|| Arc::new(Land::new(state.seed)));
        let mut sim = Self::empty(World::on_land(land, load_radius), Player::at(state.pos));
        let mut unclear = Vec::new();
        sim.load_state(state, &mut unclear);
        sim.world.load_weather(save);
        let none = Originals::new(state.seed);
        let unworked = if state.version < WHOLE {
            sim.convert_chunks(save, originals.unwrap_or(&none), &mut unclear)
        } else {
            sim.load_whole(save, &mut unclear);
            HashSet::default()
        };
        sim.load_chunks(save);
        if state.version >= WHOLE {
            // It's as it was saved. Of an older one, all is still to be saved as it is now. So are chunks made from here on.
            sim.world.take_dirty();
            // But for what's kept differently since.
            let old = chunks(save).filter(|(_, chunk)| chunk.tended.is_some()).map(|(pos, _)| pos);
            let bitten = state.bitten.iter().map(|b| wrapped(b.at)).map(|p| ChunkPos::of_block(p.x, p.z));
            let old: Vec<_> = old.chain(bitten).collect();
            old.into_iter().for_each(|pos| sim.world.chunks.note_unsaved(pos));
        }
        sim.loaded(&unworked);
        Ok((sim, unclear))
    }

    /// Once everything has been loaded. `unworked` are chunks that what beavers did isn't in yet.
    fn loaded(&mut self, unworked: &HashSet<ChunkPos>) {
        self.world.time = self.time;
        self.clear_cursor();
        self.keep_loaded();
        let land = self.world.land.clone();
        self.world.survey(usize::MAX);
        self.animals.ecology.lodges.all.iter_mut().for_each(|l| l.look_around(&land));
        self.show_lodges_loaded(unworked);
        // What's as it was saved took nothing's place just now.
        self.world.broken.clear();
        self.world.beds_gone.clear();
        self.lose_missing_beds();
        self.arriving = true;
        self.world.chunks.pack(usize::MAX);
        self.world.note_saved();
    }

    fn load_life(&mut self, saved: &Life) -> young::Life {
        let Life { age, id, mother, tame, milk } = *saved;
        let life = young::Life { age, id, mother, tame, milk };
        let last = &mut self.animals.ecology.last_id;
        *last = life.id.max(life.mother).max(*last);
        life
    }

    fn load_state(&mut self, state: &State, unclear: &mut Vec<String>) {
        self.rules = Rules { cheats: state.cheats, hardcore: state.hardcore };
        self.time = state.time;
        self.trade(&mut unguest(&state.me(), unclear));
        (self.player.chair, self.player.seated) = (state.chair, state.chair.is_some());
        self.world.start = state.start.unwrap_or(START);
        self.away = state.guests.iter().map(|g| unguest(g, unclear)).collect();
        self.fires.extend(state.fires.iter().map(|f| (f.at, f.fuel)));
        self.engines.extend(state.engines.iter().map(|e| (e.at, crate::engines::Engine::new(e.way, e.fuel))));
        for t in &state.torches {
            let kind = if t.kind.is_empty() { Some(TorchKind::Torch) } else { TorchKind::named(&t.kind) };
            let Some(kind) = known(kind, &t.kind, unclear) else { continue };
            self.torches.insert(t.at, Placed { kind, left: t.left, lit: t.lit });
        }
        // Bushes that someone planted were crops once. They're like any other now: what's there is up to their block.
        let is_bush = |c: &&Crop| Block::named(&c.sown).is_some_and(Block::is_bush);
        for c in state.crops.iter().filter(|c| !is_bush(c)) {
            let sown = if c.sown.is_empty() { Some(Sown::Barley) } else { Sown::named(&c.sown) };
            let Some(sown) = known(sown, &c.sown, unclear) else { continue };
            let sky = (!c.dark).then_some(1.0 - c.shade);
            let mut growth = sown.grown(c.growth, c.chill);
            growth.grown = growth.grown.max(c.grown);
            let crop = crate::Crop { sown, growth, indoors: c.indoors, sky };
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
            self.heat.restore(h.section, h.temperatures.clone());
        }
        for s in &state.smoke {
            self.heat.restore_smoke(&s.room, &s.smoky, s.amount);
        }
        self.load_animals(state, unclear);
    }

    /// One that no player was near. In older saves, that's other kinds too, which are only numbers now.
    fn load_roamer(&mut self, animal: Animal) {
        if animal.kind == Kind::IceDragon {
            self.animals.ecology.dragons.push(animal);
        }
    }

    /// Where a dragon lives, if that's one of the world's lairs, or else just stays.
    fn saved_lair(&self, at: DVec3) -> Lair {
        let at = crate::Point::from(at);
        let stays = Lair { at: at.floor().as_ivec3(), mouth: None, age: 0.0 };
        self.world.land.lair_near(at.xz(), 16.0).unwrap_or(stays)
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
            animal.lair = a.lair.map(|at| self.saved_lair(at));
            (animal.carries, animal.herd) = (carried(&a.carries, unclear), a.herd);
            (animal.dead_for, animal.cut) = (a.dead_for, a.cut);
            *places.last_mut().expect("it was just put there") = Some(self.animals.all.len());
            self.animals.all.push(animal);
        }
        for &SavedWalker { pos, yaw, formed } in &state.walkers {
            let mut walker = Animal::at(Kind::FrostWalker, pos);
            (walker.pos, walker.previous_pos, walker.yaw) = (pos.into(), pos.into(), yaw);
            walker.health *= formed;
            self.animals.all.push(walker);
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
            animal.lair = r.lair.map(|at| self.saved_lair(at));
            if let Some(prey) = r.prey.as_ref().and_then(|name| known(Kind::named(name), name, unclear)) {
                let mut prey = Animal::at(prey, animal.pos);
                prey.health = 0.0;
                animal.carcass = Some(Box::new(prey));
            }
            self.load_roamer(animal);
        }
        for b in &state.burrows {
            let Some(kind) = known(Kind::named(&b.kind), &b.kind, unclear) else { continue };
            let mut burrow = crate::burrows::Burrow::new(kind, b.way.clone());
            burrow.dug.extend(b.dug.iter().filter_map(|d| Some((d.at, known(Block::named(&d.was), &d.was, unclear)?))));
            self.animals.burrows.push(burrow);
        }
        let tame: HashSet<u32> = self.animals.all.iter().filter(|a| a.life.tame).map(|a| a.life.id).collect();
        let ecology = &mut self.animals.ecology;
        for a in &state.areas {
            ecology.known.insert(AreaPos::new(a.at.0, a.at.1));
        }
        for l in state.lodges.iter().filter(|l| l.out.length_squared() == 1) {
            let mut lodge = crate::lodges::Lodge::new(l.middle, l.out);
            (lodge.pile, lodge.felled) = (l.pile, l.felled.clone());
            ecology.lodges.all.push(lodge);
            ecology.lodges.dirty.insert(l.middle);
        }
        for n in &state.nests {
            let Some(kind) = known(Kind::named(&n.kind).filter(|k| k.nests().is_some()), &n.kind, unclear) else {
                continue;
            };
            let mut nest = crate::nests::Nest::new(kind, n.mother, n.pos.into());
            nest.place = n.y.map(|y| IVec3::new(n.pos.x.floor() as i32, y, n.pos.y.floor() as i32));
            nest.built = n.built;
            // Those in older saves were warm since they were laid.
            let old = n.eggs.iter().map(|laid| (state.time - laid, 0.0, tame.contains(&n.mother)));
            let eggs = old.chain(n.clutch.iter().map(|e| (e.warmed, e.cold, e.tame)));
            nest.eggs = eggs.map(|(warmed, cold, tame)| crate::nests::Egg { warmed, cold, tame }).collect();
            ecology.last_id = ecology.last_id.max(n.mother);
            ecology.nests.push(nest);
        }
        (ecology.time, ecology.has_dragons) = (state.ecology_time, state.all_dragons);
        self.populations.restore(state.numbers.clone());
        // Those that were built aren't on anything.
        for h in state.hives.iter().filter(|h| h.side.length_squared() <= 1) {
            let Hive { bees, gone, flowers, .. } = *h;
            let hive = crate::bees::Hive::new(h.place, h.side, h.honey);
            self.hives.push(crate::bees::Hive { bees, gone, flowers, ..hive });
        }
    }

    /// The chunks of a save that has them whole.
    fn load_whole(&mut self, save: &Save, unclear: &mut Vec<String>) {
        let world = &mut self.world;
        for (pos, chunk) in chunks(save) {
            let blocks = named(chunk, unclear);
            let block = |number: u16| blocks.get(usize::from(number)).copied().flatten();
            let Some(whole) = whole(chunk, block) else {
                unclear.push(format!("the chunk at {}, {}", pos.x, pos.z));
                continue;
            };
            let trees: Vec<_> = growing(pos, chunk, unclear).collect();
            if !trees.is_empty() {
                world.growing.insert(pos, trees);
            }
            world.restore(pos, whole, chunk.dens.clone());
        }
    }

    /// Those of an older one. Returns the ones that what beavers did wasn't saved with.
    fn convert_chunks(&mut self, save: &Save, originals: &Originals, unclear: &mut Vec<String>) -> HashSet<ChunkPos> {
        let world = &mut self.world;
        originals.places().for_each(|pos| world.add_original(originals, pos));
        chunks(save).for_each(|(pos, _)| world.add_original(originals, pos));
        for (pos, chunk) in chunks(save) {
            for tree in growing(pos, chunk, unclear).collect::<Vec<_>>() {
                world.regrow(tree);
            }
        }
        let mut unworked: HashSet<_> = world.chunks.all().copied().collect();
        for (pos, chunk) in chunks(save).filter(|(_, chunk)| chunk.changed) {
            let blocks = named(chunk, unclear);
            let block = |number: u16| blocks.get(usize::from(number)).copied().flatten();
            if let Some(whole) = whole(chunk, block) {
                if let Some(now) = world.chunks.edit(&pos) {
                    *now = whole;
                }
                unworked.remove(&pos);
            }
            for (&at, &number) in chunk.places.iter().zip(&chunk.blocks) {
                if let Some(block) = block(number) {
                    world.set(out_of(pos, at), block);
                }
            }
            world.forget_felled(pos);
            world.unsurveyed.insert(pos);
            world.chunks.pack(usize::MAX);
        }
        unworked
    }

    /// What's kept about chunks, once those are there. The order matters.
    fn load_chunks(&mut self, save: &Save) {
        let world = &mut self.world;
        let caught_up: HashSet<_> = save.state.caught_up.iter().copied().collect();
        for (pos, chunk) in chunks(save) {
            if let Some(step) = chunk.trees_at.or(chunk.tended.map(|_| saplings::steps(self.time))) {
                world.tended.insert(pos, step);
            }
            for &at in &chunk.stripped {
                world.forage.stripped.or_default(pos).insert(out_of(pos, at));
            }
            // In older saves, some were changed without anyone having been there. A year makes up for it.
            let is_old = save.state.version < WHOLE;
            let is_caught_up = caught_up.contains(&(pos.x, pos.z));
            let snowed = if is_caught_up { Some(save.state.caught_up_at) } else { chunk.snowed };
            if let Some(snowed) = snowed.or((is_old && chunk.changed).then_some(self.time - YEAR)) {
                world.snowed.insert(pos, snowed);
            }
            let mut borders = currents::Borders::default();
            for c in chunk.borders.iter().filter(|c| c.side < 4 && i32::from(c.along) < SIZE) {
                borders[c.side as usize].push(currents::Crossing { along: c.along.into(), y: c.y, flow: c.flow });
            }
            world.borders.insert(pos, borders);
            let mut within = chunk.currents.clone();
            within.sort_unstable();
            world.currents.insert(pos, within);
            let water = |w: &Water| heat::Water { top: w.top, bottom: w.bottom, ice: w.ice, warm: w.warm };
            let runs = chunk.waters.iter().map(|w| (w.columns, water(w)));
            let waters: Vec<_> = runs.flat_map(|(n, water)| std::iter::repeat_n(water, n.into())).collect();
            if waters.len() == (SIZE * SIZE) as usize {
                world.waters.insert(pos, waters);
            }
        }
        for p in save.state.bitten.iter().filter(|b| b.is_tree).map(|b| wrapped(b.at)) {
            world.forage.stripped.or_default(ChunkPos::of_block(p.x, p.z)).insert(p);
        }
        for m in &save.state.melting {
            let p = wrapped(m.at);
            let chunk = world.known_chunk(ChunkPos::of_block(p.x, p.z));
            let here = chunk.map(|c| c.at(p.with_y(p.y.clamp(0, HEIGHT - 1))));
            if here.is_some_and(|b| b.ice_layers().is_some()) {
                world.melting.insert(p, Melting { heat: m.heat, until: m.until });
            }
        }
        // After the blocks that it's around.
        for (pos, chunk) in chunks(save) {
            chunk.buried.iter().for_each(|&(at, layers)| world.bury(out_of(pos, at), layers.min(8)));
            chunk.fills.iter().for_each(|&(at, fill)| world.set_fill(out_of(pos, at), Some(fill.min(16))));
        }
    }
}

fn chunks(save: &Save) -> impl Iterator<Item = (ChunkPos, &Chunk)> {
    save.chunks.iter().map(|(&(x, z), chunk)| (ChunkPos::new(x, z), chunk))
}

/// The blocks that are in a chunk, by their number.
fn named(chunk: &Chunk, unclear: &mut Vec<String>) -> Vec<Option<Block>> {
    chunk.names.iter().map(|n| known(Block::named(n), n, unclear)).collect()
}

fn growing(pos: ChunkPos, chunk: &Chunk, unclear: &mut Vec<String>) -> impl Iterator<Item = saplings::Growing> {
    chunk.growing.iter().filter_map(move |g| {
        let species = known(Species::grown_named(&g.species), &g.species, unclear)?;
        let stage = [Stage::Sapling, Stage::Young, Stage::Full].get(usize::from(g.stage)).copied();
        let (ground, stage) = (out_of(pos, g.ground), stage.unwrap_or(Stage::Full));
        Some(saplings::Growing { ground, species, stage, age: g.age, height: g.height, most: g.most })
    })
}

/// The blocks of a chunk, if they were saved. Those that aren't in the game any more are gone.
fn whole(chunk: &Chunk, block: impl Fn(u16) -> Option<Block>) -> Option<crate::chunk::Chunk> {
    let all = (SIZE * SIZE * HEIGHT) as usize;
    let mut blocks = Vec::with_capacity(all);
    for &(number, count) in &chunk.runs {
        // Not one at a time, as there are over a hundred thousand.
        blocks.resize((blocks.len() + usize::from(count)).min(all + 1), block(number).unwrap_or_default());
    }
    let fits = blocks.len() == all && chunk.levels.len() == (SIZE * SIZE) as usize;
    let mut whole = fits.then(|| crate::chunk::Chunk::new(&blocks, chunk.levels.clone().into()))?;
    whole.set_lakes(chunk.lakes.clone().try_into().unwrap_or_default());
    // Those that are said by themselves come instead.
    for (&at, &number) in chunk.places.iter().zip(&chunk.blocks) {
        let p = out_of(ChunkPos::new(0, 0), at);
        if let Some(block) = block(number) {
            whole.set(p.x, p.y, p.z, block);
        }
    }
    Some(whole)
}

/// Notes what's no longer in the game.
fn known<T>(found: Option<T>, name: &str, unclear: &mut Vec<String>) -> Option<T> {
    if found.is_none() && !unclear.iter().any(|u| u == name) {
        unclear.push(name.into());
    }
    found
}

/// The log that a beaver carries.
fn carried(name: &Option<Name>, unclear: &mut Vec<String>) -> Option<Block> {
    name.as_ref().and_then(|name| known(Block::named(name), name, unclear))
}

fn roamer(of: &Animal) -> SavedRoamer {
    SavedRoamer {
        kind: of.kind.name().into(),
        pos: of.pos.xz().into(),
        food: of.food,
        health: of.health,
        hibernating: false,
        life: life(of.life),
        carries: None,
        lair: of.lair.map(|l| l.middle().into()),
        prey: of.carcass.as_ref().map(|c| c.kind.name().into()),
    }
}

fn sled_kind(s: &Sled, unclear: &mut Vec<String>) -> SledKind {
    let named = s.kind.as_ref().and_then(|name| known(Item::named(name), name, unclear)).and_then(SledKind::of);
    named.unwrap_or(if s.wheels { SledKind::Cart } else { SledKind::Sled })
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
            // Such as what the cursor held, from before there was armor, which has that slot now.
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
    all.iter().map(|w| Waypoint { at: w.at, sign: w.sign.name().into(), name: w.name.trim().into() }).collect()
}

fn waypoint(w: &Waypoint) -> crate::Waypoint {
    crate::Waypoint { at: w.at, sign: crate::Sign::named(&w.sign).unwrap_or_default(), name: w.name.clone() }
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
    pos yaw pitch falling health warmth food death died_at winters won bed inventory selected waypoints deaths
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
        died_at: p.died_at,
        winters: p.winters,
        won: p.won,
        bed: p.bed,
        inventory: slots(&inventory),
        selected: p.inventory.selected() as u32,
        waypoints: waypoints(&p.waypoints),
        deaths: p.deaths.clone(),
    };
    (guest, inventory)
}

fn unguest(g: &Guest, unclear: &mut Vec<String>) -> Person {
    let mut p = Person::new(PlayerId(g.id), g.pos);
    // That's a bit over the ground already.
    (p.player.pos, p.player.previous_pos) = (g.pos.into(), g.pos.into());
    (p.player.yaw, p.player.pitch, p.player.velocity.y) = (g.yaw, g.pitch, g.falling);
    (p.vitals.health, p.vitals.warmth, p.vitals.food) = (g.health, g.warmth, g.food);
    if let Some(death) = &g.death {
        p.vitals.health = 0.0;
        (p.death, p.died_at) = (Some(death_named(death)), g.died_at);
    }
    (p.winters, p.won, p.bed) = (g.winters, g.won, g.bed);
    fill(&mut p.inventory, &g.inventory, usize::MAX, unclear);
    p.inventory.clear_cursor();
    p.inventory.select(g.selected as usize);
    p.waypoints = g.waypoints.iter().map(waypoint).collect();
    p.deaths = g.deaths.clone();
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

    #[test]
    fn places_are_read_from_before_they_were_saved_as_exactly() {
        #[derive(serde::Serialize)]
        struct Old {
            pos: glam::Vec3,
        }
        let pos = glam::Vec3::new(-12_345.67, 80.25, 0.1);
        let read: SavedWalker = format::from_bytes(&format::to_bytes(&Old { pos }).unwrap()).unwrap();
        assert_eq!(read.pos, pos.as_dvec3());
    }
    use crate::climate::WINTER;
    use crate::{DAY, made};

    #[test]
    fn carts_from_before_there_were_trains_are_still_carts() {
        let kind = |kind: Option<Name>, wheels| sled_kind(&Sled { kind, wheels, ..Sled::default() }, &mut Vec::new());
        assert_eq!([false, true].map(|wheels| kind(None, wheels)), [SledKind::Sled, SledKind::Cart]);
        for is in SledKind::ALL {
            assert_eq!(kind(Some(is.item().name().into()), is.has_wheels()), is);
        }
    }

    /// Something of everything.
    fn everything() -> (State, Chunk) {
        let at = IVec3::new(3, 80, 5);
        let n = |name: &str| Name::from(name.to_string());
        let stored = Stored { item: n("berries"), batches: vec![Batch { rot: 0.25, count: 4 }], ..Stored::default() };
        let items = Slots {
            slots: vec![
                Slot { slot: 0, item: n("hatchet"), count: 1, worn: 9, bait: None },
                Slot { slot: 2, item: n("berries"), count: 7, worn: 0, bait: None },
            ],
            old: vec![OldFood { item: n("berries"), rot: 0.5, count: 3 }],
        };
        let loaded = Loaded { stored: Some(stored.clone()), ..Loaded::default() };
        let seat = Fitting { seat: true, loaded: None };
        let section = Section { width: 2, hull: Some(n(Hull::Hide.name())), room: vec![Some(seat), None] };
        let out = IVec3::X;
        let life = Life { age: 30.0, id: 5, mother: 2, tame: false, milk: 0.0 };
        let state = State {
            version: 1,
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
            died_at: None,
            winters: 2,
            won: true,
            bed: Some(at),
            chair: None,
            inventory: items.clone(),
            selected: 2,
            grass_age: 900.0,
            warm_age: Vec::new(),
            start: None,
            ecology_time: Some(12_300.0),
            waypoints: vec![Waypoint { at: at.truncate(), sign: n("house"), name: "home sweet home".into() }],
            deaths: vec![at.truncate()],
            fires: vec![Fire { at, fuel: 100.0 }],
            engines: vec![],
            torches: vec![Torch { at, left: 50.0, lit: true, ..Torch::default() }],
            crops: vec![Crop { at, growth: 5.0, chill: 1.0, indoors: false, dark: false, ..Crop::default() }],
            crates: vec![Crate { at, stored }],
            chests: vec![Chest { at, items, room: Some(12.0) }],
            tables: vec![],
            sleds: vec![Sled { pos: at.as_dvec3(), yaw: 1.0, crates: vec![Some(loaded), None], ..Sled::default() }],
            boats: vec![Boat { pos: at.as_dvec3(), water: 0.5, sections: vec![section; 3], ..Boat::default() }],
            drops: vec![Dropped { item: n("stick"), count: 3, pos: at.as_dvec3(), age: 4.0, ..Dropped::default() }],
            heat: vec![Heat { section: IVec3::new(0, 5, 0), temperatures: vec![7; 4096] }],
            smoke: Vec::new(),
            animals: vec![SavedAnimal {
                kind: n("deer"),
                pos: at.as_dvec3(),
                life: life.clone(),
                ..Default::default()
            }],
            // `regions::kept` tests them.
            numbers: None,
            roamers: vec![SavedRoamer { kind: n("wolf"), pos: DVec2::splat(900.0), life, ..Default::default() }],
            burrows: vec![Burrow { kind: n("rat"), way: vec![at], dug: vec![Dug { at, was: n("dirt") }] }],
            areas: vec![Area { at: (0, 0), greens: 0.1, moss: 0.2, snow: 3.0, ..Area::default() }],
            lodges: vec![Lodge { middle: at + IVec3::X * 500, out, pile: 2.0, felled: vec![at.truncate()] }],
            nests: vec![Nest { kind: n("goose"), mother: 7, pos: DVec2::splat(700.0), y: Some(70), ..Nest::default() }],
            hives: vec![Hive { place: at, side: out, honey: 2.0, gone: true, ..Hive::default() }],
            bitten: vec![Bitten { at, is_tree: false, age: 3.0 }],
            melting: vec![Ice { at: at + IVec3::Y, heat: 5.0, until: 12_000.0 }],
            walkers: vec![],
            all_dragons: false,
            caught_up: vec![(0, 0)],
            caught_up_at: 12_345.5,
            guests: vec![],
            player: 0,
        };
        let chunk = Chunk {
            changed: true,
            names: vec![n("planks"), n("block of ice")],
            places: vec![within(at), within(at + IVec3::Y)],
            blocks: vec![0, 1],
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
            tended: Some(1),
            // The rest wasn't in the first version.
            ..Chunk::default()
        };
        (state, chunk)
    }

    #[test]
    fn bushes_that_were_crops_are_like_any_other() {
        let mut sim = made::sim(1, 1);
        let p = sim.world.prepare(0, 0).floor().as_ivec3() + IVec3::X;
        let bare = crate::Berry::Raspberry.bush(false);
        sim.world.set(p, bare);
        let mut save = sim.save();
        let old = Crop { at: p, sown: bare.name().into(), grown: 0.5, indoors: true, ..Crop::default() };
        save.state.crops = vec![old];
        let sim = made::load(&save, 1).unwrap();
        assert!(sim.crops.is_empty() && sim.world.known_block(p) == Some(bare));
    }

    #[test]
    fn frost_walkers_from_before_they_were_animals_are_still_there() {
        let sim = Sim::empty(World::on_land(made::land(1), 1), Player::at(Vec3::new(8.0, 200.0, 8.0)));
        let mut save = sim.save();
        let old = SavedWalker { pos: DVec3::new(20.0, 200.0, 8.0), yaw: 1.0, formed: 0.5 };
        save.state.walkers = vec![old.clone()];
        let seen = |sim: &Sim| {
            let all = sim.animals.all.iter().map(|a| (a.kind, DVec3::from(a.pos), a.yaw, a.formed()));
            all.collect::<Vec<_>>()
        };
        let mut save = save.reread().unwrap();
        // Then they're saved like any other.
        for _ in 0..2 {
            let sim = Sim::load_on(&save, 1, Some(made::land(1))).unwrap();
            assert_eq!(seen(&sim), [(Kind::FrostWalker, old.pos, old.yaw, old.formed)]);
            save = sim.save().reread().unwrap();
        }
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
        let stays = Lair { at: IVec3::new(4000, 70, -7000), mouth: None, age: 0.0 };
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
        let home = crate::lairs::Lair { at: IVec3::new(60, 220, 8), mouth: None, age: 0.0 };
        sim.animals.all[0].lair = Some(home);
        let far = |sim: &Sim| sim.animals.all[0].pos.distance(home.middle());
        let before = far(&sim);
        (0..60).for_each(|_| sim.tick_animals());
        let [dragon, deer] = &sim.animals.all[..] else { panic!("one is gone") };
        assert!(dragon.has_in_grip(Grip::Held) && deer.pos.distance(dragon.pos) < 4.0);
        assert!(far(&sim) < before - 2.0, "{} of {before} left", far(&sim));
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
        // Berries have kinds since the first version.
        state.inventory.slots.truncate(1);
        state.inventory.old.clear();
        // It isn't in that world.
        state.bed = None;
        state.guests = vec![Guest { id: state.player + 1, ..state.me() }];
        let save = Save { state, ..Save::default() };
        let (sim, _) = Sim::load_noting(&save, 1, Some(made::land(1)), None).unwrap();
        let now = sim.save().state;
        assert_eq!((now.guests.len(), &now.guests[0]), (1, &save.state.guests[0]));
        assert_eq!(Guest { id: now.player + 1, ..now.me() }, now.guests[0]);
    }

    /// If this fails, then so will loading the worlds of players. What it loads is never to be written again.
    #[test]
    fn saves_of_the_first_version_load() {
        let (state, chunk): (State, Chunk) = from_bytes(include_bytes!("first-version.bin")).unwrap();
        assert!(state == everything().0 && chunk == everything().1);
        let mut save = Save { state, chunks: [((0, 0), chunk)].into(), ..Save::default() };
        let (sim, unclear) = Sim::load_noting(&save, 1, Some(made::land(1)), None).unwrap();
        // Berries have kinds since then, and there's more than barley, and than torches.
        let State { inventory, crates, chests, crops, torches, .. } = &mut save.state;
        let items = [inventory].into_iter().chain(chests.iter_mut().map(|c| &mut c.items));
        let names =
            items.flat_map(|i| i.slots.iter_mut().map(|s| &mut s.item).chain(i.old.iter_mut().map(|o| &mut o.item)));
        let names = names.chain(crates.iter_mut().map(|c| &mut c.stored.item));
        names.filter(|n| *n == "berries").for_each(|n| *n = "blueberries".into());
        crops.iter_mut().for_each(|c| c.sown = "barley".into());
        // How far along they are was in seconds.
        crops.iter_mut().for_each(|c| (c.grown, c.growth) = (c.growth / Sown::Barley.ripens(), 0.0));
        torches.iter_mut().for_each(|t| t.kind = "torch".into());
        assert_eq!(unclear, Vec::<String>::new());
        let (before, now) = (&save.state, sim.save().state);
        // The bed isn't there.
        assert_eq!((now.time, now.winters, now.won, now.bed), (before.time, 2, true, None));
        assert_eq!((now.health, now.warmth, now.food, now.falling), (50.0, 60.0, 70.0, -3.0));
        assert_eq!((&now.inventory, now.selected), (&before.inventory, 2));
        assert_eq!((&now.crates, &now.chests), (&before.crates, &before.chests));
        assert_eq!((now.sleds.len(), now.boats.len(), now.drops.len()), (1, 1, 1));
        assert_eq!((&now.fires, &now.torches, &now.crops), (&before.fires, &before.torches, &before.crops));
        assert_eq!((&now.waypoints, &now.deaths, &now.heat), (&before.waypoints, &before.deaths, &before.heat));
        assert_eq!(now.animals[0].life, before.animals[0].life);
        assert!(now.roamers.is_empty(), "those that no player was near are only numbers now");
        assert_eq!((&now.burrows, &now.lodges, &now.nests), (&before.burrows, &before.lodges, &before.nests));
        assert_eq!((&now.hives, &now.melting), (&before.hives, &before.melting));
        let now = &sim.save().chunks[&(0, 0)];
        let at = IVec3::new(3, 80, 5);
        assert_eq!((now.block(at), now.block(at + IVec3::Y)), (Some("spruce planks"), Some("block of ice")));
        // It has grown since.
        let grown = &save.chunks[&(0, 0)].growing[0];
        assert!(now.growing.iter().any(|g| g.ground == grown.ground && g.species == grown.species));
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
            changed: bool,
            names: Vec<Name>,
            places: Vec<u16>,
            blocks: Vec<u16>,
            something_else: Vec<Option<String>>,
        }
        // Fields that this version doesn't know, and without some that it does.
        let at = IVec3::new(3, 80, 5);
        let other = OtherChunk {
            changed: true,
            names: vec!["no such block".into(), "planks".into()],
            places: [at, at + IVec3::Y].map(|p| within(p) as u16).to_vec(),
            blocks: vec![0, 1],
            something_else: vec![Some("new".into()), None],
        };
        let chunk: Chunk = from_bytes(&to_bytes(&other).unwrap()).unwrap();
        let mut state = everything().0;
        state.inventory.slots[1].item = "no such item".into();
        state.animals[0].kind = "no such animal".into();
        let save = Save { state, chunks: [((0, 0), chunk)].into(), ..Save::default() };
        let (mut sim, unclear) = Sim::load_noting(&save, 1, Some(made::land(1)), None).unwrap();
        assert_eq!(unclear, ["no such item", "no such animal", "no such block"]);
        assert_eq!(sim.inventory.count(Item::Hatchet), 1);
        sim.world.prepare(at.x, at.z);
        assert_eq!(sim.world.at(at + IVec3::Y), Some(Block::Planks));

        let newer = State { version: VERSION + 1, ..everything().0 };
        assert!(Sim::load(&Save { state: newer, ..save }, 1).is_err());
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
