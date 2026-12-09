use crate::common;
use glam::{IVec3, Vec3};
use taiga_sim::animals::Kind;
use taiga_sim::{Animal, Block, Input, Sim};

/// Next to a block on flat ground, with room around it. Returns where it is.
fn start(block: Block) -> (Sim, IVec3) {
    let mut sim = common::new(2);
    sim.animals.spawning = false;
    sim.tick(&Input::default());
    let feet = sim.player.pos.floor().as_ivec3();
    for (x, y, z) in (-4..=4).flat_map(|x| (-1..4).flat_map(move |y| (-4..=4).map(move |z| (x, y, z)))) {
        sim.world.set(feet + IVec3::new(x, y, z), if y < 0 { Block::Soil } else { Block::Air });
    }
    let p = feet + IVec3::X * 2;
    sim.world.set(p, block);
    (sim, p)
}

/// What's pointed at, a bit this way from the bottom of the middle of a cell.
fn aim(sim: &mut Sim, p: IVec3, by: Vec3) -> Option<IVec3> {
    let to = p.as_vec3() + Vec3::new(0.5, 0.0, 0.5) + by - sim.player.eye(1.0);
    let to = to.normalize();
    (sim.player.pitch, sim.player.yaw) = (to.y.asin(), to.x.atan2(-to.z));
    sim.target().map(|t| t.pos)
}

#[test]
fn barley_is_as_high_as_it_looks() {
    let stages = [(Block::Barley1, 5.0), (Block::Barley2, 9.0), (Block::Barley3, 14.0), (Block::RipeBarley, 16.0)];
    for (block, pixels) in stages {
        let (mut sim, p) = start(block);
        let top = 0.9 * pixels / 16.0;
        assert_eq!(aim(&mut sim, p, Vec3::Y * (top - 0.05)), Some(p), "{block:?}");
        // Past the far edge of its top.
        assert_ne!(aim(&mut sim, p, Vec3::new(0.45, top + 0.05, 0.0)), Some(p), "{block:?}");
    }
}

#[test]
fn what_is_thin_is_only_pointed_at_where_it_is() {
    for block in [Block::ThinBirchLog, Block::Fence, Block::Mushroom] {
        let (mut sim, p) = start(block);
        assert_eq!(aim(&mut sim, p, Vec3::Y * 0.2), Some(p), "{block:?}");
        assert_ne!(aim(&mut sim, p, Vec3::new(0.0, 0.2, 0.45)), Some(p), "{block:?}");
    }
    // But not only at the bars of what's used.
    for block in [Block::Rack, Block::Gate] {
        let (mut sim, p) = start(block);
        // Across the way it's seen from.
        sim.world.set(p + IVec3::Z, block);
        sim.world.set(p - IVec3::Z, block);
        assert_eq!(aim(&mut sim, p, Vec3::new(0.0, 0.6, 0.2)), Some(p), "{block:?}");
    }
}

#[test]
fn looking_goes_farther_than_reach_and_stops_at_water_and_animals() {
    let (mut sim, p) = start(Block::Air);
    let feet = p - IVec3::X * 2;
    for x in 1..12 {
        sim.world.set(feet + IVec3::new(x, 1, 0), Block::Air);
    }
    let wall = feet + IVec3::new(12, 1, 0);
    sim.world.set(wall, Block::Planks);
    assert_eq!(aim(&mut sim, wall, Vec3::Y * 0.6), None);
    assert_eq!(sim.looked_at(48.0), Some(wall));
    assert_eq!(sim.looked_at(8.0), None);
    let water = feet + IVec3::new(6, 1, 0);
    sim.world.set(water, Block::Water);
    assert_eq!(sim.looked_at(48.0), Some(water));
    let bear = Animal::at(Kind::Bear, feet.as_vec3() + Vec3::new(3.5, 0.5, 0.5));
    sim.animals.all.push(bear);
    assert_eq!(sim.looked_at(48.0), None);
}
