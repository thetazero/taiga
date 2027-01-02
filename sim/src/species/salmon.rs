use super::*;

pub(super) const SPECIES: Species = Species {
    name: "salmon",
    seed: 15,
    size: (0.7, 0.5),
    hitboxes: Hitboxes::Long(Long {
        body: [-11.5, 12.6],
        asleep: 7.8,
        out: &[Out { half: 1.0, up: [8.0, 9.8], along: [-2.3, 0.9], asleep: 9.8 }],
    }),
    health: 10.0,
    weight: 0.7,
    // As cold as the water.
    heat: 0.0,
    moves: Moves::Swims { cruises: 1.4 },
    speed: 5.5,
    // Who wades in with a spear gets close enough.
    wary: 0.3,
    keen: 0.3,
    eats: &[Food::Bait, grows(Wild::Shrimp, 1.0)],
    efficiency: 7.1,
    endures: 6.0,
    young: Young { every: 5.0, eggs: Eggs::Faked, ..Young::DEFAULT },
    lives: 8.0,
    away: Away::Numbers(Numbers {
        saved_as: "salmon",
        kcal: 889.0,
        dies: 0.04,
        grows: 0.05,
        flows: 6.0,
        starts: 0.2,
        burns: 1.02,
        grazes: Some(Grazes { supports: 0.1475, ..Grazes::DEFAULT }),
        ..Numbers::DEFAULT
    }),
    fat: Fat { least: 1, if_fat: 0.0 },
    ..Species::DEFAULT
};
