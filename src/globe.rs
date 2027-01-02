//! A whole world, seen as what it is: a torus. North is up on it: the middle of the frozen north is the
//! ring along the top, where the player starts is on the outside, and the ocean is at the bottom.
//!
//! None of it is generated for this: `Origin::glimpse` is enough.

use crate::map;
use glam::{IVec2, Mat4, Vec2, Vec3, Vec4};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use taiga_sim::background;
use taiga_sim::cover::Cover;
use taiga_sim::generate::WATER_LEVEL;
use taiga_sim::overview::overview;
use taiga_sim::{MORNING, Origin};

/// How many squares it's made of, around the world and around its tube.
pub const GRID: (u32, u32) = (512, 320);
/// It's drawn ever finer: every so many pixels.
const STEPS: [usize; 3] = [16, 4, 1];
const FIELD_OF_VIEW: f32 = 40.0;
/// How many times as wide as high what's seen of that has to be, or all of it doesn't fit.
const NARROWEST: f32 = 1.1;
/// From how far it's looked at, the width of the ring being 2.
const DISTANCES: (f32, f32) = (2.2, 7.0);
/// How far above the middle of the screen it is, of half its height: there are buttons below.
const RAISED: f32 = 0.58;
/// How far it can be tilted.
const STEEPEST: f32 = 1.5;
/// How fast it turns by itself, in radians per second, until it's touched.
const SPIN: f32 = 0.08;
/// How far dragging all the way up the window turns it.
const DRAG: f32 = 3.5;
/// How quickly zooming gets to where it goes: the share of the way that's left goes down by e this often in a second.
const GLIDES: f32 = 14.0;

/// A picture of the land: its color, and how high it is.
type Pixels = Vec<[u8; 4]>;

/// From where a torus is looked at.
pub struct Orbit {
    yaw: f32,
    pitch: f32,
    distance: f32,
    /// How far away it's going to be, once it has been zoomed.
    toward: f32,
}

impl Orbit {
    /// From this far around it and over it, in radians.
    pub fn new(yaw: f32, pitch: f32, distance: f32) -> Self {
        let mut orbit = Self { yaw: 0.0, pitch: 0.0, distance, toward: distance };
        orbit.look(yaw, pitch);
        orbit
    }

    pub fn yaw(&self) -> f32 {
        self.yaw
    }

    fn look(&mut self, yaw: f32, pitch: f32) {
        (self.yaw, self.pitch) = (yaw, pitch.clamp(-STEEPEST, STEEPEST));
    }

    /// Turn what's in front to the right, and down.
    fn turn(&mut self, by: Vec2) {
        self.look(self.yaw - by.x, self.pitch + by.y);
    }

    /// The mouse dragged it this many pixels, in a window this high.
    pub fn drag(&mut self, by: Vec2, height: f32) {
        self.turn(by / height * DRAG);
    }

    pub fn zoom(&mut self, out: i32) {
        self.toward = (self.toward * 1.1_f32.powi(out)).clamp(DISTANCES.0, DISTANCES.1);
    }

    /// Let seconds pass.
    pub fn pass(&mut self, seconds: f32) {
        self.distance = self.toward + (self.distance - self.toward) * (-seconds * GLIDES).exp();
    }

    /// From the world to the screen, where the eye is, and which way the sun is. It's raised above the middle of the screen
    /// by this much of half its height.
    pub fn view(&self, aspect: f32, raised: f32) -> (Mat4, Vec3, Vec3) {
        let turn = Mat4::from_rotation_y(self.yaw) * Mat4::from_rotation_x(-self.pitch);
        let eye = turn.transform_vector3(Vec3::Z * self.distance);
        // Over the shoulder, so that what's looked at is always lit.
        let sun = turn.transform_vector3(Vec3::new(-0.6, 0.55, 0.65).normalize());
        // In a narrow window, there's more to see above and below.
        let fov = 2.0 * ((FIELD_OF_VIEW / 2.0).to_radians().tan() * (NARROWEST / aspect).max(1.0)).atan();
        let projection = glam::camera::rh::proj::directx::perspective_infinite_reverse(fov, aspect, 0.05);
        let raise = Mat4::from_translation(Vec3::Y * raised);
        (raise * projection * glam::camera::rh::view::look_at_mat4(eye, Vec3::ZERO, Vec3::Y), eye, sun)
    }
}

/// Where a whole world is in the picture of the land that the renderer has.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Picture {
    /// How many pixels it is around it.
    pub around: IVec2,
    /// The color of land that isn't known; in w, 0 if all of it is, 1 if the picture tells, and 2 if none is.
    pub unknown: Vec4,
}

impl Picture {
    /// It's all there is, as `Globe` draws it.
    pub fn whole() -> Self {
        Self { around: IVec2::new(map::WIDTH as i32, map::HEIGHT as i32), unknown: Vec4::ZERO }
    }
}

pub struct Globe {
    origin: Origin,
    /// Whether typing adds to the seed, rather than replacing it.
    typed: bool,
    orbit: Orbit,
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
    /// A seed alone is for the usual world gen.
    pub fn new(origin: impl Into<Origin>) -> Self {
        let origin = origin.into();
        Self {
            origin,
            typed: false,
            orbit: Orbit::new(0.0, 0.25, 6.2),
            spins: true,
            alone: false,
            grabbed: None,
            survey: Survey::start(origin),
            drawn: false,
        }
    }

