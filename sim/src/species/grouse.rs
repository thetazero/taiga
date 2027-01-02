use super::*;

pub(super) const SPECIES: Species = Species {
    name: "grouse",
    seed: 5,
    size: (0.4, 0.6),
    hitboxes: Hitboxes::Long(Long { body: [-6.4, 7.5], asleep: 6.1, out: &[] }),
    health: 6.0,
    weight: 0.2,
    heat: 1.5,
    moves: Moves::Flies { wings: Wings::Loud },
    speed: 11.0,
    // It sits tight.
    wary: 0.4,
    keen: 0.4,
    home: Home::Snow,
    calls: Some(Call { sound: Sound::GrouseCall, every: (8.0, 30.0), hours: Hours::All }),
    eats: &[grows(Wild::Grass, 0.03), grows(Wild::Berries, 0.06), Food::Crops, grows(Wild::Buds, 0.94)],
    efficiency: 0.36,
    young: Young { every: 3.0, eggs: Eggs::Nest(Site::Ground, EggOf::Grouse), ..Young::DEFAULT },
    yields: Yields::WITH_EGGS,
    away: Away::Numbers(Numbers {
        saved_as: "grouse",
        kcal: 250.0,
        dies: 0.06,
        grows: 0.07,
        flows: 1.5,
        starts: 0.082,
        burns: 1.18,
        grazes: Some(Grazes { supports: 0.0267, ..Grazes::DEFAULT }),
        ..Numbers::DEFAULT
    }),
    feathers: 3,
    ..Species::DEFAULT
};
