//! Boats, as far as they're built, and what's in them.

use crate::crates;
use crate::light::{Level, Lights};
use crate::mesh::{Lit, Vertex, add_beam, add_box, crate_or_chest};
use crate::textures;
use glam::{IVec3, Quat, Vec3};
use taiga_sim::boats::{Boat, DEPTH, Dragged, FLOOR, Fitting, Hull};
use taiga_sim::sleds::CRATE_SIZE;
use taiga_sim::{Block, Point, Sim};

/// How far away they're drawn, in blocks.
const SEEN: f32 = 96.0;
/// How wide the bottom is, compared to the top.
const BOTTOM: f32 = 0.84;
/// How much higher the tips are.
const SHEER: f32 = 0.22;
/// Where the player holds the rope, above their feet.
const HELD: f32 = 0.9;

/// Across the hull at some point along it.
#[derive(Clone, Copy)]
struct Cut {
    z: f32,
    /// Half of its width at the top.
    half: f32,
    top: f32,
}

impl Cut {
    fn top(self, side: f32) -> Vec3 {
        Vec3::new(side * self.half, self.top, self.z)
    }

    fn bottom(self, side: f32) -> Vec3 {
        Vec3::new(side * self.half * BOTTOM, 0.04, self.z)
    }

    fn at(self, side: f32, y: f32) -> Vec3 {
        self.bottom(side).lerp(self.top(side), (y - 0.04) / (self.top - 0.04))
    }
}

/// The front, middle and back of a section.
fn cuts(boat: &Boat, i: usize) -> [Cut; 3] {
    let half = |i: usize| {
        let is_end = i == 0 || i + 1 == boat.len();
        let width = boat.sections[i].width as f32 / 2.0;
        if is_end { width.min(0.36) } else { width }
    };
    let z = boat.along(i);
    let edge = |other: Option<usize>, z: f32| match other.filter(|&o| o < boat.len()) {
        Some(o) if boat.sections[o].width > 0 => Cut { z, half: (half(i) + half(o)) / 2.0, top: DEPTH },
        Some(_) => Cut { z, half: half(i), top: DEPTH },
        None => Cut { z, half: 0.03, top: DEPTH + SHEER },
    };
    let is_end = i == 0 || i + 1 == boat.len();
    let middle = Cut { z, half: half(i), top: if is_end { DEPTH + 0.3 * SHEER } else { DEPTH } };
    [edge(i.checked_sub(1), z - 0.5), middle, edge(Some(i + 1), z + 0.5)]
}

/// Seen from both sides.
fn add_sheet(out: &mut Vec<Vertex>, corners: [Vec3; 4], layer: u8, lit: Lit, place: impl Fn(Vec3) -> Vec3) {
    let wide = (corners[0].distance(corners[1]) * 16.0).round().clamp(1.0, 16.0) as u8;
    let high = (corners[1].distance(corners[2]) * 16.0).round().clamp(1.0, 16.0) as u8;
    let uv = [[0, high], [wide, high], [wide, 0], [0, 0]];
    let face = [0, 1, 2, 3].map(|i| lit.vertex(place(corners[i]), [uv[i][0], uv[i][1], layer]));
    out.extend(face);
    out.extend(face.into_iter().rev());
}

/// `t` (0 to 1) of the way from the last tick to this one.
pub fn paint(sim: &Sim, lights: &Lights, eye: Point, t: f32) -> Vec<Vertex> {
    let mut out = Vec::new();
    for (n, boat) in sim.boats.iter().enumerate() {
        let (pos, yaw) = boat.drawn(t);
        if pos.distance(eye) > SEEN {
            continue;
        }
        let pos = pos.raw();
        let lit = Lit::at(sim, lights, pos.floor().as_ivec3() + IVec3::Y, pos + Vec3::Y * 0.9);
        let turn = boat.turn(yaw);
        let place = |p: Vec3| pos + turn * p;
        for i in 0..boat.len() {
            section(&mut out, boat, i, lit, place);
            for (k, fitting) in boat.sections[i].room.iter().enumerate() {
                let at = boat.room_at(i, k);
                match fitting {
                    Some(Fitting::Seat) => seat(&mut out, at, lit, place),
                    Some(Fitting::Crate(loaded)) => {
                        // From the corner of a whole one.
                        let on = |p: Vec3| place(at + (p - Vec3::new(0.5, 0.0, 0.5)) * CRATE_SIZE);
                        crate_or_chest(&mut out, loaded.block(), lit, on);
                        if let Some(stored) = &loaded.stored {
                            let cell = IVec3::new(n as i32, i as i32 + 1, k as i32);
                            crates::fill(&mut out, stored, cell, lit, on);
                        }
                    }
                    None => {}
                }
            }
        }
        for &(_, (i, k)) in &boat.rowers {
            // Or it's held out of the water.
            let stroke = boat.stroke.unwrap_or(0.75);
            let side = boat.sections[i].width as f32 / 2.0 + 0.15;
            paddle(&mut out, boat.room_at(i, k), side, stroke, lit, place);
        }
        let dragged = boat.dragged.and_then(|(id, dragged)| Some((sim.someone(id)?, dragged)));
        if let Some((who, dragged)) = dragged.filter(|(who, _)| !who.is_dead) {
            let end = boat.len() as f32 / 2.0 * if dragged == Dragged::ByBow { -1.0 } else { 1.0 };
            let hand = who.player.previous_pos.lerp(who.player.pos, t).near(pos) + Vec3::Y * HELD;
            let tied = place(Vec3::new(0.0, DEPTH, end * 0.96));
            add_beam(&mut out, tied, hand, 0.015, textures::STRAW, lit, |p| p);
        }
    }
    out
}

