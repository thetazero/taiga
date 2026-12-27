//! Wind, which comes in gusts that cross the land, and what it moves: doors swing and knock, and trees strain until they
//! creak. How hard it blows on average is up to the weather (`climate.rs`).

use crate::chunk::{SIZE, all_columns};
use crate::hash::HashMap;
use crate::heat::is_indoors;
use crate::noise::{noise, place_hash01, smoothstep};
use crate::places::Places;
use crate::shape::Hung;
use crate::torus::AROUND;
use crate::turning::rubbed;
use crate::{Block, Chunk, ChunkPos, Point, Sim, Sound, TICK, Weather, World};
use glam::{DVec2, IVec3, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::f64::consts::TAU;

/// Gusts are waves that add up. There are some that go each way, at all times, and those that go about the way the wind does
/// are what's felt: that way, nothing jumps as it turns.
const WAYS: usize = 15;
/// What they're like, in turn: how many there are around the world, how fast they go, in blocks per second, and how much of a
/// gust they are. Any that are next to each other, this many, have one of each.
pub const WAVES: [(f32, f64, f32); 5] =
    [(178.0, 13.0, 0.3), (450.0, 14.0, 0.2), (258.0, 12.0, 0.1), (297.0, 15.0, 0.25), (657.0, 17.0, 0.15)];
/// How much they are all together, if each has an equal part of what they are at most.
const WHOLE: f32 = 0.474;
/// How hard it blows between gusts, next to the average, and in the strongest.
pub const LULL: f32 = 0.45;
pub const GUST: f32 = 1.6;
/// What the waves have to add up to for a gust to start, and to be as strong as any.
pub const GUSTY: [f32; 2] = [-0.5, 0.7];

/// How far away doors and trees are moved, in chunks.
const REACH: i32 = 2;

/// How fast wind of 1 turns a door, in radians per second squared; how much of its speed a door loses to the air each
/// second; and how hard its hinges rub.
const PUSH: f32 = 9.0;
const DRAG: f32 = 1.2;
const RUB: f32 = 0.8;
/// How far an open door can swing until it meets its frame, and how far a closed one can in its latch, in radians.
const SWING: f32 = 1.1;
const PLAY: f32 = 0.02;
/// How much of its speed is left when it bounces back.
const BOUNCE: f32 = 0.35;
/// How fast it has to be going to be heard, in radians per second, and to be as loud as can be.
const HEARD: f32 = 0.35;
const LOUD: f32 = 3.0;

/// The fewest logs a tree has that bends, and how fast one of 10 sways, in radians per second.
const TALL: usize = 5;
const SWAY: f32 = 2.0;
/// How far the stiffest wood bends before it gives a little, with a creak, and how much less the least stiff does. Wind of 1
/// bends a tree of 10 logs by 1.
const STIFFEST: f32 = 110.0;
const LEAST_STIFF: f32 = 1.2;

/// The waves that gusts are made of: how far along each is per block along x and z, in radians, how far along it is at
/// x and z of 0, and how much of a gust it is. `way` is the one that the wind blows.
pub fn waves(time: f64, way: Vec2) -> [[f32; 4]; WAVES.len()] {
    let between = TAU as f32 / WAYS as f32;
    let nearest = (way.to_angle() / between).round() as i32;
    let mut waves = std::array::from_fn(|i| {
        let number = (nearest + i as i32 - WAVES.len() as i32 / 2).rem_euclid(WAYS as i32) as usize;
        let goes = Vec2::from_angle(number as f32 * between);
        let (count, speed, part) = WAVES[number % WAVES.len()];
        // As many as fit around the world.
        let wave = (goes * count).round().as_dvec2() * TAU / f64::from(AROUND);
        let passed = (time * speed * wave.length()).rem_euclid(TAU);
        // None of it is left once it's one of those on the other end.
        let edge = (between * WAVES.len() as f32 / 2.0).cos();
        let felt = part * (goes.dot(way) - edge).max(0.0);
        [wave.x as f32, wave.y as f32, -passed as f32, felt]
    });
    let all = waves.iter().map(|w: &[f32; 4]| w[3] * w[3]).sum::<f32>().sqrt();
    waves.iter_mut().for_each(|w| w[3] *= WHOLE / all);
    waves
}

/// How hard it blows at a place, next to the average. The shader does this too.
fn gust(waves: &[[f32; 4]], x: f32, z: f32) -> f32 {
    let sum: f32 = waves.iter().map(|w| w[3] * (w[0] * x + w[1] * z + w[2]).sin()).sum();
    LULL + (GUST - LULL) * smoothstep(GUSTY[0], GUSTY[1], sum)
}

impl Weather {
    /// How hard it blows at a place right now, next to the average there.
    pub fn gust(&self, p: impl Into<Vec3>) -> f32 {
        let p = p.into();
        gust(&waves(self.time, self.at(p).way), p.x, p.z)
    }

    /// The same, from 0 between gusts to 1 in the strongest.
    pub fn gust_part(&self, p: impl Into<Vec3>) -> f32 {
        let p = p.into();
        (self.gust(p) - LULL) / (GUST - LULL)
    }

    /// How hard the wind blows at a place right now, in gusts.
    pub fn blowing(&self, p: impl Into<Vec3>) -> f32 {
        self.blows(p).length()
    }

    /// The same, and which way.
    pub(crate) fn blows(&self, p: impl Into<Vec3>) -> Vec3 {
        let p = p.into();
        let here = self.at(p);
        let blowing = here.way * here.wind * gust(&waves(self.time, here.way), p.x, p.z);
        Vec3::new(blowing.x, 0.0, blowing.y)
    }
}

/// Where a door is, and how it moves.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Door {
    open: bool,
    /// Whether it's between the outdoors and something else.
    exposed: bool,
    /// How far it has swung from where it'd be, in radians.
    angle: f32,
    previous_angle: f32,
    /// Radians per second.
    speed: f32,
}

