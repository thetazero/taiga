use super::*;

pub(super) const SPECIES: Species = Species {
    name: "sheep",
    seed: 26,
    size: (0.7, 1.0),
    hitboxes: Hitboxes::Long(Long {
        body: [-10.2, 8.2],
        asleep: 9.8,
        out: &[Out { half: 4.5, up: [12.4, 18.2], along: [-14.8, -6.0], asleep: 8.3 }],
    }),
    health: 32.0,
    weight: 6.0,
    heat: 25.0,
    // Slower than a wolf, and than a player who runs.
    speed: 6.8,
    // Herds that go any faster leave some behind at corners.
    strolls: 1.2,
    // It climbs where hardly anything else gets. Tame ones don't bother to: see `Animal::jump_speed`.
    jumps: TWO_BLOCKS,
    slowed_by_snow: 0.05,
    wary: 1.0,
    keen: 1.0,
    herds: Some(Habits {
        long: 0,
        warm: None,
        a_day: 1,
        leaves: 5,
        returns: 19,
        splits: 24.0,
        merges: 5.0,
        room: 800,
        high: true,
    }),
    talks: Some(Talk { usually: (Sound::Bleat, 50.0), in_autumn: (Sound::Bleat, 50.0), alarm: Some(Sound::Bleat) }),
    // High in the mountains there are no trees, so it doesn't know bark. Winters are long there: with its fleece it stands more
    // cold than any other, it scrapes away much snow, and where that's too deep, it lives off its fat until spring.
    eats: &[grows(Wild::Grass, 1.0), Food::Crops],
    endures: 26.0,
    stands: -45.0,
    digs: 15.5,
    young: Young { every: 11.0, ..Young::DEFAULT },
    lives: 10.0,
    away: Away::Numbers(Numbers {
        saved_as: "sheep",
        kcal: 5560.0,
        dies: 0.015,
        grows: 0.03,
        flows: 0.0,
        starts: 12.0,
        burns: 1.12,
        grazes: Some(Grazes {
            supports: 0.06,
            // What grows there is thin, so it needs more of it than deer, or there'd be more and more of them.
            scarce: 0.6,
        }),
        ..Numbers::DEFAULT
    }),
    bones: 3,
    fat: Fat { least: 0, if_fat: 2.0 },
    // Its fleece is only of use shorn off: see `wool`.
    skin: Some((Item::Hide, 1)),
    tame: Some(Tame { bed: Some(Bed::Large), ..Tame::DEFAULT }),
    ..Species::DEFAULT
};
