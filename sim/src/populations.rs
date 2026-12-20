//! Where the game and `Regions` meet: animals become real as land loads, and numbers again as it unloads.

use crate::animals::{Animal, Animals, Kind, TURNS_UP};
use crate::chunk::{ChunkPos, SIZE};
use crate::chunk_manager::{ChunkEvent, ChunkListener, ChunkManager};
use crate::ecology::newcomer;
use crate::forage::{PLANTS, Plant};
use crate::hash::{HashMap, HashSet};
use crate::players::Crowd;
use crate::regions::Regions;
use crate::regions::kinds::Food;
use crate::regions::real::{Head, eats_most, grows_as, kcal, number};
use crate::ways::Seen;
use crate::{DAY, Flat, Land, Point, Sim, geese};
use glam::{Vec2, Vec3Swizzles};
use std::sync::Arc;
use std::thread::JoinHandle;

/// How many spots in a chunk are tried for one that turns up there.
const SPOTS: usize = 8;

/// How far off chunks may load before what was eaten there is next looked at, in chunks.
const SOON: i32 = 16;
/// Ticks between looking for room for those that had none.
const TRIES: u32 = 60;
/// How far from the mouth of a cave those in it are, in blocks.
const CAVE: i32 = 44;

/// Whether those of a kind that aren't on loaded land are numbers: all but ice dragons, which come with their lairs, and
/// frost walkers, which come with the cold.
pub(crate) fn is_number(kind: Kind) -> bool {
    number(kind).is_some()
}

/// Whether those that live in a chunk are away for winter. They don't all come back at once.
fn is_away(kind: Kind, pos: ChunkPos, time: f64) -> bool {
    let middle = Flat::from(Vec2::new(pos.x as f32 + 0.5, pos.z as f32 + 0.5) * SIZE as f32);
    kind.species().migrates && !geese::winters_here(middle) && geese::share(time) <= middle.luck(0x5317)
}

/// The animals of a whole world that's being played.
pub struct Populations {
    land: Arc<Land>,
    regions: Option<Regions>,
    /// Setting them up takes a while.
    job: Option<JoinHandle<Regions>>,
    /// The chunks that loaded, or unloaded, since that was last seen to.
    changed: Vec<(ChunkPos, bool)>,
    /// The loaded chunks that some are still away from: see `is_away`.
    left: HashSet<ChunkPos>,
    /// Those that are real, but have no room where they'd be yet.
    waiting: Vec<Head>,
    /// Until when they've lived.
    time: Option<f64>,
}

impl Populations {
    pub fn new(land: Arc<Land>) -> Self {
        Self {
            land,
            regions: None,
            job: None,
            changed: Vec::new(),
            left: HashSet::default(),
            waiting: Vec::new(),
            time: None,
        }
    }

    pub fn regions(&self) -> Option<&Regions> {
        self.regions.as_ref()
    }

    pub(crate) fn regions_mut(&mut self) -> Option<&mut Regions> {
        self.regions.as_mut()
    }

    /// Have these from now on.
    pub fn set(&mut self, regions: Regions, chunks: &ChunkManager) {
        self.changed = chunks.loaded().map(|pos| (*pos, true)).collect();
        // Always in the same order.
        self.changed.sort_unstable_by_key(|c| (c.0.x, c.0.z));
        self.regions = Some(regions);
    }

    /// One is only a number from now on.
    pub(crate) fn leave(&mut self, animal: &Animal) {
        if let Some(regions) = &mut self.regions {
            regions.leave(animal.head());
        }
    }

    /// How much is left where one is of what its kind eats that isn't really there, 0 to 1.
    pub(crate) fn left(&self, at: Flat, kind: Kind) -> f32 {
        let left = |regions: &Regions| regions.left(chunk_of(at), eats_most(kind)?);
        self.regions.as_ref().and_then(left).unwrap_or(1.0)
    }

    /// A real animal ate something, that feeds this much.
    pub(crate) fn eaten(&mut self, kind: Kind, at: Point, food: Option<Food>, feeds: f32) {
        if let (Some(regions), Some(food)) = (&mut self.regions, food) {
            regions.eaten(chunk_of(at.xz()), food, kcal(kind, feeds));
        }
    }

    /// How much of each kind of plant, and of the trees, was eaten in the chunks around players, 0 to 1.
    pub(crate) fn shares(&self, players: &Crowd, radius: i32) -> HashMap<ChunkPos, ([f32; PLANTS], f32)> {
        let Some(regions) = &self.regions else { return HashMap::default() };
        // Those that may load soon, too.
        let near = players.0.iter().flat_map(|p| chunk_of(*p).within(radius + SOON));
        let eaten = |pos, plant| 1.0 - regions.left(pos, grows_as(plant)).unwrap_or(1.0);
        near.map(|pos| (pos, (Plant::ALL.map(|p| eaten(pos, Some(p))), eaten(pos, None)))).collect()
    }

