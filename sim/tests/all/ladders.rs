use crate::common;
use glam::{IVec3, Vec2, Vec3};
use taiga_sim::{Block, Input, Item, Metal, Player, Point, Sim, Tool};

const UP: Input = Input { walk: Vec2::Y, ..IDLE };
const IDLE: Input = Input {
    walk: Vec2::ZERO,
    jump: false,
    run: false,
    crouch: false,
    hop: false,
    dig: false,
    use_held: false,
    flies: 0.0,
};

/// On flat ground, looking north at a wall of planks that's right ahead, 5 blocks high and 10 thick.
fn by_wall() -> (Sim, IVec3) {
    let mut sim = common::new(3);
    sim.animals.spawning = false;
    sim.flows = false;
    let feet = sim.entities.me.player.pos.floor().as_ivec3();
    for (x, z) in (-5..=5).flat_map(|x| (-10..=5).map(move |z| (x, z))) {
        for y in -2..12 {
            let is_wall = (-10..0).contains(&z) && (0..5).contains(&y);
            let block = if y < 0 { Block::Dirt } else { Block::Air };
            sim.world.set(feet + IVec3::new(x, y, z), if is_wall { Block::Planks } else { block });
        }
    }
    sim.entities.me.player = Player::at(feet.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
    (sim, feet)
}

fn ticks(sim: &mut Sim, count: u32, input: Input) {
    (0..count).for_each(|_| sim.tick(&input));
}

/// Put up a ladder from the ground, climb it onto the wall, and take away what it's on.
#[test]
fn built_climbed_and_brought_down() {
    let (mut sim, feet) = by_wall();
    let ladder = Item::Block(Block::Ladder);
    sim.entities.me.inventory.add(ladder, 5);
    let ladders = |sim: &Sim| (0..8).filter(|&y| sim.world.at(feet + IVec3::Y * y) == Some(Block::Ladder)).count();
    // All from the same place, at the wall and then at the ladder itself.
    sim.entities.me.player.pitch = -0.8;
    for _ in 0..5 {
        ticks(&mut sim, 1, Input { use_held: true, ..IDLE });
        ticks(&mut sim, 1, IDLE);
    }
    assert_eq!((ladders(&sim), sim.entities.me.inventory.count(ladder)), (5, 0));

    ticks(&mut sim, 60, UP);
    let up = |sim: &Sim| sim.entities.me.player.pos.y - feet.y as f32;
    assert!((1.5..3.0).contains(&up(&sim)), "{}", up(&sim));
    assert!(sim.entities.me.player.hold.is_some_and(|hold| hold.firm == 1.0 && hold.on == IVec3::NEG_Z));
    // Holding on.
    ticks(&mut sim, 30, Input { crouch: true, ..IDLE });
    let held = up(&sim);
    ticks(&mut sim, 60, Input { crouch: true, ..IDLE });
    assert!((up(&sim) - held).abs() < 0.01, "{held} {}", up(&sim));
    ticks(&mut sim, 30, IDLE);
    assert!(up(&sim) < held - 0.5);
    ticks(&mut sim, 150, UP);
    assert!(sim.entities.me.player.on_ground && (up(&sim) - 5.0).abs() < 0.1, "{}", up(&sim));
    assert_eq!(sim.entities.me.player.hold, None);

    // Only what hung on that block.
    sim.world.set(feet + IVec3::new(0, 2, -1), Block::Air);
    ticks(&mut sim, 2, IDLE);
    assert_eq!(ladders(&sim), 4);
    assert_eq!(sim.entities.drops.iter().filter(|d| d.item() == ladder).count(), 1);
}

/// Only the player moves.
#[test]
fn climbs_onto_what_is_covered_in_snow() {
    for snow in [Block::Snow1, Block::Snow3, Block::Snow6] {
        let (mut sim, feet) = by_wall();
        for y in 0..5 {
            sim.world.set(feet + IVec3::Y * y, Block::Ladder);
        }
        (-10..0).for_each(|z| sim.world.set(feet + IVec3::new(0, 5, z), snow));
        (0..180).for_each(|_| sim.entities.me.player.tick(&sim.around.world, &UP));
        let went = sim.entities.me.player.pos - Point::from(feet.as_vec3());
        assert!(went.y > 5.0 && went.z < -0.5, "{snow:?}: {went}");
    }
}

/// Only the player moves.
#[test]
fn ladders_catch_those_who_fall() {
    let (mut sim, feet) = by_wall();
    // How fast they are as they land.
    let lands = |sim: &Sim| {
        let mut player = Player::at(feet.as_vec3() + Vec3::new(0.5, 11.0, 0.5));
        let mut speed = 0.0;
        while !player.on_ground {
            speed = -player.velocity.y;
            player.tick(&sim.world, &IDLE);
        }
        speed
    };
    assert!(lands(&sim) > 20.0);
    (0..5).for_each(|y| sim.world.set(feet + IVec3::Y * y, Block::Ladder));
    assert!(lands(&sim) < 4.0, "{}", lands(&sim));
}

/// Up a face of granite with earth and snow on top, along it, and down again, with a pick in each hand.
#[test]
fn faces_are_climbed_with_a_pick_in_each_hand() {
    let (mut sim, feet) = by_wall();
    for (x, z) in (-5..=5).flat_map(|x| (-10..0).map(move |z| (x, z))) {
        (0..4).for_each(|y| sim.world.set(feet + IVec3::new(x, y, z), Block::Granite));
        sim.world.set(feet + IVec3::new(x, 4, z), Block::Dirt);
        sim.world.set(feet + IVec3::new(x, 5, z), Block::Snow3);
    }
    let pick = Item::Tool(Tool::ClimbingPick, Metal::Copper);
    let (hold, up) = (Input { use_held: true, ..IDLE }, Input { use_held: true, ..UP });
    let went = |sim: &Sim| sim.entities.me.player.pos - Point::from(feet.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
    // One isn't enough.
    sim.entities.me.inventory.add(pick, 1);
    ticks(&mut sim, 60, up);
    assert!(went(&sim).y < 0.1, "{}", went(&sim));
    sim.entities.me.inventory.swap_hands();
    sim.entities.me.inventory.add(pick, 1);
    assert!(sim.entities.me.inventory.holds(pick) && sim.entities.me.inventory.off_hand() == Some(pick));

    ticks(&mut sim, 150, up);
    let climbed = went(&sim).y;
    assert!((1.5..2.5).contains(&climbed), "{climbed}");
    // They stay there, and dig nothing.
    ticks(&mut sim, 30, hold);
    let held = went(&sim);
    ticks(&mut sim, 60, Input { dig: true, ..hold });
    assert!(went(&sim).distance(held) < 0.02 && sim.entities.me.hands.digging().is_none(), "{held} {}", went(&sim));
    // Along it, and no further than it goes.
    ticks(&mut sim, 90, Input { walk: Vec2::X, ..hold });
    assert!((1.0..1.6).contains(&(went(&sim).x - held.x)) && (went(&sim).y - held.y).abs() < 0.05, "{}", went(&sim));
    ticks(&mut sim, 420, Input { walk: Vec2::X, ..hold });
    assert!((went(&sim).x - 5.0).abs() < 0.6 && (went(&sim).y - held.y).abs() < 0.05, "{}", went(&sim));
    ticks(&mut sim, 60, Input { walk: Vec2::NEG_Y, ..hold });
    assert!((0.6..1.1).contains(&(held.y - went(&sim).y)), "{}", went(&sim));
    let worn = sim.entities.me.inventory.condition(pick).expect("it wears");
    assert!(worn < 1.0 && worn > 0.9, "{worn}");
    // Whoever lets go falls.
    ticks(&mut sim, 60, IDLE);
    assert!(sim.entities.me.player.on_ground && went(&sim).y < 0.1);

    ticks(&mut sim, 480, up);
    assert!(sim.entities.me.player.on_ground && went(&sim).y > 4.9, "{}", went(&sim));
}

/// Rock that juts out by a block.
#[test]
fn whoever_climbs_down_to_the_end_of_a_face_in_the_air_hangs_there() {
    let (mut sim, feet) = by_wall();
    for (x, y, z) in (-5..=5).flat_map(|x| (0..12).flat_map(move |y| (-10..0).map(move |z| (x, y, z)))) {
        sim.world.set(feet + IVec3::new(x, y, z), if y < 5 && z == -1 { Block::Air } else { Block::Granite });
    }
    let pick = Item::Tool(Tool::ClimbingPick, Metal::Copper);
    sim.entities.me.inventory.add(pick, 1);
    sim.entities.me.inventory.swap_hands();
    sim.entities.me.inventory.add(pick, 1);
    sim.entities.me.player = Player::at(feet.as_vec3() + Vec3::new(0.5, 6.0, 0.35));
    let down = Input { walk: Vec2::NEG_Y, use_held: true, ..IDLE };
    for _ in 0..300 {
        ticks(&mut sim, 1, down);
        assert!(!sim.entities.me.player.on_ground, "at {}", sim.entities.me.player.pos.y - feet.y as f32);
    }
    let height = sim.entities.me.player.pos.y - feet.y as f32;
    assert!((3.5..4.0).contains(&height) && sim.entities.me.player.hold.is_some(), "{height}");
}

/// They can't get onto it, so they stay where they reach the wood over it.
#[test]
fn climbing_on_at_the_end_of_rock_under_a_wall_of_wood_wears_nothing() {
    let (mut sim, feet) = by_wall();
    for (x, y, z) in (-5..=5).flat_map(|x| (0..9).flat_map(move |y| (-10..0).map(move |z| (x, y, z)))) {
        sim.world.set(feet + IVec3::new(x, y, z), if y < 2 { Block::Granite } else { Block::Planks });
    }
    let pick = Item::Tool(Tool::ClimbingPick, Metal::Copper);
    sim.entities.me.inventory.add(pick, 1);
    sim.entities.me.inventory.swap_hands();
    sim.entities.me.inventory.add(pick, 1);
    let up = Input { use_held: true, ..UP };
    ticks(&mut sim, 240, up);
    let (height, left) = (sim.entities.me.player.pos.y, sim.entities.me.inventory.condition(pick));
    assert!((1.9..2.0).contains(&(height - feet.y as f32)), "{}", height - feet.y as f32);
    ticks(&mut sim, 300, up);
    assert!((sim.entities.me.player.pos.y - height).abs() < 0.02 && sim.entities.me.inventory.condition(pick) == left);
}

/// With the button held all along, at any speed.
#[test]
fn whoever_walks_backwards_off_the_top_of_a_face_holds_on_to_it() {
    let (mut sim, feet) = by_wall();
    for (x, y, z) in (-5..=5).flat_map(|x| (0..5).flat_map(move |y| (-10..0).map(move |z| (x, y, z)))) {
        sim.world.set(feet + IVec3::new(x, y, z), Block::Granite);
    }
    let pick = Item::Tool(Tool::ClimbingPick, Metal::Copper);
    sim.entities.me.inventory.add(pick, 1);
    sim.entities.me.inventory.swap_hands();
    sim.entities.me.inventory.add(pick, 1);
    for run in [false, true] {
        sim.entities.me.player = Player::at(feet.as_vec3() + Vec3::new(0.5, 5.0, -3.0));
        let back = Input { walk: Vec2::NEG_Y, use_held: true, run, ..IDLE };
        ticks(&mut sim, 120, back);
        let height = sim.entities.me.player.pos.y - feet.y as f32;
        assert!((2.5..5.0).contains(&height) && sim.entities.me.player.hold.is_some(), "{height}, running: {run}");
        ticks(&mut sim, 420, back);
        assert!(sim.entities.me.player.on_ground && (sim.entities.me.player.pos.y - feet.y as f32) < 0.1);
    }
}