/// A tree.
#[derive(Default)]
struct Trunk {
    logs: usize,
    bend: f32,
    speed: f32,
    /// How far it was bent when it last creaked.
    gave: f32,
}

/// What the wind moves near players. By its lowest block.
#[derive(Default)]
pub(crate) struct Moved {
    doors: Places<IVec3, Door>,
    trunks: Places<IVec3, Trunk>,
    /// The `stamp` each chunk had when those in it were looked for: until it changes, they're all that's there.
    seen: HashMap<ChunkPos, u64>,
    /// Which of the chunks around is looked through next.
    next: i32,
}

/// The leaf of a door that has swung.
pub struct Leaf {
    /// The cell of its lower half, and how many cells high it is.
    pub at: IVec3,
    pub high: i32,
    /// Where its hinges are, along x and z.
    pub hinge: Vec2,
    /// How far it's turned around them, in radians: from z to x.
    pub turn: f32,
}

/// Where in a column the tree that bends in the wind is, if there's one: its lowest log, and how many there are.
fn trunk(column: &[Block]) -> Option<(usize, usize)> {
    // Walls of logs don't have leaves on top.
    let crown = column.iter().rposition(|b| b.is_leaves())?;
    let top = column[..crown].iter().rposition(|b| b.is_upright_log())?;
    let covered = column[top + 1..crown].iter().all(|b| b.is_leaves());
    let logs = column[..=top].iter().rev().take_while(|b| b.is_upright_log()).count();
    (covered && logs >= TALL).then(|| (top + 1 - logs, logs))
}

fn hung(world: &World, p: IVec3, block: Block) -> Hung {
    Hung::new(block, |to| world.at(p + to).unwrap_or(Block::Air))
}

impl Moved {
    /// All that a client is told of: the doors that aren't where they'd be without wind.
    pub(crate) fn swung(&self) -> Vec<(IVec3, Door)> {
        let is_swung = |door: &Door| door.angle != 0.0 || door.previous_angle != 0.0;
        self.doors.iter().filter(|(_, door)| is_swung(door)).map(|(&p, door)| (p, door.clone())).collect()
    }

    pub(crate) fn learn(&mut self, swung: Vec<(IVec3, Door)>) {
        self.doors = swung.into_iter().collect();
        self.seen.clear();
    }

