//! Smoke: what rises from fires, engines and tallow candles, and what fills rooms that it can't get out of. And steam, over
//! water that's much warmer than the air, and what ice dragons breathe.

use crate::light::Lights;
use crate::mesh::{Vertex, wave};
use crate::{dragons, engines, friends, hand, sleds};
use glam::{IVec3, Vec3};
use taiga_sim::FLAT_SIDES;
use taiga_sim::heat::{Room, lets_air_by, spread};
use taiga_sim::noise::hash01;
use taiga_sim::shape::torch_pose;
use taiga_sim::water::Surface;
use taiga_sim::{Block, FADES, Point, Sim, TICK};

/// Seconds between puffs.
const EVERY: f64 = 0.12;

/// What rises from something.
struct Plume {
    /// How fast it goes, in blocks per second.
    speed: f32,
    /// How big the puffs are and how far apart, next to a fire's.
    size: f32,
    /// How far they go before they're seen, which is above the flames, in blocks.
    unseen: f32,
}

const FIRE: Plume = Plume { speed: 1.3, size: 1.0, unseen: 0.6 };
/// A train's comes right out of its chimney, with no flames under it.
const CHIMNEY: Plume = Plume { unseen: -0.3, ..FIRE };
const CANDLE: Plume = Plume { speed: 0.4, size: 0.25, unseen: 0.06 };
/// They're drawn smaller in a hand.
const HELD_CANDLE: Plume = Plume { speed: 0.25, size: 0.13, unseen: 0.04 };
/// How far a candle's goes before it's gone, in blocks, and how far off it's drawn.
const CANDLE_RISE: usize = 2;
const CANDLE_SEEN: f32 = 48.0;
/// How far they go outdoors before they're gone, in blocks.
const RISE: i32 = 12;
/// How many cells outdoors are searched for a way up.
const SEARCHED: usize = 600;
/// How far from the end of their way they start to fade, in blocks.
const FADE: f32 = 7.0;
/// How far off smoke is drawn, in blocks.
const SEEN: f32 = 160.0;
/// Puffs in each block of air that's full of it.
const IN_CELL: i32 = 2;

/// How much warmer than the air water has to be to steam, and to steam as much as it can, in degrees.
const STEAMS: (f32, f32) = (12.0, 50.0);
/// The coldest that air gets, about.
const COLDEST: f32 = -35.0;
/// Seconds between puffs of steam from a block of water, how long each lasts, and how fast it rises, in blocks per second.
const STEAM_EVERY: f64 = 1.1;
const STEAM_LASTS: f32 = 4.0;
const STEAM_RISES: f32 = 0.55;
/// How far off it's drawn, in blocks.
const STEAM_SEEN: f32 = 96.0;

struct Puff {
    pos: Vec3,
    /// From its middle to its edges.
    size: f32,
    /// 0 to 1.
    alpha: f32,
    what: What,
}

/// What's in the air. The shader gets them by number.
#[derive(Clone, Copy)]
pub enum What {
    Smoke,
    Steam,
    /// What an ice dragon breathes.
    Cold,
}

/// How much water steams in air this warm, 0 to 1.
fn steaming(water: f32, air: f32) -> f32 {
    ((water - air - STEAMS.0) / (STEAMS.1 - STEAMS.0)).clamp(0.0, 1.0)
}

/// Whether water this warm steams if the air is cold enough.
pub fn may_steam(water: f32) -> bool {
    // It's ice otherwise, or nearly.
    water > 2.0 && steaming(water, COLDEST) > 0.0
}

/// The steam over a block of water, which the wind takes along.
fn steam(water: &Surface, fill: f32, thick: f32, wind: Vec3, time: f64, puffs: &mut Vec<Puff>) {
    let random = |n: u32, i: i32| hash01(n, water.x * 31 + i, water.z * 17 + water.y);
    // Not all at once.
    let time = time / STEAM_EVERY + f64::from(random(0, 0));
    let newest = time.floor();
    for i in 0..(STEAM_LASTS / STEAM_EVERY as f32).ceil() as i32 {
        let born = newest - f64::from(i);
        let age = (time - born) as f32 * STEAM_EVERY as f32 / STEAM_LASTS;
        let number = born.rem_euclid(1e6) as i32;
        // The less it steams, the fewer there are.
        if age >= 1.0 || random(1, number) > thick {
            continue;
        }
        let went = age * STEAM_LASTS;
        let from =
            Vec3::new(water.x as f32 + random(2, number), water.y as f32 + fill, water.z as f32 + random(3, number));
        let pos = from + Vec3::Y * (0.1 + STEAM_RISES * went) + wind * went;
        let alpha = 0.5 * (0.4 + 0.6 * thick) * (age * 6.0).min(1.0) * (1.0 - age);
        puffs.push(Puff { pos, size: 0.25 + 0.6 * age, alpha, what: What::Steam });
    }
}

