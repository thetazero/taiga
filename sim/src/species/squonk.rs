use super::*;

/// It's made of tears: see `squonk`. It lives on its sorrow, and has no young.
pub(super) const SPECIES: Species = Species {
    name: "squonk",
    seed: 33,
    size: (0.7, 0.75),
    hitboxes: Hitboxes::Long(Long {
        body: [-6.0, 6.6],
        asleep: 10.0,
        out: &[Out { half: 4.8, up: [3.0, 12.6], along: [-11.6, -6.0], asleep: 9.4 }],
    }),
    health: 10.0,
    weight: 1.5,
    heat: 3.0,
    // Who walks doesn't catch it, but who runs does.
    speed: 5.5,
    strolls: 0.9,
    goes_on: false,
    wary: 1.0,
    keen: 1.0,
    // It's too sad to.
    sleeps: Sleeps::Never,
    endures: f32::INFINITY,
    stands: f32::NEG_INFINITY,
    lives: f32::INFINITY,
    away: Away::AsTheyAre { kcal: 0.0, needs: 0.0 },
    in_world: false,
    bones: 0,
    ..Species::DEFAULT
};
