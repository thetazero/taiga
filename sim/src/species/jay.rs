use super::*;

pub(super) const SPECIES: Species = Species {
    name: "jay",
    seed: 6,
    size: (0.4, 0.5),
    hitboxes: Hitboxes::Long(Long { body: [-4.4, 5.6], asleep: 3.8, out: &[] }),
    health: 4.0,
    weight: 0.01,
    heat: 0.3,
    moves: Moves::Flies { wings: Wings::Loud },
    speed: 9.0,
    wary: 0.7,
    keen: 2.1,
    calls: Some(Call { sound: Sound::JayCall, every: (8.0, 30.0), hours: Hours::All }),
    eats: &[grows(Wild::Grass, 0.03), grows(Wild::Berries, 0.06), Food::Crops, grows(Wild::Acorns, 0.94)],
    efficiency: 0.059,
    stands: -35.0,
    // It hid some in trees.
    digs: 10.0,
    young: Young { every: 3.0, eggs: Eggs::Nest(Site::Branch, EggOf::Jay), ..Young::DEFAULT },
    yields: Yields::WITH_EGGS,
    lives: 8.0,
    away: Away::Numbers(Numbers {
        saved_as: "jay",
        kcal: 12.2,
        dies: 0.06,
        grows: 0.07,
        flows: 1.5,
        starts: 0.3,
        burns: 1.14,
        grazes: Some(Grazes { supports: 0.075, ..Grazes::DEFAULT }),
        ..Numbers::DEFAULT
    }),
    feathers: 2,
    ..Species::DEFAULT
};
