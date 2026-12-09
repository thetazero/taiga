//! The map: the land, with the season's snow and ice, and the player's marks on it. North is up.

use crate::cover;
use crate::far;
use crate::hud::{Color, Layout, Painter, RED, WHITE, YELLOW};
use glam::{IVec2, Vec2, Vec3};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use taiga_sim::generate::{self, TREE_CELL};
use taiga_sim::{Block, Item, Land, Sim, climate};

/// Of the picture of the land, in pixels.
pub const WIDTH: usize = 1024;
pub const HEIGHT: usize = 640;
const SIZE: IVec2 = IVec2::new(WIDTH as i32, HEIGHT as i32);
/// The most blocks to a pixel of it. All of it has to fit in a `cover::Map`.
const COARSEST: i32 = 8;
/// Blocks to a unit of the screen.
const ZOOMS: [f32; 4] = [0.5, 1.0, 2.0, 4.0];
/// How much more than what's seen is drawn, so that there's some left to move into.
const SPARE: f32 = 1.15;
/// After how many seconds it's drawn anew, for the snow.
const INTERVAL: f64 = 20.0;
const THREADS: usize = 4;

/// What's there until the land is drawn.
const PAPER: Color = [38, 44, 46, 255];
const DARK: Color = [20, 20, 24, 255];
/// Half the width of a mark, in units, for pointing at it.
const MARK: f32 = 7.0;
/// How far the mouse may move in a click, in pixels, before it's a drag.
const CLICK: f32 = 5.0;

/// A picture of the land.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Drawn {
    /// The block at its top left.
    corner: IVec2,
    /// Blocks to a pixel.
    texel: i32,
}

/// What's seen: from where to where, in blocks.
pub type Seen = (Vec2, Vec2);

impl Drawn {
    fn around((min, max): Seen) -> Self {
        let wanted = (max - min) * SPARE / SIZE.as_vec2();
        let mut texel = 1;
        while texel < COARSEST && (texel as f32) < wanted.max_element() {
            texel *= 2;
        }
        // Always on the same blocks, so that it doesn't flicker when it's drawn anew.
        let corner = ((min + max) / 2.0 / texel as f32).floor().as_ivec2() - SIZE / 2;
        Self { corner: corner * texel, texel }
    }

    fn end(self) -> IVec2 {
        self.corner + SIZE * self.texel
    }

    fn shows(self, (min, max): Seen) -> bool {
        min.cmpge(self.corner.as_vec2()).all() && max.cmple(self.end().as_vec2()).all()
    }
}

/// The open map.
pub struct Map {
    /// The block in the middle.
    center: Vec2,
    zoom: usize,
    /// In pixels.
    cursor: Vec2,
    /// Where the mouse was pressed, if it's down, and whether it has been dragged from there.
    pressed: Option<(Vec2, bool)>,
    /// The land that the renderer has.
    pub drawn: Option<Drawn>,
}

impl Map {
    pub fn new(player: Vec3, cursor: Vec2) -> Self {
        Self { center: Vec2::new(player.x, player.z), zoom: 1, cursor, pressed: None, drawn: None }
    }

    fn scale(&self) -> f32 {
        ZOOMS[self.zoom]
    }

    /// Where a block is on the screen, in units.
    fn on_screen(&self, layout: &Layout, p: Vec2) -> Vec2 {
        (p - self.center) / self.scale() + layout.size / 2.0
    }

    /// The block at a pixel.
    fn at(&self, layout: &Layout, pixel: Vec2) -> Vec2 {
        (pixel / layout.scale - layout.size / 2.0) * self.scale() + self.center
    }

    pub fn seen(&self, layout: &Layout) -> Seen {
        (self.at(layout, Vec2::ZERO), self.at(layout, layout.size * layout.scale))
    }

    /// In or out, by what's under the cursor.
    pub fn zoom(&mut self, layout: &Layout, out: i32) {
        let before = self.at(layout, self.cursor);
        self.zoom = self.zoom.saturating_add_signed(out as isize).min(ZOOMS.len() - 1);
        self.center += before - self.at(layout, self.cursor);
    }

