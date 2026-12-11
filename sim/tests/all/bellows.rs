use crate::common;
use glam::{IVec3, Vec3};
use taiga_sim::bellows::BLOWN;
use taiga_sim::{Block, Input, Item, Metal, RECIPES, Sim, Tool};

const COPPER_MELTS: f32 = 1085.0;
const FUEL: f32 = 900.0;

/// A player on flat, open ground, who looks at bellows that are next to a fire. Returns where that is.
fn by_bellows() -> (Sim, IVec3) {
    let mut sim = common::new(4);
    sim.animals.spawning = false;
    sim.collapses = false;
    let feet = sim.player.pos.floor().as_ivec3();
    for (x, z) in (-9..=9).flat_map(|x| (-9..=9).map(move |z| (x, z))) {
        for y in -4..12 {
            sim.world.set(feet + IVec3::new(x, y, z), if y < 0 { Block::Dirt } else { Block::Air });
        }
    }
    sim.player.pos = feet.as_vec3() + Vec3::new(0.5, 0.0, 0.5);
    let bellows = feet + IVec3::X * 2;
    sim.world.set(bellows, Block::Bellows);
    let fire = bellows + IVec3::X;
    sim.world.set(fire, Block::LitCampfire);
    sim.fires.insert(fire, FUEL);
    let to = bellows.as_vec3() + 0.5 - sim.player.eye(1.0);
    (sim.player.yaw, sim.player.pitch) = (to.x.atan2(-to.z), to.normalize().y.asin());
    (sim, fire)
}

/// Clay around the fire and this many blocks past it, but for the bellows.
fn wall_in(sim: &mut Sim, fire: IVec3, size: IVec3) {
    for p in
        (-1..=size.x).flat_map(|x| (-1..=size.y).flat_map(move |y| (-1..=size.z).map(move |z| IVec3::new(x, y, z))))
    {
        let inside = p.cmpge(IVec3::ZERO).all() && p.cmplt(size).all();
        if !inside && p != IVec3::NEG_X {
            sim.world.set(fire + p, Block::Clay);
        }
    }
}

fn pass(sim: &mut Sim, seconds: f32, pump: bool) {
    for _ in 0..(seconds * 60.0) as u32 {
        (sim.vitals.warmth, sim.vitals.food) = (100.0, 100.0);
        sim.tick(&Input { use_held: pump, ..Default::default() });
    }
}

#[test]
fn a_fire_burns_faster_while_they_are_pumped() {
    let (mut sim, fire) = by_bellows();
    let burned = |sim: &mut Sim, seconds: f32, pump: bool| {
        let before = sim.fires[&fire];
        pass(sim, seconds, pump);
        (before - sim.fires[&fire]) / seconds
    };
    assert!((burned(&mut sim, 5.0, false) - 1.0).abs() < 0.01);
    // Whatever is in hand.
    sim.inventory.add(Item::Block(Block::Planks), 5);
    assert!((burned(&mut sim, 10.0, true) - BLOWN).abs() < 0.1);
    assert_eq!((sim.blown(fire), sim.inventory.count(Item::Block(Block::Planks))), (1.0, 5));
    pass(&mut sim, 2.0, false);
    assert!((0.1..0.9).contains(&sim.blown(fire)));
    pass(&mut sim, 3.0, false);
    assert_eq!(sim.blown(fire), 0.0);
    assert!((burned(&mut sim, 5.0, false) - 1.0).abs() < 0.01);
}

#[test]
fn only_a_fire_next_to_them_does() {
    let (mut sim, fire) = by_bellows();
    let far = fire + IVec3::X;
    sim.world.set(far, Block::LitCampfire);
    sim.fires.insert(far, FUEL);
    pass(&mut sim, 5.0, true);
    assert_eq!((sim.blown(fire), sim.blown(far)), (1.0, 0.0));
}

#[test]
fn an_open_fire_is_felt_more_but_melts_nothing() {
    let (mut sim, _) = by_bellows();
    pass(&mut sim, 1.0, false);
    let before = sim.heat.fire_warmth;
    pass(&mut sim, 5.0, true);
    let pumped = sim.heat.fire_warmth;
    assert!((pumped / before - BLOWN).abs() < 0.1, "{before} {pumped}");
    assert!(sim.heat.air() < 60.0, "{}", sim.heat.air());
}

/// Nothing is made to come out like this.
#[test]
fn only_a_small_forge_with_them_melts_copper() {
    let gets = |size: IVec3, pump: bool| {
        let (mut sim, fire) = by_bellows();
        wall_in(&mut sim, fire, size);
        pass(&mut sim, 60.0, pump);
        sim.heat.room_temperature(fire).expect("it's a room")
    };
    let (small, big) = (IVec3::new(2, 1, 1), IVec3::new(4, 3, 4));
    let all = [gets(small, true), gets(small, false), gets(big, true)];
    assert!(all[0] > COPPER_MELTS && all[1] < COPPER_MELTS && all[2] < COPPER_MELTS / 2.0, "{all:?}");
}

const INGOT: Item = Item::Ingot(Metal::Copper);

#[test]
fn copper_melts_in_a_forge_and_cools_into_ingots_for_tools() {
    let (mut sim, fire) = by_bellows();
    wall_in(&mut sim, fire, IVec3::new(2, 1, 1));
    // Thrown in through a hole in the roof.
    let hole = fire + IVec3::new(1, 1, 0);
    sim.world.set(hole, Block::Air);
    let over = hole.as_vec3() + 0.5;
    sim.lay_down(Item::Nugget(Metal::Copper), 2, over);
    sim.lay_down(Item::Block(Block::CopperOre), 1, over);
    sim.lay_down(Item::Rock, 1, over);
    pass(&mut sim, 1.0, false);
    sim.world.set(hole, Block::Clay);
    // Not without the bellows.
    pass(&mut sim, 60.0, false);
    assert!(sim.drops.iter().all(|d| d.item != INGOT));
    pass(&mut sim, 60.0, true);
    let molten = |sim: &Sim| sim.drops.iter().filter(|d| d.is_molten()).map(|d| d.batch.count).sum::<u32>();
    assert_eq!(molten(&sim), 3);
    assert!(sim.drops.iter().any(|d| d.item == Item::Rock && !d.is_molten()));
    // It's too hot to be picked up.
    let outside = sim.player.pos;
    sim.world.set(hole, Block::Air);
    sim.player.pos = hole.as_vec3() + Vec3::new(0.5, 0.0, 0.5);
    sim.tick(&Input::default());
    assert_eq!((molten(&sim), sim.inventory.count(INGOT)), (3, 0));
    sim.player.pos = outside;
    pass(&mut sim, 30.0, false);
    assert_eq!(molten(&sim), 0);
    sim.vitals.health = 100.0;
    sim.player.pos = hole.as_vec3() + Vec3::new(0.5, 0.0, 0.5);
    pass(&mut sim, 1.0, false);
    assert_eq!(sim.inventory.count(INGOT), 3);
    sim.inventory.add(Item::Stick, 2);
    let pick = Item::Tool(Tool::Pick, Metal::Copper);
    let recipe = RECIPES.iter().find(|r| r.makes.0 == pick).expect("there's one");
    assert!(sim.inventory.craft(recipe));
    assert_eq!((sim.inventory.count(pick), sim.inventory.count(INGOT)), (1, 0));
}
