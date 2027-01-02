use super::*;

pub(super) const SPECIES: Species = Species {
    name: "rat",
    seed: 1,
    size: (0.4, 0.5),
    hitboxes: Hitboxes::Long(Long { body: [-5.5, 8.5], asleep: 3.4, out: &[] }),
    health: 4.0,
    weight: 0.07,
    heat: 0.6,
    speed: 6.5,
    in_water: InWater::Wades,
    wary: 0.4,
    keen: 0.4,
    sleeps: Sleeps::ByDay,
    home: Home::Burrow(Hole { headroom: 1, heaps: 2, family: 5 }),
    eats: &[Food::Stores, grows(Wild::Grass, 0.03), grows(Wild::Berries, 0.06), Food::Crops, grows(Wild::Roots, 0.94)],
    efficiency: 0.28,
    endures: 3.0,
    stands: -15.0,
    digs: 12.0,
    claws: DIGGERS,
    young: Young { every: 3.0, ..Young::DEFAULT },
    lives: 4.0,
    away: Away::Numbers(Numbers {
        saved_as: "rat",
        kcal: 150.0,
        dies: 0.08,
        grows: 0.07,
        flows: 1.5,
        starts: 0.1025,
        burns: 1.22,
        grazes: Some(Grazes { supports: 0.0433, ..Grazes::DEFAULT }),
        ..Numbers::DEFAULT
    }),
    ..Species::DEFAULT
};
