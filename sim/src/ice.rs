//! Ice: what blocks water is frozen to, by how thick its ice is (`heat/water.rs`), and what it carries.
//!
//! Ice isn't saved as blocks: to the rest of the world it's still water, and it's put back by how thick it is.

use crate::FLAT_SIDES;
use crate::body::{Body, columns_between};
use crate::chunk::{ChunkPos, SIZE, in_chunk, nth_column};
use crate::hash::HashMap;
use crate::heat::{DEEPEST, MELTING, UNFROZEN, Water, lets_air_by};
use crate::noise::noise_over;
use crate::snow::Past;
use crate::stress::Load;
use crate::water::FLOODS;
use crate::{Block, Player, Sim, Sled, Sound, World};
use glam::{IVec3, Vec3};

/// Seconds between turns of ice that isn't on water to melt, and after how many it's only known what the weather was.
const MELT_EVERY: f64 = 1.0;
const AWAY: f64 = 60.0;
/// How thick ice has to be to be seen, to carry something, and to be white, in blocks.
const THIN: f32 = 0.02;
pub const CARRIES: f32 = 0.25;
const THICK: f32 = 0.7;
/// By how much of that it differs from place to place.
const PATCHY: f32 = 0.35;
/// And by how many blocks besides.
const EARLY: f32 = 0.06;
/// The weight that any of it carries: a player with a bit on them. And how much thicker it has to be for each more than
/// that. White ice carries anything.
pub(crate) const UNNOTICED: f32 = 20.0;
const CARRIES_LOAD: f32 = 0.004;
/// How much thicker than it has to be it creaks, in blocks.
const CREAKS: f32 = 0.08;

impl Block {
    /// Water, even if there's ice on it that's too thin to carry anything.
    pub fn is_water(self) -> bool {
        matches!(self, Block::Water | Block::ThinIce)
    }

    /// How many layers of ice it is, 1 to 8, if that isn't on water.
    pub fn ice_layers(self) -> Option<u8> {
        Some(self.nth(Block::IceLayer1, Block::IceBlock)? + 1)
    }

    /// The block that's this many layers of ice: none is air.
    pub fn of_ice(layers: u8) -> Self {
        if layers == 0 { Block::Air } else { Block::IceLayer1.plus(layers.min(8) - 1) }
    }

    /// Less than a full block of it.
    pub fn is_low_ice(self) -> bool {
        self.ice_layers().is_some_and(|layers| layers < 8)
    }

    /// Ice that carries what's on it, on water or not.
    pub fn is_any_ice(self) -> bool {
        self.is_ice() || self.ice_layers().is_some()
    }

    /// Ice on water that carries what's on it.
    pub fn is_ice(self) -> bool {
        matches!(self, Block::Ice | Block::ThickIce)
    }
}

impl World {
    /// How thick the ice is in one place, on this water.
    fn ice_at(&self, p: IVec3, water: Water) -> f32 {
        let patch = noise_over(self.seed() ^ 0x1CED, p.x as f32, p.z as f32, 9.0);
        // Some freezes a bit before the rest, so that chunks' edges don't show.
        let first =
            (water.ice.min(1.0) - (water.top + water.warm) * EARLY / UNFROZEN) * (1.0 + PATCHY * patch) + EARLY * patch;
        first.min(1.0) + (water.ice - 1.0).max(0.0)
    }

    /// How thick the ice is on the water that this is the top of.
    fn ice_thickness(&self, p: IVec3) -> Option<f32> {
        let waters = self.waters.get(&ChunkPos::of_block(p.x, p.z))?;
        waters.get(nth_column(p.x, p.z)).map(|&water| self.ice_at(p, water))
    }

    /// Put the ice there is on this water, by its topmost block.
    pub(crate) fn show_ice(&mut self, p: IVec3, water: Water) {
        let thick = self.ice_at(p, water);
        let block = frozen(thick);
        let top = if block.is_frozen() { self.freezes_at(p) } else { p };
        self.freeze(top, block);
        // Below that, if it's thicker than a block, or was.
        for y in 1..DEEPEST {
            let p = top - IVec3::Y * y;
            let block = frozen(thick - y as f32);
            let Some(before) = self.at(p).filter(|b| b.is_wet()) else { break };
            if !block.is_frozen() && !before.is_frozen() {
                break;
            }
            self.freeze(p, block);
        }
    }

