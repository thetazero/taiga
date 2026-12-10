use crate::common::{self, fetch};
use glam::{IVec3, Vec2, Vec3};
use taiga_sim::animals::Kind;
use taiga_sim::{Animal, Block, DAY, Input, Item, Material, Sim, Sound};

/// On a wide floor, with nothing else around.
fn flat(ground: Block) -> (Sim, IVec3) {
    let mut sim = common::new(3);
    sim.animals.spawning = false;
    sim.collapses = false;
    let feet = sim.player.pos.floor().as_ivec3();
    for (x, z) in (-14..=14).flat_map(|x| (-14..=14).map(move |z| (x, z))) {
        for y in -2..8 {
            let block = if y < 0 { ground } else { Block::Air };
            sim.world.set(feet + IVec3::new(x, y, z), block);
        }
    }
    sim.player.pos = feet.as_vec3() + Vec3::new(0.5, 0.001, 0.5);
    sim.tick(&Input::default());
    (sim, feet)
}

fn hear(sim: &mut Sim, input: Input, seconds: f32) -> Vec<Sound> {
    let mut heard = Vec::new();
    for _ in 0..(seconds * 60.0) as u32 {
        sim.tick(&input);
        heard.extend(sim.noises.iter().map(|n| n.sound));
    }
    heard
}

#[test]
fn steps_depend_on_the_ground() {
    let walk = Input { walk: Vec2::Y, ..Input::default() };
    for (block, material) in
        [(Block::Planks, Material::Wood), (Block::Stone, Material::Stone), (Block::PackedSnow, Material::Snow)]
    {
        let (mut sim, _) = flat(block);
        assert_eq!(hear(&mut sim, Input::default(), 1.0), []);
        let steps = hear(&mut sim, walk, 2.0);
        assert!((3..=7).contains(&steps.len()), "{steps:?}");
        assert!(steps.iter().all(|&s| s == Sound::Step(material)), "{steps:?}");
    }
}

#[test]
fn jumping_lands() {
    let (mut sim, _) = flat(Block::Planks);
    sim.tick(&Input { jump: true, ..Input::default() });
    assert_eq!(hear(&mut sim, Input::default(), 2.0), [Sound::Land(Material::Wood)]);
}

#[test]
fn digging_and_placing() {
    let (mut sim, feet) = flat(Block::Dirt);
    let wall = feet + IVec3::new(0, 1, -2);
    sim.world.set(wall, Block::Planks);
    let heard = hear(&mut sim, Input { dig: true, ..Input::default() }, 1.05);
    assert!(heard.contains(&Sound::Dig(Material::Wood)), "{heard:?}");
    assert_eq!(heard.iter().filter(|s| matches!(s, Sound::Break(_))).count(), 1, "{heard:?}");
    sim.player.pitch = -0.7;
    fetch(&mut sim);
    // With the one that was dug, that's two.
    sim.inventory.add(Item::Block(Block::Planks), 1);
    let slot = sim.inventory.slots().iter().position(|s| s.is_some()).unwrap();
    sim.inventory.select(slot);
    let heard = hear(&mut sim, Input { use_held: true, ..Input::default() }, 0.5);
    assert_eq!(heard, [Sound::Place(Material::Wood); 2]);
}

#[test]
fn wolves_and_fights() {
    let (mut sim, feet) = flat(Block::Dirt);
    sim.time = 23.0 / 24.0 * DAY;
    sim.animals.all.push(Animal::at(Kind::Wolf, feet.as_vec3() + Vec3::new(0.5, 0.0, -9.5)));
    let mut bitten = 0;
    let mut heard = Vec::new();
    for _ in 0..600 {
        let health = sim.vitals.health;
        sim.tick(&Input { dig: true, ..Input::default() });
        bitten += u32::from(sim.vitals.health < health - 5.0);
        heard.extend(sim.noises.iter().map(|n| n.sound));
    }
    let count = |sound| heard.iter().filter(|&&s| s == sound).count() as u32;
    assert!(bitten > 0 && count(Sound::Bite) == bitten);
    assert!(count(Sound::Growl) > 0 && count(Sound::Paw(Material::Earth)) > 3);
    assert_eq!(count(Sound::Strike), count(Sound::Yelp));
}

/// What's heard, and where, while an animal lives its life for some time.
fn hear_animal(sim: &mut Sim, seconds: u32) -> Vec<(Sound, f32)> {
    let mut heard = Vec::new();
    for _ in 0..seconds * 60 {
        (sim.vitals.warmth, sim.vitals.food) = (100.0, 100.0);
        sim.tick(&Input::default());
        let at = sim.animals.all[0].pos;
        heard.extend(sim.noises.iter().map(|n| (n.sound, n.at.distance(at))));
    }
    heard
}

#[test]
fn bears_and_deer_are_heard_from_where_they_are() {
    // A bear far off, one that warns, a deer in summer and in autumn, and one that's scared.
    for (kind, far, day, sound) in [
        (Kind::Bear, 13.5, 0.5, Sound::Huff),
        (Kind::Bear, 9.0, 0.5, Sound::BearGrowl),
        (Kind::Deer, 13.0, 0.5, Sound::Grunt),
        (Kind::Deer, 13.0, 6.5, Sound::Bellow),
        (Kind::Deer, 4.0, 0.5, Sound::Bark),
    ] {
        let (mut sim, feet) = flat(Block::Dirt);
        sim.time = day * DAY;
        sim.animals.all.push(Animal::at(kind, feet.as_vec3() + Vec3::new(0.5, 0.0, -far)));
        let heard = (0..300).find_map(|_| hear_animal(&mut sim, 1).into_iter().find(|h| h.0 == sound));
        assert!(heard.is_some_and(|h| h.1 < 2.0), "{sound:?}: {heard:?}");
    }
}

