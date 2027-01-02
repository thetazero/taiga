use super::*;

pub(super) const SPECIES: Species = Species {
    name: "robin",
    seed: 18,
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
        among: &[Block::SpruceLeaves],
        lasts: 2.3,
        // It never sings the same twice anyway.
        tunes: (1, 1),
        // Its eyes are big, so it's the first.
        from_sunrise: -0.9,
        from_sunset: 0.7,
        // It keeps a place for itself in autumn, too.
        in_autumn: 0.5,
    }),
    eats: &[grows(Wild::Worms, 1.0)],
    efficiency: 2.0,
    stands: -35.0,
    young: Young { every: 3.0, eggs: Eggs::Nest(Site::Branch, EggOf::Songbird), ..Young::DEFAULT },
    yields: Yields::WITH_EGGS,
    away: Away::Numbers(Numbers {
        saved_as: "robin",
        kcal: 40.0,
        // It finds as much as other songbirds, but gets half as much out of it, so that half as many live on the same food.
        gets: 0.25,
        dies: 0.06,
        grows: 0.07,
        flows: 1.5,
        starts: 0.19,
        burns: 1.12,
        grazes: Some(Grazes { supports: 0.05, ..Grazes::DEFAULT }),
        ..Numbers::DEFAULT
    }),
    feathers: 1,
    ..Species::DEFAULT
};
