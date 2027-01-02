use super::*;
use crate::dragons;

pub(super) const SPECIES: Species = Species {
    name: "ice dragon",
    seed: 19,
    // One that has just hatched. It grows: see `dragons`.
    size: (1.0, 1.3),
    health: 120.0,
    // Light for how big it is, as it flies.
    weight: 4.0,
    // One that has just hatched. Bigger ones budge less.
    budges: 0.4,
    // It's as cold as what's around it.
    heat: 0.0,
    // It also flies, but not as birds do: see `dragons`.
    moves: Moves::Walks,
    speed: dragons::FLIES,
    jumps: TWO_BLOCKS,
    slowed_by_snow: 0.01,
    goes_on: false,
    wary: 1.0,
    keen: 6.0,
    dozes: false,
    fights: Fights::Always,
    bite: Some(Bite::DEFAULT),
    cries: Some(Sound::BearGrowl),
    // Only what's large.
    eats: &[game(Kind::Deer), game(Kind::Moose), game(Kind::Bear), game(Kind::Wolf), game(Kind::Sheep), Food::Player],
    endures: 20.0,
    // It's made of ice.
    stands: f32::NEG_INFINITY,
    claws: Claws { strength: 1.0, tier: Tier::Soft, gnaws: false },
    hunts: Some(Hunt { hours: Hours::All, pack: false }),
    young: Young {
        // From egg to egg: a year until it hatches, five that the young lives with it, and about six more.
        every: 287.0,
        fat: 0.8,
        costs: 0.4,
        eggs: Eggs::Nest(Site::Lair, EggOf::Dragon),
        hatches: YEAR,
    },
    yields: Yields::WITH_EGGS,
    lives: dragons::LIVES,
    away: Away::AsTheyAre {
        // It's as big as a bear, but far lighter, as it flies.
        kcal: 8890.0,
        // A deer lasts it for over two days, and a bear for five.
        needs: 6670.0,
    },
    bones: 8,
    skin: Some((Item::Hide, 4)),
    ..Species::DEFAULT
};
