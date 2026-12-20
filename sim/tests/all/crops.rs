//! What's sown on fields, and berry bushes.

use crate::common::{self, click, hold};
use glam::{IVec3, Vec3};
use taiga_sim::animals::Kind;
use taiga_sim::{Animal, Berry, Block, Crop, DAY, Input, Item, Sim, Sown, Stubble};

/// A flat field at noon in late summer. Returns where the player's feet are.
fn field(ground: Block) -> (Sim, IVec3) {
    let mut sim = common::new(2);
    sim.animals.spawning = false;
    sim.collapses = false;
    sim.flows = false;
    sim.time = DAY / 2.0;
    let feet = sim.player.pos.floor().as_ivec3();
    for (x, z) in (-12..=12).flat_map(|x| (-12..=12).map(move |z| (x, z))) {
        for y in 0..24 {
            sim.world.set(feet + IVec3::new(x, y, z), Block::Air);
        }
        sim.world.set(feet + IVec3::new(x, -1, z), ground);
        sim.world.set(feet + IVec3::new(x, -2, z), Block::Dirt);
    }
    (sim, feet)
}

fn run(sim: &mut Sim, seconds: f32) {
    for _ in 0..(seconds * 60.0) as u32 {
        sim.vitals = Default::default();
        sim.tick(&Input::default());
    }
}

/// It takes a while until all chunks were looked at, in seconds.
const LOOKED_AT: f32 = 5.0;

/// Have enough warm days pass for what grows back.
fn grow_back(sim: &mut Sim) {
    sim.world.let_grow(9.0);
    run(sim, LOOKED_AT);
}

#[test]
fn each_crop_is_sown_ripens_and_gives_more_seeds() {
    for (sown, seed, gives) in [
        (Sown::Barley, Item::Grain, Item::Grain),
        (Sown::Turnip, Item::TurnipSeeds, Item::Turnip),
        (Sown::Cabbage, Item::CabbageSeeds, Item::Cabbage),
        (Sown::Flax, Item::FlaxSeeds, Item::Flax),
    ] {
        let (mut sim, feet) = field(Block::Soil);
        let p = feet + IVec3::X * 2;
        sim.inventory.add(seed, 1);
        hold(&mut sim, seed);
        sim.player.look_at(p.as_vec3() + Vec3::new(0.5, -0.02, 0.5));
        click(&mut sim);
        assert_eq!((sim.world.at(p), sim.crops[&p].sown), (Some(sown.stage(0)), sown));
        assert_eq!(sim.inventory.count(seed), 0);
        for stage in 1..=3 {
            sim.crops.get_mut(&p).unwrap().growth.grown = [0.0, 0.3, 0.7, 1.0][stage];
            run(&mut sim, 0.6);
            assert_eq!(sim.world.at(p), Some(sown.stage(stage)));
        }
        assert!(sown.stage(3).is_ripe_crop());
        let loaded = common::load(&sim.save(), 2).unwrap();
        assert_eq!(loaded.crops, sim.crops);
        click(&mut sim);
        assert_eq!(sim.world.at(p), Some(Block::Air));
        assert!(sim.inventory.count(seed) >= 2 && sim.inventory.count(gives) >= 1, "{sown:?}");
        run(&mut sim, 0.6);
        assert!(sim.crops.is_empty());
    }
}

#[test]
fn turnips_are_roasted_and_cabbage_is_salted() {
    let (mut sim, feet) = field(Block::Dirt);
    let fire = feet + IVec3::X * 2;
    sim.world.set(fire, Block::LitCampfire);
    sim.fires.insert(fire, 100.0);
    sim.inventory.add(Item::Turnip, 1);
    sim.player.look_at(fire.as_vec3() + Vec3::new(0.5, 0.1, 0.5));
    click(&mut sim);
    assert_eq!((sim.inventory.count(Item::Turnip), sim.inventory.count(Item::RoastTurnip)), (0, 1));
    assert!(Item::RoastTurnip.food() > Item::Turnip.food());

    sim.inventory.add(Item::Cabbage, 1);
    sim.inventory.add(Item::Salt, 1);
    hold(&mut sim, Item::Salt);
    sim.player.look_at(feet.as_vec3() + Vec3::new(-2.0, 0.0, 0.5));
    click(&mut sim);
    assert_eq!((sim.inventory.count(Item::Cabbage), sim.inventory.count(Item::Sauerkraut)), (0, 1));
    assert!(Item::Sauerkraut.keeps() > Item::Cabbage.keeps());
}

