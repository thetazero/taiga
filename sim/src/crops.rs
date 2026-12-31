//! Crops, which are sown on tilled soil. How they grow, and what frost does to them, is up to `plants`. All other plants are
//! up to `wild`, also bushes and clover that someone planted.
//! They go by the kind of ground they're on, and nothing else about the soil: they ripen twice as fast in dark earth as in dirt,
//! and faster still where a bone was used on it, until one that's ripe is harvested there.
//! Tilled soil that's too cold for crops is another block, so that everyone sees it. That's the only place that goes by how warm
//! it is: frozen soil is what kills crops, and what can't be sown on.
//! In winter, crops only grow in a room that keeps the soil warm, under a roof that lets daylight in.

use crate::chunk::{Chunk, HEIGHT};
use crate::chunk_manager::{ChunkEvent, ChunkListener};
use crate::climate::Weather;
use crate::hash::HashSet;
use crate::jobs::Job;
use crate::paths::center;
use crate::places::PlaceSet;
use crate::plants::{self, Growth, Needs};
use crate::torus::near;
use crate::{Block, ChunkPos, DAY, Heat, Point, Sim, TICK_RATE, World};
use glam::IVec3;
pub use taiga_matter::crops::*;

/// Of how many times that crops grow, there's one in which it's looked up how much daylight gets to each. That's every 5 seconds.
const LOOKS_UP: u32 = 5 * TICK_RATE as u32 / Job::Crops.ticks();
/// How far around crops in a room chunks stay loaded, in chunks: enough for the whole room.
const KEPT: i32 = 3;

/// How well ground that wasn't seen yet suits crops: as well as dirt.
const UNSEEN: f32 = 0.5;

/// What a bush becomes next, or `None` if it's gone then, and how many warm days that takes on average. `sky` is how much
/// of it is open around the bush, or `None` under a roof. Nothing more becomes of one with berries, as long as it has light.
pub(crate) fn next(bush: Bush, sky: Option<f32>) -> Option<(Option<Bush>, f32)> {
    let (is_dark, light) = (plants::is_deep_shade(sky), plants::BERRIES.light.of(sky));
    Some(match bush {
        Bush::Dead => (None, plants::BUSH_ROTS),
        Bush::Unhealthy if is_dark => (Some(Bush::Dead), plants::BUSH_DIES),
        _ if is_dark => (Some(Bush::Unhealthy), plants::BUSH_SICKENS),
        Bush::Unhealthy => (Some(Bush::Bare), plants::BUSH_RECOVERS / light),
        Bush::Young => (Some(Bush::Bare), plants::BUSH_GROWS / light),
        Bush::Bare => (Some(Bush::Ripe), plants::BERRIES.days / light),
        Bush::Ripe => return None,
    })
}

/// The same for any block that stays when it's picked: bushes and clover. Clover only waits in the dark.
pub(crate) fn regrows_to(block: Block, sky: Option<f32>) -> Option<(Option<Block>, f32)> {
    if let Some((berry, bush)) = block.bush() {
        return next(bush, sky).map(|(next, days)| (next.map(|bush| berry.bush(bush)), days));
    }
    let light = plants::CLOVER.light.of(sky);
    (block == Block::SmallClover && light > 0.0).then(|| (Some(Block::Clover), plants::CLOVER_GROWS / light))
}

pub(crate) fn needs(sown: Sown) -> &'static Needs {
    match sown {
        Sown::Turnip => &plants::TURNIP,
        Sown::Barley | Sown::Flax => &plants::BARLEY,
        Sown::Cabbage => &plants::CABBAGE,
    }
}

/// How long a crop takes to ripen if it has all it needs, in seconds.
pub fn ripens(sown: Sown) -> f32 {
    needs(sown).days * DAY as f32
}

/// How far along it is once it has grown for so many seconds of those, and been in a hard frost for so many.
pub fn grown(sown: Sown, seconds: f32, chill: f32) -> Growth {
    Growth { grown: (seconds / ripens(sown)).clamp(0.0, 1.0), chill }
}

