use super::*;
use crate::lava_life;

/// It's of lava, and comes and goes with that: see `lava_life`.
pub(super) const SPECIES: Species = Species {
    name: "magma worm",
    seed: 29,
    size: (1.0, 0.7),
    health: 70.0,
    weight: 2.0,
    heat: 0.0,
    speed: lava_life::SWIMS,
    slowed_by_snow: 0.0,
    goes_on: false,
    wary: 1.0,
    keen: 2.1,
    sleeps: Sleeps::Never,
    dozes: false,
    bite: Some(Bite { hurts: lava_life::LUNGE, reach: lava_life::LUNGES }),
    cries: Some(Sound::Hiss),
    // It neither eats, freezes nor gets old.
    endures: f32::INFINITY,
    stands: f32::NEG_INFINITY,
    lives: f32::INFINITY,
    away: Away::AsTheyAre { kcal: 0.0, needs: 0.0 },
    bones: 0,
    ..Species::DEFAULT
};
