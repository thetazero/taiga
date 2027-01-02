//! Smoke: what rises from fires, engines and tallow candles, and what fills rooms that it can't get out of. And steam, over
//! water that's much warmer than the air, and what ice dragons breathe.

use crate::light::{Level, Lights};
use crate::mesh::{Vertex, wave};
use crate::perspective::Viewpoint;
use crate::{dragons, friends, hand};
use glam::{IVec3, Vec3};
use taiga_sim::FLAT_SIDES;
use taiga_sim::fires::Burns;
use taiga_sim::heat::{Room, lets_air_by};
use taiga_sim::noise::{hash01, smoothstep};
use taiga_sim::pots::BOILS;
use taiga_sim::torus::near;
use taiga_sim::water::Surface;
use taiga_sim::{FADES, Point, Sim, TICK, lava};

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
    what: What,
}

const FIRE: Plume = Plume { speed: 1.3, size: 1.0, unseen: 0.6, what: What::Smoke };
/// A train's comes right out of its chimney, with no flames under it.
const CHIMNEY: Plume = Plume { unseen: -0.3, ..FIRE };
const CANDLE: Plume = Plume { speed: 0.4, size: 0.25, unseen: 0.06, what: What::Smoke };
/// Steam from a pot, and where that comes out of it.
const POT: Plume = Plume { speed: 0.5, size: 0.7, unseen: 0.05, what: What::Steam };
const POT_MOUTH: Vec3 = Vec3::new(0.5, 0.75, 0.5);
/// They're drawn smaller in a hand.
const HELD_CANDLE: Plume = Plume { speed: 0.25, size: 0.13, unseen: 0.04, what: What::Smoke };
/// How far a candle's goes before it's gone, in blocks, and how far off it's drawn.
const CANDLE_RISE: usize = 2;
const CANDLE_SEEN: f32 = 48.0;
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

/// The plume of a volcano: seconds between puffs, how fast they rise, in blocks per second, and how high before they're gone.
const PLUME_EVERY: f64 = 1.6;
const PLUME_RISES: f32 = 3.2;
const PLUME_HIGH: f32 = 150.0;
/// How big a puff is when it leaves the pit, and at the end.
const PLUME_SIZES: [f32; 2] = [7.0, 30.0];
/// How high over the lava they're still lit by it.
const PLUME_LIT: f32 = 120.0;
/// How far up it thickens: in the pit there's hardly any, or it would hide the lava.
const PLUME_THICK: [f32; 2] = [25.0, 85.0];

struct Puff {
    pos: Vec3,
    /// From its middle to its edges.
    size: f32,
    /// 0 to 1.
    alpha: f32,
    what: What,
    /// How much firelight there is on it, at least, 0 to 1.
    glow: f32,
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
        puffs.push(Puff { pos, size: 0.25 + 0.6 * age, alpha, what: What::Steam, glow: 0.0 });
    }
}

/// The smoke over the pit of a volcano, given the middle of its lava, and how the wind takes it along for each block that it rises.
fn plume(lava: Vec3, wide: f32, wind: Vec3, time: f64, puffs: &mut Vec<Puff>) {
    let time = time / PLUME_EVERY;
    let newest = time.floor();
    for i in 0..(PLUME_HIGH / PLUME_RISES / PLUME_EVERY as f32) as i32 {
        let born = newest - f64::from(i);
        let up = (time - born) as f32 * PLUME_EVERY as f32 * PLUME_RISES;
        let age = up / PLUME_HIGH;
        let random = |n: u32| hash01(n, born.rem_euclid(1e6) as i32, lava.x as i32) - 0.5;
        // It comes from anywhere in the pit, and the wind only gets to it once it's out of that.
        let from = lava + Vec3::new(random(0), 0.0, random(1)) * wide;
        let pos = from + Vec3::Y * up + wind * (up - PLUME_THICK[0]).max(0.0);
        let size = PLUME_SIZES[0] + (PLUME_SIZES[1] - PLUME_SIZES[0]) * age.min(1.0);
        let alpha = 0.75 * smoothstep(PLUME_THICK[0], PLUME_THICK[1], up) * (1.0 - age).clamp(0.0, 1.0).sqrt();
        puffs.push(Puff { pos, size, alpha, what: What::Smoke, glow: (1.0 - up / PLUME_LIT).max(0.0) });
    }
}

