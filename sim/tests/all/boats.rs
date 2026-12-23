//! Boats are built piece by piece, carry crates over water, and sink.

use crate::common::{self, click, hold_slot};
use glam::{IVec3, Vec2, Vec3, Vec3Swizzles};
use taiga_sim::animals::{Animal, Kind};
use taiga_sim::boats::{Fitting, Hull, Section};
use taiga_sim::sleds::Loaded;
use taiga_sim::{Block, Boat, DAY, Input, Item, Player, Sim, Sound, UNNAMED, vitals};

const LOG: Item = Item::Block(Block::SpruceLog);
const CRATE: Item = Item::Block(Block::Crate);

/// Flat ground, with the player on it, looking along -z to a pool that starts right at `middle`.
fn shore() -> (Sim, IVec3) {
    shore_with(|_, _| false)
}

/// The same, but with dirt wherever this is so, given a z and y from `middle`.
fn shore_with(is_dirt: impl Fn(i32, i32) -> bool) -> (Sim, IVec3) {
    let mut sim = common::new(4);
    sim.animals.spawning = false;
    sim.collapses = false;
    let middle = sim.player.pos.floor().as_ivec3();
    for (x, z) in (-14i32..=14).flat_map(|x| (-34..=16).map(move |z| (x, z))) {
        for y in -5..12 {
            let is_pool = x.abs() <= 12 && (-32..=0).contains(&z);
            let block = match y {
                y if is_dirt(z, y) => Block::Dirt,
                y if y >= 0 => Block::Air,
                -3..=-1 if is_pool => Block::Water,
                _ => Block::Dirt,
            };
            sim.world.set(middle + IVec3::new(x, y, z), block);
        }
    }
    sim.player = Player::at(middle.as_vec3() + Vec3::new(0.5, 0.0, 8.5));
    run(&mut sim, Input::default(), 0.5);
    (sim, middle)
}

fn run(sim: &mut Sim, input: Input, seconds: f32) {
    for _ in 0..(seconds * 60.0) as u32 {
        sim.vitals.warmth = 100.0;
        sim.tick(&input);
    }
}

fn wait(sim: &mut Sim, seconds: f32) {
    run(sim, Input::default(), seconds);
}

fn row(sim: &mut Sim, walk: Vec2, seconds: f32) {
    run(sim, Input { walk, ..Default::default() }, seconds);
}

/// Stand beside a section, and look at its floor.
fn look_at_section(sim: &mut Sim, i: usize) {
    let boat = &sim.boats[0];
    let at = boat.place(Vec3::new(0.0, 0.05, boat.along(i)));
    let beside = boat.place(Vec3::new(2.5, 0.0, boat.along(i)));
    sim.player.pos = beside.with_y(sim.player.pos.y);
    sim.player.previous_pos = sim.player.pos;
    sim.player.look_at(at);
}

fn use_on(sim: &mut Sim, i: usize, item: Item) {
    hold_slot(sim, Some(item));
    look_at_section(sim, i);
    click(sim);
}

fn take_off(sim: &mut Sim, i: usize) {
    hold_slot(sim, None);
    look_at_section(sim, i);
    for _ in 0..33 {
        sim.tick(&Input { dig: true, ..Default::default() });
    }
    sim.tick(&Input::default());
}

/// One that's already built.
fn built(widths: &[usize], hull: Hull, pos: Vec3) -> Boat {
    let mut boat = Boat::at(pos, 0.0);
    boat.sections = widths.iter().map(|&width| Section { width, hull: Some(hull), ..Default::default() }).collect();
    boat
}

/// Afloat in the pool, with the player in it, at its stern.
fn afloat(widths: &[usize], hull: Hull) -> Sim {
    let (mut sim, middle) = shore();
    let pos = middle.as_vec3() + Vec3::new(0.5, -0.3, -1.0 - widths.len() as f32 / 2.0);
    let mut boat = built(widths, hull, pos);
    let seat = widths.len() - 2;
    boat.sections[seat].room[0] = Some(Fitting::Seat);
    boat.rowers = vec![(UNNAMED, (seat, 0))];
    sim.player.seated = true;
    sim.boats.push(boat);
    wait(&mut sim, 2.0);
    sim
}

fn full_crate() -> Option<Fitting> {
    let (mut sim, middle) = shore();
    let p = middle + IVec3::new(0, 0, 6);
    sim.world.set(p, Block::Crate);
    sim.inventory.add(LOG, 1000);
    hold_slot(&mut sim, Some(LOG));
    sim.player.look_at(p.as_vec3() + 0.5);
    click(&mut sim);
    Some(Fitting::Crate(Loaded { stored: sim.crates.remove(&p), chest: None, ..Default::default() }))
}

