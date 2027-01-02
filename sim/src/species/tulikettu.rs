use super::*;

/// It wants nothing but to run, see `tulikettu`: it needs no food, and no cold harms it.
pub(super) const SPECIES: Species = Species {
    name: "tulikettu",
    seed: 29,
    size: (0.45, 0.7),
    hitboxes: Hitboxes::Long(Long {
        body: [-6.8, 6.0],
        asleep: 6.0,
        out: &[
            Out { half: 2.6, up: [8.6, 16.0], along: [-13.5, -6.8], asleep: 7.4 },
            Out { half: 2.6, up: [5.6, 10.6], along: [6.0, 19.5], asleep: 5.0 },
        ],
    }),
    health: 14.0,
    weight: 0.7,
    heat: 5.0,
    // Nobody on foot, or on a moose, gets past it.
    speed: 13.0,
    strolls: 1.6,
    jumps: TWO_BLOCKS,
    slowed_by_snow: 0.0,
    wary: 1.0,
    keen: 1.0,
    sleeps: Sleeps::ByDay,
    // Or the sky would stay lit for as long as everyone sleeps.
    dozes: false,
    cries: Some(Sound::Yelp),
    endures: f32::INFINITY,
    stands: f32::NEG_INFINITY,
    lives: f32::INFINITY,
    away: Away::AsTheyAre { kcal: 1500.0, needs: 0.0 },
    in_world: false,
    skin: Some((Item::Hide, 1)),
    ..Species::DEFAULT
};
