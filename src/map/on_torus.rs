//! The map on what the world is, a torus, to turn and look at from all around. North is up on it, as in `globe.rs`: the north
//! ring is along the top, and the south ring along the bottom.

use super::{DARK, Drawn, Map, RINGS};
use crate::donut::{RING, TUBE};
use crate::globe::{Orbit, Picture};
use crate::hud::{Color, LETTER, Layout, Painter};
use glam::{IVec2, Mat4, Vec2, Vec3};
use std::f32::consts::{PI, TAU};
use taiga_sim::torus::AROUND;

/// Land that nobody knows, 0 to 1. It's brighter than on the flat map, for the shape of the torus to be seen.
const UNKNOWN: Vec3 = Vec3::new(0.32, 0.36, 0.39);
/// How many dashes a ring has, and how much of it they are.
const DASHES: i32 = 160;
const DASHED: f32 = 0.6;
/// In how many steps it's looked for what's in front of a place.
const STEPS: i32 = 64;

/// Where a block is, the width of the ring being 2, and which way is up there.
fn place(p: Vec2) -> (Vec3, Vec3) {
    let [around, up] = [p.x, -p.y].map(|v| v / AROUND as f32 * TAU);
    let out = Vec3::new(around.sin(), 0.0, around.cos());
    let normal = out * up.cos() + Vec3::Y * up.sin();
    (out * RING + normal * TUBE, normal)
}

fn is_inside(p: Vec3) -> bool {
    (p.x.hypot(p.z) - RING).hypot(p.y) < TUBE - 0.005
}

/// Whether a block is seen from here, rather than on the far side, or behind another part of the ring.
fn is_seen(eye: Vec3, p: Vec2) -> bool {
    let (at, normal) = place(p);
    let way = eye - at;
    normal.dot(way) > 0.0 && !(1..STEPS).any(|i| is_inside(at + way * (i as f32 / STEPS as f32)))
}

/// From how far it's looked at at first, and how much farther up or down than straight at the player, for its shape to be seen.
const AWAY: f32 = 4.5;
const TILT: f32 = 0.35;
/// How squarely the land that the player is on has to be seen then, 0 to 1.
const SQUARELY: f32 = 0.35;

/// From where to look at it to see the player, who is here.
pub fn over(player: Vec2) -> Orbit {
    let (at, normal) = place(player);
    let around = player.x / AROUND as f32 * TAU;
    let up = at.y.atan2(at.x.hypot(at.z));
    let from = |around: f32, more: f32| Orbit::new(around, (up.abs() + TILT + more).copysign(up), AWAY);
    let is_good = |orbit: &Orbit| {
        let eye = orbit.view(1.0, 0.0).1;
        is_seen(eye, player) && normal.dot((eye - at).normalize()) > SQUARELY
    };
    // The inside is seen from higher up, or else from across the hole.
    let all = [around, around + PI].into_iter().flat_map(|around| (0..12).map(move |i| (around, i as f32 * 0.1)));
    all.map(|(around, more)| from(around, more)).find(is_good).unwrap_or_else(|| from(around, 0.0))
}

/// It, as it's looked at.
pub struct View {
    to_screen: Mat4,
    eye: Vec3,
    size: Vec2,
}

impl View {
    pub fn of(map: &Map, layout: &Layout) -> Self {
        let (to_screen, eye, _) = map.orbit.view(layout.size.x / layout.size.y, 0.0);
        Self { to_screen, eye, size: layout.size }
    }

    fn project(&self, p: Vec2) -> Vec2 {
        let p = self.to_screen.project_point3(place(p).0);
        Vec2::new(1.0 + p.x, 1.0 - p.y) / 2.0 * self.size
    }

    /// Where a block is on the screen, in units, if it's seen.
    pub fn find(&self, p: Vec2) -> Option<Vec2> {
        is_seen(self.eye, p).then(|| self.project(p))
    }

    /// Which way on the screen someone goes who goes this way there.
    pub fn way(&self, p: Vec2, ahead: Vec2) -> Vec2 {
        (self.project(p + ahead * 50.0) - self.project(p)).normalize_or(ahead)
    }
}

