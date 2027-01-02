use super::*;

pub(super) const SPECIES: Species = Species {
    name: "eagle",
    seed: 11,
    size: (0.6, 0.9),
    hitboxes: Hitboxes::Long(Long { body: [-7.3, 8.0], asleep: 8.8, out: &[] }),
    health: 14.0,
    weight: 0.5,
    heat: 3.0,
    moves: Moves::Flies { wings: Wings::Loud },
    // Faster than what it hunts.
    speed: 13.0,
    wary: 1.0,
    // It finds prey from high up.
    keen: 4.5,
    bite: Some(Bite::DEFAULT),
    calls: Some(Call { sound: Sound::Scream, every: (10.0, 45.0), hours: Hours::All }),
    // Songbirds and jays are a small part of it.
    eats: &[
        prey(Kind::Hare, 0.3, 0.04),
        prey(Kind::Grouse, 0.35, 0.0244),
        prey(Kind::Perch, 0.45, 0.04),
        prey(Kind::Salmon, 0.3, 0.05),
        prey(Kind::Goose, 0.2, 0.025),
        prey(Kind::Chipmunk, 0.012, 0.05),
        prey(Kind::Squirrel, 0.015, 0.0123),
        prey(Kind::Jay, 0.004, 0.05),
        prey(Kind::GreatTit, 0.001, 0.05),
        prey(Kind::Warbler, 0.001, 0.05),
        prey(Kind::Chaffinch, 0.001, 0.05),
        prey(Kind::Robin, 0.001, 0.05),
    ],
    endures: 6.0,
    stands: -35.0,
    hunts: Some(Hunt { hours: Hours::Day, pack: false }),
    young: Young { every: 11.5, eggs: Eggs::Nest(Site::Treetop, EggOf::Eagle), ..Young::DEFAULT },
    yields: Yields::WITH_EGGS,
    lives: 20.0,
    away: Away::Numbers(Numbers {
        saved_as: "eagle",
        kcal: 778.0,
        keeps: 0.1,
        dies: 0.02,
        grows: 0.03,
        flows: 4.0,
        starts: 0.01,
        burns: 1.1,
        ..Numbers::DEFAULT
    }),
    feathers: 3,
    ..Species::DEFAULT
};