    pub fn zoom_out(&mut self) {
        self.zoom = (self.zoom + 1).min(ZOOMS.len() - 1);
    }

    pub fn move_cursor(&mut self, layout: &Layout, to: Vec2) {
        if let Some((start, dragged)) = &mut self.pressed {
            if !*dragged && start.distance(to) > CLICK {
                *dragged = true;
                // All of it counts.
                self.cursor = *start;
            }
            if *dragged {
                self.center -= (to - self.cursor) / layout.scale * ZOOMS[self.zoom];
            }
        }
        self.cursor = to;
    }

    pub fn press(&mut self) {
        self.pressed = Some((self.cursor, false));
    }

    /// Returns whether it was a click.
    pub fn release(&mut self) -> bool {
        self.pressed.take().is_some_and(|(_, dragged)| !dragged)
    }

    /// Where the middle of a mark with this icon is on the screen, in units.
    fn middle(&self, layout: &Layout, icon: &Icon, mark: IVec2) -> Vec2 {
        self.on_screen(layout, mark.as_vec2() + 0.5) - Vec2::Y * icon.up * PIXEL
    }

    fn is_pointed_at(&self, layout: &Layout, icon: &Icon, mark: IVec2) -> bool {
        let away = self.middle(layout, icon, mark) - self.cursor / layout.scale;
        away.abs().max_element() <= MARK
    }

    /// Remove the mark that's pointed at, or else place a waypoint there.
    pub fn mark(&self, layout: &Layout, sim: &mut Sim) {
        // The one on top first.
        for (marks, icon) in [(&mut sim.waypoints, &WAYPOINT), (&mut sim.deaths, &SKULL)] {
            if let Some(i) = marks.iter().rposition(|&p| self.is_pointed_at(layout, icon, p)) {
                marks.remove(i);
                return;
            }
        }
        sim.waypoints.push(self.at(layout, self.cursor).floor().as_ivec2());
    }
}