/// What ground is when it's this warm: tilled soil freezes and thaws.
fn when(ground: Block, warm: f32) -> Block {
    ground.frozen_soil(plants::is_soil_frozen(warm, ground.is_frozen_soil()))
}

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct Crop {
    pub sown: Sown,
    pub growth: Growth,
    /// Whether it was in a room when it was last seen.
    pub indoors: bool,
    /// How much of the sky was open around it then, or `None` under a roof.
    pub sky: Option<f32>,
    /// What it was on then, or `None` if it wasn't seen yet.
    pub ground: Option<Block>,
}

/// Where there's tilled soil in loaded chunks.
#[derive(Default)]
pub(crate) struct Tilled(PlaceSet<IVec3>);

impl Tilled {
    pub(crate) fn change(&mut self, p: IVec3, before: Block, after: Block) {
        if after.is_tilled() {
            self.0.insert(p);
        } else if before.is_tilled() {
            self.0.remove(&p);
        }
    }

    #[cfg(test)]
    pub(crate) fn places(&self) -> impl Iterator<Item = &IVec3> {
        self.0.iter()
    }

    pub(crate) fn find_in(&mut self, pos: ChunkPos, chunk: &Chunk) {
        self.0.extend(chunk.filled().filter(|(_, b)| b.is_tilled()).map(|(i, _)| Chunk::cell(pos, i)));
    }
}

impl ChunkListener for Tilled {
    fn hear(&mut self, events: &[ChunkEvent]) {
        self.0.hear(events);
    }
}

/// The chunks that stay loaded for a crop in a room, or for a tame animal.
pub(crate) fn kept_around(p: IVec3) -> impl Iterator<Item = ChunkPos> {
    ChunkPos::of_block(p.x, p.z).around(KEPT)
}

impl Crop {
    /// Whether it froze for good.
    pub(crate) fn is_dead(&self) -> bool {
        self.growth.is_dead()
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

    /// How well the ground suits it, 0 to 1: by how much food is in that kind of ground, as for trees.
    fn fit(&self) -> f32 {
        self.ground.map_or(UNSEEN, |ground| ground.feeds().map_or(0.0, |(_, food)| food))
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
        // Where nothing is loaded, nothing else has it freeze.
        self.ground = world.at(p - IVec3::Y).or(self.ground.map(|ground| when(ground, soil)));
        let needs = needs(self.sown).at(p).fertilized(self.ground.is_some_and(Block::is_fertilized));
        let is_frozen = self.ground.map_or(needs.is_frost(soil), Block::is_frozen_soil);
        self.growth.pass(&needs, (soil, is_frozen), self.sky, self.fit(), dt);
    }
}

/// Whether it's looked up how much daylight gets to the crop here, when crops grow for the so-manieth time. Not for all at once.
fn looks_up(p: IVec3, turn: u32) -> bool {
    turn % LOOKS_UP == (p.x + p.z).rem_euclid(LOOKS_UP as i32) as u32
}

impl Sim {
    /// Tilled soil freezes and thaws, once it's known how warm the ground is: on land that has just loaded, it isn't yet.
    fn freeze_soil(&mut self) {
        let weather = self.weather();
        let turns = |&p: &IVec3| {
            let before = self.world.at(p)?;
            let after = when(before, self.heat.temperature(&self.world, &weather, p));
            (after != before).then_some((p, after))
        };
        let turned: Vec<_> =
            self.world.tilled.0.iter().filter(|p| self.world.knows_ground(**p)).filter_map(turns).collect();
        turned.into_iter().for_each(|(p, block)| self.world.set(p, block));
    }

    pub(crate) fn tick_crops(&mut self, dt: f32) {
        self.freeze_soil();
        let weather = self.weather();
        let (world, heat) = (&mut self.world, &self.heat);
        let turn = self.ticks / Job::Crops.ticks();
        self.crops.retain(|&p, crop| {
            // Dug up, eaten, built over or washed away.
            if world.at(p).is_some_and(|b| !crop.sown.is(b)) {
                return false;
            }
            let before = world.at(p).unwrap_or(crop.block());
            crop.tick(world, heat, &weather, p, looks_up(p, turn), dt);
            if crop.block() != before {
                world.set(p, crop.block());
            }
            true
        });
        self.keep_loaded();
    }

