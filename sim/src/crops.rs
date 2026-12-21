//! Crops: sown on tilled soil, they ripen in a few days, unless they freeze or are eaten. The ground freezes
//! at the end of autumn; from then on they only grow in a room that keeps that warm, under a roof that lets daylight in.
//!
//! Berry bushes that the player planted grow berries by the same rules, again and again. When it freezes, they only
//! lose those. Wild ones are up to `forage`.

use crate::chunk::{HEIGHT, SIZE};
use crate::climate::{Season, Weather, withers};
use crate::forage::GROWS_BACK;
use crate::hash::HashSet;
use crate::paths::center;
use crate::torus::near;
use crate::{Block, ChunkPos, DAY, Heat, Item, Point, Sim, World};
use glam::IVec3;
use serde::{Deserialize, Serialize};

/// How long it takes to freeze, in seconds.
pub const FREEZES: f32 = 2.0 / 24.0 * DAY as f32;
/// Below this, crops freeze.
const FREEZING: f32 = 0.0;
/// How far around crops in a room chunks stay loaded, in chunks: enough for the whole room.
const KEPT: i32 = 3;
/// How many chunks a tick lose their berries and mushrooms to winter.
const CHUNKS_PER_TICK: usize = 8;

/// How many blocks there are of each crop that's sown: its stages, and frozen.
const STATES: usize = 5;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Berry {
    Blueberry,
    Lingonberry,
    Raspberry,
}

impl Berry {
    pub const ALL: [Self; 3] = [Berry::Blueberry, Berry::Lingonberry, Berry::Raspberry];

    /// Which grow wild on some ground, if any do.
    pub(crate) fn on(ground: Block) -> Option<Self> {
        match ground {
            Block::Moss => Some(Berry::Blueberry),
            Block::Lichen | Block::SandyLichen => Some(Berry::Lingonberry),
            Block::Grass | Block::LushGrass => Some(Berry::Raspberry),
            _ => None,
        }
    }

    /// Its bush, with berries or without.
    pub fn bush(self, ripe: bool) -> Block {
        Block::ALL[Block::BlueberryBush as usize + 2 * self as usize + usize::from(ripe)]
    }
}

/// What the player sows or plants.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Sown {
    #[default]
    Barley,
    Turnip,
    Cabbage,
    Flax,
    Bush(Berry),
}

impl Sown {
    /// Those that are sown on tilled soil.
    pub const FIELD: [Self; 4] = [Sown::Barley, Sown::Turnip, Sown::Cabbage, Sown::Flax];

    /// What it's called in saves.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Sown::Barley => "barley",
            Sown::Turnip => "turnip",
            Sown::Cabbage => "cabbage",
            Sown::Flax => "flax",
            Sown::Bush(berry) => berry.bush(false).name(),
        }
    }

    pub(crate) fn named(name: &str) -> Option<Self> {
        let all = Self::FIELD.into_iter().chain(Berry::ALL.map(Sown::Bush));
        all.into_iter().find(|s| s.name() == name)
    }

    /// How long it takes to ripen, in seconds.
    pub fn ripens(self) -> f32 {
        let days = match self {
            Sown::Turnip => 1.5,
            Sown::Barley | Sown::Flax => 2.0,
            Sown::Cabbage => 2.5,
            Sown::Bush(_) => GROWS_BACK,
        };
        days * DAY as f32
    }

    /// What it looks like, from 0 for just sown to 3 for ripe.
    pub fn stage(self, stage: usize) -> Block {
        match self {
            Sown::Bush(berry) => berry.bush(stage >= 3),
            _ => self.state(stage.min(3)),
        }
    }

    /// One of those that's sown on soil, at a stage, or frozen.
    fn state(self, state: usize) -> Block {
        let i = Self::FIELD.iter().position(|&s| s == self).unwrap_or(0);
        Block::ALL[Block::Barley1 as usize + STATES * i + state]
    }

    /// Whether a block is this, in any state.
    fn is(self, block: Block) -> bool {
        block.crop() == Some(self) || block.bush().is_some_and(|(berry, _)| self == Sown::Bush(berry))
    }

    /// What's sown to get it. Bushes are planted whole.
    fn seed(self) -> Item {
        match self {
            Sown::Barley => Item::Grain,
            Sown::Turnip => Item::TurnipSeeds,
            Sown::Cabbage => Item::CabbageSeeds,
            Sown::Flax => Item::FlaxSeeds,
            Sown::Bush(berry) => Item::Block(berry.bush(false)),
        }
    }

    /// What's harvested of it: enough seeds to sow more than there was.
    fn harvest(self) -> Vec<(Item, u32)> {
        match self {
            // And its straw.
            Sown::Barley => vec![(Item::Grain, 3), (Item::Fiber, 2)],
            Sown::Turnip => vec![(Item::Turnip, 1), (Item::TurnipSeeds, 2)],
            Sown::Cabbage => vec![(Item::Cabbage, 1), (Item::CabbageSeeds, 2)],
            Sown::Flax => vec![(Item::Flax, 2), (Item::FlaxSeeds, 2)],
            Sown::Bush(berry) => vec![(Item::Berries(berry), 3)],
        }
    }
}

