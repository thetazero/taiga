//! The map: the land, with the season's snow and ice, the player's marks on it, and where everyone is. North is up.

use crate::cover;
use crate::far;
use crate::friends;
use crate::hud::{self, Color, GRAY, LETTER, Layout, ORANGE, Painter, RED, SHADE, SLOT, WHITE, YELLOW};
use crate::workers::Workers;
use glam::{IVec2, IVec3, Vec2, Vec3};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};
use taiga_sim::background;
use taiga_sim::generate::{self, Glimpse, TREE_CELL, WATER_LEVEL};
use taiga_sim::geothermal;
use taiga_sim::torus::{AROUND, closest, wrap_cell};
use taiga_sim::ways::{CHUNKS, Ways};
use taiga_sim::{
    Action, Block, Chunk, ChunkPos, Item, Land, MAX_NAME, Player, Sign, Sim, Someone, Waypoint, chunk, climate,
};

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
/// How long to wait at least between drawing what changed, while it's open, and while it isn't.
const SOON: Duration = Duration::from_secs(1);
const LATER: Duration = Duration::from_secs(10);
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

    /// Whether nothing else has to be drawn to see this.
    fn does_for(self, seen: Seen) -> bool {
        let wanted = Self::around(seen);
        // As much of it as there can be.
        self == wanted || (self.texel == wanted.texel && self.shows(seen))
    }

    /// The pixels that a chunk can have something to do with, if there are any.
    fn part(self, pos: ChunkPos) -> Option<Part> {
        let middle = ((self.corner + self.end()) / 2).as_vec2();
        let start = (IVec2::new(pos.x, pos.z) * chunk::SIZE).as_vec2();
        let start = Vec2::new(closest(start.x, middle.x), closest(start.y, middle.y)).as_ivec2() - self.corner;
        let pixel = |p: IVec2| p.div_euclid(IVec2::splat(self.texel));
        // Trees reach out of it, and it shades what's south of it.
        let from = pixel(start - 2).max(IVec2::ZERO);
        let to = (pixel(start + chunk::SIZE + 1) + 2).min(SIZE);
        from.cmplt(to).all().then_some(Part { from, to })
    }
}

/// Whether the snow is still about as it was drawn.
fn is_recent(drawn: f64, now: f64) -> bool {
    (drawn - now).abs() < INTERVAL
}

/// A part of the picture, in pixels.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Part {
    from: IVec2,
    to: IVec2,
}

impl Part {
    fn width(self) -> usize {
        (self.to.x - self.from.x) as usize
    }

    fn height(self) -> usize {
        (self.to.y - self.from.y) as usize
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
    /// Which waypoint is being named.
    editing: Option<usize>,
    /// The land that the renderer has.
    pub drawn: Option<Drawn>,
    /// Where the player's bed is.
    pub bed: Option<IVec3>,
}

impl Map {
    pub fn new(player: Vec3, cursor: Vec2) -> Self {
        Self {
            center: Vec2::new(player.x, player.z),
            zoom: 1,
            cursor,
            pressed: None,
            editing: None,
            drawn: None,
            bed: None,
        }
    }

    fn scale(&self) -> f32 {
        ZOOMS[self.zoom]
    }

    /// Where something is on the screen, in units, wherever around the world that's the closest to the middle.
    fn mark_on_screen(&self, layout: &Layout, p: Vec2) -> Vec2 {
        self.on_screen(layout, Vec2::new(closest(p.x, self.center.x), closest(p.y, self.center.y)))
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
        self.mark_on_screen(layout, mark.as_vec2() + 0.5) - Vec2::Y * icon.up * PIXEL
    }

    fn is_pointed_at(&self, layout: &Layout, icon: &Icon, mark: IVec2) -> bool {
        let away = self.middle(layout, icon, mark) - self.cursor / layout.scale;
        away.abs().max_element() <= MARK
    }

    /// Edit the waypoint that's pointed at, or remove such a death, or stop editing, or else place a waypoint there.
    pub fn mark(&mut self, layout: &Layout, sim: &Sim) -> Option<Action> {
        // The one on top first.
        let pointed_at = sim.waypoints.iter().rposition(|w| self.is_pointed_at(layout, icon(w.sign), w.at));
        if pointed_at.is_some() || self.editing.is_some() {
            self.editing = pointed_at;
            return None;
        }
        if let Some(&death) = sim.deaths.iter().rfind(|&&p| self.is_pointed_at(layout, &SKULL, p)) {
            return Some(Action::RemoveDeath(death));
        }
        self.editing = Some(sim.waypoints.len());
        Some(Action::AddWaypoint(Waypoint::new(self.at(layout, self.cursor).floor().as_ivec2())))
    }

    pub fn edit(&mut self, waypoint: usize) {
        self.editing = Some(waypoint);
    }

    pub fn is_editing(&self) -> bool {
        self.editing.is_some()
    }

    pub fn stop_editing(&mut self) {
        self.editing = None;
    }

    fn editor(&self, layout: &Layout, sim: &Sim) -> Option<Editor> {
        let waypoint = sim.waypoints.get(self.editing?)?;
        Some(Editor::new(layout, self.middle(layout, icon(waypoint.sign), waypoint.at)))
    }

    /// Press what's at the cursor in the editor, if that's where it is. Returns what that does, if anything.
    pub fn press_editor(&mut self, layout: &Layout, sim: &Sim) -> Option<Option<Action>> {
        let (editor, i) = (self.editor(layout, sim)?, self.editing?);
        let p = self.cursor / layout.scale;
        let action = editor.at(p).map(|spot| match spot {
            Spot::Sign(sign) => Action::SetSign(i, sign),
            Spot::Remove => {
                self.editing = None;
                Action::RemoveWaypoint(i)
            }
        });
        hud::is_in(p, editor.corner, EDITOR).then_some(action)
    }

    /// Add to the name of the waypoint that's edited, if it's something that can be typed.
    pub fn type_in(&self, sim: &Sim, text: &str) -> Option<Action> {
        let i = self.editing?;
        let mut name = sim.waypoints.get(i)?.name.clone();
        if text.is_empty() || text.contains(char::is_control) {
            return None;
        }
        let room = MAX_NAME.saturating_sub(name.chars().count());
        // Only what there are letters for.
        name.extend(text.chars().filter(|&c| c < '\u{100}').take(room));
        Some(Action::Rename(i, name))
    }

