//! Springs, and the rivers and ponds they feed.

use crate::common;
use glam::{IVec3, Vec3};
use taiga_sim::generate::WATER_LEVEL;
use taiga_sim::rivers::Tier;
use taiga_sim::{Block, DAY, Input, Item, Sim, made};

const AROUND: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

/// By a spring, on a day.
fn by_spring(tier: Tier, day: f64) -> (Sim, IVec3) {
    let spring = *made::springs().iter().find(|s| s.tier == tier).unwrap();
    let mut sim = common::new(3);
    sim.animals.spawning = false;
    sim.time = day * DAY;
    sim.player.pos = Vec3::new(spring.x as f32 + 0.5, spring.y as f32 + 1.01, spring.z as f32 + 0.5).into();
    let mut sim = common::load(&sim.save(), 3).unwrap();
    sim.animals.spawning = false;
    sim.world.prepare(spring.x, spring.z);
    // Land that's loaded catches up with the season.
    loop {
        sim.tick(&Input::default());
        if sim.world.is_settled() {
            break;
        }
    }
    for _ in 0..60 {
        (sim.vitals.warmth, sim.vitals.food) = (100.0, 100.0);
        sim.tick(&Input::default());
    }
    (sim, IVec3::new(spring.x, spring.y, spring.z))
}

#[test]
fn springs_cant_be_broken() {
    for tier in Tier::ALL {
        let (mut sim, p) = by_spring(tier, 1.5);
        sim.inventory.add(Item::Pick, 1);
        sim.player.look(0.0, -89f32.to_radians());
        for _ in 0..60 * 60 {
            (sim.vitals.warmth, sim.vitals.food, sim.vitals.health) = (100.0, 100.0, 100.0);
            sim.tick(&Input { dig: true, ..Default::default() });
        }
        assert_eq!(sim.world.at(p), Some(tier.block()));
    }
}

/// Rivers freeze over in winter, but not right by a spring.
#[test]
fn springs_stay_open_in_winter() {
    for tier in Tier::ALL {
        let (sim, p) = by_spring(tier, 12.0);
        // On a slope, not on all sides.
        let open = AROUND.iter().any(|&(x, z)| sim.world.at(p + IVec3::new(x, 0, z)) == Some(Block::Water));
        assert!(open, "{tier:?}");
        assert_eq!(sim.world.snow_at(p + IVec3::Y), None);
        let around = (-14..14).flat_map(|x| (-14..14).map(move |z| (p.x + x, p.z + z)));
        let wet: Vec<_> = around.filter(|&(x, z)| sim.world.land.is_wet(x, z)).collect();
        let frozen = wet.iter().filter(|&&(x, z)| {
            sim.world.block(x, sim.world.land.level(x, z), z).is_some_and(|b| b.is_ice() || b == Block::ThinIce)
        });
        assert!(frozen.count() > 3, "{tier:?}");
    }
}

/// The ground beside water that's open in winter is warmer than away from it.
#[test]
fn banks_are_warmer_than_the_ground_farther_off() {
    let (sim, p) = by_spring(Tier::ALL[0], 12.0);
    // Below the frost's reach from the top, on the way out from the pool.
    let is_dry = |x: i32| !sim.world.land.is_wet(p.x + x, p.z);
    let bank = (1..).find(|&x| is_dry(x)).unwrap();
    let at = |x: i32| {
        let ground = sim.world.land.ground(p.x + x, p.z);
        sim.temperature(IVec3::new(p.x + x, ground - 2, p.z))
    };
    let (beside, off) = (at(bank), at(bank + 8));
    assert!(is_dry(bank + 8) && beside > off + 1.0, "{beside} {off}");
}

/// A hole dug beside a pond fills, up to its level. Open air on the way down doesn't.
#[test]
fn ponds_fill_holes() {
    let (x, z) = made::POND.into();
    let mut sim = common::new(3);
    // A lodge would raise the water.
    sim.animals.spawning = false;
    let y = sim.world.land.level(x, z);
    sim.world.prepare(x, z);
    let shore = (x..).find(|&x| !sim.world.land.is_wet(x, z)).unwrap();
    let p = IVec3::new(shore, y, z);
    sim.world.prepare(p.x, p.z);
    // As it's never dry beside it, the land is only dug into one block.
    for side in [IVec3::X, IVec3::Z, IVec3::NEG_Z] {
        sim.world.set(p + side, Block::Dirt);
    }
    sim.player.pos = sim.world.prepare(p.x, p.z);
    let flow = |sim: &mut Sim| {
        for _ in 0..60 * 12 {
            (sim.vitals.warmth, sim.vitals.food) = (100.0, 100.0);
            sim.tick(&Input::default());
        }
    };
    flow(&mut sim);
    sim.world.set(p, Block::Air);
    sim.world.set(p + IVec3::Y, Block::Air);
    flow(&mut sim);
    assert_eq!(sim.world.at(p), Some(Block::Water));
    // But for waves.
    let over = p + IVec3::Y;
    assert!(sim.world.at(over) == Some(Block::Air) || sim.world.fill(over) < 0.6);
}

#[test]
fn springs_and_rivers_are_heard_but_not_ponds() {
    let (sim, spring) = by_spring(Tier::Large, 0.5);
    let heard = sim.world.running_water(spring.as_vec3().into());
    assert!(heard.iter().any(|(p, _)| p.distance_squared(spring) < 64), "{heard:?}");
    assert!(heard.iter().all(|(p, loud)| p.y > WATER_LEVEL && (0.0..=1.0).contains(loud)));
    // All along the river that comes from it.
    let is_river = |p: &IVec3| p.y > WATER_LEVEL && sim.world.at(*p) == Some(Block::Water);
    let around = (-24..24).flat_map(|x| (-24..24).map(move |z| (spring.x + x, spring.z + z)));
    let river = around.map(|(x, z)| IVec3::new(x, sim.world.land.level(x, z), z)).filter(is_river);
    let near: Vec<_> = river.filter(|p| p.distance_squared(spring) < 24 * 24).collect();
    let hears = |p: &&IVec3| heard.iter().any(|(h, _)| h.distance_squared(**p) < 12 * 12);
    let count = near.iter().filter(hears).count();
    assert!(near.len() > 20 && count * 10 > near.len() * 8, "{count} of {}", near.len());

    let mut sim = common::new(3);
    let (x, z) = made::POND.into();
    sim.world.prepare(x, z);
    let middle = IVec3::new(x, sim.world.land.level(x, z), z);
    let heard = sim.world.running_water(middle.as_vec3().into());
    assert!(heard.iter().all(|(p, _)| p.distance_squared(middle) > 6 * 6), "{middle} {heard:?}");
}