#[test]
fn rocks_and_sticks_are_picked_up_at_once() {
    let taken = [(Block::Pebbles, Item::Rock, Material::Stone), (Block::Sticks, Item::Stick, Material::Wood)];
    let buttons = [Input { dig: true, ..Input::default() }, Input { use_held: true, ..Input::default() }];
    for ((block, item, material), button) in taken.into_iter().flat_map(|t| buttons.map(|b| (t, b))) {
        let (mut sim, feet) = flat(Block::Dirt);
        let p = feet + IVec3::NEG_Z;
        sim.world.set(p, block);
        // There are gaps between the pieces.
        let aim = (0..256).any(|i| {
            let to = p.as_vec3() + Vec3::new((i % 16) as f32 + 0.5, 0.5, (i / 16) as f32 + 0.5) / 16.0;
            let to = (to - sim.player.eye(1.0)).normalize();
            (sim.player.pitch, sim.player.yaw) = (to.y.asin(), to.x.atan2(-to.z));
            sim.target().is_some_and(|t| t.pos == p)
        });
        assert!(aim, "{block:?}");
        sim.tick(&button);
        assert_eq!(sim.noises.iter().map(|n| n.sound).collect::<Vec<_>>(), [Sound::PickUp(material)]);
        assert_eq!((sim.world.at(p), sim.inventory.count(item), sim.drops.len()), (Some(Block::Air), 2, 0));
    }
}

/// Dig what's straight ahead until it's gone, and hear that.
fn hear_dug(block: Block, tool: Option<Item>) -> Vec<Sound> {
    let (mut sim, feet) = flat(Block::Stone);
    if let Some(tool) = tool {
        sim.inventory.add(tool, 1);
    }
    let wall = feet + IVec3::new(0, 1, -2);
    sim.world.set(wall, block);
    let mut heard = Vec::new();
    for _ in 0..60 * 10 {
        sim.tick(&Input { dig: true, ..Input::default() });
        heard.extend(sim.noises.iter().map(|n| n.sound));
        if sim.world.at(wall) != Some(block) {
            return heard;
        }
    }
    panic!("{block:?} isn't dug");
}

#[test]
fn whatever_is_dug_is_heard_to_break() {
    for (block, tool) in [
        (Block::Dirt, None),
        (Block::Dirt, Some(Item::Shovel)),
        (Block::Planks, None),
        (Block::Planks, Some(Item::Hatchet)),
        (Block::Stone, Some(Item::Pick)),
        (Block::RockSalt, Some(Item::Pick)),
        (Block::SpruceLeaves, None),
        (Block::Branches, None),
        (Block::Snow, None),
    ] {
        let heard = hear_dug(block, tool);
        let breaks = Sound::Break(Material::of(block).unwrap());
        assert_eq!(heard.iter().filter(|&&s| s == breaks).count(), 1, "{block:?} with {tool:?}: {heard:?}");
    }
}

#[test]
fn steps_and_landings_are_heard_at_the_edge_of_a_block() {
    // A row of planks, over stone far below and right below.
    for drop in [4, 1] {
        let (mut sim, feet) = flat(Block::Stone);
        for z in -12..=12 {
            sim.world.set(feet + IVec3::new(0, drop - 1, z), Block::Planks);
        }
        sim.player.pos = feet.as_vec3() + Vec3::new(1.2, drop as f32 + 0.001, 0.5);
        sim.tick(&Input::default());
        sim.tick(&Input { jump: true, ..Input::default() });
        assert_eq!(hear(&mut sim, Input::default(), 1.5), [Sound::Land(Material::Wood)], "{drop}");
        let steps = hear(&mut sim, Input { walk: Vec2::Y, ..Input::default() }, 2.0);
        assert!(steps.len() >= 3 && steps.iter().all(|&s| s == Sound::Step(Material::Wood)), "{drop}: {steps:?}");
    }
}

#[test]
fn eating_is_heard() {
    let (mut sim, _) = flat(Block::Dirt);
    sim.vitals.food = 50.0;
    sim.inventory.add(Item::Berries, 1);
    sim.tick(&Input { use_held: true, ..Input::default() });
    assert!(sim.noises.iter().any(|n| n.sound == Sound::Eat));
}

#[test]
fn tools_that_wear_out_snap() {
    let (mut sim, feet) = flat(Block::Stone);
    sim.inventory.add(Item::Shovel, 1);
    sim.inventory.wear(Item::Shovel, Item::Shovel.durability().unwrap() - 1);
    sim.world.set(feet + IVec3::new(0, 1, -2), Block::Dirt);
    let heard = hear(&mut sim, Input { dig: true, ..Input::default() }, 0.4);
    assert_eq!(heard.iter().filter(|&&s| s == Sound::Snap).count(), 1, "{heard:?}");
    assert_eq!(sim.inventory.count(Item::Shovel), 0);
}

#[test]
fn spears_splash_once() {
    let (mut sim, feet) = flat(Block::Stone);
    for (x, z) in (-6..=6).flat_map(|x| (-13..=-2).map(move |z| (x, z))) {
        sim.world.set(feet + IVec3::new(x, -2, z), Block::Water);
        sim.world.set(feet + IVec3::new(x, -1, z), Block::Water);
    }
    sim.inventory.add(Item::Spear, 1);
    sim.player.pitch = -0.4;
    let mut heard = hear(&mut sim, Input { dig: true, ..Input::default() }, 1.0);
    heard.extend(hear(&mut sim, Input::default(), 2.0));
    assert_eq!(heard.iter().filter(|&&s| s == Sound::Dip).count(), 1, "{heard:?}");
}
