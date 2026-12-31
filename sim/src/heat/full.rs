//! Checks how much it changes that land is only simulated where there's noticeable extra heat: the same is worked out a second
//! time, for all land around rooms and fires, from the same world, weather and whatever gives off heat. What becomes of that
//! changes nothing in the world. `sim/examples/measure/heat.rs` does this in a saved world.

use super::Heat;
use super::blocks::is_noticeable;
use crate::chunk::SIZE;
use crate::{ChunkPos, Sim, Weather, World};
use glam::IVec3;
use taiga_chunks::chunk_manager::heated::{Heated, cells};
use taiga_matter::passing::material;

/// How far off heat is from what it would be with nothing left out, in degrees.
#[derive(Clone, Copy, Default, Debug)]
pub struct Off {
    /// How many rooms there are, how many of those only one of the two simulates, and how far off the air in all of them is: on
    /// average, and at most.
    pub rooms: usize,
    pub rooms_in_one: usize,
    pub air: f32,
    pub most_air: f32,
    /// Somewhere in the room where that is.
    pub worst: Option<IVec3>,
    /// How far off the extra heat of blocks is: of the one that's the farthest off, and how many are noticeably off.
    pub most_block: f32,
    pub blocks_off: usize,
    /// How many cubes are simulated, and how many with nothing left out.
    pub cubes: usize,
    pub all_cubes: usize,
}

impl Heat {
    /// The same, as warm as it is now, with nothing left out from now on.
    fn to_full(&self, now: &Heated) -> Self {
        let mut full = Self { heated: now.clone(), ..self.clone() };
        full.blocks.is_full = true;
        full
    }

    fn off_from(&self, now: &Heated, full: &Self, world: &World, weather: &Weather) -> Off {
        let is_loaded = |s: &&IVec3| world.chunk(ChunkPos::new(s.x, s.z)).is_some();
        let count = |heat: &Self| heat.blocks.sections.keys().filter(is_loaded).count();
        let mut off = Off { cubes: count(self), all_cubes: count(full), ..Off::default() };
        let only_full = full.heated.rooms.iter().filter(|r| r.cells.iter().all(|&p| now.room_temperature(p).is_none()));
        for room in now.rooms.iter().chain(only_full) {
            let Some(&p) = room.cells.iter().next() else { continue };
            let is_in_both = [now, &full.heated].iter().all(|heat| heat.room_temperature(p).is_some());
            // What the air there comes from when only one of them has it.
            let unheated =
                room.cells.iter().map(|&p| world.unheated(weather, p)).sum::<f32>() / room.cells.len() as f32;
            let [ours, theirs] = [now, &full.heated].map(|heat| heat.room_temperature(p).unwrap_or(unheated));
            let air = (ours - theirs).abs();
            off.rooms += 1;
            off.rooms_in_one += usize::from(!is_in_both);
            off.air += air;
            if air > off.most_air {
                (off.most_air, off.worst) = (air, Some(p));
            }
        }
        off.air /= off.rooms.max(1) as f32;
        let only_ours = self.blocks.sections.keys().filter(|s| !full.blocks.sections.contains_key(s));
        for &s in full.blocks.sections.keys().chain(only_ours).filter(is_loaded) {
            for p in cells(0, SIZE).map(|c| s * SIZE + c) {
                if world.at(p).and_then(material).is_none() {
                    continue;
                }
                // Not how warm they are: what isn't simulated doesn't get warm in the sun, wherever that is.
                let by = (self.blocks.extra_at(p) - full.blocks.extra_at(p)).abs();
                off.most_block = off.most_block.max(by);
                off.blocks_off += usize::from(is_noticeable(by));
            }
        }
        off
    }
}

impl Sim {
    /// From now on, also work out heat with nothing left out, and go on also when the player is dead.
    pub fn check_heat(&mut self) {
        self.goes_on = true;
        self.full_heat = Some(Box::new(self.heat.to_full(&self.world.chunks.heated)));
    }

    /// How far off heat is from that, if it's being worked out.
    pub fn heat_off(&self) -> Option<Off> {
        self.full_heat
            .as_ref()
            .map(|full| self.heat.off_from(&self.world.chunks.heated, full, &self.world, &self.weather()))
    }
}

#[cfg(test)]
mod tests {
    use crate::Block;
    use crate::jobs::Job;
    use crate::made;
    use glam::IVec3;

    #[test]
    fn a_house_is_as_warm_as_with_nothing_left_out() {
        let mut sim = made::sim(1, 2);
        let fire = sim.world.prepare(8, 8).floor().as_ivec3() + IVec3::Y * 2;
        for c in super::cells(-3, 4) {
            let block = if c.abs().max_element() == 3 { Block::Planks } else { Block::Air };
            sim.world.set(fire + c, block);
        }
        sim.world.set(fire, Block::LitCampfire);
        sim.fires.insert(fire, 10_000.0);
        sim.check_heat();
        for _ in 0..300 * 60 / Job::Heat.ticks() {
            sim.pass_heat(Job::Heat.seconds());
        }
        let off = sim.heat_off().expect("it's worked out");
        assert!(off.rooms > 0 && off.rooms_in_one == 0 && off.cubes < off.all_cubes, "{off:?}");
        assert!(off.most_air < 0.5 && off.most_block < 1.0, "{off:?}");
    }
}
