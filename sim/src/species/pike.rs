use super::*;

pub(super) const SPECIES: Species = Species {
    name: "pike",
    seed: 14,
    size: (0.8, 0.5),
    hitboxes: Hitboxes::Long(Long { body: [-15.5, 16.1], asleep: 8.6, out: &[] }),
    health: 18.0,
    weight: 0.8,
    // As cold as the water.
    heat: 0.0,
    // It mostly lurks.
    moves: Moves::Swims { cruises: 0.7 },
    // Fast enough to catch perch.
    speed: 6.0,
    // Who wades in with a spear gets close enough.
    wary: 0.3,
    keen: 1.5,
    bite: Some(Bite::DEFAULT),
    eats: &[prey(Kind::Perch, 1.0, 0.144), Food::MeatBait],
    efficiency: 2.7,
    endures: 8.0,
    hunts: Some(Hunt { hours: Hours::All, pack: false }),
    young: Young { every: 14.0, eggs: Eggs::Faked, ..Young::DEFAULT },
    lives: 12.0,
    away: Away::Numbers(Numbers {
        saved_as: "pike",
        kcal: 1110.0,
        keeps: 0.3,
        dies: 0.0078,
        grows: 0.026,
        flows: 10.0,
        starts: 0.0275,
        burns: 1.05,
        ..Numbers::DEFAULT
    }),
    bones: 2,
    ..Species::DEFAULT
};