/// What's invisible but keeps the water that a boat is in from being seen in it.
pub fn lids(sim: &Sim, eye: Point, t: f32) -> Vec<Vertex> {
    let mut out = Vec::new();
    let lit = Lit { shade: 1.0, level: Level::OUTDOORS };
    for boat in sim.boats.iter().filter(|b| b.water < 1.0 && b.is_whole()) {
        let (pos, yaw) = boat.drawn(t);
        if pos.distance(eye) > SEEN {
            continue;
        }
        let pos = pos.raw();
        let turn = boat.turn(yaw);
        for i in 0..boat.len() {
            for pair in cuts(boat, i).windows(2) {
                let corners = [pair[0].top(-1.0), pair[0].top(1.0), pair[1].top(1.0), pair[1].top(-1.0)];
                add_sheet(&mut out, corners, textures::layer(Block::Planks, 0), lit, |p| pos + turn * p);
            }
        }
    }
    out
}

fn section(out: &mut Vec<Vertex>, boat: &Boat, i: usize, lit: Lit, place: impl Fn(Vec3) -> Vec3) {
    let [boards, wood] = [Block::Planks, Block::SpruceLog].map(|block| textures::layer(block, 0));
    let s = &boat.sections[i];
    let z = boat.along(i);
    add_box(out, Vec3::new(-0.07, -0.02, z - 0.5), Vec3::new(0.07, 0.08, z + 0.5), wood, lit, &place);
    // The keel comes up at the tips.
    for (is_tip, end) in [(i == 0, -0.5), (i + 1 == boat.len(), 0.5)] {
        if is_tip && boat.len() > 1 {
            let foot = Vec3::new(0.0, 0.03, z + end * 0.94);
            add_beam(out, foot, foot.with_y(DEPTH + SHEER), 0.055, wood, lit, &place);
        }
    }
    if s.width == 0 {
        return;
    }
    let cuts = cuts(boat, i);
    let middle = cuts[1];
    for side in [-1.0, 1.0] {
        // Inside of the hull.
        let inner = Cut { half: (middle.half - 0.05).max(0.04), ..middle };
        add_beam(out, inner.bottom(side), inner.top(side), 0.035, wood, lit.times(0.9), &place);
    }
    let (left, right) = (middle.bottom(-1.0), middle.bottom(1.0));
    add_beam(out, left + Vec3::Y * 0.04, right + Vec3::Y * 0.04, 0.035, wood, lit.times(0.9), &place);
    let Some(hull) = s.hull else { return };
    let skin = if hull == Hull::Wood { boards } else { textures::TANNED };
    for (pair, thick) in cuts.windows(2).zip([0.035, 0.037]) {
        let [a, b] = [pair[0], pair[1]];
        for side in [-1.0, 1.0] {
            let corners = [a.bottom(side), b.bottom(side), b.top(side), a.top(side)];
            add_sheet(out, corners, skin, lit.times(0.75), &place);
            // Each is as thick as the last isn't, or they'd flicker where they meet.
            add_beam(out, a.top(side), b.top(side), thick, wood, lit, &place);
        }
        let floor = [a.bottom(-1.0), a.bottom(1.0), b.bottom(1.0), b.bottom(-1.0)];
        add_sheet(out, floor, skin, lit.times(0.85), &place);
        if boat.water > 0.02 {
            let y = FLOOR + boat.water * (DEPTH - FLOOR - 0.05);
            let top = [a.at(-1.0, y), a.at(1.0, y), b.at(1.0, y), b.at(-1.0, y)];
            add_sheet(out, top, textures::layer(Block::Water, 1), lit, &place);
        }
    }
    if hull == Hull::Torn {
        // A gash on each side, a bit out from the hull.
        for side in [-1.0, 1.0] {
            let out_by = Vec3::X * side * 0.02;
            let at = |along: f32, y: f32| {
                let to = if along < 0.0 { cuts[0] } else { cuts[2] };
                middle.at(side, y).lerp(to.at(side, y), along.abs() * 2.0) + out_by
            };
            let gash = [at(-0.3, 0.16), at(0.02, 0.2), at(0.3, 0.46), at(-0.05, 0.36)];
            add_sheet(out, gash, textures::FUR[4], lit.times(0.4), &place);
        }
    }
}

