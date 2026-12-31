//! What's done every so often, but not in every tick, and in which ticks that is. No two of these are ever in the same one, or that
//! would take a lot longer than the others. What each animal, chunk or hive does in its own turn isn't here.

use crate::animals::DECIDES;
use crate::{Sim, TICK, TICK_RATE};

const SECOND: u32 = TICK_RATE as u32;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Job {
    /// Heat passes in and around rooms and fires.
    Heat,
    Crops,
    /// Bushes under a roof grow, or freeze.
    Roofed,
    Spoiling,
    /// Rain and snow put torches and candles out.
    Douse,
    /// Torches that are carried burn down.
    BurnTorches,
    /// Clothes wear.
    WearClothes,
    /// Sticks fall from trees.
    Sticks,
    /// Grass under boats is flattened.
    Flatten,
    Bees,
    /// Frost walkers may appear.
    Walkers,
    Nests,
    Lodges,
    /// It's looked up where lodges could be on the land that's loaded.
    Squares,
    /// Dragons live on, come, and plan their hunts.
    Dragons,
    /// Burrows may cave in.
    Burrows,
    /// Animals that had no room to turn up in try again.
    TurnUp,
    /// Geese set off, or pass by.
    Geese,
    /// How high flocks have to fly.
    FlockHeight,
    /// Flocks that are down join each other.
    Rafts,
    /// Pale hearts go dark or wake, and make miners.
    Hearts,
    /// Lava creeps on.
    Lava,
    /// Something may come out of it.
    LavaLife,
    /// It's looked at whether players have earned any.
    Advancements,
}

impl Job {
    const ALL: [Self; 24] = [
        Self::Heat,
        Self::Crops,
        Self::Roofed,
        Self::Spoiling,
        Self::Douse,
        Self::BurnTorches,
        Self::WearClothes,
        Self::Sticks,
        Self::Flatten,
        Self::Bees,
        Self::Walkers,
        Self::Nests,
        Self::Lodges,
        Self::Squares,
        Self::Dragons,
        Self::Burrows,
        Self::TurnUp,
        Self::Geese,
        Self::FlockHeight,
        Self::Rafts,
        Self::Hearts,
        Self::Lava,
        Self::LavaLife,
        Self::Advancements,
    ];

    /// How many ticks there are from one time to the next, and which of those it's in. Water moves in every third tick, those with a
    /// remainder of 1, so none is in one of these.
    const fn timing(self) -> (u32, u32) {
        match self {
            Self::Heat => (SECOND / 4, 0),
            Self::Crops => (SECOND / 4, 2),
            Self::Spoiling => (SECOND / 4, 5),
            Self::Douse => (SECOND / 4, 8),
            Self::Nests => (SECOND / 2, 3),
            Self::Lodges => (SECOND / 2, 6),
            Self::Dragons => (SECOND / 2, 9),
            Self::Squares => (SECOND / 2, 12),
            Self::Bees => (SECOND, 11),
            Self::Sticks => (SECOND, 14),
            Self::Burrows => (SECOND, 18),
            Self::Geese => (SECOND, 21),
            Self::TurnUp => (SECOND, 24),
            Self::Walkers => (SECOND, 26),
            Self::Flatten => (SECOND, 29),
            Self::WearClothes => (SECOND, 41),
            Self::BurnTorches => (SECOND, 44),
            Self::Advancements => (SECOND, 48),
            Self::FlockHeight => (SECOND, 56),
            Self::Rafts => (SECOND, 59),
            Self::Hearts => (SECOND, 54),
            Self::Lava => (SECOND, 51),
            Self::LavaLife => (SECOND, 57),
            Self::Roofed => (40 * SECOND, 27),
        }
    }

    /// How many ticks there are from one time to the next.
    pub const fn ticks(self) -> u32 {
        self.timing().0
    }

    /// The same in seconds.
    pub const fn seconds(self) -> f32 {
        self.ticks() as f32 * TICK
    }

    /// Whether it's done in this tick.
    pub const fn is_due(self, tick: u32) -> bool {
        let (every, at) = self.timing();
        tick % every == at
    }

    /// Whether it goes over all animals, also those that doze.
    const fn needs_all_animals(self) -> bool {
        matches!(
            self,
            Self::Nests
                | Self::Lodges
                | Self::Squares
                | Self::Dragons
                | Self::Burrows
                | Self::TurnUp
                | Self::Geese
                | Self::Hearts
                | Self::LavaLife
        )
    }
}

/// Whether something in this tick goes over all animals.
pub(crate) fn need_all_animals(tick: u32) -> bool {
    Job::ALL.iter().any(|job| job.needs_all_animals() && job.is_due(tick))
}

// Animals that are put aside in a tick are gone from what others know of them in that same one: see `Sim::looks_again`.
const _: () = {
    let mut i = 0;
    while i < Job::ALL.len() {
        let job = Job::ALL[i];
        assert!(job as usize == i, "they're in the same order as in `Job`");
        assert!(!job.needs_all_animals() || (job.ticks() % DECIDES == 0 && job.timing().1 % DECIDES == 0));
        i += 1;
    }
};

impl Sim {
    /// Whether it's done now.
    pub(crate) fn is_due(&self, job: Job) -> bool {
        job.is_due(self.ticks)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::water;

    #[test]
    fn each_is_done_every_so_often_and_never_two_in_the_same_tick() {
        let longest = Job::ALL.map(Job::ticks).into_iter().max().unwrap();
        let mut done = [0; Job::ALL.len()];
        for tick in 0..longest {
            let due: Vec<_> = Job::ALL.into_iter().filter(|job| job.is_due(tick)).collect();
            assert!(due.len() <= 1, "{due:?} are all in tick {tick}");
            assert!(due.is_empty() || !water::moves_in(tick), "{due:?} is in a tick in which water moves");
            due.into_iter().for_each(|job| done[job as usize] += 1);
        }
        assert_eq!(done, Job::ALL.map(|job| longest / job.ticks()));
    }
}
