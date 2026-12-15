use crate::common::{self, fetch};
use glam::{IVec2, IVec3, Vec2, Vec3};
use taiga_sim::chunk::SIZE;
use taiga_sim::climate::{AUTUMN, CLOUDS, WINTER, YEAR};
use taiga_sim::snow::Past;
use taiga_sim::{Block, ChunkPos, DAY, Input, Item, Point, Sim, Weather, made};

/// The first year in which the first night is clear, so that it gets cold. Returns when its first day starts.
fn clear_year(sim: &Sim) -> f64 {
    let clear = |start: f64| {
        (18..34).all(|h| {
            let weather = Weather::new(sim.world.seed(), start + f64::from(h) / 24.0 * DAY);
            weather.at(sim.player.pos).clouds == 0.0
        })
    };
    (0..100).map(|year| f64::from(year) * YEAR).find(|&start| clear(start)).expect("some night is clear")
}

/// Make it some time in winter when no snow falls or melts for minutes.
fn hold_weather(sim: &mut Sim) {
    let is_still = |time: f64| {
        (0..16).all(|i| {
            let here = Weather::new(sim.world.seed(), time + f64::from(i) * 15.0).at(sim.player.pos);
            here.snowfall == 0.0 && here.temperature < -2.0
        })
    };
    let times = (0..2000).map(|i| WINTER + DAY + f64::from(i % 80) * 60.0 + f64::from(i / 80) * YEAR);
    sim.time = times.into_iter().find(|&time| is_still(time)).expect("the weather is still at some time");
}

fn run(sim: &mut Sim, ticks: u32) {
    for _ in 0..ticks {
        sim.vitals.warmth = 100.0;
        sim.vitals.food = 100.0;
        sim.tick(&Input::default());
    }
}

/// Flat, open ground. Returns the middle, above ground.
fn flat() -> (Sim, IVec3) {
    let mut sim = common::new(4);
    sim.animals.spawning = false;
    sim.collapses = false;
    // It may be dug into a river.
    sim.flows = false;
    let middle = sim.player.pos.floor().as_ivec3();
    flatten(&mut sim, middle);
    settle(&mut sim);
    run(&mut sim, 120);
    (sim, middle)
}

fn flatten(sim: &mut Sim, middle: IVec3) {
    for x in -12..=12 {
        for z in -12..=12 {
            for y in -4..24 {
                let block = if y < 0 { Block::Dirt } else { Block::Air };
                sim.world.set(middle + IVec3::new(x, y, z), block);
            }
        }
    }
}

/// Add layers, or melt them.
fn snow(sim: &mut Sim, layers: f32) {
    while !sim.world.is_settled() {
        sim.tick(&Input::default());
    }
    run(sim, 60);
    sim.world.add_snow(layers);
    run(sim, 200);
}

/// Layers on top of a cell that had air in it.
fn depth(sim: &Sim, p: IVec3) -> u32 {
    (0..8).map_while(|y| sim.world.at(p + IVec3::Y * y)?.snow()).map(|s| u32::from(s.0)).sum()
}

/// A house with 5 by 5 blocks of air inside, 3 high.
fn house(sim: &mut Sim, middle: IVec3, roof: Block) {
    for x in -3i32..=3 {
        for z in -3i32..=3 {
            let wall = x.abs() == 3 || z.abs() == 3;
            for y in 0..3 {
                sim.world.set(middle + IVec3::new(x, y, z), if wall { Block::Planks } else { Block::Air });
            }
            sim.world.set(middle + IVec3::new(x, 3, z), roof);
        }
    }
}

#[test]
fn it_snows_and_melts() {
    let (mut sim, middle) = flat();
    let p = middle + IVec3::new(8, 0, -8);
    sim.time = AUTUMN;
    while sim.snowfall() < 0.9 {
        sim.time += 10.0;
    }
    while depth(&sim, p) < 2 {
        run(&mut sim, 60);
        assert!(sim.time < WINTER);
    }
    assert!(!sim.player.is_stuck(&sim.world) && sim.player.pos.y > middle.y as f32 + 0.1);
    // Back to before it ever snowed.
    sim.time = 0.0;
    snow(&mut sim, -40.0);
    for (x, z) in (-12..12).flat_map(|x| (-12..12).map(move |z| (x, z))) {
        assert_eq!(depth(&sim, middle + IVec3::new(x, 0, z)), 0);
    }
}

#[test]
fn drifts_against_walls() {
    let (mut sim, middle) = flat();
    for z in -6..=6 {
        for y in 0..4 {
            sim.world.set(middle + IVec3::new(6, y, z), Block::SpruceLog);
        }
    }
    snow(&mut sim, 5.0);
    let at = |x| depth(&sim, middle + IVec3::new(x, 0, 2));
    assert!(at(5) >= 12 && at(5) > at(4) && at(4) > at(3) && at(3) > at(0), "{:?}", [0, 3, 4, 5].map(at));
    assert!(at(7) > at(0) && at(7) < at(5));
}

/// It fills the lower step, then lies on top, melts from there, and none of it floats or gets through.
#[test]
fn snow_lies_on_stairs_and_slabs() {
    for block in [Block::StairsEast, Block::Slab] {
        check_snow_on(block);
    }
}

fn check_snow_on(block: Block) {
    let (mut sim, middle) = flat();
    hold_weather(&mut sim);
    let (on_ground, in_air) = (middle + IVec3::new(6, 0, -6), middle + IVec3::new(-6, 3, 6));
    for p in [on_ground, in_air] {
        sim.world.set(p, block);
    }
    // Something holds it up.
    (0..=3).for_each(|y| sim.world.set((in_air + IVec3::X).with_y(middle.y + y), Block::Planks));
    let mut most = 0;
    for layers in [3.0, 1.0, 4.0, -2.0, -3.0, -40.0] {
        // Without any time for it to settle.
        snow(&mut sim, 0.0);
        sim.world.add_snow(layers);
        for p in [on_ground, in_air] {
            let (buried, above) = (sim.world.buried(p), depth(&sim, p + IVec3::Y));
            assert!(buried == 0 || (5..=8).contains(&buried), "{buried}");
            assert!(above == 0 || buried == 8, "{above} float over {buried}");
            assert!(layers < 0.0 || buried > 0);
            assert_eq!(sim.world.at(p), Some(block));
            most = most.max(above);
        }
    }
    assert!(most > 0);
    assert_eq!([on_ground, in_air].map(|p| sim.world.buried(p)), [0, 0]);
}