    /// Keep rooms with crops, and animals that are tame or on the way to it, simulated while the player is away.
    pub(crate) fn keep_loaded(&mut self) {
        let alive = self.crops.iter().filter(|(_, c)| c.indoors && !c.is_dead()).map(|(p, _)| *p);
        let tame =
            self.animals.all.iter().filter(|a| a.life.is_kept() && !a.is_dead()).map(|a| a.pos.floor().as_ivec3());
        let chunks: HashSet<_> = alive.chain(tame).map(|p| ChunkPos::of_block(p.x, p.z)).collect();
        let kept = chunks.into_iter().flat_map(|pos| pos.within(KEPT)).collect();
        self.world.chunks.keep(kept);
    }

    /// The ground to till that's looked at, under the grass that grows on it, if it can be tilled, and whether it's frozen: then
    /// it's too hard for now.
    pub(crate) fn to_till(&self, mut ground: IVec3) -> Option<(IVec3, bool)> {
        while self.world.at(ground).is_some_and(Block::is_tall_grass) {
            ground.y -= 1;
        }
        let above = self.world.at(ground + IVec3::Y)?;
        self.world.at(ground)?.tilled()?;
        let is_frozen = self.world.knows_ground(ground) && plants::is_soil_frozen(self.temperature(ground), false);
        (above == Block::Air || above.is_tall_grass()).then_some((ground, is_frozen))
    }

    /// Till this ground, along with the grass that grows on it.
    pub(crate) fn till(&mut self, ground: IVec3) {
        let p = ground + IVec3::Y;
        if let Some(above) = self.world.at(p).filter(|b| b.is_tall_grass()) {
            self.break_block(p, above);
        }
        if let Some(tilled) = self.world.at(ground).and_then(Block::tilled) {
            self.world.set(ground, tilled);
        }
    }

    /// Sow something on the tilled soil that's looked at. Returns whether that was possible.
    pub(crate) fn sow(&mut self, ground: IVec3, sown: Sown) -> bool {
        let p = ground + IVec3::Y;
        let free = self.world.at(p) == Some(Block::Air) && p.y < HEIGHT;
        if !free || !self.world.at(ground).is_some_and(|b| b.is_tilled() && !b.is_frozen_soil()) {
            return false;
        }
        self.grow_crop(p, sown);
        true
    }

    /// Use a bone on the tilled soil that's looked at, or that's under the crop that's looked at. Like sowing, that takes soil that isn't frozen. Returns
    /// whether that was possible.
    pub(crate) fn fertilize(&mut self, mut ground: IVec3) -> bool {
        ground.y -= i32::from(self.world.at(ground).is_some_and(Block::is_crop));
        // It would be wasted under one that's ripe.
        if self.world.at(ground + IVec3::Y).is_some_and(Block::is_ripe_crop) {
            return false;
        }
        let is_plain = |b: &Block| b.is_tilled() && !b.is_frozen_soil() && !b.is_fertilized();
        let Some(soil) = self.world.at(ground).filter(is_plain) else { return false };
        self.world.set(ground, soil.fertilized(true));
        true
    }

    /// A ripe crop was harvested here, which uses up the bone in the soil.
    pub(crate) fn use_up_bone(&mut self, crop: IVec3) {
        let ground = crop - IVec3::Y;
        if let Some(soil) = self.world.at(ground).filter(|b| b.is_fertilized()) {
            self.world.set(ground, soil.fertilized(false));
        }
    }

    /// A crop begins to grow here.
    fn grow_crop(&mut self, p: IVec3, sown: Sown) {
        self.world.set(p, sown.stage(0));
        self.crops.insert(p, Crop { sown, ..Crop::default() });
    }