impl Item {
    /// What grows if it's sown on tilled soil.
    pub fn sows(self) -> Option<Sown> {
        match self {
            Item::DriedGrain => Some(Sown::Barley),
            _ => Sown::FIELD.into_iter().find(|s| s.seed() == self),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct Crop {
    pub sown: Sown,
    /// For how long it has grown, and for how long it has been freezing, in seconds.
    pub growth: f32,
    pub chill: f32,
    /// Whether it was in a room when it was last seen.
    pub indoors: bool,
    /// Whether daylight got to it then.
    pub lit: bool,
}

/// The chunks that stay loaded for a crop in a room, or for a tame animal.
pub(crate) fn kept_around(p: IVec3) -> impl Iterator<Item = ChunkPos> {
    ChunkPos::of_block(p.x, p.z).within(KEPT).into_iter()
}

impl Block {
    /// Which crop that's sown it is, in any state, and which state.
    fn crop_state(self) -> Option<(Sown, usize)> {
        let i = (self as usize).checked_sub(Block::Barley1 as usize)?;
        Some((*Sown::FIELD.get(i / STATES)?, i % STATES))
    }

    /// Which crop that's sown it is, in any state.
    pub fn crop(self) -> Option<Sown> {
        self.crop_state().map(|c| c.0)
    }

    pub fn is_crop(self) -> bool {
        self.crop().is_some()
    }

    pub fn is_ripe_crop(self) -> bool {
        self.crop_state().is_some_and(|c| c.1 == STATES - 2)
    }

    fn is_frozen_crop(self) -> bool {
        self.crop_state().is_some_and(|c| c.1 == STATES - 1)
    }

    /// Which berries grow on it, and whether there are any now, if it's a bush.
    pub fn bush(self) -> Option<(Berry, bool)> {
        let i = (self as usize).checked_sub(Block::BlueberryBush as usize)?;
        Some((*Berry::ALL.get(i / 2)?, i % 2 == 1))
    }

    pub fn is_bush(self) -> bool {
        self.bush().is_some()
    }

    pub fn is_ripe_bush(self) -> bool {
        self.bush().is_some_and(|b| b.1)
    }

    /// What it gives when it's harvested, or dug up before that, if it's a crop or a bush.
    pub(crate) fn harvest(self) -> Option<Vec<(Item, u32)>> {
        let (sown, ripe) = match self.bush() {
            Some((berry, ripe)) => (Sown::Bush(berry), ripe),
            None => (self.crop()?, self.is_ripe_crop()),
        };
        Some(if ripe { sown.harvest() } else { vec![(sown.seed(), 1)] })
    }
}

impl Crop {
    pub(crate) fn block(&self) -> Block {
        if self.chill >= FREEZES {
            return self.sown.state(STATES - 1);
        }
        self.sown.stage(match self.growth / self.sown.ripens() {
            g if g >= 1.0 => 3,
            g if g >= 0.6 => 2,
            g if g >= 0.25 => 1,
            _ => 0,
        })
    }

    fn tick(&mut self, world: &World, heat: &Heat, weather: &Weather, p: IVec3, dt: f32) {
        if world.at(p).is_some() {
            self.lit = world.is_lit(p);
        }
        let room = heat.room_temperature(p);
        if room.is_none() && self.indoors && !kept_around(p).all(|pos| world.chunk(pos).is_some()) {
            // After loading a save, its room isn't all there yet.
            return;
        }
        self.indoors = room.is_some();
        self.grow(heat.temperature(world, weather, p - IVec3::Y), dt);
    }

    /// Grow or freeze for a while. It's as warm as the soil.
    fn grow(&mut self, soil: f32, dt: f32) {
        if soil < FREEZING {
            self.chill += dt;
            if self.chill >= FREEZES && matches!(self.sown, Sown::Bush(_)) {
                // It starts over.
                (self.growth, self.chill) = (0.0, 0.0);
            }
        } else if self.chill < FREEZES {
            self.chill = (self.chill - dt).max(0.0);
            if self.lit {
                self.growth += dt;
            }
        }
    }
}

impl World {
    /// Whether enough daylight gets to a cell for crops.
    fn is_lit(&self, p: IVec3) -> bool {
        (p.y + 1..HEIGHT).all(|y| self.block(p.x, y, p.z).is_none_or(Block::lets_daylight_by))
    }

    /// Winter takes berries and mushrooms, in a few chunks at a time.
    pub(crate) fn wither(&mut self) {
        let new: Vec<_> =
            self.chunks.loaded().copied().filter(|p| !self.withered.contains(p)).take(CHUNKS_PER_TICK).collect();
        for pos in new {
            self.withered.insert(pos);
            if withers((pos.z * SIZE) as f32) {
                self.freeze_plants(pos);
            }
        }
    }
}

impl Sim {
    pub(crate) fn tick_crops(&mut self, dt: f32) {
        let weather = self.weather();
        let (world, heat) = (&mut self.world, &self.heat);
        self.crops.retain(|&p, crop| {
            // Dug up, eaten, built over or washed away.
            if world.at(p).is_some_and(|b| !crop.sown.is(b)) {
                world.forget_planted(p);
                return false;
            }
            let before = world.at(p).unwrap_or(crop.block());
            crop.tick(world, heat, &weather, p, dt);
            if crop.block() != before {
                world.set(p, crop.block());
            }
            true
        });
        self.keep_loaded();
        if self.season() != Season::Winter {
            self.world.withered.clear();
        }
    }

    /// Keep rooms with crops, and tame animals, simulated while the player is away.
    pub(crate) fn keep_loaded(&mut self) {
        let alive = self.crops.iter().filter(|(_, c)| c.indoors && c.chill < FREEZES).map(|(p, _)| *p);
        let tame = self.animals.all.iter().filter(|a| a.life.tame && !a.is_dead()).map(|a| a.pos.floor().as_ivec3());
        let chunks: HashSet<_> = alive.chain(tame).map(|p| ChunkPos::of_block(p.x, p.z)).collect();
        let kept = chunks.into_iter().flat_map(|pos| pos.within(KEPT)).collect();
        self.world.chunks.keep(kept);
    }

    /// Till the ground that's looked at, along with the grass that grows on it. Returns where that was, if
    /// it was possible.
    pub(crate) fn till(&mut self, mut ground: IVec3) -> Option<IVec3> {
        while self.world.at(ground).is_some_and(Block::is_tall_grass) {
            ground.y -= 1;
        }
        let p = ground + IVec3::Y;
        let above = self.world.at(p)?;
        let tilled = self.world.at(ground)?.tilled()?;
        if !(above == Block::Air || above.is_tall_grass()) {
            return None;
        }
        if above.is_tall_grass() {
            self.break_block(p, above);
        }
        self.world.set(ground, tilled);
        Some(ground)
    }

    /// Sow something on the tilled soil that's looked at. Returns whether that was possible.
    pub(crate) fn sow(&mut self, ground: IVec3, sown: Sown) -> bool {
        let p = ground + IVec3::Y;
        let free = self.world.at(p) == Some(Block::Air) && p.y < HEIGHT;
        if !free || !self.world.at(ground).is_some_and(Block::is_tilled) {
            return false;
        }
        self.grow_crop(p, sown);
        true
    }

    /// A crop or a bush begins to grow here.
    pub(crate) fn grow_crop(&mut self, p: IVec3, sown: Sown) {
        self.world.set(p, sown.stage(0));
        self.crops.insert(p, Crop { sown, ..Crop::default() });
        self.note_bushes();
    }

    /// Those that were planted aren't what grows in the wild.
    pub(crate) fn note_bushes(&mut self) {
        for (&p, _) in self.crops.iter().filter(|(_, c)| matches!(c.sown, Sown::Bush(_))) {
            self.world.note_planted(p);
        }
    }

    /// The berries of a bush were taken, if the player planted it: more grow.
    pub(crate) fn picked_planted(&mut self, p: IVec3) {
        if let Some(crop) = self.crops.get_mut(&p) {
            crop.growth = 0.0;
        }
    }

    /// An animal eats a crop, or the berries off a bush.
    pub(crate) fn eat_crop(&mut self, p: IVec3) {
        let left = match self.world.at(p).and_then(Block::bush) {
            Some((berry, _)) => berry.bush(false),
            None => self.world.left_without(p),
        };
        self.world.set(p, left);
        self.picked_planted(p);
    }

    /// The crops and planted berries around here that an animal would eat.
    pub(crate) fn crops_near(&self, pos: Point, within: f32) -> impl Iterator<Item = IVec3> {
        let distance = move |p: &IVec3| pos.distance(center(*p));
        let edible =
            |p: &IVec3| self.world.at(*p).is_some_and(|b| (b.is_crop() && !b.is_frozen_crop()) || b.is_ripe_bush());
        let here = pos.floor().as_ivec3();
        self.crops.keys().copied().filter(move |p| distance(p) < within && edible(p)).map(move |p| near(p, here))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made;

    fn crop(sown: Sown, lit: bool) -> Crop {
        Crop { sown, lit, ..Crop::default() }
    }

    #[test]
    fn crops_ripen_in_daylight() {
        for sown in Sown::FIELD {
            let mut crop = crop(sown, true);
            let mut seen = vec![crop.block()];
            for _ in 0..10 {
                crop.grow(5.0, sown.ripens() / 10.0 + 0.1);
                seen.push(crop.block());
            }
            seen.dedup();
            assert_eq!(seen, [0, 1, 2, 3].map(|stage| sown.stage(stage)));
        }
        let mut dark = crop(Sown::Barley, false);
        dark.grow(5.0, Sown::Barley.ripens());
        assert_eq!((dark.growth, dark.block()), (0.0, Block::Barley1));
    }

    #[test]
    fn crops_freeze_for_good_once_it_is_cold_for_long() {
        let mut crop = crop(Sown::Barley, true);
        crop.grow(-1.0, FREEZES * 0.9);
        assert_eq!((crop.block(), crop.growth), (Block::Barley1, 0.0));
        // It thaws.
        crop.grow(1.0, FREEZES);
        assert_eq!((crop.chill, crop.growth), (0.0, FREEZES));
        crop.grow(-1.0, FREEZES);
        assert_eq!(crop.block(), Block::FrozenBarley);
        crop.grow(1.0, FREEZES * 9.0);
        assert_eq!((crop.block(), crop.growth), (Block::FrozenBarley, FREEZES));
    }

    #[test]
    fn bushes_only_lose_their_berries_to_frost() {
        let sown = Sown::Bush(Berry::Raspberry);
        let mut bush = crop(sown, true);
        bush.grow(5.0, sown.ripens());
        assert!(bush.block().is_ripe_bush());
        bush.grow(-1.0, FREEZES);
        assert_eq!((bush.block(), bush.growth), (Berry::Raspberry.bush(false), 0.0));
        bush.grow(5.0, sown.ripens());
        assert!(bush.block().is_ripe_bush());
    }

    #[test]
    fn what_grows_in_a_room_stays_loaded() {
        let mut sim = made::sim(1, 1);
        let p = IVec3::new(900, 60, 900);
        let mut kept = |crop: Crop| {
            sim.crops.insert(p, crop);
            sim.keep_loaded();
            kept_around(p).filter(|pos| sim.world.chunks.is_kept(pos)).count()
        };
        let alive = Crop { indoors: true, ..crop(Sown::Barley, true) };
        assert_eq!(kept(alive), kept_around(p).count());
        assert_eq!(kept(Crop { indoors: false, ..alive }), 0);
        assert_eq!(kept(Crop { chill: FREEZES, ..alive }), 0, "there's nothing left to wait for");
    }

    #[test]
    fn what_grows_in_a_room_waits_until_that_is_loaded() {
        let sim = made::sim(1, 1);
        let p = IVec3::new(900, 60, 900);
        let before = Crop { indoors: true, growth: 50.0, ..crop(Sown::Barley, true) };
        let mut after = before;
        after.tick(&sim.world, &sim.heat, &sim.weather(), p, 10.0);
        assert!(after.indoors && (after.growth, after.chill) == (before.growth, before.chill));
    }
}
