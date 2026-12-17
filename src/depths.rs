//! Draws a deep cave system: from above, and cut away from the side.

use crate::screenshot::write;
use glam::{IVec2, IVec3, Vec3Swizzles};
use taiga_sim::depths::{self, System};
use taiga_sim::generate::ground;
use taiga_sim::torus::off;
use taiga_sim::{areas, caves};

pub const USAGE: &str = "taiga depths FILE.png SEED X Z
       (draws the deep cave system that's nearest to a place, if there's one around: from above, with the deepest in blue, and from the side. Prints where its mouth, its halls and its spiders are)";

/// How far to look for one, in blocks.
const FAR: i32 = 2000;
/// How many pixels wide a block is.
const SCALE: i32 = 4;
/// How much there is around it, in blocks.
const MARGIN: i32 = 8;
/// How high the rock is in the picture over the highest of it, in blocks.
const OVER: i32 = 30;

type Color = [f32; 3];
const SKY: Color = [0.62, 0.74, 0.84];
const ROCK: Color = [0.16, 0.16, 0.18];
const EDGE: Color = [0.05, 0.05, 0.06];
const MOUTH: Color = [1.0, 1.0, 1.0];
/// From the deepest on up.
const HEIGHTS: [Color; 4] = [[0.17, 0.25, 0.75], [0.13, 0.65, 0.68], [0.65, 0.8, 0.3], [0.98, 0.62, 0.2]];

/// Returns whether the arguments make sense.
pub fn run(args: &[String]) -> bool {
    let [command, file, seed, x, z] = args else { return false };
    let (Ok(seed), Ok(x), Ok(z)) = (seed.parse(), x.parse(), z.parse()) else { return false };
    if command != "depths" {
        return false;
    }
    let at = IVec3::new(x, 0, z);
    let far = |s: &System| off(s.mouth, at).with_y(0).length_squared();
    let systems = depths::near(seed, x - FAR, z - FAR, 2 * FAR);
    match systems.iter().min_by_key(|s| far(s)) {
        Some(system) => draw(file, seed, system),
        None => println!("there's none within {FAR} blocks"),
    }
    true
}

/// The color of something this high, from 0, the lowest, to 1.
fn color(height: f32) -> Color {
    let at = height.clamp(0.0, 1.0) * (HEIGHTS.len() - 1) as f32;
    let i = (at as usize).min(HEIGHTS.len() - 2);
    std::array::from_fn(|c| HEIGHTS[i][c] + (HEIGHTS[i + 1][c] - HEIGHTS[i][c]) * (at - i as f32))
}

fn draw(file: &str, seed: u32, system: &System) {
    println!("mouth {}", system.mouth);
    for hall in &system.hall_middles {
        println!("hall {hall} {:?}", areas::at(seed, hall.x, hall.z));
    }
    if let Some((hall, _)) = system.dripping {
        println!("stalactites {hall}");
    }
    if let Some(water) = &system.water {
        println!("lake {}, from a spring at {}", water.lake, water.springs[0].0);
    }
    for nest in &system.nests {
        println!("{} cave spiders at {}", nest.spiders, nest.at);
    }
    // With the cave that it starts in.
    let mut hollows = system.hollows.clone();
    let caves = caves::near(seed, system.mouth.x, system.mouth.z, 1);
    for (&at, hollow) in caves.iter().filter(|c| c.mouth == system.mouth).flat_map(|c| &c.hollows) {
        hollows.entry(at).or_default().push([hollow.floor, hollow.ceiling]);
    }
    let columns = || hollows.keys().map(|&(x, z)| IVec2::new(x, z)).chain([system.mouth.xz()]);
    let low = columns().reduce(IVec2::min).unwrap_or_default() - MARGIN;
    let high = columns().reduce(IVec2::max).unwrap_or_default() + MARGIN;
    let top = hollows.values().flatten().map(|s| s[1]).max().unwrap_or(0).max(system.mouth.y);
    let size = high - low + 1;
    let tall = top + OVER;
    let (width, height) = (size.x * SCALE, (size.y + tall) * SCALE);
    let mut pixels = vec![0u8; (width * height * 4) as usize];
    let mut put = |x: i32, y: i32, color: Color| {
        for (dx, dy) in (0..SCALE).flat_map(|dx| (0..SCALE).map(move |dy| (dx, dy))) {
            let i = ((y * SCALE + dy) * width + x * SCALE + dx) as usize * 4;
            let [r, g, b] = color.map(|c| (c * 255.0) as u8);
            pixels[i..i + 4].copy_from_slice(&[r, g, b, 255]);
        }
    };
    let at = |x: i32, z: i32| hollows.get(&(x, z)).map(|spans| &spans[..]).unwrap_or_default();
    for (x, z) in (low.x..=high.x).flat_map(|x| (low.y..=high.y).map(move |z| (x, z))) {
        let beside = [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|(dx, dz)| !at(x + dx, z + dz).is_empty());
        let shown = match at(x, z).last() {
            _ if (IVec2::new(x, z) - system.mouth.xz()).length_squared() < 10 => MOUTH,
            Some(span) => color(span[0] as f32 / top as f32),
            None if beside => EDGE,
            None => ROCK,
        };
        put(x - low.x, z - low.y, shown);
    }
    for x in low.x..=high.x {
        // The highest there is over it.
        let over = (low.y..=high.y).filter(|&z| !at(x, z).is_empty()).chain([system.mouth.z]);
        let ground = over.map(|z| ground(seed, x, z)).max().unwrap_or(0);
        for y in 0..tall {
            // What's in front is brighter.
            let nearest = (low.y..=high.y).rev().find(|&z| at(x, z).iter().any(|s| (s[0]..=s[1]).contains(&y)));
            let shown = match nearest {
                _ if (IVec2::new(x, y) - system.mouth.truncate()).length_squared() < 10 => MOUTH,
                Some(z) => {
                    let bright = 0.4 + 0.6 * (z - low.y) as f32 / size.y as f32;
                    color(y as f32 / top as f32).map(|c| c * bright)
                }
                None if y > ground => SKY,
                None => ROCK,
            };
            put(x - low.x, size.y + tall - 1 - y, shown);
        }
    }
    write(file, (width as u32, height as u32), &pixels);
}
