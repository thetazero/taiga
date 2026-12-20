//! Where the game and `Regions` meet: animals become real as land loads, and numbers again as it unloads.

use crate::animals::{Animal, Kind, TURNS_UP};
use crate::chunk::{ChunkPos, SIZE};
use crate::chunk_manager::{ChunkEvent, ChunkListener, ChunkManager};
use crate::regions::Regions;
use crate::regions::real::Head;
use crate::ways::WaysNow;
use crate::young::Life;
use crate::{DAY, Land, Point, Sim};
use glam::Vec2;
use std::sync::Arc;
use std::thread::JoinHandle;

/// How many spots in a chunk are tried for one that turns up there.
const SPOTS: usize = 8;

/// Whether those of a kind that aren't on loaded land are numbers. The rest still live in `ecology`.
pub(crate) fn is_number(kind: Kind) -> bool {
    matches!(kind, Kind::Hare)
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
        Head { kind: self.kind, at: self.pos.xz(), herd: None, grown: self.life.grown_up() }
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
            let yaw = random.between(0.0, std::f32::consts::TAU);
            if players.distance(at) < TURNS_UP {
                continue;
            }
            let Some(pos) = self.world.place_to_stand(Point::from(at.with_y(0.0))) else { continue };
            let life = Life::grown(head.kind, at);
            let mut new = Animal::at(head.kind, pos);
            (new.yaw, new.heading, new.life) = (yaw, yaw, life);
            if new.body().touched(&self.world).is_empty() {
                return Some(new);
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

    /// In a real world, with real regions, which takes a while: `cargo test --release report_hares -- --ignored --nocapture`.
    #[test]
    #[ignore = "it's a report"]
    fn report_hares() {
        let mut sim = Sim::new(1, crate::LOAD_RADIUS);
        let start = std::time::Instant::now();
        sim.populations.set(Regions::new(&sim.world.land), &sim.world.chunks);
        println!("regions after {:.1} s", start.elapsed().as_secs_f32());
        go(&mut sim, 0.0);
        println!("at the start: {:?}", count(&sim, Kind::Hare));
        let start = std::time::Instant::now();
        const TICKS: u32 = 1800;
        for _ in 0..TICKS {
            sim.vitals = Default::default();
            sim.tick(&Input::default());
        }
        println!(
            "{:.2} ms a tick, now {:?}",
            start.elapsed().as_secs_f32() * 1000.0 / TICKS as f32,
            count(&sim, Kind::Hare)
        );
        go(&mut sim, 0.0);
        let before = count(&sim, Kind::Hare);
        let mut killed = 0;
        sim.animals.all.retain(|a| {
            let kill = a.kind == Kind::Hare && killed < 10;
            killed += usize::from(kill);
            !kill
        });
        println!("killed {killed} of {before:?}: {:?}", count(&sim, Kind::Hare));
        go(&mut sim, 2000.0);
        println!("2 km away: {:?}", count(&sim, Kind::Hare));
        go(&mut sim, 0.0);
        let after = count(&sim, Kind::Hare);
        println!("back: {after:?}");
        let all = |c: (f64, usize)| c.0 + c.1 as f64;
        // The young count for less.
        println!("missing: {:.2}", all(before) - all(after));
    }
}
