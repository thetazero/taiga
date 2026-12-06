use glam::{IVec3, Vec2, Vec3};
use taiga_sim::animals::Kind;
use taiga_sim::{Animal, Block, DAY, Input, Item, Sim};

const NIGHT: f64 = 23.0 / 24.0 * DAY;
const DAYTIME: f64 = 12.0 / 24.0 * DAY;

/// On a wide floor of `ground` over stone, with nothing else around.
fn flat(time: f64, ground: Block) -> (Sim, IVec3) {
    let mut sim = Sim::new(1, 3);
    sim.animals.spawning = false;
    sim.time = time;
    let feet = sim.player.pos.floor().as_ivec3();
    for (x, z) in (-14..=14).flat_map(|x| (-14..=14).map(move |z| (x, z))) {
        for y in -4..24 {
            let block = match y {
                -1 => ground,
                ..0 => Block::Stone,
                _ => Block::Air,
            };
            sim.world.set(feet + IVec3::new(x, y, z), block);
        }
    }
    sim.player.pos = feet.as_vec3() + Vec3::new(0.5, 0.001, 0.5);
    (sim, feet)
}

fn add(sim: &mut Sim, kind: Kind, feet: IVec3, x: f32, z: f32) {
    let pos = feet.as_vec3() + Vec3::new(x + 0.5, 0.0, z + 0.5);
    sim.animals.all.push(Animal::at(kind, pos));
}

fn add_pack(sim: &mut Sim, feet: IVec3) {
    for x in [-1.5, 0.0, 1.5] {
        add(sim, Kind::Wolf, feet, x, 9.0);
    }
}

/// Wait, with nothing but wolves to die of. Returns whether the player is alive.
fn wait(sim: &mut Sim, seconds: u32) -> bool {
    for _ in 0..seconds * 60 {
        (sim.vitals.food, sim.vitals.warmth) = (100.0, 100.0);
        sim.tick(&Input::default());
    }
    sim.death.is_none()
}

#[test]
fn wolves_kill() {
    let (mut sim, feet) = flat(NIGHT, Block::Dirt);
    add_pack(&mut sim, feet);
    assert!(!wait(&mut sim, 30));
    assert_eq!(sim.death, Some("Wolves killed you."));
    let loaded = Sim::load(&sim.save(), 3).unwrap();
    assert_eq!(loaded.death, sim.death);
    assert_eq!(loaded.animals.all.len(), 3);
    sim.respawn();
    assert!(sim.animals.all.is_empty());
}

#[test]
fn wolves_leave_by_day() {
    let (mut sim, feet) = flat(DAYTIME, Block::Dirt);
    add_pack(&mut sim, feet);
    assert!(wait(&mut sim, 30));
    assert_eq!(sim.vitals.health, 100.0);
}

#[test]
fn a_pillar_is_not_safe() {
    for (height, width) in [(2, 1), (3, 1), (8, 1), (3, 2), (6, 2), (12, 2)] {
        for block in [Block::Dirt, Block::Planks] {
            let (mut sim, feet) = flat(NIGHT, Block::Dirt);
            for (y, x) in (0..height).flat_map(|y| (0..width).map(move |x| (y, x))) {
                sim.world.set(feet + IVec3::new(x, y, 0), block);
            }
            sim.player.pos.y += height as f32;
            add_pack(&mut sim, feet);
            assert!(!wait(&mut sim, 360), "{height} {width} {block:?}");
        }
    }
}

fn wall_in(sim: &mut Sim, feet: IVec3, block: Block) {
    for side in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z] {
        sim.world.set(feet + side, block);
        sim.world.set(feet + side + IVec3::Y, block);
    }
    sim.world.set(feet + IVec3::Y * 2, block);
}

#[test]
fn walling_yourself_in_is_not_safe() {
    for block in [Block::Dirt, Block::Planks, Block::SpruceLog, Block::Stone, Block::PackedSnow] {
        let (mut sim, feet) = flat(NIGHT, Block::Dirt);
        wall_in(&mut sim, feet, block);
        add_pack(&mut sim, feet);
        assert!(!wait(&mut sim, 120), "{block:?}");
    }
}

#[test]
fn a_hole_is_not_safe() {
    let (mut sim, feet) = flat(NIGHT, Block::Dirt);
    for y in -4..-1 {
        sim.world.set(feet + IVec3::Y * y, Block::Air);
    }
    sim.player.pos.y -= 4.0;
    add_pack(&mut sim, feet);
    assert!(!wait(&mut sim, 60));
}

#[test]
fn a_house_with_a_fire_is_safe() {
    for lit in [true, false] {
        let (mut sim, feet) = flat(NIGHT, Block::Dirt);
        for x in -2..=2 {
            for y in -1..=2 {
                for z in -2..=2 {
                    let inside = (-1..=1).contains(&x) && (0..=1).contains(&y) && (-1..=1).contains(&z);
                    let block = if inside { Block::Air } else { Block::Planks };
                    sim.world.set(feet + IVec3::new(x, y, z), block);
                }
            }
        }
        if lit {
            let fire = feet + IVec3::new(1, 0, 1);
            sim.world.set(fire, Block::LitCampfire);
            sim.fires.insert(fire, 900.0);
        }
        add_pack(&mut sim, feet);
        assert_eq!(wait(&mut sim, 120), lit);
        if lit {
            assert_eq!(sim.vitals.health, 100.0);
        }
    }
}