/// On those in the upper half of their cell, it lies as on a whole block.
#[test]
fn snow_lies_on_upper_slabs_and_stairs() {
    for block in [Block::TopSlab, Block::UpsideDownStairsEast] {
        let (mut sim, middle) = flat();
        let p = middle + IVec3::new(6, 2, -6);
        sim.world.set(p, block);
        (0..=2).for_each(|y| sim.world.set((p + IVec3::X).with_y(middle.y + y), Block::Planks));
        snow(&mut sim, 0.0);
        sim.world.add_snow(4.0);
        assert!(depth(&sim, p + IVec3::Y) > 0);
        assert_eq!((sim.world.at(p), sim.world.buried(p)), (Some(block), 0));
    }
}

/// Up by a slab at a time isn't steep: it lies evenly, with no ridges.
#[test]
fn snow_lies_evenly_on_slopes_of_slabs() {
    let (mut sim, middle) = flat();
    house(&mut sim, middle, Block::Air);
    let roof = |x: i32| {
        let up = 4 - x.abs();
        (3 + up / 2, if up % 2 == 0 { Block::Slab } else { Block::TopSlab })
    };
    for (x, z) in (-4..=4).flat_map(|x| (-3..=3).map(move |z| (x, z))) {
        let (y, block) = roof(x);
        sim.world.set(middle + IVec3::new(x, y, z), block);
    }
    snow(&mut sim, 5.0);
    let depths: Vec<_> = (-4..=4)
        .map(|x| {
            let p = middle + IVec3::new(x, roof(x).0, 0);
            u32::from(sim.world.buried(p).saturating_sub(4)) + depth(&sim, p + IVec3::Y)
        })
        .collect();
    let (least, most) = (depths.iter().min().unwrap(), depths.iter().max().unwrap());
    assert!(*least > 2 && most - least <= 2, "{depths:?}");
}

#[test]
fn steep_roofs_shed() {
    let (mut sim, middle) = flat();
    house(&mut sim, middle, Block::Air);
    // Up from both sides to a ridge along z.
    for x in -4i32..=4 {
        for z in -3..=3 {
            let y = 3 + 4 - x.abs();
            sim.world.set(middle + IVec3::new(x, y, z), Block::Planks);
        }
    }
    snow(&mut sim, 8.0);
    for x in -4i32..=4 {
        let p = middle + IVec3::new(x, 7 - x.abs(), 0);
        assert_eq!(sim.world.at(p), Some(Block::Planks));
        assert!(depth(&sim, p + IVec3::Y) <= 2, "{x}: {}", depth(&sim, p + IVec3::Y));
    }
    let at = |x| depth(&sim, middle + IVec3::new(x, 0, 0));
    let eaves: u32 = (5..9).map(|x| at(x) + at(-x)).sum();
    assert!(eaves > 8 * 10 + 20, "{eaves}");
}

#[test]
fn insulates() {
    let warmth = |layers: f32| {
        let (mut sim, middle) = flat();
        sim.time += clear_year(&sim) + 12.0 / 24.0 * DAY;
        house(&mut sim, middle, Block::SpruceLog);
        snow(&mut sim, layers);
        let fire = middle + IVec3::X;
        sim.world.set(fire, Block::LitCampfire);
        sim.fires.insert(fire, 900.0);
        run(&mut sim, 5 * 60 * 60);
        sim.heat.room().unwrap().temperature
    };
    let (bare, snowed) = (warmth(0.0), warmth(5.0));
    assert!(snowed > bare + 0.1, "{bare} {snowed}");
}

#[test]
fn walking_packs_a_trail() {
    let (mut sim, middle) = flat();
    hold_weather(&mut sim);
    snow(&mut sim, 5.0);
    let mut walk = || {
        sim.player.pos = Point::from(middle.as_vec3() + Vec3::new(0.5, 1.2, 0.5));
        sim.player.velocity = Vec3::ZERO;
        run(&mut sim, 60);
        let start = sim.player.pos;
        for _ in 0..100 {
            sim.tick(&Input { walk: Vec2::Y, ..Default::default() });
            assert!(!sim.player.is_stuck(&sim.world));
        }
        start.z - sim.player.pos.z
    };
    let (first, second) = (walk(), walk());
    assert!(first > 3.0 && second > first * 1.2, "{first} {second}");
    let (trail, _) = sim.world.at(middle - IVec3::Z * 2).unwrap().snow().unwrap();
    assert_eq!(sim.world.at(middle - IVec3::Z * 2), Some(Block::of_snow(trail, true)));
    assert!(u32::from(trail) < depth(&sim, middle + IVec3::new(3, 0, -2)));
    // New snow hides it.
    snow(&mut sim, 2.0);
    assert!(matches!(sim.world.at(middle - IVec3::Z * 2).unwrap().snow(), Some((_, false))));
}

#[test]
fn shovels_a_layer_at_a_time() {
    let (mut sim, middle) = flat();
    hold_weather(&mut sim);
    snow(&mut sim, 5.0);
    sim.player.pitch = -0.8;
    let p = sim.target().unwrap().pos;
    let before = depth(&sim, p);
    sim.inventory.add(Item::Shovel, 1);
    for _ in 0..6 {
        sim.tick(&Input { dig: true, ..Default::default() });
    }
    fetch(&mut sim);
    assert_eq!((p.y, depth(&sim, p), sim.inventory.count(Item::Block(Block::Snow1))), (middle.y, before - 1, 1));
    // And back.
    sim.inventory.select(1);
    sim.tick(&Input { use_held: true, ..Default::default() });
    assert_eq!((depth(&sim, p), sim.inventory.count(Item::Block(Block::Snow1))), (before, 0));
}

/// Eight layers are a solid block, and one that's dug out from under others leaves a tunnel.
#[test]
fn deep_snow_can_be_tunneled() {
    let (mut sim, middle) = flat();
    let wall = middle - IVec3::Z * 2;
    for (x, y) in (-1..=1).flat_map(|x| (0..4).map(move |y| (x, y))) {
        sim.world.set(wall + IVec3::new(x, y, 0), Block::Snow);
    }
    sim.collapses = true;
    sim.inventory.add(Item::Shovel, 1);
    sim.player.pitch = 0.0;
    for _ in 0..60 {
        sim.tick(&Input { dig: true, ..Default::default() });
    }
    assert!(!sim.world.at(wall + IVec3::Y).unwrap().is_solid());
    assert_eq!(sim.world.at(wall + IVec3::Y * 2), Some(Block::Snow));
}

