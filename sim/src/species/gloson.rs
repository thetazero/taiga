use super::*;

pub(super) const SPECIES: Species = Species {
    name: "gloson",
    seed: 30,
    size: (0.9, 1.4),
    hitboxes: Hitboxes::Long(Long {
        body: [-10.0, 11.0],
        asleep: 17.0,
        out: &[
            Out { half: 5.0, up: [7.0, 19.0], along: [-22.5, -10.0], asleep: 12.0 },
            // The stick.
            Out { half: 10.0, up: [7.6, 9.2], along: [-19.9, -18.0], asleep: 2.2 },
            Out { half: 0.8, up: [11.5, 14.0], along: [11.0, 14.0], asleep: 7.0 },
        ],
    }),
    health: 100.0,
    weight: 25.0,
    budges: 0.3,
    // She's a ghost.
    heat: 0.0,
    speed: crate::gloson::SPEED,
    strolls: 1.6,
    slowed_by_snow: 0.0,
    goes_on: false,
    wary: 0.8,
    keen: 3.0,
    sleeps: Sleeps::ByDay,
    dozes: false,
    fights: Fights::Always,
    // With her back.
    bite: Some(Bite { hurts: 45.0, ..Bite::DEFAULT }),
    cries: Some(Sound::Bellow),
    endures: f32::INFINITY,
    stands: f32::NEG_INFINITY,
    lives: f32::INFINITY,
    away: Away::AsTheyAre { kcal: 0.0, needs: 0.0 },
    in_world: false,
    bones: 0,
    ..Species::DEFAULT
};