#[test]
fn boats_are_built_and_taken_apart_piece_by_piece() {
    let (mut sim, middle) = shore();
    for item in [Item::Keel, Item::Ribs, Item::HidePanel, Item::WoodPanel, Item::Seat, CRATE] {
        sim.inventory.add(item, 50);
    }
    // A line along x, on the shore.
    hold_slot(&mut sim, Some(Item::Keel));
    for x in -2..=2 {
        sim.player.look_at(middle.as_vec3() + Vec3::new(x as f32 + 0.5, 0.0, 5.5));
        click(&mut sim);
    }
    assert_eq!((sim.boats.len(), sim.boats[0].len()), (1, 5));
    for i in 0..5 {
        use_on(&mut sim, i, Item::Ribs);
    }
    for i in 1..4 {
        use_on(&mut sim, i, Item::Ribs);
    }
    use_on(&mut sim, 2, Item::Ribs);
    let widths = |sim: &Sim| sim.boats[0].sections.iter().map(|s| s.width).collect::<Vec<_>>();
    assert_eq!(widths(&sim), [1, 2, 3, 2, 1]);
    // Too wide next to the others, or at an end.
    for i in [0, 2, 4] {
        use_on(&mut sim, i, Item::Ribs);
    }
    assert_eq!(widths(&sim), [1, 2, 3, 2, 1]);
    for i in 0..5 {
        assert!(!sim.boats[0].is_whole());
        use_on(&mut sim, i, if i == 2 { Item::WoodPanel } else { Item::HidePanel });
    }
    assert!(sim.boats[0].is_whole());
    assert_eq!((sim.inventory.count(Item::WoodPanel), sim.inventory.count(Item::HidePanel)), (47, 44));
    for _ in 0..3 {
        use_on(&mut sim, 2, CRATE);
    }
    use_on(&mut sim, 1, Item::Seat);
    use_on(&mut sim, 0, Item::Seat);
    assert!(sim.boats[0].sections[2].room[..3].iter().all(Option::is_some), "as much room as it's wide");
    assert_eq!(sim.inventory.count(CRATE), 47);
    assert_eq!(sim.inventory.count(Item::Seat), 49, "none at the ends");

    // A hull comes off, then a rib.
    take_off(&mut sim, 3);
    assert_eq!((sim.boats[0].sections[3].hull, sim.boats[0].sections[3].width), (None, 2));
    take_off(&mut sim, 3);
    assert_eq!(widths(&sim), [1, 2, 3, 0, 1], "all, as its neighbor would be too wide for one");
    // And back.
    use_on(&mut sim, 3, Item::Ribs);
    assert_eq!(widths(&sim), [1, 2, 3, 2, 1]);
    // One panel isn't enough.
    let panels = sim.inventory.count(Item::WoodPanel);
    sim.inventory.take(Item::WoodPanel, panels - 1);
    use_on(&mut sim, 3, Item::WoodPanel);
    assert_eq!(sim.boats[0].sections[3].hull, None);
    assert_eq!(sim.boat_lacks().as_deref(), Some("needs 2 wood panels"));
    // A click takes ribs off.
    hold_slot(&mut sim, None);
    look_at_section(&mut sim, 3);
    sim.tick(&Input { dig: true, ..Default::default() });
    sim.tick(&Input::default());
    assert_eq!(widths(&sim), [1, 2, 3, 0, 1]);
    use_on(&mut sim, 3, Item::Ribs);
    take_off(&mut sim, 4);
    take_off(&mut sim, 4);
    assert_eq!(widths(&sim), [1, 2, 3, 2, 0]);
    take_off(&mut sim, 4);
    assert_eq!(sim.boats[0].len(), 5, "or a wide one would be at the end");
}

/// Lay pieces of keel on the shore, in a line along x, in this order.
fn lay(order: &[i32]) -> (Sim, IVec3) {
    let (mut sim, middle) = shore();
    sim.inventory.add(Item::Keel, 20);
    sim.inventory.add(Item::Ribs, 50);
    hold_slot(&mut sim, Some(Item::Keel));
    for &x in order {
        sim.player.pos.x = (middle.x as f32 + x as f32 + 0.5).into();
        sim.player.previous_pos = sim.player.pos;
        sim.player.look_at(middle.as_vec3() + Vec3::new(x as f32 + 0.5, 0.0, 5.5));
        click(&mut sim);
    }
    (sim, middle)
}

#[test]
fn keels_in_a_row_are_one_boat_in_whatever_order_they_are_laid() {
    for order in [
        [-4, -3, -2, -1, 0, 1, 2, 3],
        // One too far, and then the one that was skipped.
        [-4, -3, -2, -1, 1, 0, 2, 3],
        [3, 2, 0, 1, -1, -2, -3, -4],
        // From both ends.
        [-4, 3, -3, 2, -2, 1, -1, 0],
        [-4, -2, 0, 2, -3, 1, -1, 3],
    ] {
        let (mut sim, middle) = lay(&order);
        let lens: Vec<_> = sim.boats.iter().map(Boat::len).collect();
        assert_eq!(lens, [8], "{order:?}");
        assert_eq!(sim.inventory.count(Item::Keel), 12);
        let off = sim.boats[0].pos - middle.as_vec3().into() - Vec3::new(0.0, 0.0, 5.5);
        assert!(off.with_y(0.0).length() < 0.01, "{order:?}: {off}");
        for i in (0..8).chain(1..7) {
            use_on(&mut sim, i, Item::Ribs);
        }
        use_on(&mut sim, 3, Item::Ribs);
        assert_eq!(sim.boats[0].sections.iter().map(|s| s.width).collect::<Vec<_>>(), [1, 2, 2, 3, 2, 2, 2, 1]);
    }
}

