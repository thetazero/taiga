use super::*;
use crate::skeletons;

/// Undead, as skeletons are, but it's slower, takes more, and hits harder. Its hammer goes through as much.
pub(super) const SPECIES: Species = Species {
    name: "burnt smith",
    seed: 29,
    health: 230.0,
    speed: skeletons::SMITH_SPEED,
    bite: Some(Bite { hurts: skeletons::HAMMER, reach: skeletons::REACH }),
    ..skeleton::SPECIES
};