/// How the wind takes smoke along in a place, for each block that it rises.
fn wind_at(sim: &Sim, at: Point) -> Vec3 {
    let here = sim.weather().at(at);
    Vec3::new(here.way.x, 0.0, here.way.y) * (0.25 + here.wind)
}

/// Where the smoke is, `t` (0 to 1) of the way from the last tick to this one.
pub fn paint(sim: &Sim, lights: &Lights, warm: &[Surface], view: &Viewpoint, t: f32) -> Vec<Vertex> {
    let &Viewpoint { eye, wider, .. } = view;
    let time = sim.time + f64::from(t * TICK);
    let mut puffs = Vec::new();
    for fire in sim.all_fires().filter(|fire| fire.is_there && fire.smoke > 0.0) {
        match fire.what {
            Burns::Campfire | Burns::Engine if eye.distance(fire.at) < SEEN => {
                rise(&FIRE, &path(sim, fire.smokes), fire.smokes, time, fire.flames, &mut puffs);
            }
            Burns::Torch(_) if eye.distance(fire.at) < CANDLE_SEEN => {
                let mut way = path(sim, fire.pos);
                way.truncate(CANDLE_RISE + 1);
                way[0] = fire.at.near(way[0]);
                rise(&CANDLE, &way, fire.pos, time, fire.flames, &mut puffs);
            }
            // Those move between ticks: see below.
            _ => {}
        }
    }
    let others = friends::torch_tips(sim, view.shows_player, t).map(|(tip, kind, high)| (tip.raw(), kind, high));
    let own = if view.is_first() { hand::torch_tips(sim, t) } else { Vec::new() };
    let own = own
        .into_iter()
        .map(|(tip, kind)| (hand::in_world(sim, eye, tip, wider, t), kind, sim.entities.me.inventory.flame(kind)));
    for (tip, _, high) in others.chain(own).filter(|(_, kind, _)| kind.smoke() > 0.0) {
        if eye.distance(tip) < CANDLE_SEEN {
            rise(&HELD_CANDLE, &above(sim, tip), IVec3::ZERO, time, high, &mut puffs);
        }
    }
    for sled in &sim.entities.sleds {
        let Some(motor) = sled.motor.filter(|motor| motor.burns()) else { continue };
        let from = sled.chimney(t);
        let cell = from.floor().as_ivec3();
        if eye.distance(from) < SEEN {
            // It's left behind as the train goes on.
            let velocity = sled.moved() / TICK;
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
    for lava::Plume { at, wide } in sim.world.plumes() {
        let lava = near(*at, eye.floor().as_ivec3()).as_vec3();
        plume(lava, *wide, wind_at(sim, lava.into()), time, &mut puffs);
    }
    for (&p, &water) in sim.pots.iter().filter(|(p, _)| eye.distance(p.as_vec3()) < STEAM_SEEN) {
        // The hotter it is, the more, and it's thickest once it boils.
        let thick = ((water / BOILS - 0.5) * 2.0).clamp(0.0, 1.0);
        rise(&POT, &above(sim, p.as_vec3() + POT_MOUTH), p, time, thick, &mut puffs);
    }
    let weather = sim.weather();
    for water in warm {
        let at = IVec3::new(water.x, water.y, water.z);
        // It may have frozen or run off since.
        if eye.distance(at.as_vec3()) > STEAM_SEEN || !sim.world.has_water(at) {
            continue;
        }
        let indoors = sim.world.room_temperature(at + IVec3::Y);
        let thick = steaming(water.temperature, indoors.unwrap_or_else(|| weather.outdoors(at.as_vec3())));
        if thick > 0.0 {
            let wind = if indoors.is_some() { Vec3::ZERO } else { wind_at(sim, at.as_vec3().into()) };
            steam(water, sim.world.fill(at), thick, wind * 0.5, time, &mut puffs);
        }
    }
    let seen = |r: &&Room| r.cells.iter().any(|p| eye.distance(p.as_vec3()) < SEEN);
    for room in sim.world.rooms().iter().filter(seen) {
        for (p, thick) in room.smoke() {
            for i in 0..IN_CELL {
                let random = |n: i32| hash01(n as u32, p.x * 31 + p.z, p.y * IN_CELL + i);
                let sway = |n: i32| 0.25 * wave(time, 0.3 + 0.3 * random(n), 7.0 * random(n + 3));
                let at = Vec3::new(random(0), random(1), random(2)) * 0.6 + 0.2;
                let pos = p.as_vec3() + at + Vec3::new(sway(3), 0.4 * sway(4), sway(5));
                puffs.push(Puff { pos, size: 0.5, alpha: 0.55 * thick, what: What::Smoke, glow: 0.0 });
            }
        }
    }
    let breath = dragons::breath(sim, t).into_iter().filter(|b| eye.distance(b.0) < SEEN);
    puffs.extend(breath.map(|(pos, size, alpha)| Puff { pos, size, alpha, what: What::Cold, glow: 0.0 }));
    let melting = dragons::melting(sim, t, time).into_iter().filter(|m| eye.distance(m.0) < SEEN);
    puffs.extend(melting.map(|(pos, size, alpha)| Puff { pos, size, alpha, what: What::Steam, glow: 0.0 }));
    let look = view.direction;
    let right = look.cross(Vec3::Y).normalize();
    let up = right.cross(look).normalize();
    // Those up close would be all that's seen.
    puffs.retain(|p| (p.pos - eye).dot(look) > 0.3 + p.size);
    // Farthest first, so that nearer ones go on top.
    puffs.sort_by(|a, b| eye.distance_squared(b.pos).total_cmp(&eye.distance_squared(a.pos)));
    let vertex = |puff: Puff| {
        let there = lights.at(puff.pos);
        let mut level = Level { fire: there.fire.max(puff.glow), ..there }.bytes();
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
    let (way, gets_out) = sim.world.smoke_path(fire);
    if !gets_out {
        return way.into_iter().map(middle).collect();
    }
    // The wind takes it once nothing's in the way any more, and it's above what's around.
    let rises = way.windows(2).rev().take_while(|w| w[1] - w[0] == IVec3::Y).count();
    let in_flue = |p: &IVec3| FLAT_SIDES.iter().any(|&side| !is_free(p + side));
    let above = way.iter().rposition(in_flue).map_or(0, |i| i + 1);
    let calm = (way.len() - 1 - rises.saturating_sub(2)).max(above);
    let wind = wind_at(sim, sim.entities.me.player.pos);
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
        puffs.push(Puff { pos, size, alpha, what: plume.what, glow: 0.0 });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use taiga_sim::Block;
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
    fn a_plume_rises_out_of_the_pit_and_fades_as_the_wind_takes_it() {
        let mut puffs = Vec::new();
        plume(Vec3::ZERO, 20.0, Vec3::X, 1000.0, &mut puffs);
        let (low, high): (Vec<_>, Vec<_>) = puffs.iter().partition(|p| p.pos.y < 20.0);
        assert!(!low.is_empty() && low.iter().all(|p| p.pos.x.abs() <= 10.0 && p.glow > 0.5 && p.alpha == 0.0));
        assert!(high.iter().any(|p| p.pos.x > 60.0 && p.glow == 0.0 && p.alpha > 0.0));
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