#[test]
fn joined_frames_keep_what_is_on_them() {
    let (mut sim, middle) = shore();
    sim.inventory.add(Item::Keel, 20);
    // Their bows are away from each other, with room for one piece between their sterns.
    for (x, turns, widths) in [(-2.0, 3.0, [1, 2, 1]), (2.0, 1.0, [1, 3, 1])] {
        let mut boat = built(&widths, Hull::Wood, middle.as_vec3() + Vec3::new(x + 0.5, 0.01, 5.5));
        boat.yaw = turns * std::f32::consts::FRAC_PI_2;
        boat.sections[0].hull = None;
        boat.sections[1].room[0] = Some(Fitting::Seat);
        sim.boats.push(boat);
    }
    let seats = |sim: &Sim| {
        let rooms = sim.boats.iter().flat_map(|b| (0..b.len()).flat_map(move |s| (0..4).map(move |n| (b, s, n))));
        let seats = rooms.filter(|&(b, s, n)| b.sections[s].room[n].is_some());
        let mut all: Vec<_> = seats.map(|(b, s, n)| b.place(b.room_at(s, n))).collect();
        all.sort_by(|a, b| a.x.raw().total_cmp(&b.x.raw()));
        all
    };
    let before = seats(&sim);
    assert_eq!(before.len(), 2);
    hold_slot(&mut sim, Some(Item::Keel));
    sim.player.look_at(middle.as_vec3() + Vec3::new(0.5, 0.0, 5.5));
    click(&mut sim);
    assert_eq!(sim.boats.len(), 1);
    assert_eq!(sim.boats[0].sections.iter().map(|s| s.width).collect::<Vec<_>>(), [1, 2, 1, 0, 1, 3, 1]);
    assert_eq!(seats(&sim).len(), before.len());
    for (a, b) in before.iter().zip(seats(&sim)) {
        assert!((*a - b).with_y(0.0).length() < 0.01, "{a} {b}");
    }
}

#[test]
fn only_frames_that_fit_together_are_joined() {
    // Longer than a boat can be.
    let (sim, _) = lay(&[-5, -4, -3, -2, -1, 1, 2, 3, 4, 5, 0]);
    assert_eq!(sim.boats.iter().map(Boat::len).collect::<Vec<_>>(), [6, 5]);
    // Finished ones.
    let (mut sim, middle) = shore();
    sim.inventory.add(Item::Keel, 1);
    for x in [-2.0, 2.0] {
        let mut boat = built(&[1; 3], Hull::Wood, middle.as_vec3() + Vec3::new(x + 0.5, 0.01, 5.5));
        boat.yaw = std::f32::consts::FRAC_PI_2;
        sim.boats.push(boat);
    }
    hold_slot(&mut sim, Some(Item::Keel));
    sim.player.look_at(middle.as_vec3() + Vec3::new(0.5, 0.0, 5.5));
    click(&mut sim);
    assert_eq!(sim.boats.iter().map(Boat::len).collect::<Vec<_>>(), [4, 3]);
}

#[test]
fn no_keel_is_laid_where_there_is_one() {
    let (mut sim, middle) = lay(&[-1, 0, 1]);
    // It's thin, so the ground beside it can be pointed at.
    sim.player.look_at(middle.as_vec3() + Vec3::new(0.5, 0.0, 5.9));
    click(&mut sim);
    assert_eq!((sim.boats.len(), sim.boats[0].len()), (1, 3));
    assert_eq!(sim.inventory.count(Item::Keel), 17);
}

#[test]
fn it_says_why_ribs_cannot_be_wider() {
    let (mut sim, _) = lay(&[-3, -2, -1, 0, 1, 2, 3]);
    let mut lacks = |widths: [usize; 7], i: usize| {
        for (section, width) in sim.boats[0].sections.iter_mut().zip(widths) {
            section.width = width;
        }
        hold_slot(&mut sim, Some(Item::Ribs));
        look_at_section(&mut sim, i);
        sim.boat_lacks()
    };
    assert_eq!(lacks([1; 7], 3), None);
    assert_eq!(lacks([1; 7], 0).as_deref(), Some("the ends can't be wider"));
    assert_eq!(lacks([1, 1, 1, 2, 1, 1, 1], 3).as_deref(), Some("widen the ribs beside it first"));
    assert_eq!(lacks([1, 2, 3, 4, 3, 2, 1], 3).as_deref(), Some("already as wide as can be"));
    assert_eq!(lacks([0, 3, 3, 3, 3, 2, 1], 0).as_deref(), Some("the ribs beside it are too wide"));
    assert_eq!(lacks([1, 1, 0, 4, 3, 2, 1], 2).as_deref(), Some("the ribs beside it are too uneven"));
}

