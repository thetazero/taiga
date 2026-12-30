//! The snow and rain in the air. The GPU places every flake and drop by itself, from its number: all it's told each frame
//! is how far they've fallen, how many there are, and what's over the ground around the eye.

use crate::light::{Level, Lights};
use glam::{DVec2, DVec3, IVec2, IVec3, Vec2, Vec3, Vec4};
use taiga_sim::chunk::{HEIGHT, in_chunk};
use taiga_sim::climate::under_clouds;
use taiga_sim::grid::grid;
use taiga_sim::{ChunkPos, Point, Sim, TICK};

/// What falls the same way.
struct Kind {
    /// How many there are when it's at its worst.
    count: f32,
    /// They're in a box this wide around the eye.
    size: f32,
    /// How fast it falls, and how fast wind of 1 takes it along, in blocks per second.
    fall: f32,
    blows: f32,
    /// How much slower and faster than that some are.
    paces: [f32; 2],
}

const FLAKES_BLOW: f32 = 17.0;
/// First snow, what a storm adds to it, and what the strongest
/// add to that. Then rain, and its splashes, which don't fall.
const KINDS: [Kind; 5] = [
    Kind { count: 7000.0, size: 36.0, fall: 3.2, blows: FLAKES_BLOW, paces: [0.8, 1.2] },
    Kind { count: 9000.0, size: 36.0, fall: 5.0, blows: FLAKES_BLOW, paces: [0.8, 1.2] },
    Kind { count: 8000.0, size: 36.0, fall: 4.0, blows: FLAKES_BLOW, paces: [0.8, 1.2] },
    Kind { count: 9000.0, size: 30.0, fall: 18.0, blows: 5.0, paces: [0.85, 1.15] },
    Kind { count: 1800.0, size: 24.0, fall: 0.0, blows: 0.0, paces: [1.0, 1.0] },
];
/// Which of those are snow, and which are rain.
pub const SNOW: std::ops::Range<usize> = 0..3;
pub const RAIN: std::ops::Range<usize> = 3..5;
/// The last of them.
pub const SPLASHES: usize = RAIN.end - 1;
pub const ALL_KINDS: usize = KINDS.len();
/// Each kind falls at this many paces.
pub const PACES: usize = 4;
/// Where the numbers of each kind start, after those of the one before.
pub const NUMBERS: u32 = 1 << 16;
/// How many seconds a splash lasts, and after how many they repeat.
const SPLASH_TIME: f64 = 0.25;
const SPLASHES_REPEAT: f64 = 4096.0;

/// How wide the part of the ground is that's known, in blocks. The boxes fit in, wherever in its cell the eye is.
pub const GROUND: usize = 40;
/// In the second value of a column: the highest bit of its y, and whether drops splash there.
const IS_HIGH: u8 = 1;
const IS_WET: u8 = 2;

pub struct Precipitation {
    counts: [u32; KINDS.len()],
    /// How far each kind has fallen at each pace, as a part of its box, as seen from the eye. In w, how far along
    /// splashes are.
    pub fallen: [[Vec4; PACES]; KINDS.len()],
    /// Which way each kind falls, and how wide its box is.
    pub falls: [Vec4; KINDS.len()],
    /// Where `ground` starts along x and z.
    pub corner: IVec2,
    /// For each column: the y of what rain and snow land on, whether drops splash there, how high in its cell that is, and
    /// how bright lamps are over it, with their color, as in `Level::lamps`, next to whether drops splash. Empty if nothing falls.
    pub ground: Vec<[u8; 4]>,
}

impl Precipitation {
    pub fn around(sim: &Sim, lights: &Lights, eye: Vec3, t: f32, is_covered: bool) -> Self {
        let (time, drifted) = (sim.time + f64::from(t * TICK), sim.drifted(t).air);
        // Over the clouds, what falls under them is still seen.
        let here = sim.weather().at(under_clouds(sim.player.pos.raw()));
        let strengths = [here.snowfall, here.storm, here.severity, here.rain, here.rain];
        // Seen from below the water, they'd be as clear as if there were none in between.
        let count = |i: usize| if is_covered { 0 } else { (KINDS[i].count * strengths[i]) as u32 };
        let counts = std::array::from_fn(count);
        let corner = IVec2::new(eye.x.floor() as i32, eye.z.floor() as i32) - GROUND as i32 / 2;
        let is_dry = counts.iter().all(|&count| count == 0);
        Self {
            counts,
            fallen: std::array::from_fn(|i| fallen(&KINDS[i], time, drifted, eye)),
            falls: KINDS.map(|kind| kind.falls(here.goes()).extend(kind.size)),
            corner,
            ground: if is_dry { Vec::new() } else { ground(sim, lights, corner) },
        }
    }

