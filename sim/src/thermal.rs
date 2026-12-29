//! What thermal vision tells. That's how warm places are, as in `heat.rs`, but for what is hotter than the air around it: fires,
//! and what's in casts and pots.

use crate::bellows::BLOWN;
use crate::chunk::SIZE;
use crate::food::Stored;
use crate::torus::off;
use crate::{Block, Sim};
use glam::IVec3;

/// How hot a fire is by itself, in degrees, if nothing blows on it. In a closed forge, the air gets hotter than that, and the
/// fire with it. No open fire may look hot enough to melt copper, as none is.
const FIRE: f32 = 600.0;
const KELVIN: f32 = 273.15;

/// How hot a fire is that gives off this much heat, next to a campfire. What glows radiates by the fourth power of that.
fn glows_at(heat: f32) -> f32 {
    (FIRE + KELVIN) * heat.clamp(0.0, BLOWN).powf(0.25) - KELVIN
}

impl Sim {
    /// How warm what's in a cell is, as thermal vision tells it.
    pub(crate) fn looks_warm(&self, p: IVec3) -> f32 {
        if let Some(stored) = self.crates.get(&p).filter(|_| self.heats_up(p)) {
            return stored.temperature;
        }
        let around = self.temperature(p);
        let block = self.world.at(p).unwrap_or(Block::Air);
        // Torches and candles are small, but no colder.
        let fire = if block.fire() > 0.0 { self.burns(p) * block.fire() } else { block.glow().ceil() };
        if fire > 0.0 { around.max(glows_at(fire)) } else { around }
    }

    /// Whether what's stored there has a temperature of its own.
    fn heats_up(&self, p: IVec3) -> bool {
        matches!(self.world.at(p), Some(Block::Cast | Block::Pot))
    }

    /// How warm what's in each cell of a cube looks, in the order of `Heat::seen`. The glow of fires isn't in it.
    pub(crate) fn seen_warm(&self, s: IVec3) -> Option<Vec<Option<f32>>> {
        let mut cells = self.heat.seen(&self.world, &self.weather(), s)?;
        let in_here = |(&p, stored): (&IVec3, &Stored)| {
            let c = off(p, s * SIZE);
            let is_in = c.cmpge(IVec3::ZERO).all() && c.cmplt(IVec3::splat(SIZE)).all();
            (is_in && self.heats_up(p)).then_some((c, stored.temperature))
        };
        for (c, temperature) in self.crates.iter().filter_map(in_here) {
            cells[((c.z * SIZE + c.y) * SIZE + c.x) as usize] = Some(temperature);
        }
        Some(cells)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bellows::SETTLES;
    use crate::{Item, Metal, made};

    /// High up, where there's only air.
    const AT: IVec3 = IVec3::new(4, 300, 4);

    #[test]
    fn fires_are_hotter_the_more_heat_they_give_off_but_no_open_one_melts_copper() {
        let coals = glows_at(Block::DyingCoals.fire());
        let all = [60.0, coals, glows_at(1.0), glows_at(BLOWN), Metal::Copper.melts_at().unwrap()];
        assert!(all.is_sorted_by(|a, b| a < b), "{all:?}");
        assert!((glows_at(1.0) - FIRE).abs() < 0.1);
    }

    #[test]
    fn open_fires_look_hot_and_hotter_with_bellows() {
        let mut sim = made::sim(1, 1);
        assert_eq!(sim.looks_warm(AT), sim.temperature(AT));
        for block in [Block::LitTorch, Block::LitCampfire] {
            sim.world.set(AT, block);
            assert!((sim.looks_warm(AT) - FIRE).abs() < 0.1, "{block:?}");
        }
        sim.blown.insert(AT, SETTLES);
        assert_eq!(sim.looks_warm(AT), glows_at(BLOWN));
    }

    #[test]
    fn what_is_in_a_cast_looks_as_hot_as_it_is_but_not_what_is_in_a_crate() {
        let mut sim = made::sim(1, 1);
        let s = AT.div_euclid(IVec3::splat(SIZE));
        let c = AT.rem_euclid(IVec3::splat(SIZE));
        let stored = Stored { temperature: 1200.0, ..Stored::new(Item::Ingot(Metal::Copper)) };
        sim.crates.insert(AT, stored);
        for (block, is_hot) in [(Block::Cast, true), (Block::Pot, true), (Block::Crate, false)] {
            sim.world.set(AT, block);
            let seen = sim.seen_warm(s).expect("it's loaded")[((c.z * SIZE + c.y) * SIZE + c.x) as usize];
            assert_eq!((sim.looks_warm(AT) == 1200.0, seen == Some(1200.0)), (is_hot, is_hot), "{block:?}");
        }
    }
}
