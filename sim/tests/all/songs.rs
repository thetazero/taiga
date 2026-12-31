use crate::common;
use glam::{IVec3, Vec2, Vec3};
use taiga_sim::animals::Kind;
use taiga_sim::songs::Song;
use taiga_sim::{Animal, Block, DAY, Input, Point, Sim, Sound, TICK_RATE};

/// On a late spring day, at this hour.
fn spring(hour: f64) -> f64 {
    (23.0 + hour / 24.0) * DAY
}

/// In the woods, with birds in the trees at these distances.
fn woods(time: f64, birds: &[(Kind, f32)]) -> Sim {
    let mut sim = common::new(4);
    sim.forced_weather = taiga_sim::Forced::named("clear");
    sim.animals.spawning = false;
    common::settle(&mut sim);
    sim.time = time;
    perch(&mut sim, birds);
    sim
}

/// Put birds on the trees that are the closest to being so far away.
fn perch(sim: &mut Sim, birds: &[(Kind, f32)]) {
    let here = sim.entities.me.player.pos.floor().as_ivec3();
    let columns = (0..61 * 61).map(|i| here + IVec3::new(i % 61 - 30, 0, i / 61 - 30));
    let top = |p: IVec3| {
        let y = (p.y + 5..p.y + 40).rev().find(|y| sim.world.at(p.with_y(*y)).is_some_and(Block::is_leaves))?;
        Some(p.with_y(y + 1).as_vec3() + Vec3::new(0.5, 0.0, 0.5))
    };
    let mut tops: Vec<_> = columns.filter_map(top).collect();
    sim.entities.animals.clear();
    for &(kind, distance) in birds {
        let off = |t: &Vec3| (sim.entities.me.player.pos.distance(*t) - distance).abs();
        let i = (0..tops.len()).min_by(|&a, &b| off(&tops[a]).total_cmp(&off(&tops[b]))).unwrap();
        let at = tops[i];
        tops.retain(|t| t.distance(at) > 3.0);
        let mut bird = Animal::at(kind, at);
        bird.food = 0.9;
        sim.entities.animals.push(bird);
    }
}

/// All that songbirds sing in so many seconds at this time of day: when, where and what.
fn listen(sim: &mut Sim, seconds: u32, input: &Input) -> Vec<(f32, Point, Sound)> {
    let (mut heard, time) = (Vec::new(), sim.time);
    for tick in 0..seconds * TICK_RATE as u32 {
        (sim.entities.me.vitals, sim.time) = (Default::default(), time);
        sim.tick(input);
        let is_theirs = |s: Sound| matches!(s, Sound::Song(_) | Sound::Scold(..) | Sound::Seet);
        let theirs = sim.noises.iter().filter(|n| is_theirs(n.sound));
        heard.extend(theirs.map(|n| (tick as f32 / TICK_RATE, n.at, n.sound)));
    }
    heard
}

fn songs(heard: &[(f32, Point, Sound)]) -> Vec<(f32, Point, Song)> {
    let song = |&(when, at, sound): &_| if let Sound::Song(song) = sound { Some((when, at, song)) } else { None };
    heard.iter().filter_map(song).collect()
}

const EACH: [(Kind, f32); 8] = [
    (Kind::GreatTit, 14.0),
    (Kind::Warbler, 16.0),
    (Kind::Chaffinch, 18.0),
    (Kind::Robin, 15.0),
    (Kind::GreatTit, 22.0),
    (Kind::Warbler, 26.0),
    (Kind::Chaffinch, 25.0),
    (Kind::Robin, 27.0),
];

#[test]
fn each_sings_only_its_own_song_and_waits_for_its_own_kind() {
    let mut sim = woods(spring(7.0), &EACH);
    let mut last = [(-100.0, Point::ZERO); 4];
    let mut count = [0; 4];
    for tick in 0..180 * TICK_RATE as u32 {
        sim.heal();
        sim.tick(&Input::default());
        for noise in &sim.noises {
            let Sound::Song(song) = noise.sound else { continue };
            let sings = |a: &&Animal| a.pos.distance(noise.at) < 0.5;
            assert!(sim.entities.animals.iter().filter(sings).any(|a| a.kind == song.kind));
            let i = Kind::SONGBIRDS.iter().position(|k| *k == song.kind).unwrap();
            let now = tick as f32 / TICK_RATE;
            let (then, there) = last[i];
            // If it hears the other.
            assert!(now - then > 2.0 || there.distance(noise.at) > 39.0, "{song:?} after {}", now - then);
            (last[i], count[i]) = ((now, noise.at), count[i] + 1);
        }
    }
    assert!(count.iter().all(|&n| n > 5), "{count:?}");
}

#[test]
fn they_fall_silent_and_scold_whoever_runs_under_them() {
    let mut sim = woods(spring(7.0), &EACH.map(|(kind, _)| (kind, 8.0)));
    // Where it stands still, they go on.
    assert!(songs(&listen(&mut sim, 60, &Input::default())).len() > 5);
    let feet = sim.entities.me.player.pos;
    perch(&mut sim, &EACH.map(|(kind, _)| (kind, 8.0)));
    let mut heard = Vec::new();
    for i in 0..30 {
        // Back and forth.
        sim.entities.me.player.look(std::f32::consts::PI, 0.0);
        heard.extend(listen(&mut sim, 1, &Input { walk: Vec2::Y, run: true, ..Default::default() }));
        if i % 5 == 4 {
            sim.entities.me.player.pos = feet;
        }
    }
    let near = |at: Point| at.distance(feet) < 14.0;
    assert!(heard.iter().any(|h| matches!(h.2, Sound::Scold(..))), "{heard:?}");
    let late = songs(&heard[heard.len() / 3..]);
    assert!(late.iter().filter(|s| near(s.1)).count() <= 1, "{late:?}");
}

#[test]
fn they_warn_each_other_of_an_eagle_and_fall_silent() {
    let mut sim = woods(spring(9.0), &EACH);
    let mut eagle = Animal::at(Kind::Eagle, sim.entities.animals[0].pos + Vec3::Y * 9.0);
    eagle.airborne = 1.0;
    let over = eagle.pos;
    sim.entities.animals.push(eagle);
    let mut heard = Vec::new();
    for _ in 0..3 * TICK_RATE as u32 {
        if let Some(eagle) = sim.entities.animals.iter_mut().find(|a| a.kind == Kind::Eagle) {
            (eagle.pos, eagle.airborne) = (over, 1.0);
        }
        sim.tick(&Input::default());
        heard.extend(sim.noises.iter().map(|n| n.sound));
    }
    assert!(heard.contains(&Sound::Seet), "{heard:?}");
    sim.entities.animals.retain(|a| a.kind != Kind::Eagle);
    let heard = songs(&listen(&mut sim, 25, &Input::default()));
    assert!(heard.iter().all(|s| s.1.distance(over) > 20.0), "{heard:?}");
    // Until it's long gone.
    assert!(songs(&listen(&mut sim, 60, &Input::default())).len() > 3);
}