    pub fn erase(&self, sim: &Sim) -> Option<Action> {
        let i = self.editing?;
        let mut name = sim.waypoints.get(i)?.name.clone();
        name.pop();
        Some(Action::Rename(i, name))
    }
}

/// What's drawn of a sign to choose, without the gap.
const BOX: f32 = SLOT - 2.0;
const EDGE: f32 = 6.0;
const INSIDE: f32 = Sign::ALL.len() as f32 * SLOT - 2.0;
const ROW: f32 = 18.0;
const EDITOR: Vec2 = Vec2::new(INSIDE + 2.0 * EDGE, 2.0 * EDGE + 2.0 * (ROW + 4.0) + BOX);

/// Where the name and the sign of a waypoint are edited.
struct Editor {
    corner: Vec2,
}

/// Something to press in it.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Spot {
    Sign(Sign),
    Remove,
}

impl Editor {
    /// Beside a mark, but clear of the time and the vitals.
    fn new(layout: &Layout, mark: Vec2) -> Self {
        let most = layout.size - EDITOR - Vec2::new(4.0, hud::VITALS.y);
        let right = mark.x + 14.0;
        // On the other side, if there's no room.
        let x = if right > most.x { mark.x - 14.0 - EDITOR.x } else { right };
        Self { corner: Vec2::new(x, mark.y - EDITOR.y / 2.0).min(most).max(Vec2::new(4.0, hud::TIME)).round() }
    }

    fn name(&self) -> Vec2 {
        self.corner + EDGE
    }

    fn sign(&self, sign: Sign) -> Vec2 {
        self.name() + Vec2::new(sign as usize as f32 * SLOT, ROW + 4.0)
    }

    fn remove(&self) -> Vec2 {
        self.name() + Vec2::new(0.0, ROW + BOX + 8.0)
    }

    fn at(&self, p: Vec2) -> Option<Spot> {
        if hud::is_in(p, self.remove(), Vec2::new(INSIDE, ROW)) {
            return Some(Spot::Remove);
        }
        Sign::ALL.into_iter().find(|&s| hud::is_in(p, self.sign(s), Vec2::splat(BOX))).map(Spot::Sign)
    }

