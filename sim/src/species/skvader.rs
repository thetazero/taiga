use super::*;

pub(super) const SPECIES: Species = Species {
    name: "skvader",
    seed: 28,
    size: (0.4, 0.5),
    hitboxes: Hitboxes::Long(Long {
        body: [-6.5, 8.8],
        asleep: 5.1,
        out: &[Out { half: 1.7, up: [8.0, 12.0], along: [-4.2, -3.2], asleep: 5.1 }],
    }),
    health: 8.0,
    weight: 0.5,
    heat: 3.0,
    // In the air: see `flutter`.
    speed: 9.0,
    flutters: true,
    wary: 0.7,
    keen: 0.7,
    // It's half a grouse, and "skvader" is half a word for cackling.
    talks: Some(Talk { usually: (Sound::GrouseCall, 30.0), in_autumn: (Sound::GrouseCall, 30.0), alarm: None }),
    eats: &[grows(Wild::Grass, 0.1), grows(Wild::Twigs, 0.9), Food::Crops],
    efficiency: 0.46,
    endures: 5.5,
    // It has no burrow to sit out the cold in.
    stands: -35.0,
    // As a hare has and needs.
    away: Away::AsTheyAre { kcal: 1000.0, needs: 80.0 },
    in_world: false,
    skin: Some((Item::Hide, 1)),
    feathers: 3,
    ..Species::DEFAULT
};
