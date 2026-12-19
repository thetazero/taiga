use crate::common::{self, butcher, fetch};
use glam::{IVec3, Vec2, Vec3, Vec3Swizzles};
use taiga_sim::Weather;
use taiga_sim::animals::Kind;
use taiga_sim::climate::YEAR;
use taiga_sim::snow::Past;
use taiga_sim::{ARMOR, Animal, Block, Cure, DAY, Input, Item, Meat, Metal, Point, RECIPES, Sim, Sound};

const RAW_MEAT: Item = Item::Meat(Meat::Game, Cure::Raw);
const ROAST_MEAT: Item = Item::Meat(Meat::Game, Cure::Roast);
const RAT_MEAT: Item = Item::Meat(Meat::Rat, Cure::Raw);
const CHIPMUNK_MEAT: Item = Item::Meat(Meat::Chipmunk, Cure::Raw);
const ROAST_RAT: Item = Item::Meat(Meat::Rat, Cure::Roast);

const NIGHT: f64 = 23.0 / 24.0 * DAY;
const DAYTIME: f64 = 12.0 / 24.0 * DAY;

/// On a wide floor of `ground` over stone, with nothing else around.
fn flat(time: f64, ground: Block) -> (Sim, IVec3) {
    sunken(time, ground, 0)
}

/// The same, this far below where the ground was.
fn sunken(time: f64, ground: Block, depth: i32) -> (Sim, IVec3) {
    let mut sim = common::new(3);
    sim.animals.spawning = false;
    sim.collapses = false;
    sim.flows = false;
    sim.time = time;
    let feet = sim.player.pos.floor().as_ivec3() - IVec3::Y * depth;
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
    sim.player.pos = Point::from(feet.as_vec3() + Vec3::new(0.5, 0.001, 0.5));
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

/// Wait, with nothing but animals to die of. Returns whether the player is alive.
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
    let loaded = common::load(&sim.save(), 3).unwrap();
    assert_eq!(loaded.death, sim.death);
    assert_eq!(loaded.animals.all.len(), 3);
}

#[test]
fn wolves_leave_by_day() {
    let (mut sim, feet) = flat(DAYTIME, Block::Dirt);
    add_pack(&mut sim, feet);
    assert!(wait(&mut sim, 30));
    assert_eq!(sim.vitals.health, 100.0);
}

/// On a winter night, when bears that don't hibernate hunt the player.
fn bear_night() -> (Sim, IVec3) {
    flat(taiga_sim::climate::WINTER + 2.0 * DAY + NIGHT, Block::Dirt)
}

fn add_hungry_bear(sim: &mut Sim, feet: IVec3) {
    add(sim, Kind::Bear, feet, 0.0, 9.0);
    sim.animals.all[0].food = 0.4;
}

#[test]
fn a_pillar_is_not_safe_from_bears() {
    for (height, width) in [(2, 1), (3, 1), (8, 1), (3, 2), (6, 2)] {
        let (mut sim, feet) = bear_night();
        sim.collapses = true;
        for (y, x) in (0..height).flat_map(|y| (0..width).map(move |x| (y, x))) {
            sim.world.set(feet + IVec3::new(x, y, 0), Block::Dirt);
        }
        sim.player.pos.y += height as f32;
        add_hungry_bear(&mut sim, feet);
        assert!(!wait(&mut sim, 360), "{height} {width}");
    }
}

/// Returns where the walls and the roof are.
fn wall_in(sim: &mut Sim, feet: IVec3, block: Block) -> Vec<IVec3> {
    let sides = [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z];
    let walls = sides.into_iter().flat_map(|side| [feet + side, feet + side + IVec3::Y]);
    let all: Vec<_> = walls.chain([feet + IVec3::Y * 2]).collect();
    all.iter().for_each(|&p| sim.world.set(p, block));
    all
}

const SOFT: [Block; 5] = [Block::Dirt, Block::Mud, Block::Clay, Block::SpruceLeaves, Block::PackedSnow];

#[test]
fn soft_walls_are_not_safe_from_bears() {
    for block in SOFT {
        let (mut sim, feet) = bear_night();
        wall_in(&mut sim, feet, block);
        add_hungry_bear(&mut sim, feet);
        assert!(!wait(&mut sim, 120), "{block:?}");
    }
}

#[test]
fn wolves_get_into_a_hut_of_earth_but_not_of_wood_or_stone() {
    for (block, safe) in [
        (Block::Dirt, false),
        (Block::Snow, false),
        (Block::Planks, true),
        (Block::SpruceLog, true),
        (Block::Stone, true),
    ] {
        let (mut sim, feet) = flat(NIGHT, Block::Stone);
        let walls = wall_in(&mut sim, feet, block);
        add_pack(&mut sim, feet);
        assert_eq!(wait(&mut sim, 40), safe, "{block:?}");
        assert_eq!(walls.iter().all(|&p| sim.world.at(p) == Some(block)), safe, "{block:?}");
        assert!(!safe || sim.vitals.health == 100.0, "{block:?}");
    }
}

/// Whether hungry wolves get at a hare in a pen with walls of fences, two of them high, on this ground.
fn get_into_a_pen(ground: Block) -> bool {
    let (mut sim, feet) = flat(NIGHT, ground);
    for (x, z) in (-14..=14).flat_map(|x| (-14..=14).map(move |z| (x, z))) {
        (-4..0).for_each(|y| sim.world.set(feet + IVec3::new(x, y, z), ground));
    }
    for (x, z) in (-2i32..=2).flat_map(|x| (-2i32..=2).map(move |z| (x, z))) {
        if x.abs().max(z.abs()) == 2 {
            (0..2).for_each(|y| sim.world.set(feet + IVec3::new(x, y, z), Block::Fence));
        }
    }
    // They don't notice the player there.
    sim.player.pos = sim.world.prepare(feet.x + 40, feet.z);
    add(&mut sim, Kind::Hare, feet, 0.0, 0.0);
    add_pack(&mut sim, feet);
    sim.animals.all.iter_mut().for_each(|a| a.food = 0.3);
    let mut growled = false;
    let caught = (0..60 * 60).any(|_| {
        sim.tick(&Input::default());
        growled |= sim.noises.iter().any(|n| n.sound == Sound::Growl);
        !sim.animals.all.iter().any(|a| a.kind == Kind::Hare && !a.is_dead())
    });
    assert!(growled);
    caught
}

#[test]
fn wolves_dig_under_a_fence_for_prey_too_but_not_through_stone() {
    assert!(get_into_a_pen(Block::Dirt));
    assert!(!get_into_a_pen(Block::Stone));
}

/// In a hole as deep as this, in this ground, with `lid` over it.
fn in_hole(sim: &mut Sim, feet: IVec3, depth: i32, (ground, lid): (Block, Block)) {
    for (x, z) in (-14..=14).flat_map(|x| (-14..=14).map(move |z| (x, z))) {
        (-4..0).for_each(|y| sim.world.set(feet + IVec3::new(x, y, z), ground));
    }
    (-depth..0).for_each(|y| sim.world.set(feet + IVec3::Y * y, Block::Air));
    sim.world.set(feet - IVec3::Y, lid);
    sim.player.pos.y -= depth as f32;
}

#[test]
fn a_hole_is_only_safe_from_wolves_in_stone_with_a_hard_lid() {
    for (ground, lid, safe) in [
        (Block::Stone, Block::Air, false),
        (Block::Stone, Block::Dirt, false),
        (Block::Stone, Block::Planks, true),
        (Block::Dirt, Block::Planks, false),
    ] {
        let (mut sim, feet) = flat(NIGHT, Block::Dirt);
        in_hole(&mut sim, feet, 3, (ground, lid));
        add_pack(&mut sim, feet);
        assert_eq!(wait(&mut sim, 60), safe, "{ground:?} {lid:?}");
        assert!(!safe || sim.vitals.health == 100.0, "{ground:?} {lid:?}");
    }
}

