//! Carts roll on rails, with crates on them.

use crate::common::{self, hold};
use glam::{IVec3, Vec2, Vec3};
use taiga_sim::food::{Batch, CRATE_HOLDS, Stored};
use taiga_sim::{Action, Block, Input, Item, Player, Point, Sim, Sled};

const LOG: Item = Item::Block(Block::SpruceLog);
const RAILS: Item = Item::Block(Block::Rails);

/// On flat, open ground, looking along -z. Returns the cell ahead of the player's feet.
fn flat() -> (Sim, IVec3) {
    let mut sim = common::new(4);
    sim.animals.spawning = false;
    sim.collapses = false;
    let middle = sim.entities.me.player.pos.floor().as_ivec3();
    for (x, z) in (-12..=12).flat_map(|x| (-20..=14).map(move |z| (x, z))) {
        for y in -2..8 {
            sim.world.set(middle + IVec3::new(x, y, z), if y < 0 { Block::Dirt } else { Block::Air });
        }
    }
    sim.entities.me.player = Player::at(middle.as_vec3() + Vec3::new(0.5, 0.0, 10.5));
    walk(&mut sim, Vec2::ZERO, 0.5);
    (sim, middle + IVec3::Z * 9)
}

fn walk(sim: &mut Sim, walk: Vec2, seconds: f32) {
    for _ in 0..(seconds * 60.0) as u32 {
        sim.entities.me.vitals.warmth = 100.0;
        sim.tick(&Input { walk, ..Default::default() });
    }
}

/// Use what's in hand at a point.
fn use_at(sim: &mut Sim, p: Vec3) {
    sim.entities.me.player.look_at(p);
    sim.tick(&Input { use_held: true, ..Default::default() });
    sim.tick(&Input::default());
}

/// Lay rails from the cell ahead of the player, so many away from them.
fn lay(sim: &mut Sim, first: IVec3, count: i32, rails: Block) {
    for i in 0..count {
        sim.world.set(first - IVec3::Z * i, rails);
    }
}

fn load(sled: &mut Sled) {
    let holds = sled.kind.holds();
    for place in &mut sled.crates[..holds] {
        let mut stored = Stored::new(LOG);
        stored.pile.add(Batch { rot: 0.0, count: (CRATE_HOLDS / LOG.weight()) as u32 });
        *place = Some(taiga_sim::sleds::Loaded { stored: Some(stored), chest: None, ..Default::default() });
    }
}

fn put_cart(sim: &mut Sim, on: IVec3, full: bool) {
    let mut cart = Sled::cart_at(on.as_vec3() + Vec3::new(0.5, 0.1, 0.5), 0.0);
    if full {
        load(&mut cart);
    }
    sim.entities.sleds.push(cart);
}

