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
use crate::chunk::{HEIGHT, SIZE};
use crate::climate::{Forced, YEAR};
use crate::cover;
use crate::currents;
use crate::death::Death;
use crate::food::{self, Hung};
use crate::hash::HashSet;
use crate::heat;
use crate::ice::Melting;
use crate::kills::{Grip, Kill};
use crate::lairs::Lair;
use crate::land::Surveyed;
use crate::overview::share;
use crate::places::{PlaceSet, Places};
use crate::plants::Growth;
use crate::populations::NOW_HALF;
use crate::ranks::Sorts;
use crate::saplings;
use crate::skies::{self, Skies};
use crate::sleds::{Puller, SledKind};
use crate::stats::{Stat, Trek};
use crate::store::{Shelf, tell_left_out};
use crate::torches::{Placed, TorchKind};
use crate::torus::{settle, settle_chunk};
use crate::trains::{Link, Motor};
use crate::wood::Wood;
use crate::{
    Bait, Block, CHEST_FROM, ChunkPos, Flat, Inventory, Item, Land, Line, Origin, Person, Player, PlayerId, Rules, Sim,
    Sown, Stack, World, WorldGen, tables, young,
};
use glam::{DVec3, IVec3, Vec3};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use taiga_chunks::START;
use taiga_chunks::restored::{Restored, known};
pub(crate) use taiga_chunks::shelf::Squares;

/// Of saves that older versions of the game can't make sense of. New fields, blocks and so on don't need a new one.
pub(crate) const VERSION: u32 = 6;
/// Of worlds that aren't of the first world gen. Releases from before there were others would go on with that one's land, so
/// they mustn't open these.
const VERSION_OF_OTHER_LAND: u32 = 7;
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

/// Whether this version of the game can load what was saved as that one.
pub(crate) fn check_version(version: u32) -> Result<(), String> {
    check_since(version, OLDEST)
}

fn check_since(version: u32, oldest: u32) -> Result<(), String> {
    if version < oldest {
        Err("it's of an older version of the game, which this one can't open".into())
    } else if version > VERSION_OF_OTHER_LAND {
        Err("it's of a newer version of the game".into())
    } else {
        Ok(())
    }
}

