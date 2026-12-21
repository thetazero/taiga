//! Bats fly from one cave to another. All else that lives in caves stays in its own: see `Kind::flows`.
//!
//! Far from players, bats go to better regions as birds do. Where land is loaded, each of them may fly to any other cave that
//! isn't too far, and as many come from caves that aren't loaded as go there if there are as many bats in both.

use super::kinds::{BAT, Food};
use super::real::{Head, PASSING, whole};
use super::{Regions, SIDE, chunk, herds, index};
use crate::Flat;
use crate::chunk::ChunkPos;
use crate::populations::chunk_of;

/// How far off caves are that a bat flies to, in chunks.
const FLIES: i32 = SIDE;
/// How likely a bat flies to each of those in a step of `Regions`. Around most caves there are about ten, so one in seven
/// bats leaves its cave in a day.
const LEAVES: f32 = 0.002;

impl Regions {
    /// Whether the mouth of a cave is in a chunk.
    pub(super) fn has_cave(&self, i: usize) -> bool {
        self.fits.get(i).is_some_and(|fits| fits[Food::Gnats as usize] > 0.0) && self.region_of(false, (i, 0)).is_some()
    }

    /// The chunks with caves around one, from the nearest.
    fn caves_around(&self, pos: ChunkPos) -> Vec<usize> {
        let all = (-FLIES..=FLIES).flat_map(|x| (-FLIES..=FLIES).map(move |z| (x * x + z * z, x, z)));
        let near = all.filter(|(far, ..)| *far <= FLIES * FLIES).map(|(far, x, z)| (far, index(pos.x + x, pos.z + z)));
        let mut caves: Vec<_> = near.filter(|(_, i)| self.has_cave(*i)).collect();
        caves.sort_unstable();
        caves.into_iter().map(|(_, i)| i).collect()
    }

    /// The chunk of the mouth of the cave that something is in.
    pub(crate) fn cave_of(&self, at: Flat) -> Option<ChunkPos> {
        self.caves_around(chunk_of(at)).first().map(|i| chunk(*i))
    }

    /// The other cave that a bat flies to in a step, if it does.
    pub(crate) fn bat_flies_to(&mut self, at: Flat) -> Option<Flat> {
        let others = self.caves_around(chunk_of(at)).into_iter().skip(1);
        others.into_iter().find(|_| self.random.next() < LEAVES).map(herds::middle)
    }

    /// The bats that come to loaded caves from others in a step, if they get in there.
    pub(crate) fn bats_come(&mut self, gets_in: impl Fn(ChunkPos) -> bool) -> Vec<Head> {
        // Always in the same order.
        let mut caves: Vec<_> = self.real.iter().copied().filter(|i| self.has_cave(*i)).collect();
        caves.sort_unstable();
        let mut heads = Vec::new();
        for to in caves {
            for from in self.caves_around(chunk(to)) {
                let Some(region) = self.region_of(false, (from, 0)).filter(|_| !self.real.contains(&from)) else {
                    continue;
                };
                let count = whole(self.bats_in(region, from) * LEAVES, self.random.next());
                if count > 0.0 && gets_in(chunk(to)) {
                    self.take(BAT, region, (to, region), count, &mut heads);
                }
            }
        }
        heads
    }

    /// About how many bats of a region are in one of its chunks that isn't loaded.
    fn bats_in(&self, region: usize, i: usize) -> f32 {
        let share = self.likes(BAT, i) / self.all[region].room[BAT].max(PASSING);
        self.all[region].count(BAT) * share.min(1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::super::kinds::{BEETLE, FOOD, KINDS, SALAMANDER};
    use super::super::{CHUNKS, NOWHERE};
    use super::*;
    use crate::animals::Kind;
    use crate::ways::Ways;

    fn pos(x: i32, z: i32) -> ChunkPos {
        ChunkPos { x, z }
    }

    /// Land with caves in these chunks, and nothing else.
    fn world(caves: &[ChunkPos]) -> Regions {
        let mut fits = vec![[0.0; FOOD]; (CHUNKS * CHUNKS) as usize];
        for at in caves {
            fits[index(at.x, at.z)][Food::Gnats as usize] = 1.0;
            fits[index(at.x, at.z)][Food::Fungi as usize] = 1.0;
        }
        Regions::of(Ways::all_land(), fits)
    }

    const HERE: ChunkPos = ChunkPos { x: 5, z: 5 };
    /// In the square beside that.
    const THERE: ChunkPos = ChunkPos { x: 22, z: 5 };

    #[test]
    fn far_away_an_empty_cave_gets_bats_from_others_but_nothing_else() {
        let mut world = world(&[HERE, THERE]);
        let kinds = [BAT, BEETLE, SALAMANDER, KINDS.len() - 1];
        kinds.iter().for_each(|k| world.at(HERE, false).unwrap().set_count(*k, 16.0));
        let there = |world: &mut Regions, days: usize| {
            (0..days).for_each(|_| world.pass());
            kinds.map(|k| world.at(THERE, false).unwrap().count(k))
        };
        // About as many as one cave feeds.
        let [bats, others @ ..] = there(&mut world, 20);
        assert!(bats >= 1.0 && others == [0.0; 3], "{bats} {others:?}");
    }

    #[test]
    fn however_many_are_hunted_no_bats_go_where_there_are_no_caves() {
        let mut world = world(&[HERE]);
        world.at(HERE, false).unwrap().set_count(BAT, 8.0);
        world.at(HERE, false).unwrap().set_count(KINDS.len() - 1, 1000.0);
        let here = world.region_of(false, (index(HERE.x, HERE.z), 0)).unwrap();
        assert!(world.all[here].good(BAT) < -KINDS[BAT].dies && world.all[here].good(BAT) > NOWHERE);
        super::super::flow(&mut world.all);
        assert_eq!(world.at(HERE, false).unwrap().count(BAT), 8.0);
    }

    #[test]
    fn as_many_bats_fly_off_as_come_and_none_get_lost() {
        let mut world = world(&[HERE, THERE]);
        world.load(HERE, |_| false);
        world.at(THERE, false).unwrap().set_count(BAT, 4000.0);
        let [here, there] = [HERE, THERE].map(|p| index(p.x, p.z));
        let share = world.bats_in(world.region_of(false, (there, 0)).unwrap(), there);
        const TIMES: usize = 100;
        let mut came = 0;
        for _ in 0..TIMES {
            let bats = world.bats_come(|_| true);
            assert!(bats.iter().all(|b| b.kind == Kind::Bat && chunk_of(b.at) == HERE));
            came += bats.len();
            assert_eq!(world.count(BAT) + bats.len() as f64, 4000.0);
            bats.into_iter().for_each(|b| world.leave(Head { at: herds::middle(there), ..b }));
        }
        let off: Vec<_> = (0..20_000).filter_map(|_| world.bat_flies_to(herds::middle(here))).collect();
        assert!(off.iter().all(|to| chunk_of(*to) == THERE));
        let [off, came] = [off.len() as f32 / 20_000.0, came as f32 / TIMES as f32 / share];
        assert!(off > 0.0 && (came / off - 1.0).abs() < 0.5, "{off} {came}");
        assert!((0..TIMES).all(|_| world.bats_come(|_| false).is_empty()), "it's closed");
        assert_eq!(world.count(BAT), 4000.0);
    }

    #[test]
    fn bats_only_fly_so_far() {
        let far = pos(HERE.x + FLIES + 1, HERE.z);
        assert_eq!(world(&[HERE, THERE, far]).caves_around(HERE), [HERE, THERE].map(|p| index(p.x, p.z)));
    }
}
