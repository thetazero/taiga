use crate::common;
use glam::{IVec3, Vec2};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use taiga_sim::climate::WINTER;
use taiga_sim::{Block, Chest, Input, Item, Sim, Store};

/// A file for a test, which isn't there yet.
fn file(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("taiga-{name}-{}.taiga", std::process::id()));
    let _ = std::fs::remove_file(&path);
    path
}

fn create(path: &Path, sim: &mut Sim) -> Store {
    Store::create(path, &sim.snapshot(true)).unwrap()
}

/// Else they'd be generated again the next time, maybe by another version of the game.
#[test]
fn chunks_that_are_made_while_a_world_is_loaded_are_saved() {
    let path = file("made");
    let mut sim = common::new(1);
    sim.entities.me.player.pos.x += 1000.0;
    drop(create(&path, &mut sim));
    let saved = Store::load(&path).unwrap();
    let mut loaded = common::load(&saved, 1).unwrap();
    let mut store = Store::open(&path).unwrap();
    store.write(&loaded.snapshot(false)).unwrap();
    drop(store);
    let again = Store::load(&path).unwrap();
    assert!(again.chunks.len() > saved.chunks.len());
    assert!(loaded.save().chunks.keys().all(|pos| again.chunks.contains_key(pos)));
    std::fs::remove_file(path).unwrap();
}

/// The hosted server's world is backed up by copying its file while it's being played.
#[test]
fn a_copy_of_a_world_that_is_open_can_be_loaded() {
    let (path, copy) = (file("open"), file("open-copy"));
    let mut sim = common::new(3);
    let mut store = create(&path, &mut sim);
    let at = sim.entities.me.player.pos.floor().as_ivec3() + IVec3::Y * 3;
    sim.world.set(at, Block::Planks);
    store.write(&sim.snapshot(false)).unwrap();
    // Whoever went around the world is where they were, and so are the chunks there.
    let lap = 32_000.0;
    (sim.entities.me.player.pos.x, sim.entities.me.player.previous_pos.x) =
        (sim.entities.me.player.pos.x + lap, sim.entities.me.player.previous_pos.x + lap);
    (0..5).for_each(|_| sim.tick(&Input::default()));
    store.write(&sim.snapshot(false)).unwrap();
    std::fs::copy(&path, &copy).unwrap();
    let saved = Store::load(&copy).unwrap();
    assert!(saved.lines() == sim.save().lines());
    drop(store);
    [path, copy].iter().for_each(|file| std::fs::remove_file(file).unwrap());
}

#[test]
fn chunks_are_only_saved_again_once_they_change() {
    let mut sim = common::new(3);
    (sim.animals.spawning, sim.flows) = (false, false);
    let p = sim.entities.me.player.pos.floor().as_ivec3();
    for x in -3..=3 {
        sim.world.set(p + IVec3::new(x * 16, 100, 0), Block::Planks);
    }
    // All of them once, as they're new.
    let all = sim.snapshot(false).chunks_to_write();
    assert!(all >= 7);
    assert_eq!(sim.snapshot(false).chunks_to_write(), 0);
    sim.world.set(p + IVec3::new(16, 101, 0), Block::Planks);
    assert_eq!(sim.snapshot(false).chunks_to_write(), 1);
    assert_eq!(sim.snapshot(true).chunks_to_write(), all);
}

const STICKS: u32 = 10;
const KILLED: &str = "TAIGA_KILLED";
/// What it says after each step that it saved.
const SAVED: &str = "saved a step";

/// Where blocks are changed in each step, in as many chunks.
fn spots() -> impl Iterator<Item = IVec3> {
    (0..40).map(|i| IVec3::new(i * 16, 200, 5))
}

/// Not a test: what `a_crash_at_any_moment_leaves_a_world_that_loads` kills.
#[test]
#[ignore = "it runs until it's killed"]
fn plays_until_it_is_killed() {
    let Ok(path) = std::env::var(KILLED) else { return };
    let mut sim = common::new(1);
    let chest = IVec3::new(3, 80, 3);
    sim.entities.me.inventory.add(Item::Stick, STICKS);
    // All of the chunks are in the first save.
    spots().for_each(|p| sim.world.set(p, Block::Stone));
    let mut store = create(Path::new(&path), &mut sim);
    for step in 0.. {
        // All of it from one step or from the next.
        let sticks = sim.entities.me.inventory.count(Item::Stick);
        sim.entities.me.inventory.take(Item::Stick, sticks);
        let mut items = Chest::default();
        let carried = step % (STICKS - 1) + 1;
        sim.entities.me.inventory.add(Item::Stick, carried);
        items.items.add(Item::Stick, STICKS - carried);
        sim.chests.insert(chest, items);
        sim.entities.me.winters = step;
        let block = if step % 2 == 0 { Block::Planks } else { Block::Stone };
        spots().for_each(|p| sim.world.set(p, block));
        store.write(&sim.snapshot(false)).unwrap();
        // Not with `println!`, which tests keep to themselves.
        writeln!(std::io::stdout(), "{SAVED}").unwrap();
    }
}

