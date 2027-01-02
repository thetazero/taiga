use super::*;

pub(super) const SPECIES: Species = Species {
    name: "salamander",
    seed: 23,
    size: (0.6, 0.4),
    hitboxes: Hitboxes::Long(Long { body: [-9.2, 15.0], asleep: 3.4, out: &[] }),
    health: 24.0,
    weight: 0.4,
    // It's as cold as what's around it.
    heat: 0.0,
    // It can be walked away from.
    speed: 4.0,
    slowed_by_snow: 0.05,
    goes_on: false,
    // It hardly sees.
    wary: 0.5,
    keen: 1.5,
    // It's always dark where it is.
    sleeps: Sleeps::Never,
    home: Home::Cave,
    bite: Some(Bite::DEFAULT),
    // A bat only when it gets hold of one that hangs low.
    eats: &[prey(Kind::Beetle, 1.0, 0.65), prey(Kind::Bat, 0.02, 0.35)],
    endures: 100.0,
    stands: NEVER_COLD,
    hunts: Some(Hunt { hours: Hours::All, pack: false }),
    young: Young { every: 20.0, ..Young::DEFAULT },
    lives: 20.0,
    away: Away::Numbers(Numbers {
        saved_as: "salamander",
        kcal: 444.0,
        keeps: 0.4,
        dies: 0.002,
        grows: 0.02,
        flows: 0.0,
        starts: 0.45,
        burns: 1.01,
        ..Numbers::DEFAULT
    }),
    ..Species::DEFAULT
};
