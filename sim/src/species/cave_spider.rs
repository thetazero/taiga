use super::*;
use crate::spiders;

pub(super) const SPECIES: Species = Species {
    name: "cave spider",
    seed: 20,
    // All but its legs. It fits in a cell, whichever side of that it holds on to.
    size: (0.9, 0.7),
    health: 175.0,
    weight: 2.0,
    // It's as cold as what's around it.
    heat: 0.0,
    speed: spiders::RUNS,
    jumps: TWO_BLOCKS,
    slowed_by_snow: 0.01,
    goes_on: false,
    wary: 1.0,
    keen: 1.0,
    home: Home::Cave,
    fights: Fights::Always,
    bite: Some(Bite { hurts: spiders::BITE, ..Bite::DEFAULT }),
    // Salamanders run from them, and bats are only caught in their webs, and mostly get loose again.
    eats: &[prey(Kind::Beetle, 1.0, 0.85), prey(Kind::Salamander, 0.05, 0.175), prey(Kind::Bat, 0.02, 0.35)],
    endures: 150.0,
    stands: NEVER_COLD,
    claws: Claws { strength: 0.4, tier: Tier::Firm, gnaws: false },
    hunts: Some(Hunt { hours: Hours::All, pack: false }),
    young: Young { every: 44.0, ..Young::DEFAULT },
    lives: 150.0,
    away: Away::Numbers(Numbers {
        saved_as: "cave spider",
        kcal: 2670.0,
        keeps: 0.4,
        dies: 0.0008,
        grows: 0.01,
        flows: 0.0,
        starts: 0.15,
        burns: 1.01,
        ..Numbers::DEFAULT
    }),
    bones: 0,
    // What it spins.
    skin: Some((Item::Fiber, 5)),
    ..Species::DEFAULT
};
