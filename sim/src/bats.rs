//! How bats near players get from one cave to another: see `regions::caves`. Nobody sees them come or go, and they only do if
//! there's a way through the air between the cave and the sky.

use crate::animals::{Animal, Kind};
use crate::chunk::{ChunkPos, SIZE};
use crate::places::PlaceSet;
use crate::populations::{chunk_of, is_wild};
use crate::regions::real::Head;
use crate::tally::Why;
use crate::{Block, Sim, World};
use glam::IVec3;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// How many cells are looked at for a way out, at most.
const LOOKS: usize = 50_000;

impl World {
    /// Whether a bat gets from a cell to the sky. It looks toward `mouth` first, as that's the quickest.
    fn flies_out(&self, from: IVec3, mouth: IVec3) -> bool {
        let far = |p: IVec3| Reverse(p.distance_squared(mouth));
        let is_open = |p: IVec3| !self.stops_birds(p) && !self.at(p).is_some_and(Block::is_wet);
        if !is_open(from) {
            return false;
        }
        let mut seen = PlaceSet::from_iter([from]);
        let mut next = BinaryHeap::from([(far(from), from.to_array())]);
        while let Some((_, cell)) = next.pop() {
            let p = IVec3::from_array(cell);
            // Where nothing is loaded, it's as it was, and all caves are open then.
            if self.sees_sky(p) {
                return true;
            }
            if seen.len() >= LOOKS {
                return false;
            }
            for side in [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z] {
                let to = p + side;
                let is_loaded = self.chunks.is_loaded(&ChunkPos::of_block(to.x, to.z));
                if (!is_loaded || is_open(to)) && seen.insert(to) {
                    next.push((far(to), to.to_array()));
                }
            }
        }
        false
    }

    /// Whether bats get into the cave with its mouth in a chunk.
    fn lets_bats_in(&self, pos: ChunkPos) -> bool {
        let caves = self.land.terrain.caves(pos.x * SIZE, pos.z * SIZE, SIZE);
        let mut here = caves.iter().filter(|cave| ChunkPos::of_block(cave.mouth.x, cave.mouth.z) == pos);
        here.any(|cave| [cave.back, cave.hall].iter().any(|at| self.flies_out(*at, cave.mouth)))
    }
}

impl Sim {
    /// In a step of `Regions`, some bats fly from loaded caves to others, and some come from those that aren't loaded.
    pub(crate) fn bats_change_caves(&mut self) {
        let mut all = std::mem::take(&mut self.animals.all);
        let mut come = Vec::new();
        all.retain(|bat| {
            let Some(to) = self.leaves_cave(bat) else { return true };
            self.animals.ecology.tally.note(bat.kind, Why::Left);
            let head = Head { at: to, ..bat.head() };
            if self.world.chunks.is_loaded(&chunk_of(to)) {
                come.push(head);
            } else if let Some(regions) = self.populations.regions_mut() {
                regions.leave(head);
            }
            false
        });
        self.animals.all = all;
        if let Some(regions) = self.populations.regions_mut() {
            come.extend(regions.bats_come(|pos| self.world.lets_bats_in(pos)));
        }
        self.let_come(come);
    }

