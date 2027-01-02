use super::*;
use crate::hidebehind;

/// See `hidebehind`. It's after players only, and nobody knows what it lives on.
pub(super) const SPECIES: Species = Species {
    name: "hidebehind",
    seed: 34,
    size: (hidebehind::WIDTH, hidebehind::TALL),
    health: 90.0,
    weight: 7.0,
    heat: 20.0,
    speed: hidebehind::SPEED,
    strolls: 1.4,
    slowed_by_snow: 0.01,
    goes_on: false,
    wary: 1.0,
    keen: 4.0,
    sleeps: Sleeps::Never,
    dozes: false,
    fights: Fights::Always,
    bite: Some(Bite { hurts: 45.0, ..Bite::DEFAULT }),
    cries: Some(Sound::Yelp),
    endures: f32::INFINITY,
    stands: f32::NEG_INFINITY,
    lives: f32::INFINITY,
    away: Away::AsTheyAre { kcal: 3000.0, needs: 0.0 },
    in_world: false,
    bones: 2,
    skin: Some((Item::Fur, 2)),
    ..Species::DEFAULT
};