/// Everything a player does with them, from what they're made of to a save.
#[test]
fn carts_are_made_loaded_pushed_and_saved() {
    let (mut sim, first) = flat();
    for (item, count) in [("spruce planks", 9), ("stick", 8), ("copper ingot", 2)] {
        sim.entities.me.inventory.add(Item::named(item).unwrap(), count);
    }
    sim.entities.me.inventory.add(Item::Block(Block::Planks), 1);
    for (makes, times) in [(RAILS, 2), (Item::Cart, 1)] {
        let recipe = taiga_sim::RECIPES.iter().find(|r| r.makes.0 == makes).unwrap();
        (0..times).for_each(|_| assert!(sim.entities.me.inventory.craft(recipe), "{makes:?}"));
    }
    assert_eq!(sim.entities.me.inventory.count(RAILS), 8);

    // Lay them one after another, away from the player.
    hold(&mut sim, RAILS);
    for i in 0..2 {
        use_at(&mut sim, (first - IVec3::Z * i).as_vec3() + Vec3::new(0.5, 0.0, 0.5));
        assert_eq!(sim.world.at(first - IVec3::Z * i), Some(Block::Rails), "{i}");
        walk(&mut sim, Vec2::ZERO, 0.3);
    }
    lay(&mut sim, first, 25, Block::Rails);
    hold(&mut sim, Item::Cart);
    use_at(&mut sim, (first - IVec3::Z).as_vec3() + Vec3::new(0.5, 0.1, 0.5));
    assert_eq!((sim.entities.sleds.len(), sim.entities.me.inventory.count(Item::Cart)), (1, 0));
    let on_rails = sim.entities.sleds[0].pos.y;
    assert!(on_rails > first.y as f32 + 0.1);

    sim.entities.me.inventory.add(Item::Block(Block::Crate), 1);
    hold(&mut sim, Item::Block(Block::Crate));
    let deck = |sim: &Sim| sim.entities.sleds[0].pos + Vec3::Y * 0.34;
    let at = deck(&sim);
    use_at(&mut sim, at.raw());
    sim.entities.me.inventory.add(LOG, 6);
    hold(&mut sim, LOG);
    let at = sim.entities.sleds[0].pos
        + sim.entities.sleds[0].turned(1.0) * sim.entities.sleds[0].crate_at(0)
        + Vec3::Y * 0.4;
    use_at(&mut sim, at.raw());
    assert_eq!(sim.entities.me.inventory.count(LOG), 0);

    let start = sim.entities.sleds[0].pos;
    (sim.entities.me.player.yaw, sim.entities.me.player.pitch) = (0.0, 0.0);
    walk(&mut sim, Vec2::Y, 1.5);
    let pushed = sim.entities.sleds[0].pos;
    assert!(start.z - pushed.z > 3.0 && (pushed - start).with_z(0.0).length() < 0.01, "{start} to {pushed}");
    walk(&mut sim, Vec2::ZERO, 1.0);
    assert!(sim.entities.sleds[0].pos.z - pushed.z < -1.0, "it goes on by itself");

    let saved = common::load(&sim.save(), 4).unwrap();
    assert_eq!(saved.world.at(first), Some(Block::Rails));
    let (was, is) = (&sim.entities.sleds[0], &saved.entities.sleds[0]);
    assert!(is.kind == was.kind && is.crates == was.crates && is.pos == was.pos, "{is:?}, not {was:?}");
}

/// How far a full cart gets that's pushed for a few seconds.
fn pushed(rails: bool, snow: u8) -> f32 {
    let (mut sim, first) = flat();
    if rails {
        lay(&mut sim, first, 25, Block::SteelRails);
    }
    for i in 0..if snow > 0 { 25 } else { 0 } {
        let at = first - IVec3::Z * i;
        // They go around what was there.
        sim.world.set(at, Block::of_snow(snow));
        sim.world.set(at, Block::SteelRails);
        assert_eq!(sim.world.buried(at), snow);
    }
    put_cart(&mut sim, first - IVec3::Z, true);
    sim.entities.me.player.yaw = 0.0;
    walk(&mut sim, Vec2::Y, 3.0);
    -(sim.entities.sleds[0].pos.z - first.z) - 0.5
}

#[test]
fn it_takes_rails_that_are_clear() {
    let [none, clear, buried] = [(false, 0), (true, 0), (true, 7)].map(|(rails, snow)| pushed(rails, snow));
    assert!(clear > 3.0 * none && clear > 1.2 * buried && buried > none, "{none}, {clear} and {buried}");
}

