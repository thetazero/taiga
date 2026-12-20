//! Crops, which are sown on tilled soil, and berry bushes that the player planted. How they grow, and what frost does to
//! them, is up to `plants`. In winter, crops only grow in a room that keeps the soil warm, under a roof that lets daylight in.

use crate::chunk::HEIGHT;
use crate::climate::Weather;
use crate::hash::HashSet;
use crate::paths::center;
use crate::plants::{self, Growth, Needs};
use crate::reeds::Stubble;
use crate::torus::near;
use crate::{Block, ChunkPos, DAY, Heat, Item, Point, Sim, TICK_RATE, World};
use glam::IVec3;
use serde::{Deserialize, Serialize};

/// How often it's looked up how much daylight gets to a crop, in ticks.
const LOOKS_UP: u32 = 5 * TICK_RATE as u32;
/// How far around crops in a room chunks stay loaded, in chunks: enough for the whole room.
const KEPT: i32 = 3;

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
    /// Planted as stubble.
    Stubble(Stubble),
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
            Sown::Stubble(stubble) => stubble.block(false).name(),
        }
    }

    pub(crate) fn named(name: &str) -> Option<Self> {
        let all = Self::FIELD.into_iter().chain(Berry::ALL.map(Sown::Bush)).chain(Stubble::ALL.map(Sown::Stubble));
        all.into_iter().find(|s| s.name() == name)
    }

    pub(crate) fn needs(self) -> &'static Needs {
        match self {
            Sown::Turnip => &plants::TURNIP,
            Sown::Barley | Sown::Flax => &plants::BARLEY,
            Sown::Cabbage => &plants::CABBAGE,
            Sown::Bush(_) => &plants::BERRIES,
            Sown::Stubble(_) => &plants::REEDS,
        }
    }

    /// How long it takes to ripen if it has all it needs, in seconds.
    pub fn ripens(self) -> f32 {
        self.needs().days * DAY as f32
    }

    /// How far along it is once it has grown for so many seconds of those, and been in a hard frost for so many.
    pub fn grown(self, seconds: f32, chill: f32) -> Growth {
        Growth { grown: (seconds / self.ripens()).clamp(0.0, 1.0), chill }
    }

    /// What it looks like, from 0 for just sown to 3 for ripe.
    pub fn stage(self, stage: usize) -> Block {
        match self {
            Sown::Bush(berry) => berry.bush(stage >= 3),
            Sown::Stubble(stubble) => stubble.block(stage >= 3),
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
        if let Sown::Stubble(stubble) = self {
            return [true, false].iter().any(|grown| stubble.block(*grown) == block);
        }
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
            Sown::Stubble(stubble) => Item::Block(stubble.block(false)),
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
            // That's up to `drops`, as for wild ones.
            Sown::Stubble(_) => vec![],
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
    pub growth: Growth,
    /// Whether it was in a room when it was last seen.
    pub indoors: bool,
    /// How much of the sky was open around it then, or `None` under a roof.
    pub sky: Option<f32>,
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
    /// Whether it froze for good.
    pub(crate) fn is_dead(&self) -> bool {
        self.growth.is_dead(self.sown.needs())
    }

    pub(crate) fn block(&self) -> Block {
        if self.is_dead() {
            return self.sown.state(STATES - 1);
        }
        self.sown.stage(match self.growth.grown {
            g if g >= 1.0 => 3,
            g if g >= 0.6 => 2,
            g if g >= 0.25 => 1,
            _ => 0,
        })
    }

    fn tick(&mut self, world: &World, heat: &Heat, weather: &Weather, p: IVec3, looks: bool, dt: f32) {
        if (looks || self.sky.is_none()) && world.at(p).is_some() {
            self.sky = world.open_sky(p);
        }
        let room = heat.room_temperature(p);
        if room.is_none() && self.indoors && !kept_around(p).all(|pos| world.chunk(pos).is_some()) {
            // After loading a save, its room isn't all there yet.
            return;
        }
        self.indoors = room.is_some();
        let soil = heat.temperature(world, weather, p - IVec3::Y);
        self.growth.pass(&self.sown.needs().at(p), soil, self.sky, 1.0, dt);
    }
}

impl Sim {
    pub(crate) fn tick_crops(&mut self, dt: f32) {
        let weather = self.weather();
        let (world, heat) = (&mut self.world, &self.heat);
        let ticks = self.ticks;
        self.crops.retain(|&p, crop| {
            // Dug up, eaten, built over or washed away.
            if world.at(p).is_some_and(|b| !crop.sown.is(b)) {
                return false;
            }
            let before = world.at(p).unwrap_or(crop.block());
            // Not all at once.
            let looks = ticks.wrapping_add((p.x + p.z) as u32).is_multiple_of(LOOKS_UP);
            crop.tick(world, heat, &weather, p, looks, dt);
            if crop.block() != before {
                world.set(p, crop.block());
            }
            true
        });
        if self.ticks.is_multiple_of(LOOKS_UP) {
            self.take_in_bushes();
        }
        let is_bush = |crop: &Crop| matches!(crop.sown, Sown::Bush(_) | Sown::Stubble(_));
        self.world.forage.sown = self.crops.iter().filter(|(_, crop)| is_bush(crop)).map(|(p, _)| *p).collect();
        self.keep_loaded();
    }

    /// From now on, wild bushes that a room was built around grow by how warm it is in there, like planted ones.
    fn take_in_bushes(&mut self) {
        let cells = self.heat.indoors().filter(|p| !self.crops.contains_key(p));
        let bushes: Vec<_> = cells.filter_map(|p| Some((p, self.world.at(p)?.bush()?))).collect();
        for (p, (berry, ripe)) in bushes {
            let growth = Growth { grown: f32::from(u8::from(ripe)), chill: 0.0 };
            self.crops.insert(p, Crop { sown: Sown::Bush(berry), growth, indoors: true, ..Crop::default() });
        }
    }

    /// Keep rooms with crops, and tame animals, simulated while the player is away.
    pub(crate) fn keep_loaded(&mut self) {
        let alive = self.crops.iter().filter(|(_, c)| c.indoors && !c.is_dead()).map(|(p, _)| *p);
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
    }

    /// The berries of a bush were taken, if the player planted it: more grow.
    pub(crate) fn picked_planted(&mut self, p: IVec3) {
        if let Some(crop) = self.crops.get_mut(&p) {
            crop.growth.grown = 0.0;
        }
    }

    /// An animal eats a crop, or the berries off a bush.
    pub(crate) fn eat_crop(&mut self, p: IVec3) {
        let left = match self.world.at(p).and_then(Block::bush) {
            Some((berry, _)) => berry.bush(false),
            None => {
                let cut = self.world.at(p).and_then(Block::cut);
                cut.unwrap_or_else(|| self.world.left_without(p))
            }
        };
        self.world.set(p, left);
        self.picked_planted(p);
    }

    /// The crops and planted berries around here that an animal would eat.
    pub(crate) fn crops_near(&self, pos: Point, within: f32) -> impl Iterator<Item = IVec3> {
        let distance = move |p: &IVec3| pos.distance(center(*p));
        let edible = |p: &IVec3| {
            self.world
                .at(*p)
                .is_some_and(|b| (b.is_crop() && !b.is_frozen_crop()) || b.is_ripe_bush() || b.cut().is_some())
        };
        let here = pos.floor().as_ivec3();
        self.crops.keys().copied().filter(move |p| distance(p) < within && edible(p)).map(move |p| near(p, here))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made;

    fn crop(sown: Sown) -> Crop {
        Crop { sown, sky: Some(1.0), ..Crop::default() }
    }

    fn frozen(sown: Sown) -> Crop {
        Crop { growth: sown.grown(0.0, plants::FREEZES), ..crop(sown) }
    }

    #[test]
    fn crops_look_like_how_far_along_they_are() {
        for sown in Sown::FIELD {
            let at = |grown: f32| Crop { growth: sown.grown(grown * sown.ripens(), 0.0), ..crop(sown) }.block();
            assert_eq!([0.0, 0.3, 0.7, 1.0].map(at), [0, 1, 2, 3].map(|stage| sown.stage(stage)));
            assert!(frozen(sown).block().is_frozen_crop());
        }
    }

    #[test]
    fn a_frozen_bush_is_only_bare() {
        let bush = Sown::Bush(Berry::Raspberry);
        assert_eq!(frozen(bush).block(), Berry::Raspberry.bush(false));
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
        let alive = Crop { indoors: true, ..crop(Sown::Barley) };
        assert_eq!(kept(alive), kept_around(p).count());
        assert_eq!(kept(Crop { indoors: false, ..alive }), 0);
        assert_eq!(kept(Crop { indoors: true, ..frozen(Sown::Barley) }), 0, "there's nothing left to wait for");
    }

    #[test]
    fn what_grows_in_a_room_waits_until_that_is_loaded() {
        let sim = made::sim(1, 1);
        let p = IVec3::new(900, 60, 900);
        let before = Crop { indoors: true, growth: Sown::Barley.grown(50.0, 0.0), ..crop(Sown::Barley) };
        let mut after = before;
        after.tick(&sim.world, &sim.heat, &sim.weather(), p, true, 10.0);
        assert!(after == before);
    }
}