#[test]
fn a_crash_at_any_moment_leaves_a_world_that_loads() {
    let path = file("crash");
    let mut steps = Vec::new();
    for i in 0..3 {
        let _ = std::fs::remove_file(&path);
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "saving::plays_until_it_is_killed", "--ignored"])
            .env(KILLED, &path)
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        // Kept until it's killed: it couldn't say anything more without.
        let mut said = BufReader::new(child.stdout.take().unwrap()).lines();
        let started = Instant::now();
        while !path.exists() {
            assert!(started.elapsed() < Duration::from_secs(60), "it never saved");
            std::thread::sleep(Duration::from_millis(1));
        }
        // After more steps each time, however long they take, and then somewhere in the next ones.
        let saved = said.by_ref().map(Result::unwrap).filter(|line| line.contains(SAVED)).take(2 * i).count();
        assert_eq!(saved, 2 * i, "it ended by itself");
        std::thread::sleep(Duration::from_millis(7 * i as u64));
        child.kill().unwrap();
        child.wait().unwrap();
        let save = Store::load(&path).unwrap();
        let state = &save.state;
        let count = |slots: &taiga_sim::save::Slots| slots.slots.iter().map(|s| s.count).sum::<u32>();
        let carried = count(&state.inventory);
        assert_eq!(carried + state.chests.iter().map(|c| count(&c.items)).sum::<u32>(), STICKS);
        // Before the first step, all of them are carried.
        if !state.chests.is_empty() {
            let block = if state.winters % 2 == 0 { "spruce planks" } else { "stone" };
            assert_eq!(carried, state.winters % (STICKS - 1) + 1);
            for p in spots() {
                assert_eq!(save.chunks[&(p.x / 16, p.z / 16)].block(p), Some(block));
            }
        }
        common::load(&save, 1).unwrap();
        steps.push(state.winters);
    }
    println!("killed after steps {steps:?}");
    assert!(steps.iter().any(|&s| s > 0), "it was always killed before it did anything");
    std::fs::remove_file(path).unwrap();
}

/// How long saving keeps the game, and then the thread that writes it:
/// `cargo test --release -p taiga-sim --test all -- --ignored --nocapture time_to_save`.
/// With `WORLD=file.taiga`, of that world. Otherwise of one where that many chunks have been changed.
#[test]
#[ignore = "it only measures"]
fn time_to_save() {
    let path = file("time");
    let ms = |t: Duration| t.as_secs_f64() * 1000.0;
    let worlds: Vec<(String, Sim)> = match std::env::var("WORLD") {
        Ok(world) => {
            let sim = taiga_sim::worlds::read(Path::new(&world), 16).unwrap();
            vec![(world, sim)]
        }
        Err(_) => [0, 1000, 10_000, 40_000].map(|n| (format!("{n} chunks"), trodden(n))).into(),
    };
    for (name, mut sim) in worlds {
        let start = Instant::now();
        let all = sim.snapshot(true);
        let taken = start.elapsed();
        let mut store = Store::create(&path, &all).unwrap();
        println!(
            "{name}: everything {:.2} ms, then {:.0} ms in the background",
            ms(taken),
            ms(start.elapsed() - taken)
        );
        drop(all);
        println!("  {:.1} MB", std::fs::metadata(&path).unwrap().len() as f64 / 1e6);
        for _ in 0..5 {
            let walk = Input { walk: Vec2::Y, run: true, ..Input::default() };
            for _ in 0..60 * 60 {
                sim.heal();
                sim.tick(&walk);
            }
            let start = Instant::now();
            let snapshot = sim.snapshot(false);
            let taken = start.elapsed();
            store.write(&snapshot).unwrap();
            let (chunks, rest) = (snapshot.chunks_to_write(), start.elapsed() - taken);
            println!("  {chunks} chunks: {:.2} ms, then {:.0} ms in the background", ms(taken), ms(rest));
        }
        drop(store);
        std::fs::remove_file(&path).unwrap();
    }
}

/// A world in winter, with so many chunks that have snow of different depths put in them.
fn trodden(chunks: i32) -> Sim {
    let mut sim = common::new(16);
    sim.time = WINTER;
    sim.entities.me.player.pos = sim.world.prepare(0, 0);
    for i in 0..chunks {
        let (x, z) = (i % 200 * 16 - 1600, i / 200 * 16 - 1600);
        for (dx, dz) in (0..16).flat_map(|dx| (0..16).map(move |dz| (dx, dz))) {
            sim.world.set(IVec3::new(x + dx, 100, z + dz), Block::of_snow(1 + (dx * dz % 7) as u8));
        }
    }
    sim
}
