use super::*;

pub(super) const SPECIES: Species = Species {
    name: "moose",
    seed: 27,
    size: (0.95, 2.45),
    hitboxes: Hitboxes::Long(Long {
        body: [-13.8, 15.0],
        asleep: 18.3,
        out: &[
            Out { half: 4.5, up: [19.5, 35.5], along: [-35.0, -11.2], asleep: 13.1 },
            Out { half: 8.4, up: [32.8, 35.5], along: [-19.5, -17.8], asleep: 12.5 },
        ],
    }),
    health: 110.0,
    weight: 40.0,
    budges: 0.4,
    heat: 100.0,
    speed: 9.5,
    strolls: 2.2,
    // Its long legs step right through snow.
    slowed_by_snow: 0.012,
    wary: 0.8,
    keen: 0.8,
    talks: Some(Talk { usually: (Sound::Grunt, 40.0), in_autumn: (Sound::Bellow, 45.0), alarm: None }),
    // It eats what deer do, but four times as much, and more of it is twigs, as they grow where few deer come through. These
    // add up to less than 1, as it only does well where little else eats them: or it crowds out hares.
    eats: &[grows(Wild::Grass, 0.22), grows(Wild::Twigs, 0.41), Food::Crops],
    endures: 13.0,
    stands: -40.0,
    // Unlike deer, it gets at nothing under deeper snow, and lives on bark then.
    digs: 9.0,
    young: Young { every: 20.0, ..Young::DEFAULT },
    lives: 15.0,
    away: Away::Numbers(Numbers {
        saved_as: "moose",
        kcal: 62200.0,
        dies: 0.01,
        grows: 0.02,
        flows: 5.0,
        starts: 0.012,
        burns: 1.11,
        // It lives alone and eats what grows everywhere, so an old world has room for as many as a new one.
        joins_old_worlds: true,
        grazes: Some(Grazes { supports: 0.006, ..Grazes::DEFAULT }),
        ..Numbers::DEFAULT
    }),
    bones: 10,
    fat: Fat { least: 0, if_fat: 5.0 },
    skin: Some((Item::Hide, 5)),
    tame: Some(Tame { hearts: 5, likes: Likes::HayAndBrowse, nose: 2.2, bed: Some(Bed::Large) }),
    ..Species::DEFAULT
};