    /// Where the ice on a column of water forms, by the topmost block of that: level with ice beside it, or else in
    /// the block that ends the closest to the surface.
    fn freezes_at(&self, p: IVec3) -> IVec3 {
        let below = p - IVec3::Y;
        if self.at(p) != Some(Block::Water) || self.at(below) != Some(Block::Water) {
            return p;
        }
        let beside = FLAT_SIDES;
        let is_beside = |p: IVec3| beside.iter().any(|&side| self.at(p + side).is_some_and(Block::is_frozen));
        let fill = self.fill(p);
        let sinks = match (is_beside(p), is_beside(below)) {
            (false, true) => fill < FLOODS,
            (true, false) => fill < 1.0 - FLOODS,
            _ => fill < 0.5,
        };
        if sinks { below } else { p }
    }

    /// Put ice on water, or take it away.
    pub(crate) fn freeze(&mut self, p: IVec3, block: Block) {
        let pos = ChunkPos::of_block(p.x, p.z);
        let before = self.at(p);
        let set = |world: &mut Self, p: IVec3, block: Block| {
            if let Some(chunk) = world.chunks.edit(&pos) {
                let (x, z) = in_chunk(p.x, p.z);
                let was = chunk.get(x, p.y, z);
                chunk.set(x, p.y, z, block);
                world.tread(p, was, block);
                // It may be at the edge of the chunk, where it hides what's in the next one.
                world.log_change(p, false);
            }
        };
        if before != Some(block) {
            set(self, p, block);
            self.flow.frozen.push(p);
            // Lakes freeze and thaw all the time with nothing on them.
            if self.at(p + IVec3::Y).is_some_and(|b| b.holds()) {
                self.disturb(p, before, block);
            }
            // What's left of the water over it doesn't show.
            let above = p + IVec3::Y;
            if block.is_frozen() && self.at(above) == Some(Block::Water) {
                set(self, above, Block::Air);
            } else if block == Block::Water && self.has_fill(above) && self.at(above) == Some(Block::Air) {
                set(self, above, Block::Water);
            }
        }
        if !block.is_ice() {
            self.drop_into_water(p);
        }
        // The water that it was ice on has sunk.
        if block == Block::Water && before.is_some() && !self.flow.busy && self.is_over_water(p) {
            self.set_fill(p, None);
            self.set(p, Block::Air);
        }
    }

    /// What lies on water falls in, but for what's been built of snow.
    pub(crate) fn drop_into_water(&mut self, p: IVec3) {
        let above = p + IVec3::Y;
        let mut lying = above;
        while self.snow_at(lying).is_some_and(|snow| snow != (8, true)) {
            if self.at(lying).is_some_and(Block::stands_in_snow) {
                self.bury(lying, 0);
            } else {
                self.set_snow(lying, Block::Air);
            }
            lying.y += 1;
        }
        if self.at(above) == Some(Block::Sticks) {
            self.set_snow(above, Block::Air);
        }
        self.loosen(above);
    }

    /// Make a hole in the ice.
    pub fn break_ice(&mut self, p: IVec3) {
        self.set(p, Block::Water);
        self.flow.frozen.push(p);
        self.open_ice(p);
    }

    /// The same, as if there had been no ice before: a chunk isn't saved because of it.
    pub(crate) fn open_ice(&mut self, p: IVec3) {
        if let Some(waters) = self.waters.get_mut(&ChunkPos::of_block(p.x, p.z)).filter(|w| !w.is_empty()) {
            let water = &mut waters[nth_column(p.x, p.z)];
            *water = Water { top: 0.0, ice: 0.0, ..*water };
        }
        self.freeze(p, Block::Water);
        let mut below = p - IVec3::Y;
        while self.at(below).is_some_and(Block::is_frozen) {
            self.freeze(below, Block::Water);
            below.y -= 1;
        }
    }

    /// Take a block of ice off water, or what there is of one. If there's more, that floats up. Returns how many layers
    /// it is.
    pub fn mine_ice(&mut self, p: IVec3) -> u8 {
        let Some(&mut water) = self.water_at(p) else {
            self.break_ice(p);
            return 8;
        };
        // Not by how patchy it looks, or else putting it back and mining it again would make more.
        let layers = (water.ice * 8.0).round().clamp(1.0, 8.0) as u8;
        if water.ice <= 1.0 {
            self.break_ice(p);
            return layers;
        }
        let water = Water { ice: water.ice - 1.0, ..water };
        *self.water_at(p).expect("it was just there") = water;
        self.show_ice(p.with_y(self.water_top(p.x, p.z)), water);
        layers
    }