    pub(crate) fn hold_still(&mut self) {
        self.doors.values_mut().for_each(|door| door.previous_angle = door.angle);
    }

    /// Find what there is to move in a chunk, and which of its doors the wind gets to.
    fn look_through(&mut self, world: &World, pos: ChunkPos, chunk: &Chunk) {
        let is_here = |p: &IVec3| ChunkPos::of_block(p.x, p.z) == pos;
        if self.seen.insert(pos, chunk.stamp()) != Some(chunk.stamp()) {
            let (doors, trunks) = find(pos, chunk);
            self.trunks.retain(|p, _| !is_here(p) || trunks.contains_key(p));
            for (p, logs) in trunks {
                self.trunks.entry(p).or_default().logs = logs;
            }
            for p in doors {
                let open = world.at(p).unwrap_or_default().is_open_door();
                let door = Door { open, exposed: false, angle: 0.0, previous_angle: 0.0, speed: 0.0 };
                self.doors.entry(p).or_insert(door);
            }
        }
        // What's around them may have changed.
        for (&p, door) in self.doors.iter_mut().filter(|(p, _)| is_here(p)) {
            let out = hung(world, p, world.at(p).unwrap_or_default()).out;
            door.exposed = [out, -out].into_iter().any(|side| !is_indoors(world, p + side));
        }
    }
}

/// The lower halves of the doors in a chunk, and its trees that bend, with how many logs they have.
fn find(pos: ChunkPos, chunk: &Chunk) -> (Vec<IVec3>, Places<IVec3, usize>) {
    let (mut doors, mut trunks) = (Vec::new(), Places::default());
    for (x, z) in all_columns() {
        let column = chunk.under_sky(x, z);
        // Most have neither. Looking at all of it is quicker than stopping at the first.
        if !column.iter().fold(false, |moves, b| moves | b.is_leaves() | b.is_door()) {
            continue;
        }
        let at = |y: usize| IVec3::new(pos.x * SIZE + x, y as i32, pos.z * SIZE + z);
        // A thick trunk is one.
        let beside = |x: i32, z: i32, y: usize| x >= 0 && z >= 0 && chunk.get(x, y as i32, z).is_upright_log();
        let first = trunk(column).filter(|&(y, _)| !beside(x - 1, z, y) && !beside(x, z - 1, y));
        trunks.extend(first.map(|(y, logs)| (at(y), logs)));
        let lower = |b: &Block| b.is_door() && !b.is_door_top();
        doors.extend(column.iter().enumerate().filter(|(_, b)| lower(b)).map(|(y, _)| at(y)));
    }
    (doors, trunks)
}

/// How far what's in the air where the player is has gone since the world was opened, along x and z.
#[derive(Clone, Copy, Debug, Default)]
pub struct Drifted {
    /// Near the ground, if wind of 1 goes by a block a second.
    pub air: DVec2,
    /// Where clouds are, in blocks.
    pub clouds: DVec2,
}

