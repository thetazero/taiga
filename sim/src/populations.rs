//! Where the game and `Regions` meet: animals become real as land loads, and numbers again as it unloads.

use crate::animals::{Animal, Kind, TURNS_UP};
use crate::chunk::{ChunkPos, SIZE};
use crate::chunk_manager::{ChunkEvent, ChunkListener, ChunkManager};
use crate::ecology::newcomer;
use crate::regions::Regions;
use crate::regions::real::Head;
use crate::ways::WaysNow;
use crate::{DAY, Land, Sim};
use glam::Vec2;
use std::sync::Arc;
use std::thread::JoinHandle;

/// How many spots in a chunk are tried for one that turns up there.
const SPOTS: usize = 8;

/// Whether those of a kind that aren't on loaded land are numbers. The rest still live in `ecology`.
pub(crate) fn is_number(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Hare
            | Kind::Deer
            | Kind::Wolf
            | Kind::Bear
            | Kind::Rat
            | Kind::Chipmunk
            | Kind::Grouse
            | Kind::Jay
            | Kind::GreatTit
            | Kind::Owl
            | Kind::Eagle
            | Kind::Perch
            | Kind::Pike
    )
}

/// The animals of a whole world that's being played.
pub struct Populations {
    land: Arc<Land>,
    regions: Option<Regions>,
    /// Setting them up takes a while.
    job: Option<JoinHandle<Regions>>,
    /// The chunks that loaded, or unloaded, since that was last seen to.
    changed: Vec<(ChunkPos, bool)>,
    /// Until when they've lived.
    time: Option<f64>,
}

impl Populations {
    pub fn new(land: Arc<Land>) -> Self {
        Self { land, regions: None, job: None, changed: Vec::new(), time: None }
    }

    pub fn regions(&self) -> Option<&Regions> {
        self.regions.as_ref()
    }

    /// Have these from now on.
    pub fn set(&mut self, regions: Regions, chunks: &ChunkManager) {
        self.changed = chunks.loaded().map(|pos| (*pos, true)).collect();
        // Always in the same order.
        self.changed.sort_unstable_by_key(|c| (c.0.x, c.0.z));
        self.regions = Some(regions);
    }

    /// Get on with setting them up.
    fn prepare(&mut self, ways: &mut WaysNow, chunks: &ChunkManager) {
        if self.regions.is_some() {
            return;
        }
        if let Some(job) = self.job.take_if(|job| job.is_finished()) {
            self.set(job.join().expect("setting up regions doesn't panic"), chunks);
        } else if self.job.is_none()
            && let Some(ways) = ways.get(chunks, false)
        {
            let (land, ways) = (self.land.clone(), ways.clone());
            // It starts threads of its own.
            self.job = Some(crate::background::lead("regions", move || Regions::on(&land, ways)));
        }
    }

    /// Let time pass on land that isn't loaded.
    fn pass(&mut self, time: f64) -> Vec<Head> {
        let Some(regions) = &mut self.regions else { return Vec::new() };
        let last = self.time.get_or_insert(time);
        // As after loading an older save.
        if time < *last || time > *last + DAY {
            *last = time;
        }
        let step = DAY / crate::regions::STEPS as f64;
        if time < *last + step {
            return Vec::new();
        }
        *last += step;
        regions.pass_step(time);
        regions.arrivals(is_number)
    }
}

impl ChunkListener for Populations {
    fn hear(&mut self, events: &[ChunkEvent]) {
        if self.regions.is_none() {
            return;
        }
        self.changed.extend(events.iter().filter_map(|event| match event {
            ChunkEvent::Loaded(pos) => Some((*pos, true)),
            ChunkEvent::Evicted { pos, .. } => Some((*pos, false)),
            ChunkEvent::Generated(_) | ChunkEvent::Noted { .. } => None,
        }));
    }
}

impl Animal {
    fn head(&self) -> Head {
        Head { kind: self.kind, at: self.pos.xz(), herd: self.herd, grown: self.life.grown_up() }
    }

    fn chunk(&self) -> ChunkPos {
        ChunkPos::of_block(self.pos.x.floor() as i32, self.pos.z.floor() as i32)
    }
}