/// Some of it settles in the meantime.
fn assert_same_snow(a: &Sim, b: &Sim, all: impl Iterator<Item = IVec3> + Clone) {
    let differ = |p: &IVec3| depth(a, *p).abs_diff(depth(b, *p));
    let count = all.clone().filter(|p| differ(p) > 0).count();
    assert!(all.clone().all(|p| differ(&p) <= 1) && count * 10 < all.count(), "{count}");
}

#[test]
fn snow_is_saved() {
    let (mut sim, middle) = flat();
    hold_weather(&mut sim);
    snow(&mut sim, 5.0);
    for _ in 0..60 {
        sim.tick(&Input { walk: Vec2::Y, ..Default::default() });
    }
    let mut loaded = common::load(&sim.save(), 4).unwrap();
    loaded.flows = false;
    run(&mut loaded, 200);
    let all = (-12..12).flat_map(|x| (-12..12).map(move |z| middle + IVec3::new(x, 0, z)));
    assert_same_snow(&sim, &loaded, all);
}

#[test]
fn lies_around_what_stands_in_it() {
    let (mut sim, middle) = flat();
    let things = [
        Block::Fence,
        Block::Gate,
        Block::OpenGate,
        Block::OpenDoor,
        Block::Campfire,
        Block::Mill,
        Block::Cast,
        Block::Pot,
        Block::BlueberryBush,
        Block::RaspberryBush,
        Block::RipeCabbage,
        Block::Pebbles,
        Block::CopperNugget,
        Block::FrozenBarley,
        Block::Mushroom,
    ];
    let at = |i: usize| middle + IVec3::new(i as i32 * 2 - 8, 0, 8);
    for (i, block) in things.into_iter().enumerate() {
        sim.world.set(at(i), block);
    }
    snow(&mut sim, 4.0);
    for (i, block) in things.into_iter().enumerate() {
        assert_eq!(sim.world.at(at(i)), Some(block));
        assert!(sim.world.buried(at(i)) >= 3, "{block:?}");
        assert_eq!(sim.world.at(at(i) + IVec3::Y), Some(Block::Air), "{block:?}");
    }
    // It's saved.
    let loaded = common::load(&sim.save(), 4).unwrap();
    for i in 0..things.len() {
        assert_eq!(loaded.world.buried(at(i)), sim.world.buried(at(i)));
    }
    // Deeper than they're high.
    snow(&mut sim, 9.0);
    for i in 0..things.len() {
        assert_eq!(sim.world.buried(at(i)), 8);
        assert!(sim.world.at(at(i) + IVec3::Y).unwrap().is_snow());
    }
    snow(&mut sim, -40.0);
    for (i, block) in things.into_iter().enumerate() {
        assert_eq!(sim.world.at(at(i)), Some(block));
        assert_eq!((sim.world.buried(at(i)), sim.world.at(at(i) + IVec3::Y)), (0, Some(Block::Air)));
    }
}

#[test]
fn drifts_are_no_higher_than_fences() {
    let (mut sim, middle) = flat();
    for z in -6..=6 {
        sim.world.set(middle + IVec3::new(6, 0, z), Block::Fence);
    }
    snow(&mut sim, 6.0);
    let deep = depth(&sim, middle + IVec3::new(5, 0, 2));
    assert!((8..=11).contains(&deep), "{deep}");
}

#[test]
fn snow_on_a_fence_falls() {
    let (mut sim, middle) = flat();
    let p = middle + IVec3::new(6, 0, 6);
    sim.world.set(p, Block::Fence);
    sim.world.set(p + IVec3::Y, Block::Snow2);
    snow(&mut sim, 1.0);
    assert!(sim.world.buried(p) >= 2);
    assert_eq!(sim.world.at(p + IVec3::Y), Some(Block::Air));
}

#[test]
fn snow_stays_around_a_gate_that_is_opened_and_all_melts() {
    let (mut sim, middle) = flat();
    let gate = middle + IVec3::new(6, 0, 0);
    for z in -6..=6 {
        sim.world.set(middle + IVec3::new(6, 0, z), if z == 0 { Block::Gate } else { Block::Fence });
    }
    snow(&mut sim, 3.0);
    let buried = sim.world.buried(gate);
    assert!(buried >= 3);
    sim.world.set(gate, Block::OpenGate);
    assert_eq!(sim.world.buried(gate), buried);
    snow(&mut sim, -40.0);
    for (x, z) in (-3..=3).flat_map(|x| (-3..=3).map(move |z| (x, z))) {
        assert_eq!(sim.world.snow_at(gate + IVec3::new(x, 0, z)), None);
    }
}

fn light(sim: &mut Sim, p: IVec3) {
    sim.world.set(p, Block::LitCampfire);
    sim.fires.insert(p, 1e6);
}

#[test]
fn campfires_melt_the_snow_they_see_in_freezing_air() {
    let (mut sim, middle) = flat();
    hold_weather(&mut sim);
    let fire = middle + IVec3::new(5, 0, 0);
    for (y, z) in (0..3).flat_map(|y| (-3..=3).map(move |z| (y, z))) {
        sim.world.set(fire + IVec3::new(2, y, z), Block::Planks);
    }
    // Drifts are deeper by the wall, so each place is compared with itself.
    snow(&mut sim, 6.0);
    let (near, behind) = (IVec3::NEG_X, IVec3::X * 3);
    let [before_near, before_far, before_behind] = [near, IVec3::NEG_X * 6, behind].map(|p| depth(&sim, fire + p));
    light(&mut sim, fire);
    run(&mut sim, 60 * 200);
    assert!(sim.heat.here.outdoors < 0.0 && sim.heat.air() == sim.heat.here.outdoors, "{}", sim.heat.here.outdoors);
    let melted = [(near, before_near), (IVec3::NEG_X * 6, before_far), (behind, before_behind)]
        .map(|(p, before)| before as i32 - depth(&sim, fire + p) as i32);
    assert!(melted[0] >= 4 && melted[1] <= 1 && melted[2] <= 1, "{melted:?}");
}

