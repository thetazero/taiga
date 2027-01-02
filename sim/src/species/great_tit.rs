use super::*;

pub(super) const SPECIES: Species = Species {
    name: "great tit",
    seed: 12,
    size: (0.3, 0.4),
    hitboxes: Hitboxes::Long(Long { body: [-3.1, 3.4], asleep: 3.1, out: &[] }),
    health: 2.0,
    weight: 0.02,
    heat: 0.1,
    moves: Moves::Flies { wings: Wings::InAHurry },
    speed: 8.0,
    wary: 0.4,
    keen: 1.2,
    sings: Some(Sings {
        among: &[Block::BirchLeaves, Block::PineLeaves, Block::LarchLeaves, Block::SpruceLeaves],
        lasts: 2.3,
        tunes: (3, 4),
        from_sunrise: -0.3,
        from_sunset: -0.5,
        in_autumn: 0.25,
    }),
    eats: &[grows(Wild::Caterpillars, 1.0)],
    stands: -35.0,
    young: Young { every: 3.0, eggs: Eggs::Nest(Site::Branch, EggOf::Songbird), ..Young::DEFAULT },
    yields: Yields::WITH_EGGS,
    away: Away::Numbers(Numbers {
        saved_as: "great tit",
        kcal: 40.0,
        dies: 0.06,
        grows: 0.07,
        flows: 1.5,
        starts: 0.37,
        burns: 1.14,
        grazes: Some(Grazes { supports: 0.1, ..Grazes::DEFAULT }),
        ..Numbers::DEFAULT
    }),
    feathers: 1,
    ..Species::DEFAULT
};
