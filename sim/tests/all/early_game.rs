//! From nothing to logs: sticks, fiber, and a hatchet that wears out.

use crate::common::{self, fetch};
use glam::{IVec3, Vec3};
use taiga_sim::climate::WINTER;
use taiga_sim::{Block, ChunkPos, DAY, Input, Inventory, Item, Point, RECIPES, Sim};

const RADIUS: i32 = 4;
const DIG: Input = Input { dig: true, ..IDLE };
const USE: Input = Input { use_held: true, ..IDLE };
const IDLE: Input =
    Input { walk: glam::Vec2::ZERO, jump: false, run: false, crouch: false, dig: false, use_held: false, flies: 0.0 };

fn start() -> Sim {
    let mut sim = common::new(RADIUS);
    sim.animals.spawning = false;
    sim.collapses = false;
    run(&mut sim, 1, &IDLE);
    while !sim.world.is_settled() {
        run(&mut sim, 1, &IDLE);
    }
    run(&mut sim, 60, &IDLE);
    sim
}

fn run(sim: &mut Sim, ticks: u32, input: &Input) {
    for _ in 0..ticks {
        (sim.vitals.warmth, sim.vitals.food) = (100.0, 100.0);
        sim.tick(input);
    }
}

/// Everywhere near the player that a block is.
fn find(sim: &Sim, is: impl Fn(Block) -> bool) -> Vec<IVec3> {
    let mut all = Vec::new();
    for pos in ChunkPos::containing(sim.player.pos).within(RADIUS - 1) {
        let chunk = sim.world.chunk(pos).unwrap();
        for (x, z) in (0..16).flat_map(|x| (0..16).map(move |z| (x, z))) {
            all.extend(
                (0..512).filter(|&y| is(chunk.get(x, y, z))).map(|y| IVec3::new(pos.x * 16 + x, y, pos.z * 16 + z)),
            );
        }
    }
    all
}

/// Stand right next to a block, on a platform, with nothing in between. Returns where the feet are.
fn stand_next_to(sim: &mut Sim, p: IVec3) -> IVec3 {
    let feet = p + IVec3::X * 2;
    for x in -1..=1 {
        sim.world.set(feet + IVec3::new(x, -1, 0), Block::Dirt);
        for y in 0..3 {
            if x < 1 {
                sim.world.set(feet + IVec3::new(x, y, 0), Block::Air);
            }
        }
    }
    sim.player.pos = Point::from(feet.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
    run(sim, 30, &IDLE);
    sim.player.look_at(p.as_vec3() + 0.5);
    feet
}

fn flat(sim: &mut Sim) -> IVec3 {
    let middle = sim.player.pos.floor().as_ivec3();
    common::level(sim, middle, 6, -3..20, Block::Dirt);
    run(sim, 60, &IDLE);
    middle
}

fn recipe(item: Item) -> &'static taiga_sim::item::Recipe {
    RECIPES.iter().find(|r| r.makes.0 == item).unwrap()
}

#[test]
fn stone_and_gravel_break_into_rocks_for_good() {
    for (block, rocks) in [(Block::Stone, 4), (Block::Slate, 4), (Block::Gravel, 1)] {
        let block = Item::Block(block);
        let recipe = RECIPES
            .iter()
            .find(|r| r.makes.0 == Item::Rock && matches!(r.needs, [(need, 1)] if need.items().contains(&block)))
            .unwrap();
        let mut inventory = Inventory::default();
        inventory.add(block, 1);
        assert!(inventory.craft(recipe));
        assert_eq!((inventory.count(block), inventory.count(Item::Rock)), (0, rocks));
        assert!(RECIPES.iter().all(|r| r.makes.0 != block));
    }
}

/// Look at what's in a cell, which may have gaps.
fn look_into(sim: &mut Sim, p: IVec3) {
    for i in 0..256 {
        sim.player.look_at(p.as_vec3() + Vec3::new((i % 16) as f32 + 0.5, 0.5, (i / 16) as f32 + 0.5) / 16.0);
        if sim.target().is_some_and(|t| t.pos == p) {
            return;
        }
    }
    panic!("can't look at {:?}", sim.world.at(p));
}