#[test]
fn a_soft_lid_on_a_hole_is_not_safe_from_bears() {
    for lid in [Block::Dirt, Block::PackedSnow] {
        let (mut sim, feet) = bear_night();
        in_hole(&mut sim, feet, 2, (Block::Dirt, lid));
        add_hungry_bear(&mut sim, feet);
        assert!(!wait(&mut sim, 120), "{lid:?}");
    }
}

fn light(sim: &mut Sim, fire: IVec3) {
    sim.world.set(fire, Block::LitCampfire);
    sim.fires.insert(fire, 900.0);
}

#[test]
fn fire_scares_wolves_outdoors() {
    fire_scares_wolves(None);
}

#[test]
fn fire_scares_wolves_from_a_house() {
    fire_scares_wolves(Some(Block::ClayBricks));
}

fn fire_scares_wolves(walls: Option<Block>) {
    let (mut sim, feet) = flat(NIGHT, Block::Stone);
    if let Some(block) = walls {
        for (x, y, z) in (-2..=2).flat_map(|x| (0..=2).flat_map(move |y| (-2..=2).map(move |z| (x, y, z)))) {
            let inside = (-1..=1).contains(&x) && y < 2 && (-1..=1).contains(&z);
            if !inside {
                sim.world.set(feet + IVec3::new(x, y, z), block);
            }
        }
    }
    let fire = feet + IVec3::new(1, 0, 1);
    light(&mut sim, fire);
    // A hole for the smoke.
    sim.world.set(fire + IVec3::Y * 2, Block::Air);
    add_pack(&mut sim, feet);
    for _ in 0..60 {
        assert!(wait(&mut sim, 1));
        let near = |a: &Animal| a.pos.distance(fire.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
        assert!(sim.animals.all.iter().all(|a| near(a) > 5.0), "{walls:?}");
    }
    assert_eq!(sim.vitals.health, 100.0);
    // It burns out, and only walls keep them off.
    sim.fires.insert(fire, 0.1);
    assert_eq!(wait(&mut sim, 60), walls.is_some(), "{walls:?}");
}

#[test]
fn wolves_run_from_a_fire_lit_next_to_them() {
    let (mut sim, feet) = flat(NIGHT, Block::Dirt);
    add(&mut sim, Kind::Wolf, feet, 0.0, 3.0);
    let fire = feet + IVec3::Z * 2;
    light(&mut sim, fire);
    assert!(wait(&mut sim, 3));
    assert_eq!(sim.vitals.health, 100.0);
    assert!(sim.animals.all[0].pos.distance(fire.as_vec3()) > 5.0);
}

#[test]
fn hungry_packs_come_at_night() {
    for (hour, food, come) in [(17.0, 0.4, false), (21.0, 0.4, true), (21.0, 1.0, false)] {
        let mut sim = common::new(4);
        sim.time = hour / 24.0 * DAY;
        wait(&mut sim, 1);
        // Only one pack.
        sim.animals.all.clear();
        let ecology = &mut sim.animals.ecology;
        ecology.roamers.retain(|r| r.kind == Kind::Wolf);
        ecology.roamers.truncate(2);
        assert_eq!(ecology.roamers.len(), 2);
        for r in &mut ecology.roamers {
            (r.pos, r.food) = (sim.player.pos.xz() + Vec2::new(0.0, 50.0), food);
        }
        let mut health: f32 = 100.0;
        for _ in 0..60 {
            wait(&mut sim, 1);
            health = health.min(sim.vitals.health);
        }
        assert_eq!(health < 100.0, come, "at {hour}:00, {food}");
    }
}

#[test]
fn wolves_hunt_deer_and_hares() {
    for kind in [Kind::Deer, Kind::Hare] {
        let (mut sim, feet) = flat(DAYTIME, Block::Dirt);
        // In a pen, so that it's quick.
        for (x, z) in (-12i32..=12).flat_map(|x| (-12i32..=12).map(move |z| (x, z))) {
            if x.abs().max(z.abs()) == 12 {
                (0..4).for_each(|y| sim.world.set(feet + IVec3::new(x, y, z), Block::Stone));
            }
        }
        // Out of the way.
        sim.player.pos = sim.world.prepare(feet.x + 40, feet.z);
        add(&mut sim, kind, feet, 8.0, 4.0);
        add(&mut sim, Kind::Wolf, feet, 8.0, -4.0);
        let wolf = |sim: &Sim| sim.animals.all.iter().find(|a| a.kind == Kind::Wolf).map(|a| a.food);
        let before = wolf(&sim).unwrap();
        wait(&mut sim, 60);
        assert!(sim.animals.all.iter().all(|a| a.kind == Kind::Wolf), "the {kind:?} got away");
        assert!(wolf(&sim).is_some_and(|food| food > before) && sim.drops.is_empty());
    }
}

#[test]
fn fed_wolves_do_not_hunt() {
    let (mut sim, feet) = flat(NIGHT, Block::Dirt);
    add_pack(&mut sim, feet);
    sim.animals.all.iter_mut().for_each(|a| a.food = 1.0);
    wait(&mut sim, 30);
    assert_eq!(sim.vitals.health, 100.0);
}

#[test]
fn animals_are_only_ever_moved_between_near_and_far() {
    let mut sim = common::new(6);
    wait(&mut sim, 5);
    let count = |sim: &Sim| sim.animals.all.len() + sim.animals.ecology.roamers.len();
    let before = count(&sim);
    assert!(!sim.animals.all.is_empty());
    let loaded = common::load(&sim.save(), 6).unwrap();
    assert_eq!((count(&loaded), loaded.animals.all.len()), (before, sim.animals.all.len()));
    // They're left behind.
    sim.animals.all.iter_mut().for_each(|a| a.pos.x += 100.0);
    sim.tick(&Input::default());
    assert_eq!(count(&sim), before);
}

#[test]
fn hunting_gives_meat_to_roast() {
    let (mut sim, feet) = flat(DAYTIME, Block::Dirt);
    add(&mut sim, Kind::Deer, feet, 0.0, -2.0);
    sim.inventory.add(Item::Spear, 1);
    for _ in 0..3 {
        // It doesn't get away.
        sim.animals.all[0].pos = Point::from(feet.as_vec3() + Vec3::new(0.5, 0.0, -1.5));
        sim.player.pitch = -0.4;
        sim.tick(&Input { dig: true, ..Default::default() });
        for _ in 0..40 {
            sim.tick(&Input::default());
        }
    }
    // It lies there, and can't be hit any more.
    wait(&mut sim, 5);
    sim.animals.all[0].pos = Point::from(feet.as_vec3() + Vec3::new(0.5, 0.0, -1.5));
    sim.player.pitch = -0.7;
    assert!(sim.animals.all[0].is_dead() && sim.drops.is_empty());
    assert!(sim.animal_in_reach().is_none() && sim.carcass_in_reach().is_some());
    // It's cut up with a knife, and stays cut as far as it is.
    sim.inventory.add(Item::Knife, 1);
    let knife = sim.inventory.slots().iter().position(|s| *s == Some((Item::Knife, 1))).unwrap();
    sim.inventory.select(knife);
    hold(&mut sim, 2.0);
    let loaded = common::load(&sim.save(), 3).unwrap();
    let (seen, saved) = (&sim.animals.all[0], &loaded.animals.all[0]);
    assert!(saved.is_dead() && saved.cut > 0.2 && saved.dead_for > 5.0);
    assert_eq!((saved.cut, saved.dead_for), (seen.cut, seen.dead_for));
    hold(&mut sim, 4.0);
    assert!(sim.animals.all.is_empty() && sim.inventory.condition(Item::Knife) < Some(1.0));
    fetch(&mut sim);
    let parts = [RAW_MEAT, Item::Fat, Item::Bone, Item::Hide];
    assert_eq!(parts.map(|item| sim.inventory.count(item)), [4, 1, 4, 2]);

    let fire = feet - IVec3::Z * 2;
    sim.world.set(fire, Block::LitCampfire);
    sim.fires.insert(fire, 100.0);
    sim.player.pitch = -0.7;
    let meat = sim.inventory.slots().iter().position(|s| s.is_some_and(|s| s.0 == RAW_MEAT)).unwrap();
    sim.inventory.select(meat);
    assert_eq!(sim.inventory.held(), Some(RAW_MEAT));
    sim.tick(&Input { use_held: true, ..Default::default() });
    assert_eq!((sim.inventory.count(RAW_MEAT), sim.inventory.count(ROAST_MEAT)), (3, 1));
}

#[test]
fn rats_turn_up_also_in_winter() {
    for hours in [12.0, 12.0 + 24.0 * 8.0] {
        let mut sim = common::new(4);
        sim.time = hours / 24.0 * DAY;
        sim.tick(&Input::default());
        // Some that live farther off come near.
        let near = sim.player.pos.xz();
        for rat in sim.animals.ecology.roamers.iter_mut().filter(|r| r.kind == Kind::Rat).take(3) {
            rat.pos = near + Vec2::X * 40.0;
        }
        wait(&mut sim, 90);
        let rats = sim.animals.all.iter().filter(|a| a.kind == Kind::Rat).count();
        assert!((1..=12).contains(&rats), "{rats} in {:?}", sim.season());
        let loaded = common::load(&sim.save(), 4).unwrap();
        assert_eq!(loaded.animals.all.iter().filter(|a| a.kind == Kind::Rat).count(), rats);
    }
}

#[test]
fn rats_run_from_the_player_and_die_at_a_blow() {
    let (mut sim, feet) = flat(DAYTIME, Block::Dirt);
    add(&mut sim, Kind::Rat, feet, 0.0, -1.5);
    sim.player.pitch = -0.8;
    sim.tick(&Input { dig: true, ..Default::default() });
    wait(&mut sim, 3);
    butcher(&mut sim);
    assert_eq!(sim.inventory.count(RAT_MEAT), 1);
    let fire = feet - IVec3::Z * 2;
    sim.world.set(fire, Block::LitCampfire);
    sim.fires.insert(fire, 100.0);
    sim.player.pos = Point::from(feet.as_vec3() + Vec3::new(0.5, 0.001, 0.5));
    sim.player.pitch = -0.7;
    sim.tick(&Input { use_held: true, ..Default::default() });
    assert_eq!((sim.inventory.count(RAT_MEAT), sim.inventory.count(ROAST_RAT)), (0, 1));
    sim.world.set(fire, Block::Air);
    sim.fires.clear();

    add(&mut sim, Kind::Rat, feet, 0.0, -1.5);
    wait(&mut sim, 2);
    assert!(sim.animals.all[0].pos.distance(sim.player.pos) > 4.0);
}

#[test]
fn a_chipmunk_is_less_food_than_a_hare() {
    let (mut sim, feet) = flat(DAYTIME, Block::Dirt);
    add(&mut sim, Kind::Chipmunk, feet, 0.0, -1.5);
    sim.player.pitch = -0.8;
    sim.tick(&Input { dig: true, ..Default::default() });
    wait(&mut sim, 3);
    butcher(&mut sim);
    assert_eq!((sim.inventory.count(CHIPMUNK_MEAT), sim.inventory.count(RAW_MEAT)), (1, 0));
    for cure in Cure::ALL {
        let food = |meat| Item::Meat(meat, cure).food().unwrap();
        assert!(food(Meat::Chipmunk) < food(Meat::Game) / 2.0);
    }
}

#[test]
fn a_spear_only_works_in_hand() {
    let (mut sim, feet) = flat(DAYTIME, Block::Dirt);
    add(&mut sim, Kind::Deer, feet, 0.0, -2.0);
    sim.inventory.add(Item::Spear, 1);
    let hit = |sim: &mut Sim| {
        sim.animals.all[0].pos = Point::from(feet.as_vec3() + Vec3::new(0.5, 0.0, -1.5));
        sim.player.pitch = -0.4;
        let before = sim.animals.all[0].health;
        sim.tick(&Input { dig: true, ..Default::default() });
        for _ in 0..40 {
            sim.tick(&Input::default());
        }
        before - sim.animals.all[0].health
    };
    sim.inventory.select(1);
    let by_hand = hit(&mut sim);
    assert!(by_hand > 0.0 && sim.inventory.condition(Item::Spear) == Some(1.0));
    sim.inventory.select(0);
    assert!(hit(&mut sim) > by_hand && sim.inventory.condition(Item::Spear) < Some(1.0));
}

#[test]
fn prey_flees() {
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
    sim.tick(&Input::default());
    common::settle(&mut sim);
    for _ in 0..60 {
        sim.tick(&Input::default());
    }
    sim.world.add_snow(snow);
    sim.tick(&Input::default());
    let y = (0..8).find(|y| !sim.world.at(pen + IVec3::Y * *y).unwrap().is_solid()).unwrap();
    add(&mut sim, Kind::Deer, pen + IVec3::Y * y, 0.0, 0.0);
    // Next to the pen.
    sim.player.pos = Point::from(pen.as_vec3() + Vec3::new(0.5, 4.0, 5.0));
    let mut out = false;
    for _ in 0..600 {
        sim.tick(&Input::default());
        let from = (sim.animals.all.first().expect("it's near").pos - pen.as_vec3().into() - 0.5).with_y(0.0).abs();
        out |= from.max_element() > 3.6;
    }
    out
}

#[test]
fn a_fence_holds_until_the_snow_is_deep() {
    for fence in [Block::Fence, Block::Gate, Block::ClayWall] {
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
        sim.player.pos.z - gate.z
    };
    assert_eq!(press(&mut sim), Some(Block::Gate));
    let start = sim.player.pos;
    assert!(walk(&mut sim) > 1.0);
    sim.player.pos = start;
    assert_eq!(press(&mut sim), Some(Block::OpenGate));
    // It doesn't close on the player, nor on one right over it.
    for y in [0.0, 1.2] {
        sim.player.pos = Point::from(gate.as_vec3() + Vec3::new(0.5, y + 0.001, 0.8));
        sim.player.pitch = -1.5;
        press(&mut sim);
        assert_eq!(sim.world.at(gate), Some(Block::OpenGate));
    }
    sim.player.pos = start;
    assert!(walk(&mut sim) < -1.0);
    // It's taken whole.
    sim.player.pos = start;
    // At one of its posts.
    sim.player.look_at(gate.as_vec3() + Vec3::new(0.07, 0.5, 0.5));
    for _ in 0..90 {
        sim.tick(&Input { dig: sim.world.at(gate) == Some(Block::OpenGate), ..Default::default() });
    }
    assert_eq!(sim.inventory.count(Item::Block(Block::Gate)), 1);
}

#[test]
fn a_trapdoor_closes_a_hole_until_it_is_opened() {
    let (mut sim, feet) = flat(DAYTIME, Block::Dirt);
    let hole = feet + IVec3::new(0, -1, -2);
    (0..2).for_each(|y| sim.world.set(hole - IVec3::Y * y, Block::Air));
    sim.inventory.add(Item::Block(Block::PineTrapdoor), 1);
    let press = |sim: &mut Sim, at: Vec3| {
        sim.player.look_at(hole.as_vec3() + at);
        sim.tick(&Input { use_held: true, ..Default::default() });
        sim.tick(&Input::default());
        sim.world.at(hole)
    };
    let rests = |sim: &mut Sim| {
        let start = sim.player.pos;
        sim.player.pos = Point::from(hole.as_vec3() + Vec3::new(0.5, 1.01, 0.5));
        (0..40).for_each(|_| sim.tick(&Input::default()));
        let y = sim.player.pos.y - hole.y as f32;
        sim.player.pos = start;
        y
    };
    // At the far side of the hole, where its hinges go: to the north.
    assert_eq!(press(&mut sim, Vec3::new(0.5, 0.7, 0.0)), Some(Block::PineTrapdoor));
    assert!((rests(&mut sim) - 1.0).abs() < 0.01);
    assert_eq!(press(&mut sim, Vec3::new(0.5, 1.0, 0.5)), Some(Block::PineOpenTrapdoor));
    assert!(rests(&mut sim) < -0.9);
    // It's still there to close, hanging down.
    assert_eq!(press(&mut sim, Vec3::new(0.5, 0.7, 0.2)), Some(Block::PineTrapdoor));
}

/// Where there are trees, with nobody else around.
fn forest() -> (Sim, Point) {
    let mut sim = common::new(4);
    sim.animals.spawning = false;
    common::settle(&mut sim);
    let start = sim.player.pos;
    (sim, start)
}

/// Birds on the ground around a point.
fn add_birds(sim: &mut Sim, kind: Kind, start: Point, distance: f32) {
    for i in 0..8 {
        let at = start.xz() + Vec2::from_angle(i as f32) * distance;
        let ground = sim.world.land.ground(at.x.floor() as i32, at.z.floor() as i32);
        sim.animals.all.push(Animal::at(kind, at.with_y(ground as f32 + 1.0)));
    }
}

fn in_tree(sim: &Sim, pos: Point) -> bool {
    let p = pos.floor().as_ivec3();
    (1..=2).any(|dy| sim.world.at(p - IVec3::Y * dy).is_some_and(|b| b.is_leaves() || b.is_log()))
}

#[test]
fn birds_fly_off_into_trees() {
    for kind in [Kind::Grouse, Kind::Jay, Kind::GreatTit] {
        let (mut sim, start) = forest();
        sim.time = DAYTIME;
        add_birds(&mut sim, kind, start, 1.5);
        assert!(wait(&mut sim, 7));
        let gone = |a: &&Animal| a.pos.distance(start) > 10.0 && a.airborne == 0.0 && in_tree(&sim, a.pos);
        let gone = sim.animals.all.iter().filter(gone).count();
        assert!(gone >= 6, "{kind:?} {gone}");
    }
}

#[test]
fn birds_sleep_in_trees() {
    let (mut sim, start) = forest();
    sim.time = NIGHT;
    add_birds(&mut sim, Kind::Grouse, start, 9.0);
    assert!(wait(&mut sim, 30));
    let roosting = sim.animals.all.iter().filter(|a| a.asleep && in_tree(&sim, a.pos)).count();
    assert!(roosting >= 6, "{roosting}");
    // It stays there when it's loaded.
    let loaded = common::load(&sim.save(), 4).unwrap();
    assert_eq!(loaded.animals.all.len(), sim.animals.all.len());
    assert!(loaded.animals.all.iter().zip(&sim.animals.all).all(|(a, b)| a.pos == b.pos && a.asleep == b.asleep));
}

/// A cold night with deep snow.
fn snowy_night(sim: &Sim) -> f64 {
    let (seed, pos) = (sim.world.seed(), sim.player.pos);
    let nights =
        (0..10).flat_map(|year| (10..20).map(move |day| f64::from(year) * YEAR + f64::from(day) * DAY + NIGHT));
    let suits =
        |t: &f64| Weather::new(seed, *t).outdoors(pos.raw()) < -12.0 && Past::new(seed, *t).cover(pos.raw()) > 9.0;
    nights.into_iter().find(suits).expect("there's one")
}

/// Load it on a cold night, with the snow that there is by then.
fn on_cold_night(sim: &Sim) -> Sim {
    let mut sim = common::load(&sim.save(), 4).unwrap();
    sim.animals.spawning = false;
    common::settle(&mut sim);
    assert!(sim.weather().outdoors(sim.player.pos) < -10.0);
    sim
}

/// Let grouse go to sleep there.
fn add_grouse(sim: &mut Sim, start: Point) {
    add_birds(sim, Kind::Grouse, start, 12.0);
    sim.animals.all.iter_mut().for_each(|a| a.food = 0.8);
    assert!(wait(sim, 60));
}

fn under_snow(sim: &Sim) -> usize {
    sim.animals.all.iter().filter(|a| sim.world.is_under_snow(a)).count()
}

#[test]
fn animals_are_quiet_in_storms() {
    let (mut sim, start) = forest();
    let wind = |sim: &Sim| sim.weather().at(sim.player.pos).wind;
    for storm in [false, true] {
        sim.time = 12.5 * DAY;
        while if storm { wind(&sim) < 1.0 } else { wind(&sim) > 0.1 } {
            sim.time += DAY;
        }
        sim.animals.all.clear();
        for (i, kind) in [Kind::Deer, Kind::Jay, Kind::GreatTit].into_iter().enumerate() {
            sim.animals.all.push(Animal::at(kind, start + Vec3::new(18.0, 0.0, i as f32 * 3.0)));
        }
        sim.animals.all.iter_mut().for_each(|a| a.food = 0.8);
        let mut heard = 0;
        for _ in 0..40 * 60 {
            sim.vitals = Default::default();
            sim.tick(&Input::default());
            let calls = |n: &&taiga_sim::Noise| matches!(n.sound, Sound::JayCall | Sound::Song(_) | Sound::Grunt);
            heard += sim.noises.iter().filter(calls).count();
        }
        assert_eq!(heard > 0, !storm, "{heard}");
    }
}

#[test]
fn grouse_sleep_under_deep_snow_on_cold_nights() {
    let (mut sim, start) = forest();
    sim.time = snowy_night(&sim);
    let mut sim = on_cold_night(&sim);
    add_grouse(&mut sim, start);
    assert!(under_snow(&sim) >= 6, "{}", under_snow(&sim));
    // They stay there, also when it's loaded.
    let before = under_snow(&sim);
    assert!(wait(&mut sim, 20));
    assert!(under_snow(&sim) >= before);
    let before = under_snow(&sim);
    let loaded = on_cold_night(&sim);
    assert_eq!(under_snow(&loaded), before);

    // Those that the player gets close to burst out.
    let i = sim.animals.all.iter().position(|a| sim.world.is_under_snow(a)).unwrap();
    let bed = sim.animals.all[i].pos;
    sim.player.pos = bed + Vec3::new(2.5, 2.0, 0.0);
    assert!(wait(&mut sim, 1));
    assert!(!sim.world.is_under_snow(&sim.animals.all[i]));
    assert!(sim.animals.all[i].pos.y > bed.y + 0.5);

    // Also by day, if it's so cold that it would hurt them.
    let is_deadly = |sim: &Sim| sim.weather().outdoors(start) < Kind::Grouse.species().stands;
    sim.time += DAY * 0.6;
    while !is_deadly(&sim) {
        sim.time += DAY;
    }
    assert!(wait(&mut sim, 5));
    assert!(under_snow(&sim) > 0);
    // On others, they're all out.
    while is_deadly(&sim) {
        sim.time += DAY;
    }
    assert!(wait(&mut sim, 5));
    assert!(!sim.animals.all.is_empty());
    assert_eq!(under_snow(&sim), 0);
}

#[test]
fn grouse_sleep_in_trees_without_deep_snow() {
    let (mut sim, start) = forest();
    // It's winter, but time only just jumped there, so no snow has fallen yet.
    sim.time = 11.0 * DAY + NIGHT;
    add_grouse(&mut sim, start);
    assert_eq!(under_snow(&sim), 0);
    assert!(sim.animals.all.iter().filter(|a| a.asleep && in_tree(&sim, a.pos)).count() >= 5);
}

#[test]
fn birds_come_down_to_eat() {
    let (mut sim, start) = forest();
    sim.time = DAYTIME - 0.15 * DAY;
    add_birds(&mut sim, Kind::Grouse, start, 12.0);
    sim.animals.all.iter_mut().for_each(|a| a.food = 0.3);
    assert!(wait(&mut sim, 90));
    let fed = sim.animals.all.iter().filter(|a| a.food > 0.4).count();
    assert!(fed >= 5, "{:?}", sim.animals.all.iter().map(|a| (a.food, a.pos - start)).collect::<Vec<_>>());
}

#[test]
fn songbirds_sing_by_day_and_less_in_winter() {
    let songs = |time: f64| {
        let (mut sim, start) = forest();
        sim.time = time;
        add_birds(&mut sim, Kind::GreatTit, start, 12.0);
        let mut songs = 0;
        for _ in 0..120 * 60 {
            (sim.vitals.food, sim.vitals.warmth, sim.vitals.health) = (100.0, 100.0, 100.0);
            sim.tick(&Input::default());
            songs += sim.noises.iter().filter(|n| matches!(n.sound, Sound::Song(_))).count();
        }
        songs
    };
    let (summer, night, winter) = (songs(DAYTIME), songs(NIGHT), songs(14.0 * DAY + DAYTIME));
    assert!(summer >= 10 && night == 0 && winter * 4 < summer, "{summer} {night} {winter}");
}

#[test]
fn songbirds_live_in_the_woods() {
    let mut sim = common::new(4);
    let songbirds = |sim: &Sim| {
        let near = sim.animals.all.iter().filter(|a| a.kind == Kind::GreatTit).count();
        near + sim.animals.ecology.roamers.iter().filter(|r| r.kind == Kind::GreatTit).count()
    };
    wait(&mut sim, 1);
    let usual = songbirds(&sim);
    assert!(usual > 50, "{usual}");
}

#[test]
fn a_grouse_can_be_speared() {
    let (mut sim, feet) = flat(DAYTIME, Block::Dirt);
    sim.inventory.add(Item::Spear, 1);
    add(&mut sim, Kind::Grouse, feet, 0.0, -3.0);
    sim.player.look(0.0, -0.45);
    sim.tick(&Input { dig: true, ..Default::default() });
    assert!(wait(&mut sim, 4));
    butcher(&mut sim);
    assert_eq!((sim.inventory.count(RAW_MEAT), sim.inventory.count(Item::Feather)), (1, 3));
}

/// How often a sound is heard in some time.
fn count(sim: &mut Sim, sound: Sound, seconds: u32) -> usize {
    let mut heard = 0;
    for _ in 0..seconds * 60 {
        (sim.vitals.food, sim.vitals.warmth) = (100.0, 100.0);
        sim.tick(&Input::default());
        heard += sim.noises.iter().filter(|n| n.sound == sound).count();
    }
    heard
}

#[test]
fn birds_call() {
    for (kind, sound) in [(Kind::Grouse, Sound::GrouseCall), (Kind::Jay, Sound::JayCall)] {
        let (mut sim, start) = forest();
        (sim.time, sim.forced_weather) = (DAYTIME, taiga_sim::Forced::named("clear"));
        add_birds(&mut sim, kind, start, 12.0);
        let calls = count(&mut sim, sound, 60);
        assert!((10..60).contains(&calls), "{kind:?} {calls}");
        sim.time = NIGHT;
        wait(&mut sim, 30);
        assert_eq!(count(&mut sim, sound, 30), 0, "{kind:?}");
    }
}

#[test]
fn jays_scream_at_danger() {
    let dangers = [Kind::Wolf, Kind::Bear, Kind::Eagle, Kind::Owl].map(|k| (Some(k), true));
    for (danger, screams) in [(None, false), (Some(Kind::Deer), false)].into_iter().chain(dangers) {
        // At dusk, when owls are up too.
        let (mut sim, feet) = flat(19.5 / 24.0 * DAY, Block::Dirt);
        // Away from the player.
        sim.player.pos.y -= 3.0;
        for (x, z) in [(-1, 0), (1, 0), (0, -1), (0, 1), (0, 0)] {
            for y in -3..0 {
                let block = if (x, z) == (0, 0) && y < -1 { Block::Air } else { Block::Stone };
                sim.world.set(feet + IVec3::new(x, y, z), block);
            }
        }
        add(&mut sim, Kind::Jay, feet, -10.0, 0.0);
        if let Some(kind) = danger {
            add(&mut sim, kind, feet, -10.0, 12.0);
        }
        assert_eq!(count(&mut sim, Sound::JayScream, 1) > 0, screams, "{danger:?}");
    }
}

#[test]
fn jays_get_used_to_the_player() {
    let (mut sim, feet) = flat(DAYTIME, Block::Dirt);
    add(&mut sim, Kind::Jay, feet, 0.0, 12.0);
    assert_eq!(count(&mut sim, Sound::JayScream, 1), 1);
    assert_eq!(count(&mut sim, Sound::JayScream, 20), 0);
}

#[test]
fn every_bird_nests_and_gives_feathers() {
    for kind in Kind::ALL.into_iter().filter(|k| k.flies() && *k != Kind::Bat) {
        assert!(kind.nests().is_some(), "{kind:?}");
        let feathers = |(item, count): (Item, u32)| item == Item::Feather && count > 0;
        assert!(Animal::at(kind, Vec3::ZERO).gives().into_iter().any(feathers), "{kind:?}");
    }
}

#[test]
fn screams_alarm_others() {
    for jay in [false, true] {
        let (mut sim, feet) = flat(DAYTIME, Block::Dirt);
        // Too far to notice the player themselves.
        for (kind, x) in [(Kind::Deer, 0.0), (Kind::Hare, 3.0)] {
            add(&mut sim, kind, feet, x, 10.0);
        }
        if jay {
            add(&mut sim, Kind::Jay, feet, -12.0, 8.0);
        }
        let player = sim.player.pos;
        let before: Vec<_> = sim.animals.all[..2].iter().map(|a| a.pos.distance(player)).collect();
        assert!(wait(&mut sim, 1));
        for (animal, before) in sim.animals.all[..2].iter().zip(before) {
            let fled = animal.pos.distance(player) - before;
            assert_eq!(fled > 1.5, jay, "{:?} {fled}", animal.kind);
        }
    }
}

#[test]
fn bears_go_for_who_comes_close() {
    for (distance, alive) in [(4.0, false), (9.0, true)] {
        let (mut sim, feet) = flat(DAYTIME, Block::Stone);
        add(&mut sim, Kind::Bear, feet, 0.0, distance);
        assert_eq!(wait(&mut sim, 20), alive, "{distance}");
        if !alive {
            assert_eq!(sim.death, Some("A bear killed you."));
            assert_eq!(common::load(&sim.save(), 3).unwrap().death, sim.death);
        }
    }
}

#[test]
fn bears_only_stand_and_warn_until_they_starve() {
    for (food, stays) in [(0.6, true), (0.1, false)] {
        let (mut sim, feet) = flat(DAYTIME, Block::Stone);
        add(&mut sim, Kind::Bear, feet, 0.0, 9.0);
        sim.animals.all[0].food = food;
        let from = sim.animals.all[0].pos;
        wait(&mut sim, 20);
        let moved = sim.animals.all[0].pos.distance(from);
        assert_eq!(moved < 0.5, stays, "{food}: {moved}");
    }
}

#[test]
fn walls_and_fire_keep_bears_off() {
    for fire in [false, true] {
        let (mut sim, feet) = flat(DAYTIME, Block::Stone);
        add(&mut sim, Kind::Bear, feet, 0.0, 2.0);
        sim.player.look(std::f32::consts::PI, -0.4);
        hold(&mut sim, 0.1);
        assert!(sim.animals.all[0].health < Kind::Bear.health());
        sim.vitals.health = 100.0;
        if fire {
            light(&mut sim, feet + IVec3::new(1, 0, 1));
        } else {
            for p in (-1..=1).flat_map(|x| (-1..=1).flat_map(move |z| (0..3).map(move |y| IVec3::new(x, y, z)))) {
                if p.with_y(0) != IVec3::ZERO || p.y == 2 {
                    sim.world.set(feet + p, Block::Planks);
                }
            }
        }
        // It was hit before that.
        sim.animals.all[0].pos.z += 2.0;
        assert!(wait(&mut sim, 30), "fire: {fire}");
        assert_eq!(sim.vitals.health, 100.0);
    }
}

/// Hold the button for this many seconds, and let go.
fn hold(sim: &mut Sim, seconds: f32) {
    for _ in 0..=(seconds * 60.0) as u32 {
        sim.tick(&Input { dig: true, ..Default::default() });
    }
    sim.tick(&Input::default());
}

#[test]
fn a_thrown_spear_hurts_and_can_be_fetched() {
    let (mut sim, feet) = flat(DAYTIME, Block::Dirt);
    sim.inventory.add(Item::Spear, 1);
    add(&mut sim, Kind::Wolf, feet, 0.0, -10.0);
    sim.player.look(0.0, -0.05);
    // Not before it's let go of.
    for _ in 0..60 {
        sim.animals.all[0].pos = Point::from(feet.as_vec3() + Vec3::new(0.5, 0.0, -9.5));
        sim.tick(&Input { dig: true, ..Default::default() });
    }
    assert!(sim.drops.is_empty() && sim.inventory.count(Item::Spear) == 1);
    sim.tick(&Input::default());
    assert!(sim.drops[0].flying && sim.inventory.count(Item::Spear) == 0);
    for _ in 0..60 {
        if !sim.drops[0].flying {
            break;
        }
        sim.animals.all[0].pos = Point::from(feet.as_vec3() + Vec3::new(0.5, 0.0, -9.5));
        sim.tick(&Input::default());
    }
    assert_eq!(sim.animals.all[0].health, Kind::Wolf.health() - 30.0);
    sim.animals.all.clear();
    wait(&mut sim, 2);
    assert_eq!(sim.drops.len(), 1);
    sim.player.pos = sim.drops[0].pos;
    sim.tick(&Input::default());
    assert_eq!(sim.inventory.count(Item::Spear), 1);
    assert!(sim.inventory.condition(Item::Spear) < Some(1.0));
}

#[test]
fn a_quick_click_stabs() {
    let (mut sim, feet) = flat(DAYTIME, Block::Dirt);
    sim.inventory.add(Item::Spear, 1);
    add(&mut sim, Kind::Bear, feet, 0.0, -2.0);
    sim.player.look(0.0, -0.4);
    hold(&mut sim, 0.1);
    assert_eq!(sim.animals.all[0].health, Kind::Bear.health() - 20.0);
    assert!(sim.drops.is_empty() && sim.inventory.count(Item::Spear) == 1);
}

#[test]
fn bears_give_a_lot_of_fur() {
    let (mut sim, feet) = flat(DAYTIME, Block::Dirt);
    sim.inventory.add(Item::Spear, 1);
    add(&mut sim, Kind::Bear, feet, 0.0, -2.0);
    sim.animals.all[0].health = 1.0;
    sim.player.look(0.0, -0.4);
    hold(&mut sim, 0.1);
    wait(&mut sim, 3);
    butcher(&mut sim);
    assert_eq!((sim.inventory.count(Item::Fur), sim.inventory.count(Item::Hide)), (5, 0));
}

#[test]
fn a_thrown_spear_sticks_in_the_ground_but_not_in_walls() {
    for wall in [false, true] {
        let (mut sim, feet) = flat(DAYTIME, Block::Dirt);
        sim.inventory.add(Item::Spear, 2);
        sim.inventory.wear(Item::Spear, 3);
        if wall {
            for (x, y) in (-2..=2).flat_map(|x| (0..8).map(move |y| (x, y))) {
                sim.world.set(feet + IVec3::new(x, y, -5), Block::Planks);
            }
        }
        sim.player.look(0.0, if wall { 0.3 } else { -0.2 });
        hold(&mut sim, 0.5);
        wait(&mut sim, 3);
        // The one that was used is the one that's thrown.
        assert!(sim.inventory.count(Item::Spear) == 1 && sim.inventory.condition(Item::Spear) == Some(1.0));
        let spear = &sim.drops[0];
        assert!(!spear.flying && spear.points.is_none() == wall);
        assert!((spear.pos.y - feet.y as f32).abs() < 0.01, "{}", spear.pos.y);
        assert!(!wall || spear.pos.z - feet.z > -4.0);
        let loaded = common::load(&sim.save(), 3).unwrap();
        assert_eq!(loaded.drops[0].points.is_some(), !wall);
    }
}

#[test]
fn a_spear_is_not_thrown_by_accident() {
    let (mut sim, _) = flat(DAYTIME, Block::Dirt);
    sim.inventory.add(Item::Spear, 1);
    let dig = Input { dig: true, ..Default::default() };
    // Taken in hand while digging, put away, lowered with the other button, or as the game is paused.
    let cases: [fn(&mut Sim, u32); 4] = [
        |sim, i| sim.inventory.select(usize::from(i < 10)),
        |sim, i| sim.inventory.select(usize::from(i > 30)),
        |sim, i| {
            if i == 30 {
                sim.tick(&Input { dig: true, use_held: true, ..Default::default() });
            }
        },
        |sim, i| {
            if i == 30 {
                sim.hold_still();
            }
        },
    ];
    for case in cases {
        sim.inventory.select(0);
        sim.tick(&Input::default());
        for i in 0..60 {
            case(&mut sim, i);
            sim.tick(&dig);
        }
        sim.tick(&Input::default());
        assert_eq!(sim.inventory.count(Item::Spear), 1);
    }
}

/// With a bow and 4 arrows, which are made.
fn archer() -> (Sim, IVec3) {
    let (mut sim, feet) = flat(DAYTIME, Block::Dirt);
    for (item, count) in [(Item::Rawhide, 1), (Item::Stick, 4), (Item::Rock, 1), (Item::Feather, 1)] {
        sim.inventory.add(item, count);
    }
    for item in [Item::Bow, Item::Arrow] {
        let recipe = RECIPES.iter().find(|r| r.makes.0 == item).expect("it can be made");
        assert!(sim.inventory.craft(recipe));
    }
    assert_eq!(sim.inventory.count(Item::Arrow), 4);
    let slot = sim.inventory.slots().iter().position(|s| s.is_some_and(|s| s.0 == Item::Bow)).unwrap();
    sim.inventory.select(slot);
    (sim, feet)
}

#[test]
fn deer_are_hunted_with_a_bow() {
    let (mut sim, feet) = archer();
    let there = feet.as_vec3() + Vec3::new(0.5, 0.0, -11.5);
    sim.animals.all.push(Animal::at(Kind::Deer, there));
    sim.player.look(0.0, -0.05);
    for shots in 1..=2 {
        sim.animals.all[0].pos = there.into();
        hold(&mut sim, 1.2);
        assert_eq!(sim.inventory.count(Item::Arrow), 4 - shots);
        assert!(sim.drops.last().is_some_and(|d| d.item == Item::Arrow && d.flying));
        while sim.drops.iter().any(|d| d.flying) {
            sim.animals.all[0].pos = there.into();
            sim.tick(&Input::default());
        }
        assert_eq!(sim.animals.all[0].is_dead(), shots == 2);
    }
    assert!(sim.inventory.condition(Item::Bow) < Some(1.0));
    // The arrows can be fetched.
    wait(&mut sim, 3);
    butcher(&mut sim);
    assert_eq!(sim.inventory.count(Item::Arrow), 4);
    assert!(sim.inventory.count(RAW_MEAT) > 0);
}

#[test]
fn a_bow_shoots_farther_the_more_it_is_drawn() {
    let far = |seconds: f32| {
        let (mut sim, feet) = archer();
        sim.player.look(0.0, -0.1);
        hold(&mut sim, seconds);
        wait(&mut sim, 3);
        let [arrow] = &sim.drops[..] else { return None };
        // It sticks in the ground, also after loading.
        assert!(!arrow.flying && arrow.points.is_some());
        assert!(common::load(&sim.save(), 3).unwrap().drops[0].points.is_some());
        Some(-(arrow.pos.z - feet.z))
    };
    // A quick click doesn't shoot.
    assert_eq!(far(0.1), None);
    assert!(far(0.4).unwrap() + 2.0 < far(1.2).unwrap());
}

#[test]
fn a_bow_is_not_shot_by_accident() {
    let (mut sim, _) = archer();
    let bow = sim.inventory.selected();
    let spear = sim.inventory.slots().iter().position(Option::is_none).unwrap();
    sim.inventory.add(Item::Spear, 1);
    let dig = Input { dig: true, ..Default::default() };
    // After a spear was about to be thrown, or lowered with the other button.
    for lowers in [false, true] {
        sim.inventory.select(if lowers { bow } else { spear });
        for _ in 0..40 {
            sim.tick(&dig);
        }
        sim.inventory.select(bow);
        sim.tick(&Input { dig: true, use_held: lowers, ..Default::default() });
        sim.tick(&dig);
        sim.tick(&Input::default());
        assert!(sim.drops.is_empty() && sim.inventory.count(Item::Arrow) == 4);
    }
    // Without arrows, nothing is.
    sim.inventory.take(Item::Arrow, 4);
    sim.player.look(0.0, 0.5);
    hold(&mut sim, 1.2);
    assert!(sim.drops.is_empty() && sim.inventory.condition(Item::Bow) == Some(1.0));
}

#[test]
fn bears_hunt_deer_until_they_are_fat() {
    for (food, hunts) in [(0.3, true), (0.95, false)] {
        let (mut sim, feet) = flat(DAYTIME, Block::Stone);
        // Out of sight, on a pillar, and farther from the bear than the deer is.
        let pillar = IVec3::new(13, 0, 13);
        sim.player.pos += (pillar + IVec3::Y * 20).as_vec3();
        add(&mut sim, Kind::Bear, feet, -3.0, 0.0);
        add(&mut sim, Kind::Deer, feet, 3.0, 0.0);
        sim.animals.all[0].food = food;
        for p in (-5..=5).flat_map(|i| [(i, -5), (i, 5), (-5, i), (5, i)]) {
            (0..4).for_each(|y| sim.world.set(feet + IVec3::new(p.0, y, p.1), Block::Stone));
        }
        (0..20).for_each(|y| sim.world.set(feet + pillar + IVec3::Y * y, Block::Stone));
        assert!(wait(&mut sim, 60));
        let deer = sim.animals.all.iter().any(|a| a.kind == Kind::Deer);
        assert_eq!(!deer, hunts, "{food}");
        assert!(sim.animals.all[0].food >= food && sim.drops.is_empty());
        assert!(!hunts || sim.animals.all[0].food > food + 0.05);
    }
}

#[test]
fn bears_that_dont_hibernate_hunt_the_player_on_winter_nights() {
    let winter = taiga_sim::climate::WINTER + 2.0 * DAY;
    for (time, food, comes) in [(NIGHT, 0.4, false), (winter + NIGHT, 0.4, true), (winter + NIGHT, 0.9, false)] {
        let (mut sim, feet) = flat(time, Block::Stone);
        add(&mut sim, Kind::Bear, feet, 0.0, 13.0);
        sim.animals.all[0].food = food;
        assert_eq!(!wait(&mut sim, 20), comes, "{time} {food}");
    }
}

#[test]
fn fat_bears_give_more_meat() {
    let meat = |food: f32| {
        let (mut sim, feet) = flat(DAYTIME, Block::Dirt);
        add(&mut sim, Kind::Bear, feet, 0.0, -2.0);
        (sim.animals.all[0].food, sim.animals.all[0].health) = (food, 0.0);
        wait(&mut sim, 3);
        butcher(&mut sim);
        sim.inventory.count(RAW_MEAT)
    };
    assert!(meat(1.0) >= 2 * meat(0.2), "{} {}", meat(1.0), meat(0.2));
}

#[test]
fn geese_can_be_shot_out_of_a_flock() {
    let (mut sim, feet) = archer();
    let there = feet.as_vec3() + Vec3::new(0.5, 1.2, -7.5);
    sim.add_flock(there.into(), 3, true, None);
    sim.player.look(0.0, 0.0);
    hold(&mut sim, 1.2);
    while sim.drops.iter().any(|d| d.flying) {
        sim.animals.flocks[0].geese.iter_mut().for_each(|g| g.pos = there.into());
        sim.tick(&Input::default());
    }
    assert_eq!(sim.animals.flocks[0].geese.len(), 2);
    assert!(sim.animals.all.len() == 1 && sim.animals.all[0].is_dead());
}

#[test]
fn full_animals_leave_crops_alone() {
    let eats = |food: f32| {
        let (mut sim, feet) = flat(DAYTIME, Block::Grass);
        sim.player.pos += Vec3::new(13.0, 0.0, 13.0);
        let field = feet - IVec3::new(8, 0, 8);
        sim.world.set(field - IVec3::Y, Block::Soil);
        sim.world.set(field, Block::Barley1);
        sim.crops.insert(field, Default::default());
        let mut deer = Animal::at(Kind::Deer, field.as_vec3() + Vec3::new(4.5, 0.0, 0.5));
        deer.food = food;
        sim.animals.all.push(deer);
        (0..20).any(|_| {
            wait(&mut sim, 1);
            sim.world.at(field) == Some(Block::Air)
        })
    };
    assert!(eats(0.5));
    assert!(!eats(1.0));
}

/// Put a wall here.
fn wall(sim: &mut Sim, feet: IVec3, height: i32, columns: impl IntoIterator<Item = (i32, i32)>) {
    for (x, z) in columns {
        (0..height).for_each(|y| sim.world.set(feet + IVec3::new(x, y, z), Block::Planks));
    }
}

#[test]
fn wolves_and_bears_get_out_of_a_dead_end_to_the_player() {
    for kind in [Kind::Wolf, Kind::Bear] {
        let (mut sim, feet) = flat(NIGHT, Block::Stone);
        add(&mut sim, kind, feet, 0.0, 4.0);
        // It's hungry, or angry as it saw the player so close.
        sim.animals.all[0].food = 0.1;
        sim.tick(&Input::default());
        // It's open away from the player.
        let sides = (3..=9).flat_map(|z| [(-3, z), (3, z)]);
        wall(&mut sim, feet, 4, (-3..=3).map(|x| (x, 3)).chain(sides));
        assert!((0..15).any(|_| !wait(&mut sim, 1) || sim.vitals.health < 100.0), "{kind:?}");
    }
}

#[test]
fn wolves_and_bears_run_around_corners() {
    for kind in [Kind::Wolf, Kind::Bear] {
        let (mut sim, feet) = flat(NIGHT, Block::Stone);
        add(&mut sim, kind, feet, 0.4, 4.0);
        // It's hungry, or angry as it saw the player so close.
        sim.animals.all[0].food = 0.1;
        sim.tick(&Input::default());
        // A passage that's as wide as a bear, nearly.
        wall(&mut sim, feet, 4, (-2..=2).flat_map(|x| [(x, -2), (x, 6)]));
        wall(&mut sim, feet, 4, (-2..=6).flat_map(|z| [(-3, z), (3, z)]));
        wall(&mut sim, feet, 4, (-2..=1).map(|x| (x, 3)));
        wall(&mut sim, feet, 4, (-1..=2).map(|x| (x, 1)));
        assert!((0..6).any(|_| !wait(&mut sim, 1) || sim.vitals.health < 100.0), "{kind:?}");
    }
}

#[test]
fn armor_takes_some_of_a_bite() {
    // How much the first bite takes, and what's left of the armor.
    let bitten = |armor: Option<Item>| {
        let (mut sim, feet) = flat(NIGHT, Block::Stone);
        if let Some(armor) = armor {
            sim.inventory.add(armor, 1);
            sim.inventory.send_across(0);
        }
        add(&mut sim, Kind::Wolf, feet, 0.0, 2.0);
        sim.animals.all[0].food = 0.1;
        let bites = (0..15 * 60).any(|_| {
            sim.tick(&Input::default());
            sim.vitals.health < 100.0
        });
        assert!(bites);
        (100.0 - sim.vitals.health, sim.inventory.condition_in(ARMOR))
    };
    let (bare, (armored, left)) = (bitten(None).0, bitten(Some(Item::Armor(Metal::Copper))));
    assert!((bare / armored - 1.2).abs() < 0.01 && left.is_some_and(|l| l < 1.0), "{bare} {armored} {left:?}");
}

#[test]
fn wolves_run_around_a_wall_to_fight_a_bear() {
    let (mut sim, feet) = flat(DAYTIME, Block::Stone);
    go_down(&mut sim, feet);
    add(&mut sim, Kind::Bear, feet, 0.0, 4.0);
    add(&mut sim, Kind::Wolf, feet, 0.0, 7.0);
    sim.animals.all.iter_mut().for_each(|a| a.food = 1.0);
    // They're angry at each other by now.
    sim.tick(&Input::default());
    wall(&mut sim, feet, 4, (-4..=4).map(|x| (x, 5)));
    assert!((0..8).any(|_| {
        wait(&mut sim, 1);
        sim.animals.all.iter().any(|a| a.health < a.kind.health())
    }));
}

#[test]
fn birds_fly_out_of_a_house_by_the_door() {
    for open in [true, false] {
        let (mut sim, feet) = flat(DAYTIME, Block::Stone);
        sim.player.pos = sim.world.prepare(feet.x + 4, feet.z);
        let sides = (-2i32..=2).flat_map(|x| (-2i32..=2).map(move |z| (x, z)));
        for (x, z) in sides {
            let edge = x.abs().max(z.abs()) == 2;
            (0..=3).filter(|y| edge || *y == 3).for_each(|y| sim.world.set(feet + IVec3::new(x, y, z), Block::Planks));
        }
        if open {
            // Toward the player, who it flies away from.
            (0..2).for_each(|y| sim.world.set(feet + IVec3::new(2, y, 0), Block::Air));
        }
        add(&mut sim, Kind::Grouse, feet, 0.0, 0.0);
        let mut out = false;
        for _ in 0..20 * 60 {
            (sim.vitals.food, sim.vitals.warmth) = (100.0, 100.0);
            sim.tick(&Input::default());
            let bird = &sim.animals.all[0];
            out |= (bird.pos - feet.as_vec3().into()).xz().abs().max_element() > 4.0;
        }
        assert_eq!(out, open);
    }
}

#[test]
fn animals_know_which_crops_they_can_get_to() {
    for kind in [Kind::Deer, Kind::Hare] {
        for fence in [Block::Fence, Block::OpenGate] {
            let (mut sim, feet) = flat(DAYTIME, Block::Stone);
            sim.player.pos = sim.world.prepare(feet.x + 40, feet.z);
            for (x, z) in (-2i32..=2).flat_map(|x| (-2i32..=2).map(move |z| (x, z))) {
                if x.abs().max(z.abs()) == 2 {
                    // Open only on the far side.
                    let block = if (x, z) == (0, -2) { fence } else { Block::Fence };
                    sim.world.set(feet + IVec3::new(x, 0, z), block);
                }
            }
            sim.world.set(feet, Block::Barley1);
            sim.crops.insert(feet, Default::default());
            add(&mut sim, kind, feet, 0.0, 4.0);
            sim.animals.all[0].food = 0.3;
            let (mut farthest, mut jumps, mut eaten): (f32, _, _) = (0.0, 0, false);
            for _ in 0..40 * 60 {
                (sim.vitals.food, sim.vitals.warmth) = (100.0, 100.0);
                sim.animals.all[0].food = 0.3;
                sim.tick(&Input::default());
                let animal = &sim.animals.all[0];
                farthest = farthest.max((animal.pos - feet.as_vec3().into()).xz().length());
                jumps += usize::from(animal.velocity.y > 8.0);
                eaten |= !sim.world.at(feet).unwrap().is_crop();
            }
            assert_eq!(eaten, fence == Block::OpenGate, "{kind:?} {fence:?}");
            assert!(eaten || farthest > 7.0, "{kind:?} stays at the fence: {farthest}");
            assert!(eaten || jumps == 0, "{kind:?} jumps at the fence");
        }
    }
}

/// Put the player in a mine, far below.
fn go_down(sim: &mut Sim, feet: IVec3) {
    let mine = feet - IVec3::Y * 20;
    for p in (-3..=3).flat_map(|x| (-3..=3).flat_map(move |z| (-2..=20).map(move |y| IVec3::new(x, y, z)))) {
        let inside = p.x.abs().max(p.z.abs()) < 2 && (0..2).contains(&p.y);
        if mine.y + p.y < feet.y {
            sim.world.set(mine + p, if inside { Block::Air } else { Block::Stone });
        }
    }
    sim.player.pos = Point::from(mine.as_vec3() + Vec3::new(0.5, 0.001, 0.5));
}

#[test]
fn wolves_do_not_notice_who_is_in_a_mine_far_below() {
    for mine in [false, true] {
        let (mut sim, feet) = flat(NIGHT, Block::Dirt);
        if mine {
            go_down(&mut sim, feet);
        }
        add_pack(&mut sim, feet);
        let mut heard = 0;
        for _ in 0..20 * 60 {
            (sim.vitals.food, sim.vitals.warmth, sim.vitals.health) = (100.0, 100.0, 100.0);
            sim.tick(&Input::default());
            heard += sim.noises.iter().filter(|n| matches!(n.sound, Sound::Growl | Sound::Howl)).count();
        }
        assert_eq!(heard == 0, mine, "{heard}");
    }
}

#[test]
fn bears_and_wolves_fight_each_other() {
    let (mut sim, feet) = flat(DAYTIME, Block::Stone);
    go_down(&mut sim, feet);
    add(&mut sim, Kind::Bear, feet, 0.0, 6.0);
    add(&mut sim, Kind::Wolf, feet, 0.0, 9.0);
    sim.animals.all.iter_mut().for_each(|a| a.food = 1.0);
    let (mut bear, mut wolf) = (f32::MAX, f32::MAX);
    for _ in 0..20 * 60 {
        sim.vitals.health = 100.0;
        sim.tick(&Input::default());
        for a in &sim.animals.all {
            let least = if a.kind == Kind::Bear { &mut bear } else { &mut wolf };
            *least = least.min(a.health);
        }
    }
    assert!(wolf < Kind::Wolf.health() && bear < Kind::Bear.health(), "{wolf} {bear}");
}

#[test]
fn a_bear_that_a_wolf_bit_does_not_blame_the_player() {
    let (mut sim, feet) = flat(DAYTIME, Block::Stone);
    add(&mut sim, Kind::Bear, feet, 0.0, 8.0);
    add(&mut sim, Kind::Wolf, feet, 0.0, 10.5);
    let mut bitten = false;
    for _ in 0..20 {
        assert!(wait(&mut sim, 1));
        bitten |= sim.animals.all.iter().any(|a| a.kind == Kind::Bear && a.health < Kind::Bear.health());
    }
    assert!(bitten);
    assert_eq!(sim.vitals.health, 100.0);
}

#[test]
fn a_bear_that_the_player_hurt_from_afar_goes_for_them() {
    let (mut sim, feet) = flat(DAYTIME, Block::Dirt);
    sim.inventory.add(Item::Spear, 1);
    add(&mut sim, Kind::Bear, feet, 0.0, -10.0);
    sim.animals.all[0].food = 1.0;
    sim.player.look(0.0, -0.05);
    hold(&mut sim, 1.0);
    for _ in 0..60 {
        sim.tick(&Input::default());
    }
    assert!(sim.animals.all[0].health < Kind::Bear.health());
    wait(&mut sim, 10);
    assert!(sim.vitals.health < 100.0);
}
