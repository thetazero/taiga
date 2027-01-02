use super::*;

pub(super) const SPECIES: Species = Species {
    name: "wolf",
    seed: 3,
    size: (0.6, 0.9),
    hitboxes: Hitboxes::Long(Long {
        body: [-8.0, 8.5],
        asleep: 9.2,
        out: &[
            Out { half: 3.2, up: [9.5, 18.0], along: [-17.5, -7.5], asleep: 8.7 },
            Out { half: 1.5, up: [8.0, 11.5], along: [8.5, 18.0], asleep: 3.8 },
        ],
    }),
    health: 50.0,
    weight: 4.5,
    heat: 20.0,
    speed: 7.6,
    strolls: 1.8,
    jumps: TWO_BLOCKS,
    slowed_by_snow: 0.035,
    wary: 1.0,
    keen: 3.0,
    sleeps: Sleeps::ByDay,
    fights: Fights::Always,
    bite: Some(Bite::DEFAULT),
    cries: Some(Sound::Yelp),
    // Others aren't worth it, or fly off.
    eats: &[
        prey(Kind::Deer, 0.5, 0.05),
        prey(Kind::Sheep, 0.3, 0.05),
        prey(Kind::Hare, 1.0, 0.09),
        prey(Kind::Beaver, 0.05, 0.015),
        prey(Kind::Moose, 0.05, 0.006),
        Food::Player,
    ],
    endures: 5.0,
    stands: -40.0,
    hunts: Some(Hunt { hours: Hours::All, pack: true }),
    young: Young { every: 11.0, ..Young::DEFAULT },
    lives: 12.0,
    away: Away::Numbers(Numbers {
        saved_as: "wolf",
        kcal: 6440.0,
        keeps: 0.12,
        dies: 0.02,
        grows: 0.03,
        flows: 12.0,
        starts: 0.008,
        burns: 1.1,
        ..Numbers::DEFAULT
    }),
    bones: 3,
    fat: Fat { least: 1, if_fat: 0.0 },
    skin: Some((Item::Hide, 1)),
    tame: Some(Tame { hearts: 5, likes: Likes::Meat, ..Tame::DEFAULT }),
    ..Species::DEFAULT
};
