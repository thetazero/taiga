//! Bricks and glass: how they're made, and what they're good for.

use crate::common;
use glam::{IVec3, Vec3};
use taiga_sim::climate::WINTER;
use taiga_sim::{Block, Input, Item, Need, Point, RECIPES, Sim};

/// The player in the corner of a room, 5 by 3 by 5 blocks of air inside, on a winter's day.
fn room(wall: Block) -> (Sim, IVec3) {
    let mut sim = common::new(3);
    sim.animals.spawning = false;
    sim.collapses = false;
    sim.time = WINTER;
    let feet = sim.player.pos.floor().as_ivec3();
    sim.player.pos = Point::from(feet.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
    for (x, y, z) in (-4..=8).flat_map(|x| (-1..=14).flat_map(move |y| (-4..=8).map(move |z| (x, y, z)))) {
        let is_inside = |p: i32| (0..5).contains(&p);
        let is_room = (-1..=5).contains(&x) && (-1..=5).contains(&z) && y <= 3;
        let block = match () {
            _ if y >= 0 && y < 3 && is_inside(x) && is_inside(z) => Block::Air,
            _ if is_room => wall,
            _ if y < 0 => Block::Dirt,
            _ => Block::Air,
        };
        sim.world.set(feet + IVec3::new(x, y, z), block);
    }
    (sim, feet)
}

fn light(sim: &mut Sim, fire: IVec3, fuel: f32) {
    sim.world.set(fire, Block::LitCampfire);
    sim.fires.insert(fire, fuel);
}

fn look_at(sim: &mut Sim, p: IVec3) {
    let to = (p.as_vec3() + Vec3::new(0.5, 0.2, 0.5) - sim.player.eye(1.0)).normalize();
    (sim.player.yaw, sim.player.pitch) = (to.x.atan2(-to.z), to.y.asin());
}

fn pass(sim: &mut Sim, seconds: f32, input: &Input) {
    for _ in 0..(seconds * 60.0) as u32 {
        (sim.vitals.warmth, sim.vitals.food, sim.vitals.health) = (100.0, 100.0, 100.0);
        sim.tick(input);
    }
}

#[test]
fn they_are_made_in_a_fire_with_the_button_held() {
    for (from, to) in
        [(Block::Clay, Block::ClayBricks), (Block::Stone, Block::StoneBricks), (Block::Gravel, Block::Glass)]
    {
        let (mut sim, feet) = room(Block::Planks);
        let fire = feet + IVec3::new(2, 0, 0);
        sim.world.set(fire, Block::Campfire);
        look_at(&mut sim, fire);
        sim.inventory.add(Item::Block(from), 4);
        let held = Input { use_held: true, ..Default::default() };
        let counts = |sim: &Sim| [from, to].map(|b| sim.inventory.count(Item::Block(b)));
        light(&mut sim, fire, 900.0);
        pass(&mut sim, 2.0, &held);
        assert_eq!(counts(&sim), [0, 4], "{from:?}");
        // And can be built with.
        assert!(sim.inventory.take_in_hand(Item::Block(to)));
        pass(&mut sim, 0.1, &Input::default());
        look_at(&mut sim, feet + IVec3::new(0, 0, 2) - IVec3::Y);
        pass(&mut sim, 0.1, &held);
        let built = (-1..=3).any(|z| sim.world.at(feet + IVec3::new(0, 0, z)) == Some(to));
        assert!(built && counts(&sim)[1] < 4, "{to:?}");
    }
}

/// A hearth in a wall of the room, open to it, with a chimney over it. Returns where its fire goes.
fn fireplace(sim: &mut Sim, feet: IVec3, of: Block) -> IVec3 {
    let fire = feet + IVec3::new(5, 0, 2);
    for (x, y, z) in (-1..=1).flat_map(|x| (-1..8).flat_map(move |y| (-1..=1).map(move |z| (x, y, z)))) {
        sim.world.set(fire + IVec3::new(x, y, z), of);
    }
    for y in 0..8 {
        sim.world.set(fire + IVec3::Y * y, Block::Air);
    }
    for y in 0..2 {
        sim.world.set(fire + IVec3::new(-1, y, 0), Block::Air);
    }
    fire
}

#[test]
fn a_hearth_with_a_chimney_is_a_fireplace() {
    // How much warmer than outdoors the room and the back of the hearth are, and that a while after the fire went out.
    let warms = |of: Block| {
        let (mut sim, feet) = room(Block::SpruceLog);
        sim.forced_weather = taiga_sim::Forced::named("overcast");
        let fire = fireplace(&mut sim, feet, of);
        light(&mut sim, fire, 300.0);
        pass(&mut sim, 280.0, &Input::default());
        let room = sim.heat.room_at(feet).expect("it's a room");
        assert!(room.cells.contains(&fire), "the hearth is part of it");
        let (way, gets_out) = room.smoke_way(fire);
        assert!(gets_out && way.iter().all(|p| (p.x, p.z) == (fire.x, fire.z)), "smoke goes up the chimney: {way:?}");
        assert!(room.smoke().next().is_none(), "none of it gets into the room");
        let above_outdoors = |sim: &Sim, p: IVec3| sim.temperature(p) - sim.heat.here.outdoors;
        let (air, back) = (above_outdoors(&sim, feet), above_outdoors(&sim, fire + IVec3::X));
        sim.world.set(fire, Block::Campfire);
        sim.fires.clear();
        pass(&mut sim, 180.0, &Input::default());
        (air, back, above_outdoors(&sim, fire + IVec3::X))
    };
    let (bricks, wood) = (warms(Block::ClayBricks), warms(Block::Planks));
    assert!(bricks.0 > 15.0, "{bricks:?}");
    let kept = |(_, burning, after): (f32, f32, f32)| after / burning;
    assert!(bricks.2 > 8.0 && kept(bricks) > 1.2 * kept(wood), "bricks stay warm: {bricks:?}, planks: {wood:?}");
}

/// Stairs, slabs and walls are made of bricks, hold like them, and come back as they were when they're dug.
#[test]
fn bricks_come_in_shapes() {
    for (whole, shapes) in [
        (Block::ClayBricks, [Block::ClayStairs, Block::ClaySlab, Block::ClayWall]),
        (Block::StoneBricks, [Block::StoneStairs, Block::StoneSlab, Block::StoneWall]),
    ] {
        for shape in shapes {
            let item = Item::Block(shape);
            let recipe = RECIPES.iter().find(|r| r.makes.0 == item).expect("it can be made");
            assert!(recipe.needs.iter().all(|need| need.0 == Need::One(Item::Block(whole))), "{shape:?}");
            assert!(shape.is_bricks() && shape.whole() == whole);
            let (mut sim, feet) = room(Block::Planks);
            let p = feet + IVec3::X * 2;
            sim.inventory.add(item, 1);
            look_at(&mut sim, p - IVec3::Y);
            sim.player.pitch += 0.1;
            pass(&mut sim, 0.1, &Input { use_held: true, ..Default::default() });
            pass(&mut sim, 0.2, &Input::default());
            let placed = (1..=3).map(|x| feet + IVec3::X * x).find(|&p| sim.world.at(p).unwrap().is_bricks());
            let placed = placed.unwrap_or_else(|| panic!("{shape:?} is placed"));
            assert_eq!(sim.world.at(placed), Some(shape.up_to(IVec3::X)));
            assert_eq!(sim.inventory.count(item), 0);
            look_at(&mut sim, placed);
            pass(&mut sim, 8.0, &Input { dig: true, ..Default::default() });
            pass(&mut sim, 2.0, &Input { walk: glam::Vec2::Y * 0.5, ..Default::default() });
            assert_eq!(sim.world.at(placed), Some(Block::Air));
            assert_eq!(sim.inventory.count(item), 1, "{shape:?}");
        }
    }
}

#[test]
fn barley_grows_under_glass() {
    for (roof, grows) in [(Block::Glass, true), (Block::Planks, false)] {
        let (mut sim, feet) = room(roof);
        light(&mut sim, feet + IVec3::new(2, 0, 2), 900.0);
        let soil = feet + IVec3::new(0, -1, 2);
        sim.world.set(soil, Block::Soil);
        sim.inventory.add(Item::Grain, 1);
        look_at(&mut sim, soil + IVec3::Y);
        pass(&mut sim, 0.1, &Input { use_held: true, ..Default::default() });
        pass(&mut sim, 5.0, &Input::default());
        let crop = sim.crops.get(&(soil + IVec3::Y)).expect("it's sown");
        assert_eq!(crop.lit, grows, "{roof:?}");
    }
}

#[test]
fn torches_stay_on_glass() {
    let (mut sim, feet) = room(Block::Glass);
    sim.inventory.add(taiga_sim::TORCH, 1);
    look_at(&mut sim, feet + IVec3::new(0, 1, -1));
    pass(&mut sim, 0.1, &Input { use_held: true, ..Default::default() });
    pass(&mut sim, 1.0, &Input::default());
    assert!(sim.world.at(feet + IVec3::Y).is_some_and(|b| b.torch().is_some_and(|t| t.on == IVec3::NEG_Z)));
}
