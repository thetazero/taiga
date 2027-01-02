use super::*;

pub(super) const SPECIES: Species = Species {
    name: "perch",
    seed: 8,
    size: (0.4, 0.4),
    hitboxes: Hitboxes::Long(Long { body: [-6.0, 7.2], asleep: 6.8, out: &[] }),
    health: 4.0,
    weight: 0.12,
    // As cold as the water.
    heat: 0.0,
    moves: Moves::Swims { cruises: 0.9 },
    speed: 4.5,
    // Who wades in with a spear gets close enough.
    wary: 0.3,
    keen: 0.3,
    eats: &[Food::Bait, grows(Wild::WaterLife, 1.0)],
    efficiency: 0.9,
    young: Young { every: 1.5, eggs: Eggs::Faked, ..Young::DEFAULT },
    lives: 8.0,
    away: Away::Numbers(Numbers {
        saved_as: "perch",
        kcal: 250.0,
        dies: 0.04,
        grows: 0.15,
        flows: 6.0,
        starts: 0.6,
        burns: 1.07,
        grazes: Some(Grazes { supports: 0.556, ..Grazes::DEFAULT }),
        ..Numbers::DEFAULT
    }),
    ..Species::DEFAULT
};