#[test]
fn keeps_digging_after_picking_up_rocks() {
    let mut sim = start();
    let middle = flat(&mut sim);
    let row = [Block::TallGrass3, Block::Pebbles, Block::TallGrass3, Block::Sticks, Block::Shrub];
    let cells: Vec<_> = (0..).zip(row).map(|(i, block)| (middle + IVec3::new(1, 0, i - 2), block)).collect();
    for &(p, block) in &cells {
        sim.world.set(p, block);
    }
    // Without ever letting go.
    for &(p, block) in &cells {
        look_into(&mut sim, p);
        run(&mut sim, 10, &DIG);
        let left = if block == Block::Shrub { Block::ShrubStubble } else { Block::Air };
        assert_eq!(sim.world.at(p), Some(left), "{block:?}");
        sim.world.set(p, Block::Air);
    }
    let ground = middle + IVec3::X - IVec3::Y;
    sim.player.look_at(ground.as_vec3() + Vec3::new(0.5, 1.0, 0.5));
    assert_eq!(sim.target().unwrap().pos, ground);
    run(&mut sim, 120, &DIG);
    assert_eq!(sim.world.at(ground), Some(Block::Air));
}

#[test]
fn from_nothing_to_logs() {
    let mut sim = start();
    let middle = flat(&mut sim);
    // What bare hands gather.
    for (block, times) in [(Block::Sticks, 1), (Block::Pebbles, 1), (Block::TallGrass3, 3)] {
        for _ in 0..times {
            let p = middle + IVec3::X;
            sim.world.set(p, block);
            look_into(&mut sim, p);
            run(&mut sim, 10, &DIG);
            assert_ne!(sim.world.at(p), Some(block));
            run(&mut sim, 1, &IDLE);
        }
    }
    fetch(&mut sim);
    assert!(sim.inventory.craft(recipe(Item::Hatchet)), "{:?}", sim.inventory);

    let trunk = find(&sim, Block::is_log);
    let log = *trunk.iter().find(|&&p| sim.world.at(p - IVec3::Y).is_some_and(|b| !b.is_log())).unwrap() + IVec3::Y;
    let of_tree = trunk.iter().filter(|p| (p.x, p.z) == (log.x, log.z)).count() as u32;
    let others = trunk.len() as u32 - of_tree;
    stand_next_to(&mut sim, log);
    let kind = Item::Block(sim.world.at(log).unwrap());
    assert_eq!(sim.target().unwrap().pos, log);

    assert!(sim.inventory.take(Item::Hatchet, 1));
    run(&mut sim, 60 * 60, &DIG);
    assert_eq!((sim.inventory.count(kind), sim.hands.needs), (0, Some(Item::Hatchet)));

    sim.inventory.add(Item::Hatchet, 1);
    sim.collapses = true;
    while sim.world.at(log).is_some_and(Block::is_log) {
        run(&mut sim, 1, &DIG);
    }
    run(&mut sim, 60 * 5, &IDLE);
    fetch(&mut sim);
    assert_eq!(sim.inventory.count(kind), of_tree - 1, "all but the stump");
    let left = find(&sim, Block::is_log).iter().filter(|p| (p.x, p.z) == (log.x, log.z)).count();
    assert_eq!(left, 1);
    assert!(others > 0 && find(&sim, Block::is_log).len() > 100, "the others still stand");
    assert!(sim.inventory.condition(Item::Hatchet).unwrap() < 1.0);
}

#[test]
fn a_felled_tree_leaves_the_others_alone() {
    let mut sim = start();
    let logs = find(&sim, Block::is_log);
    let log = logs[10];
    // A leaf that was built with.
    let built = log + IVec3::Z;
    sim.world.set(built, Block::SpruceLeaves);
    stand_next_to(&mut sim, log);
    sim.inventory.add(Item::Hatchet, 1);
    let before = find(&sim, Block::is_leaves).len();
    run(&mut sim, 60 * 9, &DIG);
    let after = find(&sim, Block::is_leaves).len();
    assert_eq!(sim.world.at(built), Some(Block::SpruceLeaves));
    assert!((1..200).contains(&(before - after)), "{before} {after}");
}