#[test]
fn boats_are_saved() {
    let mut sim = afloat(&[1, 2, 3, 2, 1], Hull::Wood);
    sim.boats[0].sections[2].room[1] = full_crate();
    sim.boats[0].sections[1].hull = Some(Hull::Torn);
    let loaded = common::load(&sim.save(), 4).unwrap();
    let (a, b) = (&sim.boats[0], &loaded.boats[0]);
    assert_eq!((&a.sections, a.pos, a.yaw, &a.rowers), (&b.sections, b.pos, b.yaw, &b.rowers));
    assert!(loaded.player.seated);
}

#[test]
fn long_narrow_light_ones_are_fastest() {
    let far = |widths: &[usize], weight: u32| {
        let mut sim = afloat(widths, Hull::Wood);
        sim.inventory.add(LOG, weight);
        let start = sim.boats[0].pos;
        // Not long enough to get across.
        row(&mut sim, Vec2::Y, 2.0);
        assert!(sim.player.seated);
        start.z - sim.boats[0].pos.z
    };
    let canoe = far(&[1; 8], 0);
    assert!(canoe > 8.0, "{canoe}");
    assert!(far(&[1; 4], 0) < canoe);
    assert!(far(&[1, 2, 3, 4, 4, 3, 2, 1], 0) < canoe);
    assert!(far(&[1; 8], 15) < canoe);
}

#[test]
fn they_steer_and_stay_in_the_water_unless_ice_holds_them() {
    let mut sim = afloat(&[1; 5], Hull::Wood);
    let start = sim.boats[0].pos;
    let around = (-3..=3).flat_map(|x| (-5..=5).map(move |z| start.floor().as_ivec3() + IVec3::new(x, 0, z)));
    let wet: Vec<_> = around.filter(|&p| sim.world.at(p) == Some(Block::Water)).collect();
    wet.iter().for_each(|&p| sim.world.set(p, Block::Ice));
    wait(&mut sim, 0.1);
    let start = sim.boats[0].pos;
    row(&mut sim, Vec2::new(1.0, 1.0), 2.0);
    assert_eq!(sim.boats[0].pos, start);
    wet.iter().for_each(|&p| sim.world.set(p, Block::Water));
    wait(&mut sim, 1.0);
    let yaw = sim.player.yaw - sim.boats[0].yaw;
    row(&mut sim, Vec2::X, 1.5);
    assert!(sim.boats[0].yaw > 0.4 && sim.boats[0].yaw < 3.0, "{}", sim.boats[0].yaw);
    assert!((sim.player.yaw - yaw - sim.boats[0].yaw).cos() > 0.995, "they turn with it");
    row(&mut sim, Vec2::Y, 15.0);
    let boat = &sim.boats[0];
    assert_eq!(boat.water, 0.0);
    assert!(!sim.heat.here.in_water, "they aren't wet");
    // Out again.
    run(&mut sim, Input { jump: true, ..Default::default() }, 0.1);
    assert!(!sim.player.seated && sim.boats[0].rowers.is_empty());
    wait(&mut sim, 0.5);
    assert!(!sim.player.is_stuck(&sim.world));
}

#[test]
fn heavy_ones_sit_lower_and_sink_without_losing_anything() {
    let mut sim = afloat(&[1; 4], Hull::Wood);
    let empty = sim.boats[0].pos.y;
    sim.boats[0].sections[1].room[0] = full_crate();
    let logs = sim.boats[0].weight();
    wait(&mut sim, 2.0);
    let loaded = sim.boats[0].pos.y;
    assert!(loaded < empty - 0.05, "{loaded} and {empty}, {logs}");
    wait(&mut sim, 30.0);
    assert!(sim.boats[0].water == 0.0 && sim.player.seated);
    sim.inventory.add(LOG, 200);
    wait(&mut sim, 30.0);
    assert!(!sim.player.seated && sim.boats[0].water >= 1.0);
    assert!(sim.boats[0].pos.y < loaded - 1.0, "it sank");
    let lying: u32 = sim.drops.iter().filter(|d| d.item == LOG).map(|d| d.batch.count).sum();
    assert!(lying + sim.inventory.count(LOG) > 200 + 5, "{lying}");
}

