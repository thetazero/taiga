//! Ice: what blocks water is frozen to, by how thick its ice is (`heat/water.rs`), and what it carries.
//!
//! A chunk isn't saved because its ice changed, as that's put back by how thick it is. Under a roof it isn't, so what's saved
//! of a chunk has its ice too, also around blocks.

use crate::FLAT_SIDES;
use crate::body::{Body, columns_between};
use crate::chunk::{ChunkPos, SIZE, in_chunk, nth_column};
use crate::hash::HashMap;
use crate::heat::{DEEPEST, MELTING, UNFROZEN, Water};
use crate::noise::noise_over;
use crate::snow::Past;
use crate::stress::{ICE_WEIGHS, Load};
use crate::water::FLOODS;
use crate::{Block, Player, Sim, Sled, Sound, World};
use glam::{IVec3, Vec3};
pub use taiga_matter::ice::*;

/// Seconds between turns of ice that isn't on water to melt, and after how many it's only known what the weather was.
const MELT_EVERY: f64 = 1.0;
const AWAY: f64 = 60.0;
/// By how much of that it differs from place to place.
const PATCHY: f32 = 0.35;
/// And by how many blocks besides.
const EARLY: f32 = 0.06;
/// How much thicker than it has to be it creaks, in blocks.
const CREAKS: f32 = 0.08;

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
            if !self.is_wet_at(p) || (!block.is_frozen() && self.ice_in(p).is_none()) {
                break;
            }
            self.freeze(p, block);
        }
    }

    /// Where the ice on a column of water forms, by the topmost block of that: level with ice beside it, or else in
    /// the block that ends the closest to the surface.
    fn freezes_at(&self, p: IVec3) -> IVec3 {
        let below = p - IVec3::Y;
        let is_open = |p: IVec3| self.has_water(p) && self.ice_in(p).is_none();
        // It's there already. The water over it still shows where there's a block in that.
        let stays_below = is_open(p) && self.ice_in(below).is_some() && (self.is_soaked(p) || self.is_soaked(below));
        if stays_below && self.fill(p) < FLOODS {
            return below;
        }
        if !is_open(p) || !is_open(below) {
            return p;
        }
        let beside = FLAT_SIDES;
        let is_beside = |p: IVec3| beside.iter().any(|&side| self.ice_in(p + side).is_some());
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
        // What's left of the water over it doesn't show.
        let hide = |world: &mut Self| {
            let above = p + IVec3::Y;
            if block.is_frozen() && world.at(above) == Some(Block::Water) {
                set(world, above, Block::Air);
                // It was full, with more on top.
                if world.has_fill(above) && !world.has_fill(p) {
                    world.set_fill(p, Some(16));
                }
            } else if block == Block::Water && world.has_fill(above) && world.at(above) == Some(Block::Air) {
                set(world, above, Block::Water);
            }
        };
        if let Some(around) = before.and_then(|b| self.around(p, b)) {
            if around != block {
                self.freeze_around(p, block);
                hide(self);
                // It may have been all that held what's on it.
                if around.is_ice() != block.is_ice() && self.at(p + IVec3::Y).is_some_and(|b| b.holds()) {
                    self.disturbed.insert(pos);
                }
            }
            if !block.is_ice() && !self.bears_over_water(p) {
                self.drop_into_water(p);
            }
            // The water that it was ice on has sunk.
            if block == Block::Water && around.is_frozen() && !self.flow.busy && self.is_over_water(p) {
                self.soak(p, None);
            }
            return;
        }
        if before != Some(block) {
            set(self, p, block);
            self.flow.frozen.push(p);
            // Lakes freeze and thaw all the time with nothing on them.
            if self.at(p + IVec3::Y).is_some_and(|b| b.holds()) {
                self.disturb(p, before, block);
            }
            hide(self);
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
        // What stands on the block in the water stays.
        if self.at(p).is_some_and(Block::is_level) {
            return;
        }
        if self.at(above) == Some(Block::Sticks) {
            self.set_snow(above, Block::Air);
        }
        self.loosen(above);
    }

    /// Make a hole in the ice.
    pub fn break_ice(&mut self, p: IVec3) {
        if !self.is_soaked(p) {
            self.set(p, Block::Water);
        }
        self.flow.frozen.push(p);
        self.open_ice(p);
    }

    /// The same, as if there had been no ice before: a chunk isn't saved because of it.
    pub(crate) fn open_ice(&mut self, p: IVec3) {
        let mut melted = 0.0;
        if let Some(waters) = self.waters.get_mut(&ChunkPos::of_block(p.x, p.z)).filter(|w| !w.is_empty()) {
            let water = &mut waters[nth_column(p.x, p.z)];
            let was = *water;
            melted = was.ice;
            *water = Water { top: 0.0, ice: 0.0, ..*water };
            // It melts there.
            self.trade_ice(p, was, 0.0);
        }
        self.freeze(p, Block::Water);
        let mut below = p - IVec3::Y;
        while self.ice_in(below).is_some() {
            self.freeze(below, Block::Water);
            below.y -= 1;
        }
        self.drip(p, melted);
    }

    /// The topmost cell with water in a column, frozen or not, with a block in it or not.
    pub(crate) fn surface_in(&self, x: i32, z: i32) -> IVec3 {
        let pos = ChunkPos::of_block(x, z);
        let Some(chunk) = self.chunks.get(&pos).filter(|_| self.fills.contains_key(&pos)) else {
            return IVec3::new(x, self.water_top(x, z), z);
        };
        let column = chunk.under_sky(x, z);
        let is_soaked = |y: &i32| self.is_soaked_with(IVec3::new(x, *y, z), column[*y as usize]);
        let soaked = (0..column.len() as i32).rev().find(is_soaked);
        IVec3::new(x, chunk.water_top_with(x, z, soaked), z)
    }

    /// Whether there's ice somewhere in the water over a cell.
    pub(crate) fn is_under_ice(&self, p: IVec3) -> bool {
        let mut over = (p.y + 1..).map(|y| p.with_y(y)).take_while(|&p| self.is_wet_at(p));
        over.any(|p| self.ice_in(p).is_some())
    }

    /// The topmost cell in each column of a chunk that has water along with a block, and what's around that there: water, or
    /// some kind of ice.
    pub fn soaked_tops(&self, pos: ChunkPos) -> impl Iterator<Item = ((i32, i32), (i32, Block))> + use<> {
        let mut tops: HashMap<_, (i32, Block)> = HashMap::default();
        for &p in self.fills.get(&pos).into_iter().flat_map(|fills| fills.keys()) {
            let Some(around) = self.at(p).and_then(|block| self.around(p, block)) else { continue };
            let top = tops.entry(in_chunk(p.x, p.z)).or_insert((p.y, around));
            if p.y > top.0 {
                *top = (p.y, around);
            }
        }
        tops.into_iter()
    }

    /// Take a block of ice off water, or what there is of one. If there's more, that floats up. Returns how many layers
    /// it is. The water that froze to it is gone from there.
    pub fn mine_ice(&mut self, p: IVec3) -> u8 {
        let Some(&mut water) = self.water_at(p) else {
            self.take_ice(p, 8, 0.0);
            self.break_ice(p);
            return 8;
        };
        // Not by how patchy it looks, or else putting it back and mining it again would make more.
        let layers = (water.ice * 8.0).round().clamp(1.0, 8.0) as u8;
        self.take_ice(p, layers, (water.ice - 1.0).max(0.0));
        if water.ice <= 1.0 {
            self.water_at(p).expect("it was just there").ice = 0.0;
            self.break_ice(p);
            return layers;
        }
        let water = Water { ice: water.ice - 1.0, ..water };
        *self.water_at(p).expect("it was just there") = water;
        self.show_ice(self.surface_in(p.x, p.z), water);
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
        self.is_soaked(p) && self.has_air_over(p) && self.fill(p) >= ICE_WEIGHS * f32::from(layers) / 8.0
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
        self.add_ice(to, f32::from(layers) / 8.0);
        self.show_ice(to, water);
    }

    /// Freeze up to a block more of the water in a column, as much as there is, unless something lies over that.
    pub(crate) fn freeze_over(&mut self, p: IVec3) {
        let (p, is_open) = self.floats_to(p);
        if !is_open {
            return;
        }
        let was = self.water_in(p);
        let water = Water { top: 0.0, ice: self.trade_ice(p, was, was.ice + 1.0), ..was };
        self.waters.or_default(ChunkPos::of_block(p.x, p.z)).resize((SIZE * SIZE) as usize, Water::default());
        if let Some(there) = self.water_at(p) {
            *there = water;
        }
        self.show_ice(p, water);
    }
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
    columns.map(|(x, z)| world.surface_in(x, z)).collect()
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
                    && let Some(ice) = self.world.ice_against(p, body.pos.y)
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
                let strains = self.world.ice_in(ice) == Some(Block::Ice) && !self.world.bears_over_water(ice);
                let thick = self.world.ice_thickness(ice).filter(|_| strains);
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
}