fn seat(out: &mut Vec<Vertex>, at: Vec3, lit: Lit, place: impl Fn(Vec3) -> Vec3) {
    let [boards, wood] = [Block::Planks, Block::SpruceLog].map(|block| textures::layer(block, 0));
    add_box(out, at + Vec3::new(-0.34, 0.24, -0.17), at + Vec3::new(0.34, 0.31, 0.17), boards, lit, &place);
    for x in [-0.24, 0.24] {
        add_box(out, at + Vec3::new(x - 0.04, 0.0, -0.1), at + Vec3::new(x + 0.04, 0.24, 0.1), wood, lit, &place);
    }
}

/// How far the blade is out of the water, 0 to 1, and how far ahead, -1 to 1, this far along a stroke.
fn reach(stroke: f32) -> (f32, f32) {
    let (sin, cos) = (stroke * std::f32::consts::TAU).sin_cos();
    ((-sin).max(0.0), cos)
}

/// At the right side of the boat, this far from its middle. It goes back through the water, then forward over it.
fn paddle(out: &mut Vec<Vertex>, seat: Vec3, side: f32, stroke: f32, lit: Lit, place: impl Fn(Vec3) -> Vec3) {
    let (lift, ahead) = reach(stroke);
    let blade = Vec3::new(side + 0.15, 0.08 + 0.2 * lift, seat.z - 0.75 - 0.45 * ahead);
    let grip = Vec3::new(side - 0.05, 0.95, seat.z - 0.5 - 0.15 * ahead);
    let wood = textures::layer(Block::SpruceLog, 0);
    add_beam(out, blade, grip, 0.018, wood, lit, &place);
    let turn = Quat::from_rotation_arc(Vec3::Y, (grip - blade).normalize());
    let boards = textures::layer(Block::Planks, 0);
    let (min, max) = (Vec3::new(-0.09, -0.2, -0.02), Vec3::new(0.09, 0.2, 0.02));
    add_box(out, min, max, boards, lit, |p| place(blade + turn * p));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flicker;

    #[test]
    fn paddles_push_water_back() {
        let way = |stroke: f32| reach(stroke + 0.01).1 - reach(stroke - 0.01).1;
        assert!(reach(0.25).0 == 0.0 && way(0.25) < 0.0);
        assert!(reach(0.75).0 == 1.0 && way(0.75) > 0.0);
    }

    #[test]
    fn does_not_flicker() {
        let lit = Lit { shade: 1.0, level: crate::light::Level::OUTDOORS };
        use taiga_sim::boats::Section;
        let widths: [&[usize]; 6] =
            [&[1], &[1, 1, 1], &[1, 2, 3, 2, 1], &[2, 2, 2], &[1, 2, 3, 4, 4, 3, 2, 1], &[0, 1, 0]];
        for (widths, hull) in widths
            .into_iter()
            .flat_map(|w| [None, Some(Hull::Hide), Some(Hull::Torn), Some(Hull::Wood)].map(|h| (w, h)))
        {
            let mut boat = Boat::at(Vec3::ZERO, 0.0);
            boat.sections = widths.iter().map(|&width| Section { width, hull, room: Default::default() }).collect();
            for water in [0.0, 0.5] {
                boat.water = water;
                for fitting in 0..3 {
                    let mut out = Vec::new();
                    for i in 0..boat.len() {
                        section(&mut out, &boat, i, lit, |p| p);
                        let is_end = i == 0 || i + 1 == boat.len();
                        for at in (0..boat.sections[i].width).filter(|_| !is_end).map(|k| boat.room_at(i, k)) {
                            match fitting {
                                0 => {}
                                1 => seat(&mut out, at, lit, |p| p),
                                _ => {
                                    let on = |p: Vec3| at + (p - Vec3::new(0.5, 0.0, 0.5)) * CRATE_SIZE;
                                    crate_or_chest(&mut out, Block::Crate, lit, on);
                                }
                            }
                        }
                    }
                    let found = flicker::find(&out, vec![]);
                    assert!(found.is_empty(), "{widths:?} {hull:?} {water} {fitting}: {found:?}");
                }
            }
        }
        let mut out = Vec::new();
        paddle(&mut out, Vec3::ZERO, 0.6, 0.2, lit, |p| p);
        assert_eq!(flicker::find(&out, vec![]), []);
    }
}