#[test]
fn carts_push_each_other() {
    let (mut sim, first) = flat();
    lay(&mut sim, first, 12, Block::SteelRails);
    // Nothing gets past this.
    sim.world.set(first - IVec3::Z * 12, Block::Stone);
    for i in [1, 2, 4] {
        put_cart(&mut sim, first - IVec3::Z * i, true);
    }
    let end = first.z - 11;
    let left = |sim: &Sim| sim.entities.sleds[2].pos.z - end;
    sim.entities.me.player.yaw = 0.0;
    for _ in 0..100 {
        walk(&mut sim, Vec2::Y, 0.1);
        let gaps: Vec<_> = sim.entities.sleds.windows(2).map(|w| w[0].pos.distance(w[1].pos)).collect();
        assert!(gaps.iter().all(|&gap| gap > 0.95), "{gaps:?}");
        if left(&sim) < 0.5 {
            break;
        }
    }
    // It stands right at the wall.
    assert!((0.4..0.5).contains(&left(&sim)), "{}", left(&sim));
}

#[test]
fn carts_roll_down_and_around() {
    let (mut sim, first) = flat();
    // Down from a block, then around a corner.
    let down = first + IVec3::new(0, 1, -3);
    for z in 0..3 {
        sim.world.set(down + IVec3::new(0, -1, z), Block::Dirt);
        sim.world.set(down + IVec3::new(0, 0, z), Block::Rails);
    }
    for z in 1..4 {
        sim.world.set(down - IVec3::new(0, 1, z), Block::Rails);
    }
    for x in 1..9 {
        sim.world.set(down + IVec3::new(x, -1, -3), Block::RailsX);
    }
    sim.entities.me.player.pos.x += 4.0;
    put_cart(&mut sim, down - IVec3::new(0, 0, 1), false);
    sim.entities.sleds[0].pos = (down.as_vec3() + Vec3::new(0.5, 0.0, -0.3)).into();
    walk(&mut sim, Vec2::ZERO, 2.0);
    let cart = &sim.entities.sleds[0];
    let to = cart.pos - Point::from(down.as_vec3());
    assert!(to.x > 2.0 && (to.z + 2.5).abs() < 0.01 && to.y < -0.8, "{to}");
    // It turned along with them.
    assert!(cart.yaw.cos().abs() < 0.01 && cart.pitch.abs() < 0.01, "{} {}", cart.yaw, cart.pitch);
}

#[test]
fn rails_fall_off_what_is_dug_away_and_break_under_what_is_too_heavy() {
    let (mut sim, first) = flat();
    lay(&mut sim, first, 2, Block::Rails);
    sim.entities.me.inventory.add(Item::Shovel, 1);
    hold(&mut sim, Item::Shovel);
    // From the side of it.
    sim.world.set(first + IVec3::new(0, -1, 1), Block::Air);
    sim.entities.me.player.pos.z += 1.2;
    sim.entities.me.player.look_at(first.as_vec3() + Vec3::new(0.5, -0.4, 1.0));
    for _ in 0..60 {
        sim.tick(&Input { dig: true, ..Default::default() });
        if sim.world.at(first - IVec3::Y) == Some(Block::Air) {
            break;
        }
    }
    let left = [first - IVec3::Y, first].map(|p| sim.world.at(p));
    assert_eq!(left, [Some(Block::Air); 2]);
    let dropped = |sim: &Sim| {
        let lying: u32 = sim.entities.drops.iter().filter(|d| d.item == RAILS).map(|d| d.batch.count).sum();
        lying + sim.entities.me.inventory.count(RAILS)
    };
    assert_eq!(dropped(&sim), 1);

    // Under a full cart, steel ones hold, and wooden ones don't.
    for (z, rails) in [(4, Block::SteelRails), (8, Block::Rails)] {
        lay(&mut sim, first - IVec3::Z * z, 2, rails);
        put_cart(&mut sim, first - IVec3::Z * z, true);
    }
    walk(&mut sim, Vec2::ZERO, 0.5);
    let left = [4, 8, 9].map(|z| sim.world.at(first - IVec3::Z * z).unwrap());
    assert_eq!(left, [Block::SteelRails, Block::Air, Block::Rails]);
    assert!(sim.entities.sleds[1].pos.y - (first.y as f32) < 0.05, "it stands on the ground");
    assert_eq!(dropped(&sim), 2);
}