#[test]
fn fires_dont_melt_snow_through_walls() {
    let (mut sim, middle) = flat();
    // So that only the fire melts it.
    hold_weather(&mut sim);
    house(&mut sim, middle, Block::SpruceLog);
    snow(&mut sim, 3.0);
    let outside = [IVec3::new(4, 0, 0), IVec3::new(-4, 0, 1), IVec3::new(0, 4, 0)].map(|p| middle + p);
    let before = outside.map(|p| depth(&sim, p));
    assert!(before.iter().all(|&d| d > 0), "{before:?}");
    let floor = middle + IVec3::new(2, 0, 2);
    sim.world.set(floor, Block::Snow3);
    light(&mut sim, middle + IVec3::X * 2);
    // Out of the smoke.
    sim.player.pos.x += 9.0;
    run(&mut sim, 60 * 60);
    // Some of it settles.
    let after = outside.map(|p| depth(&sim, p));
    assert!(after.iter().zip(before).all(|(a, b)| a.abs_diff(b) <= 1), "{before:?} {after:?}");
    // The room has to get warm.
    run(&mut sim, 60 * 300);
    assert_eq!(depth(&sim, floor), 0, "{:?}", sim.heat.room_temperature(floor));
}

#[test]
fn fires_leave_what_is_built_of_snow() {
    let (mut sim, middle) = flat();
    let fire = middle + IVec3::new(4, 0, 0);
    sim.world.set(fire + IVec3::X, Block::PackedSnow);
    light(&mut sim, fire);
    run(&mut sim, 60 * 30);
    assert_eq!(sim.world.at(fire + IVec3::X), Some(Block::PackedSnow));
}

#[test]
fn what_a_fire_melted_is_saved() {
    let (mut sim, middle) = flat();
    hold_weather(&mut sim);
    house(&mut sim, middle, Block::SpruceLog);
    let floor = || (-2..=2).flat_map(|x| (-2..=2).map(move |z| middle + IVec3::new(x, 0, z)));
    floor().filter(|p| p.x != middle.x).for_each(|p| sim.world.set(p, Block::of_snow(6, false)));
    light(&mut sim, middle + IVec3::Z);
    // Out of the smoke.
    sim.player.pos.x += 9.0;
    let lying = |sim: &Sim| floor().map(|p| depth(sim, p)).sum::<u32>();
    run(&mut sim, 60 * 120);
    assert!((1..6 * 20).contains(&lying(&sim)));
    let mut loaded = common::load(&sim.save(), 4).unwrap();
    run(&mut loaded, 2);
    assert_same_snow(&sim, &loaded, floor());
}

/// A cellar this deep under the middle, with snow in it.
fn cellar(sim: &mut Sim, middle: IVec3, deep: i32) -> IVec3 {
    let floor = middle - IVec3::Y * deep;
    for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
        sim.world.set(floor + IVec3::new(x, 0, z), Block::of_snow(5, false));
        sim.world.set(floor + IVec3::new(x, 1, z), Block::Air);
    }
    floor
}

/// Be far away for a while.
fn leave(sim: &mut Sim, seconds: f64) {
    let pos = sim.player.pos;
    sim.player.pos.x += 1000.0;
    settle(sim);
    sim.time += seconds;
    sim.player.pos = pos;
    settle(sim);
}

#[test]
fn snow_melts_by_how_warm_it_is_where_it_lies() {
    for away in [false, true] {
        let (mut sim, middle) = flat();
        // In the first summer after a winter.
        sim.time = YEAR;
        settle(&mut sim);
        let deep = cellar(&mut sim, middle + IVec3::X * 3, 20);
        // Under a floor, and deeper in than snow blows.
        let over = middle + IVec3::new(-6, 0, 0);
        for (x, z) in (-4..=4).flat_map(|x| (-4..=4).map(move |z| (x, z))) {
            sim.world.set(over + IVec3::new(x, 0, z), Block::of_snow(5, false));
            sim.world.set(over + IVec3::new(x, 1, z), Block::Planks);
        }
        if away {
            leave(&mut sim, 1.5 * DAY);
        } else {
            let end = sim.time + 1.5 * DAY;
            while depth(&sim, over) > 0 && sim.time < end {
                run(&mut sim, 60 * 10);
            }
        }
        assert!(sim.temperature(deep) < 0.0);
        assert_eq!((depth(&sim, deep), depth(&sim, over)), (5, 0), "{away}");
    }
}

/// What's built on loose snow has nothing under it once that melts.
#[test]
fn what_is_built_on_snow_comes_down_when_it_melts() {
    let (mut sim, middle) = flat();
    sim.collapses = true;
    let base = middle + IVec3::new(5, 0, 0);
    let floor = || (0..3).flat_map(|x| (0..3).map(move |z| base + IVec3::new(x, 1, z)));
    let stands = |sim: &Sim| floor().filter(|&p| sim.world.at(p) == Some(Block::Planks)).count();
    hold_weather(&mut sim);
    for p in floor() {
        sim.world.set(p - IVec3::Y, Block::Snow);
        sim.world.set(p, Block::Planks);
    }
    run(&mut sim, 60 * 60);
    assert_eq!(stands(&sim), 9);
    sim.time = YEAR + 0.5 * DAY;
    run(&mut sim, 60 * 600);
    assert_eq!(stands(&sim), 0);
}

/// Average layers on the ground of the chunk that the player is in, where nothing's above it.
fn cover(sim: &Sim) -> f32 {
    let p = sim.player.pos.floor().as_ivec3();
    let (x, z) = (p.x.div_euclid(16) * 16, p.z.div_euclid(16) * 16);
    let depths: Vec<u32> = (0..256)
        .map(|i| IVec3::new(x + i % 16, 0, z + i / 16))
        .map(|column| {
            let snow = |y: i32| sim.world.snow_at(column + IVec3::Y * y).map(|s| u32::from(s.0));
            (40..256).filter_map(snow).sum()
        })
        .collect();
    depths.iter().sum::<u32>() as f32 / depths.len() as f32
}

fn settle(sim: &mut Sim) {
    sim.tick(&Input::default());
    while !sim.world.is_settled() {
        sim.tick(&Input::default());
    }
}

/// A world that's loaded for the first time at some time, near where the player starts.
fn fresh(time: f64) -> Sim {
    let mut sim = common::new(4);
    sim.animals.spawning = false;
    sim.time = time;
    let mut sim = common::load(&sim.save(), 4).unwrap();
    sim.animals.spawning = false;
    settle(&mut sim);
    sim
}

/// Land that's loaded late has about the snow of land that was loaded all along.
#[test]
fn land_catches_up_with_snow() {
    let mut all_along = fresh(AUTUMN + 2.0 * DAY);
    for days in [0.5, 1.0] {
        while all_along.time < AUTUMN + (2.0 + days) * DAY {
            run(&mut all_along, 60);
        }
        let late = fresh(all_along.time);
        let (a, b) = (cover(&all_along), cover(&late));
        assert!((a - b).abs() < 0.5 + 0.15 * a, "{days}: {a} {b}");
    }
    assert!(cover(&all_along) > 4.0);
}