/// How the wind takes smoke along in a place, for each block that it rises.
fn wind_at(sim: &Sim, at: Point) -> Vec3 {
    let here = sim.weather().at(at);
    Vec3::new(here.way.x, 0.0, here.way.y) * (0.25 + here.wind)
}

/// Where the smoke is, `t` (0 to 1) of the way from the last tick to this one. `wider` is as in `hand::in_world`.
pub fn paint(sim: &Sim, lights: &Lights, warm: &[Surface], eye: Point, wider: f32, t: f32) -> Vec<Vertex> {
    let time = sim.time + f64::from(t * TICK);
    let mut puffs = Vec::new();
    for &fire in sim.fires.keys() {
        if eye.distance(fire.as_vec3()) < SEEN && sim.world.at(fire).is_some_and(Block::has_flames) {
            rise(&FIRE, &path(sim, fire), fire, time, sim.flames(fire), &mut puffs);
        }
    }
    for (&at, engine) in sim.engines.iter().filter(|(_, engine)| engine.burns()) {
        let Some(size) = sim.world.at(at).and_then(Block::engine) else { continue };
        if eye.distance(at.as_vec3()) < SEEN {
            let from = engines::smokes_from(&sim.world, at, size, engine.way);
            rise(&FIRE, &path(sim, from), from, time, (engine.fuel / FADES).min(1.0), &mut puffs);
        }
    }
    for (&at, placed) in sim.torches.iter().filter(|(_, placed)| placed.lit && placed.kind.smoke() > 0.0) {
        let Some(torch) = sim.world.at(at).and_then(Block::torch) else { continue };
        if eye.distance(at.as_vec3()) < CANDLE_SEEN {
            let (foot, turn) = torch_pose(torch);
            let mut way = path(sim, at);
            way.truncate(CANDLE_RISE + 1);
            way[0] = at.as_vec3() + foot + turn * Vec3::Y * torch.kind.tip();
            rise(&CANDLE, &way, at, time, placed.flame(), &mut puffs);
        }
    }
    for (at, foot, candle) in sim.candles_on_tables().filter(|c| c.2.lit && c.2.kind.smoke() > 0.0) {
        if eye.distance(foot) < CANDLE_SEEN {
            let mut way = path(sim, at);
            way.truncate(CANDLE_RISE + 1);
            way[0] = foot + Vec3::Y * candle.kind.tip();
            rise(&CANDLE, &way, at, time, candle.flame(), &mut puffs);
        }
    }
    let others = friends::torch_tips(sim, t).map(|(tip, kind, high)| (tip.raw(), kind, high));
    let own = hand::torch_tips(sim, t)
        .into_iter()
        .map(|(tip, kind)| (hand::in_world(sim, eye, tip, wider, t), kind, sim.inventory.flame(kind)));
    for (tip, _, high) in others.chain(own).filter(|(_, kind, _)| kind.smoke() > 0.0) {
        if eye.distance(tip) < CANDLE_SEEN {
            rise(&HELD_CANDLE, &above(sim, tip), IVec3::ZERO, time, high, &mut puffs);
        }
    }
    for sled in &sim.sleds {
        let Some(motor) = sled.motor.filter(|motor| motor.burns()) else { continue };
        let from = sleds::chimney(sled, t);
        let cell = from.floor().as_ivec3();
        if eye.distance(from) < SEEN {
            // It's left behind as the train goes on.
            let velocity = (sled.pos - sled.previous_pos) / TICK;
            let from = from.near(eye.raw());
            let mut path = path(sim, cell);
            let off = from - path[0];
            path.iter_mut().for_each(|p| *p += off);
            let first = puffs.len();
            rise(&CHIMNEY, &path, IVec3::ZERO, time, (motor.fuel / FADES).min(1.0), &mut puffs);
            for puff in &mut puffs[first..] {
                puff.pos -= velocity * (puff.pos.y - from.y).max(0.0) / CHIMNEY.speed;
            }
        }
    }
    let weather = sim.weather();
    for water in warm {
        let at = IVec3::new(water.x, water.y, water.z);
        // It may have frozen or run off since.
        if eye.distance(at.as_vec3()) > STEAM_SEEN || !sim.world.at(at).is_some_and(Block::is_water) {
            continue;
        }
        let indoors = sim.heat.room_temperature(at + IVec3::Y);
        let thick = steaming(water.temperature, indoors.unwrap_or_else(|| weather.outdoors(at.as_vec3())));
        if thick > 0.0 {
            let wind = if indoors.is_some() { Vec3::ZERO } else { wind_at(sim, at.as_vec3().into()) };
            steam(water, sim.world.fill(at), thick, wind * 0.5, time, &mut puffs);
        }
    }
    let seen = |r: &&Room| r.cells.iter().any(|p| eye.distance(p.as_vec3()) < SEEN);
    for room in sim.heat.rooms().iter().filter(seen) {
        for (p, thick) in room.smoke() {
            for i in 0..IN_CELL {
                let random = |n: i32| hash01(n as u32, p.x * 31 + p.z, p.y * IN_CELL + i);
                let sway = |n: i32| 0.25 * wave(time, 0.3 + 0.3 * random(n), 7.0 * random(n + 3));
                let at = Vec3::new(random(0), random(1), random(2)) * 0.6 + 0.2;
                let pos = p.as_vec3() + at + Vec3::new(sway(3), 0.4 * sway(4), sway(5));
                puffs.push(Puff { pos, size: 0.5, alpha: 0.55 * thick, what: What::Smoke });
            }
        }
    }
    let breath = dragons::breath(sim, t).into_iter().filter(|b| eye.distance(b.0) < SEEN);
    puffs.extend(breath.map(|(pos, size, alpha)| Puff { pos, size, alpha, what: What::Cold }));
    let melting = dragons::melting(sim, t, time).into_iter().filter(|m| eye.distance(m.0) < SEEN);
    puffs.extend(melting.map(|(pos, size, alpha)| Puff { pos, size, alpha, what: What::Steam }));
    let look = sim.look_direction(t);
    let right = look.cross(Vec3::Y).normalize();
    let up = right.cross(look).normalize();
    // Those up close would be all that's seen.
    puffs.retain(|p| (p.pos - eye).dot(look) > 0.3 + p.size);
    // Farthest first, so that nearer ones go on top.
    puffs.sort_by(|a, b| eye.distance_squared(b.pos).total_cmp(&eye.distance_squared(a.pos)));
    let vertex = |puff: Puff| {
        let mut level = lights.at(puff.pos).bytes();
        level[2] = (puff.alpha * 255.0) as u8;
        [(0, 16), (16, 16), (16, 0), (0, 0)].map(|(u, v)| {
            let corner = right * (f32::from(u) / 8.0 - 1.0) + up * (1.0 - f32::from(v) / 8.0);
            let pos = (puff.pos + corner * puff.size).to_array();
            Vertex { pos, tex: [u, v, puff.what as u8, 255], level }
        })
    };
    puffs.into_iter().flat_map(vertex).collect()
}