#[test]
fn torn_hide_leaks_until_its_patched() {
    let mut sim = afloat(&[1; 5], Hull::Hide);
    wait(&mut sim, 5.0);
    assert_eq!(sim.boats[0].water, 0.0);
    // A rock ahead.
    let ahead = sim.boats[0].pos.floor().as_ivec3() + IVec3::new(0, 0, -8);
    for (x, y) in (-2..=2).flat_map(|x| (-1..=1).map(move |y| (x, y))) {
        sim.world.set(ahead + IVec3::new(x, y, 0), Block::Stone);
    }
    row(&mut sim, Vec2::Y, 6.0);
    assert_eq!(sim.boats[0].sections[0].hull, Some(Hull::Torn));
    let leaked = sim.boats[0].water;
    assert!(leaked > 0.0);
    sim.boats[0].sections[0].hull = Some(Hull::Hide);
    wait(&mut sim, 5.0);
    assert!(sim.boats[0].water < leaked);

    let mut sim = afloat(&[1; 5], Hull::Wood);
    for (x, y) in (-2..=2).flat_map(|x| (-1..=1).map(move |y| (x, y))) {
        sim.world.set(ahead + IVec3::new(x, y, 0), Block::Stone);
    }
    row(&mut sim, Vec2::Y, 6.0);
    assert!(sim.boats[0].sections.iter().all(|s| s.hull == Some(Hull::Wood)));
}

#[test]
fn uneven_loads_lean_and_only_tip_if_its_overdone() {
    let load = |crates: &[usize]| {
        let mut sim = afloat(&[1, 2, 2, 2, 2, 2, 1], Hull::Wood);
        for &i in crates {
            sim.boats[0].sections[i].room[1] = full_crate();
        }
        wait(&mut sim, 3.0);
        sim
    };
    let sim = load(&[2]);
    assert!(sim.boats[0].lean.x > 0.02 && sim.boats[0].water == 0.0);
    let sim = load(&[1, 2, 3, 4, 5]);
    assert!(sim.boats[0].water >= 1.0 && !sim.player.seated);
}

#[test]
fn they_lean_to_where_the_player_stands_but_dont_tip() {
    // How far they lean with the player this far to the right, carrying so many logs, maybe with a crate there too.
    let stand = |widths: &[usize], x: f32, logs: u32, crates: bool| {
        let mut sim = afloat(widths, Hull::Wood);
        sim.inventory.add(LOG, logs);
        if crates {
            sim.boats[0].sections[1].room[1] = full_crate();
        }
        // Jumping up could put them on the shore.
        sim.boats[0].rowers.clear();
        sim.player.seated = false;
        sim.player.pos = sim.boats[0].place(Vec3::new(x, 0.3, 0.0));
        sim.player.velocity = Vec3::ZERO;
        wait(&mut sim, 3.0);
        assert!(
            sim.player.on_ground && !sim.heat.here.in_water && sim.boats[0].water == 0.0,
            "{widths:?}, {x}, {logs}"
        );
        sim.boats[0].lean.x
    };
    let canoe = [1; 5];
    // The boat drifts a little as they land in it.
    let [left, middle, right] = [-0.4, 0.0, 0.4].map(|x| stand(&canoe, x, 0, false));
    assert!(left < -0.08 && middle.abs() < 0.04 && right > 0.08, "{left}, {middle} and {right}");
    assert!(stand(&canoe, 0.4, 6, false) > right, "more with more weight");
    // Heavily loaded, at the edge of the smallest ones, and on the same side as a crate.
    stand(&[1; 3], 0.45, 6, false);
    stand(&[1, 2, 1], 0.95, 6, false);
    stand(&[1, 2, 2, 1], 0.95, 6, true);
}

#[test]
fn they_are_pushed_into_the_water_and_dragged_out() {
    let (mut sim, middle) = shore();
    // From the shore to the pool, with the player at its stern.
    sim.boats.push(built(&[1; 4], Hull::Hide, middle.as_vec3() + Vec3::new(0.5, 0.01, 5.0)));
    wait(&mut sim, 0.5);
    let pushed = |sim: &mut Sim| {
        sim.player.pos = sim.boats[0].pos + Vec3::new(0.0, 0.0, 2.6);
        sim.player.velocity = Vec3::ZERO;
        (sim.player.yaw, sim.player.pitch) = (0.0, 0.0);
        let start = sim.boats[0].pos.z;
        row(sim, Vec2::Y, 2.0);
        start - sim.boats[0].pos.z
    };
    sim.boats[0].sections[1].room[0] = full_crate();
    let loaded = pushed(&mut sim);
    assert!(loaded > 0.5, "{loaded}");
    sim.boats[0].sections[1].room[0] = None;
    assert!(pushed(&mut sim) > 1.0);
    let start = sim.boats[0].pos;
    // By its stern, back up.
    hold_slot(&mut sim, None);
    let pos = middle.as_vec3() + Vec3::new(0.5, 0.01, 1.8);
    (sim.player.pos, sim.player.previous_pos) = (pos.into(), pos.into());
    let stern = sim.boats[0].place(Vec3::new(0.0, 0.05, sim.boats[0].along(3)));
    sim.player.look_at(stern);
    click(&mut sim);
    assert!(sim.boats[0].dragged.is_some());
    sim.player.yaw = std::f32::consts::PI;
    row(&mut sim, Vec2::Y, 2.0);
    assert!(sim.boats[0].pos.z - start.z > 0.5);
}

