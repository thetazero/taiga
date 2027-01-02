//! What of a forge is at the walls of the pit: lava that runs down them, and windows.

use crate::blocks::{Blocks, side_of, square};
use crate::dungeons::Plan;
use crate::dungeons::links::{HALF, is_plain};
use crate::generate::{WATER_LEVEL, bare_ground};
use crate::volcanoes::{self, LAVA, Volcano};
use glam::{IVec3, Vec2};
use std::f32::consts::TAU;
use taiga_matter::Block;
use taiga_matter::block::WAYS;

/// How far apart windows are, how wide each is, and how thick the wall is at most that one goes through.
const WINDOWS: usize = 9;
const WIDE: usize = 3;
const THICK: i32 = 9;

/// Lava runs down the walls of the pit in a few places, between the ways that the bridge can go. Nothing that's built is replaced, or
/// floors would be lava.
pub(super) fn pour_lavafalls(blocks: &mut Blocks, volcano: &Volcano) {
    let (middle, edge) = (volcano.middle, volcano.pit);
    let mut falls = Vec::new();
    for i in 0..8 {
        if blocks.is_lucky(0.5) {
            falls.push((Vec2::from_angle((i as f32 + 0.5) / 8.0 * TAU), blocks.pick(14, 34)));
        }
    }
    for at in square(middle, edge as i32 + 2) {
        let off = (at - middle).as_vec2();
        let far = off.length();
        if !(edge - 6.0..edge + 1.5).contains(&far) {
            continue;
        }
        let Some((_, high)) = falls.iter().find(|(way, _)| way.perp_dot(off).abs() < 1.6 && way.dot(off) > 0.0) else {
            continue;
        };
        // It comes out of the wall, and runs down on it.
        let (low, top) = (WATER_LEVEL + LAVA, bare_ground(blocks.seed, at.x, at.y));
        let inner = middle + (off * (1.0 - 1.0 / far)).round().as_ivec2();
        for y in low + 1..=(low + high).min(top) {
            if y + 1 > top || far < edge - 1.0 || bare_ground(blocks.seed, inner.x, inner.y) < y {
                blocks.wall(IVec3::new(at.x, y, at.y), Block::Lava);
            }
        }
    }
}

/// From ways and rooms onto the lava, wherever the pit is close and nothing else is between. Returns how many cells of wall they go
/// through.
pub(super) fn add_windows(blocks: &mut Blocks, plan: &Plan) -> usize {
    let is_window = |i: usize| i % WINDOWS >= WINDOWS - WIDE;
    let mut places = Vec::new();
    for link in &plan.links {
        for i in (0..link.path.len()).filter(|&i| is_window(i) && is_plain(link, i)) {
            let side = side_of(link.way(i));
            places.extend([side, -side].map(|side| (link.path[i] + side * HALF, side)));
        }
    }
    for room in plan.rooms.iter().filter(|room| !room.kind.is_open) {
        for way in WAYS {
            let beside = room.beside(way).into_iter().enumerate().filter(|(i, _)| is_window(i + WIDE + 1));
            places.extend(beside.map(|(_, p)| (p, way)));
        }
    }
    places.into_iter().filter(|&(p, way)| add_window(blocks, p, way)).count()
}

/// Through the wall beside a cell on the floor, this way, with a sill that one can see over. Returns whether the pit is
/// that close.
fn add_window(blocks: &mut Blocks, p: IVec3, way: IVec3) -> bool {
    let is_pit = |p: IVec3| {
        let volcano = volcanoes::at(blocks.seed, p.x, p.z);
        volcano.is_some_and(|(v, off)| off.length() < v.pit) && bare_ground(blocks.seed, p.x, p.z) < p.y
    };
    let Some(thick) = (1..=THICK).find(|&n| is_pit(p + way * n)) else { return false };
    // The first is its own wall. Nothing else may be by it, above or below either.
    let is_rock = |n: i32| (-1..=3).all(|y| !blocks.all.contains_key(&(p + way * n + IVec3::Y * y)));
    let is_wall = (0..3).all(|y| blocks.all.get(&(p + way + IVec3::Y * y)).is_some_and(|b| b.is_solid()));
    if !is_wall || !(2..=thick).all(is_rock) {
        return false;
    }
    for n in 1..=thick {
        (1..3).for_each(|y| blocks.hollow(p + way * n + IVec3::Y * y));
    }
    [0, 3].into_iter().for_each(|y| blocks.set(p + way + IVec3::Y * y, Block::Obsidian));
    true
}
