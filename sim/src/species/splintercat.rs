use super::*;

pub(super) const SPECIES: Species = Species {
    name: "splintercat",
    seed: 31,
    size: (0.7, 0.9),
    hitboxes: Hitboxes::Long(Long {
        body: [-9.0, 9.0],
        asleep: 9.5,
        out: &[
            Out { half: 4.6, up: [6.8, 18.5], along: [-17.5, -8.0], asleep: 10.6 },
            Out { half: 1.3, up: [9.0, 17.0], along: [8.0, 12.5], asleep: 10.9 },
        ],
    }),
    health: 60.0,
    weight: 6.0,
    budges: 0.6,
    heat: 20.0,
    speed: 7.5,
    strolls: 1.4,
    jumps: TWO_BLOCKS,
    goes_on: false,
    wary: 0.5,
    // It doesn't go after anyone, but minds whoever is near, unless they sneak by.
    keen: 2.0,
    sleeps: Sleeps::ByDay,
    dozes: false,
    fights: Fights::Always,
    // With its forehead.
    bite: Some(Bite { hurts: 30.0, ..Bite::DEFAULT }),
    cries: Some(Sound::Growl),
    // Honey only calms it: see `splintercat`.
    endures: f32::INFINITY,
    stands: -60.0,
    lives: f32::INFINITY,
    away: Away::AsTheyAre { kcal: 6000.0, needs: 0.0 },
    in_world: false,
    bones: 3,
    fat: Fat { least: 1, if_fat: 0.0 },
    skin: Some((Item::Fur, 2)),
    ..Species::DEFAULT
};
