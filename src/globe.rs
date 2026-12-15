//! A whole world, seen as what it is: a torus. North is up on it: the middle of the frozen north is the
//! ring along the top, where the player starts is on the outside, and the ocean is at the bottom.
//!
//! None of it is generated for this: `generate::glimpse` is enough.

use crate::cover;
use crate::map::{self, WorldSnow};
use glam::{IVec2, Mat4, Vec2, Vec3};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use taiga_sim::MORNING;
use taiga_sim::background;
use taiga_sim::generate::{self, WATER_LEVEL};
use taiga_sim::torus::AROUND;

/// How many squares it's made of, around the world and around its tube. The shader knows this too.
pub const GRID: (u32, u32) = (512, 320);
/// It's drawn ever finer: every so many pixels.
const STEPS: [usize; 3] = [16, 4, 1];
const MOST_THREADS: usize = 8;
const FIELD_OF_VIEW: f32 = 40.0;
/// How many times as wide as high what's seen of that has to be, or all of it doesn't fit.
const NARROWEST: f32 = 1.1;
/// From how far it's looked at, the width of the ring being 2.
const DISTANCES: (f32, f32) = (2.2, 7.0);
/// How far above the middle of the screen it is, of half its height: there are buttons below.
const RAISED: f32 = 0.26;
/// How far it can be tilted.
const STEEPEST: f32 = 1.5;
/// How fast it turns by itself, in radians per second, until it's touched.
const SPIN: f32 = 0.08;
/// How far dragging all the way up the window turns it.
const DRAG: f32 = 3.5;

/// A picture of the land: its color, and how high it is.
type Pixels = Vec<[u8; 4]>;

pub struct Globe {
    seed: u32,
    /// Whether typing adds to the seed, rather than replacing it.
    typed: bool,
    /// Where it's looked at from.
    yaw: f32,
    pitch: f32,
    distance: f32,
    spins: bool,
    /// Whether there's nothing else on the screen.
    alone: bool,
    /// Where the mouse last was, if it's dragging it.
    grabbed: Option<Vec2>,
    survey: Survey,
    /// Whether there's anything to see yet.
    drawn: bool,
}

impl Globe {
    pub fn new(seed: u32) -> Self {
        Self {
            seed,
            typed: false,
            yaw: 0.0,
            pitch: 0.25,
            distance: 4.6,
            spins: true,
            alone: false,
            grabbed: None,
            survey: Survey::start(seed),
            drawn: false,
        }
    }

    pub fn seed(&self) -> u32 {
        self.seed
    }

    /// Show another world.
    pub fn reseed(&mut self, seed: u32) {
        self.typed = false;
        self.change(seed);
    }

    fn change(&mut self, seed: u32) {
        if seed != self.seed {
            self.seed = seed;
            self.survey = Survey::start(seed);
        }
    }

    pub fn type_digit(&mut self, digit: u32) {
        let before = if self.typed { self.seed } else { 0 };
        self.typed = true;
        if let Some(seed) = before.checked_mul(10).and_then(|seed| seed.checked_add(digit)) {
            self.change(seed);
        }
    }

    pub fn erase_digit(&mut self) {
        self.typed = true;
        self.change(self.seed / 10);
    }

    pub fn grab(&mut self, at: Vec2) {
        self.grabbed = Some(at);
    }

    pub fn release(&mut self) {
        self.grabbed = None;
    }

    /// The mouse is at a pixel of a window of this size. Returns whether it's dragging this.
    pub fn drag(&mut self, to: Vec2, window: (u32, u32)) -> bool {
        let Some(from) = self.grabbed else { return false };
        self.grabbed = Some(to);
        self.turn((to - from) / window.1 as f32 * DRAG);
        true
    }

    /// Turn what's in front to the right, and down.
    pub fn turn(&mut self, by: Vec2) {
        self.spins = false;
        self.look(self.yaw - by.x, self.pitch + by.y);
    }

