use super::*;

pub(super) const SPECIES: Species = Species {
    name: "deer",
    seed: 2,
    size: (0.8, 1.5),
    hitboxes: Hitboxes::Long(Long {
        body: [-12.0, 10.5],
        asleep: 8.5,
        out: &[Out { half: 5.0, up: [16.0, 27.5], along: [-18.4, -7.0], asleep: 6.5 }],
    }),
    health: 45.0,
    weight: 10.0,
    heat: 40.0,
    speed: 8.0,
    // Herds that go any faster leave some behind at corners.
    strolls: 1.2,
    slowed_by_snow: 0.06,
    wary: 1.0,
    keen: 1.0,
    herds: Some(Habits {
        long: 10,
        warm: None,
        a_day: 2,
        leaves: 5,
        returns: 19,
        splits: 50.0,
        // Well below half of that, or those that just split would become one again.
        merges: 10.0,
        room: 5100,
        high: false,
    }),
    talks: Some(Talk { usually: (Sound::Grunt, 40.0), in_autumn: (Sound::Bellow, 45.0), alarm: Some(Sound::Bark) }),
    eats: &[grows(Wild::Grass, 0.9), grows(Wild::Twigs, 0.1), Food::Crops],
    endures: 13.0,
    stands: -35.0,
    // As far away, where the depth of snow isn't counted.
    digs: f32::INFINITY,
    young: Young { every: 11.0, ..Young::DEFAULT },
    lives: 12.0,
    away: Away::Numbers(Numbers {
        saved_as: "deer",
        kcal: 15600.0,
        dies: 0.01,
        grows: 0.03,
        flows: 0.0,
        starts: 65.0,
        burns: 1.11,
        grazes: Some(Grazes { supports: 0.035, scarce: 0.325 }),
        ..Numbers::DEFAULT
    }),
    bones: 4,
    fat: Fat { least: 0, if_fat: 2.0 },
    skin: Some((Item::Hide, 2)),
    tame: Some(Tame { likes: Likes::HayAndBrowse, bed: Some(Bed::Large), ..Tame::DEFAULT }),
    ..Species::DEFAULT
};