/// Getting in, along a bend, to the side at a junction, under what's too low, and out again.
#[test]
fn players_ride_in_carts() {
    let (mut sim, first) = flat();
    lay(&mut sim, first, 12, Block::Rails);
    let bend = first - IVec3::Z * 12;
    for x in 0..10 {
        sim.world.set(bend + IVec3::X * x, Block::RailsX);
    }
    // Another line goes off to the right, before the bend.
    let junction = first - IVec3::Z * 6;
    for x in 1..8 {
        sim.world.set(junction + IVec3::X * x, Block::RailsX);
    }
    put_cart(&mut sim, first - IVec3::Z, false);
    let start = sim.entities.sleds[0].pos;
    let frame = (start + Vec3::Y * 0.3).raw();
    let rider = |sim: &Sim| sim.entities.sleds[0].rider;

    // Who crouches takes its rope, and lets go of it.
    sim.entities.me.player.look_at(frame);
    for holds in [true, false] {
        sim.tick(&Input { use_held: true, crouch: true, ..Default::default() });
        sim.tick(&Input { crouch: true, ..Default::default() });
        assert_eq!((sim.entities.sleds[0].ropes.len() == 1, rider(&sim)), (holds, None));
    }
    walk(&mut sim, Vec2::ZERO, 0.3);
    use_at(&mut sim, frame);
    assert!(sim.entities.me.player.seated && rider(&sim).is_some() && sim.entities.sleds[0].ropes.is_empty());
    assert!((sim.entities.me.player.pos - sim.entities.sleds[0].pos).length() < 0.5);
    let saved = common::load(&sim.save(), 4).unwrap();
    assert!(saved.entities.me.player.seated && saved.entities.sleds[0].rider == Some(saved.entities.me.id));
    // Nobody takes it apart under them.
    sim.entities.me.player.look_at(frame);
    (0..60).for_each(|_| sim.tick(&Input { dig: true, ..Default::default() }));
    assert_eq!(sim.entities.sleds.len(), 1);

    // Straight on, and around the bend, which turns them too.
    (sim.entities.me.player.yaw, sim.entities.me.player.pitch) = (0.0, 0.0);
    walk(&mut sim, Vec2::Y, 4.0);
    let at = sim.entities.sleds[0].pos - Point::from(bend.as_vec3());
    assert!(at.x > 1.5 && (at.z - 0.5).abs() < 0.01, "{at}");
    assert!((sim.entities.me.player.yaw - std::f32::consts::FRAC_PI_2).abs() < 0.1, "{}", sim.entities.me.player.yaw);

    // The other way at the junction, looking there. There's a low roof after it.
    sim.world.set(junction + IVec3::new(5, 1, 0), Block::Stone);
    (sim.entities.sleds[0].pos, sim.entities.sleds[0].yaw) = (start, 0.0);
    walk(&mut sim, Vec2::ZERO, 3.0);
    (sim.entities.sleds[0].pos, sim.entities.sleds[0].yaw) = (start, 0.0);
    walk(&mut sim, Vec2::ZERO, 0.1);
    sim.entities.me.player.yaw = 0.9;
    walk(&mut sim, Vec2::Y, 4.0);
    let at = sim.entities.sleds[0].pos - Point::from(junction.as_vec3());
    assert!((at.z - 0.5).abs() < 0.01 && (4.4..4.8).contains(&at.x), "{at}");

    sim.act(&Action::GetOut);
    walk(&mut sim, Vec2::ZERO, 0.5);
    assert!(!sim.entities.me.player.seated && rider(&sim).is_none() && !sim.entities.me.player.is_stuck(&sim.world));
    // Next to it, and not on the rails.
    let to = sim.entities.me.player.pos - sim.entities.sleds[0].pos;
    assert!((0.8..2.0).contains(&to.with_y(0.0).length()) && to.z.abs() > 0.8, "{to}");
}