    fn look(&mut self, yaw: f32, pitch: f32) {
        (self.yaw, self.pitch) = (yaw, pitch.clamp(-STEEPEST, STEEPEST));
    }

    /// Look at it from this far around it, and over it, in degrees.
    pub fn look_from(&mut self, yaw: f32, pitch: f32) {
        self.look(yaw.to_radians(), pitch.to_radians());
    }

    /// Show it in the middle of the screen from this far away, without a menu.
    pub fn look_alone(&mut self, distance: f32) {
        (self.alone, self.distance) = (true, distance);
    }

    pub fn is_alone(&self) -> bool {
        self.alone
    }

    pub fn zoom(&mut self, out: i32) {
        self.distance = (self.distance * 1.1_f32.powi(out)).clamp(DISTANCES.0, DISTANCES.1);
    }

    /// Let seconds pass.
    pub fn pass(&mut self, seconds: f32) {
        if self.spins && self.grabbed.is_none() {
            self.yaw += seconds * SPIN;
        }
    }

    /// The picture of it, if there's a new one. Doesn't block.
    pub fn drawn_anew(&mut self) -> Option<Pixels> {
        let pixels = self.survey.made.try_iter().last();
        self.drawn |= pixels.is_some();
        pixels
    }

    /// Wait until the picture is as fine as it gets.
    pub fn wait(&mut self) {
        while !self.survey.done.load(Ordering::Acquire) {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    /// Whether there has been a picture.
    pub fn is_drawn(&self) -> bool {
        self.drawn
    }

    /// From the world to the screen, where the eye is, and which way the sun is.
    pub fn view(&self, aspect: f32) -> (Mat4, Vec3, Vec3) {
        let turn = Mat4::from_rotation_y(self.yaw) * Mat4::from_rotation_x(-self.pitch);
        let eye = turn.transform_vector3(Vec3::Z * self.distance);
        // Over the shoulder, so that what's looked at is always lit.
        let sun = turn.transform_vector3(Vec3::new(-0.6, 0.55, 0.65).normalize());
        // In a narrow window, there's more to see above and below.
        let fov = 2.0 * ((FIELD_OF_VIEW / 2.0).to_radians().tan() * (NARROWEST / aspect).max(1.0)).atan();
        let projection = glam::camera::rh::proj::directx::perspective_infinite_reverse(fov, aspect, 0.05);
        let raise = Mat4::from_translation(Vec3::Y * if self.alone { 0.0 } else { RAISED });
        (raise * projection * glam::camera::rh::view::look_at_mat4(eye, Vec3::ZERO, Vec3::Y), eye, sun)
    }
}

/// Draws the land in the background, until it's dropped.
struct Survey {
    made: Receiver<Pixels>,
    cancelled: Arc<AtomicBool>,
    /// Whether there won't be any more.
    done: Arc<AtomicBool>,
}

impl Survey {
    fn start(seed: u32) -> Self {
        let (made_tx, made) = channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        let done = Arc::new(AtomicBool::new(false));
        let (is_cancelled, is_done) = (cancelled.clone(), done.clone());
        background::lead("globe", move || {
            survey(seed, &is_cancelled, &made_tx);
            is_done.store(true, Ordering::Release);
        });
        Self { made, cancelled, done }
    }
}

impl Drop for Survey {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

fn survey(seed: u32, cancelled: &AtomicBool, made: &Sender<Pixels>) {
    // As it is when the player starts.
    let snow = WorldSnow::new(seed, MORNING);
    for step in STEPS {
        let pixels = draw(seed, &snow, step, cancelled);
        if cancelled.load(Ordering::Relaxed) || made.send(pixels).is_err() {
            return;
        }
    }
}

/// The land, in rows from the north. Only every so many pixels are worked out, and the rest are like those.
fn draw(seed: u32, snow: &WorldSnow, step: usize, cancelled: &AtomicBool) -> Pixels {
    // Some are left for what's on the screen. More would mostly wait for each other, to look up lakes.
    let threads = std::thread::available_parallelism().map_or(4, usize::from).saturating_sub(2).clamp(1, MOST_THREADS);
    let next = AtomicUsize::new(0);
    let (next, columns) = (&next, map::WIDTH / step);
    let work = move || {
        let mut rows = Vec::new();
        loop {
            let row = next.fetch_add(1, Ordering::Relaxed);
            if row >= map::HEIGHT / step || cancelled.load(Ordering::Relaxed) {
                return rows;
            }
            let pixel = |column: usize| {
                let p = place(column * step + step / 2, row * step + step / 2);
                pixel(seed, snow.at(p), p)
            };
            rows.push((row, (0..columns).map(pixel).collect::<Pixels>()));
        }
    };
    let mut pixels = vec![[0; 4]; map::WIDTH * map::HEIGHT];
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads).map(|_| background::spawn_in(scope, work)).collect();
        for (row, colors) in workers.into_iter().flat_map(|w| w.join().expect("it can be drawn")) {
            for line in pixels[row * step * map::WIDTH..].chunks_mut(map::WIDTH).take(step) {
                line.iter_mut().enumerate().for_each(|(x, pixel)| *pixel = colors[x / step]);
            }
        }
    });
    pixels
}

