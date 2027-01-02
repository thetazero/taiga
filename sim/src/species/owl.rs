use super::*;

pub(super) const SPECIES: Species = Species {
    name: "owl",
    seed: 10,
    size: (0.5, 0.8),
    hitboxes: Hitboxes::Long(Long {
        body: [-3.7, 3.0],
        asleep: 11.0,
        out: &[Out { half: 2.8, up: [12.8, 14.6], along: [-2.0, -1.2], asleep: 12.6 }],
    }),
    health: 10.0,
    weight: 0.1,
    heat: 2.0,
    moves: Moves::Flies { wings: Wings::Silent },
    // Faster than what it hunts.
    speed: 11.0,
    wary: 0.7,
    // It finds prey from high up.
    keen: 4.5,
    sleeps: Sleeps::ByDay,
    bite: Some(Bite::DEFAULT),
    calls: Some(Call { sound: Sound::Hoot, every: (10.0, 45.0), hours: Hours::Night }),
    eats: &[
        prey(Kind::Rat, 0.7, 0.0173),
        prey(Kind::Chipmunk, 0.15, 0.06),
        prey(Kind::Hare, 0.05, 0.03),
        prey(Kind::Grouse, 0.05, 0.0222),
        prey(Kind::Jay, 0.03, 0.05),
        prey(Kind::GreatTit, 0.01, 0.05),
        prey(Kind::Warbler, 0.01, 0.05),
        prey(Kind::Chaffinch, 0.01, 0.05),
        prey(Kind::Robin, 0.01, 0.05),
    ],
    endures: 5.0,
    stands: -35.0,
    hunts: Some(Hunt { hours: Hours::Night, pack: false }),
    young: Young { every: 5.0, eggs: Eggs::Nest(Site::Treetop, EggOf::Owl), ..Young::DEFAULT },
    yields: Yields::WITH_EGGS,
    lives: 12.0,
    away: Away::Numbers(Numbers {
        saved_as: "owl",
        kcal: 156.0,
        keeps: 0.08,
        dies: 0.04,
        grows: 0.05,
        flows: 12.0,
        starts: 0.00425,
        burns: 1.09,
        ..Numbers::DEFAULT
    }),
    feathers: 3,
    ..Species::DEFAULT
};