impl Sim {
    pub(crate) fn tick_wind(&mut self) {
        let mut moved = std::mem::take(&mut self.moved);
        let centers = self.centers();
        let across = 2 * REACH + 1;
        moved.next = (moved.next + 1) % (across * across);
        for here in &centers {
            let pos = ChunkPos::new(here.x + moved.next / across - REACH, here.z + moved.next % across - REACH);
            if let Some(chunk) = self.world.chunk(pos) {
                moved.look_through(&self.world, pos, chunk);
            }
        }
        let is_chunk_near = |pos: ChunkPos| {
            let reaches = |here: &ChunkPos| here.is_within(pos, REACH);
            centers.iter().any(reaches) && self.world.chunk(pos).is_some()
        };
        let is_near = |p: &IVec3| is_chunk_near(ChunkPos::of_block(p.x, p.z));
        moved.seen.retain(|&pos, _| is_chunk_near(pos));
        moved.trunks.retain(|p, _| is_near(p));
        moved.doors.retain(|p, _| is_near(p) && self.world.at(*p).is_some_and(|b| b.is_door() && !b.is_door_top()));

        let weather = self.weather();
        let winds: Vec<_> = self.positions().into_iter().map(|at| (at, weather.at(at))).collect();
        let winds: Vec<_> = winds.into_iter().map(|(at, w)| (at, w.way * w.wind, waves(self.time, w.way))).collect();
        let blowing = |p: IVec3| {
            // That of whoever is the closest.
            let far = |at: Point| at.distance_squared(p.as_vec3());
            let closest = winds.iter().min_by(|a, b| far(a.0).total_cmp(&far(b.0)));
            closest.map_or(Vec2::ZERO, |(_, wind, waves)| wind * gust(waves, p.x as f32, p.z as f32))
        };
        let mut noises = Vec::new();
        for (&p, door) in &mut moved.doors {
            let push = if door.exposed { self.push(p, blowing(p)) } else { Vec3::ZERO };
            if let Some(hit) = door.tick(&self.world, p, push, self.someone_overlaps(p)) {
                let loud = (hit / LOUD).sqrt().min(1.0);
                noises.push((Sound::Knock, p.as_vec3() + Vec3::new(0.5, 1.0, 0.5), loud));
            }
        }
        for (&p, trunk) in &mut moved.trunks {
            if let Some(gave) = trunk.tick(p, blowing(p).length()) {
                let middle = p.as_vec3() + Vec3::new(0.5, trunk.logs as f32 / 2.0, 0.5);
                noises.push((Sound::Groan, middle, (0.4 + gave / 8.0).min(1.0)));
            }
        }
        for (sound, at, loud) in noises {
            self.make_noise_as_loud(sound, at, loud);
        }
        self.moved = moved;
    }

    /// Which way, and how hard, the wind pushes on something by a wall, where it swirls.
    fn push(&self, p: IVec3, blowing: Vec2) -> Vec3 {
        let place = place_hash01(0x317, p.x, p.z) * 100.0;
        let swirl = |salt: u32| noise(salt, (self.time * 2.3).rem_euclid(1e5) as f32, place);
        let hard = blowing.length();
        (Vec3::new(blowing.x, 0.0, blowing.y) + 2.2 * hard * Vec3::new(swirl(0x318), 0.0, swirl(0x319))) * hard
    }

    /// What's in the air where the player is goes with the wind for this many seconds. If it's long, they slept or it's
    /// another world, and then nothing shows how far it went.
    pub(crate) fn drift_on(&mut self, seconds: f64) {
        if (0.0..1.0).contains(&seconds) {
            self.drifted = self.drifted_after(seconds);
        }
    }

    /// How far what's in the air has gone, `t` (0 to 1) of the way from the last tick to this one. It's drawn by that.
    pub fn drifted(&self, t: f32) -> Drifted {
        self.drifted_after(f64::from(t * TICK))
    }

    fn drifted_after(&self, seconds: f64) -> Drifted {
        let at = self.player.pos.raw();
        let goes = self.weather().at(at).goes();
        Drifted {
            air: self.drifted.air + goes.as_dvec2() * seconds,
            clouds: self.drifted.clouds + (goes * crate::air::SPEED + crate::air::aloft(at.z)).as_dvec2() * seconds,
        }
    }

    /// Doors that have swung, `t` (0 to 1) of the way from the last tick to this one.
    pub fn swung_doors(&self, t: f32) -> Vec<Leaf> {
        let leaf = |(&p, door): (&IVec3, &Door)| {
            let block = self.world.at(p).filter(|b| b.is_door() && b.is_open_door() == door.open)?;
            let hung = hung(&self.world, p, block);
            let hinge = p.as_vec3() + hung.hinge();
            let angle = door.previous_angle + (door.angle - door.previous_angle) * t;
            let turn = angle * if hung.turns_to_x() { 1.0 } else { -1.0 };
            Some(Leaf { at: p, high: 1 + i32::from(hung.has_top), hinge: Vec2::new(hinge.x, hinge.z), turn })
        };
        self.moved.doors.iter().filter(|(_, d)| d.angle != 0.0 || d.previous_angle != 0.0).filter_map(leaf).collect()
    }
}