    /// The vertices to draw for some kinds. There's nothing in them but their number.
    pub fn vertices(&self, kinds: std::ops::Range<usize>) -> impl Iterator<Item = std::ops::Range<u32>> {
        let start = |kind: usize| kind as u32 * NUMBERS * 6;
        kinds.map(move |kind| start(kind)..start(kind) + self.counts[kind] * 6).filter(|range| !range.is_empty())
    }
}

impl Kind {
    /// Which way it goes in air that goes like `Local::goes`, in blocks per second.
    fn falls(&self, wind: Vec2) -> Vec3 {
        Vec3::new(wind.x * self.blows, -self.fall, wind.y * self.blows)
    }
}

/// The GPU's numbers aren't precise enough for how long the world has been there, so this does that part.
fn fallen(kind: &Kind, time: f64, drifted: DVec2, eye: Vec3) -> [Vec4; PACES] {
    let splash = (time / SPLASH_TIME).rem_euclid(SPLASHES_REPEAT) as f32;
    std::array::from_fn(|i| {
        let pace = kind.paces[0] + (kind.paces[1] - kind.paces[0]) * i as f32 / (PACES - 1) as f32;
        let along = drifted * f64::from(kind.blows);
        let moved = DVec3::new(along.x, -f64::from(kind.fall) * time, along.y) * f64::from(pace) - eye.as_dvec3();
        (moved / f64::from(kind.size)).rem_euclid(DVec3::ONE).as_vec3().extend(splash)
    })
}

fn ground(sim: &Sim, lights: &Lights, corner: IVec2) -> Vec<[u8; 4]> {
    let is_lit = !sim.fires.is_empty() || lights.has_pale();
    let columns = grid(0..GROUND as i32, 0..GROUND as i32).map(|(z, x)| corner + IVec2::new(x, z));
    let column = |at: IVec2| {
        let Some(chunk) = sim.world.chunk(ChunkPos::of_block(at.x, at.y)) else { return [0; 4] };
        let (x, z) = in_chunk(at.x, at.y);
        let mut y = chunk.rained_on(x, z);
        while y + 1 < HEIGHT && chunk.get(x, y + 1, z).is_water() {
            y += 1;
        }
        let (p, block) = (IVec3::new(at.x, y, at.y), chunk.get(x, y, z));
        let is_stepped = sim.world.is_lower_step(p, Point::from(p.as_vec3() + 0.25))
            || sim.world.is_lower_step(p, Point::from(p.as_vec3() + 0.75));
        let height = match block {
            _ if block.is_water() => sim.world.fill(p),
            _ if is_stepped => 0.5,
            _ => sim.world.standing_height(p.x, p.y, p.z),
        };
        let high = if y > 255 { IS_HIGH } else { 0 };
        let splashes = if block.is_leaves() { 0 } else { IS_WET };
        let level = if is_lit { lights.at(p.as_vec3() + Vec3::new(0.5, 1.5, 0.5)) } else { Level::DARK };
        let [lamps, hue] = level.lamps();
        [y as u8, high | splashes | hue << 4, (height * 255.0) as u8, lamps]
    };
    columns.map(column).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flakes_stay_where_they_are_when_the_eye_moves() {
        // After years, which the GPU's numbers would be far too coarse for.
        let (kind, time) = (&KINDS[2], 1e7);
        let eye = Vec3::new(-300.0, 60.0, 5000.0);
        let place =
            |eye: Vec3| (fallen(kind, time, DVec2::new(1e5, -3e4), eye)[3].truncate() + eye / kind.size).fract_gl();
        let off = (place(eye) - place(eye + Vec3::new(7.0, 0.5, -3.0)) + 0.5).fract_gl() - 0.5;
        assert!(off.length() < 1e-3, "{off}");
    }

    #[test]
    fn only_what_falls_is_drawn() {
        let counts = [10, 0, 3, 0, 5];
        let (fallen, falls) = ([[Vec4::ZERO; PACES]; KINDS.len()], [Vec4::ZERO; KINDS.len()]);
        let some = Precipitation { counts, fallen, falls, corner: IVec2::ZERO, ground: Vec::new() };
        assert_eq!(some.vertices(SNOW).collect::<Vec<_>>(), [0..60, 12 << 16..(12 << 16) + 18]);
        assert!(some.vertices(RAIN).eq(std::iter::once(24 << 16..(24 << 16) + 30)));
        assert!(KINDS.iter().all(|kind| kind.count < NUMBERS as f32 && kind.size < GROUND as f32 - 2.0));
    }
}
