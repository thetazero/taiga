use super::*;

pub(super) const SPECIES: Species = Species {
    name: "bat",
    seed: 21,
    size: (0.4, 0.5),
    health: 3.0,
    weight: 0.002,
    heat: 0.3,
    moves: Moves::Flies { wings: Wings::InAHurry },
    speed: 7.5,
    goes_on: false,
    // It hardly sees.
    wary: 0.5,
    keen: 0.5,
    sleeps: Sleeps::ByDay,
    home: Home::Cave,
    eats: &[grows(Wild::Gnats, 1.0)],
    stands: NEVER_COLD,
    young: Young { every: 3.0, ..Young::DEFAULT },
    lives: 12.0,
    away: Away::Numbers(Numbers {
        saved_as: "bat",
        kcal: 4.44,
        dies: 0.06,
        grows: 0.07,
        flows: 0.0,
        starts: 1.1,
        burns: 1.02,
        grazes: Some(Grazes { supports: 1.5, ..Grazes::DEFAULT }),
        ..Numbers::DEFAULT
    }),
    ..Species::DEFAULT
};