/// Take hold of its bow (-1) or stern (1), and walk away with it.
fn drag(sim: &mut Sim, end: f32, seconds: f32) {
    let boat = &sim.boats[0];
    let half = boat.len() as f32 / 2.0;
    // On land, which is level.
    let pos = (boat.pos + Vec3::Z * end * (half + 1.2)).with_y(sim.player.pos.y);
    let at = boat.place(Vec3::new(0.0, 0.05, end * (half - 0.5)));
    (sim.player.pos, sim.player.previous_pos, sim.player.velocity) = (pos, pos, Vec3::ZERO);
    sim.tick(&Input::default());
    sim.player.look_at(at);
    click(sim);
    assert!(sim.boats[0].dragged.is_some());
    (sim.player.yaw, sim.player.pitch) = (if end < 0.0 { 0.0 } else { std::f32::consts::PI }, 0.0);
    row(sim, Vec2::Y, seconds);
}

#[test]
fn heavier_ones_are_dragged_slower_on_land() {
    let dragged = |hull, crates: usize| {
        let (mut sim, middle) = shore();
        let mut boat = built(&[1; 5], hull, middle.as_vec3() + Vec3::new(0.5, 0.01, 5.0));
        (1..=crates).for_each(|i| boat.sections[i].room[0] = full_crate());
        sim.boats.push(boat);
        wait(&mut sim, 0.5);
        let start = sim.boats[0].pos.z;
        drag(&mut sim, 1.0, 1.5);
        sim.boats[0].pos.z - start
    };
    let far = [dragged(Hull::Hide, 0), dragged(Hull::Wood, 0), dragged(Hull::Wood, 1), dragged(Hull::Wood, 3)];
    assert!(far.is_sorted_by(|a, b| *a > *b + 0.05) && far[3] > 0.1, "{far:?}");
}

#[test]
fn loaded_ones_are_dragged_ashore_and_back() {
    let (mut sim, middle) = shore();
    hold_slot(&mut sim, None);
    let mut boat = built(&[1; 5], Hull::Wood, middle.as_vec3() + Vec3::new(0.5, -0.5, -2.0));
    (1..=3).for_each(|i| boat.sections[i].room[0] = full_crate());
    sim.boats.push(boat);
    wait(&mut sim, 2.0);
    // Up the bank, all of it.
    drag(&mut sim, 1.0, 20.0);
    let ashore = sim.boats[0].pos;
    assert!(ashore.z - middle.z > 3.6 && ashore.y >= middle.y as f32, "{:?}", ashore - middle.as_vec3().into());
    // And back, until it floats.
    sim.boats[0].dragged = None;
    drag(&mut sim, -1.0, 30.0);
    let back = sim.boats[0].pos;
    assert!(back.z - middle.z < -1.0 && back.y < middle.y as f32, "{:?}", back - middle.as_vec3().into());
}

#[test]
fn loose_ones_stay_put_on_still_water() {
    let (mut sim, middle) = shore();
    // Walled off from what else flows around here.
    for (x, z) in (-14i32..=14).flat_map(|x| (-34..=2).map(move |z| (x, z))) {
        if x.abs() > 12 || !(-32..=0).contains(&z) {
            (0..6).for_each(|y| sim.world.set(middle + IVec3::new(x, y, z), Block::Dirt));
        }
    }
    sim.boats.push(built(&[1; 4], Hull::Wood, middle.as_vec3() + Vec3::new(0.5, -0.3, -10.0)));
    // That makes waves, which rock it a little.
    wait(&mut sim, 120.0);
    let (start, yaw) = (sim.boats[0].pos, sim.boats[0].yaw);
    wait(&mut sim, 60.0);
    let boat = &sim.boats[0];
    assert!(
        (start - boat.pos).with_y(0.0).length() < 0.5 && (boat.yaw - yaw).cos() > 0.95,
        "from {start} to {}",
        boat.pos
    );
}

/// How high the player is over the boat's bottom.
fn height(sim: &Sim) -> f32 {
    sim.player.pos.y - sim.boats[0].pos.y
}

