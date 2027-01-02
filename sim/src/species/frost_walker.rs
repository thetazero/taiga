use super::*;
use crate::walker;

/// That of as much snow. A test sees to that.
const WEIGHT: f32 = 1.176;

pub(super) const SPECIES: Species = Species {
    name: "frost walker",
    seed: 24,
    // Stooping, as it does to get through somewhere.
    size: (walker::WIDTH, walker::STOOPS),
    health: 120.0,
    weight: WEIGHT,
    // What heat it takes, it radiates: see `Animal::radiates_cold`.
    heat: 0.0,
    speed: walker::SPEED,
    slowed_by_snow: 0.0,
    goes_on: false,
    wary: 1.0,
    keen: 1.0,
    sleeps: Sleeps::Never,
    dozes: false,
    cries: Some(Sound::Creak(Material::Stone)),
    // It lives on nothing, for as long as it's cold: see `walker`.
    endures: f32::INFINITY,
    stands: f32::NEG_INFINITY,
    lives: f32::INFINITY,
    away: Away::AsTheyAre {
        // It's only snow.
        kcal: 0.0,
        needs: 0.0,
    },
    bones: 0,
    ..Species::DEFAULT
};
