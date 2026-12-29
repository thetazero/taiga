//! The map on what the world is, a torus, to turn and look at from all around. North is up on it, as in `globe.rs`: the north
//! ring is along the top, and the south ring along the bottom.

use super::{DARK, Drawn, Map, RINGS};
use crate::donut::{RING, TUBE};
use crate::globe::Orbit;
use crate::hud::{Color, LETTER, Layout, Painter};
use glam::{Mat4, Vec2, Vec3};
use std::f32::consts::{PI, TAU};
use taiga_sim::torus::AROUND;

const SPACE: Color = [9, 11, 15, 255];
/// Land that nobody knows. It's brighter than on the flat map, for the shape of the torus to be seen.
const UNKNOWN: Color = [74, 84, 90, 255];
/// How many flat pieces it's made of, around the world and around its tube.
const PIECES: (i32, i32) = (128, 64);
/// How many blocks wide those are.
const PIECE: Vec2 = Vec2::new(AROUND as f32 / PIECES.0 as f32, AROUND as f32 / PIECES.1 as f32);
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
    sun: Vec3,
    size: Vec2,
}

impl View {
    pub fn of(map: &Map, layout: &Layout) -> Self {
        let (to_screen, eye, sun) = map.orbit.view(layout.size.x / layout.size.y, 0.0);
        Self { to_screen, eye, sun, size: layout.size }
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

/// Where a piece that starts here is in the picture of the land: its north west and its south east, 0 to 1. None if the
/// picture isn't of the whole world yet.
fn in_picture(drawn: Drawn, start: Vec2) -> Option<[Vec2; 2]> {
    let (corner, size) = (drawn.corner.as_vec2(), (drawn.end() - drawn.corner).as_vec2());
    let from = (start - corner).rem_euclid(Vec2::splat(AROUND as f32));
    size.cmpge(AROUND as f32 + PIECE).all().then(|| [from / size, (from + PIECE) / size])
}

pub fn paint(ui: &mut Painter, map: &Map, view: &View) {
    ui.rect(0.0, 0.0, ui.size.x, ui.size.y, SPACE);
    let mut pieces = Vec::new();
    for (x, z) in (0..PIECES.1).flat_map(|z| (0..PIECES.0).map(move |x| (x, z))) {
        let start = Vec2::new(x as f32, z as f32) * PIECE;
        let corners = [Vec2::Y, Vec2::ONE, Vec2::X, Vec2::ZERO].map(|corner| view.project(start + corner * PIECE));
        // Those that are seen from behind are on the far side.
        if (corners[2] - corners[0]).perp_dot(corners[3] - corners[1]) < 0.0 {
            let (at, normal) = place(start + PIECE / 2.0);
            pieces.push((at.distance(view.eye), start, corners, normal));
        }
    }
    // The nearest go on top.
    pieces.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (_, start, corners, normal) in pieces {
        let light = (0.5 + 0.6 * normal.dot(view.sun).max(0.0)).min(1.0);
        let [r, g, b] = [0, 1, 2].map(|i| (f32::from(UNKNOWN[i]) * light) as u8);
        ui.quad(corners, None, [r, g, b, 255]);
        if let Some([from, to]) = map.drawn.and_then(|drawn| in_picture(drawn, start)) {
            ui.land_piece(corners, [Vec2::new(from.x, to.y), to, Vec2::new(to.x, from.y), from], light);
        }
    }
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
    fn pieces_are_found_in_a_picture_of_the_whole_world() {
        let whole = Drawn::around((Vec2::splat(-HALF), Vec2::splat(HALF)));
        for start in [Vec2::ZERO, Vec2::splat(AROUND as f32) - PIECE, Vec2::new(HALF, HALF)] {
            let [from, to] = in_picture(whole, start).unwrap();
            assert!(from.min_element() >= 0.0 && to.max_element() <= 1.0 && from.cmplt(to).all());
        }
        assert!(in_picture(Drawn::around((Vec2::ZERO, Vec2::splat(400.0))), Vec2::ZERO).is_none());
    }
}
