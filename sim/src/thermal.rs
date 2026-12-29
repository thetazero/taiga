//! What thermal vision tells: how warm places are, as in `heat.rs`, but for what has a temperature of its own there: campfires, and
//! what's in casts and pots.

use crate::chunk::SIZE;
use crate::torus::off;
use crate::{Block, Sim};
use glam::IVec3;

impl Sim {
    /// How warm what's in a cell is.
    pub(crate) fn looks_warm(&self, p: IVec3) -> f32 {
        self.in_cast(p).or_else(|| self.fire_temperature(p)).unwrap_or_else(|| self.temperature(p))
    }

    /// How warm what's in a cast or a pot is.
    fn in_cast(&self, p: IVec3) -> Option<f32> {
        let heats_up = matches!(self.world.at(p), Some(Block::Cast | Block::Pot));
        self.crates.get(&p).filter(|_| heats_up).map(|stored| stored.temperature)
    }

    /// How warm what's in each cell of a cube looks, in the order of `Heat::seen`. Fires glow anyway, so they aren't in it.
    pub(crate) fn seen_warm(&self, s: IVec3) -> Option<Vec<Option<f32>>> {
        let mut cells = self.heat.seen(&self.world, &self.weather(), s)?;
        for &p in self.crates.keys() {
            let c = off(p, s * SIZE);
            if c.cmpge(IVec3::ZERO).all()
                && c.cmplt(IVec3::splat(SIZE)).all()
                && let Some(warm) = self.in_cast(p)
            {
                cells[((c.z * SIZE + c.y) * SIZE + c.x) as usize] = Some(warm);
            }
        }
        Some(cells)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::food::Stored;
    use crate::{Item, Metal, made};

    /// High up, where there's only air.
    const AT: IVec3 = IVec3::new(4, 300, 4);

    #[test]
    fn campfires_look_as_hot_as_they_are_and_other_places_as_warm_as_the_air() {
        let mut sim = made::sim(1, 1);
        assert_eq!(sim.looks_warm(AT), sim.temperature(AT));
        sim.world.set(AT, Block::LitCampfire);
        sim.fires.insert(AT, 100.0);
        assert!(sim.looks_warm(AT) > 500.0 && Some(sim.looks_warm(AT)) == sim.fire_temperature(AT));
    }

    #[test]
    fn what_is_in_a_cast_looks_as_hot_as_it_is_but_not_what_is_in_a_crate() {
        let mut sim = made::sim(1, 1);
        let s = AT.div_euclid(IVec3::splat(SIZE));
        let c = AT.rem_euclid(IVec3::splat(SIZE));
        sim.crates.insert(AT, Stored { temperature: 1200.0, ..Stored::new(Item::Ingot(Metal::Copper)) });
        for (block, is_hot) in [(Block::Cast, true), (Block::Pot, true), (Block::Crate, false)] {
            sim.world.set(AT, block);
            let seen = sim.seen_warm(s).expect("it's loaded")[((c.z * SIZE + c.y) * SIZE + c.x) as usize];
            assert_eq!((sim.looks_warm(AT) == 1200.0, seen == Some(1200.0)), (is_hot, is_hot), "{block:?}");
        }
    }
}
