//! Barley: sown on tilled soil, it ripens in two days, unless it freezes or is eaten. The ground freezes
//! at the end of autumn; from then on it only grows in a heated room, under a roof of leaves for light.

use crate::chunk::{HEIGHT, SIZE};
use crate::climate::{Season, Weather, withers};
use crate::hash::HashSet;
use crate::{Block, ChunkPos, DAY, Heat, Sim, World};
use glam::{IVec3, Vec3};
use std::sync::Arc;

/// How long it takes to ripen, in seconds.
pub const RIPENS: f32 = 2.0 * DAY as f32;
/// How long it takes to freeze, in seconds.
pub const FREEZES: f32 = 2.0 / 24.0 * DAY as f32;
/// Below this, barley freezes.
const FREEZING: f32 = 0.0;
/// How far around crops in a heated room chunks stay loaded, in chunks: enough for the whole room.
const KEPT: i32 = 3;
/// How many chunks a tick lose their berries and mushrooms to winter.
const CHUNKS_PER_TICK: usize = 8;

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct Crop {
    /// For how long it has grown, and for how long it has been freezing, in seconds.
    pub growth: f32,
    pub chill: f32,
    /// Whether it was in a heated room when it was last seen.
    pub indoors: bool,
    /// Whether daylight got to it then.
    pub lit: bool,
}

/// The chunks that stay loaded for a crop in a heated room.
fn kept_around(p: IVec3) -> impl Iterator<Item = ChunkPos> {
    ChunkPos::of_block(p.x, p.z).within(KEPT).into_iter()
}

impl Block {
    /// Barley, in any state.
    pub fn is_crop(self) -> bool {
        (Block::Barley1 as u8..=Block::FrozenBarley as u8).contains(&(self as u8))
    }

    /// Whether it can be tilled.
    fn is_tillable(self) -> bool {
        matches!(self, Block::Grass | Block::Dirt | Block::Needles | Block::Moss | Block::Lichen | Block::Mud)
    }
}

impl Crop {
    fn block(&self) -> Block {
        if self.chill >= FREEZES {
            return Block::FrozenBarley;
        }
        match self.growth / RIPENS {
            g if g >= 1.0 => Block::RipeBarley,
            g if g >= 0.6 => Block::Barley3,
            g if g >= 0.25 => Block::Barley2,
            _ => Block::Barley1,
        }
    }

    fn tick(&mut self, world: &World, heat: &Heat, weather: &Weather, p: IVec3, dt: f32) {
        if world.at(p).is_some() {
            self.lit = world.is_lit(p);
        }
        let ground = weather.ground(p.as_vec3());
        let room = heat.room_temperature(p);
        if room.is_none() && self.indoors && !kept_around(p).all(|pos| world.chunk(pos).is_some()) {
            // After loading a save, its room isn't all there yet.
            return;
        }
        self.indoors = room.is_some();
        // The ground keeps it from getting colder than that in a room that's cold.
        let temperature = room.map_or(ground, |t| t.max(ground));
        if temperature < FREEZING {
            self.chill += dt;
        } else if self.chill < FREEZES {
            self.chill = (self.chill - dt).max(0.0);
            if self.lit {
                self.growth += dt;
            }
        }
    }
}

impl World {
    /// Whether enough daylight gets to a cell for crops: through leaves and snow, but not through a roof.
    fn is_lit(&self, p: IVec3) -> bool {
        let lets_light_by = |b: Block| !(b.is_opaque() || b.is_cut()) || b.is_snow();
        (p.y + 1..HEIGHT).all(|y| self.block(p.x, y, p.z).is_none_or(lets_light_by))
    }

