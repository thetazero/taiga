use super::*;

pub(super) const SPECIES: Species = Species {
    name: "goose",
    seed: 13,
    size: (0.6, 0.9),
    hitboxes: Hitboxes::ByFlight {
        // It may sleep on the water, where it's higher up.
        stands: Long {
            body: [-7.0, 9.0],
            asleep: 10.5,
            out: &[Out { half: 1.5, up: [13.4, 16.4], along: [-10.2, -4.6], asleep: 12.4 }],
        },
        // It stretches out its neck.
        flies: Long {
            body: [-6.4, 9.0],
            asleep: 10.5,
            out: &[Out { half: 1.5, up: [6.3, 9.2], along: [-17.2, -5.0], asleep: 12.4 }],
        },
    },
    health: 10.0,
    weight: 0.4,
    heat: 3.0,
    moves: Moves::Flies { wings: Wings::Loud },
    speed: 12.0,
    in_water: InWater::Floats,
    wary: 0.7,
    keen: 0.7,
    herds: Some(Habits {
        long: 100,
        warm: Some(12.0),
        a_day: 16,
        leaves: 5,
        returns: 19,
        splits: 100.0,
        merges: 15.0,
        room: 4100,
        high: false,
    }),
    eats: &[grows(Wild::ShorePlants, 0.97), grows(Wild::Grass, 0.03)],
    efficiency: 1.78,
    young: Young { every: 5.0, eggs: Eggs::Nest(Site::Shore, EggOf::Goose), ..Young::DEFAULT },
    yields: Yields::WITH_EGGS,
    lives: 12.0,
    away: Away::Numbers(Numbers {
        saved_as: "goose",
        kcal: 556.0,
        dies: 0.04,
        grows: 0.05,
        flows: 0.0,
        starts: 43.0,
        burns: 1.08,
        grazes: Some(Grazes { supports: 0.06, ..Grazes::DEFAULT }),
        ..Numbers::DEFAULT
    }),
    bones: 2,
    fat: Fat { least: 1, if_fat: 0.0 },
    feathers: 4,
    tame: Some(Tame { bed: Some(Bed::Nest), ..Tame::DEFAULT }),
    ..Species::DEFAULT
};
