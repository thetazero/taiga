//! Pale hearts: what miners found in the end. As long as one is cold, it draws bones together, so that miners never run out around
//! it. By a fire it goes dark and does nothing, until it's cold again. Nothing breaks one.
//!
//! Ember hearts are what smiths found under volcanoes, and the other way around: they make smiths out of ashes until water, ice or
//! snow is beside them. Ice melts there, so that doesn't last unless there's a lot of it.

use crate::animals::Animal;
use crate::chunk::{Chunk, ChunkPos};
use crate::jobs::Job;
use crate::noise::hash01;
use crate::torus::off;
use crate::{Block, Material, Point, Sim, Sound, World};
use glam::IVec3;
use taiga_matter::SIDES;

/// Over this, in degrees, it goes dark, and under this it wakes again. A campfire right next to it does it in a few minutes, and two
/// sooner.
const DARKENS: f32 = 20.0;
const WAKES: f32 = 10.0;
/// Every how many seconds it makes a miner, more or less, up to so many this near, in blocks.
const EVERY: f32 = 60.0;
const MOST: usize = 5;
const NEAR: f32 = 12.0;
/// How far from it their bones lie.
const DRAWS: i32 = 2;

/// Whether one that's this hot is awake, if it was before or not.
fn is_awake(was: bool, temperature: f32) -> bool {
    temperature < if was { DARKENS } else { WAKES }
}

/// Whether it makes a miner now, by luck, next to so many. It's asked every so many seconds.
fn makes(near: usize, luck: f32, seconds: f32) -> bool {
    near < MOST && luck < seconds / EVERY
}

impl World {
    pub(crate) fn change_heart(&mut self, p: IVec3, before: Block, after: Block) {
        if after.is_heart() {
            self.hearts.insert(p);
        } else if before.is_heart() {
            self.hearts.remove(&p);
        }
    }

    pub(crate) fn find_hearts(&mut self, pos: ChunkPos, chunk: &Chunk) {
        let hearts = chunk.filled().filter(|(_, block)| block.is_heart());
        self.hearts.extend(hearts.map(|(i, _)| Chunk::cell(pos, i)));
    }

    /// Whether all that's beside a cell is loaded.
    fn knows_beside(&self, p: IVec3) -> bool {
        SIDES.iter().all(|&side| self.at(p + side).is_some())
    }

    /// Where bones can lie next to one, whether it's on the floor or on a block.
    fn places_for_bones(&self, heart: IVec3) -> Vec<IVec3> {
        let around = (-DRAWS..=DRAWS).flat_map(|x| (-DRAWS..=DRAWS).map(move |z| (x, z)));
        let around = around.flat_map(|(x, z)| [0, -1].map(|y| heart + IVec3::new(x, y, z)));
        around.filter(|&p| self.fits_bones(p)).collect()
    }
}

impl Sim {
    /// Have hearts go dark or wake, and make miners.
    pub(crate) fn tick_hearts(&mut self) {
        let mut hearts: Vec<_> = self.world.hearts.iter().copied().collect();
        hearts.sort_unstable_by_key(|p| p.to_array());
        for p in hearts {
            let block = self.world.at(p).unwrap_or_default();
            let is_ember = block.is_ember_heart();
            // What's beside it may be what keeps it dark.
            if is_ember && !self.world.knows_beside(p) {
                continue;
            }
            let [awake, asleep] =
                if is_ember { [Block::EmberHeart, Block::QuenchedHeart] } else { [Block::PaleHeart, Block::DarkHeart] };
            let was = block == awake;
            let is = if is_ember { !self.world.is_by_wet(p) } else { is_awake(was, self.temperature(p)) };
            if is != was {
                self.world.set(p, if is { awake } else { asleep });
                self.make_noise(Sound::Creak(Material::Stone), p.as_vec3() + 0.5);
            }
            let random = |i: i32| hash01(self.world.seed() ^ 0x4EA7 ^ i as u32, p.x ^ self.ticks as i32, p.z);
            if is && makes(self.miners_near(p), random(0), Job::Hearts.seconds()) {
                let bones = if is_ember { Block::AshHeap } else { Block::bones_of(random(1)) };
                let places = self.world.places_for_bones(p);
                if let Some(&at) = places.get((random(2) * places.len() as f32) as usize) {
                    self.world.set(at, bones);
                    self.make_noise(Sound::Creak(Material::Stone), at.as_vec3() + 0.5);
                }
            }
        }
    }