impl Door {
    /// Returns how fast it hit its frame, if it did, in radians per second.
    fn tick(&mut self, world: &World, p: IVec3, push: Vec3, in_the_way: bool) -> Option<f32> {
        let block = world.at(p)?;
        if self.open != block.is_open_door() {
            (self.open, self.angle, self.speed) = (block.is_open_door(), 0.0, 0.0);
        }
        self.previous_angle = self.angle;
        let hung = hung(world, p, block);
        let (latch, out) = (hung.to_latch(), hung.out.as_vec3());
        // Which way its end goes as it swings.
        let (sin, cos) = self.angle.sin_cos();
        let way = if self.open { latch * cos - out * sin } else { -latch * sin - out * cos };
        let (least, most) = if self.open { (0.0, SWING) } else { (-PLAY, PLAY) };
        // Whoever goes through pushes it open.
        let force = if in_the_way && self.open { -4.0 * PUSH } else { PUSH * push.dot(way) };
        let speed = self.speed + (force - DRAG * self.speed) * TICK;
        self.speed = rubbed(speed, RUB * TICK);
        let to = self.angle + self.speed * TICK;
        self.angle = to.clamp(least, most);
        if to == self.angle {
            return None;
        }
        let hit = self.speed.abs();
        // It comes to rest, rather than bouncing less and less.
        self.speed *= if hit > HEARD { -BOUNCE } else { 0.0 };
        (hit > HEARD && !in_the_way).then_some(hit)
    }
}

impl Trunk {
    /// Returns how far it gave, if it did.
    fn tick(&mut self, p: IVec3, blowing: f32) -> Option<f32> {
        let size = self.logs as f32 / 10.0;
        let stiff = SWAY / size;
        self.speed += (stiff * stiff * (size * blowing * blowing - self.bend) - 0.5 * stiff * self.speed) * TICK;
        self.bend += self.speed * TICK;
        let gave = (self.bend - self.gave).abs();
        let holds = LEAST_STIFF + (STIFFEST - LEAST_STIFF) * place_hash01(0x31A, p.x, p.z);
        if gave < holds {
            return None;
        }
        self.gave = self.bend;
        Some(gave)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gusts_cross_the_land() {
        let at = |time: f64, x: f32| gust(&waves(time, Vec2::X), x, 50.0);
        let all: Vec<_> = (0..2000).map(|i| at(f64::from(i) * 0.1, 10.0)).collect();
        let mean = all.iter().sum::<f32>() / all.len() as f32;
        let (least, most) = all.iter().fold((9.0f32, 0.0f32), |(a, b), &v| (a.min(v), b.max(v)));
        assert!((0.8..1.2).contains(&mean) && least < 0.6 && most > 1.4, "{least} {mean} {most}");
        // What's felt here is felt downwind soon after, much more than at the same time.
        let off = |later: f64| {
            (0..500).map(|i| f64::from(i) * 0.7).map(|t| (at(t, 0.0) - at(t + later, 28.0)).abs()).sum::<f32>()
        };
        assert!(off(2.0) < 0.5 * off(0.0), "{} {}", off(2.0), off(0.0));
        // It's the same all the way around the world.
        assert!((at(5.0, 3.0) - at(5.0, 3.0 + AROUND as f32)).abs() < 0.03);
    }

    #[test]
    fn doors_are_found_when_their_chunk_changes() {
        let mut world = crate::made::world(1, 1);
        world.prepare(0, 0);
        let (pos, p) = (ChunkPos::of_block(2, 2), IVec3::new(2, crate::made::GROUND + 20, 2));
        let mut moved = Moved::default();
        let mut finds = |world: &World| {
            moved.look_through(world, pos, world.chunk(pos).unwrap());
            moved.doors.get(&p).map(|door| door.exposed)
        };
        assert_eq!(finds(&world), None);
        assert_eq!(finds(&world), None);
        world.set(p, Block::Door);
        assert_eq!(finds(&world), Some(true));
        // It's kept although nothing has changed since.
        assert_eq!(finds(&world), Some(true));
    }
}