#[test]
fn tools_wear_out() {
    let mut inventory = Inventory::default();
    inventory.add(Item::Shovel, 2);
    let durability = Item::Shovel.durability().unwrap();
    assert_eq!((inventory.condition(Item::Shovel), inventory.condition(Item::Stick)), (Some(1.0), None));
    inventory.wear(Item::Shovel, durability / 2);
    assert_eq!((inventory.condition(Item::Shovel), inventory.count(Item::Shovel)), (Some(0.5), 2));
    // The other has its own wear.
    inventory.select(1);
    assert_eq!(inventory.condition(Item::Shovel), Some(1.0));
    inventory.select(0);
    inventory.wear(Item::Shovel, durability);
    assert_eq!((inventory.condition(Item::Shovel), inventory.count(Item::Shovel)), (Some(1.0), 1));
    inventory.wear(Item::Shovel, durability);
    assert_eq!(inventory.count(Item::Shovel), 0);

    let mut sim = start();
    sim.inventory.add(Item::Hatchet, 1);
    sim.inventory.wear(Item::Hatchet, 9);
    let save = sim.save();
    let loaded = common::load(&save, 1).unwrap().inventory;
    assert_eq!(loaded.condition(Item::Hatchet), sim.inventory.condition(Item::Hatchet));
}

/// Sticks that fall in a while, with none lying about before.
fn fallen(sim: &mut Sim, seconds: u32) -> Vec<IVec3> {
    for p in find(sim, |b| b == Block::Sticks) {
        sim.world.set(p, Block::Air);
    }
    run(sim, 60 * seconds, &IDLE);
    find(sim, |b| b == Block::Sticks)
}

#[test]
fn sticks_keep_falling() {
    let mut sim = start();
    let sticks = fallen(&mut sim, 300);
    assert!(sticks.len() > 4, "{}", sticks.len());
    for p in sticks {
        let sky = (p.y + 1..512).any(|y| sim.world.block(p.x, y, p.z).unwrap().is_leaves());
        assert!(sky && sim.world.at(p - IVec3::Y).unwrap().is_solid());
    }
}

#[test]
fn snow_buries_sticks_but_a_few_fall_on_it() {
    let mut sim = start();
    let before = find(&sim, |b| b == Block::Sticks).len();
    sim.time = WINTER;
    sim.world.add_snow(5.0);
    run(&mut sim, 200, &IDLE);
    let after = find(&sim, |b| b == Block::Sticks).len();
    assert!(after < before / 2, "{before} {after}");

    let fell = fallen(&mut sim, 240);
    assert!(fell.iter().any(|&p| sim.world.at(p - IVec3::Y).unwrap().is_snow()), "{}", fell.len());
}

#[test]
fn sticks_lie_on_snow() {
    let mut sim = start();
    flat(&mut sim);
    sim.world.add_snow(3.0);
    run(&mut sim, 60, &IDLE);
    let p = sim.player.pos.floor().as_ivec3() + IVec3::X * 2;
    assert!(sim.world.at(p).unwrap().is_thin_snow());
    let sticks = p + IVec3::Y;
    let lay = |sim: &mut Sim| sim.world.set(sticks, Block::Sticks);

    // They can be picked up from where they're seen.
    lay(&mut sim);
    let height = sim.world.at(p).unwrap().height();
    let hit = (0..256).find(|i| {
        let cell = Vec3::new((i % 16) as f32 + 0.5, 0.5, (i / 16) as f32 + 0.5) / 16.0;
        sim.player.look_at(p.as_vec3() + Vec3::Y * height + cell);
        sim.target().unwrap().pos == sticks
    });
    assert!(hit.is_some());
    run(&mut sim, 1, &USE);
    assert_eq!((sim.world.at(sticks), sim.inventory.count(Item::Stick)), (Some(Block::Air), 2));

    // They come down as it melts.
    lay(&mut sim);
    sim.world.add_snow(-40.0);
    run(&mut sim, 60, &IDLE);
    assert_eq!((sim.world.at(sticks), sim.world.at(p)), (Some(Block::Air), Some(Block::Sticks)));

    // More snow buries them.
    sim.world.add_snow(2.0);
    run(&mut sim, 60, &IDLE);
    assert!(sim.world.at(p).unwrap().is_snow());
    lay(&mut sim);
    sim.world.add_snow(2.0);
    run(&mut sim, 60, &IDLE);
    assert_eq!(sim.world.at(sticks), Some(Block::Air));
}

