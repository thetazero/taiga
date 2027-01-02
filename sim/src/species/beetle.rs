use super::*;
use crate::cave_life;

pub(super) const SPECIES: Species = Species {
    name: "giant beetle",
    seed: 22,
    size: (0.8, 0.6),
    hitboxes: Hitboxes::Long(Long { body: [-13.4, 8.2], asleep: 7.0, out: &[] }),
    health: 30.0,
    weight: 0.8,
    // It's as cold as what's around it.
    heat: 0.0,
    // It can be walked away from.
    speed: 3.2,
    slowed_by_snow: 0.05,
    goes_on: false,
    // It hardly sees.
    wary: 0.5,
    keen: 1.5,
    // It's always dark where it is.
    sleeps: Sleeps::Never,
    home: Home::Cave,
    fights: Fights::WhenHurt,
    bite: Some(Bite { hurts: cave_life::BEETLE_BITE, reach: 1.2 }),
    eats: &[grows(Wild::Fungi, 1.0)],
    efficiency: 0.046,
    endures: 30.0,
    stands: NEVER_COLD,
    young: Young { every: 11.0, ..Young::DEFAULT },
    away: Away::Numbers(Numbers {
        saved_as: "beetle",
        kcal: 1110.0,
        // Few fungi grow in a cave, so whatever is big there has to live slowly: it needs little, and has few young.
        dies: 0.002,
        grows: 0.03,
        flows: 0.0,
        starts: 1.2,
        burns: 1.02,
        grazes: Some(Grazes { supports: 3.0, ..Grazes::DEFAULT }),
        ..Numbers::DEFAULT
    }),
    // Its shell is as good as a bone.
    bones: 1,
    ..Species::DEFAULT
};
