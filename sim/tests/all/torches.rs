use crate::common::{self, BERRIES, click};
use glam::{IVec3, Vec3};
use std::f32::consts::PI;
use taiga_sim::animals::Kind;
use taiga_sim::generate::{Species, TREE_CELL};
use taiga_sim::places::same;
use taiga_sim::torches::{Placed, TorchKind};
use taiga_sim::{
    Animal, Block, CANDLE, DAY, Input, Item, LIT_CANDLE, LIT_TORCH, OFF_HAND, Player, Point, RECIPES, Sim, TICK_RATE,
    TORCH, Weather,
};

/// In a closed room of stone, 5 by 3 by 5 blocks, looking north at a wall 2 blocks away.
fn in_room() -> (Sim, IVec3) {
    let mut sim = common::new(3);
    sim.animals.spawning = false;
    let feet = sim.player.pos.floor().as_ivec3();
    for (x, y, z) in (-3..=3).flat_map(|x| (-1..=3).flat_map(move |y| (-3..=3).map(move |z| (x, y, z)))) {
        let inside = (-2..3).contains(&x) && (0..3).contains(&y) && (-2..3).contains(&z);
        sim.world.set(feet + IVec3::new(x, y, z), if inside { Block::Air } else { Block::Stone });
    }
    sim.player = Player::at(feet.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
    (sim, feet)
}

/// Where the wall that the player looks at is, at their eyes, and the cell in front of that.
fn wall(sim: &Sim) -> (IVec3, IVec3) {
    let target = sim.target().expect("there's a wall");
    (target.pos, target.front)
}

fn wait(sim: &mut Sim, seconds: f32) {
    for _ in 0..(seconds * TICK_RATE) as u32 {
        (sim.vitals.food, sim.vitals.warmth, sim.vitals.health) = (100.0, 100.0, 100.0);
        sim.tick(&Input::default());
    }
}

fn give_off_hand(sim: &mut Sim, item: Item, count: u32) {
    sim.inventory.add(item, count);
    let slot = sim.inventory.slots().iter().position(|s| s.is_some_and(|s| s.0 == item)).unwrap();
    sim.inventory.swap(slot, OFF_HAND);
}

#[test]
fn off_hand_is_used_when_the_main_hand_is_of_no_use() {
    let (mut sim, _) = in_room();
    sim.inventory.add(Item::Pick, 1);
    give_off_hand(&mut sim, Item::Block(Block::Planks), 5);
    let (_, front) = wall(&sim);
    click(&mut sim);
    assert_eq!(sim.world.at(front), Some(Block::Planks));
    sim.world.set(front, Block::Air);
    // Unless it's of use.
    sim.inventory.swap_hands();
    assert_eq!((sim.inventory.held(), sim.inventory.off_hand()), (Some(Item::Block(Block::Planks)), Some(Item::Pick)));
    sim.inventory.swap_hands();
    sim.inventory.add(Item::Block(Block::Clay), 1);
    sim.inventory.select(1);
    click(&mut sim);
    assert_eq!(sim.world.at(front), Some(Block::Clay));
}

#[test]
fn off_hand_is_saved_dropped_and_left_alone() {
    let (mut sim, _) = in_room();
    for (i, &block) in Block::ALL[1..=40].iter().enumerate() {
        sim.inventory.add(Item::Block(block), 1);
        assert!(sim.inventory.slots()[i].is_some());
    }
    sim.inventory.add(Item::Rock, 1);
    assert_eq!((sim.inventory.off_hand(), sim.inventory.count(Item::Rock)), (None, 0));
    sim.inventory.swap(3, OFF_HAND);
    let held = sim.inventory.off_hand();
    assert!(held.is_some());
    assert_eq!(common::load(&sim.save(), 3).unwrap().inventory.off_hand(), held);
    sim.respawn();
    assert_eq!(sim.inventory.off_hand(), None);
    assert!(sim.drops.iter().any(|d| Some(d.item) == held));
}

#[test]
fn mined_by_the_light_of_a_torch() {
    let (mut sim, _) = in_room();
    sim.inventory.add(Item::Pick, 1);
    give_off_hand(&mut sim, LIT_TORCH, 1);
    let (stone, front) = wall(&sim);
    for _ in 0..(6.0 * TICK_RATE) as u32 {
        sim.tick(&Input { dig: sim.world.at(stone) == Some(Block::Stone), ..Default::default() });
    }
    assert_eq!(sim.world.at(stone), Some(Block::Air));
    assert!(sim.held_flame() > 0.9 && sim.world.at(front) == Some(Block::Air));
}

#[test]
fn held_torches_burn_down() {
    let (mut sim, _) = in_room();
    give_off_hand(&mut sim, LIT_TORCH, 1);
    wait(&mut sim, 235.0);
    assert!((0.1..0.5).contains(&sim.held_flame()));
    let loaded = common::load(&sim.save(), 3).unwrap();
    assert_eq!(loaded.held_flame(), sim.held_flame());
    wait(&mut sim, 10.0);
    assert_eq!((sim.held_flame(), sim.inventory.off_hand()), (0.0, None));
}

#[test]
fn torches_on_walls_burn_down() {
    let (mut sim, _) = in_room();
    give_off_hand(&mut sim, LIT_TORCH, 1);
    wait(&mut sim, 100.0);
    let (_, front) = wall(&sim);
    click(&mut sim);
    assert_eq!((sim.world.at(front), sim.inventory.off_hand()), (Some(Block::LitTorchNorth), None));
    wait(&mut sim, 130.0);
    let loaded = common::load(&sim.save(), 3).unwrap();
    assert_eq!((loaded.world.at(front), &loaded.torches), (Some(Block::LitTorchNorth), &sim.torches));
    wait(&mut sim, 15.0);
    assert_eq!(sim.world.at(front), Some(Block::Air));
    assert!(sim.torches.is_empty());
}

#[test]
fn torches_fall_with_their_wall_and_keep_what_is_left() {
    let (mut sim, _) = in_room();
    sim.inventory.add(LIT_TORCH, 1);
    wait(&mut sim, 100.0);
    let (stone, front) = wall(&sim);
    click(&mut sim);
    sim.world.set(stone, Block::Air);
    wait(&mut sim, 0.1);
    assert_eq!(sim.world.at(front), Some(Block::Air));
    sim.player.pos = Point::from(front.as_vec3() + Vec3::new(0.5, -1.0, 0.5));
    wait(&mut sim, 2.0);
    assert_eq!(sim.inventory.count(TORCH), 1);
    let left = sim.inventory.condition(TORCH).unwrap();
    assert!((0.55..0.6).contains(&left), "{left}");
}

#[test]
fn lit_at_fires_and_other_torches() {
    let (mut sim, _) = in_room();
    let (_, front) = wall(&sim);
    sim.inventory.add(Item::Pick, 1);
    give_off_hand(&mut sim, TORCH, 3);
    // There's nothing to light it with.
    click(&mut sim);
    assert_eq!((sim.world.at(front), sim.held_flame()), (Some(Block::TorchNorth), 0.0));
    click(&mut sim);
    assert_eq!(sim.held_flame(), 0.0);

    // At a campfire, which is looked down at.
    let fire = front - IVec3::Y;
    sim.world.set(fire, Block::LitCampfire);
    sim.fires.insert(fire, 100.0);
    sim.player.look(0.0, -0.75);
    assert_eq!(sim.target().map(|t| t.pos), Some(fire));
    click(&mut sim);
    assert_eq!((sim.inventory.off_hand(), sim.inventory.count(TORCH)), (Some(LIT_TORCH), 1));

    // The one on the wall, with it.
    sim.player.look(0.0, 0.75);
    click(&mut sim);
    assert_eq!(sim.world.at(front), Some(Block::LitTorchNorth));

    // And another, at that.
    let slot = sim.inventory.slots().iter().position(|s| s.is_some_and(|s| s.0 == TORCH)).unwrap();
    sim.inventory.select(slot);
    click(&mut sim);
    assert_eq!((sim.inventory.count(TORCH), sim.inventory.count(LIT_TORCH)), (0, 2));
}

#[test]
fn rain_and_snow_put_torches_out() {
    for snow in [false, true] {
        for roof in [true, false] {
            let (mut sim, feet) = in_room();
            let wet = |sim: &Sim, time: f64| {
                let here = Weather::new(sim.world.seed(), time).at(sim.player.pos);
                if snow { here.snowfall > 0.5 } else { here.rain > 0.5 }
            };
            let hours = (0..24 * 200).map(|h| f64::from(h) / 24.0 * DAY);
            sim.time = hours.into_iter().find(|&time| wet(&sim, time)).expect("it does sometime");
            if !roof {
                for y in 2..100 {
                    for (x, z) in (-3..=3).flat_map(|x| (-3..=3).map(move |z| (x, z))) {
                        sim.world.set(feet + IVec3::new(x, y, z), Block::Air);
                    }
                }
            }
            give_off_hand(&mut sim, LIT_TORCH, 2);
            let (_, front) = wall(&sim);
            click(&mut sim);
            wait(&mut sim, 1.0);
            let lit = sim.world.at(front) == Some(Block::LitTorchNorth);
            assert_eq!((lit, sim.held_flame() > 0.0), (roof, roof), "snow: {snow}");
            assert!(roof || sim.inventory.off_hand() == Some(TORCH));
        }
    }
}

#[test]
fn made_of_bark_peeled_off_birches() {
    let mut sim = common::new(4);
    sim.animals.spawning = false;
    common::settle(&mut sim);
    // See which bark animals ate.
    sim.animals.spawning = true;
    sim.animals.ecology.roamers.clear();
    wait(&mut sim, 20.0);
    sim.animals.spawning = false;
    sim.animals.all.clear();
    let cells = (-10..10).flat_map(|x| (-10..10).map(move |z| (x, z)));
    let p = sim.player.pos.floor().as_ivec3() / TREE_CELL;
    let trees = cells.filter_map(|(x, z)| sim.world.land.tree(p.x + x, p.z + z));
    let birch = trees.into_iter().find(|t| {
        let trunk = IVec3::new(t.x, t.y + 2, t.z);
        let is_eaten = sim.world.stripped_in(taiga_sim::ChunkPos::of_block(t.x, t.z)).contains(&(trunk - IVec3::Y));
        let free = (0..2).all(|y| sim.world.at(trunk + IVec3::new(0, y, 2)) == Some(Block::Air));
        matches!(t.species, Species::Birch) && sim.world.at(trunk) == Some(Block::ThinBirchLog) && free && !is_eaten
    });
    let birch = birch.expect("there's one");
    let bottom = IVec3::new(birch.x, birch.y + 1, birch.z);
    let stand = |sim: &mut Sim| {
        sim.player = Player::at(bottom.as_vec3() + Vec3::new(0.5, 0.0, 2.5));
        sim.world.set(bottom + IVec3::new(0, -1, 2), Block::Dirt);
        assert!(sim.target().is_some_and(|t| same(t.pos, bottom + IVec3::Y)));
    };
    stand(&mut sim);
    // With something else in the other hand.
    give_off_hand(&mut sim, TORCH, 1);
    click(&mut sim);
    let bark = sim.inventory.count(Item::BirchBark);
    assert!(bark > 0 && sim.inventory.off_hand() == Some(TORCH));
    let chunk = taiga_sim::ChunkPos::of_block(bottom.x, bottom.z);
    assert!(sim.world.stripped_in(chunk).contains(&bottom));
    sim.inventory.swap(OFF_HAND, 20);
    click(&mut sim);
    assert_eq!(sim.inventory.count(Item::BirchBark), bark, "it's stripped");
    sim.inventory.add(Item::Stick, 1);
    assert!(sim.inventory.craft(RECIPES.iter().find(|r| r.makes.0 == TORCH).unwrap()));

    // It grows back after days.
    sim.animals.spawning = true;
    sim.animals.ecology.roamers.clear();
    let mut is_grown = |days: f64| {
        sim.world.grass_age = days * DAY;
        wait(&mut sim, 20.0);
        !sim.world.stripped_in(chunk).contains(&bottom)
    };
    assert!(!is_grown(2.0));
    assert!(is_grown(5.0));
}

#[test]
fn held_torches_scare_wolves() {
    for torch in [true, false] {
        let (mut sim, feet) = in_room();
        for (x, z) in (-20..=20).flat_map(|x| (-20..=20).map(move |z| (x, z))) {
            sim.world.set(feet + IVec3::new(x, -1, z), Block::Stone);
            (0..30).for_each(|y| sim.world.set(feet + IVec3::new(x, y, z), Block::Air));
        }
        // Over the wolves and the player, so that no rain gets to it. Nothing holds it up.
        sim.collapses = false;
        for (x, z) in (-20..=20).flat_map(|x| (-20..=20).map(move |z| (x, z))) {
            sim.world.set(feet + IVec3::new(x, 5, z), Block::Stone);
        }
        sim.time = DAY * 23.0 / 24.0;
        if torch {
            give_off_hand(&mut sim, LIT_TORCH, 1);
        }
        let at = feet.as_vec3() + Vec3::new(0.5, 0.0, 9.5);
        let mut wolf = Animal::at(Kind::Wolf, at);
        (wolf.yaw, wolf.food) = (PI, 0.0);
        sim.animals.all.push(wolf);
        let mut bitten = false;
        for _ in 0..(30.0 * TICK_RATE) as u32 {
            sim.vitals.warmth = 100.0;
            sim.tick(&Input::default());
            bitten |= sim.vitals.health < 99.0;
        }
        assert_eq!(bitten, !torch);
    }
}

#[test]
fn off_hand_flour_leaves_the_main_hand_alone() {
    let (mut sim, feet) = in_room();
    let water = feet - IVec3::Z - IVec3::Y;
    sim.world.set(water, Block::Water);
    sim.player.look(0.0, -1.0);
    sim.inventory.add(BERRIES, 1);
    give_off_hand(&mut sim, Item::Flour, 4);
    sim.vitals.food = 50.0;
    click(&mut sim);
    assert_eq!((sim.inventory.count(BERRIES), sim.inventory.count(Item::Flour)), (1, 4), "a click does nothing");
    for _ in 0..(2.0 * TICK_RATE) as u32 {
        sim.tick(&Input { use_held: true, ..Default::default() });
    }
    assert_eq!((sim.inventory.count(BERRIES), sim.inventory.count(Item::Flour)), (0, 4), "they're eaten");
    sim.tick(&Input::default());
    // With nothing in it, dough is made.
    click(&mut sim);
    assert_eq!((sim.inventory.count(Item::Dough), sim.inventory.count(Item::Flour)), (1, 2));
}

#[test]
fn torches_and_fires_do_not_float_over_what_is_low() {
    for (under, holds) in
        [(Block::IceLayer1, false), (Block::Mill, false), (Block::IceBlock, true), (Block::Planks, true)]
    {
        for item in [TORCH, Item::Block(Block::Campfire)] {
            let (mut sim, feet) = in_room();
            let below = feet - IVec3::Z;
            sim.world.set(below, under);
            let top = below + IVec3::Y;
            sim.inventory.add(item, 1);
            // At the middle of its top.
            let height = sim.world.standing_height(below.x, below.y, below.z);
            let to = Vec3::new(0.5, height, 0.5) + below.as_vec3() - sim.player.eye(1.0);
            sim.player.pitch = to.normalize().y.asin();
            click(&mut sim);
            let there = sim.world.at(top) != Some(Block::Air);
            assert_eq!(there, holds, "{item:?} on {under:?}");
        }
    }
}

#[test]
fn eats_from_the_off_hand() {
    let (mut sim, _) = in_room();
    give_off_hand(&mut sim, BERRIES, 1);
    sim.vitals.food = 50.0;
    for _ in 0..(1.1 * TICK_RATE) as u32 {
        sim.tick(&Input { use_held: true, ..Default::default() });
    }
    assert_eq!(sim.inventory.count(BERRIES), 0);
    assert!(sim.vitals.food > 55.0);
}

#[test]
fn candles_burn_for_long_where_they_stand() {
    let (mut sim, feet) = in_room();
    sim.inventory.add(Item::Wax, 1);
    sim.inventory.add(Item::Linen, 1);
    assert!(sim.inventory.craft(RECIPES.iter().find(|r| r.makes.0 == CANDLE).unwrap()));
    let made = sim.inventory.count(CANDLE);
    assert!(made > 1, "a bunch");
    sim.inventory.take_in_hand(CANDLE);
    // Not on the wall, but on the ground by it.
    sim.player.look(0.0, -0.63);
    let front = feet - IVec3::Z * 2;
    click(&mut sim);
    assert_eq!((sim.world.at(front), sim.inventory.count(CANDLE)), (Some(Block::Candle), made - 1));

    // It's lit with a torch.
    sim.inventory.add(LIT_TORCH, 1);
    sim.inventory.take_in_hand(LIT_TORCH);
    assert_eq!(sim.target().map(|t| t.pos), Some(front));
    click(&mut sim);
    assert_eq!(sim.world.at(front), Some(Block::LitCandle));
    wait(&mut sim, 250.0);
    assert_eq!(sim.inventory.count(LIT_TORCH), 0, "it has burned down");
    assert_eq!(sim.world.at(front), Some(Block::LitCandle));

    let loaded = common::load(&sim.save(), 3).unwrap();
    assert_eq!(loaded.torches, sim.torches);
    sim.torches.get_mut(&front).unwrap().left = 1.0;
    wait(&mut sim, 2.0);
    assert_eq!(sim.world.at(front), Some(Block::Air));
}

#[test]
fn tallow_candles_fill_a_closed_room_with_smoke() {
    for (first, kind, smokes) in [(Item::Wax, TorchKind::Candle, false), (Item::Fat, TorchKind::Tallow, true)] {
        for held in [false, true] {
            let (mut sim, feet) = in_room();
            sim.inventory.add(first, 1);
            sim.inventory.add(Item::Linen, 1);
            assert!(sim.inventory.craft(RECIPES.iter().find(|r| r.makes.0 == kind.item(false)).unwrap()));
            if held {
                sim.inventory.add(kind.item(true), 1);
                sim.inventory.take_in_hand(kind.item(true));
            } else {
                sim.world.set(feet + IVec3::X, if smokes { Block::LitTallowCandle } else { Block::LitCandle });
                sim.torches.insert(feet + IVec3::X, Placed { kind, left: 100.0, lit: true });
            }
            wait(&mut sim, 5.0);
            let smoke = |y: i32| sim.heat.smoke_at(feet + IVec3::Y * y);
            assert_eq!(smoke(2) > 0.0, smokes, "{kind:?}, held: {held}");
            assert_eq!(smoke(1), 0.0, "it gathers under the ceiling");
        }
    }
}

#[test]
fn candles_on_tables_burn_and_are_taken_back() {
    let (mut sim, feet) = in_room();
    let table = feet - IVec3::Z * 2;
    sim.world.set(table, Block::BirchTable);
    sim.inventory.add(LIT_CANDLE, 1);
    sim.inventory.add(Item::Block(Block::Pot), 1);
    sim.player.look(0.0, -0.4);
    assert_eq!(sim.target().map(|t| t.pos), Some(table));
    click(&mut sim);
    assert_eq!((sim.world.at(table), sim.inventory.count(LIT_CANDLE)), (Some(Block::BirchLitTable), 0));
    wait(&mut sim, 2.0);
    let left = sim.candles_on_tables().next().unwrap().2.left;
    assert!(left < TorchKind::Candle.lasts() as f32 - 1.0, "{left}");
    // It isn't full, but that's what's looked at.
    click(&mut sim);
    assert_eq!((sim.world.at(table), sim.inventory.count(CANDLE)), (Some(Block::BirchTable), 1));
}

#[test]
fn a_shelf_hangs_on_a_wall_and_a_candle_burns_on_it() {
    let (mut sim, feet) = in_room();
    let shelf = feet + IVec3::new(0, 1, -2);
    sim.inventory.add(Item::Block(Block::LarchShelf), 1);
    sim.player.look(0.0, 0.0);
    click(&mut sim);
    let put = sim.world.at(shelf);
    assert_eq!((put, put.and_then(Block::shelf)), (Some(Block::LarchShelf), Some(IVec3::NEG_Z)));
    sim.inventory.add(LIT_CANDLE, 1);
    sim.inventory.take_in_hand(LIT_CANDLE);
    click(&mut sim);
    wait(&mut sim, 2.0);
    assert_eq!(sim.world.at(shelf), Some(Block::LarchLitShelf));
    let (cell, _, candle) = sim.candles_on_tables().next().unwrap();
    assert!(same(cell, shelf) && candle.left < TorchKind::Candle.lasts() as f32 - 1.0);
}