#[test]
fn snow_is_there_after_coming_back() {
    let mut sim = fresh(WINTER);
    let start = sim.player.pos;
    let before = cover(&sim);
    assert!(before > 2.0, "{before}");
    // One block that was changed makes all of its chunk saved.
    let placed = start.floor().as_ivec3() + IVec3::new(0, 6, 0);
    for change in [false, true] {
        if change {
            sim.world.set(placed, Block::Planks);
        }
        sim.player.pos = start + Vec3::X * 400.0 + Vec3::Y * 60.0;
        settle(&mut sim);
        sim.vitals = Default::default();
        sim.time += 2.0 * DAY;
        sim.player.pos = start + Vec3::Y * 60.0;
        sim.player.velocity = Vec3::ZERO;
        settle(&mut sim);
        let (now, fresh) = (cover(&sim), cover(&fresh(sim.time)));
        assert!((now - fresh).abs() < 1.0, "{change}: {now} {fresh}");
    }
    // It isn't there twice after saving.
    let mut loaded = common::load(&sim.save(), 4).unwrap();
    settle(&mut loaded);
    assert!((cover(&loaded) - cover(&sim)).abs() < 0.5);
    // And melts.
    sim.player.pos = start + Vec3::X * 400.0 + Vec3::Y * 60.0;
    settle(&mut sim);
    // Deep drifts last a bit longer.
    sim.time = YEAR + 3.0 * DAY;
    let mut sim = common::load(&sim.save(), 4).unwrap();
    sim.player.pos = start + Vec3::Y * 60.0;
    settle(&mut sim);
    assert_eq!(cover(&sim), 0.0);
}

/// How much snow there is at a time of year doesn't grow over the years, and the world starts out like that.
#[test]
fn snow_is_steady_over_the_years() {
    for seed in 0..2 {
        let pasts = |years: std::ops::Range<u32>, day: f64| -> Vec<_> {
            years.map(|year| Past::new(seed, f64::from(year) * YEAR + day * DAY)).collect()
        };
        let [first, late] = [0..30, 100..130].map(|years| [0.5, 13.0].map(|day| pasts(years.clone(), day)));
        for y in [60.0, 140.0, 220.0] {
            let p = Vec3::new(0.0, y, 0.0);
            let average = |pasts: &[Past]| pasts.iter().map(|past| past.cover(p)).sum::<f32>() / pasts.len() as f32;
            for (day, (first, late)) in first.iter().zip(&late).enumerate() {
                let (first, late) = (average(first), average(late));
                assert!((first - late).abs() < 4.0, "{seed} {y} {day}: {first} {late}");
            }
            let summer = average(&first[0]);
            assert!(if y < 100.0 { summer < 0.5 } else { y < 200.0 || summer > 3.0 }, "{seed} {y}: {summer}");
        }
    }
}

/// On a mountain, land that's loaded all along keeps the snow it starts with, or as much as land that's new.
#[test]
fn mountains_keep_their_snow() {
    let IVec2 { x, y: z } = made::MOUNTAIN;
    let on_top = |time: f64| {
        let mut sim = fresh(time);
        sim.player.pos = Vec3::new(x as f32 + 0.5, sim.world.land.ground(x, z) as f32 + 3.0, z as f32 + 0.5).into();
        settle(&mut sim);
        sim
    };
    let mut all_along = on_top(DAY);
    assert!(cover(&all_along) > 2.0, "{}", cover(&all_along));
    while all_along.time < 1.5 * DAY {
        run(&mut all_along, 60);
    }
    let late = on_top(all_along.time);
    let (a, b) = (cover(&all_along), cover(&late));
    assert!((a - b).abs() < 0.5 + 0.2 * b, "{a} {b}");
}

/// However much snow there was, and however little, a year later it's the same.
#[test]
fn snow_converges() {
    let after = |layers: f32| {
        let (mut sim, middle) = flat();
        sim.time = WINTER;
        snow(&mut sim, layers);
        let start = sim.player.pos;
        sim.player.pos += Vec3::X * 400.0 + Vec3::Y * 60.0;
        settle(&mut sim);
        sim.time = YEAR + WINTER + 3.0 * DAY;
        sim.player.pos = start + Vec3::Y * 60.0;
        settle(&mut sim);
        depth(&sim, middle + IVec3::new(8, 0, -8))
    };
    let (none, lots) = (after(0.0), after(14.0));
    assert!(none.abs_diff(lots) <= 2 && none > 2, "{none} {lots}");
}

/// A hill of stone with a tunnel into it from -x, 3 wide and 3 high. Returns where one stands in front of it.
fn tunnel(sim: &mut Sim, middle: IVec3) -> IVec3 {
    for (x, y, z) in (2..=11).flat_map(|x| (0..8).flat_map(move |y| (-6i32..=6).map(move |z| (x, y, z)))) {
        let hollow = x < 10 && y < 3 && z.abs() <= 1;
        sim.world.set(middle + IVec3::new(x, y, z), if hollow { Block::Air } else { Block::Stone });
    }
    middle + IVec3::X
}

/// A wall, a roof on a post, a steep one on the ground, and what lies around: they get the same snow, whatever they're of.
#[test]
fn snow_goes_by_shape() {
    let snow_around = |block: Block| {
        let (mut sim, middle) = flat();
        hold_weather(&mut sim);
        let mut fill = |from: [i32; 3], to: [i32; 3]| {
            for x in from[0]..=to[0] {
                for (y, z) in (from[1]..=to[1]).flat_map(|y| (from[2]..=to[2]).map(move |z| (y, z))) {
                    sim.world.set(middle + IVec3::new(x, y, z), block);
                }
            }
        };
        fill([-9, 0, -9], [-9, 2, -2]);
        fill([2, 0, -6], [2, 4, -6]);
        fill([-2, 5, -10], [6, 5, -2]);
        for y in 0..4 {
            fill([-3 + y, 2 * y, 3 + y], [3 - y, 2 * y + 1, 9 - y]);
        }
        fill([7, 0, 8], [10, 0, 8]);
        sim.world.add_snow(12.0);
        let cells = (-12..=12).flat_map(|x| (-12..=12).flat_map(move |z| (0..20).map(move |y| IVec3::new(x, y, z))));
        cells.map(|p| (p, sim.world.snow_at(middle + p))).collect::<Vec<_>>()
    };
    let planks = snow_around(Block::Planks);
    let lies = |p: [i32; 3]| planks.iter().any(|(at, snow)| at.to_array() == p && snow.is_some());
    assert!(lies([2, 6, -4]) && lies([6, 0, -4]) && !lies([2, 0, -5]), "on the roof, and a bit under it");
    for block in [Block::SpruceLeaves, Block::PineLeaves, Block::SpruceLog, Block::Stone] {
        let differs = snow_around(block).into_iter().zip(&planks).find(|(a, b)| a != *b);
        assert!(differs.is_none(), "{block:?}: {differs:?}");
    }
}

