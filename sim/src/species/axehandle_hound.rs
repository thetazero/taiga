use super::*;

/// It lives on the handles of tools: see `hound`. It has no young.
pub(super) const SPECIES: Species = Species {
    name: "axehandle hound",
    seed: 35,
    size: (0.6, 0.6),
    hitboxes: Hitboxes::Long(Long {
        body: [-9.0, 9.0],
        asleep: 5.6,
        out: &[
            Out { half: 2.6, up: [2.4, 12.6], along: [-17.0, -9.0], asleep: 9.6 },
            Out { half: 0.8, up: [6.0, 10.0], along: [9.0, 16.0], asleep: 7.0 },
        ],
    }),
    health: 25.0,
    weight: 1.2,
    heat: 8.0,
    // On such short legs, who runs catches up with it.
    speed: 6.0,
    strolls: 1.4,
    // It holds what's in its mouth in every tick.
    goes_on: false,
    // It's bold: it comes close to those who keep still.
    wary: 0.6,
    keen: 0.6,
    sleeps: Sleeps::ByDay,
    // It comes while they sleep.
    dozes: false,
    cries: Some(Sound::Yelp),
    endures: f32::INFINITY,
    stands: f32::NEG_INFINITY,
    lives: f32::INFINITY,
    away: Away::AsTheyAre { kcal: 1200.0, needs: 0.0 },
    in_world: false,
    skin: Some((Item::Hide, 1)),
    ..Species::DEFAULT
};
