use super::*;

pub(super) const SPECIES: Species = Species {
    name: "beaver",
    seed: 9,
    size: (0.5, 0.8),
    hitboxes: Hitboxes::Long(Long {
        body: [-10.6, 8.5],
        asleep: 8.0,
        out: &[Out { half: 3.2, up: [0.0, 4.0], along: [8.5, 18.5], asleep: 2.2 }],
    }),
    health: 18.0,
    weight: 2.0,
    heat: 10.0,
    // Slow on land: it gets away in water.
    speed: 4.5,
    // It waddles.
    strolls: 0.8,
    slowed_by_snow: 0.04,
    in_water: InWater::Floats,
    wary: 0.7,
    keen: 0.7,
    home: Home::Lodge,
    eats: &[Food::Branches, grows(Wild::Trees, 0.9), grows(Wild::Grass, 0.05), Food::Crops],
    efficiency: 2.1,
    // Fat, as there's less to eat by water.
    endures: 11.0,
    // It doesn't eat all the time, so that it gets to swim.
    full: 0.85,
    claws: Claws { strength: 0.1, tier: Tier::Soft, gnaws: true },
    strips: 0.8,
    young: Young { every: 5.0, ..Young::DEFAULT },
    lives: 12.0,
    away: Away::Numbers(Numbers {
        saved_as: "beaver",
        kcal: 3330.0,
        dies: 0.04,
        grows: 0.05,
        flows: 1.5,
        starts: 0.17,
        burns: 1.06,
        grazes: Some(Grazes { supports: 0.025, ..Grazes::DEFAULT }),
        ..Numbers::DEFAULT
    }),
    bones: 2,
    fat: Fat { least: 2, if_fat: 0.0 },
    skin: Some((Item::Fur, 1)),
    ..Species::DEFAULT
};