    /// Where ice that's put in water floats up to, and whether it's part of the ice on that then. Otherwise it's stopped
    /// by something.
    pub(crate) fn floats_to(&self, p: IVec3) -> (IVec3, bool) {
        let above = |p: &IVec3| Some(*p + IVec3::Y).filter(|&p| self.at(p).is_some_and(Block::is_wet));
        let column: Vec<_> = std::iter::successors(Some(p), above).collect();
        let top = column[column.len() - 1];
        if self.open_water(top).is_some() {
            return (top, true);
        }
        (column.into_iter().rev().find(|&p| !self.at(p).is_some_and(Block::is_ice)).unwrap_or(p), false)
    }

    /// Whether so many layers of ice lie in water that's deep enough for them to float, with air over it.
    fn is_sunk(&self, p: IVec3, layers: u8) -> bool {
        let above = p + IVec3::Y;
        let is_open = self.at(above).is_some_and(|b| lets_air_by(b) && !self.is_soaked_with(above, b));
        is_open && self.is_soaked(p) && self.fill(p) >= f32::from(layers) / 8.0 * 0.9
    }

    /// Let ice float up in water.
    pub fn float_ice(&mut self, p: IVec3, layers: u8) {
        let (to, joins) = self.floats_to(p);
        if !joins {
            return self.set(to, Block::of_ice(layers));
        }
        let pos = ChunkPos::of_block(to.x, to.z);
        self.waters.or_default(pos).resize((SIZE * SIZE) as usize, Water::default());
        let Some(water) = self.water_at(to) else { return };
        *water = Water { top: 0.0, ice: water.ice + f32::from(layers) / 8.0, ..*water };
        let water = *water;
        self.show_ice(to, water);
    }
}

/// What ice this thick is.
pub(crate) fn frozen(thick: f32) -> Block {
    match thick {
        t if t >= THICK => Block::ThickIce,
        t if t >= CARRIES => Block::Ice,
        t if t >= THIN => Block::ThinIce,
        _ => Block::Water,
    }
}

/// How thick ice has to be to carry a weight.
fn carries(weight: f32) -> f32 {
    CARRIES + CARRIES_LOAD * (weight - UNNOTICED).max(0.0)
}

/// Ice that isn't on water.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Melting {
    /// The heat that has gone into it since its last layer melted.
    pub heat: f32,
    /// Until when that's known.
    pub until: f64,
}

/// Where the surface of water would be under a body.
fn surface_under(world: &World, body: &Body) -> Vec<IVec3> {
    let (lo, hi) = body.cells();
    let columns = columns_between(lo, hi);
    columns.map(|(x, z)| IVec3::new(x, world.water_top(x, z), z)).collect()
}

impl Sim {
    /// Players fall through thin ice, and none forms around them. Nor is any left where sleds move through it.
    pub(crate) fn fall_through_ice(&mut self) {
        let moves = |s: &&Sled| s.falling > 1.0 || (s.pos - s.previous_pos).with_y(0.0) != Vec3::ZERO;
        let sleds = self.sleds.iter().filter(moves).map(Sled::body);
        let players = self.those_up().map(|p| p.player).filter(|p| !p.seated && !p.aboard);
        let bodies: Vec<_> = sleds.chain(players.map(Player::body)).collect();
        for body in bodies {
            let (lo, hi) = body.cells();
            for p in surface_under(&self.world, &body) {
                if (lo.y..=hi.y).contains(&p.y)
                    && let Some(ice) = self.world.at(p).filter(|&b| b == Block::ThinIce || b.is_ice())
                {
                    self.block_noise(Sound::Break, ice, p);
                    self.world.break_ice(p);
                }
            }
        }
    }

    /// Ice that isn't thick creaks and then breaks under who and what rests on it. Call it after they moved.
    pub(crate) fn strain_ice(&mut self, loads: &[Load]) {
        for load in loads {
            let mut creaks = None;
            for &(p, weight) in &load.blocks {
                // It may be on snow that's a whole block.
                let mut ice = p;
                while self.world.at(ice).is_some_and(Block::is_snow) {
                    ice.y -= 1;
                }
                let thick = self.world.ice_thickness(ice).filter(|_| self.world.at(ice) == Some(Block::Ice));
                let Some(thick) = thick else { continue };
                let needed = carries(weight);
                if thick < needed {
                    self.block_noise(Sound::Break, Block::Ice, ice);
                    self.world.break_ice(ice);
                } else if weight > UNNOTICED && thick < needed + CREAKS {
                    creaks = creaks.or(Some(ice));
                }
            }
            if let Some(ice) = creaks.filter(|_| load.steps) {
                self.block_noise(Sound::Creak, Block::Ice, ice);
            }
        }
    }

