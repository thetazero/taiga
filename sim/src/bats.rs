//! How bats near players get from one cave to another: see `regions::caves`. Nobody sees them come or go, and they only do if
//! there's a way through the air between the cave and the sky.

use crate::animals::{Animal, Kind};
use crate::chunk::{ChunkPos, SIZE};
use crate::places::PlaceSet;
use crate::populations::{chunk_of, is_wild};
use crate::regions::real::Head;
use crate::tally::Why;
use crate::torus::near;
use crate::{Block, Flat, Sim, World};
use glam::{IVec3, Vec2};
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
}

/// About where the mouth of a cave is, given its chunk, as counted from something in it.
fn mouth_from(at: IVec3, cave: ChunkPos) -> IVec3 {
    near(IVec3::new(cave.x * SIZE + SIZE / 2, at.y, cave.z * SIZE + SIZE / 2), at)
}

impl Sim {
    /// In a step of `Regions`, some bats fly from loaded caves to others, and some come from those that aren't loaded.
    pub(crate) fn bats_change_caves(&mut self) {
        let mut all = std::mem::take(&mut self.animals.all);
        all.retain_mut(|bat| {
            let Some(to) = self.leaves_cave(bat) else { return true };
            if self.world.chunks.is_loaded(&chunk_of(to)) {
                if let Some(mut new) = self.gets_into(chunk_of(to)) {
                    (new.life, new.food, new.health) = (bat.life, bat.food, bat.health);
                    *bat = new;
                }
                return true;
            }
            self.animals.ecology.tally.note(bat.kind, Why::Left);
            if let Some(regions) = self.populations.regions_mut() {
                regions.leave(Head { at: to, ..bat.head() });
            }
            false
        });
        let come = self.populations.regions_mut().map(|regions| regions.bats_come());
        for (head, to) in come.into_iter().flatten() {
            if let Some(bat) = self.gets_into(to) {
                self.animals.ecology.tally.note(bat.kind, Why::Arrived);
                all.push(bat);
            } else if let Some(regions) = self.populations.regions_mut() {
                regions.leave(head);
            }
        }
        self.animals.all = all;
    }

    /// Where the cave is that one leaves for in a step, if it does and can. The young stay.
    fn leaves_cave(&mut self, bat: &Animal) -> Option<Flat> {
        if bat.kind != Kind::Bat || !is_wild(bat) || bat.is_young() || self.world.is_webbed(&bat.body()) {
            return None;
        }
        let to = self.populations.regions_mut()?.bat_flies_to(bat.pos.xz())?;
        let home = self.populations.regions()?.cave_of(bat.pos.xz())?;
        (!self.would_see(bat.middle()) && self.has_way_out(bat, home)).then_some(to)
    }

    /// A bat that came to the cave with its mouth in this chunk, or one beside it, if it got in. Of a cave that's partly loaded,
    /// that's somewhere in the loaded part.
    fn gets_into(&mut self, cave: ChunkPos) -> Option<Animal> {
        let corner = Vec2::new((cave.x * SIZE) as f32, (cave.z * SIZE) as f32);
        self.turn_up_in_cave(Kind::Bat, corner).filter(|bat| self.has_way_out(bat, cave))
    }

    fn has_way_out(&self, bat: &Animal, cave: ChunkPos) -> bool {
        let at = bat.middle().floor().as_ivec3();
        self.world.flies_out(at, mouth_from(at, cave))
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

    /// Fill the tunnel from the mouth to the hall.
    fn close(sim: &mut Sim) {
        let cave = made::cave();
        let hall = cave.mouth.x - 18;
        for (&(x, z), hollow) in cave.hollows.iter().filter(|(at, _)| at.0 > hall) {
            (hollow.floor..=hollow.ceiling).for_each(|y| sim.world.set(IVec3::new(x, y, z), Block::Stone));
        }
    }

    #[test]
    fn the_mouth_is_close_by_however_its_chunk_is_counted() {
        let at = IVec3::new(-100, 20, -300);
        let cave = ChunkPos::of_block(-130, -310);
        let other = ChunkPos::new(cave.x + CHUNKS, cave.z + CHUNKS);
        assert_eq!(mouth_from(at, other), mouth_from(at, cave));
        assert!(mouth_from(at, other).distance_squared(at) < 50 * 50);
    }

    #[test]
    fn bats_get_into_a_cave_until_its_closed() {
        let (mut sim, here, there) = by_cave();
        let gets_in = |sim: &mut Sim, cave| (0..20).any(|_| sim.gets_into(cave).is_some());
        assert!(gets_in(&mut sim, here) && !gets_in(&mut sim, there), "there's no cave in this world");
        close(&mut sim);
        assert!(!gets_in(&mut sim, here));
    }

    #[test]
    fn bats_leave_their_cave_and_others_come_and_none_are_lost() {
        let (mut sim, _, there) = by_cave();
        let bat = number(Kind::Bat).unwrap();
        let hall = Point::from(made::cave().hall.as_vec3() + Vec3::new(0.5, 1.0, 0.5));
        let count = |sim: &Sim| (sim.animals.all.len(), sim.populations.regions().unwrap().count_all(bat));
        let steps = |sim: &mut Sim| (0..500).for_each(|_| sim.bats_change_caves());
        sim.animals.all = (0..20).map(|_| Animal::at(Kind::Bat, hall)).collect();
        steps(&mut sim);
        let (left, gone) = count(&sim);
        assert!(gone > 0.0 && left as f64 + gone == 20.0, "{left} {gone}");

        // All that are here now come from the other one.
        sim.animals.all.clear();
        sim.populations.regions_mut().unwrap().at(there, false).unwrap().set_count(bat, 1000.0);
        (0..20).for_each(|_| sim.bats_change_caves());
        let (came, far) = count(&sim);
        assert!(came > 0 && far + came as f64 == 1000.0, "{came} {far}");
        assert!(sim.animals.all.iter().all(|a| !sim.world.sees_sky(a.middle().floor().as_ivec3())));

        close(&mut sim);
        steps(&mut sim);
        assert_eq!(count(&sim), (came, far), "it's closed");
    }
}