/// Everywhere that a rock or stick was put.
fn put_down(sim: &Sim) -> Vec<(IVec3, Block)> {
    [Block::LoneRock, Block::LoneStick]
        .into_iter()
        .flat_map(|b| find(sim, |c| c == b).into_iter().map(move |p| (p, b)))
        .collect()
}

#[test]
fn rocks_and_sticks_are_put_back_on_the_ground() {
    let kinds = [(Item::Rock, Block::LoneRock, Block::Pebbles), (Item::Stick, Block::LoneStick, Block::Sticks)];
    for (item, block, pair) in kinds {
        let mut sim = start();
        flat(&mut sim);
        let p = sim.player.pos.floor().as_ivec3() + IVec3::X * 2;
        sim.inventory.add(item, 3);
        sim.player.look_at((p - IVec3::Y).as_vec3() + Vec3::new(0.5, 1.0, 0.5));

        // One for each press, however long it is.
        run(&mut sim, 60, &USE);
        run(&mut sim, 1, &IDLE);
        assert_eq!((put_down(&sim), sim.inventory.count(item)), (vec![(p, block)], 2));
        let mut sim = common::load(&sim.save(), RADIUS).unwrap();
        (sim.animals.spawning, sim.collapses) = (false, false);
        run(&mut sim, 1, &IDLE);
        while !sim.world.is_settled() {
            run(&mut sim, 1, &IDLE);
        }
        assert_eq!((put_down(&sim), sim.inventory.count(item)), (vec![(p, block)], 2));
        // Another makes it like those found in the wild, and both are picked up at once.
        look_into(&mut sim, p);
        run(&mut sim, 1, &USE);
        run(&mut sim, 1, &IDLE);
        assert_eq!((sim.world.at(p), sim.inventory.count(item)), (Some(pair), 1));
        look_into(&mut sim, p);
        run(&mut sim, 1, &USE);
        run(&mut sim, 1, &IDLE);
        assert_eq!((sim.world.at(p), sim.inventory.count(item)), (Some(Block::Air), 3));
        // So is a single one, by digging.
        sim.world.set(p, block);
        look_into(&mut sim, p);
        run(&mut sim, 1, &DIG);
        run(&mut sim, 1, &IDLE);
        assert_eq!((sim.world.at(p), sim.inventory.count(item)), (Some(Block::Air), 4));
        sim.inventory.take(item, 1);

        // On snow, it lies on top.
        sim.world.add_snow(3.0);
        run(&mut sim, 60, &IDLE);
        assert!(sim.world.at(p).unwrap().is_thin_snow());
        sim.player.look_at(p.as_vec3() + Vec3::new(0.5, 0.1, 0.5));
        run(&mut sim, 1, &USE);
        run(&mut sim, 1, &IDLE);
        assert_eq!((put_down(&sim), sim.inventory.count(item)), (vec![(p + IVec3::Y, block)], 2));
        // More of it buries it, until it melts.
        sim.world.add_snow(2.0);
        run(&mut sim, 60, &IDLE);
        assert_eq!(put_down(&sim), [(p, block)]);
        assert!(sim.world.buried(p) > 3, "{}", sim.world.buried(p));
        sim.world.add_snow(-40.0);
        run(&mut sim, 60, &IDLE);
        assert_eq!((put_down(&sim), sim.world.buried(p)), (vec![(p, block)], 0));

        // It comes down with the ground, and floats up from water as an item.
        sim.world.set(p - IVec3::Y, Block::Air);
        assert_eq!(put_down(&sim), [(p - IVec3::Y, block)]);
        sim.world.set(p - IVec3::Y * 2, Block::Water);
        run(&mut sim, 1, &IDLE);
        let dropped: u32 = sim.drops.iter().filter(|d| d.item == item).map(|d| d.batch.count).sum();
        assert_eq!((put_down(&sim), dropped), (vec![], 1));
    }
}

