use super::*;

pub(super) const SPECIES: Species = Species {
    name: "squirrel",
    seed: 25,
    size: (0.4, 0.5),
    hitboxes: Hitboxes::Long(Long {
        body: [-5.8, 7.4],
        asleep: 5.7,
        out: &[Out { half: 1.8, up: [8.0, 10.6], along: [4.2, 9.0], asleep: 9.7 }],
    }),
    health: 4.0,
    weight: 0.12,
    heat: 0.6,
    speed: 7.0,
    wary: 0.7,
    keen: 0.7,
    // Only bears eat cones too, or squirrels and chipmunks couldn't both live in the same woods.
    eats: &[grows(Wild::Cones, 1.0)],
    // In its thick winter coat.
    stands: -35.0,
    young: Young { every: 3.0, ..Young::DEFAULT },
    away: Away::Numbers(Numbers {
        saved_as: "squirrel",
        kcal: 225.0,
        // Half as much as others get, so that half as many live on the same food.
        gets: 0.25,
        dies: 0.06,
        grows: 0.07,
        flows: 1.5,
        starts: 0.037,
        burns: 1.14,
        grazes: Some(Grazes { supports: 0.0123, ..Grazes::DEFAULT }),
        ..Numbers::DEFAULT
    }),
    ..Species::DEFAULT
};
