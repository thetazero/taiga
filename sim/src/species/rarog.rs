use super::*;

/// It burns, see `rarogs`: its heat is that of its flames.
pub(super) const SPECIES: Species = Species {
    name: "raróg",
    seed: 31,
    size: (0.5, 0.7),
    hitboxes: Hitboxes::Long(Long { body: [-6.2, 9.0], asleep: 7.5, out: &[] }),
    health: 20.0,
    weight: 0.3,
    heat: 0.0,
    moves: Moves::Flies { wings: Wings::InAHurry },
    speed: 13.0,
    wary: 0.0,
    keen: 0.0,
    dozes: false,
    calls: Some(Call { sound: Sound::Scream, every: (40.0, 120.0), hours: Hours::Day }),
    // Near players, what's stored for it. Without food it only burns low.
    eats: &[Food::Stores],
    endures: 5.0,
    stands: f32::NEG_INFINITY,
    lives: f32::INFINITY,
    // It burns a lot, and holds enough for a large piece of smoked meat once it's half empty.
    away: Away::AsTheyAre { kcal: 500.0, needs: 450.0 },
    in_world: false,
    feathers: 3,
    tame: Some(Tame { likes: Likes::Meat, nose: 0.4, ..Tame::DEFAULT }),
    ..Species::DEFAULT
};