#[test]
fn dead_grass_gives_a_little_fiber() {
    let mut sim = start();
    sim.world.add_snow(3.0);
    run(&mut sim, 200, &IDLE);
    let grass = find(&sim, |b| b.snowy_grass().is_some());
    for p in grass.into_iter().take(50) {
        stand_next_to(&mut sim, p);
        run(&mut sim, 20, &DIG);
        run(&mut sim, 1, &IDLE);
    }
    fetch(&mut sim);
    let fiber = sim.inventory.count(Item::Fiber);
    assert!((3..40).contains(&fiber), "{fiber}");
}

/// What ten of a plant give, each in its own place.
fn ten_give(sim: &mut Sim, middle: IVec3, block: Block) -> Inventory {
    (sim.inventory, sim.drops) = Default::default();
    for (x, z) in (1..=2).flat_map(|x| (-2..=2).map(move |z| (x, z))) {
        let p = middle + IVec3::new(x, 0, z);
        sim.world.set(p, block);
        look_into(sim, p);
        run(sim, 10, &DIG);
        // Nothing, or stubble.
        assert_ne!(sim.world.at(p), Some(block));
        run(sim, 1, &IDLE);
        sim.world.set(p, Block::Air);
    }
    fetch(sim);
    std::mem::take(&mut sim.inventory)
}

#[test]
fn many_plants_give_fiber() {
    let mut sim = start();
    let middle = flat(&mut sim);
    for (block, least, most) in [
        (Block::TallGrass1, 0, 0),
        (Block::TallGrass2, 1, 9),
        (Block::TallGrass3, 10, 10),
        (Block::Fireweed, 10, 10),
        (Block::Sedge, 10, 10),
        (Block::Shrub, 10, 10),
        (Block::WildFlax, 20, 20),
        (Block::RipeBarley, 20, 20),
        (Block::Mushroom, 0, 0),
    ] {
        let fiber = ten_give(&mut sim, middle, block).count(Item::Fiber);
        assert!((least..=most).contains(&fiber), "{block:?} {fiber}");
    }
}

#[test]
fn wild_crops_give_their_seeds() {
    let mut sim = start();
    let middle = flat(&mut sim);
    for (block, seeds) in [
        (Block::WildTurnip, Item::TurnipSeeds),
        (Block::WildCabbage, Item::CabbageSeeds),
        (Block::WildFlax, Item::FlaxSeeds),
    ] {
        assert_eq!(ten_give(&mut sim, middle, block).count(seeds), 10, "{block:?}");
    }
}

/// The first night, without a hatchet.
#[test]
fn a_stick_fire_in_a_hut_of_leaves_lasts_a_night() {
    let mut sim = start();
    sim.time = 18.0 / 24.0 * DAY;
    let feet = sim.player.pos.floor().as_ivec3();
    for (x, y, z) in (-1..4).flat_map(|x| (-1..3).flat_map(move |y| (-1..4).map(move |z| (x, y, z)))) {
        let inside = (0..3).contains(&x) && (0..2).contains(&y) && (0..3).contains(&z);
        let wall = if y < 0 { Block::Dirt } else { Block::SpruceLeaves };
        sim.world.set(feet + IVec3::new(x, y, z), if inside { Block::Air } else { wall });
    }
    let fire = feet + IVec3::new(2, 0, 2);
    sim.world.set(fire, Block::LitCampfire);
    // A hole for the smoke.
    for y in 2..60 {
        sim.world.set(fire + IVec3::Y * y, Block::Air);
    }
    let sticks = 32.0;
    sim.fires.insert(fire, sticks * Item::Stick.fuel().unwrap());
    for _ in 0..(16.0 / 24.0 * DAY * 60.0) as u32 {
        sim.tick(&IDLE);
    }
    assert!(sim.death.is_none(), "{:?}", sim.vitals);
}
