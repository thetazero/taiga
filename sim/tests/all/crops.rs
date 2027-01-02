//! What's sown on fields, and berry bushes.

use crate::common::{self, click, hold};
use glam::{IVec3, Vec3};
use taiga_sim::animals::Kind;
use taiga_sim::crops::{grown, ripens};
use taiga_sim::{Animal, Berry, Block, Bush, Crop, DAY, Input, Item, Sim, Sown};

/// A flat field at noon in late summer. Returns where the player's feet are.
fn field(ground: Block) -> (Sim, IVec3) {
    let mut sim = common::new(2);
    sim.animals.spawning = false;
    sim.collapses = false;
    sim.flows = false;
    sim.time = DAY / 2.0;
    let feet = sim.entities.me.player.pos.floor().as_ivec3();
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
        sim.heal();
        sim.tick(&Input::default());
    }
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
        sim.entities.me.inventory.add(seed, 1);
        hold(&mut sim, seed);
        sim.entities.me.player.look_at(p.as_vec3() + Vec3::new(0.5, -0.02, 0.5));
        click(&mut sim);
        assert_eq!((sim.world.at(p), sim.crops[&p].sown), (Some(sown.stage(0)), sown));
        assert_eq!(sim.entities.me.inventory.count(seed), 0);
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
        assert!(sim.entities.me.inventory.count(seed) >= 2 && sim.entities.me.inventory.count(gives) >= 1, "{sown:?}");
        run(&mut sim, 0.6);
        assert!(sim.crops.is_empty());
    }
}

#[test]
fn a_bone_fertilizes_soil_until_a_ripe_crop_is_harvested() {
    let (mut sim, feet) = field(Block::Soil);
    let p = feet + IVec3::X * 2;
    let ground = p - IVec3::Y;
    sim.entities.me.inventory.add(Item::Bone, 2);
    hold(&mut sim, Item::Bone);
    sim.entities.me.player.look_at(p.as_vec3() + Vec3::new(0.5, -0.02, 0.5));
    for _ in 0..2 {
        click(&mut sim);
        assert_eq!((sim.world.at(ground), sim.entities.me.inventory.count(Item::Bone)), (Some(Block::FertileSoil), 1));
    }
    // At a crop that already grows, too.
    sim.world.set(ground, Block::Soil);
    sim.world.set(p, Sown::Barley.stage(2));
    sim.entities.me.player.look_at(p.as_vec3() + Vec3::new(0.5, 0.3, 0.5));
    click(&mut sim);
    assert_eq!((sim.world.at(ground), sim.entities.me.inventory.count(Item::Bone)), (Some(Block::FertileSoil), 0));
    for (stage, left) in [(2, Block::FertileSoil), (3, Block::Soil)] {
        sim.world.set(p, Sown::Barley.stage(stage));
        for _ in 0..60 {
            sim.tick(&Input { dig: true, ..Default::default() });
            if sim.world.at(p) == Some(Block::Air) {
                break;
            }
        }
        assert_eq!((sim.world.at(p), sim.world.at(ground)), (Some(Block::Air), Some(left)), "stage {stage}");
    }
}

#[test]
fn a_crop_grows_faster_in_dark_earth() {
    let grown = [Block::DarkSoil, Block::Soil].map(|ground| {
        let (mut sim, feet) = field(ground);
        let p = feet + IVec3::X * 2;
        sim.world.set(p, Sown::Barley.stage(0));
        sim.crops.insert(p, Crop::default());
        run(&mut sim, 1.0);
        sim.crops[&p].growth.grown
    });
    assert!(grown[1] > 0.0 && (1.9..2.1).contains(&(grown[0] / grown[1])), "{grown:?}");
}