/// The way that smoke from a fire goes, from one point to the next. It never goes through anything.
fn path(sim: &Sim, fire: IVec3) -> Vec<Vec3> {
    let middle = |p: IVec3| p.as_vec3() + 0.5;
    let is_free = |p: IVec3| sim.world.at(p).is_some_and(lets_air_by);
    let (mut way, gets_out) = sim.heat.room_at(fire).map_or((vec![fire], true), |room| room.smoke_way(fire));
    if !gets_out {
        return way.into_iter().map(middle).collect();
    }
    let out = way.pop().unwrap_or(fire);
    let outdoors = spread(out, is_free, |p| p.y >= out.y + RISE, SEARCHED);
    match outdoors.out {
        Some(top) => way.extend(outdoors.way_to(top)),
        None => way.extend((0..=RISE).map(|y| out + IVec3::Y * y).take_while(|&p| p == out || is_free(p))),
    }
    // The wind takes it once nothing's in the way any more, and it's above what's around.
    let rises = way.windows(2).rev().take_while(|w| w[1] - w[0] == IVec3::Y).count();
    let in_flue = |p: &IVec3| FLAT_SIDES.iter().any(|&side| !is_free(p + side));
    let above = way.iter().rposition(in_flue).map_or(0, |i| i + 1);
    let calm = (way.len() - 1 - rises.saturating_sub(2)).max(above);
    let wind = wind_at(sim, sim.player.pos);
    way.iter().enumerate().map(|(i, &p)| middle(p) + wind * i.saturating_sub(calm) as f32).collect()
}