    /// The crops around here that an animal would eat, and that aren't under more than so many layers of snow.
    pub(crate) fn crops_near(&self, pos: Point, within: f32, deepest: f32) -> impl Iterator<Item = IVec3> {
        let distance = move |p: &IVec3| pos.distance(center(*p));
        let edible = move |p: &IVec3| self.world.has_plant(*p, deepest);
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
        Crop { growth: grown(sown, 0.0, plants::FREEZES), ..crop(sown) }
    }

    #[test]
    fn daylight_is_looked_up_for_every_crop_wherever_it_is() {
        for x in -20..20 {
            let looks = (0..2 * LOOKS_UP).filter(|&turn| looks_up(IVec3::new(x, 0, 3), turn)).count();
            assert_eq!(looks, 2, "{x}");
        }
    }

    #[test]
    fn crops_look_like_how_far_along_they_are() {
        for sown in Sown::FIELD {
            let at = |share: f32| Crop { growth: grown(sown, share * ripens(sown), 0.0), ..crop(sown) }.block();
            assert_eq!([0.0, 0.3, 0.7, 1.0].map(at), [0, 1, 2, 3].map(|stage| sown.stage(stage)));
            assert!(frozen(sown).block().is_frozen_crop());
        }
    }

    #[test]
    fn crops_go_by_the_kind_of_ground() {
        let on = |ground: Option<Block>| Crop { ground, ..crop(Sown::Barley) }.fit();
        let tilled = |ground: Block| on(ground.tilled());
        assert_eq!([Block::DarkEarth, Block::LushGrass].map(tilled), [1.0; 2]);
        assert_eq!([Block::Dirt, Block::Grass, Block::Moss, Block::Mud].map(tilled), [0.5; 4]);
        assert_eq!(on(None), tilled(Block::Dirt), "in an older save, until it's seen");
    }

    #[test]
    fn tilled_soil_freezes_when_crops_do_and_thaws_a_bit_warmer() {
        let becomes = |block: Block| [-3.1, -2.5, -1.9].map(|warm| when(block, warm));
        for (soil, frozen) in [
            (Block::Soil, Block::FrozenSoil),
            (Block::DarkSoil, Block::FrozenDarkSoil),
            (Block::FertileSoil, Block::FrozenFertileSoil),
        ] {
            assert_eq!(becomes(soil), [frozen, soil, soil]);
            assert_eq!(becomes(frozen), [frozen, frozen, soil]);
            assert_eq!((soil.earth(), soil.feeds()), (frozen.earth(), frozen.feeds()));
        }
        assert_eq!(becomes(Block::Dirt), [Block::Dirt; 3]);
        assert!(Sown::FIELD.iter().all(|sown| needs(*sown).is_frost(-3.1) && !needs(*sown).is_frost(-2.9)));
    }

    #[test]
    fn in_winter_soil_freezes_and_is_neither_tilled_nor_sown() {
        for (day, is_frozen) in [(0.5, false), (14.5, true)] {
            let mut sim = made::sim(1, 1);
            sim.time = day * DAY;
            // The ground gets as cold as it is by then.
            let mut sim = made::load(&sim.save(), 1).unwrap();
            made::settle(&mut sim);
            let ground = sim.world.prepare(0, 0).floor().as_ivec3() - IVec3::Y;
            sim.world.set(ground + IVec3::Y, Block::Air);
            sim.world.set(ground, Block::Dirt);
            assert_eq!(sim.to_till(ground), Some((ground, is_frozen)), "day {day}");
            sim.till(ground);
            sim.freeze_soil();
            assert_eq!(sim.world.at(ground), Some(if is_frozen { Block::FrozenSoil } else { Block::Soil }));
            assert_eq!(sim.sow(ground, Sown::Barley), !is_frozen);
        }
    }

