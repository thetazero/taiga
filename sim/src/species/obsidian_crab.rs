use super::*;
use crate::lava_life;

/// It's of lava, and comes and goes with that: see `lava_life`.
pub(super) const SPECIES: Species = Species {
    name: "obsidian crab",
    seed: 30,
    size: (0.9, 0.6),
    health: 55.0,
    weight: 2.0,
    heat: 0.0,
    // Slower than a player who walks.
    speed: 3.9,
    slowed_by_snow: 0.03,
    goes_on: false,
    wary: 1.0,
    keen: 2.1,
    sleeps: Sleeps::Never,
    dozes: false,
    bite: Some(Bite { hurts: lava_life::PINCH, reach: lava_life::PINCHES }),
    cries: Some(Sound::Creak(Material::Stone)),
    // It neither eats, freezes nor gets old.
    endures: f32::INFINITY,
    stands: f32::NEG_INFINITY,
    lives: f32::INFINITY,
    away: Away::AsTheyAre { kcal: 0.0, needs: 0.0 },
    bones: 0,
    skin: Some((Item::Block(Block::Obsidian), 2)),
    ..Species::DEFAULT
};