#[test]
fn a_bush_is_dug_up_planted_and_picked_again_and_again() {
    for berry in Berry::ALL {
        let (bare, ripe, berries) = (berry.bush(Bush::Bare), berry.bush(Bush::Ripe), Item::Berries(berry));
        let (mut sim, feet) = field(Block::Dirt);
        let p = feet + IVec3::X * 2;
        sim.world.set(p, ripe);
        let middle = p.as_vec3() + Vec3::new(0.5, 0.2, 0.5);
        sim.entities.me.player.look_at(middle);
        click(&mut sim);
        assert_eq!((sim.world.at(p), sim.entities.me.inventory.count(berries)), (Some(bare), 3));
        // Until the bush comes out too.
        for _ in 0..60 {
            sim.tick(&Input { dig: true, ..Default::default() });
        }
        assert_eq!(sim.world.at(p), Some(Block::Air));
        let young = berry.bush(Bush::Young);
        assert!(
            sim.entities.drops.iter().any(|d| d.item() == Item::Block(young))
                || sim.entities.me.inventory.count(Item::Block(young)) == 1
        );
        sim.entities.drops.clear();
        sim.entities.me.inventory = Default::default();

        // It only grows on soil.
        sim.entities.me.inventory.add(Item::Block(young), 1);
        sim.world.set(p - IVec3::Y, Block::Stone);
        sim.entities.me.player.look_at(p.as_vec3() + Vec3::new(0.5, -0.02, 0.5));
        click(&mut sim);
        assert_eq!(sim.world.at(p), Some(Block::Air));
        sim.world.set(p - IVec3::Y, Block::Dirt);
        click(&mut sim);
        assert_eq!((sim.world.at(p), sim.entities.me.inventory.count(Item::Block(young))), (Some(young), 0));
        sim.entities.me.player.look_at(middle);
        for year in 1..=2 {
            run(&mut sim, 1.0);
            assert_eq!(sim.world.at(p), Some(if year == 1 { young } else { bare }), "it takes a while");
            sim.world.let_grow(80.0);
            assert_eq!(sim.world.at(p), Some(ripe));
            // What came up between the player and it would be in the way.
            for by in (-2..=2).flat_map(|x| (-2..=2).map(move |z| p + IVec3::new(x, 0, z))).filter(|&by| by != p) {
                sim.world.set(by, Block::Air);
            }
            sim = common::load(&sim.save(), 2).unwrap();
            sim.animals.spawning = false;
            click(&mut sim);
            assert_eq!((sim.world.at(p), sim.entities.me.inventory.count(berries)), (Some(bare), 3 * year));
        }
    }
}

#[test]
fn frost_takes_berries_but_not_the_bush() {
    let (mut sim, feet) = field(Block::Dirt);
    sim.time = 15.0 * DAY;
    let p = feet + IVec3::X * 3;
    sim.world.set(p, Berry::Raspberry.bush(Bush::Ripe));
    let mut sim = common::load(&sim.save(), 2).unwrap();
    sim.animals.spawning = false;
    run(&mut sim, 1.0);
    assert_eq!(sim.world.at(p), Some(Berry::Raspberry.bush(Bush::Bare)));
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
        sim.entities.me.player.pos -= Vec3::new(12.0, 0.0, 12.0);
        sim.world.set(p, sown.stage(3));
        sim.crops.insert(p, Crop { sown, growth: grown(sown, ripens(sown), 0.0), ..Crop::default() });
        let mut animal = Animal::at(kind, p.as_vec3() + Vec3::new(0.5, 0.0, 4.0));
        animal.food = 0.3;
        sim.entities.animals.push(animal);
        for _ in 0..60 {
            if sim.world.at(p) == Some(left) {
                break;
            }
            // A hare often leaves it there.
            sim.entities.animals[0].food = 0.3;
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
        sim.entities.me.player.pos -= Vec3::new(12.0, 0.0, 12.0);
        sim.world.set(p, berry.bush(Bush::Ripe));
        let mut sim = common::load(&sim.save(), 2).unwrap();
        (sim.animals.spawning, sim.collapses, sim.flows) = (false, false, false);
        let mut animal = Animal::at(kind, p.as_vec3() + Vec3::new(0.5, 0.0, 4.0));
        animal.food = 0.3;
        sim.entities.animals.push(animal);
        for _ in 0..60 {
            if sim.world.at(p) == Some(berry.bush(Bush::Bare)) {
                break;
            }
            // Also if it found something else first.
            sim.entities.animals[0].food = 0.3;
            run(&mut sim, 1.0);
        }
        assert_eq!(sim.world.at(p), Some(berry.bush(Bush::Bare)), "{kind:?}");
    }
}

#[test]
fn berries_are_known_by_name() {
    for item in Berry::ALL.into_iter().flat_map(|b| [Item::Berries(b), Item::DriedBerries(b)]) {
        assert_eq!(Item::named(item.name()), Some(item));
    }
}