#[test]
fn a_pack_comes_at_night() {
    let mut sim = Sim::new(1, 4);
    sim.time = 19.0 / 24.0 * DAY;
    let wolves = |sim: &Sim| sim.animals.all.iter().filter(|a| a.kind == Kind::Wolf).count();
    wait(&mut sim, 20);
    assert_eq!(wolves(&sim), 0);
    assert!(sim.animals.all.len() > 1);
    let alive = wait(&mut sim, 180);
    assert!(!alive && wolves(&sim) == 2, "{alive} {}", wolves(&sim));
}

#[test]
fn hunting_gives_meat_to_roast() {
    let (mut sim, feet) = flat(DAYTIME, Block::Dirt);
    add(&mut sim, Kind::Deer, feet, 0.0, -2.0);
    sim.inventory.add(Item::Spear, 1);
    for _ in 0..3 {
        // It doesn't get away.
        sim.animals.all[0].pos = feet.as_vec3() + Vec3::new(0.5, 0.0, -1.5);
        sim.player.pitch = -0.4;
        sim.tick(&Input { dig: true, ..Default::default() });
        for _ in 0..40 {
            sim.tick(&Input::default());
        }
    }
    assert!(sim.animals.all.is_empty());
    assert_eq!(sim.inventory.count(Item::RawMeat), 4);

    let fire = feet - IVec3::Z * 2;
    sim.world.set(fire, Block::LitCampfire);
    sim.fires.insert(fire, 100.0);
    sim.player.pitch = -0.7;
    sim.inventory.scroll(1);
    assert_eq!(sim.inventory.held(), Some(Item::RawMeat));
    sim.tick(&Input { use_held: true, ..Default::default() });
    assert_eq!((sim.inventory.count(Item::RawMeat), sim.inventory.count(Item::RoastMeat)), (3, 1));
}

#[test]
fn prey_flees_but_tires() {
    let (mut sim, feet) = flat(DAYTIME, Block::Dirt);
    add(&mut sim, Kind::Deer, feet, 0.0, -7.0);
    for _ in 0..60 {
        sim.tick(&Input { walk: Vec2::Y, ..Default::default() });
    }
    let deer = &sim.animals.all[0];
    assert!(deer.pos.distance(sim.player.pos) > 7.0, "{}", deer.pos.distance(sim.player.pos));
}

/// A deer in a pen of fences or gates around it, chased by the player. Returns whether it got out.
fn escapes(fence: Block, snow: f32) -> bool {
    let (mut sim, feet) = flat(DAYTIME, Block::Dirt);
    let pen = feet - IVec3::Z * 8;
    for (x, z) in (-3i32..=3).flat_map(|x| (-3i32..=3).map(move |z| (x, z))) {
        if x.abs() == 3 || z.abs() == 3 {
            sim.world.set(pen + IVec3::new(x, 0, z), fence);
        }
    }
    for _ in 0..600 {
        sim.world.snow_cover = snow;
        sim.tick(&Input::default());
    }
    let y = (0..8).find(|y| !sim.world.at(pen + IVec3::Y * *y).unwrap().is_solid()).unwrap();
    add(&mut sim, Kind::Deer, pen + IVec3::Y * y, 0.0, 0.0);
    // Next to the pen.
    sim.player.pos = pen.as_vec3() + Vec3::new(0.5, 4.0, 5.0);
    let mut out = false;
    for _ in 0..600 {
        sim.world.snow_cover = snow;
        sim.tick(&Input::default());
        let from = (sim.animals.all.first().expect("it's near").pos - pen.as_vec3() - 0.5).with_y(0.0).abs();
        out |= from.max_element() > 3.6;
    }
    out
}

#[test]
fn a_fence_holds_until_the_snow_is_deep() {
    for fence in [Block::Fence, Block::Gate] {
        assert!(!escapes(fence, 0.0));
        assert!(escapes(fence, 8.0));
        assert!(escapes(fence, 12.0));
    }
    assert!(escapes(Block::OpenGate, 0.0));
}

#[test]
fn a_gate_opens_and_closes() {
    let (mut sim, feet) = flat(DAYTIME, Block::Dirt);
    let gate = feet - IVec3::Z * 2;
    for x in -14..=14 {
        sim.world.set(feet + IVec3::new(x, 0, -2), Block::Fence);
    }
    sim.world.set(gate, Block::Air);
    sim.inventory.add(Item::Block(Block::Gate), 1);
    // At the ground where it goes.
    sim.player.pitch = -0.65;
    let press = |sim: &mut Sim| {
        sim.tick(&Input { use_held: true, ..Default::default() });
        sim.tick(&Input::default());
        sim.world.at(gate)
    };
    let walk = |sim: &mut Sim| {
        for _ in 0..90 {
            sim.tick(&Input { walk: Vec2::Y, jump: true, ..Default::default() });
        }
        sim.player.pos.z - gate.z as f32
    };
    assert_eq!(press(&mut sim), Some(Block::Gate));
    let start = sim.player.pos;
    assert!(walk(&mut sim) > 1.0);
    sim.player.pos = start;
    assert_eq!(press(&mut sim), Some(Block::OpenGate));
    // It doesn't close on the player, nor on one right over it.
    for y in [0.0, 1.2] {
        sim.player.pos = gate.as_vec3() + Vec3::new(0.5, y + 0.001, 0.8);
        sim.player.pitch = -1.5;
        press(&mut sim);
        assert_eq!(sim.world.at(gate), Some(Block::OpenGate));
    }
    sim.player.pos = start;
    assert!(walk(&mut sim) < -1.0);
    // It's taken whole.
    sim.player.pos = start;
    sim.player.pitch = -0.65;
    for _ in 0..90 {
        sim.tick(&Input { dig: sim.world.at(gate) == Some(Block::OpenGate), ..Default::default() });
    }
    assert_eq!(sim.inventory.count(Item::Block(Block::Gate)), 1);
}