    pub fn origin(&self) -> Origin {
        self.origin
    }

    /// Show another world.
    pub fn reseed(&mut self, seed: u32) {
        self.typed = false;
        self.change_seed(seed);
    }

    fn change_seed(&mut self, seed: u32) {
        self.change(Origin { seed, ..self.origin });
    }

    /// Show the land that this makes, still turned as it is.
    pub fn change(&mut self, origin: Origin) {
        if origin != self.origin {
            self.origin = origin;
            self.survey = Survey::start(origin);
        }
    }

    /// Show what the next world gen makes of the same seed.
    pub fn switch_worldgen(&mut self) {
        self.change(Origin { worldgen: self.origin.worldgen.next(), ..self.origin });
    }

    pub fn type_digit(&mut self, digit: u32) {
        let before = if self.typed { self.origin.seed } else { 0 };
        self.typed = true;
        if let Some(seed) = before.checked_mul(10).and_then(|seed| seed.checked_add(digit)) {
            self.change_seed(seed);
        }
    }

    pub fn erase_digit(&mut self) {
        self.typed = true;
        self.change_seed(self.origin.seed / 10);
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
        self.spins = false;
        self.orbit.drag(to - from, window.1 as f32);
        true
    }

    /// Turn what's in front to the right, and down.
    pub fn turn(&mut self, by: Vec2) {
        self.spins = false;
        self.orbit.turn(by);
    }

    /// Look at it from this far around it, and over it, in degrees.
    pub fn look_from(&mut self, yaw: f32, pitch: f32) {
        self.orbit.look(yaw.to_radians(), pitch.to_radians());
    }

    /// Show it in the middle of the screen from this far away, without a menu.
    pub fn look_alone(&mut self, distance: f32) {
        self.alone = true;
        (self.orbit.distance, self.orbit.toward) = (distance, distance);
    }

    pub fn is_alone(&self) -> bool {
        self.alone
    }

    pub fn zoom(&mut self, out: i32) {
        self.orbit.zoom(out);
    }

    /// Let seconds pass.
    pub fn pass(&mut self, seconds: f32) {
        self.orbit.pass(seconds);
        if self.spins && self.grabbed.is_none() {
            self.orbit.yaw += seconds * SPIN;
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
        self.orbit.view(aspect, if self.alone { 0.0 } else { RAISED })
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
    fn start(origin: Origin) -> Self {
        let (made_tx, made) = channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        let done = Arc::new(AtomicBool::new(false));
        let (is_cancelled, is_done) = (cancelled.clone(), done.clone());
        background::lead("globe", move || {
            survey(origin, &is_cancelled, &made_tx);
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

fn survey(origin: Origin, cancelled: &AtomicBool, made: &Sender<Pixels>) {
    // As it is when the player starts.
    let snow = Cover::usual(origin.seed, MORNING);
    for step in STEPS {
        let Some(pixels) = draw(origin, &snow, step, cancelled) else { return };
        if made.send(pixels).is_err() {
            return;
        }
    }
}

/// The land, in rows from the north. Only every so many pixels are worked out, and the rest are like those.
fn draw(origin: Origin, snow: &Cover, step: usize, cancelled: &AtomicBool) -> Option<Pixels> {
    let size = (map::WIDTH / step, map::HEIGHT / step);
    let colors = overview(size, cancelled, |p| pixel(origin, snow, p))?;
    let like = |i: usize| colors[i / map::WIDTH / step * size.0 + i % map::WIDTH / step];
    Some((0..map::WIDTH * map::HEIGHT).map(like).collect())
}

fn pixel(origin: Origin, snow: &Cover, p: IVec2) -> [u8; 4] {
    let glimpse = origin.glimpse(p.x, p.y);
    let height = (glimpse.height - WATER_LEVEL as f32).max(0.0);
    map::glimpse_color(&glimpse, p, snow).extend(height).to_array().map(|c| c as u8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use taiga_sim::overview::middle;

    fn place(x: usize, z: usize) -> IVec2 {
        IVec2::new(middle(x, map::WIDTH), middle(z, map::HEIGHT))
    }

    #[test]
    fn the_north_is_frozen_and_the_south_is_ocean() {
        // Some of a row, with the snow that's in the middle of it.
        let row = |seed: u32, z: usize| {
            let snow = Cover::all_like(seed, MORNING, place(map::WIDTH / 2, z).as_vec2());
            (32..map::WIDTH).step_by(64).map(|x| pixel(seed.into(), &snow, place(x, z))).collect::<Pixels>()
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
    fn zooming_glides_to_where_it_goes() {
        let mut orbit = Orbit::new(0.0, 0.0, 5.0);
        orbit.zoom(-2);
        assert_eq!(orbit.distance, 5.0);
        // However long frames take.
        let mut other = Orbit { ..orbit };
        orbit.pass(0.1);
        (0..10).for_each(|_| other.pass(0.01));
        assert!((orbit.distance - other.distance).abs() < 1e-3 && orbit.distance < 4.7);
        orbit.pass(1.0);
        assert!((orbit.distance - orbit.toward).abs() < 1e-3);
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
