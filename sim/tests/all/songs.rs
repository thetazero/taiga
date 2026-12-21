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
    let here = sim.player.pos.floor().as_ivec3();
    let columns = (0..61 * 61).map(|i| here + IVec3::new(i % 61 - 30, 0, i / 61 - 30));
    let top = |p: IVec3| {
        let y = (p.y + 5..p.y + 40).rev().find(|y| sim.world.at(p.with_y(*y)).is_some_and(Block::is_leaves))?;
        Some(p.with_y(y + 1).as_vec3() + Vec3::new(0.5, 0.0, 0.5))
    };
    let mut tops: Vec<_> = columns.filter_map(top).collect();
    sim.animals.all.clear();
    for &(kind, distance) in birds {
        let off = |t: &Vec3| (sim.player.pos.distance(*t) - distance).abs();
        let i = (0..tops.len()).min_by(|&a, &b| off(&tops[a]).total_cmp(&off(&tops[b]))).unwrap();
        let at = tops[i];
        tops.retain(|t| t.distance(at) > 3.0);
        let mut bird = Animal::at(kind, at);
        bird.food = 0.9;
        sim.animals.all.push(bird);
    }
}

/// All that songbirds sing in so many seconds at this time of day: when, where and what.
fn listen(sim: &mut Sim, seconds: u32, input: &Input) -> Vec<(f32, Point, Sound)> {
    let (mut heard, time) = (Vec::new(), sim.time);
    for tick in 0..seconds * TICK_RATE as u32 {
        (sim.vitals, sim.time) = (Default::default(), time);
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
        sim.vitals = Default::default();
        sim.tick(&Input::default());
        for noise in &sim.noises {
            let Sound::Song(song) = noise.sound else { continue };
            let sings = |a: &&Animal| a.pos.distance(noise.at) < 0.5;
            assert!(sim.animals.all.iter().filter(sings).any(|a| a.kind == song.kind));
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
fn they_sing_most_at_dawn_and_not_when_hungry() {
    let count = |hour: f64, food: f32| {
        let mut sim = woods(spring(hour), &EACH);
        sim.animals.all.iter_mut().for_each(|a| a.food = food);
        songs(&listen(&mut sim, 120, &Input::default())).len()
    };
    let (dawn, noon, hungry) = (count(6.5, 0.9), count(12.0, 0.9), count(6.5, 0.1));
    // How much more is up to chance too: which trees they fly to, and who hears whom.
    assert!(dawn > noon && noon > 5 && hungry == 0, "{dawn} {noon} {hungry}");
}

#[test]
fn they_fall_silent_and_scold_whoever_runs_under_them() {
    let mut sim = woods(spring(7.0), &EACH.map(|(kind, _)| (kind, 8.0)));
    // Where it stands still, they go on.
    assert!(songs(&listen(&mut sim, 60, &Input::default())).len() > 5);
    let feet = sim.player.pos;
    perch(&mut sim, &EACH.map(|(kind, _)| (kind, 8.0)));
    let mut heard = Vec::new();
    for i in 0..30 {
        // Back and forth.
        sim.player.look(std::f32::consts::PI, 0.0);
        heard.extend(listen(&mut sim, 1, &Input { walk: Vec2::Y, run: true, ..Default::default() }));
        if i % 5 == 4 {
            sim.player.pos = feet;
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
    let mut eagle = Animal::at(Kind::Eagle, sim.animals.all[0].pos + Vec3::Y * 9.0);
    eagle.airborne = 1.0;
    let over = eagle.pos;
    sim.animals.all.push(eagle);
    let mut heard = Vec::new();
    for _ in 0..3 * TICK_RATE as u32 {
        if let Some(eagle) = sim.animals.all.iter_mut().find(|a| a.kind == Kind::Eagle) {
            (eagle.pos, eagle.airborne) = (over, 1.0);
        }
        sim.tick(&Input::default());
        heard.extend(sim.noises.iter().map(|n| n.sound));
    }
    assert!(heard.contains(&Sound::Seet), "{heard:?}");
    sim.animals.all.retain(|a| a.kind != Kind::Eagle);
    let heard = songs(&listen(&mut sim, 25, &Input::default()));
    assert!(heard.iter().all(|s| s.1.distance(over) > 20.0), "{heard:?}");
    // Until it's long gone.
    assert!(songs(&listen(&mut sim, 60, &Input::default())).len() > 3);
}

#[test]
fn one_voice_has_few_tunes_and_repeats_them() {
    let mut sim = woods(spring(7.0), &[(Kind::Chaffinch, 15.0)]);
    let all = songs(&listen(&mut sim, 400, &Input::default()));
    assert!(all.len() > 12, "{}", all.len());
    assert!(all.iter().all(|s| s.2.who == all[0].2.who));
    let changes = all.windows(2).filter(|w| w[0].2.tune != w[1].2.tune).count();
    let mut tunes: Vec<_> = all.iter().map(|s| s.2.tune).collect();
    tunes.sort_unstable();
    tunes.dedup();
    assert!(tunes.len() <= 3 && changes * 3 < all.len(), "{tunes:?} {changes}");
}
