use super::*;

pub(super) const SPECIES: Species = Species {
    name: "hare",
    seed: 0,
    size: (0.4, 0.5),
    hitboxes: Hitboxes::Long(Long {
        body: [-6.5, 5.2],
        asleep: 5.1,
        out: &[Out { half: 1.7, up: [8.0, 12.0], along: [-4.2, -3.2], asleep: 5.1 }],
    }),
    health: 8.0,
    weight: 0.5,
    heat: 3.0,
    speed: 8.5,
    wary: 0.7,
    keen: 0.7,
    home: Home::Burrow(Hole { headroom: 1, heaps: 2, family: 5 }),
    eats: &[grows(Wild::Grass, 0.1), grows(Wild::Twigs, 0.9), Food::Crops],
    efficiency: 0.46,
    endures: 5.5,
    claws: DIGGERS,
    young: Young { every: 3.0, ..Young::DEFAULT },
    away: Away::Numbers(Numbers {
        saved_as: "hare",
        // It's worth twice as much as what else is as small, as wolves live on hares: half as many feed as many wolves.
        kcal: 1000.0,
        dies: 0.04,
        grows: 0.07,
        flows: 1.5,
        starts: 0.42,
        burns: 1.18,
        grazes: Some(Grazes { supports: 0.2, ..Grazes::DEFAULT }),
        ..Numbers::DEFAULT
    }),
    skin: Some((Item::Hide, 1)),
    tame: Some(Tame { bed: Some(Bed::Small), ..Tame::DEFAULT }),
    ..Species::DEFAULT
};
