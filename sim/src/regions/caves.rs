//! Bats fly from one cave to another. All else that lives in caves stays in its own: see `Kind::flows`.
//!
//! Far from players, bats go to better regions as birds do. Where land is loaded, each of them may fly to any other cave that
//! isn't too far, and as many come from caves that aren't loaded as go there if there are as many bats in both.

use super::kinds::{BAT, Food};
use super::real::{Head, PASSING, whole};
use super::{Regions, SIDE, chunk, herds, index};
use crate::Flat;
use crate::chunk::ChunkPos;

/// How far off caves are that a bat flies to, in chunks.
const FLIES: i32 = SIDE;
/// How likely a bat flies to each of those in a step of `Regions` at night, which three to five of the eight in a day are.
/// Around most caves there are about ten, so one in seven bats leaves its cave in a day. An empty cave gets 1.6% of the bats
/// of each of those in a day. Far from players, that's 2% of those in each region beside it, by `Kind::flows`.
const LEAVES: f32 = 0.004;

impl Regions {
    /// Whether the mouth of a cave is in a chunk.
    pub(super) fn has_cave(&self, i: usize) -> bool {
        self.fits.get(i).is_some_and(|fits| fits[Food::Gnats as usize] > 0.0) && self.region_of(false, (i, 0)).is_some()
    }

    /// The chunks with caves in reach of one, without that itself, from the nearest.
    fn others(&self, cave: ChunkPos) -> Vec<usize> {
        let mut caves = self.caves_around(cave);
        caves.retain(|i| *i != index(cave.x, cave.z));
        caves
    }

    /// The chunks with caves around one, from the nearest.
    fn caves_around(&self, pos: ChunkPos) -> Vec<usize> {
        let all = (-FLIES..=FLIES).flat_map(|x| (-FLIES..=FLIES).map(move |z| (x * x + z * z, x, z)));
        let near = all.filter(|(far, ..)| *far <= FLIES * FLIES).map(|(far, x, z)| (far, index(pos.x + x, pos.z + z)));
        let mut caves: Vec<_> = near.filter(|(_, i)| self.has_cave(*i)).collect();
        caves.sort_unstable();
        caves.into_iter().map(|(_, i)| i).collect()
    }

    /// Some other cave that's in reach of a bat from this one, given by the chunk of its mouth.
    pub(crate) fn other_cave(&mut self, cave: ChunkPos) -> Option<Flat> {
        let others = self.others(cave);
        others.get((self.random.next() * others.len() as f32) as usize).copied().map(herds::middle)
    }

    /// The other cave that a bat of this one flies to in a step, if it does.
    pub(crate) fn bat_flies_to(&mut self, home: ChunkPos) -> Option<Flat> {
        self.others(home).into_iter().find(|_| self.random.next() < LEAVES).map(herds::middle)
    }

    /// The bats that would come to loaded caves from others in a step, where they are, and the chunk of the mouth of the cave
    /// that each goes to. Those that don't get in there have to be given back: see `leave`.
    pub(crate) fn bats_come(&mut self) -> Vec<(Head, ChunkPos)> {
        // Always in the same order.
        let mut caves: Vec<_> = self.real.iter().copied().filter(|i| self.has_cave(*i)).collect();
        caves.sort_unstable();
        let mut come = Vec::new();
        for to in caves {
            for from in self.caves_around(chunk(to)) {
                let Some(region) = self.region_of(false, (from, 0)).filter(|_| !self.real.contains(&from)) else {
                    continue;
                };
                let count = whole(self.bats_in(region, from) * LEAVES, self.random.next());
                let mut heads = Vec::new();
                self.take(BAT, region, (from, region), count, &mut heads);
                come.extend(heads.into_iter().map(|head| (head, chunk(to))));
            }
        }
        come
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
    use crate::populations::chunk_of;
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
        let there = index(THERE.x, THERE.z);
        let share = world.bats_in(world.region_of(false, (there, 0)).unwrap(), there);
        const TIMES: usize = 100;
        let mut came = 0;
        for _ in 0..TIMES {
            let bats = world.bats_come();
            assert!(bats.iter().all(|(b, to)| b.kind == Kind::Bat && chunk_of(b.at) == THERE && *to == HERE));
            came += bats.len();
            assert_eq!(world.count(BAT) + bats.len() as f64, 4000.0);
            bats.into_iter().for_each(|(bat, _)| world.leave(bat));
        }
        let off: Vec<_> = (0..20_000).filter_map(|_| world.bat_flies_to(HERE)).collect();
        assert!(off.iter().all(|to| chunk_of(*to) == THERE));
        let [off, came] = [off.len() as f32 / 20_000.0, came as f32 / TIMES as f32 / share];
        assert!(off > 0.0 && (came / off - 1.0).abs() < 0.5, "{off} {came}");
        assert_eq!(world.count(BAT), 4000.0);
    }

    #[test]
    fn bats_only_fly_so_far() {
        let far = pos(HERE.x + FLIES + 1, HERE.z);
        assert_eq!(world(&[HERE, THERE, far]).caves_around(HERE), [HERE, THERE].map(|p| index(p.x, p.z)));
    }

    #[test]
    fn a_bat_never_flies_to_its_own_cave_nor_leaves_out_the_nearest() {
        let near = pos(HERE.x + 1, HERE.z);
        let world = world(&[HERE, near, THERE]);
        assert_eq!(world.others(near), [HERE, THERE].map(|p| index(p.x, p.z)));
        // From where there's no cave, all are others.
        assert_eq!(world.others(pos(HERE.x + 2, HERE.z)).len(), 3);
    }
}
