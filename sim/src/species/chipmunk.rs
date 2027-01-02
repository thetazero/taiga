use super::*;

pub(super) const SPECIES: Species = Species {
    name: "chipmunk",
    seed: 4,
    size: (0.4, 0.5),
    // Asleep, its tail is laid down.
    hitboxes: Hitboxes::Long(Long { body: [-5.6, 9.8], asleep: 3.7, out: &[] }),
    health: 4.0,
    weight: 0.03,
    heat: 0.3,
    speed: 7.0,
    in_water: InWater::SweptOff,
    wary: 0.4,
    keen: 0.4,
    home: Home::Burrow(Hole { headroom: 1, heaps: 2, family: 5 }),
    eats: &[grows(Wild::Grass, 0.03), grows(Wild::Berries, 0.06), Food::Crops, grows(Wild::Nuts, 0.94)],
    efficiency: 0.42,
    endures: 3.0,
    stands: -15.0,
    claws: DIGGERS,
    young: Young { every: 3.0, ..Young::DEFAULT },
    hibernates: Some(Hibernation { fat: 0.7, uses: 0.06 }),
    away: Away::Numbers(Numbers {
        saved_as: "chipmunk",
        kcal: 43.3,
        // Half as much as others get, so that half as many live on the same food.
        gets: 0.25,
        dies: 0.06,
        grows: 0.07,
        flows: 1.5,
        starts: 0.1875,
        burns: 1.23,
        grazes: Some(Grazes { supports: 0.0625, ..Grazes::DEFAULT }),
        ..Numbers::DEFAULT
    }),
    fakes: &["needs less in autumn, as if it had a hoard"],
    ..Species::DEFAULT
};