#[test]
fn a_bush_is_dug_up_planted_and_picked_again_and_again() {
    for berry in Berry::ALL {
        let (bare, ripe, berries) = (berry.bush(false), berry.bush(true), Item::Berries(berry));
        let (mut sim, feet) = field(Block::Dirt);
        let p = feet + IVec3::X * 2;
        sim.world.set(p, ripe);
        let middle = p.as_vec3() + Vec3::new(0.5, 0.2, 0.5);
        sim.player.look_at(middle);
        click(&mut sim);
        assert_eq!((sim.world.at(p), sim.inventory.count(berries)), (Some(bare), 3));
        // Until the bush comes out too.
        for _ in 0..60 {
            sim.tick(&Input { dig: true, ..Default::default() });
        }
        assert_eq!(sim.world.at(p), Some(Block::Air));
        assert!(sim.drops.iter().any(|d| d.item == Item::Block(bare)) || sim.inventory.count(Item::Block(bare)) == 1);
        sim.drops.clear();
        sim.inventory = Default::default();

        // It only grows on soil.
        sim.inventory.add(Item::Block(bare), 1);
        sim.world.set(p - IVec3::Y, Block::Stone);
        sim.player.look_at(p.as_vec3() + Vec3::new(0.5, -0.02, 0.5));
        click(&mut sim);
        assert_eq!(sim.world.at(p), Some(Block::Air));
        sim.world.set(p - IVec3::Y, Block::Dirt);
        click(&mut sim);
        assert_eq!((sim.world.at(p), sim.inventory.count(Item::Block(bare))), (Some(bare), 0));
        sim.player.look_at(middle);
        for year in 1..=2 {
            run(&mut sim, 1.0);
            assert_eq!(sim.world.at(p), Some(bare), "it takes a while");
            grow_back(&mut sim);
            assert_eq!(sim.world.at(p), Some(ripe));
            sim = common::load(&sim.save(), 2).unwrap();
            sim.animals.spawning = false;
            click(&mut sim);
            assert_eq!((sim.world.at(p), sim.inventory.count(berries)), (Some(bare), 3 * year));
        }
    }
}

#[test]
fn frost_takes_berries_but_not_the_bush() {
    let (mut sim, feet) = field(Block::Dirt);
    sim.time = 15.0 * DAY;
    let p = feet + IVec3::X * 3;
    sim.world.set(p, Berry::Raspberry.bush(true));
    let mut sim = common::load(&sim.save(), 2).unwrap();
    sim.animals.spawning = false;
    run(&mut sim, LOOKED_AT);
    assert_eq!(sim.world.at(p), Some(Berry::Raspberry.bush(false)));
}

#[test]
fn stubble_grows_back_until_it_is_dug_up_and_can_be_planted() {
    for (stubble, given) in
        [(Stubble::Reeds, Item::Reeds), (Stubble::Shrub, Item::Fiber), (Stubble::Sedge, Item::Fiber)]
    {
        let (cut, grown) = (stubble.block(false), stubble.block(true));
        let (mut sim, feet) = field(Block::Dirt);
        let p = feet + IVec3::X * 2;
        sim.world.set(p - IVec3::Y, Block::Mud);
        sim.player.look_at(p.as_vec3() + Vec3::new(0.5, -0.02, 0.5));
        hold_new(&mut sim, Item::Block(cut));
        click(&mut sim);
        // Reeds only grow by water.
        assert_eq!(sim.world.at(p) == Some(cut), stubble != Stubble::Reeds, "{stubble:?}");
        if stubble == Stubble::Reeds {
            sim.world.set(p + IVec3::new(2, -1, 0), Block::Water);
            click(&mut sim);
            assert_eq!(sim.world.at(p), Some(cut));
        }
        for time in 1..=2 {
            grow_back(&mut sim);
            assert_eq!(sim.world.at(p), Some(grown));
            dig(&mut sim, p, 0.1);
            assert_eq!(sim.world.at(p), Some(cut));
            let lying: u32 = sim.drops.iter().filter(|d| d.item == given).map(|d| d.batch.count).sum();
            assert!(sim.inventory.count(given) + lying >= time, "{stubble:?}");
            sim = common::load(&sim.save(), 2).unwrap();
            (sim.animals.spawning, sim.collapses, sim.flows) = (false, false, false);
        }
        dig(&mut sim, p, 1.5);
        assert_eq!(sim.world.at(p), Some(Block::Air));
        let lies = sim.drops.iter().any(|d| d.item == Item::Block(cut));
        assert!(lies || sim.inventory.count(Item::Block(cut)) == 1, "{stubble:?}");
        grow_back(&mut sim);
        assert_eq!(sim.world.at(p), Some(Block::Air), "nothing is left of it");
    }
}

/// Dig at the foot of something for so many seconds.
fn dig(sim: &mut Sim, p: IVec3, seconds: f32) {
    sim.player.look_at(p.as_vec3() + Vec3::new(0.5, 0.15, 0.5));
    for _ in 0..(seconds * 60.0) as u32 {
        sim.tick(&Input { dig: sim.world.at(p) != Some(Block::Air), ..Default::default() });
    }
    // What was cut is picked up.
    run(sim, 0.5);
}