    /// Get on with setting them up.
    fn prepare(&mut self, chunks: &ChunkManager) {
        if self.regions.is_some() {
            return;
        }
        if let Some(job) = self.job.take_if(|job| job.is_finished()) {
            self.set(job.join().expect("setting up regions doesn't panic"), chunks);
        } else if self.job.is_none() {
            let (land, seen) = (self.land.clone(), Seen::of(chunks));
            // It starts threads of its own.
            let set_up = move || Regions::on(&land, |ways| seen.change(ways, &land));
            self.job = Some(crate::background::lead("regions", set_up));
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

fn chunk_of(at: Flat) -> ChunkPos {
    ChunkPos::of_block(at.x.floor() as i32, at.z.floor() as i32)
}

impl Animal {
    fn head(&self) -> Head {
        Head { kind: self.kind, at: self.pos.xz(), herd: self.herd, grown: self.life.grown_up() }
    }

    fn chunk(&self) -> ChunkPos {
        chunk_of(self.pos.xz())
    }
}

impl Sim {
    /// Let animals become real where land loaded, and numbers where it isn't loaded anymore.
    pub(crate) fn tick_numbers(&mut self) {
        // Tests have their own, as it would take too long.
        if !self.world.waits {
            self.populations.prepare(&self.world.chunks);
        }
        let new = self.populations.pass(self.time);
        self.populations.waiting.extend(new);
        let Populations { regions, changed, left, waiting, .. } = &mut self.populations;
        let changed = std::mem::take(changed);
        let Some(regions) = regions else { return };
        let (chunks, time) = (&self.world.chunks, self.time);
        let tries = !changed.is_empty() || self.ticks.is_multiple_of(TRIES);
        for (pos, loaded) in changed {
            if loaded && chunks.is_loaded(&pos) {
                waiting.extend(regions.load(pos, |k| !is_away(k, pos, time)));
                left.insert(pos);
            } else if !loaded {
                left.remove(&pos);
                regions.unload(pos, []);
            }
        }
        let gone = |a: &mut Animal| is_number(a.kind) && !a.life.tame && !a.is_dead() && !chunks.is_loaded(&a.chunk());
        for animal in self.animals.all.extract_if(.., gone) {
            regions.leave(animal.head());
            // Nobody sees its log get to its pile.
            let lodges = &mut self.animals.ecology.lodges;
            if let Some(home) = lodges.home(animal.pos.xz()).filter(|_| animal.carries.is_some()) {
                lodges.store_log(home);
            }
        }
        if !tries {
            return;
        }
        waiting.extract_if(.., |h| !chunks.is_loaded(&chunk_of(h.at))).for_each(|h| regions.leave(h));
        let mut flocks: Vec<Vec<Head>> = Vec::new();
        if geese::all_left(time) {
            // Those that were there have left it now.
            left.extend(chunks.loaded());
        } else if geese::return_at(time) {
            let mut back: Vec<_> = left.extract_if(|pos| !is_away(Kind::Goose, *pos, time)).collect();
            // Always in the same order.
            back.sort_unstable_by_key(|pos| (pos.x, pos.z));
            for pos in back {
                let (geese, others) =
                    regions.join(pos, |k| k.species().migrates).into_iter().partition(|h| h.kind == Kind::Goose);
                flocks.push(geese);
                waiting.extend::<Vec<_>>(others);
            }
        }
        let waiting = std::mem::take(waiting);
        flocks.into_iter().for_each(|geese| self.welcome_geese(geese));
        for head in waiting {
            match self.turn_up(&head) {
                Some(animal) => self.animals.all.push(animal),
                None => self.populations.waiting.push(head),
            }
        }
    }

    /// One that just became real, somewhere in its chunk, if there's room and no player would see it appear.
    fn turn_up(&mut self, head: &Head) -> Option<Animal> {
        let corner = ChunkPos::of_block(head.at.x.floor() as i32, head.at.z.floor() as i32);
        let corner = Vec2::new((corner.x * SIZE) as f32, (corner.z * SIZE) as f32);
        let players = self.whereabouts();
        if head.kind.lives_in_caves() {
            return self.turn_up_in_cave(head, corner);
        }
        for i in 0..SPOTS {
            let random = &mut self.animals.random;
            let other = corner + Vec2::new(random.next(), random.next()) * SIZE as f32;
            let at = if i == 0 { head.at } else { other.into() };
            if players.distance(at) < TURNS_UP {
                continue;
            }
            let new = newcomer(head.kind, at, self.time, random);
            if let Some(mut animal) = self.give_place(&new, at) {
                animal.herd = head.herd;
                let Animals { all, ecology, .. } = &mut self.animals;
                ecology.give_nest(&mut animal, all, self.time);
                return Some(animal);
            }
        }
        None
    }

    fn turn_up_in_cave(&mut self, head: &Head, corner: Vec2) -> Option<Animal> {
        let (x, z) = (corner.x as i32 - CAVE, corner.y as i32 - CAVE);
        let floors = self.world.land.terrain.cave_floors(x, z, SIZE + 2 * CAVE);
        let floors: Vec<_> = floors.iter().map(|f| Flat::from(f.at.as_vec3().xz() + 0.5)).collect();
        for _ in 0..SPOTS {
            let random = &mut self.animals.random;
            let at = *floors.get((random.next() * floors.len() as f32) as usize)?;
            let new = newcomer(head.kind, at, self.time, random);
            let animal = match head.kind {
                Kind::CaveSpider => self.spider_comes(&new),
                _ => self.cave_comes(&new),
            };
            if let Some(mut animal) = animal.filter(|a| self.world.chunks.is_loaded(&a.chunk())) {
                (animal.food, animal.health, animal.life) = (new.food, new.health, new.life);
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

    /// How many of a kind there are in the whole world, as numbers and real.
    fn count(sim: &Sim, kind: Kind) -> (f64, usize) {
        let numbers = sim.populations.regions().unwrap().count_all(number(kind).unwrap());
        let waiting = sim.populations.waiting.iter().filter(|h| h.kind == kind).count();
        (numbers + waiting as f64, sim.animals.living().filter(|a| a.kind == kind).count())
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