    #[test]
    fn crops_grow_faster_with_a_bone_whatever_the_ground() {
        let mut sim = made::sim(1, 1);
        made::settle(&mut sim);
        let p = sim.world.prepare(0, 0).floor().as_ivec3();
        let weather = sim.weather();
        let mut grows = |soil: Block| {
            sim.world.set(p - IVec3::Y, soil);
            let mut crop = crop(Sown::Barley);
            crop.tick(&sim.world, &sim.heat, &weather, p, false, 10.0);
            crop.growth.grown
        };
        for soil in [Block::Soil, Block::DarkSoil] {
            let faster = grows(soil.fertilized(true)) / grows(soil);
            assert!((faster - plants::FERTILIZED).abs() < 0.01, "{soil:?}: {faster}");
        }
    }

    #[test]
    fn a_bone_is_used_on_a_crop_that_grows_but_not_on_a_ripe_one() {
        let mut sim = made::sim(1, 1);
        let p = sim.world.prepare(0, 0).floor().as_ivec3();
        for (stage, works) in [(0, true), (2, true), (3, false)] {
            sim.world.set(p, Sown::Barley.stage(stage));
            for looked_at in [p, p - IVec3::Y] {
                sim.world.set(p - IVec3::Y, Block::Soil);
                assert_eq!(sim.fertilize(looked_at), works, "stage {stage}");
                assert_eq!(sim.world.at(p - IVec3::Y), Some(Block::Soil.fertilized(works)));
            }
        }
    }

    #[test]
    fn soil_does_not_freeze_by_the_air_before_the_ground_is_known() {
        let mut sim = made::sim(1, 1);
        made::settle(&mut sim);
        let p = sim.world.prepare(0, 0).floor().as_ivec3() - IVec3::Y;
        sim.world.set(p, Block::Soil);
        sim.time = 14.5 * DAY;
        sim.world.chunks.grounds.clear();
        let warm = sim.temperature(p);
        assert_eq!(when(Block::Soil, warm), Block::FrozenSoil, "it counts as warm as the air: {warm}");
        sim.freeze_soil();
        assert_eq!(sim.world.at(p), Some(Block::Soil));
    }

    #[test]
    fn frozen_soil_kills_what_grows_on_it() {
        let mut sim = made::sim(1, 1);
        made::settle(&mut sim);
        let p = sim.world.prepare(0, 0).floor().as_ivec3();
        let weather = sim.weather();
        for (soil, dies) in [(Block::Soil, false), (Block::FrozenSoil, true)] {
            sim.world.set(p - IVec3::Y, soil);
            let mut crop = crop(Sown::Barley);
            crop.tick(&sim.world, &sim.heat, &weather, p, false, plants::FREEZES);
            assert_eq!(crop.is_dead(), dies, "{soil:?}");
        }
    }

    #[test]
    fn a_bush_bears_berries_as_fast_as_it_can_but_in_deep_shade() {
        let becomes = |bush: Bush, sky: f32| next(bush, Some(sky));
        for sky in [0.25, 0.3, 1.0] {
            assert_eq!(becomes(Bush::Bare, sky), Some((Some(Bush::Ripe), plants::BERRIES.days)), "{sky}");
            assert_eq!(becomes(Bush::Ripe, sky), None);
        }
        for bush in [Bush::Young, Bush::Bare, Bush::Ripe] {
            assert_eq!(becomes(bush, 0.2), Some((Some(Bush::Unhealthy), plants::BUSH_SICKENS)));
            assert_eq!(next(bush, None), becomes(bush, 0.2), "under a roof");
        }
    }

    #[test]
    fn clover_cut_once_a_day_gives_more_fodder_than_any_crop_with_a_bone() {
        // It grows back by chance.
        let clover = Block::Clover.worth() * (1.0 - (-1.0 / plants::CLOVER_GROWS).exp());
        for sown in Sown::FIELD {
            let crop = sown.stage(3).worth() / needs(sown).fertilized(true).days;
            assert!(clover > crop, "{sown:?}: {crop} kcal a day, and {clover} of clover");
        }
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
        let before = Crop { indoors: true, growth: grown(Sown::Barley, 50.0, 0.0), ..crop(Sown::Barley) };
        let mut after = before;
        after.tick(&sim.world, &sim.heat, &sim.weather(), p, true, 10.0);
        assert!(after == before);
    }
}
