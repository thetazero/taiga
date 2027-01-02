//! Pale hearts: what miners found in the end. As long as one is cold, it draws bones together, so that miners never run out around
//! it. By a fire it goes dark and does nothing, until it's cold again. Nothing breaks one.

use crate::animals::{Animal, Kind};
use crate::chunk::{Chunk, ChunkPos};
use crate::jobs::Job;
use crate::noise::hash01;
use crate::torus::off;
use crate::{Block, Material, Point, Sim, Sound, World};
use glam::IVec3;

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

    /// Where the hearts of volcanoes are, or those of mines.
    pub(crate) fn hearts_of(&self, volcanoes: bool) -> Vec<IVec3> {
        let is_one = |p: &IVec3| (self.at(*p) == Some(Block::LavaHeart)) == volcanoes;
        self.hearts.iter().copied().filter(is_one).collect()
    }

    /// And what lava still has to run down.
    pub(crate) fn find_hearts(&mut self, pos: ChunkPos, chunk: &Chunk) {
        let mut lava = Vec::new();
        for (i, block) in chunk.filled() {
            if block.is_heart() {
                self.hearts.extend([Chunk::cell(pos, i)]);
            } else if block.is_lava() {
                lava.push(Chunk::cell(pos, i));
            }
        }
        self.find_loose_lava(lava);
    }
}

impl Sim {
    /// Have hearts go dark or wake, and make miners.
    pub(crate) fn tick_hearts(&mut self) {
        let mut hearts: Vec<_> = self.world.hearts_of(false);
        hearts.sort_unstable_by_key(|p| p.to_array());
        for p in hearts {
            let was = self.world.at(p) == Some(Block::PaleHeart);
            let is = is_awake(was, self.temperature(p));
            if is != was {
                self.world.set(p, if is { Block::PaleHeart } else { Block::DarkHeart });
                self.make_noise(Sound::Creak(Material::Stone), p.as_vec3() + 0.5);
            }
            let random = |i: i32| hash01(self.world.seed() ^ 0x4EA7 ^ i as u32, p.x ^ self.ticks as i32, p.z);
            if is && makes(self.miners_near(p), random(0), Job::Hearts.seconds()) {
                let bones = Block::bones_of(random(1));
                if let Some(at) = self.place_for_bones(p, random(2)) {
                    self.world.set(at, bones);
                    self.make_noise(Sound::Creak(Material::Stone), at.as_vec3() + 0.5);
                }
            }
        }
    }

    /// How many are up or lie around one.
    fn miners_near(&self, heart: IVec3) -> usize {
        let is_miner =
            |a: &&Animal| a.kind == Kind::Skeleton && a.pos.distance(Point::from(heart.as_vec3() + 0.5)) < NEAR;
        let lying = self.world.bones.iter().filter(|&&p| off(p, heart).as_vec3().length() < NEAR);
        self.entities.living().filter(is_miner).count() + lying.count()
    }

    /// Somewhere next to one where bones can lie, by luck.
    fn place_for_bones(&self, heart: IVec3, luck: f32) -> Option<IVec3> {
        let around = (-DRAWS..=DRAWS).flat_map(|x| (-DRAWS..=DRAWS).map(move |z| heart + IVec3::new(x, 0, z)));
        let free: Vec<_> = around.filter(|&p| self.world.fits_bones(p)).collect();
        free.get((luck * free.len() as f32) as usize).copied()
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
    fn miners_gather_around_a_cold_one_and_two_fires_stop_it() {
        let (went_dark, miners) = by_fires(0, 240.0);
        assert!(!went_dark && (1..=MOST).contains(&miners), "{miners}");
        assert!(by_fires(2, 150.0).0);
    }
}