fn hold_new(sim: &mut Sim, item: Item) {
    sim.inventory.add(item, 1);
    hold(sim, item);
}

#[test]
fn animals_eat_what_is_planted() {
    for (kind, sown, left) in [
        (Kind::Deer, Sown::Turnip, Block::Air),
        (Kind::Hare, Sown::Cabbage, Block::Air),
        (Kind::Deer, Sown::Flax, Block::Air),
    ] {
        let (mut sim, feet) = field(Block::Dirt);
        let p = feet + IVec3::X * 10;
        // Or the bear would mind them.
        sim.player.pos -= Vec3::new(12.0, 0.0, 12.0);
        sim.world.set(p, sown.stage(3));
        sim.crops.insert(p, Crop { sown, growth: sown.grown(sown.ripens(), 0.0), ..Crop::default() });
        let mut animal = Animal::at(kind, p.as_vec3() + Vec3::new(0.5, 0.0, 4.0));
        animal.food = 0.3;
        sim.animals.all.push(animal);
        for _ in 0..60 {
            if sim.world.at(p) == Some(left) {
                break;
            }
            run(&mut sim, 1.0);
        }
        assert_eq!(sim.world.at(p), Some(left), "{kind:?} {sown:?}");
    }
}

#[test]
fn animals_eat_berries_off_bushes_by_the_house() {
    for (kind, berry) in [(Kind::Chipmunk, Berry::Lingonberry), (Kind::Bear, Berry::Blueberry)] {
        let (mut sim, feet) = field(Block::Dirt);
        let p = feet + IVec3::X * 10;
        // Or the bear would mind them.
        sim.player.pos -= Vec3::new(12.0, 0.0, 12.0);
        sim.world.set(p, berry.bush(true));
        let mut sim = common::load(&sim.save(), 2).unwrap();
        (sim.animals.spawning, sim.collapses, sim.flows) = (false, false, false);
        let mut animal = Animal::at(kind, p.as_vec3() + Vec3::new(0.5, 0.0, 4.0));
        animal.food = 0.3;
        sim.animals.all.push(animal);
        for _ in 0..60 {
            if sim.world.at(p) == Some(berry.bush(false)) {
                break;
            }
            run(&mut sim, 1.0);
        }
        assert_eq!(sim.world.at(p), Some(berry.bush(false)), "{kind:?}");
    }
}

#[test]
fn what_older_worlds_have_is_still_known() {
    assert_eq!(Block::named("berry bush"), Some(Block::RipeBlueberryBush));
    assert_eq!(Block::named("bare bush"), Some(Block::BlueberryBush));
    assert_eq!(Item::named("berries"), Some(common::BERRIES));
    assert_eq!(Item::named("dried berries"), Some(common::DRIED_BERRIES));
    for item in Berry::ALL.into_iter().flat_map(|b| [Item::Berries(b), Item::DriedBerries(b)]) {
        assert_eq!(Item::named(item.name()), Some(item));
    }
}

#[test]
fn earth_stays_what_it_is_when_tilled_and_dug_up() {
    for (ground, tilled, earth) in [
        (Block::Grass, Some(Block::Soil), Block::Dirt),
        (Block::LushGrass, Some(Block::DarkSoil), Block::DarkEarth),
        (Block::DarkEarth, Some(Block::DarkSoil), Block::DarkEarth),
        (Block::SandyLichen, None, Block::Sand),
        (Block::Sand, None, Block::Sand),
    ] {
        let (mut sim, feet) = field(ground);
        let p = feet + IVec3::new(2, -1, 0);
        sim.inventory.add(Item::Hoe, 1);
        hold(&mut sim, Item::Hoe);
        sim.player.look_at(p.as_vec3() + Vec3::new(0.5, 0.98, 0.5));
        click(&mut sim);
        assert_eq!(sim.world.at(p), Some(tilled.unwrap_or(ground)), "{ground:?}");
        if tilled.is_some() {
            run(&mut sim, 1.0);
            sim.inventory.add(Item::Grain, 1);
            hold(&mut sim, Item::Grain);
            click(&mut sim);
            assert_eq!(sim.world.at(p + IVec3::Y), Some(Sown::Barley.stage(0)), "{ground:?}");
            sim.world.set(p + IVec3::Y, Block::Air);
        }
        for _ in 0..180 {
            sim.vitals = Default::default();
            sim.tick(&Input { dig: sim.world.at(p) != Some(Block::Air), ..Default::default() });
        }
        assert_eq!(sim.world.at(p), Some(Block::Air));
        run(&mut sim, 3.0);
        let lying = sim.drops.iter().filter(|d| d.item == Item::Block(earth)).count() as u32;
        assert_eq!(sim.inventory.count(Item::Block(earth)) + lying, 1, "{ground:?}");
    }
}