    /// How many are up or lie around one.
    fn miners_near(&self, heart: IVec3) -> usize {
        let is_miner = |a: &&Animal| a.kind.rises() && a.pos.distance(Point::from(heart.as_vec3() + 0.5)) < NEAR;
        let lying = self.world.bones.iter().filter(|&&p| off(p, heart).as_vec3().length() < NEAR);
        self.entities.living().filter(is_miner).count() + lying.count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::body::cells_between;
    use crate::{Input, TICK, made};
    use glam::Vec3;

    #[test]
    fn it_goes_dark_when_it_is_hot_and_wakes_once_it_is_cold() {
        let after = |temperatures: &[f32]| temperatures.iter().fold(true, |was, &t| is_awake(was, t));
        assert!(after(&[-30.0]) && after(&[15.0]) && !after(&[25.0]));
        assert!(!after(&[25.0, 15.0]) && after(&[25.0, 15.0, 5.0]));
    }

    #[test]
    fn it_makes_one_a_minute_until_there_are_enough() {
        let made = |near| (0..600).filter(|i| makes(near, *i as f32 / 600.0, 1.0)).count();
        assert_eq!([0, MOST - 1, MOST].map(made), [10, 10, 0]);
    }

    /// In a cold room of stone, with this many burning campfires next to it. Returns whether it went dark within so many seconds, and
    /// how many miners there were then.
    fn by_fires(fires: usize, seconds: f32) -> (bool, usize) {
        let mut sim = made::sim(1, 1);
        sim.animals.spawning = false;
        (sim.collapses, sim.flows) = (false, false);
        let heart = sim.entities.me.player.pos.floor().as_ivec3().with_y(40);
        for p in cells_between(heart - 6, heart + 6) {
            let off = p - heart;
            let is_open = off.x.abs() <= 4 && off.z.abs() <= 4 && (0..4).contains(&off.y);
            sim.world.set(p, if is_open { Block::Air } else { Block::Stone });
        }
        sim.world.set(heart, Block::PaleHeart);
        for fire in [IVec3::X, IVec3::NEG_X].map(|side| heart + side).into_iter().take(fires) {
            sim.world.set(fire, Block::LitCampfire);
            sim.fires.insert(fire, 900.0);
        }
        sim.entities.me.player.pos = Point::from(heart.as_vec3() + Vec3::Y * 60.0);
        let went_dark = (0..(seconds / TICK) as u32).any(|_| {
            (sim.entities.me.vitals.food, sim.entities.me.vitals.warmth) = (100.0, 100.0);
            sim.entities.me.player.velocity = Vec3::ZERO;
            sim.tick(&Input::default());
            sim.world.at(heart) == Some(Block::DarkHeart)
        });
        (went_dark, sim.miners_near(heart))
    }

    #[test]
    fn there_is_room_for_smiths_around_the_heart_of_a_forge() {
        let middle = crate::volcanoes::all(1)[0].middle;
        let mut world = World::new(1, 1);
        world.prepare(middle.x, middle.y);
        let heart = world.hearts.iter().copied().next().expect("there's one");
        assert!(world.places_for_bones(heart).len() > MOST);
    }

    #[test]
    fn what_is_beside_a_heart_is_not_known_at_the_edge_of_loaded_land() {
        let mut world = World::new(1, 1);
        world.prepare(8, 8);
        let mut row = (0..).map(|x| IVec3::new(x, 60, 8));
        let edge = row.find(|&p| world.at(p + IVec3::X).is_none()).unwrap();
        assert!(world.at(edge).is_some() && !world.knows_beside(edge));
        assert!(world.knows_beside(edge - IVec3::X));
    }

    #[test]
    fn an_ember_heart_makes_smiths_until_ice_is_beside_it() {
        let mut sim = made::sim(1, 1);
        sim.animals.spawning = false;
        let heart = sim.entities.me.player.pos.floor().as_ivec3() + IVec3::new(4, 1, 0);
        for off in cells_between(IVec3::new(-3, -2, -3), IVec3::new(3, 2, 3)) {
            sim.world.set(heart + off, if off.y < 0 { Block::Basalt } else { Block::Air });
        }
        sim.world.set(heart, Block::EmberHeart);
        let mut wait = |sim: &mut Sim| {
            for _ in 0..600 {
                sim.ticks += Job::Hearts.ticks();
                sim.tick_hearts();
            }
            sim.world.bones.iter().filter(|&&p| sim.world.at(p) == Some(Block::AshHeap)).count()
        };
        assert_eq!(wait(&mut sim), MOST);
        for p in sim.world.bones.iter().copied().collect::<Vec<_>>() {
            sim.world.set(p, Block::Air);
        }
        sim.world.set(heart + IVec3::Y, Block::Ice);
        assert_eq!((wait(&mut sim), sim.world.at(heart)), (0, Some(Block::QuenchedHeart)));
        sim.world.set(heart + IVec3::Y, Block::Air);
        assert!(wait(&mut sim) > 0);
        // Water around a block will do, too.
        sim.world.set(heart + IVec3::Y, Block::Slab);
        sim.world.set_soaked(heart + IVec3::Y, Block::Slab, Some(14));
        wait(&mut sim);
        assert_eq!(sim.world.at(heart), Some(Block::QuenchedHeart));
    }

    #[test]
    fn miners_gather_around_a_cold_one_and_two_fires_stop_it() {
        let (went_dark, miners) = by_fires(0, 240.0);
        assert!(!went_dark && (1..=MOST).contains(&miners), "{miners}");
        assert!(by_fires(2, 150.0).0);
    }
}