/// Where the world is in this picture of the land.
pub fn picture(drawn: Option<Drawn>) -> Picture {
    let whole = drawn.filter(|drawn| (drawn.end() - drawn.corner).cmpge(IVec2::splat(AROUND)).all());
    let Some(Drawn { corner, texel }) = whole else {
        // Only some of it was drawn until now, for the flat map.
        return Picture { unknown: UNKNOWN.extend(2.0), ..Picture::whole() };
    };
    let around = AROUND / texel;
    let first = (IVec2::splat(-AROUND / 2) - corner).map(|v| (v / texel).rem_euclid(around));
    Picture { first, around: IVec2::splat(around), unknown: UNKNOWN.extend(1.0) }
}

/// What's on it, over the land. That and the space around it are drawn before.
pub fn paint(ui: &mut Painter, map: &Map, view: &View) {
    // Nothing in the world around the player shows, as under the flat map.
    ui.out.clear();
    RINGS.into_iter().for_each(|ring| paint_ring(ui, map, view, ring));
}

fn paint_ring(ui: &mut Painter, map: &Map, view: &View, (name, z, color): (&str, i32, Color)) {
    let at = |around: f32| Vec2::new(around * AROUND as f32, z as f32);
    for (width, color) in [(4.0, DARK), (2.0, color)] {
        for i in 0..DASHES {
            let ends = [0.0, DASHED].map(|part| view.find(at((i as f32 + part) / DASHES as f32)));
            if let [Some(a), Some(b)] = ends {
                let side = (b - a).perp().normalize_or_zero() * width / 2.0;
                ui.quad([a - side, b - side, b + side, a + side], None, color);
            }
        }
    }
    // Beside the middle, where the player mostly is.
    let front = map.orbit.yaw() / TAU;
    if let Some(p) = [0.08, -0.08].into_iter().find_map(|by| view.find(at(front + by))) {
        let width = name.len() as f32 * LETTER;
        let at = (p - Vec2::new(width, LETTER) / 2.0).round();
        ui.boxed(at - 2.0, Vec2::new(width, LETTER) + 4.0, None, DARK);
        ui.text(at.x, at.y, name, color);
    }
}

#[cfg(test)]
mod tests {
    use super::super::{HEIGHT, WIDTH};
    use super::*;

    const HALF: f32 = AROUND as f32 / 2.0;

    #[test]
    fn it_has_no_edges() {
        let same = |a: Vec2, b: Vec2| place(a).0.distance(place(b).0) < 1e-3;
        assert!(same(Vec2::new(-HALF, 700.0), Vec2::new(HALF, 700.0)));
        assert!(same(Vec2::new(700.0, -HALF), Vec2::new(700.0, HALF)));
        // The rings are along the top and the bottom, so just as far around as the middle of the tube.
        let north = place(Vec2::new(500.0, -HALF / 2.0)).0;
        assert!((north.y - TUBE).abs() < 1e-3 && (north.x.hypot(north.z) - RING).abs() < 1e-3);
    }

    #[test]
    fn the_far_side_and_what_is_behind_the_ring_are_hidden() {
        let front = Vec3::Z * 5.0;
        assert!(is_seen(front, Vec2::ZERO) && !is_seen(front, Vec2::new(HALF, 0.0)));
        // Across the hole: it faces here, but the near part of the ring is in front of it, unless it's seen from above.
        let across = Vec2::new(HALF, HALF);
        let above = Vec3::new(0.0, 4.0, 3.0);
        assert!(!is_seen(front, across) && is_seen(above, across));
    }

    #[test]
    fn the_whole_world_is_found_in_the_picture() {
        for middle in [Vec2::ZERO, Vec2::new(9_000.0, -14_000.0), Vec2::splat(40_000.0)] {
            let drawn = Drawn::around((middle - HALF, middle + HALF));
            let Picture { first, around, unknown } = picture(Some(drawn));
            // That pixel has the north west of the world, and there's as much after it as it takes, or it starts over.
            let block = drawn.corner + first * drawn.texel;
            assert!(((block + AROUND / 2) % AROUND) == IVec2::ZERO && first.cmplt(around).all() && unknown.w == 1.0);
            assert!(
                (around * drawn.texel) == IVec2::splat(AROUND) && around.x <= WIDTH as i32 && around.y <= HEIGHT as i32
            );
        }
        let some = Drawn::around((Vec2::ZERO, Vec2::splat(400.0)));
        assert!([Some(some), None].into_iter().all(|drawn| picture(drawn).unknown.w == 2.0));
    }
}
