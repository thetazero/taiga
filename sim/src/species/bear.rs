use super::*;

pub(super) const SPECIES: Species = Species {
    name: "bear",
    seed: 7,
    size: (0.9, 1.4),
    hitboxes: Hitboxes::Long(Long {
        body: [-11.0, 17.0],
        asleep: 16.0,
        out: &[Out { half: 4.9, up: [12.5, 23.0], along: [-24.0, -10.0], asleep: 10.5 }],
    }),
    health: 120.0,
    weight: 25.0,
    budges: 0.4,
    heat: 65.0,
    // It can be run from, but not in snow.
    speed: 6.8,
    strolls: 1.5,
    jumps: TWO_BLOCKS,
    slowed_by_snow: 0.025,
    wary: 1.0,
    keen: 3.0,
    home: Home::Den(Hole { headroom: 2, heaps: 6, family: 1 }),
    fights: Fights::Always,
    bite: Some(Bite { hurts: 25.0, reach: 1.4 }),
    cries: Some(Sound::BearGrowl),
    // It doesn't bother with hares. Salmon it only gets at in shallow water.
    // Like brown bears in Sweden, which get about 45% of their energy from berries, 14-30% from moose, mostly calves and
    // carcasses, 14-22% from insects and 12-18% from greens (Dahle et al. 1998), but with salmon, as in Alaska. Honey stands for
    // insects, too. Where there are pines, bears eat a lot of their seeds, mostly out of what squirrels stored. They find less of
    // each than these parts say, so those add up to over 1: `taiga regions` tells what they eat in the end.
    eats: &[
        grows(Wild::Honey, 0.12),
        in_patches(Wild::Berries, 0.45, 4.1),
        grows(Wild::Cones, 0.15),
        prey(Kind::Salmon, 0.6, 0.05),
        prey(Kind::Deer, 0.5, 0.025),
        prey(Kind::Moose, 0.05, 0.006),
        grows(Wild::Grass, 0.06),
        Food::Crops,
        Food::Player,
    ],
    efficiency: 3.0,
    endures: 6.0,
    stands: -40.0,
    claws: DIGGERS,
    fasts: true,
    lean: true,
    hunts: Some(Hunt { hours: Hours::All, pack: false }),
    young: Young { every: 11.0, fat: 0.6, costs: 0.1, ..Young::DEFAULT },
    lives: 25.0,
    // It comes out thin. That's enough for a whole winter, even out in the open.
    hibernates: Some(Hibernation { fat: 0.85, uses: 0.32 }),
    away: Away::Numbers(Numbers {
        saved_as: "bear",
        kcal: 33300.0,
        // It lives mostly on plants, so it keeps nearly as much of what it eats as those that only do.
        keeps: 0.45,
        dies: 0.015,
        grows: 0.03,
        flows: 5.0,
        starts: 0.017,
        burns: 1.1,
        grazes: Some(Grazes { supports: 0.0075, ..Grazes::DEFAULT }),
        ..Numbers::DEFAULT
    }),
    bones: 6,
    fat: Fat { least: 1, if_fat: 6.0 },
    skin: Some((Item::Fur, 5)),
    ..Species::DEFAULT
};