/// Straight up from a candle that's held, until something's in the way.
fn above(sim: &Sim, tip: Vec3) -> Vec<Vec3> {
    let cell = tip.floor().as_ivec3();
    let is_free = |y: &i32| sim.world.at(cell + IVec3::Y * *y).is_some_and(lets_air_by);
    let free = (1..=CANDLE_RISE as i32).take_while(is_free).count() as f32;
    let top = (cell.y as f32 + free + 0.9).min(tip.y + CANDLE_RISE as f32).max(tip.y);
    vec![tip, tip.with_y(top)]
}

/// The puffs along a path, which are as thick as `thick`, 0 to 1.
fn rise(plume: &Plume, path: &[Vec3], fire: IVec3, time: f64, thick: f32, puffs: &mut Vec<Puff>) {
    let length: f32 = path.windows(2).map(|p| p[0].distance(p[1])).sum();
    let newest = (time / EVERY).floor();
    for i in 0.. {
        let born = newest - f64::from(i);
        let went = (time - born * EVERY) as f32 * plume.speed;
        if went >= length {
            break;
        }
        let (mut pos, mut left) = (path[0], went);
        for p in path.windows(2) {
            let step = p[0].distance(p[1]);
            if left <= step {
                pos = p[0].lerp(p[1], left / step.max(0.001));
                break;
            }
            left -= step;
        }
        let random = |n: u32| hash01(n, born as i64 as i32, fire.x * 31 + fire.z) - 0.5;
        let size = (0.17 + 0.05 * went) * plume.size;
        let spread = (0.25 + 0.06 * went).min(0.8) * plume.size;
        pos += Vec3::new(random(0), random(1), random(2)) * spread;
        let fade = ((length - went) / FADE.min(length / 2.0)).min(1.0);
        let alpha = 0.9 * thick * ((went - plume.unseen) * 2.0 / plume.size).clamp(0.0, 1.0) * fade;
        puffs.push(Puff { pos, size, alpha, what: What::Smoke });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use taiga_sim::made;

    #[test]
    fn only_water_much_warmer_than_the_air_steams() {
        assert_eq!(steaming(42.0, 35.0), 0.0);
        assert_eq!(steaming(4.0, -5.0), 0.0);
        assert!(steaming(42.0, -20.0) > steaming(42.0, 10.0));
        assert!(steaming(42.0, 10.0) > 0.0);
        assert!(may_steam(42.0) && !may_steam(0.0));
    }

    #[test]
    fn it_stays_in_a_flue_until_the_top_of_it() {
        const HIGH: i32 = 8;
        let mut sim = made::sim(1, 2);
        let fire = sim.world.prepare(0, 0).floor().as_ivec3() + IVec3::Y * 20;
        for (x, y, z) in
            (-2..=2i32).flat_map(|x| (-1..HIGH + 20).flat_map(move |y| (-2..=2i32).map(move |z| (x, y, z))))
        {
            let is_wall = y < HIGH && x.abs().max(z.abs()) <= 1 && ((x, z) != (0, 0) || y < 0);
            sim.world.set(fire + IVec3::new(x, y, z), if is_wall { Block::ClayBricks } else { Block::Air });
        }
        sim.world.set(fire, Block::LitCampfire);
        let path = path(&sim, fire);
        let off = |p: &Vec3| (*p - fire.as_vec3() - 0.5).with_y(0.0).length();
        let (within, above): (Vec<&Vec3>, Vec<_>) = path.iter().partition(|p| p.y < (fire.y + HIGH) as f32);
        assert!(within.len() == HIGH as usize && within.iter().all(|p| off(p) == 0.0), "{path:?}");
        assert!(above.last().is_some_and(|p| off(p) > 1.0), "{path:?}");
    }
}