/// As it does into caves.
#[test]
fn snow_blows_into_what_is_dug() {
    let (mut sim, middle) = flat();
    hold_weather(&mut sim);
    let mouth = tunnel(&mut sim, middle);
    snow(&mut sim, 10.0);
    let at = |sim: &Sim, x, z| depth(sim, mouth + IVec3::new(x, 0, z));
    let depths = [0, 1, 2, 3, 4].map(|x| at(&sim, x, 0));
    assert!(
        depths.is_sorted_by(|a, b| a >= b) && depths[0] > depths[3] && depths[3] > 0 && depths[4] == 0,
        "{depths:?}"
    );
    // It drifts against the hill, but not in front of the tunnel.
    assert!(at(&sim, 0, 5) > 16 && at(&sim, 0, 0) <= 16, "{} {}", at(&sim, 0, 5), at(&sim, 0, 0));
    snow(&mut sim, -40.0);
    assert_eq!([0, 1, 2, 3].map(|x| at(&sim, x, 0)), [0; 4]);
}

#[test]
fn doors_keep_snow_out() {
    for open in [false, true] {
        let (mut sim, middle) = flat();
        hold_weather(&mut sim);
        house(&mut sim, middle, Block::SpruceLog);
        let door = middle - IVec3::X * 3;
        let blocks = if open { [Block::OpenDoor, Block::OpenDoorTop] } else { [Block::Door, Block::DoorTop] };
        sim.world.set(door, blocks[0]);
        sim.world.set(door + IVec3::Y, blocks[1]);
        snow(&mut sim, 4.0);
        let lying = [1, 2].map(|x| depth(&sim, door + IVec3::X * x));
        // It may not get farther than that.
        assert!((lying[0] > 0) == open && lying[1] <= lying[0], "{lying:?}");
        // What blew in melts even once it's closed.
        sim.world.set(door, Block::Door);
        sim.world.set(door + IVec3::Y, Block::DoorTop);
        snow(&mut sim, -40.0);
        assert_eq!([1, 2].map(|x| depth(&sim, door + IVec3::X * x)), [0; 2]);
    }
}

/// Snow at the edge of a chunk also changes how the next one looks.
#[test]
fn snow_at_edges_is_logged_there() {
    let (mut sim, _) = flat();
    let chunk = sim.player.pos.floor().as_ivec3().div_euclid(IVec3::splat(16)) * 16;
    let logged = |sim: &Sim, from: usize| {
        let inside = |c: &&taiga_sim::world::Change| c.at.x == chunk.x && c.at.z.div_euclid(16) * 16 == chunk.z;
        sim.world.log()[from..].iter().filter(inside).count()
    };
    let before = sim.world.log().len();
    sim.world.add_snow(2.0);
    assert!(logged(&sim, before) > 0);
    // Not if nothing changes.
    sim.world.add_snow(-40.0);
    let before = sim.world.log().len();
    sim.world.add_snow(-1.0);
    assert_eq!(logged(&sim, before), 0);
}

/// Cells with less than a block of snow that has nothing right under it.
fn floating(sim: &Sim, middle: IVec3) -> Vec<IVec3> {
    let column = |x| (-10..=10).flat_map(move |z| (0..12).map(move |y| IVec3::new(x, y, z)));
    let cells = (-10..=10).flat_map(column).map(|p| middle + p);
    let floats = |p: &IVec3| {
        let below = *p - IVec3::Y;
        let carried = match sim.world.snow_at(below) {
            Some((layers, _)) => layers == 8,
            None => sim.world.at(below).unwrap().is_solid(),
        };
        sim.world.at(*p).unwrap().is_thin_snow() && !carried
    };
    cells.filter(floats).collect()
}

#[test]
fn snow_falls_when_what_is_under_it_goes() {
    let (mut sim, middle) = flat();
    hold_weather(&mut sim);
    let p = middle + IVec3::new(5, 0, 5);
    // A layer is shoveled from under others.
    sim.world.set(p, Block::of_snow(7, false));
    sim.world.set(p + IVec3::Y, Block::of_snow(3, false));
    run(&mut sim, 2);
    let at = |sim: &Sim, p: IVec3| sim.world.snow_at(p).map_or(0, |s| s.0);
    assert_eq!((at(&sim, p), at(&sim, p + IVec3::Y)), (8, 2));
    // What it's on is taken away, but for something to either side.
    let p = middle + IVec3::new(-5, 4, 5);
    let before = floating(&sim, middle);
    assert!(before.is_empty(), "{before:?}");
    sim.world.set(p, Block::Planks);
    sim.world.set(p + IVec3::Y, Block::of_snow(2, true));
    run(&mut sim, 2);
    assert_eq!(at(&sim, p + IVec3::Y), 2);
    sim.world.set(p, Block::Air);
    run(&mut sim, 2);
    assert_eq!(at(&sim, p + IVec3::Y), 0);
    assert!(depth(&sim, p.with_y(middle.y)) >= 2);
}

/// Snow that was shoveled at, under the eaves, where it doesn't melt from the sky.
#[test]
fn snow_under_eaves_melts_from_the_top() {
    let (mut sim, middle) = flat();
    hold_weather(&mut sim);
    house(&mut sim, middle, Block::Planks);
    for z in -3..=3 {
        sim.world.set(middle + IVec3::new(4, 3, z), Block::Planks);
        let p = middle + IVec3::new(4, 0, z);
        sim.world.set(p, Block::of_snow(1 + (z + 3) as u8, false));
        sim.world.set(p + IVec3::Y, Block::of_snow(3, false));
    }
    for _ in 0..12 {
        sim.world.add_snow(-1.0);
        assert_eq!(floating(&sim, middle), []);
    }
    for z in -3..=3 {
        assert_eq!(depth(&sim, middle + IVec3::new(4, 0, z)), 0, "{z}");
    }
}