#[test]
fn the_player_stands_in_them() {
    let mut sim = afloat(&[1; 5], Hull::Wood);
    row(&mut sim, Vec2::Y, 1.0);
    // Up, as it still moves.
    run(&mut sim, Input { jump: true, ..Default::default() }, 0.02);
    wait(&mut sim, 0.5);
    // Where they stand in it, however it turns in the current.
    let stands = |sim: &Sim| Vec2::from_angle(-sim.boats[0].yaw).rotate((sim.player.pos - sim.boats[0].pos).xz());
    let (start, stood) = (sim.boats[0].pos, stands(&sim));
    wait(&mut sim, 2.0);
    assert!(!sim.player.seated && !sim.heat.here.in_water && sim.player.on_ground);
    assert!((0.05..0.5).contains(&height(&sim)), "{}", height(&sim));
    // It takes them along.
    assert!(sim.boats[0].pos.distance(start) > 0.5, "from {start} to {}", sim.boats[0].pos);
    let moved = stands(&sim).distance(stood);
    assert!(moved < 0.1, "{moved}");
    // Jumping up, they land in it again.
    run(&mut sim, Input { jump: true, ..Default::default() }, 0.05);
    assert!(height(&sim) > 0.3);
    wait(&mut sim, 1.5);
    assert!(sim.player.on_ground && !sim.heat.here.in_water);
    // They walk off its side, and climb back in.
    sim.player.yaw = std::f32::consts::FRAC_PI_2;
    row(&mut sim, Vec2::Y, 0.7);
    assert!(sim.heat.here.in_water);
    let water = sim.temperature((sim.player.pos + Vec3::Y * 0.4).floor().as_ivec3());
    assert!((sim.heat.felt() - water).abs() < 0.1 && water >= 0.0, "{} {water}", sim.heat.felt());
    assert_eq!(sim.warming(), vitals::warming_in_water(sim.heat.felt()));
    sim.player.yaw = -std::f32::consts::FRAC_PI_2;
    let climbs = Input { walk: Vec2::Y, jump: true, ..Default::default() };
    let gets_in = (0..240).any(|_| {
        sim.tick(&climbs);
        sim.player.on_ground && !sim.heat.here.in_water
    });
    assert!(gets_in && height(&sim) > 0.05);
    // They don't stay wet.
    assert_eq!(sim.warming(), vitals::warming(sim.heat.felt(), 1.0));
}

#[test]
fn they_come_out_of_deep_snow_and_the_player_gets_into_them_on_land() {
    let (mut sim, middle) = shore();
    sim.boats.push(built(&[1; 4], Hull::Hide, middle.as_vec3() + Vec3::new(0.5, 0.01, 5.0)));
    wait(&mut sim, 0.5);
    for (snow, over) in [(Block::Snow, 2.5..3.5), (Block::Air, 0.0..0.1)] {
        for (x, y, z) in (-1..=1).flat_map(|x| (0..3).flat_map(move |y| (2..=7).map(move |z| (x, y, z)))) {
            sim.world.set(middle + IVec3::new(x, y, z), snow);
        }
        wait(&mut sim, 1.0);
        let y = sim.boats[0].pos.y - middle.y as f32;
        assert!(over.contains(&y), "{snow:?}: {y}");
    }
    // From above.
    sim.player.pos = sim.boats[0].pos + Vec3::new(0.0, 2.0, 0.5);
    wait(&mut sim, 1.0);
    assert!(sim.player.on_ground && (0.09..0.2).contains(&height(&sim)), "{}", height(&sim));
    // Out, and it stays there.
    let start = sim.boats[0].pos;
    sim.player.yaw = std::f32::consts::FRAC_PI_2;
    row(&mut sim, Vec2::Y, 0.5);
    assert!(height(&sim) < 0.05 && sim.boats[0].pos.distance(start) < 0.05);
    // And jumping at it.
    sim.player.yaw = -std::f32::consts::FRAC_PI_2;
    sim.player.velocity = Vec3::ZERO;
    let gets_in = (0..60).any(|_| {
        sim.tick(&Input { walk: Vec2::Y, jump: true, ..Default::default() });
        sim.player.on_ground && height(&sim) > 0.09
    });
    assert!(gets_in);
    // Unfinished, there's nothing to stand on where there's no hull.
    wait(&mut sim, 1.0);
    sim.boats[0].sections.iter_mut().for_each(|s| s.hull = None);
    wait(&mut sim, 0.5);
    assert!(height(&sim) < 0.05);
}

#[test]
fn boats_that_carry_the_player_along_make_no_steps() {
    let mut sim = afloat(&[1, 2, 2, 2, 1], Hull::Wood);
    row(&mut sim, Vec2::Y, 1.0);
    // Up, as it still moves.
    run(&mut sim, Input { jump: true, ..Default::default() }, 0.02);
    let (from, mut steps) = (sim.player.pos, 0);
    for _ in 0..90 {
        sim.tick(&Input::default());
        steps += sim.noises.iter().filter(|n| matches!(n.sound, Sound::Step(_))).count();
    }
    let drifted = sim.player.pos.distance(from);
    assert!(!sim.player.seated && drifted > 2.0, "{drifted}");
    assert_eq!(steps, 0);
    // But walking in it does.
    let mut walked = 0;
    for _ in 0..60 {
        sim.tick(&Input { walk: Vec2::Y, ..Default::default() });
        walked += sim.noises.iter().filter(|n| matches!(n.sound, Sound::Step(_))).count();
    }
    assert!(walked > 0);
}