    /// Ice that isn't on water melts when it's warm, and floats up once it's in water. It has no heat of its own to lose
    /// before that: `heat/blocks.rs` keeps it from getting warmer than 0 degrees.
    pub(crate) fn melt_ice(&mut self) {
        let due = |(p, ice): (&IVec3, &Melting)| {
            (self.time - ice.until >= MELT_EVERY && self.world.at(*p).is_some()).then_some((*p, *ice))
        };
        let all: Vec<_> = self.world.melting.iter().filter_map(due).collect();
        // What was left behind at once has missed the same weather.
        let mut pasts: HashMap<u64, Past> = HashMap::default();
        for (p, Melting { mut heat, until }) in all {
            let Some(layers) = self.world.at(p).and_then(Block::ice_layers) else { continue };
            if self.world.at(p + IVec3::Y).is_some_and(Block::is_water) {
                self.world.set(p, Block::Air);
                self.world.float_ice(p + IVec3::Y, layers);
                continue;
            }
            if self.world.is_sunk(p, layers) {
                // That leaves the water.
                self.world.set(p, Block::Air);
                self.world.float_ice(p, layers);
                continue;
            }
            let seconds = self.time - until;
            heat += if seconds < AWAY {
                let cold = self.temperature(p) < -0.05;
                let into = || self.heat_into_ice(p, None) + self.heat.caught(p);
                if cold { 0.0 } else { into().max(0.0) * seconds as f32 }
            } else {
                let past = pasts.entry(until.to_bits()).or_insert_with(|| self.world.past_since(until));
                let air = past.over_water(p.as_vec3());
                let open = f32::from(!self.world.has_roof(p));
                let into = |air, sun| self.heat_into_ice(p, Some((air, sun * open))).max(0.0);
                air.heat(into)
            };
            let heat = self.melt_layers(p, heat);
            if let Some(ice) = self.world.melting.get_mut(&p) {
                *ice = Melting { heat, until: self.time };
            }
        }
    }

    /// Melt ice by some heat that went into it, from the top of what's stacked there. Returns what's left of that.
    fn melt_layers(&mut self, p: IVec3, mut heat: f32) -> f32 {
        const LAYER: f32 = MELTING / 8.0;
        while let Some(block) = self.world.at(p).filter(|b| b.ice_layers().is_some()) {
            let is_ice = |p: IVec3| self.world.at(p).is_some_and(|b| b.ice_layers().is_some());
            let (mut top, mut block) = (p, block);
            while is_ice(top + IVec3::Y) {
                top.y += 1;
                block = self.world.at(top).unwrap_or(block);
            }
            let layers = block.ice_layers().unwrap_or(1);
            // Snow would be left floating.
            let snowy = self.world.at(top + IVec3::Y).is_some_and(|b| b.lying_snow().is_some());
            let melts = if snowy { layers } else { 1 };
            if heat < LAYER * f32::from(melts) {
                break;
            }
            heat -= LAYER * f32::from(melts);
            if melts == layers {
                self.gather(top, block);
                self.world.drop_snow(top);
            } else {
                self.world.set(top, Block::of_ice(layers - melts));
            }
        }
        heat
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layers_that_water_flows_around_float_up_where_it_is_one_deep() {
        for (fill, layers, floats) in [(14, 4, true), (4, 6, false)] {
            let mut sim = crate::made::sim(1, 1);
            sim.world.prepare(0, 0);
            let p = IVec3::new(8, crate::made::GROUND + 20, 8);
            for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
                (-1..=1).for_each(|y| sim.world.set(p + IVec3::new(x, y, z), Block::Stone));
            }
            sim.world.set(p + IVec3::Y, Block::Air);
            sim.world.set(p, Block::Air);
            sim.world.set_soaked(p, Block::of_ice(layers), Some(fill));
            sim.time += 2.0 * MELT_EVERY;
            sim.melt_ice();
            assert_eq!(sim.world.is_soaked(p), !floats, "{:?}", sim.world.at(p));
            assert_eq!(sim.world.at(p).is_some_and(Block::is_wet), floats, "{:?}", sim.world.at(p));
        }
    }

    #[test]
    fn it_has_to_be_thicker_for_more() {
        assert_eq!(carries(0.0), CARRIES);
        assert_eq!(carries(UNNOTICED), CARRIES);
        assert!(carries(40.0) > carries(30.0) && carries(30.0) > CARRIES);
        // A full sled needs white ice.
        assert!(carries(180.0) > THICK);
    }
}