    /// Winter takes berries and mushrooms, in a few chunks at a time. These aren't changes to save.
    pub(crate) fn wither(&mut self) {
        let new: Vec<_> =
            self.chunks.keys().copied().filter(|p| !self.withered.contains(p)).take(CHUNKS_PER_TICK).collect();
        for pos in new {
            self.withered.insert(pos);
            if !withers((pos.z * SIZE) as f32) {
                continue;
            }
            let chunk = &self.chunks[&pos];
            let mut taken = Vec::new();
            for (x, z) in (0..SIZE).flat_map(|x| (0..SIZE).map(move |z| (x, z))) {
                for y in 0..HEIGHT {
                    match chunk.get(x, y, z) {
                        Block::BerryBush => taken.push((x, y, z, Block::BareBush)),
                        Block::Mushroom => taken.push((x, y, z, Block::Air)),
                        _ => {}
                    }
                }
            }
            if taken.is_empty() {
                continue;
            }
            let chunk = Arc::make_mut(self.chunks.get_mut(&pos).expect("it's loaded"));
            for &(x, y, z, block) in &taken {
                if block != Block::Air {
                    chunk.set(x, y, z, block);
                }
            }
            for (x, y, z, _) in taken.into_iter().filter(|t| t.3 == Block::Air) {
                let p = IVec3::new(pos.x * SIZE + x, y, pos.z * SIZE + z);
                match self.left_without(p) {
                    Block::Air => {
                        let chunk = Arc::make_mut(self.chunks.get_mut(&pos).expect("it's loaded"));
                        chunk.set(x, y, z, Block::Air);
                    }
                    snow => self.set_snow(p, snow),
                }
            }
            // One for all of it: the middle, as chunks around it needn't be drawn anew.
            self.log_change(IVec3::new(pos.x * SIZE + SIZE / 2, 0, pos.z * SIZE + SIZE / 2), false);
        }
    }
}

impl Sim {
    pub(crate) fn tick_crops(&mut self, dt: f32) {
        let weather = self.weather();
        let (world, heat) = (&mut self.world, &self.heat);
        self.crops.retain(|&p, crop| {
            // Dug up, eaten, built over or washed away.
            if world.at(p).is_some_and(|b| !b.is_crop()) {
                return false;
            }
            let before = world.at(p).unwrap_or(crop.block());
            crop.tick(world, heat, &weather, p, dt);
            if crop.block() != before {
                world.set(p, crop.block());
            }
            true
        });
        self.keep_crops_loaded();
        if self.season() != Season::Winter {
            self.world.withered.clear();
        }
    }

    /// Keep heated rooms with crops simulated while the player is away.
    pub(crate) fn keep_crops_loaded(&mut self) {
        let alive = self.crops.iter().filter(|(_, c)| c.indoors && c.chill < FREEZES);
        let chunks: HashSet<_> = alive.map(|(p, _)| ChunkPos::of_block(p.x, p.z)).collect();
        self.world.kept = chunks.into_iter().flat_map(|pos| pos.within(KEPT)).collect();
    }

    /// Till the ground that's looked at, along with the grass that grows on it. Returns where that was, if
    /// it was possible.
    pub(crate) fn till(&mut self, mut ground: IVec3) -> Option<IVec3> {
        while self.world.at(ground).is_some_and(Block::is_tall_grass) {
            ground.y -= 1;
        }
        let p = ground + IVec3::Y;
        let above = self.world.at(p)?;
        if !(above == Block::Air || above.is_tall_grass()) || !self.world.at(ground)?.is_tillable() {
            return None;
        }
        if above.is_tall_grass() {
            self.break_block(p, above);
        }
        self.world.set(ground, Block::Soil);
        Some(ground)
    }

    /// Sow barley on the tilled soil that's looked at. Returns whether that was possible.
    pub(crate) fn sow(&mut self, ground: IVec3) -> bool {
        let p = ground + IVec3::Y;
        let free = self.world.at(p) == Some(Block::Air) && p.y < HEIGHT;
        if !free || self.world.at(ground) != Some(Block::Soil) {
            return false;
        }
        self.world.set(p, Block::Barley1);
        self.crops.insert(p, Crop::default());
        true
    }

    /// The nearest barley that an animal would eat.
    pub(crate) fn crop_near(&self, pos: Vec3, within: f32) -> Option<IVec3> {
        let distance = |p: &IVec3| (p.as_vec3() + Vec3::new(0.5, 0.0, 0.5)).distance(pos);
        let edible = |p: &IVec3| self.world.at(*p).is_some_and(|b| b.is_crop() && b != Block::FrozenBarley);
        let near = self.crops.keys().copied().filter(|p| distance(p) < within && edible(p));
        near.min_by(|a, b| distance(a).total_cmp(&distance(b)))
    }
}
