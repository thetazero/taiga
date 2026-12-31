//! What thermal vision tells: how warm places are, as in `heat.rs`, but for fires, which have a temperature of their own.

use crate::Sim;
use glam::IVec3;

impl Sim {
    /// How warm what's in a cell is.
    pub(crate) fn looks_warm(&self, p: IVec3) -> f32 {
        let water = || self.pots.get(&p).copied();
        let burns = self.fire_temperature(p).or_else(|| self.flame_temperature(p));
        burns.or_else(water).unwrap_or_else(|| self.temperature(p))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::torches::{Placed, TorchKind};
    use crate::{Block, made};

    /// High up, where there's only air.
    const AT: IVec3 = IVec3::new(4, 300, 4);

    #[test]
    fn what_burns_looks_as_hot_as_it_is_and_other_places_as_warm_as_the_air() {
        let mut sim = made::sim(1, 1);
        assert_eq!(sim.looks_warm(AT), sim.temperature(AT));
        sim.world.set(AT, Block::LitCampfire);
        sim.fires.insert(AT, 100.0);
        assert!(sim.looks_warm(AT) > 500.0 && Some(sim.looks_warm(AT)) == sim.fire_temperature(AT));

        let torch = AT + IVec3::X * 2;
        let mut looks = |left: f32, lit: bool| {
            sim.torches.insert(torch, Placed { kind: TorchKind::Torch, left, lit });
            sim.looks_warm(torch)
        };
        let [whole, short, out] = [looks(1000.0, true), looks(5.0, true), looks(1000.0, false)];
        assert!(whole > 500.0 && short < whole && short > out && out < 50.0, "{whole} {short} {out}");
    }
}