/// As in worlds in which some was left floating.
#[test]
fn floating_snow_in_a_save_falls() {
    let (mut sim, middle) = flat();
    let p = middle + IVec3::new(5, 2, 5);
    let mut save = sim.save();
    let pos = ChunkPos::of_block(p.x, p.z);
    save.chunks.get_mut(&(pos.x, pos.z)).unwrap().set_block(p, "3 snow layers");
    sim = common::load(&save, 4).unwrap();
    settle(&mut sim);
    assert_eq!(sim.world.at(p), Some(Block::of_snow(3, false)));
    run(&mut sim, 1900);
    assert_eq!(floating(&sim, middle), []);
}

/// A time when it snows hard for minutes.
fn storm(sim: &mut Sim) {
    let snows = |time: f64| {
        (0..20).all(|i| {
            let here = Weather::new(sim.world.seed(), time + f64::from(i) * 15.0).at(sim.player.pos);
            here.snowfall > 0.5 && here.temperature < -2.0
        })
    };
    let times = (0..4000).map(|i| WINTER + f64::from(i % 160) * 60.0 + f64::from(i / 160) * YEAR);
    sim.time = times.into_iter().find(|&time| snows(time)).expect("there's a storm at some time");
}

/// Loading doesn't have snow fall on the same columns again and again.
#[test]
fn snow_is_as_even_in_a_world_that_is_loaded_often() {
    let rough = |reload: bool| {
        let (mut sim, middle) = flat();
        storm(&mut sim);
        for _ in 0..12 {
            while sim.snowfall() < 0.5 {
                sim.time += 10.0;
            }
            run(&mut sim, 60 * 70);
            if reload {
                sim = common::load(&sim.save(), 4).unwrap();
                sim.animals.spawning = false;
                sim.collapses = false;
                sim.flows = false;
                settle(&mut sim);
            }
        }
        let columns = || (-10..10).flat_map(|x| (-10..10).map(move |z| middle + IVec3::new(x, 0, z)));
        columns().filter(|&p| depth(&sim, p).abs_diff(depth(&sim, p + IVec3::X)) >= 3).count()
    };
    let (kept, reloaded) = (rough(false), rough(true));
    assert!(reloaded <= kept + 8, "{reloaded}, not {kept}");
}