/// The size of a pixel of these, in units.
const PIXEL: f32 = 1.5;
struct Icon {
    /// `#` is in color, and `o` dark.
    rows: [&'static str; 9],
    color: Color,
    /// How far its middle is over the spot, in its pixels.
    up: f32,
}

/// Its tip is on the spot.
const WAYPOINT: Icon = Icon {
    rows: [
        "  ooooo  ",
        " o#####o ",
        "o###o###o",
        "o##ooo##o",
        "o###o###o",
        " o#####o ",
        "  o###o  ",
        "   o#o   ",
        "    o    ",
    ],
    color: YELLOW,
    up: 4.0,
};
/// Where the player died.
const SKULL: Icon = Icon {
    rows: [
        " ooooooo ",
        "o#######o",
        "o#######o",
        "o#oo#oo#o",
        "o#oo#oo#o",
        "o###o###o",
        " o#####o ",
        " o#o#o#o ",
        "  ooooo  ",
    ],
    color: RED,
    up: 0.0,
};

fn paint_icon(ui: &mut Painter, middle: Vec2, icon: &Icon, color: Color) {
    let corner = (middle - 4.5 * PIXEL).round();
    for (y, row) in icon.rows.iter().enumerate() {
        for (x, c) in row.chars().enumerate().filter(|&(_, c)| c != ' ') {
            let color = if c == '#' { color } else { DARK };
            let at = corner + Vec2::new(x as f32, y as f32) * PIXEL;
            ui.boxed(at, Vec2::splat(PIXEL), None, color);
        }
    }
}

/// An arrow that points where the player looks.
fn arrow(ui: &mut Painter, middle: Vec2, ahead: Vec2) {
    for (size, color) in [(1.0, DARK), (0.68, [255, 110, 30, 255])] {
        let point = |forward: f32, right: f32| middle + (ahead * forward + ahead.perp() * right) * size;
        ui.quad([point(10.0, 0.0), point(-7.5, 7.5), point(-4.0, 0.0), point(-7.5, -7.5)], None, color);
    }
}

pub fn paint(ui: &mut Painter, sim: &Sim, layout: &Layout, map: &Map) {
    ui.rect(0.0, 0.0, ui.size.x, ui.size.y, PAPER);
    if let Some(drawn) = map.drawn {
        let from = map.on_screen(layout, drawn.corner.as_vec2());
        ui.land(from, map.on_screen(layout, drawn.end().as_vec2()) - from);
    }
    let on_screen = |p: IVec2| map.on_screen(layout, p.as_vec2() + 0.5);
    if let Some(p) = sim.bed() {
        let at = on_screen(IVec2::new(p.x, p.z)).round();
        ui.boxed(at - 11.0, Vec2::splat(22.0), None, DARK);
        ui.boxed(at - 10.0, Vec2::splat(20.0), None, [196, 178, 140, 255]);
        ui.item(at - 9.0, 18.0, Item::Block(Block::Bed), [255; 3]);
    }
    for (marks, icon) in [(&sim.deaths, &SKULL), (&sim.waypoints, &WAYPOINT)] {
        for &p in marks {
            let color = if map.is_pointed_at(layout, icon, p) { WHITE } else { icon.color };
            paint_icon(ui, map.middle(layout, icon, p), icon, color);
        }
    }
    let player = &sim.player;
    let ahead = Vec2::new(player.yaw.sin(), -player.yaw.cos());
    arrow(ui, map.on_screen(layout, Vec2::new(player.pos.x, player.pos.z)), ahead);
}

/// Draws the land, in the background.
pub struct Cartographer {
    requests: Sender<(Drawn, f64)>,
    made: Receiver<Vec<[u8; 4]>>,
    /// What's being drawn, and what was, and as of when.
    pending: Option<(Drawn, f64)>,
    newest: Option<(Drawn, f64)>,
    settled: bool,
}

impl Cartographer {
    pub fn new(land: Arc<Land>) -> Self {
        let (requests, request_rx) = channel::<(Drawn, f64)>();
        let (made_tx, made) = channel();
        std::thread::spawn(move || {
            let mut snow: Option<(f64, IVec2, cover::Map)> = None;
            while let Ok((area, time)) = request_rx.recv() {
                let corner = area.corner.div_euclid(IVec2::splat(cover::SPACING as i32));
                if !snow.as_ref().is_some_and(|(t, c, _)| *c == corner && (t - time).abs() < INTERVAL) {
                    snow = Some((time, corner, cover::Map::new(land.seed, time, corner)));
                }
                let Some((.., snow)) = &snow else { continue };
                if made_tx.send(draw(&land, area, time, snow)).is_err() {
                    break;
                }
            }
        });
        Self { requests, made, pending: None, newest: None, settled: false }
    }

    /// Catch up with what's seen, and the time. Doesn't block. Returns the land, if it was drawn anew.
    pub fn update(&mut self, seen: Seen, time: f64) -> Option<Vec<[u8; 4]>> {
        let pixels = self.made.try_recv().ok();
        if pixels.is_some() {
            self.newest = self.pending.take();
        }
        let wanted = Drawn::around(seen);
        self.settled = self.newest.is_some_and(|(drawn, t)| {
            // As much of it as there can be.
            let shows = drawn.shows(seen) || drawn == wanted;
            drawn.texel == wanted.texel && shows && (t - time).abs() < INTERVAL
        });
        if !self.settled && self.pending.is_none() {
            self.pending = Some((wanted, time));
            self.requests.send((wanted, time)).expect("its thread outlives it");
        }
        pixels
    }

    pub fn drawn(&self) -> Option<Drawn> {
        self.newest.map(|(drawn, _)| drawn)
    }