    fn paint(&self, ui: &mut Painter, waypoint: &Waypoint, cursor: Vec2) {
        let [r, g, b, _] = hud::PANEL;
        ui.boxed(self.corner - 1.0, EDITOR + 2.0, None, GRAY);
        ui.boxed(self.corner, EDITOR, None, [r, g, b, 255]);
        let color = |spot| if self.at(cursor) == Some(spot) { hud::POINTED_AT } else { hud::CELL };

        let at = self.name();
        ui.boxed(at, Vec2::new(INSIDE, ROW), None, hud::CELL);
        let text = at + Vec2::new(4.0, 5.0);
        if waypoint.name.is_empty() {
            ui.text(text.x + 4.0, text.y, "Name", GRAY);
        }
        ui.text(text.x, text.y, &waypoint.name, WHITE);
        let end = text.x + waypoint.name.chars().count() as f32 * LETTER;
        ui.rect(end, text.y - 1.0, 1.0, LETTER + 2.0, WHITE);

        for sign in Sign::ALL {
            let at = self.sign(sign);
            if sign == waypoint.sign {
                ui.boxed(at - 1.0, Vec2::splat(SLOT), None, YELLOW);
            }
            ui.boxed(at, Vec2::splat(BOX), None, color(Spot::Sign(sign)));
            paint_icon(ui, at + BOX / 2.0, icon(sign), icon(sign).color);
        }

        let at = self.remove();
        ui.boxed(at, Vec2::new(INSIDE, ROW), None, color(Spot::Remove));
        let label = "Remove";
        ui.text(at.x + ((INSIDE - label.len() as f32 * LETTER) / 2.0).round(), at.y + 5.0, label, WHITE);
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
const PIN: Icon = Icon {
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
const fn over(rows: [&'static str; 9], color: Color) -> Icon {
    Icon { rows, color, up: 0.0 }
}

const HOUSE: Icon = over(
    [
        "    o    ",
        "   o#o   ",
        "  o###o  ",
        " o#####o ",
        "o#######o",
        "oo#####oo",
        " o##o##o ",
        " o##o##o ",
        " ooooooo ",
    ],
    [226, 168, 112, 255],
);
const FIRE: Icon = over(
    [
        "    o    ",
        "   o#o   ",
        "   o##o  ",
        " oo###oo ",
        "o##o###o ",
        "o#######o",
        "o##ooo##o",
        " o#ooo#o ",
        "  ooooo  ",
    ],
    ORANGE,
);
const TREE: Icon = over(
    [
        "    o    ",
        "   o#o   ",
        "  o###o  ",
        "   o#o   ",
        "  o###o  ",
        " o#####o ",
        "o#######o",
        " ooo#ooo ",
        "   ooo   ",
    ],
    [120, 190, 100, 255],
);
const BERRIES: Icon = over(
    [
        "    o    ",
        "   ooo   ",
        "  oo oo  ",
        " ooo ooo ",
        "o###o###o",
        "o###o###o",
        "o###o###o",
        " ooo ooo ",
        "         ",
    ],
    [236, 96, 130, 255],
);
const FISH: Icon = over(
    [
        "         ",
        "  ooo  oo",
        " o###oo#o",
        "o#o####o ",
        "o######o ",
        " o###oo#o",
        "  ooo  oo",
        "         ",
        "         ",
    ],
    [130, 190, 235, 255],
);
const PAW: Icon = over(
    [
        "  ooooo  ",
        " oo#o#oo ",
        "o#o#o#o#o",
        "o#ooooo#o",
        "oooo#oooo",
        " oo###oo ",
        " o#####o ",
        " o##o##o ",
        "  oo oo  ",
    ],
    [205, 175, 235, 255],
);
const MOUNTAIN: Icon = over(
    [
        "         ",
        "   o     ",
        "  o#o    ",
        "  o#o o  ",
        " o###o#o ",
        " o#####o ",
        "o###o###o",
        "o##o#o##o",
        "ooooooooo",
    ],
    [190, 196, 204, 255],
);

fn icon(sign: Sign) -> &'static Icon {
    match sign {
        Sign::Pin => &PIN,
        Sign::House => &HOUSE,
        Sign::Fire => &FIRE,
        Sign::Tree => &TREE,
        Sign::Berries => &BERRIES,
        Sign::Fish => &FISH,
        Sign::Paw => &PAW,
        Sign::Mountain => &MOUNTAIN,
    }
}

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

/// The arrows of the player and of others.
const ME: Color = [255, 110, 30, 255];
const OTHERS: Color = [70, 190, 255, 255];
/// How far from the edge of the screen those are at least who are somewhere past it, in units.
const MARGIN: f32 = 14.0;
/// How far from the right the time and the date can reach, and some more.
const CLOCK: f32 = 260.0;

/// Which way someone looks, on the map.
fn ahead(player: &Player) -> Vec2 {
    Vec2::new(player.yaw.sin(), -player.yaw.cos())
}

/// Where on a screen of this size to show what's past its edge: on the way there from the middle, but clear of the time and
/// the vitals. None if it isn't past it.
fn at_edge(size: Vec2, p: Vec2) -> Option<Vec2> {
    let (middle, away) = (size / 2.0, p - size / 2.0);
    let past = (away.abs() / (middle - MARGIN)).max_element();
    (past > 1.0).then(|| {
        let at = middle + away / past;
        let (top, bottom) = (hud::TIME + MARGIN, size.y - hud::VITALS.y - MARGIN);
        let y = if at.x > size.x - CLOCK {
            at.y.max(top)
        } else if at.x < hud::VITALS.x + MARGIN {
            at.y.min(bottom)
        } else {
            at.y
        };
        at.with_y(y)
    })
}

/// An arrow that points where someone looks.
fn arrow(ui: &mut Painter, middle: Vec2, ahead: Vec2, color: Color) {
    for (size, color) in [(1.0, DARK), (0.68, color)] {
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
    let on_screen = |p: IVec2| map.mark_on_screen(layout, p.as_vec2() + 0.5);
    if let Some(p) = map.bed {
        let at = on_screen(IVec2::new(p.x, p.z)).round();
        ui.boxed(at - 11.0, Vec2::splat(22.0), None, DARK);
        ui.boxed(at - 10.0, Vec2::splat(20.0), None, [196, 178, 140, 255]);
        ui.item(at - 9.0, 18.0, Item::Block(Block::Bed), [255; 3]);
    }
    let mark = |ui: &mut Painter, icon: &Icon, p: IVec2| {
        let color = if map.is_pointed_at(layout, icon, p) { WHITE } else { icon.color };
        paint_icon(ui, map.middle(layout, icon, p), icon, color);
    };
    for &p in &sim.deaths {
        mark(ui, &SKULL, p);
    }
    for waypoint in &sim.waypoints {
        let icon = icon(waypoint.sign);
        mark(ui, icon, waypoint.at);
        let under = map.middle(layout, icon, waypoint.at) + Vec2::Y * UNDER;
        paint_name(ui, under, &waypoint.name);
    }
    for other in friends::seen(sim) {
        paint_other(ui, layout, map, &other);
    }
    arrow(ui, map.mark_on_screen(layout, sim.player.pos.xz().raw()), ahead(&sim.player), ME);
    if let (Some(editor), Some(i)) = (map.editor(layout, sim), map.editing) {
        editor.paint(ui, &sim.waypoints[i], map.cursor / layout.scale);
    }
}

/// How far below the middle of a mark the top of its name is.
const UNDER: f32 = 11.0;

/// A name, with the middle of its top here, if there is one.
fn paint_name(ui: &mut Painter, top: Vec2, name: &str) {
    let name = name.trim();
    if !name.is_empty() {
        let width = name.chars().count() as f32 * LETTER;
        let at = (top - Vec2::X * width / 2.0).round();
        ui.boxed(at - 2.0, Vec2::new(width + 4.0, LETTER + 4.0), None, SHADE);
        ui.text(at.x, at.y, name, WHITE);
    }
}

/// Where the name of someone past the edge goes, who's shown here at it: all of it is on the screen, and it's over them in the
/// lower half, so that it's clear of the vitals.
fn name_at_edge(size: Vec2, edge: Vec2, name: &str) -> Vec2 {
    let room = name.trim().chars().count() as f32 * LETTER / 2.0 + 4.0;
    let down = if edge.y > size.y / 2.0 { -UNDER - LETTER } else { UNDER };
    Vec2::new(edge.x.min(size.x - room).max(room), edge.y + down)
}

/// Where someone else is, or at the edge, which way that is, and their name.
fn paint_other(ui: &mut Painter, layout: &Layout, map: &Map, who: &Someone) {
    let (player, name) = (who.player, &who.character.name);
    let at = map.mark_on_screen(layout, player.pos.xz().raw());
    let Some(edge) = at_edge(layout.size, at) else {
        paint_name(ui, at + Vec2::Y * UNDER, name);
        return arrow(ui, at, ahead(player), OTHERS);
    };
    paint_name(ui, name_at_edge(layout.size, edge, name), name);
    let way = (at - edge).normalize_or(Vec2::Y);
    for (size, color) in [(1.0, DARK), (0.6, OTHERS)] {
        let point = |forward: f32, right: f32| edge + (way * forward + way.perp() * right) * size;
        // Flat at the back, unlike those who are right there.
        ui.quad([point(12.0, 0.0), point(-6.0, 6.5), point(-6.0, 0.0), point(-6.0, -6.5)], None, color);
    }
}

/// The chunks that are loaded, by where they are in the middle of the world: there, it's known what's frozen.
#[derive(Default)]
struct Loaded(HashMap<ChunkPos, Arc<Chunk>>);

impl Loaded {
    fn of(sim: &Sim) -> Self {
        let near = ChunkPos::containing(sim.player.pos).within(sim.world.load_radius());
        // The outermost aren't frozen as they should be.
        let near = near.into_iter().filter(|&pos| sim.world.is_snowed(pos));
        Self(near.filter_map(|pos| Some((Self::place(pos), sim.world.chunk(pos)?.clone()))).collect())
    }

    fn place(pos: ChunkPos) -> ChunkPos {
        ChunkPos::new(wrap_cell(pos.x, chunk::SIZE), wrap_cell(pos.z, chunk::SIZE))
    }

    /// The ice on the water in a column.
    fn ice(&self, p: IVec2) -> Option<Ice> {
        let chunk = self.0.get(&Self::place(ChunkPos::of_block(p.x, p.y)))?;
        let (x, z) = (p.x.rem_euclid(chunk::SIZE), p.y.rem_euclid(chunk::SIZE));
        let y = chunk.level(x, z);
        let thickness = match chunk.get(x, y, z) {
            Block::ThinIce => 0.1,
            Block::Ice => 0.5,
            Block::ThickIce => 1.0,
            _ => 0.0,
        };
        let snow = chunk.column(x, z).get(y as usize + 1).and_then(|b| b.snow());
        Some(Ice { thickness, snow: snow.map_or(0.0, |(layers, _)| layers.into()) })
    }
}

/// What to draw.
struct Request {
    area: Drawn,
    /// As of when the snow is.
    time: f64,
    /// Only these, over what was drawn before, or else all of it.
    parts: Option<Vec<Part>>,
    loaded: Loaded,
}

/// Draws the land, in the background.
pub struct Cartographer {
    pictures: Workers<Request, Vec<[u8; 4]>>,
    /// What's being drawn, and what was, and as of when.
    pending: Option<(Drawn, f64)>,
    newest: Option<(Drawn, f64)>,
    land: Arc<Land>,
    /// How many of the land's edits are known, and of the changes in the world's log.
    edits: usize,
    log_seen: usize,
    /// The chunks that aren't drawn as they are now.
    changed: HashSet<ChunkPos>,
    /// When something was last to be drawn.
    asked: Instant,
    settled: bool,
}

impl Cartographer {
    pub fn new(land: Arc<Land>) -> Self {
        let mut snow: Option<(f64, IVec2, Arc<cover::Map>)> = None;
        let mut pixels = vec![[0; 4]; WIDTH * HEIGHT];
        let drawn_land = land.clone();
        let pictures = Workers::leading("map", move |request: &Request| {
            let time = request.time;
            let corner = request.area.corner.div_euclid(IVec2::splat(cover::SPACING as i32));
            let known = snow.take().filter(|(t, c, _)| *c == corner && (t - time).abs() < INTERVAL);
            let make = || cover::Map::new(drawn_land.seed, time, corner);
            let made = || std::thread::scope(|scope| background::spawn_in(scope, make).join().expect("it can be made"));
            let (.., snow) = snow.insert(known.unwrap_or_else(|| (time, corner, Arc::new(made()))));
            draw(&drawn_land, request, snow, &mut pixels);
            pixels.clone()
        });
        Self {
            pictures,
            pending: None,
            newest: None,
            land,
            edits: 0,
            log_seen: 0,
            changed: HashSet::new(),
            asked: Instant::now(),
            settled: false,
        }
    }

    /// Catch up with what's seen and what changed there, and if the map is open, with the time. Doesn't block. Returns the
    /// land, if it was drawn anew.
    pub fn update(&mut self, seen: Seen, sim: &Sim, is_open: bool) -> Option<Arc<Vec<[u8; 4]>>> {
        let pixels = self.pictures.made().map(|(_, pixels)| pixels);
        if pixels.is_some() {
            self.newest = self.pending.take();
        }
        self.notice_changes(sim);
        let still_right =
            self.newest.filter(|&(drawn, t)| drawn.does_for(seen) && (!is_open || is_recent(t, sim.time)));
        if let Some((drawn, _)) = still_right {
            self.changed.retain(|&pos| drawn.part(pos).is_some());
        }
        self.settled = still_right.is_some() && self.pending.is_none() && self.changed.is_empty();
        if self.settled || self.pending.is_some() {
            return pixels;
        }
        let (area, time) = still_right.unwrap_or_else(|| (Drawn::around(seen), sim.time));
        if still_right.is_some() && self.asked.elapsed() < if is_open { SOON } else { LATER } {
            return pixels;
        }
        let changed = std::mem::take(&mut self.changed);
        let parts = still_right.map(|_| changed.into_iter().filter_map(|pos| area.part(pos)).collect());
        self.pending = Some((area, time));
        self.asked = Instant::now();
        let request = Request { area, time, parts, loaded: Loaded::of(sim) };
        self.pictures.ask(request);
        pixels
    }

    fn notice_changes(&mut self, sim: &Sim) {
        let edits = self.land.edits_unless_busy(self.edits);
        self.edits += edits.len();
        self.changed.extend(edits);
        // The land doesn't tell what's frozen. That's also news where a chunk has just been loaded, which is logged at its
        // bottom.
        let log = sim.world.log();
        let is_wet = |p: IVec3| sim.world.at(p).is_some_and(Block::is_wet);
        let news = log[self.log_seen..].iter().filter(|change| change.at.y == 0 || is_wet(change.at));
        self.changed.extend(news.map(|change| ChunkPos::of_block(change.at.x, change.at.z)));
        self.log_seen = log.len();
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

/// Draw the land into a picture, in rows from the north.
fn draw(land: &Land, request: &Request, snow: &cover::Map, pixels: &mut [[u8; 4]]) {
    let rows = SIZE.y / THREADS as i32;
    let all =
        || (0..THREADS as i32).map(|i| Part { from: IVec2::new(0, i * rows), to: IVec2::new(SIZE.x, (i + 1) * rows) });
    let parts = request.parts.clone().unwrap_or_else(|| all().collect());
    std::thread::scope(|scope| {
        let draw_some = |i: usize| {
            let some = parts.iter().skip(i).step_by(THREADS);
            some.map(|&part| (part, draw_part(land, request, snow, part))).collect::<Vec<_>>()
        };
        let threads: Vec<_> =
            (0..THREADS.min(parts.len())).map(|i| background::spawn_in(scope, move || draw_some(i))).collect();
        for (part, drawn) in threads.into_iter().flat_map(|thread| thread.join().expect("it can be drawn")) {
            for (z, row) in drawn.chunks_exact(part.width()).enumerate() {
                let start = (part.from.y as usize + z) * WIDTH + part.from.x as usize;
                pixels[start..start + row.len()].copy_from_slice(row);
            }
        }
    });
}

fn draw_part(land: &Land, request: &Request, snow: &cover::Map, part: Part) -> Vec<[u8; 4]> {
    let Request { area, time, loaded, .. } = request;
    let texel = area.texel;
    let (width, height) = (part.width(), part.height());
    let mut pixels = vec![[0; 4]; width * height];
    let start = area.corner + part.from * texel;
    let block = |x: i32, z: i32| start + IVec2::new(x, z) * texel + texel / 2;
    let mut heights: Vec<i32> = (0..width as i32).map(|x| land.ground(block(x, -1).x, block(x, -1).y)).collect();
    for (z, row) in pixels.chunks_exact_mut(width).enumerate() {
        for (x, pixel) in row.iter_mut().enumerate() {
            let p = block(x as i32, z as i32);
            let (y, top) = land.top(p.x, p.y);
            // Salt and coal are for finding.
            let top = match top {
                Block::RockSalt => Block::Moss,
                Block::CoalSeam => Block::BogMoss,
                _ => top,
            };
            let north = std::mem::replace(&mut heights[x], y);
            let level = land.level(p.x, p.y);
            let color = if y < level {
                let water = far::water(level - y, top);
                water_color(water, loaded.ice(p).unwrap_or_else(|| Ice::usual(water, p, snow)))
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
    let end = area.corner + part.to * texel;
    let cells = |from: i32, to: i32| (from - reach).div_euclid(TREE_CELL)..=(to + reach).div_euclid(TREE_CELL);
    for cell_z in cells(start.y, end.y) {
        for cell_x in cells(start.x, end.x) {
            if let Some(tree) = land.tree(cell_x, cell_z)
                && let Some(leaves) = far::leaves(tree.species)
            {
                let layers = snow.snow(Vec3::new(tree.x as f32, tree.y as f32, tree.z as f32));
                let color = tree_color(&tree, leaves, layers, *time);
                let radius = if tree.height < far::FULL_GROWN { 0.6 } else { 1.6 };
                let middle = Vec2::new(tree.x as f32, tree.z as f32) + 0.5 - start.as_vec2();
                stamp(&mut pixels, width, middle / texel as f32, radius / texel as f32, color);
            }
        }
    }
    pixels
}

/// The whole world, from the north, as a square this many pixels wide. Where the player starts is in the middle.
pub fn draw_world(land: &Land, time: f64, width: usize) -> Vec<[u8; 4]> {
    let texel = AROUND / width as i32;
    let snows = WorldSnow::new(land.seed, time);
    let pixel = |x: usize, z: usize| {
        let p = IVec2::new(x as i32, z as i32) * texel + texel / 2 - AROUND / 2;
        let snow = snows.at(p);
        let (y, top) = land.top(p.x, p.y);
        let level = land.level(p.x, p.y);
        if y < level {
            let water = far::water(level - y, top);
            return water_color(water, Ice::usual(water, p, snow));
        }
        let layers = snow.snow(Vec3::new(p.x as f32, y as f32, p.y as f32));
        if let Some(tree) = land.tree(p.x.div_euclid(TREE_CELL), p.y.div_euclid(TREE_CELL))
            && let Some(leaves) = far::leaves(tree.species)
        {
            return tree_color(&tree, leaves, layers, time);
        }
        let slope = (y - land.ground(p.x, p.y - 8)) as f32 / 8.0;
        rgb(far::color(top)).lerp(SNOW, layers.min(1.0)) * (1.0 + slope * 0.3).clamp(0.6, 1.15)
    };
    each_pixel(width, pixel)
}

/// Mountains are lower than this.
const PEAKS: f32 = 290.0;

/// How high the ground of the whole world is, as if there were no water: from black for the lowest to white.
pub fn draw_heights(land: &Land, width: usize) -> Vec<[u8; 4]> {
    let texel = AROUND / width as i32;
    each_pixel(width, |x, z| {
        let p = IVec2::new(x as i32, z as i32) * texel + texel / 2 - AROUND / 2;
        Vec3::splat((land.ground(p.x, p.y) as f32 / PEAKS).clamp(0.0, 1.0) * 255.0)
    })
}

/// Where animals can walk in the whole world: each land that they can't leave without swimming has a color, and water is dark
/// blue. Where they can wade, or walk past, but fish can swim, like in rivers, it's light blue. The largest is green, and those too small to see are white.
pub fn draw_ways(land: &Land, width: usize) -> Vec<[u8; 4]> {
    const COLORS: [[f32; 3]; 8] = [
        [94.0, 140.0, 84.0],
        [214.0, 142.0, 60.0],
        [186.0, 92.0, 150.0],
        [220.0, 200.0, 90.0],
        [200.0, 80.0, 70.0],
        [90.0, 180.0, 180.0],
        [150.0, 120.0, 210.0],
        [160.0, 110.0, 80.0],
    ];
    /// In chunks.
    const SMALL: usize = 64;
    let ways = Ways::guess(land);
    let lands = ways.lands();
    let mut sizes = vec![0; lands.iter().max().map_or(0, |last| *last as usize) + 1];
    lands.iter().for_each(|id| sizes[*id as usize] += 1);
    let chunk = |v: usize| (v * CHUNKS as usize / width + CHUNKS as usize / 2) % CHUNKS as usize;
    each_pixel(width, |x, z| match lands[chunk(z) * CHUNKS as usize + chunk(x)] as usize {
        id if id > 0 && ways.can_swim(ChunkPos::new(chunk(x) as i32, chunk(z) as i32)) => {
            Vec3::new(110.0, 170.0, 220.0)
        }
        0 => Vec3::new(22.0, 34.0, 62.0),
        id if sizes[id] < SMALL => Vec3::splat(255.0),
        1 => COLORS[0].into(),
        id => COLORS[1 + (id - 2) % (COLORS.len() - 1)].into(),
    })
}

/// How much heat there is in the ground of the whole world, from dark to yellow, over where there's land, and the hot springs
/// as white dots.
pub fn draw_geothermal(land: &Land, hot: &[IVec2], width: usize) -> Vec<[u8; 4]> {
    let texel = AROUND / width as i32;
    let mut pixels = each_pixel(width, |x, z| {
        let p = IVec2::new(x as i32, z as i32) * texel + texel / 2 - AROUND / 2;
        let ground = if land.is_wet(p.x, p.y) { Vec3::new(22.0, 34.0, 62.0) } else { Vec3::splat(58.0) };
        let heat = geothermal::strength(land.seed, p.x, p.y).sqrt();
        let glow = Vec3::new(225.0, 45.0, 20.0).lerp(Vec3::new(255.0, 215.0, 60.0), heat);
        ground.lerp(glow, (heat * 2.5).min(1.0))
    });
    for p in hot {
        let at = (*p + AROUND / 2) / texel;
        for (x, z) in (-2..=2).flat_map(|x: i32| (-2..=2).map(move |z: i32| (x, z))) {
            let (x, z) = ((at.x + x).rem_euclid(width as i32), (at.y + z).rem_euclid(width as i32));
            let is_edge = (x - at.x).abs().max((z - at.y).abs()) == 2;
            pixels[z as usize * width + x as usize] = if is_edge { [0, 0, 0, 255] } else { [255; 4] };
        }
    }
    pixels
}

/// How far apart the arrows on the map of the weather are, in pixels.
const ARROWS: usize = 25;

/// The weather of the whole world: clouds from thin to thick, with blue where it rains, white where it snows, and red where
/// it storms, darker the harder. Arrows go the way that the wind does, longer where it's stronger.
pub fn draw_weather(seed: u32, time: f64, width: usize) -> Vec<[u8; 4]> {
    let texel = AROUND as f32 / width as f32;
    let weather = taiga_sim::Weather::new(seed, time);
    let place = |x: usize, z: usize| (Vec2::new(x as f32, z as f32) + 0.5) * texel - AROUND as f32 / 2.0;
    let at = |p: Vec2| weather.at(Vec3::new(p.x, WATER_LEVEL as f32, p.y));
    let mut pixels = each_pixel(width, |x, z| {
        let p = place(x, z);
        let is_wet = generate::glimpse(seed, p.x as i32, p.y as i32).is_wet();
        let ground = if is_wet { Vec3::new(34.0, 52.0, 84.0) } else { Vec3::new(58.0, 70.0, 52.0) };
        let here = at(p);
        ground
            .lerp(Vec3::splat(150.0), here.clouds * 0.65)
            .lerp(Vec3::new(70.0, 125.0, 215.0), here.rain * 0.85)
            .lerp(Vec3::splat(240.0), here.snowfall * 0.85)
            .lerp(Vec3::new(225.0, 95.0, 85.0), here.storm * 0.75)
            .lerp(Vec3::new(110.0, 15.0, 50.0), here.severity * 0.8)
    });
    for (x, z) in
        (0..width * width).map(|i| (i % width, i / width)).filter(|(x, z)| x % ARROWS == 12 && z % ARROWS == 12)
    {
        let goes = at(place(x, z)).goes() * 14.0;
        let steps = goes.length().ceil() as usize * 2;
        for i in 0..=steps {
            let part = i as f32 / steps.max(1) as f32;
            let to = Vec2::new(x as f32, z as f32) + goes * (part - 0.5);
            // They get thinner toward where the wind goes.
            let wide = 1.8 * (1.0 - part) + 0.3;
            for (dx, dz) in (-2..=2).flat_map(|dx| (-2..=2).map(move |dz| (dx, dz))) {
                if Vec2::new(dx as f32, dz as f32).length() <= wide {
                    let around = |v: f32, by: i32| (v.round() as i32 + by).rem_euclid(width as i32) as usize;
                    pixels[around(to.y, dz) * width + around(to.x, dx)] = [20, 20, 25, 255];
                }
            }
        }
    }
    pixels
}

/// A square this many pixels wide, given the color of each.
fn each_pixel(width: usize, pixel: impl Fn(usize, usize) -> Vec3 + Sync) -> Vec<[u8; 4]> {
    let threads = std::thread::available_parallelism().map_or(THREADS, usize::from);
    let mut pixels = vec![[255; 4]; width * width];
    std::thread::scope(|scope| {
        let rows = width.div_ceil(threads);
        for (i, part) in pixels.chunks_mut(rows * width).enumerate() {
            let pixel = &pixel;
            scope.spawn(move || {
                for (j, out) in part.iter_mut().enumerate() {
                    *out = pixel(j % width, i * rows + j / width).extend(255.0).to_array().map(|c| c as u8);
                }
            });
        }
    });
    pixels
}

/// How many maps of snow the world takes, along x and z.
const SNOWS: i32 = 4;

/// The snow and ice of the whole world.
pub struct WorldSnow(Vec<cover::Map>);

impl WorldSnow {
    /// How wide the part is that each map is for, in blocks.
    const PART: i32 = AROUND / SNOWS;

    pub fn new(seed: u32, time: f64) -> Self {
        let corner = |i: i32| ((i * Self::PART - AROUND / 2) as f32 / cover::SPACING).floor() as i32;
        std::thread::scope(|scope| {
            let make = |i: i32| {
                let corner = IVec2::new(corner(i % SNOWS), corner(i / SNOWS));
                background::spawn_in(scope, move || cover::Map::new(seed, time, corner))
            };
            let parts: Vec<_> = (0..SNOWS * SNOWS).map(make).collect();
            Self(parts.into_iter().map(|part| part.join().expect("it can be drawn")).collect())
        })
    }

    /// The map for a block in the middle of the world.
    pub fn at(&self, p: IVec2) -> &cover::Map {
        let IVec2 { x, y } = ((p + AROUND / 2) / Self::PART).clamp(IVec2::ZERO, IVec2::splat(SNOWS - 1));
        &self.0[(y * SNOWS + x) as usize]
    }
}

/// The color of a block in the middle of the world, going by a glimpse of it.
pub fn glimpse_color(glimpse: &Glimpse, p: IVec2, snow: &cover::Map) -> Vec3 {
    if glimpse.is_wet() {
        let water = far::water((WATER_LEVEL as f32 - glimpse.height).ceil() as i32, glimpse.top);
        return water_color(water, Ice::usual(water, p, snow));
    }
    let layers = snow.snow(Vec3::new(p.x as f32, glimpse.height, p.y as f32));
    let ground = rgb(far::color(glimpse.top)).lerp(SNOW, layers.min(1.0));
    let leaves = far::leaves(generate::Species::Spruce).expect("spruces have leaves");
    ground.lerp(evergreen_color(leaves, layers), glimpse.wooded)
}

fn evergreen_color(leaves: [u8; 4], layers: f32) -> Vec3 {
    (rgb(leaves) * 0.9).lerp(SNOW, (layers * 0.35).min(1.0) * ON_TREES)
}

/// A tree, as seen from above.
fn stamp(pixels: &mut [[u8; 4]], width: usize, middle: Vec2, radius: f32, color: Vec3) {
    let rows = (pixels.len() / width) as i32;
    let put = |pixels: &mut [[u8; 4]], p: IVec2, light: f32| {
        if p.cmpge(IVec2::ZERO).all() && p.x < width as i32 && p.y < rows {
            let i = p.y as usize * width + p.x as usize;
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

fn tree_color(tree: &generate::Tree, leaves: [u8; 4], layers: f32, time: f64) -> Vec3 {
    let mut color = rgb(leaves) * 0.9;
    let mut snowy = (layers * 0.35).min(1.0) * ON_TREES;
    if tree.species.loses_leaves() {
        let (turn, bare) = (climate::leaf_turn(time, tree.z as f32), climate::bareness(time, tree.z as f32));
        let yellow = color.dot(Vec3::new(0.3, 0.6, 0.1)) * Vec3::new(1.5, 1.18, 0.53);
        color = color.lerp(yellow, turn).lerp(Vec3::new(90.0, 79.0, 68.0), bare);
        snowy *= 1.0 - 0.8 * bare;
    }
    color.lerp(SNOW, snowy)
}

/// The ice on water.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Ice {
    /// In blocks.
    thickness: f32,
    /// Layers of it.
    snow: f32,
}

impl Ice {
    /// What there is on water like this that has been there for long.
    fn usual(water: [u8; 4], p: IVec2, snow: &cover::Map) -> Self {
        let ice = snow.ice(p.as_vec2());
        Self { thickness: ice[usize::from(water[3])], snow: ice.w }
    }
}

/// It freezes over in stages, as in the far view.
fn water_color(water: [u8; 4], ice: Ice) -> Vec3 {
    let stage = |[from, to]: [f32; 2]| taiga_sim::noise::smoothstep(from, to, ice.thickness);
    let carries = stage(far::ICE_CARRIES);
    rgb(water)
        .lerp(Vec3::new(97.0, 125.0, 138.0), stage(far::ICE_THIN))
        .lerp(Vec3::new(111.0, 145.0, 164.0), carries)
        .lerp(Vec3::new(164.0, 190.0, 204.0), stage(far::ICE_THICK))
        .lerp(SNOW, carries * ice.snow.min(1.0) * ON_ICE)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: (u32, u32) = (1600, 900);

    /// Do what comes of it. Returns whether that's anything.
    fn act(sim: &mut Sim, what: impl FnOnce(&Sim) -> Option<Action>) -> bool {
        what(sim).inspect(|action| sim.act(action)).is_some()
    }

    #[test]
    fn clicking_places_a_waypoint_to_name_and_again_edits_it() {
        let mut sim = taiga_sim::made::sim(1, 1);
        let layout = Layout::new(WINDOW);
        let mut map = Map::new(Vec3::new(1000.5, 60.0, -200.5), Vec2::new(800.0, 450.0));
        map.press();
        assert!(map.release());
        act(&mut sim, |sim| map.mark(&layout, sim));
        assert_eq!(sim.waypoints, [Waypoint::new(IVec2::new(1000, -201))]);
        assert!(act(&mut sim, |sim| map.type_in(sim, "Campp")));
        act(&mut sim, |sim| map.erase(sim));
        assert!(map.type_in(&sim, "\u{1b}").is_none());
        assert_eq!(sim.waypoints[0].name, "Camp");
        act(&mut sim, |sim| map.type_in(sim, &"x".repeat(100)));
        assert_eq!(sim.waypoints[0].name.len(), MAX_NAME);

        // Elsewhere, it's done, and then it's another one.
        map.move_cursor(&layout, Vec2::new(900.0, 250.0));
        act(&mut sim, |sim| map.mark(&layout, sim));
        assert!(!map.is_editing() && sim.waypoints.len() == 1);
        act(&mut sim, |sim| map.mark(&layout, sim));
        assert_eq!(sim.waypoints[1], Waypoint::new(IVec2::new(1050, -301)));

        // From one to the other.
        map.move_cursor(&layout, Vec2::new(800.0, 450.0));
        act(&mut sim, |sim| map.mark(&layout, sim));
        assert_eq!((map.editing, sim.waypoints.len()), (Some(0), 2));
    }

    #[test]
    fn the_editor_chooses_signs_and_removes() {
        for window in [WINDOW, (560, 400), (420, 260), (3840, 2160)] {
            let mut sim = taiga_sim::made::sim(1, 1);
            let layout = Layout::new(window);
            for part in [Vec2::ZERO, Vec2::splat(0.5), Vec2::ONE] {
                let mut map = Map::new(Vec3::ZERO, layout.size * layout.scale * part);
                act(&mut sim, |sim| map.mark(&layout, sim));
                for sign in Sign::ALL {
                    let editor = map.editor(&layout, &sim).unwrap();
                    assert!(editor.corner.min_element() >= 0.0);
                    assert!((editor.corner + EDITOR).cmple(layout.size).all());
                    map.move_cursor(&layout, (editor.sign(sign) + 5.0) * layout.scale);
                    assert!(act(&mut sim, |sim| map.press_editor(&layout, sim).unwrap()));
                    assert_eq!(sim.waypoints[0].sign, sign);
                }
                let editor = map.editor(&layout, &sim).unwrap();
                map.move_cursor(&layout, (editor.remove() + 5.0) * layout.scale);
                assert!(act(&mut sim, |sim| map.press_editor(&layout, sim).unwrap()));
                assert!(sim.waypoints.is_empty() && !map.is_editing());
            }
        }
    }

    #[test]
    fn the_land_is_only_drawn_anew_when_it_has_to_be() {
        let seen = |x: f32, width: f32| (Vec2::new(x, 0.0), Vec2::new(x + width, width));
        let drawn = Drawn::around(seen(0.0, 400.0));
        assert!(drawn.does_for(seen(0.0, 400.0)) && drawn.does_for(seen(50.0, 400.0)));
        assert!(!drawn.does_for(seen(5000.0, 400.0)), "that's elsewhere");
        assert!(!drawn.does_for(seen(0.0, 4000.0)), "that's farther out");
        // There's never enough of this, but no more can be drawn.
        let all = seen(0.0, 1e6);
        assert!(!Drawn::around(all).shows(all) && Drawn::around(all).does_for(all));

        assert!(is_recent(100.0, 100.0 + INTERVAL * 0.9) && !is_recent(100.0, 100.0 + INTERVAL * 1.1));
    }

    /// A bit of the map around the middle of the world, as it's drawn for a client.
    struct Sheet {
        cartographer: Cartographer,
        area: Drawn,
        snow: cover::Map,
        pixels: Vec<[u8; 4]>,
    }

    impl Sheet {
        fn new(sim: &Sim) -> Self {
            let area = Drawn::around((Vec2::splat(-200.0), Vec2::splat(200.0)));
            let mut sheet = Self {
                cartographer: Cartographer::new(sim.world.land.clone()),
                area,
                snow: cover::Map::all_like(1, sim.time, Vec2::ZERO),
                pixels: vec![[0; 4]; WIDTH * HEIGHT],
            };
            sheet.cartographer.notice_changes(sim);
            sheet.draw(sim, ChunkPos::new(0, 0).within(2));
            sheet
        }

        fn draw(&mut self, sim: &Sim, chunks: impl IntoIterator<Item = ChunkPos>) {
            let parts = chunks.into_iter().filter_map(|pos| self.area.part(pos)).collect();
            let request = Request { area: self.area, time: sim.time, parts: Some(parts), loaded: Loaded::of(sim) };
            draw(&sim.world.land, &request, &self.snow, &mut self.pixels);
        }

        /// Draw whatever changed.
        fn catch_up(&mut self, sim: &Sim) {
            self.cartographer.changed.clear();
            self.cartographer.notice_changes(sim);
            let changed = std::mem::take(&mut self.cartographer.changed);
            self.draw(sim, changed);
        }

        fn at(&self, p: IVec3) -> Vec3 {
            let pixel = (IVec2::new(p.x, p.z) - self.area.corner) / self.area.texel;
            rgb(self.pixels[pixel.y as usize * WIDTH + pixel.x as usize])
        }

        fn is_wet(&self, p: IVec3) -> bool {
            self.at(p).distance(rgb(far::water(1, Block::Dirt))) < 3.0
        }
    }

    /// What a client of this world knows.
    fn tell(teller: &mut taiga_sim::news::Teller, client: &mut taiga_sim::client::Seen, sim: &Sim) {
        client.learn(teller.tell(sim, Vec::new(), usize::MAX));
    }

    #[test]
    fn the_map_shows_what_changes() {
        let mut sim = taiga_sim::made::sim(1, 4);
        sim.animals.spawning = false;
        let run = |sim: &mut Sim, seconds: u32| {
            for _ in 0..seconds * 60 {
                (sim.vitals.health, sim.vitals.warmth, sim.vitals.food) = (100.0, 100.0, 100.0);
                sim.tick(&Default::default());
            }
        };
        run(&mut sim, 2);
        let (mut teller, mut client) = (Default::default(), taiga_sim::client::Seen::new(1, 4));
        tell(&mut teller, &mut client, &sim);
        let mut sheet = Sheet::new(&client);

        // A basin, and a spot in it that water can only get to by flowing. It crosses chunks' edges.
        let ground = sim.world.land.ground(8, 8);
        let basin = |y: i32| (4..24).flat_map(move |x| (4..12).map(move |z| IVec3::new(x, y, z)));
        let far = IVec3::new(21, ground, 8);
        assert!(!sheet.is_wet(far));
        basin(ground).for_each(|p| sim.world.set(p, Block::Air));
        basin(ground - 1).for_each(|p| sim.world.set(p, Block::Planks));
        run(&mut sim, 1);
        tell(&mut teller, &mut client, &sim);
        sheet.catch_up(&client);
        let planks = rgb(far::color(Block::Planks));
        assert!(sheet.at(far).distance(planks) < 30.0, "{} isn't like {planks}", sheet.at(far));

        for p in basin(ground).filter(|p| p.x < 16) {
            sim.world.set(p, Block::Water);
        }
        run(&mut sim, 5);
        tell(&mut teller, &mut client, &sim);
        sheet.catch_up(&client);
        assert!(sheet.is_wet(far), "it's {}", sheet.at(far));

        // Ice comes and goes without any land changing.
        let edits = client.world.land.edits(0).len();
        for (block, is_frozen) in [(Block::ThickIce, true), (Block::Water, false)] {
            sim.world.set(far, block);
            assert_eq!(sim.world.at(far), Some(block));
            tell(&mut teller, &mut client, &sim);
            sheet.catch_up(&client);
            assert_eq!(sheet.is_wet(far), !is_frozen, "it's {}", sheet.at(far));
        }
        assert_eq!(client.world.land.edits(0).len(), edits);

        // Drained, its bottom is seen again.
        basin(ground).for_each(|p| sim.world.set(p, Block::Air));
        run(&mut sim, 5);
        tell(&mut teller, &mut client, &sim);
        sheet.catch_up(&client);
        assert!(sheet.at(far).distance(planks) < 30.0, "it's {}", sheet.at(far));

        // All of that was only drawn where it is, and it looks as if it was all drawn now.
        let pixels = sheet.pixels.clone();
        sheet.draw(&client, ChunkPos::new(0, 0).within(2));
        assert!(sheet.pixels == pixels);
    }

    #[test]
    fn chunks_are_found_on_the_map_wherever_around_the_world_they_are() {
        for texel in [1, 2, 4, 8] {
            let area = Drawn { corner: IVec2::new(-512, 320) * texel, texel };
            let laps = AROUND / chunk::SIZE;
            for (x, z) in [(0, 25 * texel), (laps, 25 * texel - laps)] {
                let part = area.part(ChunkPos::new(x, z)).unwrap();
                let inside = (IVec2::new(0, 400 * texel) - area.corner) / texel;
                assert!(part.from.cmple(inside).all() && part.to.cmpgt(inside).all());
                assert!(part.width() <= 22 && part.height() <= 22);
            }
            assert_eq!(area.part(ChunkPos::new(0, 25 * texel + 600)), None);
        }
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
    fn who_is_past_the_edge_is_shown_at_it_on_the_way_there() {
        let size = Vec2::new(1000.0, 600.0);
        for p in [size / 2.0, Vec2::new(20.0, 580.0), Vec2::new(980.0, 20.0)] {
            assert_eq!(at_edge(size, p), None);
        }
        assert_eq!(at_edge(size, Vec2::new(9000.0, 300.0)), Some(Vec2::new(1000.0 - MARGIN, 300.0)));
        assert_eq!(at_edge(size, Vec2::new(500.0, -900.0)), Some(Vec2::new(500.0, MARGIN)));
        let slanted = at_edge(size, Vec2::new(500.0 + 2000.0, 300.0 + 1000.0)).unwrap();
        assert!((slanted - Vec2::new(1000.0 - MARGIN, 300.0 + 243.0)).length() < 0.01, "it's {slanted}");

        // Not under the time or the vitals.
        assert!(at_edge(size, Vec2::new(9000.0, -4500.0)).unwrap().y > hud::TIME);
        assert!(at_edge(size, Vec2::new(-8000.0, 5100.0)).unwrap().y < 600.0 - hud::VITALS.y);
    }

    #[test]
    fn names_at_the_edge_are_on_the_screen_and_clear_of_the_vitals() {
        let size = Layout::new((560, 400)).size;
        let name = "W".repeat(taiga_sim::character::LONGEST_NAME);
        let half = name.len() as f32 * LETTER / 2.0;
        for i in 0..64 {
            let way = Vec2::from_angle(i as f32 / 64.0 * std::f32::consts::TAU);
            let edge = at_edge(size, size / 2.0 + way * 5000.0).unwrap();
            let top = name_at_edge(size, edge, &name);
            assert!(top.x - half >= 2.0 && top.x + half <= size.x - 2.0, "{edge} {top}");
            assert!(top.y >= 2.0 && top.y + LETTER <= size.y - 2.0, "{edge} {top}");
            let is_over_vitals = edge.x < hud::VITALS.x && top.y + LETTER > size.y - hud::VITALS.y;
            assert!(!is_over_vitals, "{edge} {top}");
        }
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
