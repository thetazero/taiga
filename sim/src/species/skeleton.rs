use super::*;
use crate::skeletons;

/// Undead: see `skeletons`.
pub(super) const SPECIES: Species = Species {
    name: "skeleton miner",
    seed: 28,
    size: skeletons::SIZE,
    health: 150.0,
    // Bones and a pickaxe.
    weight: 1.0,
    // It means to get to whoever hits it.
    budges: 0.3,
    heat: 0.0,
    speed: skeletons::SPEED,
    jumps: TWO_BLOCKS,
    slowed_by_snow: 0.04,
    goes_on: false,
    wary: 1.0,
    keen: 2.1,
    sleeps: Sleeps::Never,
    dozes: false,
    fights: Fights::Always,
    bite: Some(Bite { hurts: skeletons::PICK, reach: skeletons::REACH }),
    cries: Some(Sound::Creak(Material::Stone)),
    // It neither eats, freezes nor gets old.
    endures: f32::INFINITY,
    stands: f32::NEG_INFINITY,
    lives: f32::INFINITY,
    // It has a pickaxe, and is as fast with it as someone with one of stone.
    claws: Claws { strength: 1.0, tier: Tier::Stone, gnaws: false },
    away: Away::AsTheyAre { kcal: 0.0, needs: 0.0 },
    bones: 4,
    ..Species::DEFAULT
};