    /// Where the cave is that one leaves for in a step, if it does and can. The young stay.
    fn leaves_cave(&mut self, bat: &Animal) -> Option<crate::Flat> {
        if bat.kind != Kind::Bat || !is_wild(bat) || bat.is_young() || self.world.is_webbed(&bat.body()) {
            return None;
        }
        let to = self.populations.regions_mut()?.bat_flies_to(bat.pos.xz())?;
        let home = self.populations.regions()?.cave_of(bat.pos.xz())?;
        let from = bat.middle().floor().as_ivec3();
        let mouth = IVec3::new(home.x * SIZE + SIZE / 2, from.y, home.z * SIZE + SIZE / 2);
        let there = chunk_of(to);
        let gets_there = !self.world.chunks.is_loaded(&there) || self.world.lets_bats_in(there);
        (gets_there && !self.would_see(bat.middle()) && self.world.flies_out(from, mouth)).then_some(to)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::regions::Regions;
    use crate::regions::kinds::{FOOD, Food};
    use crate::regions::real::number;
    use crate::ways::{CHUNKS, Ways};
    use crate::{Point, made};
    use glam::Vec3;

    /// By a cave, with another one 160 blocks off, and nothing else that animals live on. The player is out of sight.
    fn by_cave() -> (Sim, ChunkPos, ChunkPos) {
        let mouth = made::cave().mouth;
        let mut sim = made::sim(1, 4);
        (sim.animals.spawning, sim.collapses, sim.flows) = (false, false, false);
        sim.world.prepare(mouth.x, mouth.z);
        sim.player.pos = Point::from(mouth.as_vec3() + Vec3::new(0.5, 40.0, 0.5));
        while !sim.world.is_settled() {
            sim.stream();
        }
        let here = ChunkPos::of_block(mouth.x, mouth.z);
        let there = ChunkPos::new(here.x + 10, here.z);
        let mut fits = vec![[0.0; FOOD]; (CHUNKS * CHUNKS) as usize];
        for at in [here, there] {
            fits[(at.z.rem_euclid(CHUNKS) * CHUNKS + at.x.rem_euclid(CHUNKS)) as usize][Food::Gnats as usize] = 1.0;
        }
        sim.populations.set(Regions::of(Ways::all_land(), fits), &sim.world.chunks);
        sim.tick_numbers();
        (sim, here, there)
    }

    /// Fill the tunnel from the mouth.
    fn close(sim: &mut Sim) {
        let cave = made::cave();
        let x = cave.mouth.x - 10;
        for (&(_, z), hollow) in cave.hollows.iter().filter(|(at, _)| at.0 == x) {
            (hollow.floor..=hollow.ceiling).for_each(|y| sim.world.set(IVec3::new(x, y, z), Block::Stone));
        }
    }

    #[test]
    fn bats_get_into_a_cave_until_its_closed() {
        let (mut sim, here, there) = by_cave();
        assert!(sim.world.lets_bats_in(here) && !sim.world.lets_bats_in(there), "there's no cave in this world");
        close(&mut sim);
        assert!(!sim.world.lets_bats_in(here));
    }

    #[test]
    fn bats_leave_their_cave_and_others_come_and_none_are_lost() {
        let (mut sim, _, there) = by_cave();
        let bat = number(Kind::Bat).unwrap();
        let hall = Point::from(made::cave().hall.as_vec3() + Vec3::new(0.5, 1.0, 0.5));
        sim.animals.all = (0..20).map(|_| Animal::at(Kind::Bat, hall)).collect();
        let count = |sim: &Sim| (sim.animals.all.len(), sim.populations.regions().unwrap().count_all(bat));
        let steps = |sim: &mut Sim| (0..500).for_each(|_| sim.bats_change_caves());
        close(&mut sim);
        steps(&mut sim);
        assert_eq!(count(&sim), (20, 0.0), "it's closed");
        let cave = made::cave();
        for (&(x, z), hollow) in cave.hollows.iter().filter(|(at, _)| at.0 == cave.mouth.x - 10) {
            (hollow.floor..=hollow.ceiling).for_each(|y| sim.world.set(IVec3::new(x, y, z), Block::Air));
        }
        steps(&mut sim);
        let (left, gone) = count(&sim);
        // Some came back, and wait for room.
        let back = sim.animals.ecology.tally.count(Kind::Bat, Why::Arrived);
        assert!(gone > 0.0 && (left + back as usize) as f64 + gone == 20.0, "{left} {gone} {back}");
        // All that are there now come from the other one.
        sim.animals.all.clear();
        let region = sim.populations.regions_mut().unwrap().at(there, false).unwrap();
        region.set_count(bat, 1000.0);
        (0..20).for_each(|_| sim.bats_change_caves());
        (0..200).for_each(|_| {
            sim.ticks += 60;
            sim.tick_numbers();
        });
        let tally = &sim.animals.ecology.tally;
        let came = tally.count(Kind::Bat, Why::Arrived) - back;
        let (here, far) = count(&sim);
        assert!(here > 0 && far + f64::from(came) == 1000.0, "{here} {far} {came}");
        assert!(
            sim.animals.all.iter().all(|a| a.kind == Kind::Bat && !sim.world.sees_sky(a.middle().floor().as_ivec3()))
        );
    }
}