/// They look like any other snow, so building there doesn't pick them.
#[test]
fn plants_deep_in_snow_are_built_over() {
    for (layers, plant) in [4.0, 9.0].into_iter().flat_map(|l| [Block::Sedge, Block::Pebbles].map(|b| (l, b))) {
        let (mut sim, middle) = flat();
        let p = middle - IVec3::Z * 2;
        sim.world.set(p, plant);
        snow(&mut sim, layers);
        let buried = sim.world.buried(p);
        assert_eq!(buried == 8, layers > 8.0, "{buried}");
        // Dig out all around it.
        for (x, y, z) in (-3..=3).flat_map(|x| (0..3).flat_map(move |y| (-3..=3).map(move |z| (x, y, z)))) {
            let cell = middle + IVec3::new(x, y, z);
            if cell != p {
                sim.world.set(cell, Block::Air);
            }
        }
        sim.player.pos = Point::from(middle.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
        sim.player.previous_pos = sim.player.pos;
        let to = (p.as_vec3() + Vec3::new(0.5, 0.2, 0.9) - sim.player.eye(1.0)).normalize();
        (sim.player.yaw, sim.player.pitch) = (0.0, to.y.asin());
        assert_eq!(sim.target().unwrap().pos, p);
        sim.inventory.add(Item::Block(Block::Planks), 1);
        assert_eq!(sim.placing().is_empty(), buried < 8);
        sim.tick(&Input { use_held: true, ..Default::default() });
        assert_eq!(sim.world.at(p) == Some(Block::Planks), buried == 8, "{plant:?}");
        assert_eq!(sim.inventory.count(Item::Block(Block::Planks)), u32::from(buried < 8));
    }
}

/// It's the same for snow that falls while the player is there and while they're away, with the highest roof in a chunk over
/// the clouds or not.
#[test]
fn no_snow_lands_over_the_clouds() {
    let (mut sim, middle) = flat();
    let clouds = CLOUDS.start as i32;
    // The tops of some are just under the clouds, and of others just over them.
    let heights = [clouds - 9, clouds - 1, clouds, clouds + 9];
    let roofs: Vec<(i32, Vec<IVec3>)> = (0..)
        .zip(heights)
        .map(|(i, y)| {
            let corner = IVec3::new(middle.x - 12 + i * 6, y, middle.z - 12);
            (y, (0..4 * 24).map(|i| corner + IVec3::new(i % 4, 0, i / 4)).collect())
        })
        .collect();
    for &p in roofs.iter().flat_map(|(_, roof)| roof) {
        sim.world.set(p, Block::Planks);
    }
    let check = |sim: &Sim, when: &str| {
        for (y, roof) in &roofs {
            let layers: u32 = roof.iter().map(|&p| depth(sim, p + IVec3::Y)).sum();
            assert_eq!(layers > 0, *y < clouds, "{when}, at {y}: {layers}");
        }
    };
    storm(&mut sim);
    let start = sim.player.pos;
    run(&mut sim, 60 * 60 * 5);
    check(&sim, "there");

    sim.world.add_snow(-40.0);
    sim.player.pos = start;
    go_away_and_back(&mut sim, 2.0 * DAY);
    check(&sim, "away");
}

fn go_away_and_back(sim: &mut Sim, seconds: f64) {
    let start = sim.player.pos;
    sim.player.pos = start + Vec3::X * 400.0 + Vec3::Y * 60.0;
    settle(sim);
    sim.vitals = Default::default();
    sim.time += seconds;
    sim.player.pos = start;
    sim.player.velocity = Vec3::ZERO;
    settle(sim);
}

/// How deep it is on the highest solid block of each column around the middle.
fn depths(sim: &Sim, middle: IVec3, reach: i32) -> Vec<(i32, i32, i32, i32)> {
    let columns = (-reach..=reach).flat_map(|x| (-reach..=reach).map(move |z| (x, z)));
    let is_ground = |p: IVec3| sim.world.at(p).is_some_and(|b| b.is_solid() && !b.is_snow());
    let all = columns.map(|(x, z)| {
        let ground = (-8..40).rev().find(|&y| is_ground(middle + IVec3::new(x, y, z))).unwrap();
        (x, z, ground, depth(sim, middle + IVec3::new(x, ground + 1, z)) as i32)
    });
    all.collect()
}

/// As much as off a roof, whatever it's made of and however it got there.
#[test]
fn steep_hills_shed() {
    let shapes: Vec<_> = [Block::Dirt, Block::Stone, Block::Planks, Block::SpruceLog]
        .into_iter()
        .map(|block| {
            let (mut sim, middle) = flat();
            for (x, z) in (-5i32..=5).flat_map(|x| (-12..=12).map(move |z| (x, z))) {
                (0..6 - x.abs()).for_each(|y| sim.world.set(middle + IVec3::new(x, y, z), block));
            }
            snow(&mut sim, 8.0);
            let at = |x: i32| depth(&sim, middle + IVec3::new(x, (6 - x.abs()).max(0), 0));
            (-9..=9).map(at).collect::<Vec<_>>()
        })
        .collect();
    for depths in &shapes {
        assert_eq!(depths, &shapes[0]);
        // The top is bare, and it piles up at the foot.
        assert!(depths[8..=10].iter().all(|&d| d <= 2), "{depths:?}");
        assert!(depths[..5].iter().chain(&depths[14..]).sum::<u32>() > 10 * 8 + 10, "{depths:?}");
    }
}

/// None is lost, floats or makes towers.
#[test]
fn all_that_slides_lands_below() {
    let total = |steep: bool| {
        let (mut sim, middle) = flat();
        hold_weather(&mut sim);
        for (x, z) in (-3i32..=3).flat_map(|x| (-3i32..=3).map(move |z| (x, z))) {
            let high = if steep { 2 * (4 - x.abs().max(z.abs())) } else { 0 };
            (0..high).for_each(|y| sim.world.set(middle + IVec3::new(x, y, z), Block::Stone));
        }
        snow(&mut sim, 0.0);
        sim.world.add_snow(6.0);
        let depths = depths(&sim, middle, 11);
        for &(x, z, ground, deep) in &depths {
            let near = |dx: i32, dz: i32| depths.iter().find(|d| (d.0, d.1) == (x + dx, z + dz));
            let beside: Vec<_> =
                [(1, 0), (-1, 0), (0, 1), (0, -1)].into_iter().filter_map(|(x, z)| near(x, z)).collect();
            let level = beside.iter().filter(|d| d.2 == ground).map(|d| d.3).max();
            assert!(level.is_none_or(|l| deep <= l + 5), "a tower at {x} {z}: {deep}");
        }
        assert!(floating(&sim, middle).is_empty());
        depths.iter().map(|d| d.3).sum::<i32>()
    };
    let (flat, steep) = (total(false), total(true));
    // It drifts against what's steep too.
    assert!(steep >= flat, "{flat} {steep}");
}

#[test]
fn no_towers_on_what_is_narrow() {
    for block in [Block::Stone, Block::Planks, Block::SpruceLog, Block::Crate] {
        let (mut sim, middle) = flat();
        (0..3).for_each(|y| sim.world.set(middle + IVec3::new(5, y, 5), block));
        for z in -6..=0 {
            (0..3).for_each(|y| sim.world.set(middle + IVec3::new(-6, y, z), block));
        }
        // A chimney.
        let chimney = middle + IVec3::new(5, 0, -5);
        let around = (-1..=1).flat_map(|x| (-1..=1).map(move |z| IVec3::new(x, 0, z))).filter(|&p| p != IVec3::ZERO);
        for side in around.clone() {
            (0..4).for_each(|y| sim.world.set(chimney + side + IVec3::Y * y, block));
        }
        snow(&mut sim, 8.0);
        assert!(around.clone().all(|side| depth(&sim, chimney + side + IVec3::Y * 4) <= 2), "{block:?}");
        let (post, wall) = (middle + IVec3::new(5, 3, 5), middle + IVec3::new(-6, 3, -3));
        assert!(depth(&sim, post) <= 2 && depth(&sim, wall) <= 2, "{block:?}");
        let open = depth(&sim, middle + IVec3::new(8, 0, -8));
        for side in [IVec3::X, -IVec3::X, IVec3::Z, -IVec3::Z] {
            let beside = depth(&sim, (post + side).with_y(middle.y));
            assert!(beside <= open + 6, "{block:?} {side}: {beside} {open}");
        }
    }
}

/// Chunks get what fell while the player was away one by one, but that doesn't show where one ends, wherever on a roof
/// that is.
#[test]
fn roofs_across_chunks_shed_what_fell_while_the_player_was_away() {
    const HALF: i32 = 7;
    let stairs =
        |up: IVec3| *Block::ALL.iter().find(|b| b.has_step() && b.stairs().is_some_and(|s| s.way == up)).unwrap();
    for off in (0..SIZE).step_by(2) {
        let (mut sim, middle) = flat();
        let border = (middle.x + SIZE / 2).div_euclid(SIZE) * SIZE;
        let within = middle.z.div_euclid(SIZE) * SIZE + SIZE / 2;
        let ridge = IVec3::new(border + off - SIZE / 2, middle.y + 9 + HALF, within);
        // Saplings would grow up against the house.
        sim.clear_trees(ridge.x, ridge.z, 16);
        flatten(&mut sim, ridge.with_y(middle.y));
        let mut roof = Vec::new();
        for (down, z) in (-HALF..=HALF).flat_map(|x| (-4i32..=4).map(move |z| (x, z))) {
            let p = ridge + IVec3::new(down, -down.abs(), z);
            sim.world.set(p, if down == 0 { Block::Planks } else { stairs(-IVec3::X * down.signum()) });
            // Walls, with eaves over them.
            if down.abs().max(z.abs() + HALF - 4) == HALF - 1 {
                (middle.y..p.y).for_each(|y| sim.world.set(p.with_y(y), Block::Planks));
            }
            roof.push(p);
        }
        sim.time = WINTER;
        go_away_and_back(&mut sim, 5.0 * DAY);
        let on = |p: &IVec3| u32::from(sim.world.buried(*p).saturating_sub(4)) + depth(&sim, *p + IVec3::Y);
        let deep: Vec<_> = roof.iter().map(|p| (*p - ridge, on(p))).filter(|d| d.1 > 2).collect();
        assert!(deep.is_empty(), "{off}: {deep:?}");
        assert!(roof.iter().any(|p| on(p) > 0));
    }
}

/// It's always cold enough there, so it has to snow all year.
#[test]
fn the_far_north_is_always_white() {
    for (seed, day) in (0..3).flat_map(|seed| [0.5, 4.0, 8.0, 16.0].map(|day| (seed, day))) {
        let past = Past::new(seed, YEAR + day * DAY);
        for x in 0..8 {
            let cover = past.cover(Vec3::new(x as f32 * 4000.0, 70.0, -8000.0));
            assert!(cover > 1.0, "{seed} {day} {x}: {cover}");
        }
    }
}