    pub fn is_settled(&self) -> bool {
        self.settled
    }
}

const SNOW: Vec3 = Vec3::new(206.0, 212.0, 221.0);
/// Snow hides this much of trees and of ice at most, so that woods and lakes are still seen in winter.
const ON_TREES: f32 = 0.45;
const ON_ICE: f32 = 0.45;

fn rgb([r, g, b, _]: [u8; 4]) -> Vec3 {
    Vec3::new(r.into(), g.into(), b.into())
}

/// The land, in rows from the north.
fn draw(land: &Land, area: Drawn, time: f64, snow: &cover::Map) -> Vec<[u8; 4]> {
    let mut pixels = vec![[0; 4]; WIDTH * HEIGHT];
    let rows = HEIGHT / THREADS;
    std::thread::scope(|scope| {
        for (i, part) in pixels.chunks_mut(rows * WIDTH).enumerate() {
            scope.spawn(move || draw_rows(land, area, time, snow, (i * rows) as i32, part));
        }
    });
    pixels
}

fn draw_rows(land: &Land, area: Drawn, time: f64, snow: &cover::Map, first: i32, pixels: &mut [[u8; 4]]) {
    let texel = area.texel;
    let start = area.corner + IVec2::Y * first * texel;
    let block = |x: i32, z: i32| start + IVec2::new(x, z) * texel + texel / 2;
    let mut heights: Vec<i32> = (0..SIZE.x).map(|x| land.ground(block(x, -1).x, block(x, -1).y)).collect();
    for (z, row) in pixels.chunks_exact_mut(WIDTH).enumerate() {
        for (x, pixel) in row.iter_mut().enumerate() {
            let p = block(x as i32, z as i32);
            let (y, top) = land.top(p.x, p.y);
            // Salt is for finding.
            let top = if top == Block::RockSalt { Block::Moss } else { top };
            let north = std::mem::replace(&mut heights[x], y);
            let level = land.level(p.x, p.y);
            let color = if y < level {
                water_color(far::water(level - y, top), p, snow)
            } else {
                // Lit from the north.
                let slope = (y - north.max(level.min(y) - 1)) as f32 / texel as f32;
                let layers = snow.snow(Vec3::new(p.x as f32, y as f32, p.y as f32));
                rgb(far::color(top)).lerp(SNOW, layers.min(1.0)) * (1.0 + slope * 0.12).clamp(0.75, 1.15)
            };
            *pixel = color.extend(255.0).to_array().map(|c| c as u8);
        }
    }
    // Those in the next part may reach into this one.
    let reach = TREE_CELL;
    let end = start + IVec2::new(SIZE.x, (pixels.len() / WIDTH) as i32) * texel;
    let cells = |from: i32, to: i32| (from - reach).div_euclid(TREE_CELL)..=(to + reach).div_euclid(TREE_CELL);
    for cell_z in cells(start.y, end.y) {
        for cell_x in cells(start.x, end.x) {
            if let Some(tree) = land.tree(cell_x, cell_z)
                && let Some(leaves) = far::leaves(tree.species)
            {
                let layers = snow.snow(Vec3::new(tree.x as f32, tree.y as f32, tree.z as f32));
                let color = tree_color(tree.species, leaves, layers, time);
                let radius = if tree.height < far::FULL_GROWN { 0.6 } else { 1.6 };
                let middle = Vec2::new(tree.x as f32, tree.z as f32) + 0.5 - start.as_vec2();
                stamp(pixels, middle / texel as f32, radius / texel as f32, color);
            }
        }
    }
}

/// A tree, as seen from above.
fn stamp(pixels: &mut [[u8; 4]], middle: Vec2, radius: f32, color: Vec3) {
    let rows = (pixels.len() / WIDTH) as i32;
    let put = |pixels: &mut [[u8; 4]], p: IVec2, light: f32| {
        if p.cmpge(IVec2::ZERO).all() && p.x < SIZE.x && p.y < rows {
            let i = p.y as usize * WIDTH + p.x as usize;
            pixels[i] = (color * light).extend(255.0).to_array().map(|c| c as u8);
        }
    };
    if radius < 1.0 {
        return put(pixels, middle.floor().as_ivec2(), 1.0);
    }
    let reach = radius.ceil() as i32;
    for y in -reach..=reach {
        for x in -reach..=reach {
            let away = Vec2::new(x as f32, y as f32);
            if away.length() <= radius {
                // Lit like the land.
                let light = 1.0 - 0.1 * away.y / radius;
                put(pixels, middle.floor().as_ivec2() + IVec2::new(x, y), light);
            }
        }
    }
}

fn tree_color(species: generate::Species, leaves: [u8; 4], layers: f32, time: f64) -> Vec3 {
    let mut color = rgb(leaves) * 0.9;
    let mut snowy = (layers * 0.35).min(1.0) * ON_TREES;
    use generate::Species::{Birch, Larch, YoungBirch, YoungLarch};
    if matches!(species, Birch | YoungBirch | Larch | YoungLarch) {
        let (turn, bare) = (climate::leaf_turn(time), climate::bareness(time));
        let yellow = color.dot(Vec3::new(0.3, 0.6, 0.1)) * Vec3::new(1.5, 1.18, 0.53);
        color = color.lerp(yellow, turn).lerp(Vec3::new(90.0, 79.0, 68.0), bare);
        snowy *= 1.0 - 0.8 * bare;
    }
    color.lerp(SNOW, snowy)
}

/// It freezes over in stages, as in the far view.
fn water_color(water: [u8; 4], p: IVec2, snow: &cover::Map) -> Vec3 {
    let ice = snow.ice(p.as_vec2());
    let thickness = ice[usize::from(water[3])];
    let stage = |from, to| taiga_sim::noise::smoothstep(from, to, thickness);
    let carries = stage(0.2, 0.3);
    rgb(water)
        .lerp(Vec3::new(97.0, 125.0, 138.0), stage(0.015, 0.03))
        .lerp(Vec3::new(111.0, 145.0, 164.0), carries)
        .lerp(Vec3::new(164.0, 190.0, 204.0), stage(0.55, 0.85))
        .lerp(SNOW, carries * ice.w.min(1.0) * ON_ICE)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: (u32, u32) = (1600, 900);

    #[test]
    fn clicking_places_a_waypoint_and_again_removes_it() {
        let mut sim = taiga_sim::made::sim(1, 1);
        let layout = Layout::new(WINDOW);
        let mut map = Map::new(Vec3::new(1000.5, 60.0, -200.5), Vec2::new(800.0, 450.0));
        map.press();
        assert!(map.release());
        map.mark(&layout, &mut sim);
        assert_eq!(sim.waypoints, [IVec2::new(1000, -201)]);

        // Elsewhere, it's another one.
        map.move_cursor(&layout, Vec2::new(900.0, 450.0));
        map.mark(&layout, &mut sim);
        assert_eq!(sim.waypoints, [IVec2::new(1000, -201), IVec2::new(1050, -201)]);
        map.mark(&layout, &mut sim);
        assert_eq!(sim.waypoints.len(), 1);
    }

    #[test]
    fn dragging_moves_the_land_with_the_cursor() {
        let layout = Layout::new(WINDOW);
        let mut map = Map::new(Vec3::ZERO, Vec2::new(100.0, 100.0));
        let under = map.at(&layout, map.cursor);
        map.press();
        for step in 1..=50 {
            map.move_cursor(&layout, Vec2::new(100.0 + step as f32, 100.0));
        }
        assert!(!map.release());
        assert!(under.distance(map.at(&layout, map.cursor)) < 0.01);
        map.zoom(&layout, 1);
        assert!(under.distance(map.at(&layout, map.cursor)) < 0.01);
    }

    #[test]
    fn what_is_drawn_covers_what_is_seen() {
        for window in [(1280, 720), (1600, 900), (560, 400), (1119, 799), (3840, 2160), (800, 1200)] {
            let layout = Layout::new(window);
            let mut map = Map::new(Vec3::new(-3000.3, 60.0, 77.7), Vec2::ZERO);
            for zoom in 0..ZOOMS.len() {
                map.zoom = zoom;
                let seen = map.seen(&layout);
                assert!(Drawn::around(seen).shows(seen), "{window:?} {zoom}");
            }
        }
    }
}