/// The block that a pixel of the picture shows.
fn place(x: usize, z: usize) -> IVec2 {
    let at = |v: usize, size: usize| ((v as f32 + 0.5) / size as f32 * AROUND as f32) as i32 - AROUND / 2;
    IVec2::new(at(x, map::WIDTH), at(z, map::HEIGHT))
}

fn pixel(seed: u32, snow: &cover::Map, p: IVec2) -> [u8; 4] {
    let glimpse = generate::glimpse(seed, p.x, p.y);
    let height = (glimpse.height - WATER_LEVEL as f32).max(0.0);
    map::glimpse_color(&glimpse, p, snow).extend(height).to_array().map(|c| c as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_north_is_frozen_and_the_south_is_ocean() {
        // Some of a row, with the snow that's in the middle of it.
        let row = |seed: u32, z: usize| {
            let snow = cover::Map::all_like(seed, MORNING, place(map::WIDTH / 2, z).as_vec2());
            (32..map::WIDTH).step_by(64).map(|x| pixel(seed, &snow, place(x, z))).collect::<Pixels>()
        };
        let share = |z: usize, is: fn(&[u8; 4]) -> bool| {
            let row = row(1, z);
            row.iter().filter(|p| is(p)).count() as f32 / row.len() as f32
        };
        // White, and as low as the sea.
        let (north, middle, south) = (map::HEIGHT / 4, map::HEIGHT / 2, map::HEIGHT * 4 / 5);
        assert!(share(north, |p| p[0] > 140) > 0.9);
        assert!(share(middle, |p| p[0] > 140) < 0.3);
        assert!(share(south, |p| p[3] == 0 && p[2] > p[0]) > 0.9);
        assert_ne!(row(1, middle), row(2, middle));
    }

    #[test]
    fn all_of_it_is_seen() {
        for aspect in [0.5, 1.0, 1.5, 3.0] {
            let (view, ..) = Globe::new(1).view(aspect);
            for p in [Vec3::new(-1.45, 0.0, 0.0), Vec3::new(1.45, 0.0, 0.0)] {
                assert!(view.project_point3(p).x.abs() < 1.0, "{aspect}");
            }
        }
    }

    #[test]
    fn north_is_up_and_east_is_right() {
        let globe = Globe::new(1);
        let (view, eye, _) = globe.view(1.5);
        // Where the player starts is in front.
        assert!(eye.z > 0.0 && eye.y > 0.0);
        let on_screen = |p| view.project_point3(p);
        let (front, top) = (on_screen(Vec3::new(0.0, 0.0, 1.45)), on_screen(Vec3::new(0.0, 0.45, 1.0)));
        assert!(top.y > front.y);
        assert!(on_screen(Vec3::new(0.5, 0.0, 1.3)).x > front.x);
    }
}
