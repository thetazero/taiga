use std::collections::HashMap;
use taiga_sim::generate::{ground, is_wet, level};
use taiga_sim::rivers::runs_near;
use taiga_sim::{DAY, Input, Sim};
/// Down a river from the biggest run by a place: how high its water stands, and the narrowest there is.
fn main() {
    let a: Vec<i32> = std::env::args().skip(1).map(|a| a.parse().unwrap()).collect();
    let (seed, x, z) = (a[0] as u32, a[1], a[2]);
    let mut sim = Sim::new(seed, 10);
    sim.world.waits = true;
    sim.time = 1.5 * DAY;
    sim.animals.spawning = false;
    sim.animals.all.clear();
    sim.player.pos = sim.world.prepare(x, z);
    let pos = sim.player.pos;
    let mut n = 0;
    while !sim.world.is_settled() || n < 60 * 180 {
        (sim.vitals.warmth, sim.vitals.food, sim.vitals.health) = (100.0, 100.0, 100.0);
        sim.player.pos = pos;
        sim.tick(&Input::default());
        n += 1;
    }
    let tops: HashMap<(i32, i32), i32> = sim.world.surfaces().map(|s| ((s.x, s.z), s.y)).collect();
    let runs = runs_near(seed, x, z, 130);
    let near = |r: &&taiga_sim::rivers::Run| ((r.from.x - x as f32).hypot(r.from.y - z as f32) < 40.0, r.flow);
    let mut at = runs.iter().max_by_key(near).unwrap();
    // Up a bit, and then down.
    for _ in 0..8 {
        if let Some(up) = runs.iter().filter(|r| r.to == at.from && r.from != r.to).max_by_key(|r| r.flow) {
            at = up
        }
    }
    for _ in 0..45 {
        let way = (at.to - at.from).normalize_or_zero();
        for i in 0..3 {
            let p = at.from.lerp(at.to, i as f32 / 3.0);
            let (px, pz) = (p.x.floor() as i32, p.y.floor() as i32);
            let y = tops.get(&(px, pz)).copied();
            let high = y.map(|y| y as f32 + sim.world.fill(glam::IVec3::new(px, y, pz)));
            let across: String = (-14..=14)
                .map(|i| {
                    let c = p + way.perp() * i as f32;
                    let (cx, cz) = (c.x.floor() as i32, c.y.floor() as i32);
                    let l = level(seed, cx, cz);
                    if is_wet(seed, cx, cz) {
                        char::from_digit((l - ground(seed, cx, cz)).clamp(0, 9) as u32, 10).unwrap()
                    } else if tops.contains_key(&(cx, cz)) {
                        '!'
                    } else {
                        '.'
                    }
                })
                .collect();
            println!("{px:6} {pz:6} flow {:4} made {} now {high:6.2?} {across}", at.flow, level(seed, px, pz));
        }
        let Some(next) = runs.iter().filter(|r| r.from == at.to && r.to != r.from).max_by_key(|r| r.flow) else {
            break;
        };
        at = next;
    }
}