impl State {
    /// What its land comes from.
    fn origin(&self) -> Result<Origin, String> {
        let worldgen = match &*self.worldgen {
            "" => WorldGen::V1,
            name => {
                WorldGen::named(name).ok_or(format!("its land is made by {name}, which this version doesn't have"))?
            }
        };
        Ok(Origin { worldgen, seed: self.seed })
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

/// The water in a chunk, by column, if it's known for all of them.
pub(crate) fn waters(saved: &[Water]) -> Option<Vec<heat::Water>> {
    let water = |w: &Water| heat::Water { top: w.top, bottom: w.bottom, ice: w.ice, warm: w.warm, holds: w.holds };
    let all: Vec<_> = saved.iter().flat_map(|w| std::iter::repeat_n(water(w), w.columns.into())).collect();
    (all.len() == (SIZE * SIZE) as usize).then_some(all)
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
            all.sort_by_rank(|v| v.0);
            all
        }
        let mut chunk = Chunk { snowed: self.snowed, soaks: true, ..Chunk::default() };
        (chunk.blocks, chunk.lakes) = self.blocks.to_saved();
        for run in self.waters.iter().flat_map(|w| w.chunk_by(|a, b| a == b)) {
            let heat::Water { top, bottom, ice, warm, holds } = run[0];
            chunk.waters.push(Water { columns: run.len() as u16, top, bottom, ice, warm, holds });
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
        chunk.growing.sort_by_rank(|g| g.ground);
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
            waters: self.chunks.waters.shared(&pos),
            buried: self.chunks.buried.shared(&pos),
            fills: self.chunks.fills.shared(&pos),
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
        let [blocks, waters, buried, fills] = self.chunks.all_unsaved();
        [
            blocks,
            waters,
            buried,
            fills,
            self.snowed.dirty(),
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

/// How much of something is how old, or one that has been used.
fn batches(stack: &Stack) -> Vec<Batch> {
    if stack.ages().is_empty() {
        return vec![Batch { rot: 0.0, count: stack.count(), worn: stack.worn(), bait: stack.bait().map(bait) }];
    }
    stack.ages().iter().map(|&(count, rot)| Batch { rot, count, ..Batch::default() }).collect()
}

fn bait(b: Bait) -> OldFood {
    OldFood { item: b.item.name().into(), rot: b.rot, count: b.count }
}

/// Some of an item, as it was saved. `worn` is how often those that have been used were.
fn stacks(item: Item, batch: &Batch, worn: &[u32], unclear: &mut Vec<String>) -> Vec<Stack> {
    let worn = worn.iter().filter(|&&worn| worn > 0 && item.durability().is_some()).take(batch.count as usize);
    let mut all: Vec<_> = worn.map(|&worn| Stack::new(item, 1).used(worn)).collect();
    all.extend(Stack::all(item, batch.count - all.len() as u32).into_iter().map(|stack| stack.aged(batch.rot)));
    if let (Some(first), Some(b)) = (all.first_mut(), batch.bait.as_ref().filter(|b| b.count > 0))
        && let Some(item) = known(Item::named(&b.item), &b.item, unclear).filter(|item| item.is_bait())
    {
        first.set_bait(Some(Bait { item, count: b.count, rot: b.rot }));
    }
    all
}

fn stored(s: &food::Stored) -> Stored {
    Stored {
        item: s.item().name().into(),
        batches: s.stacks.iter().flat_map(batches).collect(),
        room: s.room,
        worn: Vec::new(),
        smoked: s.smoked,
        dried: s.dried,
        ground: s.ground,
        hung_under_roof: s.hung.map(|h| h == Hung::UnderRoof),
        charcoal: s.charcoal,
        temperature: s.temperature,
        from_ore: s.from_ore,
        smelted: s.smelted,
    }
}

fn slots(inventory: &Inventory) -> Slots {
    let filled = (0..CHEST_FROM).filter_map(|slot| {
        let stack = inventory.stack(slot)?;
        let old = batches(stack).into_iter().filter(|b| b.rot > 0.0).collect();
        let (item, bait) = (stack.item().name().into(), stack.bait().map(bait));
        Some(Slot { slot: slot as u32, item, count: stack.count(), worn: stack.worn(), bait, old })
    });
    Slots { slots: filled.collect(), old: Vec::new() }
}

fn egg(e: &crate::nests::Egg) -> Egg {
    Egg { warmed: e.warmed, cold: e.cold, tame: e.tame, owner: e.owner.map(|p| p.0) }
}

fn unegg(e: &Egg) -> crate::nests::Egg {
    crate::nests::Egg { warmed: e.warmed, cold: e.cold, tame: e.tame, owner: e.owner.map(PlayerId) }
}

fn life(life: young::Life) -> Life {
    let young::Life { age, id, mother, tame, owner, milk, shorn, saddled, hearts, rested, stunted } = life;
    let owner = owner.map(|p| p.0);
    Life { age, id, mother, tame, owner, milk, shorn, saddled, hearts, rested: Some(rested), stunted }
}

/// Nothing is left of those that were eaten.
fn animals(all: &[Animal], names: &BTreeMap<u32, String>) -> Vec<SavedAnimal> {
    let left: Vec<_> = all.iter().filter(|a| !a.eaten).collect();
    let kill = |kill: Kill| {
        let animal = left.iter().position(|a| a.id == kill.id && a.is_dead())? as u32;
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
        // Food of each age by itself.
        let dropped = |stack: &Stack, pos: DVec3| {
            let item = stack.item().name();
            let one = move |Batch { rot, count, worn, bait }: Batch| {
                let item = item.into();
                Dropped { item, rot, count, worn, bait, pos, ..Dropped::default() }
            };
            batches(stack).into_iter().map(one)
        };
        let mut saved = |p: &Person| {
            let (guest, inventory) = guest(p);
            drops.extend(inventory.spilled().iter().flat_map(|stack| dropped(stack, guest.pos)));
            guest
        };
        let me = saved(&self.entities.me);
        let mut guests: Vec<_> = self.entities.me.others().chain(&self.away).map(saved).collect();
        guests.sort_by_key(|g| g.id);
        drops.extend(self.entities.drops.iter().flat_map(|d| {
            let (age, points) = (d.age.max(0.0), d.points.filter(|_| !d.flying));
            dropped(&d.stack, d.pos.into()).map(move |saved| Dropped { age, points, ..saved })
        }));
        // What blocks that are falling will give. Leaves may give no sticks.
        let falling = self.entities.falling_blocks.iter().flat_map(|f| f.gives.iter().map(move |g| (f.middle(), g)));
        drops.extend(falling.flat_map(|(p, stack)| dropped(stack, p.into())));

        let ecology = &self.animals.ecology;
        let roamers = ecology.dragons.iter().map(roamer).collect();
        // Those on their way are there.
        let mut all = self.entities.animals.clone();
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
        let Origin { worldgen, seed } = world.land.origin();
        State {
            version: if worldgen == WorldGen::V1 { VERSION } else { VERSION_OF_OTHER_LAND },
            seed,
            worldgen: worldgen.name().into(),
            hardcore: self.rules.hardcore,
            cheats: self.rules.cheats,
            advancements: self.rules.advancements,
            time: self.time,
            chair: self.entities.me.player.chair,
            rides: self.entities.me.player.rides,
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
                .entities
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
                    pulled: s.is_pulled_by(Puller::Player(self.entities.me.id)),
                    puller: 0,
                    team: s.team().collect(),
                    seat: s.seat,
                    ridden: s.rider == Some(self.entities.me.id),
                    crates: s.crates.iter().map(|c| c.as_ref().map(loaded)).collect(),
                })
                .collect(),
            boats: self.entities.boats.iter().map(|b| boat(b, self.entities.me.id)).collect(),
            drops,
            heat: (self.heat.saved(&self.world.chunks.heated))
                .map(|(section, t, extra)| Heat { section, temperatures: t.to_vec(), extra })
                .collect(),
            smoke: self
                .heat
                .saved_smoke(&self.world.chunks.heated)
                .map(|(room, smoky, amount)| Smoke { room, smoky, amount })
                .collect(),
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
                    clutch: n.eggs.iter().map(egg).collect(),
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
        self.world.chunks.save(&dirty);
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
        let origin = state.origin()?;
        if land.as_ref().is_some_and(|l| l.origin() != origin) {
            return Err("the land has another seed".into());
        }
        let land = land.unwrap_or_else(|| Arc::new(Land::new(origin)));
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
        let exists = |l: &crate::lodges::Lodge| l.chunks().all(|pos| self.around.world.exists(pos));
        self.around.animals.ecology.lodges.all.retain(exists);
        // What's as it was saved took nothing's place just now.
        self.world.broken.clear();
        self.world.beds_gone.clear();
        self.lose_missing_beds();
        self.entities.me.arriving = true;
        self.world.chunks.pack(usize::MAX);
    }

    fn load_life(&mut self, saved: &Life, kind: Kind, at: Flat) -> young::Life {
        let Life { age, id, mother, tame, owner, milk, shorn, saddled, hearts, rested, stunted } = *saved;
        let owner = owner.map(PlayerId);
        let rested = rested.unwrap_or_else(|| young::Life::rested_at(kind, at));
        let life = young::Life { age, id, mother, tame, owner, milk, shorn, saddled, hearts, rested, stunted };
        let last = &mut self.animals.ecology.last_id;
        *last = life.id.max(life.mother).max(*last);
        life
    }

    fn load_state(&mut self, state: &State, unclear: &mut Vec<String>) {
        self.rules = Rules { cheats: state.cheats, hardcore: state.hardcore, advancements: state.advancements };
        self.time = state.time;
        *self.entities.me = unguest(&state.me(), unclear);
        (self.entities.me.player.chair, self.entities.me.player.rides) = (state.chair, state.rides);
        self.entities.me.player.seated = state.chair.is_some() || state.rides.is_some();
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
            let candle = stored.item().torch().zip(l.left).map(|((kind, _), left)| Placed { kind, left, lit: l.lit });
            if let Some(slot) = self.tables.entry(l.at).or_default().0.get_mut(l.slot as usize) {
                *slot = Some(tables::Thing { stored, candle });
            }
        }
        self.signs.extend(state.signs.iter().map(|s| (s.at, s.text.clone())));
        for s in &state.sleds {
            let team = s.team.iter().copied().chain((s.puller > 0).then_some(s.puller)).map(Puller::Animal);
            let ropes = team.chain(s.pulled.then_some(Puller::Player(self.entities.me.id))).collect();
            let kind = sled_kind(s, unclear);
            let links = [s.coupled.0, s.coupled.1].map(|is| if is { Link::Coupled } else { Link::Open });
            let mut sled = crate::Sled {
                ropes,
                kind,
                seat: s.seat && !kind.has_wheels(),
                links,
                motor: s.fuel.map(Motor::new),
                rolling: s.rolling,
                ..crate::Sled::at(s.pos, s.yaw)
            };
            for (place, saved) in sled.crates.iter_mut().zip(&s.crates) {
                *place = saved.as_ref().map(|l| unloaded(l, unclear));
            }
            sled.rider = (s.ridden && (kind.has_wheels() || sled.seat)).then_some(self.entities.me.id);
            self.entities.me.player.seated |= sled.rider.is_some();
            self.entities.sleds.push(sled);
        }
        for b in &state.boats {
            let boat = unboat(b, self.entities.me.id, unclear);
            self.entities.me.player.seated |= !boat.rowers.is_empty();
            self.entities.boats.push(boat);
        }
        for d in &state.drops {
            let Some(item) = known(Item::named(&d.item), &d.item, unclear) else { continue };
            // In older saves, tools that there was no room for are one heap.
            let batch = Batch { rot: d.rot, count: d.count, worn: 0, bait: d.bait.clone() };
            for (i, stack) in stacks(item, &batch, &[d.worn], unclear).into_iter().enumerate() {
                let mut drop = crate::Drop::at(stack, d.pos);
                drop.yaw += i as f32;
                (drop.age, drop.points) = (d.age, d.points.and_then(Vec3::try_normalize));
                self.entities.drops.push(drop);
            }
        }
        for h in &state.heat {
            self.around.heat.with_heated(&mut self.around.world, |heat, _| {
                heat.restore(h.section, h.temperatures.clone(), &h.extra)
            });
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
            (animal.life, animal.bed) = (self.load_life(&a.life, kind, animal.pos.xz()), a.bed);
            if !a.name.is_empty() && animal.life.id > 0 {
                self.names.insert(animal.life.id, a.name.clone());
            }
            animal.lair = a.lair.map(|at| self.saved_lair(at, state));
            if kind == Kind::IceDragon && state.lairs.is_none() {
                // Nor could it get out of there.
                let p = animal.pos.floor().as_ivec3();
                let top = self.world.land.rough_ground(p.x, p.z) + 1;
                animal.pos.y = animal.pos.y.max(top as f32);
                animal.hold_still();
            }
            (animal.carries, animal.herd) = (carried(&a.carries, unclear), a.herd);
            // In older saves, they were still in one.
            animal.leave_herd_if_tame();
            (animal.dead_for, animal.cut) = (a.dead_for, a.cut);
            // How far it had risen isn't saved, and there may be no room yet for it to stand.
            if kind == Kind::Skeleton && !animal.is_dead() {
                animal.begin_to_rise();
            }
            *places.last_mut().expect("it was just put there") = Some(self.entities.animals.len());
            self.entities.animals.push(animal);
        }
        for (a, &place) in state.animals.iter().zip(&places) {
            let (Some(place), Some(saved)) = (place, &a.kill) else { continue };
            let Some(grip) = known(Grip::named(&saved.grip), &saved.grip, unclear) else { continue };
            let Some(killed) = places.get(saved.animal as usize).copied().flatten() else { continue };
            let kill = Kill { grip, ..Kill::of(&self.entities.animals[killed]) };
            self.entities.animals[place].kill = Some(kill);
        }
        for r in &state.roamers {
            let Some(kind) = known(Kind::named(&r.kind), &r.kind, unclear) else { continue };
            let mut animal = Animal::at(kind, DVec3::new(r.pos.x, 0.0, r.pos.y));
            (animal.food, animal.health, animal.life) =
                (r.food, r.health, self.load_life(&r.life, kind, animal.pos.xz()));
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
            if l.shown.is_none() && l.outdated {
                // It was never put into the world.
                continue;
            }
            let mut lodge = crate::lodges::Lodge::new(l.middle, l.out);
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
            nest.eggs = n.clutch.iter().map(unegg).collect();
            ecology.last_id = ecology.last_id.max(n.mother);
            ecology.nests.push(nest);
        }
        (ecology.time, ecology.has_dragons) = (state.ecology_time, state.all_dragons);
        self.populations.restore(state.numbers.clone());
        if state.numbers.as_ref().is_some_and(|numbers| !numbers.halved) {
            self.halve_animals(|kind| kind != Kind::IceDragon);
        }
        if state.numbers.as_ref().is_some_and(|numbers| !numbers.halved_small) {
            self.halve_animals(|kind| NOW_HALF.contains(&kind));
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

fn chunks(save: &Save) -> impl Iterator<Item = (ChunkPos, &Chunk)> {
    save.chunks.iter().map(|(&(x, z), chunk)| (ChunkPos::new(x, z), chunk))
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
    let mut stored = food::Stored::new(item);
    for b in &s.batches {
        let worn = if b.worn > 0 { &[b.worn] } else { &s.worn[..] };
        stacks(item, b, worn, unclear).into_iter().for_each(|stack| stored.add(stack));
    }
    let mut stored = food::Stored {
        room: s.room,
        smoked: s.smoked,
        dried: s.dried,
        ground: s.ground,
        charcoal: s.charcoal,
        temperature: s.temperature,
        from_ore: s.from_ore,
        smelted: s.smelted,
        ..stored
    };
    stored.hung = s.hung_under_roof.map(|roof| if roof { Hung::UnderRoof } else { Hung::InTheOpen });
    (stored.count() > 0).then_some(stored)
}

fn fill(inventory: &mut Inventory, saved: &Slots, size: usize, unclear: &mut Vec<String>) {
    let mut more = Vec::new();
    for s in saved.slots.iter().filter(|s| (s.slot as usize) < size) {
        let Some(item) = known(Item::named(&s.item), &s.item, unclear) else { continue };
        let batch = Batch { rot: 0.0, count: s.count, worn: 0, bait: s.bait.clone() };
        let mut all = stacks(item, &batch, &[s.worn], unclear).into_iter();
        let Some(mut first) = all.next() else { continue };
        for old in &s.old {
            first.make_old(old.count, old.rot);
        }
        // Such as what's in a slot that now only takes something else, or more torches with one that had burned.
        inventory.put_stack(s.slot as usize, first).into_iter().chain(all).for_each(|stack| more.push(stack));
    }
    more.into_iter().for_each(|stack| inventory.add_stack(stack));
    for old in &saved.old {
        if let Some(item) = Item::named(&old.item) {
            inventory.set_old(item, old.count, old.rot);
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
    pos yaw pitch falling health warmth food died_of killer died_at winters won bed inventory selected called waypoints
    deaths times_died stats treks earned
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
        health: p.player.health,
        warmth: p.vitals.warmth,
        food: p.vitals.food,
        died_of: p.death,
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
        stats: p.stats.rows().map(|(stat, of, count)| counted(stat, of, count)).collect(),
        treks: p.treks.iter().map(|t| DVec3::new(t.at, t.from, t.to)).collect(),
        earned: p.earned.iter().cloned().collect(),
    };
    (guest, inventory)
}

fn counted(stat: Stat, of: &str, count: f64) -> Counted {
    Counted { stat: stat.name().into(), of: of.to_string().into(), count }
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
    (p.player.health, p.vitals.warmth, p.vitals.food) = (g.health, g.warmth, g.food);
    // Who has no health is dead: see `die`. Older saves don't say of what.
    let died_of = g.died_of.or((g.health <= 0.0).then_some(Death::Unknown));
    if died_of.is_some() {
        p.player.health = 0.0;
        (p.death, p.killer, p.died_at) = (died_of, g.killer.clone(), g.died_at);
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
    for Counted { stat, of, count } in &g.stats {
        if let Some(stat) = Stat::named(stat) {
            p.stats.add_row(stat, of, *count);
        }
    }
    p.treks.iter_mut().zip(&g.treks).for_each(|(trek, t)| *trek = Trek { at: t.x, from: t.y, to: t.z });
    p.earned = g.earned.iter().cloned().collect();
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
    use crate::water::{around_block, sixteenths};
    use glam::DVec2;

    use crate::climate::WINTER;
    use crate::{DAY, SLOTS, made};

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
        let stored = Stored {
            item: n("blueberries"),
            batches: vec![Batch { rot: 0.25, count: 4, ..Batch::default() }],
            ..Stored::default()
        };
        let older = vec![Batch { rot: 0.5, count: 3, ..Batch::default() }];
        let items = Slots {
            slots: vec![
                Slot { slot: 0, item: n("hatchet"), count: 1, worn: 9, ..Slot::default() },
                Slot { slot: 2, item: n("blueberries"), count: 7, old: older, ..Slot::default() },
            ],
            old: Vec::new(),
        };
        let loaded = Loaded { stored: Some(stored.clone()), ..Loaded::default() };
        let seat = Fitting { seat: true, loaded: None };
        let section = Section { width: 2, hull: Some(n(Hull::Hide.name())), room: vec![Some(seat), None] };
        let out = IVec3::X;
        let life = Life {
            age: 30.0,
            id: 5,
            mother: 2,
            tame: true,
            owner: Some(1 << 100),
            milk: 0.0,
            shorn: 0.5,
            saddled: true,
            hearts: 2.5,
            rested: Some(1.5),
            stunted: 3.5,
        };
        let state = State {
            version: VERSION,
            seed: 1,
            worldgen: "v1".into(),
            hardcore: false,
            cheats: false,
            advancements: true,
            time: 12_345.5,
            pos: DVec3::new(8.5, 90.0, 8.5),
            yaw: 1.0,
            pitch: -0.5,
            falling: -3.0,
            health: 50.0,
            warmth: 60.0,
            food: 70.0,
            died_of: None,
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
            stats: vec![counted(Stat::Walked, "", 12.5), counted(Stat::Dug, "mushroom", 2.0)],
            treks: vec![DVec3::new(1.0, -2.0, 3.0), DVec3::ZERO],
            earned: vec!["Ahoy".into()],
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
                shown: Some((1, 0)),
                outdated: false,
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

    /// Or it would be as it was before, once the world is loaded again.
    #[test]
    fn a_chunk_is_saved_again_whatever_changes_in_it() {
        let mut sim = made::sim(1, 1);
        let changes: [(&str, fn(&mut World, ChunkPos)); 10] = [
            ("blocks", |world, _| _ = world.set(IVec3::new(3, 100, 3), Block::Planks)),
            ("snowed", |world, pos| world.snowed.insert(pos, 5.0)),
            ("waters", |world, pos| _ = world.chunks.waters.or_default(pos)),
            ("buried", |world, pos| _ = world.chunks.buried.or_default(pos)),
            ("fills", |world, pos| _ = world.chunks.fills.or_default(pos)),
            ("borders", |world, pos| _ = world.borders.or_default(pos)),
            ("currents", |world, pos| _ = world.currents.or_default(pos)),
            ("stripped", |world, pos| _ = world.forage.stripped.or_default(pos)),
            ("growing", |world, pos| _ = world.growing.or_default(pos)),
            ("tended", |world, pos| world.tended.insert(pos, 5)),
        ];
        let pos = ChunkPos::new(0, 0);
        let saved = |sim: &mut Sim| sim.snapshot(false).chunks.iter().map(|(pos, _)| *pos).collect::<Vec<_>>();
        assert!(saved(&mut sim).contains(&pos), "it's new");
        assert_eq!(saved(&mut sim), []);
        for (what, change) in changes {
            change(&mut sim.world, pos);
            assert_eq!(saved(&mut sim), [pos], "{what}");
        }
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
        (eaten.health, eaten.eaten, eaten.id) = (0.0, true, 1);
        let mut deer = Animal::at(Kind::Deer, at);
        (deer.health, deer.id) = (0.0, 2);
        let mut dragon = Animal::at(Kind::IceDragon, at);
        (dragon.life, dragon.id) = (young::Life::aged(100.0), 3);
        for grip in [Grip::Lies, Grip::Held, Grip::Eaten] {
            dragon.kill = Some(Kill { grip, ..Kill::of(&deer) });
            sim.entities.animals = vec![eaten.clone(), dragon.clone(), deer.clone()].into();
            let mut save = sim.save().reread().unwrap();
            // What's no longer in the game doesn't mix them up.
            save.state.animals.insert(0, SavedAnimal { kind: "no such animal".into(), ..SavedAnimal::default() });
            save.state.animals[1].kill.as_mut().unwrap().animal += 1;
            let mut again = Sim::load_noting(&save, 1, Some(made::land(1)), None).unwrap().0;
            let mut all = std::mem::take(&mut again.entities.animals);
            again.tend_kills(&mut all);
            let [dragon, deer] = &all[..] else { panic!("{} animals", all.len()) };
            assert!(dragon.has_in_grip(grip) && dragon.kill.unwrap().id == deer.id, "{grip:?}");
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
        let again = Sim::load_on(&sim.save(), 1, Some(made::land(1))).unwrap().around.animals.ecology;
        let [d] = &again.dragons[..] else { panic!("{} dragons", again.dragons.len()) };
        assert!(again.has_dragons && d.lair.unwrap().middle() == stays.middle() && d.pos.xz() == dragon.pos.xz());
        assert!(d.carcass.as_ref().is_some_and(|c| c.kind == Kind::Bear && c.is_dead()));
    }

    #[test]
    fn a_world_keeps_its_world_gen() {
        let origin = Origin { worldgen: WorldGen::V2, seed: 1 };
        let land = || Arc::new(Land::on(origin, Box::new(made::Around)));
        let mut save = Sim::on_land(land(), 1).save();
        assert_eq!(save.state.origin(), Ok(origin));
        // So that releases that don't know of it refuse it, but still open the others.
        assert_eq!([save.state.version, made::sim(1, 1).save().state.version], [7, 6]);
        assert!(Sim::load_on(&save, 1, Some(land())).is_ok() && Sim::load_on(&save, 1, Some(made::land(1))).is_err());
        // Older saves don't say.
        save.state.worldgen = "".into();
        assert_eq!(save.state.origin(), Ok(1.into()));
        save.state.worldgen = "v0".into();
        assert!(save.state.origin().unwrap_err().contains("v0"));
    }

    #[test]
    fn lairs_stay_where_they_were_picked() {
        let mut sim = made::sim(1, 1);
        let mut dragon = Animal::at(Kind::IceDragon, Vec3::new(3000.0, 0.0, -7000.0));
        let stays = Lair { at: IVec3::new(4000, 5, -7000), age: 0.0 };
        dragon.lair = Some(stays);
        sim.entities.animals = vec![Animal::at(Kind::IceDragon, stays.middle())].into();
        sim.animals.ecology.dragons = vec![dragon];
        let mut save = sim.save();
        let lair = Lair { at: IVec3::new(1000, 150, -8000), age: 90.0 };
        save.state.lairs = Some(vec![SavedLair { at: lair.at, age: lair.age }]);
        let load = |save: &Save| Sim::load_on(save, 1, Some(made::land(1))).unwrap();
        let again = load(&save);
        assert_eq!(again.world.land.lairs()[..], [lair]);
        assert_eq!(again.save().state.lairs, save.state.lairs);
        assert!(again.animals.ecology.dragons[0].lair.unwrap().middle() == stays.middle());

        assert_eq!(again.entities.animals[0].pos.y.floor() as i32, stays.at.y);

        // Older saves had none, and dragons in caves.
        save.state.lairs = None;
        let older = load(&save);
        let at = older.animals.ecology.dragons[0].lair.unwrap().at;
        let y = older.world.land.ground(at.x, at.z) + 1;
        assert!(Lair { at, age: 0.0 }.middle() == Lair { at: stays.at.with_y(y), age: 0.0 }.middle());
        assert_eq!(older.entities.animals[0].pos.y.floor() as i32, y);
    }

    #[test]
    fn a_dragon_flies_on_home_with_its_kill() {
        let mut sim = Sim::empty(World::on_land(made::land(1), 1), Player::at(Vec3::new(8.0, 200.0, 8.0)));
        let mut deer = Animal::at(Kind::Deer, Vec3::new(8.0, 220.0, 8.0));
        (deer.health, deer.id) = (0.0, 1);
        let mut dragon = Animal::at(Kind::IceDragon, deer.pos);
        // It's so hungry that it would hunt, if it had nothing.
        (dragon.life, dragon.food, dragon.id) = (young::Life::aged(100.0), 0.3, 2);
        dragon.health = dragon.life.health(dragon.kind);
        dragon.kill = Some(Kill { grip: Grip::Held, ..Kill::of(&deer) });
        sim.entities.animals = vec![dragon, deer].into();
        let mut sim = Sim::load_on(&sim.save().reread().unwrap(), 1, Some(made::land(1))).unwrap();
        sim.animals.spawning = false;
        let home = crate::lairs::Lair { at: IVec3::new(60, 220, 8), age: 0.0 };
        sim.entities.animals[0].lair = Some(home);
        let far = |sim: &Sim| sim.entities.animals[0].pos.distance(home.middle());
        let before = far(&sim);
        (0..60).for_each(|_| sim.tick_animals());
        let [dragon, deer] = &sim.entities.animals[..] else { panic!("one is gone") };
        assert!(dragon.has_in_grip(Grip::Held) && deer.pos.distance(dragon.pos) < 4.0);
        assert!(far(&sim) < before - 2.0, "{} of {before} left", far(&sim));
    }

    #[test]
    fn only_wild_ones_are_still_in_their_herd() {
        let mut sim = made::sim(1, 1);
        let mut wild = Animal::at(Kind::Deer, sim.entities.me.player.pos);
        wild.herd = Some(3);
        let mut tame = wild.clone();
        tame.life.tame = true;
        sim.entities.animals = vec![wild, tame].into();
        let again = made::load(&sim.save(), 1).unwrap();
        assert_eq!(again.entities.animals.iter().map(|a| a.herd).collect::<Vec<_>>(), [Some(3), None]);
    }

    #[test]
    fn what_older_saves_keep_beside_items_is_put_in_them() {
        let n = |name: &str| Name::from(name.to_string());
        let berries = |slot, count| Slot { slot, item: n("blueberries"), count, ..Slot::default() };
        let old = vec![OldFood { item: n("blueberries"), rot: 0.5, count: 5 }];
        let mut inventory = Inventory::default();
        fill(&mut inventory, &Slots { slots: vec![berries(0, 3), berries(4, 4)], old }, SLOTS, &mut Vec::new());
        assert_eq!([0, 4].map(|slot| inventory.ages_in(slot)), [&[(3, 0.5)][..], &[(2, 0.5), (2, 0.0)]]);

        let batches = vec![Batch { count: 3, ..Batch::default() }];
        let tools = Stored { item: n("hatchet"), batches, worn: vec![40, 25], ..Stored::default() };
        let tools = unstored(&tools, &mut Vec::new()).unwrap();
        assert_eq!(tools.stacks.iter().map(Stack::worn).collect::<Vec<_>>(), [40, 25, 0]);

        // Several torches, of which one had burned.
        let torches = Slot { slot: 2, item: n("torch"), count: 4, worn: 9, ..Slot::default() };
        let mut inventory = Inventory::default();
        fill(&mut inventory, &Slots { slots: vec![torches], ..Slots::default() }, SLOTS, &mut Vec::new());
        assert_eq!(
            [2, 0].map(|slot| (inventory.at(slot), inventory.uses_in(slot))),
            [(Some((crate::TORCH, 1)), 9), (Some((crate::TORCH, 3)), 0)]
        );
    }

    #[test]
    fn things_stay_on_tables() {
        let mut sim = made::sim(1, 1);
        let p = sim.entities.me.player.pos.floor().as_ivec3() + IVec3::Y * 20;
        sim.world.set(p, Block::LarchTable);
        assert!(sim.lay_on_table(p, 1, Stack::new(crate::LIT_CANDLE, 1).used(100)));
        assert!(sim.lay_on_table(p, 2, Stack::new(Item::Turnip, 1).aged(0.5)));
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
    fn a_sled_of_an_older_save_keeps_its_one_animal() {
        let one = Sled { puller: 5, ..Sled::default() };
        let team = Sled { team: vec![5, 7], ..Sled::default() };
        let state = State { sleds: vec![one, team], ..everything().0 };
        let (sim, _) = Sim::load_noting(&Save { state, ..Save::default() }, 1, Some(made::land(1)), None).unwrap();
        let teams: Vec<Vec<u32>> = sim.entities.sleds.iter().map(|sled| sled.team().collect()).collect();
        assert_eq!(teams, [vec![5], vec![5, 7]]);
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
        assert_eq!(sim.entities.me.inventory.count(Item::Hatchet), 1);
        sim.world.prepare(at.x, at.z);
        assert_eq!([at, at + IVec3::Y].map(|p| sim.world.at(p)), [Some(Block::Air), Some(Block::Planks)]);

        assert!(check_version(OLDEST).is_ok() && check_version(VERSION).is_ok());
        assert!(check_version(OLDEST - 1).unwrap_err().contains("older"));
        assert!(check_version(VERSION_OF_OTHER_LAND + 1).unwrap_err().contains("newer"));
    }

    #[test]
    fn animals_of_older_saves_do_not_all_have_young_at_once() {
        let mut sim = made::sim(1, 1);
        let mut load = |rested, x| {
            let saved = Life { age: 30.0, rested, ..Life::default() };
            sim.load_life(&saved, Kind::Hare, Flat::new(x, 0.0)).rested
        };
        assert_eq!(load(Some(1.5), 0.0), 1.5);
        let every = Kind::Hare.species().young.every;
        let soon = (0..100).filter(|i| load(None, *i as f32) > every / 2.0).count();
        assert!((30..70).contains(&soon), "{soon}");
    }

    #[test]
    fn schematics_are_pasted_from_versions_whose_worlds_are_too_old() {
        for (version, is_world, is_schematic) in
            [(3, false, false), (4, false, true), (5, false, true), (6, true, true), (7, true, true), (8, false, false)]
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