#[test]
fn whatever_is_in_hand_they_can_be_sat_in() {
    for item in [Item::Pick, Item::Shovel, Item::Hatchet] {
        let (mut sim, middle) = shore();
        let mut boat = built(&[1; 4], Hull::Wood, middle.as_vec3() + Vec3::new(0.5, 0.01, 5.0));
        boat.sections[2].room[0] = Some(Fitting::Seat);
        sim.boats.push(boat);
        sim.inventory.add(item, 1);
        hold_slot(&mut sim, Some(item));
        let seat = sim.boats[0].place(sim.boats[0].room_at(2, 0)) + Vec3::Y * 0.2;
        sim.player.look_at(seat);
        click(&mut sim);
        assert!(sim.player.seated, "{item:?}");
    }
}

/// A crate with five pieces of grain.
fn crate_of_grain() -> Option<Fitting> {
    let (mut sim, middle) = shore();
    let p = middle + IVec3::new(0, 0, 6);
    sim.world.set(p, Block::Crate);
    sim.inventory.add(Item::Grain, 5);
    hold_slot(&mut sim, Some(Item::Grain));
    sim.player.look_at(p.as_vec3() + 0.5);
    click(&mut sim);
    Some(Fitting::Crate(Loaded { stored: sim.crates.remove(&p), chest: None, ..Default::default() }))
}

#[test]
fn rats_swim_to_food_in_a_moored_boat_and_leave_the_shore_whole() {
    rats_swim(0.0, 0);
}

#[test]
fn rats_swim_to_food_farther_out() {
    rats_swim(5.0, 0);
}

#[test]
fn rats_swim_to_food_from_a_bank() {
    rats_swim(5.0, 1);
}

/// How far out the boat is, and how high the bank.
fn rats_swim(out: f32, bank: i32) {
    let grain = crate_of_grain();
    // It's shallow, so that rats could also dig their way under the water.
    let is_dirt = |z: i32, y: i32| if z > 0 { y < bank } else { z >= -9 && y < -1 };
    let (mut sim, middle) = shore_with(is_dirt);
    sim.time = 23.0 / 24.0 * DAY;
    let cells = |z: std::ops::RangeInclusive<i32>, y: std::ops::Range<i32>| -> Vec<_> {
        let columns = (-14..=14).flat_map(|x| z.clone().map(move |z| (x, z)));
        columns.flat_map(|(x, z)| y.clone().map(move |y| middle + IVec3::new(x, y, z))).collect()
    };
    let ground = [cells(1..=16, -5..bank), cells(-9..=0, -5..-1)].concat();
    sim.player = Player::at(middle.as_vec3() + Vec3::new(-11.0, bank as f32, 15.0));
    let mut boat = built(&[1; 5], Hull::Wood, middle.as_vec3() + Vec3::new(0.5, -0.3, -2.0 - out));
    boat.sections[2].room[0].clone_from(&grain);
    sim.boats.push(boat);
    wait(&mut sim, 2.0);
    let mut rat = Animal::at(Kind::Rat, middle.as_vec3() + Vec3::new(3.5, bank as f32, 5.5));
    rat.food = 1.0;
    sim.animals.all.push(rat);
    // Once it stands there, it gets hungry.
    wait(&mut sim, 0.5);
    sim.animals.all[0].food = 0.3;
    let left = |sim: &Sim| match &sim.boats[0].sections[2].room[0] {
        Some(Fitting::Crate(loaded)) => loaded.stored.as_ref().map_or(0, |s| s.pile.count()),
        _ => unreachable!("nobody took it out"),
    };
    for _ in 0..90 {
        let before = left(&sim);
        wait(&mut sim, 1.0);
        let (rat, boat) = (&sim.animals.all[0], &sim.boats[0]);
        let far = (rat.pos - boat.pos).with_y(0.0).length();
        assert!(left(&sim) == before || far < 2.0, "it ate from {far} blocks away");
    }
    let dug = ground.iter().filter(|p| !matches!(sim.world.at(**p), Some(Block::Dirt | Block::Grass))).count();
    assert_eq!(dug, 0, "{out} {bank}");
    assert!(left(&sim) < 5, "{out} {bank}: {:?}", sim.animals.all[0].pos - middle.as_vec3().into());
}

#[test]
fn a_boat_over_another_doesnt_let_them_fall_through_it() {
    let mut sim = afloat(&[1; 5], Hull::Wood);
    run(&mut sim, Input { jump: true, ..Default::default() }, 0.02);
    wait(&mut sim, 0.5);
    let over = sim.boats[0].pos + Vec3::Y * 5.0;
    let at = over.floor().as_ivec3();
    for (x, z) in (-2..=2).flat_map(|x| (-4..=4).map(move |z| (x, z))) {
        sim.world.set(at + IVec3::new(x, -1, z), Block::Planks);
    }
    sim.collapses = false;
    sim.boats.push(built(&[1; 5], Hull::Wood, over.raw()));
    wait(&mut sim, 1.0);
    assert!(sim.player.on_ground && !sim.heat.here.in_water);
    assert!((0.05..0.5).contains(&height(&sim)), "{}", height(&sim));
}