impl Sim {
    /// Let animals become real where land loaded, and numbers where it isn't loaded anymore.
    pub(crate) fn tick_numbers(&mut self) {
        // Tests have their own, as it would take too long.
        if !self.world.waits {
            self.populations.prepare(&mut self.ways, &self.world.chunks);
        }
        let mut new = self.populations.pass(self.time);
        let changed = std::mem::take(&mut self.populations.changed);
        let Some(regions) = &mut self.populations.regions else { return };
        for (pos, loaded) in changed {
            if loaded && self.world.chunks.is_loaded(&pos) {
                new.extend(regions.load(pos, is_number));
            } else if !loaded {
                regions.unload(pos, []);
            }
        }
        let chunks = &self.world.chunks;
        let gone = |a: &mut Animal| is_number(a.kind) && !a.life.tame && !a.is_dead() && !chunks.is_loaded(&a.chunk());
        self.animals.all.extract_if(.., gone).for_each(|a| regions.leave(a.head()));
        for head in new {
            match self.turn_up(&head) {
                Some(animal) => self.animals.all.push(animal),
                None => _ = self.populations.regions.as_mut().map(|r| r.leave(head)),
            }
        }
    }

    /// One that just became real, somewhere in its chunk, if there's room and no player would see it appear.
    fn turn_up(&mut self, head: &Head) -> Option<Animal> {
        let corner = ChunkPos::of_block(head.at.x.floor() as i32, head.at.z.floor() as i32);
        let corner = Vec2::new((corner.x * SIZE) as f32, (corner.z * SIZE) as f32);
        let players = self.whereabouts();
        for i in 0..SPOTS {
            let random = &mut self.animals.random;
            let other = corner + Vec2::new(random.next(), random.next()) * SIZE as f32;
            let at = if i == 0 { head.at } else { other.into() };
            if players.distance(at) < TURNS_UP {
                continue;
            }
            let new = newcomer(head.kind, at, self.time, random);
            if let Some(mut animal) = self.give_place(&new, at, None) {
                animal.herd = head.herd;
                return Some(animal);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Input;
    use crate::regions::real::number;

    /// How many of a kind there are in the whole world, as numbers and real.
    fn count(sim: &Sim, kind: Kind) -> (f64, usize) {
        let numbers = sim.populations.regions().unwrap().count_all(number(kind).unwrap());
        (numbers, sim.animals.living().filter(|a| a.kind == kind).count())
    }

    /// Let the land around a place load, and what's far from it unload.
    fn go(sim: &mut Sim, x: f32) {
        sim.player.pos.x = x.into();
        for _ in 0..3 {
            sim.stream();
            while !sim.world.is_settled() {
                sim.stream();
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }
        sim.tick_numbers();
    }

    /// In a real world, with real regions, which takes a while:
    /// `cargo test --release report_accounts -- --ignored --nocapture`.
    #[test]
    #[ignore = "it's a report"]
    fn report_accounts() {
        let mut sim = Sim::new(1, crate::LOAD_RADIUS);
        sim.populations.set(Regions::new(&sim.world.land), &sim.world.chunks);
        go(&mut sim, 0.0);
        let kinds: Vec<_> = Kind::ALL.into_iter().filter(|k| is_number(*k)).collect();
        let all = |sim: &Sim| kinds.iter().map(|k| count(sim, *k)).collect::<Vec<_>>();
        let start = std::time::Instant::now();
        const TICKS: u32 = 1200;
        for _ in 0..TICKS {
            sim.vitals = Default::default();
            sim.tick(&Input::default());
        }
        println!("{:.2} ms a tick", start.elapsed().as_secs_f32() * 1000.0 / TICKS as f32);
        go(&mut sim, 0.0);
        let before = all(&sim);
        let mut killed = vec![0.0; kinds.len()];
        sim.animals.all.retain(|a| {
            let Some(k) = kinds.iter().position(|k| *k == a.kind).filter(|k| killed[*k] < 10.0) else { return true };
            killed[k] += f64::from(a.life.grown_up());
            false
        });
        let real = |sim: &Sim| all(sim).into_iter().map(|c| c.1).collect::<Vec<_>>();
        let here = real(&sim);
        go(&mut sim, 2000.0);
        let there = real(&sim);
        go(&mut sim, 0.0);
        let after = all(&sim);
        println!("{:12} {:>9} {:>6} {:>6} {:>6} {:>8}", "", "numbers", "real", "2 km", "killed", "missing");
        for (k, kind) in kinds.iter().enumerate() {
            let sum = |c: (f64, usize)| c.0 + c.1 as f64;
            let missing = sum(before[k]) - sum(after[k]);
            let (numbers, real) = (before[k].0, here[k] + killed[k] as usize);
            println!("{:12} {numbers:>9.0} {real:>6} {:>6} {:>6} {missing:>8.2}", kind.name(), there[k], killed[k]);
        }
    }
}
