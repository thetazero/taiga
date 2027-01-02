//! The map: all land that anyone ever explored, as the server told of it, with the season's snow and ice, the player's marks on
//! it, and where everyone is. North is up.

use crate::far;
use crate::friends;
use crate::globe::{Orbit, Picture};
use crate::hud::{self, Color, GRAY, LETTER, Layout, ORANGE, Painter, RED, SHADE, SLOT, WHITE, YELLOW};
use crate::settings::{Setting, Settings};
use crate::workers::Workers;
use glam::{IVec2, IVec3, Vec2, Vec3};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};
use taiga_sim::atlas::{CELL, Cell, LEVELS, MOST_SHEETS, SHEET, Sheet, SheetNews, SheetPlace};
use taiga_sim::background;
use taiga_sim::changes::LogReader;
use taiga_sim::cover::Cover;
use taiga_sim::generate::{self, Glimpse, Species, TREE_CELL, WATER_LEVEL};
use taiga_sim::geothermal;
use taiga_sim::latitude::{NORTH_RING, SOUTH_RING};
use taiga_sim::news::{Answer, Question};
use taiga_sim::overview::Progress;
use taiga_sim::torus::{AROUND, closest, wrap, wrap_cell};
use taiga_sim::ways::{CHUNKS, Ways};
use taiga_sim::{
    Action, Block, Chunk, ChunkPos, Item, Land, MAX_NAME, Player, Sign, Sim, Someone, Theirs, Waypoint, chunk, climate,
};

mod on_torus;

/// Of the picture of the land, in pixels.
pub const WIDTH: usize = 1024;
pub const HEIGHT: usize = 640;
const SIZE: IVec2 = IVec2::new(WIDTH as i32, HEIGHT as i32);
/// Blocks to a pixel of the picture of the whole world, which is for the torus, and how wide that makes it. It's always the
/// same one, so that nothing has to be drawn anew for zooming: see `globe_land` in the shader for what's too small to see.
const TEXEL_OF_ALL: i32 = CELL << 2;
pub const WIDEST: usize = (AROUND / TEXEL_OF_ALL) as usize;
/// The most blocks to a pixel of it.
const COARSEST: i32 = CELL << (LEVELS - 1);
/// Blocks to a unit of the screen. There's one more: as many as it takes to see the whole world.
const ZOOMS: [f32; 6] = [1.0, 2.0, 4.0, 8.0, 16.0, 32.0];
/// How much more than what's seen is drawn, so that there's some left to move into.
const SPARE: f32 = 1.15;
/// After how many seconds it's drawn anew, for the snow.
const INTERVAL: f64 = 20.0;
/// How long to wait at least between drawing the ice that changed, and between asking whether land has changed, while it's
/// open, and while it isn't.
const SOON: Duration = Duration::from_secs(1);
const LATER: Duration = Duration::from_secs(10);
/// How long land takes to appear once it's known, in seconds.
const FADES: f32 = 0.4;
/// How many sheets are kept, at least. Those that weren't seen for the longest go first.
const KEPT: usize = 1024;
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
    /// In pixels.
    size: IVec2,
}

/// What's seen: from where to where, in blocks.
pub type Seen = (Vec2, Vec2);

impl Drawn {
    fn around((min, max): Seen) -> Self {
        // There's no more than the whole world.
        let wanted = ((max - min) * SPARE).min(Vec2::splat(AROUND as f32)) / SIZE.as_vec2();
        let mut texel = CELL;
        while texel < COARSEST && (texel as f32) < wanted.max_element() {
            texel *= 2;
        }
        // Always on the same blocks, so that it doesn't flicker when it's drawn anew.
        let corner = ((min + max) / 2.0 / texel as f32).floor().as_ivec2() - SIZE / 2;
        Self { corner: corner * texel, texel, size: SIZE }
    }

    /// The whole world, once, from its north west.
    fn whole() -> Self {
        Self { corner: IVec2::splat(-AROUND / 2), texel: TEXEL_OF_ALL, size: IVec2::splat(WIDEST as i32) }
    }

    fn end(self) -> IVec2 {
        self.corner + self.size * self.texel
    }

    /// Nothing is shown that's farther from the middle than halfway around the world.
    fn shows(self, (min, max): Seen) -> bool {
        let (middle, half) = ((min + max) / 2.0, ((max - min) / 2.0).min(Vec2::splat(AROUND as f32 / 2.0)));
        let (min, max) = (middle - half, middle + half);
        min.cmpge(self.corner.as_vec2()).all() && max.cmple(self.end().as_vec2()).all()
    }

    /// Whether nothing else has to be drawn to see this.
    fn does_for(self, seen: Seen) -> bool {
        self.texel == Self::around(seen).texel && self.shows(seen)
    }

    /// Which cells it shows: as in `SheetPlace`.
    fn level(self) -> u8 {
        (self.texel / CELL).ilog2() as u8
    }

    /// The pixels that a square of land this wide can have something to do with, which starts here. It can be there more than
    /// once, as the picture can be wider than the world.
    fn parts(self, start: IVec2, width: i32) -> impl Iterator<Item = Part> {
        let first = start - self.corner;
        // By how far that is around the world from the first time it can be in it.
        let first = first.map(|v| (v + width).rem_euclid(AROUND) - width);
        let laps = move |first: i32, size: i32| (first..size * self.texel).step_by(AROUND as usize);
        let starts =
            laps(first.y, self.size.y).flat_map(move |z| laps(first.x, self.size.x).map(move |x| IVec2::new(x, z)));
        starts.filter_map(move |start| {
            let pixel = |p: IVec2| p.div_euclid(IVec2::splat(self.texel));
            let from = pixel(start).max(IVec2::ZERO);
            // It shades what's south of it.
            let to = (pixel(start + width - 1) + IVec2::new(1, 2)).min(self.size);
            from.cmplt(to).all().then_some(Part { from, to })
        })
    }

    fn parts_of_chunk(self, pos: ChunkPos) -> impl Iterator<Item = Part> {
        self.parts(IVec2::new(pos.x, pos.z) * chunk::SIZE, chunk::SIZE)
    }

    fn parts_of_sheet(self, place: SheetPlace) -> impl Iterator<Item = Part> {
        let width = SHEET * (CELL << place.level);
        self.parts(IVec2::new(place.x, place.z) * width, width)
    }
}

/// What there's to be a picture of.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Scope {
    /// At least what's seen, for the flat map.
    Part(Seen),
    /// The whole world, for the torus.
    Whole,
}

impl Scope {
    fn drawn(self) -> Drawn {
        match self {
            Self::Part(seen) => Drawn::around(seen),
            Self::Whole => Drawn::whole(),
        }
    }

    /// Whether this picture does for it.
    fn is_in(self, drawn: Drawn) -> bool {
        match self {
            Self::Part(seen) => drawn.size == SIZE && drawn.does_for(seen),
            Self::Whole => drawn == self.drawn(),
        }
    }

    /// The sheets that it takes. Of the whole world, there are many fine ones, so those are only for where the coarsest ones,
    /// which come first, have something.
    fn sheets(self, shown: &HashMap<SheetPlace, Shown>) -> Vec<SheetPlace> {
        let level = self.drawn().level();
        let Self::Part(seen) = self else {
            let coarsest = LEVELS - 1;
            let finer = coarsest - level;
            let is_there = |place: &SheetPlace| {
                shown.contains_key(&SheetPlace { level: coarsest, x: place.x >> finer, z: place.z >> finer })
            };
            let fine = sheets_of_all(level).filter(is_there).collect::<Vec<_>>();
            return sheets_of_all(coarsest).chain(fine).collect();
        };
        sheets_of(seen, level)
    }
}

/// All sheets that there are in the world, in cells of this level.
fn sheets_of_all(level: u8) -> impl Iterator<Item = SheetPlace> {
    let width = SHEET * (CELL << level);
    let half = (AROUND / 2 + width - 1) / width;
    (-half..half).flat_map(move |z| (-half..half).map(move |x| SheetPlace { level, x, z }))
}

/// The sheets that have what's seen, in cells of this level, the nearest to the middle first.
fn sheets_of((min, max): Seen, level: u8) -> Vec<SheetPlace> {
    let width = CELL << level;
    let middle = (min + max) / 2.0;
    let half = ((max - min) / 2.0 * SPARE).min(Vec2::splat(AROUND as f32 / 2.0));
    let sheet = |v: f32| (v / (SHEET * width) as f32).floor() as i32;
    let along = |axis: usize| sheet((middle - half)[axis])..=sheet((middle + half)[axis]);
    let mut all: Vec<_> = along(1).flat_map(|z| along(0).map(move |x| IVec2::new(x, z))).collect();
    let far = |p: &IVec2| ((p.as_vec2() + 0.5) * (SHEET * width) as f32).distance_squared(middle);
    all.sort_by(|a, b| far(a).total_cmp(&far(b)));
    // Those at the seam have cells from both sides of it, which are in two different ones.
    let mut places = Vec::new();
    for corner in all.iter().map(|p| *p * SHEET) {
        // At the seam, one can be as narrow as 16 cells, and be between two others.
        let along = [0, 16, 32, 48, SHEET - 1];
        for (x, z) in along.into_iter().flat_map(|z| along.map(|x| (x, z))) {
            let place = SheetPlace::of(level, wrap_cell(corner.x + x, width), wrap_cell(corner.y + z, width));
            if !places.contains(&place) {
                places.push(place);
            }
        }
    }
    places
}

/// Whether the snow is still about as it was drawn.
fn is_recent(drawn: f64, now: f64) -> bool {
    (drawn - now).abs() < INTERVAL
}

/// A part of the picture, in pixels.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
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
    /// From where it's looked at while it's a torus.
    pub orbit: Orbit,
    /// In pixels.
    cursor: Vec2,
    /// Where the mouse was pressed, if it's down, and whether it has been dragged from there.
    pressed: Option<(Vec2, bool)>,
    /// Which waypoint is being named.
    editing: Option<usize>,
    /// The block next to which that is, of all the times that it's on the map.
    beside: Vec2,
    /// The land that the renderer has.
    pub drawn: Option<Drawn>,
    /// Where the player's bed is.
    bed: Option<IVec3>,
    /// Where dragons live, of the land that's on it.
    dragon_nests: Vec<IVec2>,
    /// Which waypoints are shown.
    pub settings: Settings,
}

impl Map {
    pub fn new(player: Vec3, cursor: Vec2, settings: Settings) -> Self {
        Self {
            center: Vec2::new(player.x, player.z),
            zoom: 1,
            orbit: on_torus::over(Vec2::new(player.x, player.z)),
            cursor,
            pressed: None,
            editing: None,
            beside: Vec2::new(player.x, player.z),
            drawn: None,
            bed: None,
            dragon_nests: Vec::new(),
            settings,
        }
    }

    /// What to ask the server again and again while it's open.
    pub const ASKS: [Question; 2] = [Question::Bed, Question::DragonNests];

    pub fn learn(&mut self, answer: &Answer) {
        match answer {
            Answer::Bed(bed) => self.bed = *bed,
            Answer::DragonNests(nests) => self.dragon_nests.clone_from(nests),
            _ => {}
        }
    }

    /// Where the world is in the picture of the land, for the torus.
    pub fn picture(&self) -> Picture {
        on_torus::picture(self.drawn)
    }

    /// Whether it's a torus now, only to look at, rather than flat.
    pub fn is_torus(&self) -> bool {
        self.settings.is_on(Setting::Torus)
    }

    /// Blocks to a unit of the screen.
    fn scale(&self, layout: &Layout) -> f32 {
        let whole = AROUND as f32 / layout.size.min_element();
        ZOOMS.get(self.zoom).map_or(whole, |zoom| zoom.min(whole))
    }

    /// Where something is on the screen, in units, wherever around the world that's the closest to the middle.
    fn mark_on_screen(&self, layout: &Layout, p: Vec2) -> Vec2 {
        self.on_screen(layout, Vec2::new(closest(p.x, self.center.x), closest(p.y, self.center.y)))
    }

    /// How far it is once around the world, in units.
    fn lap(&self, layout: &Layout) -> f32 {
        AROUND as f32 / self.scale(layout)
    }

    /// Everywhere on the screen that something is, or just past its edge, in units: the world repeats, as it goes around. On
    /// the torus, that's once at most.
    fn copies(&self, layout: &Layout, p: Vec2) -> std::vec::IntoIter<Vec2> {
        if self.is_torus() {
            return on_torus::View::of(self, layout).find(p).into_iter().collect::<Vec<_>>().into_iter();
        }
        let (first, lap, end) = (self.mark_on_screen(layout, p), self.lap(layout), layout.size + SPREAD);
        let across = |y| repeats(first.x, lap, -SPREAD, end.x).map(move |x| Vec2::new(x, y));
        repeats(first.y, lap, -SPREAD, end.y).flat_map(across).collect::<Vec<_>>().into_iter()
    }

    /// Which way someone looks, on the screen.
    fn ahead(&self, layout: &Layout, player: &Player) -> Vec2 {
        let ahead = Vec2::new(player.yaw.sin(), -player.yaw.cos());
        if !self.is_torus() {
            return ahead;
        }
        on_torus::View::of(self, layout).way(player.pos.xz().raw(), ahead)
    }

    /// Where a block is on the screen, in units.
    fn on_screen(&self, layout: &Layout, p: Vec2) -> Vec2 {
        (p - self.center) / self.scale(layout) + layout.size / 2.0
    }

    /// The block at a pixel.
    fn at(&self, layout: &Layout, pixel: Vec2) -> Vec2 {
        (pixel / layout.scale - layout.size / 2.0) * self.scale(layout) + self.center
    }

    /// What there has to be a picture of.
    pub fn scope(&self, layout: &Layout) -> Scope {
        if self.is_torus() {
            return Scope::Whole;
        }
        Scope::Part(self.seen(layout))
    }

    /// Let seconds pass.
    pub fn pass(&mut self, seconds: f32) {
        self.orbit.pass(seconds);
    }

    fn seen(&self, layout: &Layout) -> Seen {
        (self.at(layout, Vec2::ZERO), self.at(layout, layout.size * layout.scale))
    }

    /// In or out, by what's under the cursor.
    pub fn zoom(&mut self, layout: &Layout, out: i32) {
        if self.is_torus() {
            return self.orbit.zoom(out);
        }
        let before = self.at(layout, self.cursor);
        self.zoom = self.zoom.saturating_add_signed(out as isize).min(ZOOMS.len());
        self.center += before - self.at(layout, self.cursor);
    }

    /// Have this block in the middle.
    pub fn look_at(&mut self, center: Vec2) {
        self.center = center;
    }

    pub fn zoom_out(&mut self) {
        self.zoom = (self.zoom + 1).min(ZOOMS.len());
    }

    pub fn move_cursor(&mut self, layout: &Layout, to: Vec2) {
        let (scale, is_torus) = (self.scale(layout), self.is_torus());
        if let Some((start, dragged)) = &mut self.pressed {
            if !*dragged && start.distance(to) > CLICK {
                *dragged = true;
                // All of it counts.
                self.cursor = *start;
            }
            if *dragged && is_torus {
                self.orbit.drag(to - self.cursor, layout.size.y * layout.scale);
            } else if *dragged {
                self.center -= (to - self.cursor) / layout.scale * scale;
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

    /// Everywhere that the middle of a mark with this icon is on the screen, in units.
    fn middles(&self, layout: &Layout, icon: &Icon, mark: IVec2) -> impl Iterator<Item = Vec2> + use<> {
        let up = Vec2::Y * icon.up * PIXEL;
        self.copies(layout, mark.as_vec2() + 0.5).map(move |at| at - up)
    }

    /// Where the middle of the mark that's pointed at is, if it's this one.
    fn pointed_at(&self, layout: &Layout, icon: &Icon, mark: IVec2) -> Option<Vec2> {
        let cursor = self.cursor / layout.scale;
        self.middles(layout, icon, mark).find(|middle| (middle - cursor).abs().max_element() <= MARK)
    }

    fn is_pointed_at(&self, layout: &Layout, icon: &Icon, mark: IVec2) -> bool {
        self.pointed_at(layout, icon, mark).is_some()
    }

    /// The lines that say what the mark that's pointed at is, and where its middle is. Only the one on top says it, for names
    /// to never cover each other.
    fn told<'a>(&self, layout: &Layout, sim: &'a Sim) -> Option<(Vec2, Vec<(&'a str, Color)>)> {
        let at = |waypoint: &Waypoint| self.pointed_at(layout, icon(waypoint.sign), waypoint.at);
        let yours = || self.yours(sim).iter().rev().find_map(|w| Some((at(w)?, vec![(&w.name[..], WHITE)])));
        let theirs = || {
            let shown = if self.settings.is_on(Setting::OthersWaypoints) { &sim.theirs[..] } else { &[] };
            let lines = |t: &'a Theirs| vec![(&t.waypoint.name[..], WHITE), (&t.by[..], OTHERS)];
            shown.iter().rev().find_map(|t| Some((at(&t.waypoint)?, lines(t))))
        };
        let nest = || {
            let middle = self.dragon_nests.iter().rev().find_map(|&p| self.pointed_at(layout, &DRAGON, p))?;
            Some((middle, vec![("Dragon nest", WHITE)]))
        };
        yours().or_else(theirs).or_else(nest)
    }

    /// The switch at the cursor, if there is one.
    pub fn press_switch(&mut self, layout: &Layout) -> Option<Setting> {
        let p = self.cursor / layout.scale;
        let pressed = (0..).zip(Setting::ON_MAP).find(|(i, _)| hud::is_in(p, switch_at(*i), SWITCH))?.1;
        if matches!(pressed, Setting::YourWaypoints | Setting::Torus) {
            self.editing = None;
        }
        Some(pressed)
    }

    /// The player's waypoints that are shown.
    fn yours<'a>(&self, sim: &'a Sim) -> &'a [Waypoint] {
        if self.settings.is_on(Setting::YourWaypoints) { &sim.entities.me.waypoints } else { &[] }
    }

    /// Edit the waypoint that's pointed at, or remove such a death, or stop editing, or else place a waypoint there.
    /// None is placed while they aren't shown. Those of others can't be changed. On the torus, nothing can.
    pub fn mark(&mut self, layout: &Layout, sim: &Sim) -> Option<Action> {
        if self.is_torus() {
            return None;
        }
        let at = self.at(layout, self.cursor);
        self.beside = at;
        // The one on top first.
        let pointed_at = self.yours(sim).iter().rposition(|w| self.is_pointed_at(layout, icon(w.sign), w.at));
        if pointed_at.is_some() || self.editing.is_some() {
            self.editing = pointed_at;
            return None;
        }
        if let Some(&death) = sim.entities.me.deaths.iter().rfind(|&&p| self.is_pointed_at(layout, &SKULL, p)) {
            return Some(Action::RemoveDeath(death));
        }
        if !self.settings.is_on(Setting::YourWaypoints) {
            return None;
        }
        self.editing = Some(sim.entities.me.waypoints.len());
        Some(Action::AddWaypoint(Waypoint::new(at.floor().as_ivec2().map(wrap))))
    }

    pub fn edit(&mut self, waypoint: usize) {
        (self.editing, self.beside) = (Some(waypoint), self.center);
    }

    pub fn is_editing(&self) -> bool {
        self.editing.is_some()
    }

    pub fn stop_editing(&mut self) {
        self.editing = None;
    }

    fn editor(&self, layout: &Layout, sim: &Sim) -> Option<Editor> {
        let waypoint = sim.entities.me.waypoints.get(self.editing?)?;
        let at = waypoint.at.as_vec2() + 0.5;
        let at = Vec2::new(closest(at.x, self.beside.x), closest(at.y, self.beside.y));
        Some(Editor::new(layout, self.on_screen(layout, at) - Vec2::Y * icon(waypoint.sign).up * PIXEL))
    }

    /// Press what's at the cursor in the editor, if that's where it is. Returns what that does, if anything.
    pub fn press_editor(&mut self, layout: &Layout, sim: &Sim) -> Option<Option<Action>> {
        let (editor, i) = (self.editor(layout, sim)?, self.editing?);
        let p = self.cursor / layout.scale;
        let action = editor.at(p).map(|spot| match spot {
            Spot::Sign(sign) => Action::SetSign(i, sign),
            Spot::Public => Action::SetPublic(i, !sim.entities.me.waypoints[i].public),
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
        let mut name = sim.entities.me.waypoints.get(i)?.name.clone();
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
        let mut name = sim.entities.me.waypoints.get(i)?.name.clone();
        name.pop();
        Some(Action::Rename(i, name))
    }
}

/// How far past the edge of the screen a mark can be, and still have some of its name on it, in units.
const SPREAD: f32 = 100.0;

/// Everywhere between these that something is which is here, and again every lap.
fn repeats(here: f32, lap: f32, from: f32, to: f32) -> impl Iterator<Item = f32> {
    let (first, last) = (((from - here) / lap).ceil() as i32, ((to - here) / lap).floor() as i32);
    (first..=last).map(move |i| here + i as f32 * lap)
}

/// What's drawn of a sign to choose, without the gap.
const BOX: f32 = SLOT - 2.0;
const EDGE: f32 = 6.0;
const INSIDE: f32 = Sign::ALL.len() as f32 * SLOT - 2.0;
const ROW: f32 = 18.0;
const EDITOR: Vec2 = Vec2::new(INSIDE + 2.0 * EDGE, 2.0 * EDGE + 3.0 * (ROW + 4.0) + BOX);

/// Where the name and the sign of a waypoint are edited.
struct Editor {
    corner: Vec2,
}

/// Something to press in it.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Spot {
    Sign(Sign),
    Public,
    Remove,
}

/// What it says about whether everyone sees a waypoint, and whether that can be changed.
fn publicity(is_public: bool, count: usize, most: u32) -> (String, bool) {
    match (is_public, count < most as usize) {
        (true, _) => (format!("Public ({count} of {most})"), true),
        (false, true) => ("Private".into(), true),
        (false, false) => (format!("Private ({count} of {most} public)"), false),
    }
}

impl Editor {
    /// Beside a mark, but clear of the time, the vitals and who's in bed.
    fn new(layout: &Layout, mark: Vec2) -> Self {
        let most = layout.size - EDITOR - Vec2::new(4.0, hud::VITALS_AND_BEDS.y);
        let right = mark.x + 14.0;
        // On the other side, if there's no room.
        let x = if right > most.x { mark.x - 14.0 - EDITOR.x } else { right };
        Self { corner: Vec2::new(x, mark.y - EDITOR.y / 2.0).min(most).max(Vec2::new(4.0, UNDER_SWITCHES)).round() }
    }

    fn name(&self) -> Vec2 {
        self.corner + EDGE
    }

    fn sign(&self, sign: Sign) -> Vec2 {
        self.name() + Vec2::new(sign as usize as f32 * SLOT, ROW + 4.0)
    }

    fn public(&self) -> Vec2 {
        self.name() + Vec2::new(0.0, ROW + BOX + 8.0)
    }

    fn remove(&self) -> Vec2 {
        self.public() + Vec2::new(0.0, ROW + 4.0)
    }

    fn at(&self, p: Vec2) -> Option<Spot> {
        if hud::is_in(p, self.remove(), Vec2::new(INSIDE, ROW)) {
            return Some(Spot::Remove);
        }
        if hud::is_in(p, self.public(), Vec2::new(INSIDE, ROW)) {
            return Some(Spot::Public);
        }
        Sign::ALL.into_iter().find(|&s| hud::is_in(p, self.sign(s), Vec2::splat(BOX))).map(Spot::Sign)
    }

    fn paint(&self, ui: &mut Painter, sim: &Sim, waypoint: &Waypoint, cursor: Vec2) {
        let [r, g, b, _] = hud::PANEL;
        ui.boxed(self.corner - 1.0, EDITOR + 2.0, None, GRAY);
        ui.boxed(self.corner, EDITOR, None, [r, g, b, 255]);
        let color = |spot| if self.at(cursor) == Some(spot) { hud::POINTED_AT } else { hud::CELL };

        let at = self.name();
        ui.boxed(at, Vec2::new(INSIDE, ROW), None, hud::CELL);
        hud::text_field(ui, at + Vec2::new(4.0, 5.0), "Name", &waypoint.name);

        for sign in Sign::ALL {
            let at = self.sign(sign);
            if sign == waypoint.sign {
                ui.boxed(at - 1.0, Vec2::splat(SLOT), None, YELLOW);
            }
            ui.boxed(at, Vec2::splat(BOX), None, color(Spot::Sign(sign)));
            paint_icon(ui, at + BOX / 2.0, icon(sign), icon(sign).color);
        }

        let (label, can_change) = publicity(waypoint.public, sim.public_waypoints(), sim.most_public);
        let public = if can_change { (color(Spot::Public), WHITE) } else { (hud::CELL, GRAY) };
        let remove = (color(Spot::Remove), WHITE);
        for (at, label, (back, front)) in [(self.public(), &label[..], public), (self.remove(), "Remove", remove)] {
            ui.boxed(at, Vec2::new(INSIDE, ROW), None, back);
            ui.text(at.x + ((INSIDE - label.len() as f32 * LETTER) / 2.0).round(), at.y + 5.0, label, front);
        }
    }
}

/// How big the switches for what's on the map are, below each other in the corner.
const SWITCH: Vec2 = Vec2::new(162.0, 16.0);

/// How far down the switches reach, with some room below. They reach farther than the time does.
const UNDER_SWITCHES: f32 = 4.0 + Setting::ON_MAP.len() as f32 * (SWITCH.y + 2.0);

fn switch_at(i: u8) -> Vec2 {
    Vec2::new(4.0, 4.0 + f32::from(i) * (SWITCH.y + 2.0))
}

fn paint_switches(ui: &mut Painter, layout: &Layout, map: &Map) {
    for (i, switch) in (0..).zip(Setting::ON_MAP) {
        let at = switch_at(i);
        let pointed_at = hud::is_in(map.cursor / layout.scale, at, SWITCH);
        ui.boxed(at, SWITCH, None, if pointed_at { hud::POINTED_AT } else { hud::PANEL });
        ui.boxed(at + 4.0, Vec2::splat(8.0), None, GRAY);
        let is_on = map.settings.is_on(switch);
        ui.boxed(at + 5.0, Vec2::splat(6.0), None, if is_on { YELLOW } else { DARK });
        ui.text(at.x + 18.0, at.y + 4.0, switch.name(), if is_on { WHITE } else { GRAY });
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

/// Where a dragon lives.
const DRAGON: Icon = over(
    [
        "oo     oo",
        "o#o   o#o",
        "o##ooo##o",
        " o#####o ",
        " o#o#o#o ",
        " o#####o ",
        "  o###o  ",
        "  o#o#o  ",
        "   ooo   ",
    ],
    [110, 235, 215, 255],
);

/// How wide and high a small skull is.
pub const SMALL: f32 = 9.0;

/// A skull that's as big as a letter, for how often someone died.
pub fn small_skull(ui: &mut Painter, corner: Vec2) {
    paint_pixels(ui, corner, 1.0, &SKULL, SKULL.color);
}

fn paint_icon(ui: &mut Painter, middle: Vec2, icon: &Icon, color: Color) {
    paint_pixels(ui, (middle - 4.5 * PIXEL).round(), PIXEL, icon, color);
}

fn paint_pixels(ui: &mut Painter, corner: Vec2, pixel: f32, icon: &Icon, color: Color) {
    for (y, row) in icon.rows.iter().enumerate() {
        for (x, c) in row.chars().enumerate().filter(|&(_, c)| c != ' ') {
            let color = if c == '#' { color } else { DARK };
            let at = corner + Vec2::new(x as f32, y as f32) * pixel;
            ui.boxed(at, Vec2::splat(pixel), None, color);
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

/// Where on a screen of this size to show what's past its edge: on the way there from the middle, but clear of the time,
/// the vitals and who's in bed. None if it isn't past it.
fn at_edge(size: Vec2, p: Vec2) -> Option<Vec2> {
    let (middle, away) = (size / 2.0, p - size / 2.0);
    let past = (away.abs() / (middle - MARGIN)).max_element();
    (past > 1.0).then(|| {
        let at = middle + away / past;
        let (top, bottom) = (hud::TIME + MARGIN, size.y - hud::VITALS_AND_BEDS.y - MARGIN);
        let y = if at.x > size.x - CLOCK {
            at.y.max(top)
        } else if at.x < hud::VITALS_AND_BEDS.x + MARGIN {
            // And of the switches.
            at.y.min(bottom).max(UNDER_SWITCHES + MARGIN)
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

/// The rings: what they're called, and their z and color.
const RINGS: [(&str, i32, Color); 2] =
    [("North ring", NORTH_RING, [150, 205, 255, 255]), ("South ring", SOUTH_RING, [255, 176, 96, 255])];
/// How long the dashes of their lines are, and how far it is from one to the next, in units.
const DASH: f32 = 6.0;
const DASHES: f32 = 10.0;

/// A line around the world, where going on north or south is going back. It has no ends, so it goes all the way across.
fn paint_ring(ui: &mut Painter, layout: &Layout, map: &Map, ring: (&str, i32, Color)) {
    let first = map.mark_on_screen(layout, Vec2::new(map.center.x, ring.1 as f32)).y;
    for y in repeats(first, map.lap(layout), -LETTER, layout.size.y + LETTER) {
        paint_ring_at(ui, layout, map, y.round(), ring);
    }
}

fn paint_ring_at(ui: &mut Painter, layout: &Layout, map: &Map, y: f32, (name, _, color): (&str, i32, Color)) {
    let right = layout.size.x;
    // Not in the middle, where the player mostly is.
    let width = name.len() as f32 * LETTER;
    let start = (right * 0.75 - width / 2.0).round();
    let is_clear = |from: f32, to: f32| to < start - 4.0 || from > start + width + 4.0;
    // They stay where they are on the land when the map is moved.
    let mut x = -(map.center.x / map.scale(layout)).rem_euclid(DASHES);
    while x < right {
        let (from, to) = (x.max(0.0), (x + DASH).min(right));
        if from < to && is_clear(from, to) {
            ui.rect(from, y - 2.0, to - from, 4.0, DARK);
            ui.rect(from, y - 1.0, to - from, 2.0, color);
        }
        x += DASHES;
    }
    let top = y - LETTER / 2.0;
    ui.rect(start - 2.0, top - 2.0, width + 4.0, LETTER + 4.0, DARK);
    ui.text(start, top, name, color);
}

/// The flat map, without what's on it.
fn paint_flat(ui: &mut Painter, layout: &Layout, map: &Map) {
    ui.rect(0.0, 0.0, ui.size.x, ui.size.y, PAPER);
    if let Some(drawn) = map.drawn {
        let from = map.on_screen(layout, drawn.corner.as_vec2());
        let size = map.on_screen(layout, drawn.end().as_vec2()) - from;
        // The world goes around, so past it is the same again. The picture can also have some land more than once.
        for y in repeats(from.y, map.lap(layout), -size.y, ui.size.y) {
            for x in repeats(from.x, map.lap(layout), -size.x, ui.size.x) {
                ui.land(Vec2::new(x, y), size);
            }
        }
    }
    RINGS.into_iter().for_each(|ring| paint_ring(ui, layout, map, ring));
}

pub fn paint(ui: &mut Painter, sim: &Sim, layout: &Layout, map: &Map) {
    if map.is_torus() {
        on_torus::paint(ui, map, &on_torus::View::of(map, layout));
    } else {
        paint_flat(ui, layout, map);
    }
    for &p in &map.dragon_nests {
        // It doesn't light up, as it can't be changed.
        map.middles(layout, &DRAGON, p).for_each(|middle| paint_icon(ui, middle, &DRAGON, DRAGON.color));
    }
    let bed = map.bed.map(|p| Vec2::new(p.x as f32, p.z as f32) + 0.5);
    for at in bed.into_iter().flat_map(|p| map.copies(layout, p)).map(Vec2::round) {
        ui.boxed(at - 11.0, Vec2::splat(22.0), None, DARK);
        ui.boxed(at - 10.0, Vec2::splat(20.0), None, [196, 178, 140, 255]);
        ui.item(at - 9.0, 18.0, Item::Block(Block::Bed), [255; 3]);
    }
    // On the torus, nothing can be changed.
    let lights_up = |icon: &Icon, p: IVec2| !map.is_torus() && map.is_pointed_at(layout, icon, p);
    let color = |icon: &Icon, p: IVec2| if lights_up(icon, p) { WHITE } else { icon.color };
    if map.settings.is_on(Setting::OthersWaypoints) {
        for Theirs { waypoint, .. } in &sim.theirs {
            // Unlike the player's own, they don't light up, as they can't be changed.
            let icon = icon(waypoint.sign);
            map.middles(layout, icon, waypoint.at).for_each(|middle| paint_icon(ui, middle, icon, icon.color));
        }
    }
    for &p in &sim.entities.me.deaths {
        let color = color(&SKULL, p);
        map.middles(layout, &SKULL, p).for_each(|middle| paint_icon(ui, middle, &SKULL, color));
    }
    for waypoint in map.yours(sim) {
        let icon = icon(waypoint.sign);
        let color = color(icon, waypoint.at);
        map.middles(layout, icon, waypoint.at).for_each(|middle| paint_icon(ui, middle, icon, color));
    }
    for other in friends::seen(sim) {
        paint_other(ui, layout, map, &other);
    }
    for at in map.copies(layout, sim.entities.me.player.pos.xz().raw()) {
        arrow(ui, at, map.ahead(layout, &sim.entities.me.player), ME);
    }
    if let Some((middle, lines)) = map.told(layout, sim) {
        let mut top = middle + Vec2::Y * UNDER;
        for (line, color) in lines.into_iter().filter(|(line, _)| !line.trim().is_empty()) {
            paint_name(ui, top, line, color);
            top.y += LETTER + 4.0;
        }
    }
    paint_switches(ui, layout, map);
    if let (Some(editor), Some(i)) = (map.editor(layout, sim), map.editing) {
        editor.paint(ui, sim, &sim.entities.me.waypoints[i], map.cursor / layout.scale);
    }
}

/// How far below the middle of a mark the top of its name is.
const UNDER: f32 = 11.0;

/// A name, with the middle of its top here, if there is one.
fn paint_name(ui: &mut Painter, top: Vec2, name: &str, color: Color) {
    let name = name.trim();
    if !name.is_empty() {
        let width = name.chars().count() as f32 * LETTER;
        let at = (top - Vec2::X * width / 2.0).round();
        ui.boxed(at - 2.0, Vec2::new(width + 4.0, LETTER + 4.0), None, SHADE);
        ui.text(at.x, at.y, name, color);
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
    let p = player.pos.xz().raw();
    let seen: Vec<_> = map.copies(layout, p).filter(|&at| at_edge(layout.size, at).is_none()).collect();
    for &at in &seen {
        paint_name(ui, at + Vec2::Y * UNDER, name, WHITE);
        arrow(ui, at, map.ahead(layout, player), OTHERS);
    }
    if map.is_torus() {
        return;
    }
    let at = map.mark_on_screen(layout, p);
    let Some(edge) = at_edge(layout.size, at).filter(|_| seen.is_empty()) else { return };
    paint_name(ui, name_at_edge(layout.size, edge, name), name, WHITE);
    let way = (at - edge).normalize_or(Vec2::Y);
    for (size, color) in [(1.0, DARK), (0.6, OTHERS)] {
        let point = |forward: f32, right: f32| edge + (way * forward + way.perp() * right) * size;
        // Flat at the back, unlike those who are right there.
        ui.quad([point(12.0, 0.0), point(-6.0, 6.5), point(-6.0, 0.0), point(-6.0, -6.5)], None, color);
    }
}

/// The chunks that are loaded, by where they are in the middle of the world: there, it's known what's frozen.
#[derive(Default)]
struct Loaded(HashMap<ChunkPos, (Arc<Chunk>, SoakedTops)>);

/// See `World::soaked_tops`.
type SoakedTops = HashMap<(i32, i32), (i32, Block)>;

impl Loaded {
    fn of(sim: &Sim) -> Self {
        let near = ChunkPos::containing(sim.entities.me.player.pos).within(sim.world.load_radius());
        // The outermost aren't frozen as they should be.
        let near = near.into_iter().filter(|&pos| sim.world.is_snowed(pos));
        let known = |pos| Some((sim.world.chunk(pos)?.clone(), sim.world.soaked_tops(pos).collect()));
        Self(near.filter_map(|pos| Some((Self::place(pos), known(pos)?))).collect())
    }

    fn place(pos: ChunkPos) -> ChunkPos {
        ChunkPos::new(wrap_cell(pos.x, chunk::SIZE), wrap_cell(pos.z, chunk::SIZE))
    }

    /// The ice on the water in a column.
    fn ice(&self, p: IVec2) -> Option<Ice> {
        let (chunk, soaked) = self.0.get(&Self::place(ChunkPos::of_block(p.x, p.y)))?;
        let (x, z) = (p.x.rem_euclid(chunk::SIZE), p.y.rem_euclid(chunk::SIZE));
        let y = chunk.water_top(x, z);
        let there = chunk.get(x, y, z);
        // Around a block, if that's in the surface. Without any other water, `y` is only where there was some.
        let is_top = |soaked: &(i32, Block)| soaked.0 >= y || !there.is_wet();
        let (y, top) = soaked.get(&(x, z)).copied().filter(is_top).unwrap_or((y, there));
        if !top.is_wet() {
            return None;
        }
        let thickness = match top {
            Block::ThinIce => 0.1,
            Block::Ice => 0.5,
            Block::ThickIce => 1.0,
            _ => 0.0,
        };
        let snow = chunk.column(x, z).get(y as usize + 1).and_then(|b| b.snow());
        Some(Ice { thickness, snow: snow.map_or(0.0, |(layers, _)| layers.into()) })
    }
}

/// A sheet of the map, as it was told of.
#[derive(Clone)]
struct Shown {
    sheet: Arc<Sheet>,
    /// What was there before, and when this came, unless it was there before anyone looked.
    before: Option<Arc<Sheet>>,
    came: Option<Instant>,
}

impl Shown {
    /// How much of it is seen, 0 to 1.
    fn part(&self, now: Instant) -> f32 {
        self.came.map_or(1.0, |came| (now.saturating_duration_since(came).as_secs_f32() / FADES).min(1.0))
    }
}

/// All that this knows of the map.
#[derive(Default)]
struct Sheets {
    shown: HashMap<SheetPlace, Shown>,
    /// When it was last asked for each, and the number to ask with. Some have nothing on them.
    asked: HashMap<SheetPlace, (Instant, u64)>,
}

impl Sheets {
    /// The next few of these to ask for: those that it never did, or not for this long.
    fn ask(&mut self, wanted: &[SheetPlace], now: Instant, every: Duration) -> Vec<(SheetPlace, u64)> {
        let is_due = |place: &&SheetPlace| {
            let fades = self.shown.get(place).is_some_and(|shown| shown.part(now) < 1.0);
            !fades && self.asked.get(place).is_none_or(|(at, _)| now.saturating_duration_since(*at) >= every)
        };
        // What isn't known at all comes first.
        let is_new = |place: &&SheetPlace| !self.asked.contains_key(place);
        let (new, mut old): (Vec<_>, Vec<_>) = wanted.iter().filter(is_due).partition(is_new);
        // Those that waited the longest go first, or the farthest would never get their turn.
        old.sort_by_key(|place| self.asked.get(*place).map(|(at, _)| *at));
        let next: Vec<SheetPlace> = new.into_iter().chain(old).take(MOST_SHEETS).copied().collect();
        let ask = |place: SheetPlace| {
            let (at, number) = self.asked.entry(place).or_insert((now, 0));
            *at = now;
            (place, *number)
        };
        next.into_iter().map(ask).collect()
    }

    /// `fades` is whether anyone sees it come.
    fn learn(&mut self, SheetNews { place, number, sheet }: SheetNews, now: Instant, fades: bool) {
        self.asked.entry(place).or_insert((now, 0)).1 = number;
        let before = self.shown.remove(&place).map(|shown| shown.sheet);
        self.shown.insert(place, Shown { sheet, before, came: fades.then_some(now) });
    }

    /// Let go of those that weren't asked for in the longest time, if there are many.
    fn tidy(&mut self, wanted: &[SheetPlace]) {
        if self.asked.len() <= 2 * KEPT {
            return;
        }
        let mut all: Vec<_> = self.asked.iter().map(|(place, (at, _))| (*at, *place)).collect();
        all.sort_unstable_by_key(|(at, _)| std::cmp::Reverse(*at));
        for (_, place) in all.into_iter().skip(KEPT).filter(|(_, place)| !wanted.contains(place)) {
            self.asked.remove(&place);
            self.shown.remove(&place);
        }
    }
}

/// Finds cells in sheets. Those next to each other are mostly in the same.
struct Finder<'a> {
    shown: &'a HashMap<SheetPlace, Shown>,
    last: [Option<(SheetPlace, Option<&'a Shown>)>; LEVELS as usize],
}

impl<'a> Finder<'a> {
    fn new(shown: &'a HashMap<SheetPlace, Shown>) -> Self {
        Self { shown, last: [None; LEVELS as usize] }
    }

    /// The sheet with a cell, which is in the middle of the world.
    fn sheet(&mut self, level: u8, x: i32, z: i32) -> Option<&'a Shown> {
        let place = SheetPlace::of(level, x, z);
        let last = &mut self.last[usize::from(level)];
        match last {
            Some((of, shown)) if *of == place => *shown,
            _ => last.insert((place, self.shown.get(&place))).1,
        }
    }

    /// About what a cell is like, by a sheet of another level, until its own is there. So zooming doesn't blank the map.
    fn guess(&mut self, level: u8, x: i32, z: i32) -> Cell {
        let coarser = (level + 1..LEVELS).map(|other| (other, x >> (other - level), z >> (other - level)));
        let finer = (0..level).rev().map(|other| (other, x << (level - other), z << (level - other)));
        let found = coarser.chain(finer).find_map(|(level, x, z)| Some(self.sheet(level, x, z)?.sheet.at(x, z)));
        found.unwrap_or_default()
    }
}

/// What to draw.
struct Request {
    area: Drawn,
    time: f64,
    now: Instant,
    snow: Cover,
    /// Only these, over what was drawn before, or else all of it.
    parts: Option<Vec<Part>>,
    sheets: HashMap<SheetPlace, Shown>,
    loaded: Arc<Loaded>,
}

/// Some rows of a picture, which are new.
pub struct Rows {
    /// How wide the picture is, and the first of them.
    pub width: usize,
    pub first: usize,
    pub pixels: Vec<[u8; 4]>,
}

/// Draws the land, in the background.
pub struct Cartographer {
    pictures: Workers<Request, Rows>,
    /// What's being drawn, and what was, and as of when.
    pending: Option<(Drawn, f64)>,
    newest: Option<(Drawn, f64)>,
    sheets: Sheets,
    /// Those that are needed for what's seen, and how often to ask whether they changed.
    wanted: Vec<SheetPlace>,
    every: Duration,
    /// Whether land appears bit by bit, as someone sees it come.
    fades: bool,
    /// Those that are yet to be drawn as they'll stay.
    fading: HashSet<SheetPlace>,
    log: LogReader,
    /// The chunks whose ice isn't drawn as it is now.
    changed: HashSet<ChunkPos>,
    /// The ice that's known, and when it was last looked at.
    loaded: Option<(Instant, Arc<Loaded>)>,
    settled: bool,
}

impl Cartographer {
    pub fn new() -> Self {
        let mut pixels = Vec::new();
        let pictures = Workers::leading("map", move |request: &Request| {
            draw(request, &mut pixels);
            let width = request.area.size.x as usize;
            // The rest is as it was.
            let rows = request.parts.as_ref().map_or(0..request.area.size.y, |parts| rows_of(parts));
            let (first, end) = (rows.start as usize, rows.end as usize);
            Rows { width, first, pixels: pixels[first * width..end * width].to_vec() }
        });
        Self {
            pictures,
            pending: None,
            newest: None,
            sheets: Sheets::default(),
            wanted: Vec::new(),
            every: LATER,
            fades: false,
            fading: HashSet::new(),
            log: LogReader::default(),
            changed: HashSet::new(),
            loaded: None,
            settled: false,
        }
    }

    /// What to ask the server, once it has answered all that was asked before.
    pub fn ask(&mut self) -> Option<Question> {
        let ask = self.sheets.ask(&self.wanted, Instant::now(), self.every);
        (!ask.is_empty()).then_some(Question::Map(ask))
    }

    pub fn learn(&mut self, news: &[SheetNews]) {
        let now = Instant::now();
        for news in news {
            self.fading.insert(news.place);
            self.sheets.learn(news.clone(), now, self.fades);
        }
        self.sheets.tidy(&self.wanted);
    }

    /// Catch up with what's seen and what changed there, and if the map is open, with the time. Doesn't block. Returns the
    /// rows of the picture that were drawn anew, if any were.
    pub fn update(&mut self, scope: Scope, sim: &Sim, is_open: bool) -> Option<Arc<Rows>> {
        let pixels = self.pictures.made().map(|(_, pixels)| pixels);
        if pixels.is_some() {
            self.newest = self.pending.take();
        }
        let now = Instant::now();
        let (level, is_whole) = (scope.drawn().level(), scope == Scope::Whole);
        // The whole world is too much to draw it again and again for that, or to ask for all of it so often.
        (self.wanted, self.fades) = (scope.sheets(&self.sheets.shown), is_open && !is_whole);
        self.every = if self.fades { SOON } else { LATER };
        self.notice_changes(sim);
        let still_right = self.newest.filter(|&(drawn, t)| scope.is_in(drawn) && (!is_open || is_recent(t, sim.time)));
        if let Some((drawn, _)) = still_right {
            self.changed.retain(|&pos| drawn.parts_of_chunk(pos).next().is_some());
            // The coarsest show where there's no finer one yet.
            let is_used = |place: SheetPlace| place.level == level || is_whole && place.level == LEVELS - 1;
            self.fading.retain(|&place| is_used(place) && drawn.parts_of_sheet(place).next().is_some());
        }
        let is_asked = self.wanted.iter().all(|place| self.sheets.asked.contains_key(place));
        let is_drawn = self.changed.is_empty() && self.fading.is_empty();
        self.settled = still_right.is_some() && self.pending.is_none() && is_drawn && is_asked;
        // At first, it isn't known yet where there's snow.
        if self.pending.is_some() || !sim.world.cover.is_known() {
            return pixels;
        }
        let is_old = |at: Instant| now.saturating_duration_since(at) >= self.every;
        let looks = self.loaded.as_ref().is_none_or(|(at, _)| is_old(*at));
        if still_right.is_some() && self.fading.is_empty() && (self.changed.is_empty() || !looks) {
            return pixels;
        }
        let (area, time) = still_right.unwrap_or_else(|| (scope.drawn(), sim.time));
        let changed = if looks { std::mem::take(&mut self.changed) } else { HashSet::new() };
        if looks {
            self.loaded = Some((now, Arc::new(Loaded::of(sim))));
        }
        let parts = still_right.map(|_| {
            let sheets = self.fading.iter().flat_map(|&place| area.parts_of_sheet(place));
            sheets.chain(changed.into_iter().flat_map(|pos| area.parts_of_chunk(pos))).collect()
        });
        let shown = &self.sheets.shown;
        self.fading.retain(|place| shown.get(place).is_some_and(|shown| shown.part(now) < 1.0));
        self.pending = Some((area, time));
        let loaded = self.loaded.as_ref().map(|(_, loaded)| loaded.clone()).unwrap_or_default();
        let snow = sim.world.cover.clone();
        self.pictures.ask(Request { area, time, now, snow, parts, sheets: shown.clone(), loaded });
        pixels
    }

    fn notice_changes(&mut self, sim: &Sim) {
        // Sheets don't tell what's frozen. That's also news where a chunk has just been loaded, which is logged at its bottom.
        let is_wet = |p: IVec3| sim.world.at(p).is_some_and(Block::is_wet) || sim.world.is_soaked(p);
        let news = sim.world.changes_for(&mut self.log).iter().filter(|change| change.at.y == 0 || is_wet(change.at));
        self.changed.extend(news.map(|change| ChunkPos::of_block(change.at.x, change.at.z)));
    }

    pub fn drawn(&self) -> Option<Drawn> {
        self.newest.map(|(drawn, _)| drawn)
    }

    /// Whether it's drawn as it is, as far as it was asked for, and all of that was answered.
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

/// The rows that these are in, and those between.
fn rows_of(parts: &[Part]) -> std::ops::Range<i32> {
    let from = parts.iter().map(|part| part.from.y).min().unwrap_or(0);
    from..parts.iter().map(|part| part.to.y).max().unwrap_or(from)
}

/// Draw the land into a picture, in rows from the north.
fn draw(request: &Request, pixels: &mut Vec<[u8; 4]>) {
    let size = request.area.size;
    pixels.resize((size.x * size.y) as usize, [0; 4]);
    let rows = size.y / THREADS as i32;
    let all =
        || (0..THREADS as i32).map(|i| Part { from: IVec2::new(0, i * rows), to: IVec2::new(size.x, (i + 1) * rows) });
    let parts = request.parts.clone().unwrap_or_else(|| all().collect());
    std::thread::scope(|scope| {
        let draw_some = |i: usize| {
            let some = parts.iter().skip(i).step_by(THREADS);
            some.map(|&part| (part, draw_part(request, part))).collect::<Vec<_>>()
        };
        let threads: Vec<_> =
            (0..THREADS.min(parts.len())).map(|i| background::spawn_in(scope, move || draw_some(i))).collect();
        for (part, drawn) in threads.into_iter().flat_map(|thread| thread.join().expect("it can be drawn")) {
            for (z, row) in drawn.chunks_exact(part.width()).enumerate() {
                let start = (part.from.y as usize + z) * size.x as usize + part.from.x as usize;
                pixels[start..start + row.len()].copy_from_slice(row);
            }
        }
    });
}

fn draw_part(request: &Request, part: Part) -> Vec<[u8; 4]> {
    let Request { area, time, now, snow, loaded, sheets, .. } = request;
    let (texel, level) = (area.texel, area.level());
    let (width, height) = (part.width(), part.height());
    let mut pixels = vec![[0; 4]; width * height];
    let start = area.corner / texel + part.from;
    let mut finder = Finder::new(sheets);
    // What's there now, and what was, and how much of the former is seen.
    let mut look = |x: i32, z: i32| {
        let (x, z) = (wrap_cell(start.x + x, texel), wrap_cell(start.y + z, texel));
        let Some(shown) = finder.sheet(level, x, z) else {
            let guess = finder.guess(level, x, z);
            return (guess, guess, 1.0);
        };
        let (cell, part) = (shown.sheet.at(x, z), shown.part(*now));
        if part >= 1.0 {
            return (cell, cell, 1.0);
        }
        let was = shown.before.as_ref().map(|before| before.at(x, z));
        (cell, was.unwrap_or_else(|| finder.guess(level, x, z)), part)
    };
    let mut heights: Vec<_> = (0..width as i32).map(|x| look(x, -1).0).collect();
    for (z, row) in pixels.chunks_exact_mut(width).enumerate() {
        for (x, pixel) in row.iter_mut().enumerate() {
            let (cell, was, part) = look(x as i32, z as i32);
            let north = std::mem::replace(&mut heights[x], cell);
            let p = (start + IVec2::new(x as i32, z as i32)) * texel + texel / 2;
            let color = |cell: &Cell| cell_color(cell, &north, p, texel, snow, loaded, *time);
            *pixel = match (cell.is_known(), was.is_known()) {
                (true, _) if part >= 1.0 || cell == was => color(&cell).extend(255.0),
                (true, true) => color(&was).lerp(color(&cell), part).extend(255.0),
                (true, false) => color(&cell).extend(255.0 * part),
                (false, true) => color(&was).extend(255.0 * (1.0 - part)),
                (false, false) => continue,
            }
            .to_array()
            .map(|c| c as u8);
        }
    }
    pixels
}

/// The color of land around a block, by what's there and north of that.
fn cell_color(cell: &Cell, north: &Cell, p: IVec2, texel: i32, snow: &Cover, loaded: &Loaded, time: f64) -> Vec3 {
    // Salt and coal are for finding.
    let top = match cell.top {
        Block::RockSalt => Block::Moss,
        Block::CoalSeam => Block::BogMoss,
        top => top,
    };
    let (y, level) = (i32::from(cell.y), i32::from(cell.level));
    if cell.is_wet() {
        let water = far::water(level, level - y, top);
        return water_color(water, loaded.ice(p).unwrap_or_else(|| Ice::usual(water, p, snow)));
    }
    let layers = snow.snow(Vec3::new(p.x as f32, y as f32, p.y as f32));
    // Lit from the north.
    let north = if north.is_known() { i32::from(north.y.max(north.level)) } else { y };
    let light = (1.0 + (y - north) as f32 / texel as f32 * 0.12).clamp(0.75, 1.15);
    if let Some((species, leaves)) = cell.tree.and_then(|species| Some((species, far::leaves(species)?))) {
        return tree_color(species, p.y as f32, leaves, layers, time) * light;
    }
    snowed(top, layers) * light
}

/// The whole world, from the north, as a square this many pixels wide. Where the player starts is in the middle.
pub fn draw_world(land: &Land, time: f64, width: usize) -> Vec<[u8; 4]> {
    let texel = AROUND / width as i32;
    let snow = Cover::usual(land.seed(), time);
    let pixel = |x: usize, z: usize| {
        let p = IVec2::new(x as i32, z as i32) * texel + texel / 2 - AROUND / 2;
        let (y, top) = land.top(p.x, p.y);
        let level = land.level(p.x, p.y);
        if y < level {
            let water = far::water(level, level - y, top);
            return water_color(water, Ice::usual(water, p, &snow));
        }
        let layers = snow.snow(Vec3::new(p.x as f32, y as f32, p.y as f32));
        if let Some(tree) = land.tree(p.x.div_euclid(TREE_CELL), p.y.div_euclid(TREE_CELL))
            && let Some(leaves) = far::leaves(tree.species)
        {
            return tree_color(tree.species, tree.z as f32, leaves, layers, time);
        }
        let slope = (y - land.ground(p.x, p.y - 8)) as f32 / 8.0;
        snowed(top, layers) * (1.0 + slope * 0.3).clamp(0.6, 1.15)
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
    let ways = Ways::guess(land, (&Progress::default(), 1.0)).expect("nobody cancels it");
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
        let heat = geothermal::strength(land.seed(), p.x, p.y).sqrt();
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

/// The color of a block in the middle of the world, going by a glimpse of it.
pub fn glimpse_color(glimpse: &Glimpse, p: IVec2, snow: &Cover) -> Vec3 {
    if glimpse.is_wet() {
        let water = far::water(WATER_LEVEL, (WATER_LEVEL as f32 - glimpse.height).ceil() as i32, glimpse.top);
        return water_color(water, Ice::usual(water, p, snow));
    }
    let layers = snow.snow(Vec3::new(p.x as f32, glimpse.height, p.y as f32));
    let ground = snowed(glimpse.top, layers);
    let leaves = far::leaves(generate::Species::Spruce).expect("spruces have leaves");
    ground.lerp(evergreen_color(leaves, layers), glimpse.wooded)
}

/// The color of open ground with this much snow around it, none of which stays on lava.
fn snowed(top: Block, layers: f32) -> Vec3 {
    rgb(far::color(top)).lerp(SNOW, if top.is_lava() { 0.0 } else { layers.min(1.0) })
}

fn evergreen_color(leaves: [u8; 4], layers: f32) -> Vec3 {
    (rgb(leaves) * 0.9).lerp(SNOW, (layers * 0.35).min(1.0) * ON_TREES)
}

fn tree_color(species: Species, z: f32, leaves: [u8; 4], layers: f32, time: f64) -> Vec3 {
    let mut color = rgb(leaves) * 0.9;
    let mut snowy = (layers * 0.35).min(1.0) * ON_TREES;
    if species.loses_leaves() {
        let (turn, bare) = (climate::leaf_turn(time, z), climate::bareness(time, z));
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
    fn usual(water: [u8; 4], p: IVec2, snow: &Cover) -> Self {
        let ice = snow.ice(p.as_vec2());
        Self { thickness: far::ice_on(water[3], ice.truncate().into()), snow: ice.w }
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
    use taiga_sim::news::Answer;

    #[test]
    fn snow_covers_the_ground_but_not_lava() {
        assert_eq!(snowed(Block::Basalt, 3.0), SNOW);
        assert_eq!(snowed(Block::Lava, 3.0), snowed(Block::Lava, 0.0));
    }

    const WINDOW: (u32, u32) = (1600, 900);

    /// Do what comes of it. Returns whether that's anything.
    fn act(sim: &mut Sim, what: impl FnOnce(&Sim) -> Option<Action>) -> bool {
        what(sim).inspect(|action| sim.act(action)).is_some()
    }

    #[test]
    fn clicking_places_a_waypoint_to_name_and_again_edits_it() {
        let mut sim = taiga_sim::made::sim(1, 1);
        let layout = Layout::new(WINDOW);
        let mut map = Map::new(Vec3::new(1000.5, 60.0, -200.5), Vec2::new(800.0, 450.0), Settings::default());
        map.press();
        assert!(map.release());
        act(&mut sim, |sim| map.mark(&layout, sim));
        assert_eq!(sim.entities.me.waypoints, [Waypoint::new(IVec2::new(1000, -201))]);
        assert!(act(&mut sim, |sim| map.type_in(sim, "Campp")));
        act(&mut sim, |sim| map.erase(sim));
        assert!(map.type_in(&sim, "\u{1b}").is_none());
        assert_eq!(sim.entities.me.waypoints[0].name, "Camp");
        act(&mut sim, |sim| map.type_in(sim, &"x".repeat(100)));
        assert_eq!(sim.entities.me.waypoints[0].name.len(), MAX_NAME);

        // Elsewhere, it's done, and then it's another one.
        map.move_cursor(&layout, Vec2::new(900.0, 250.0));
        act(&mut sim, |sim| map.mark(&layout, sim));
        assert!(!map.is_editing() && sim.entities.me.waypoints.len() == 1);
        act(&mut sim, |sim| map.mark(&layout, sim));
        assert_eq!(sim.entities.me.waypoints[1], Waypoint::new(IVec2::new(1100, -401)));

        // From one to the other.
        map.move_cursor(&layout, Vec2::new(800.0, 450.0));
        act(&mut sim, |sim| map.mark(&layout, sim));
        assert_eq!((map.editing, sim.entities.me.waypoints.len()), (Some(0), 2));
    }

    #[test]
    fn only_the_waypoint_on_top_where_you_point_says_its_name() {
        let mut sim = taiga_sim::made::sim(1, 1);
        let layout = Layout::new(WINDOW);
        let mut map = Map::new(Vec3::new(1000.5, 60.0, -200.5), Vec2::new(800.0, 450.0), Settings::default());
        let named = |name: &str| Waypoint { name: name.into(), ..Waypoint::new(IVec2::new(1000, -201)) };
        let told = |map: &Map, sim: &Sim| {
            let lines = map.told(&layout, sim).map(|(_, lines)| lines).unwrap_or_default();
            lines.into_iter().map(|(line, _)| line.to_string()).collect::<Vec<_>>()
        };
        sim.theirs = vec![Theirs { by: "Friend".into(), waypoint: named("Theirs") }];
        assert_eq!(told(&map, &sim), ["Theirs", "Friend"]);
        sim.entities.me.waypoints = vec![named("Under"), named("Over")];
        assert_eq!(told(&map, &sim), ["Over"]);
        map.move_cursor(&layout, Vec2::new(900.0, 250.0));
        assert!(told(&map, &sim).is_empty());
    }

    #[test]
    fn the_editor_chooses_signs_and_removes() {
        for window in [WINDOW, (560, 400), (420, 260), (3840, 2160)] {
            let mut sim = taiga_sim::made::sim(1, 1);
            let layout = Layout::new(window);
            for part in [Vec2::ZERO, Vec2::splat(0.5), Vec2::ONE] {
                let mut map = Map::new(Vec3::ZERO, layout.size * layout.scale * part, Settings::default());
                act(&mut sim, |sim| map.mark(&layout, sim));
                for sign in Sign::ALL {
                    let editor = map.editor(&layout, &sim).unwrap();
                    assert!(editor.corner.min_element() >= 0.0);
                    assert!((editor.corner + EDITOR).cmple(layout.size).all());
                    map.move_cursor(&layout, (editor.sign(sign) + 5.0) * layout.scale);
                    assert!(act(&mut sim, |sim| map.press_editor(&layout, sim).unwrap()));
                    assert_eq!(sim.entities.me.waypoints[0].sign, sign);
                }
                let editor = map.editor(&layout, &sim).unwrap();
                map.move_cursor(&layout, (editor.remove() + 5.0) * layout.scale);
                assert!(act(&mut sim, |sim| map.press_editor(&layout, sim).unwrap()));
                assert!(sim.entities.me.waypoints.is_empty() && !map.is_editing());
            }
        }
    }

    #[test]
    fn waypoints_are_made_public_in_the_editor() {
        let (mut sim, layout) = (taiga_sim::made::sim(1, 1), Layout::new(WINDOW));
        sim.most_public = 1;
        let mut map = Map::new(Vec3::ZERO, layout.size * layout.scale / 2.0, Settings::default());
        for (x, is_public) in [(0.0, [true, false, true]), (300.0, [false; 3])] {
            map.stop_editing();
            map.move_cursor(&layout, layout.size * layout.scale / 2.0 + Vec2::X * x);
            act(&mut sim, |sim| map.mark(&layout, sim));
            let public = map.editor(&layout, &sim).unwrap().public();
            map.move_cursor(&layout, (public + 5.0) * layout.scale);
            for is_public in is_public {
                act(&mut sim, |sim| map.press_editor(&layout, sim).unwrap());
                assert_eq!(sim.entities.me.waypoints.last().unwrap().public, is_public);
            }
        }
        assert_eq!(publicity(true, 3, 10), ("Public (3 of 10)".into(), true));
        assert_eq!(publicity(false, 3, 10), ("Private".into(), true));
        assert_eq!(publicity(false, 10, 10), ("Private (10 of 10 public)".into(), false));
    }

    #[test]
    fn hidden_waypoints_are_left_alone_and_none_are_placed() {
        let (mut sim, layout) = (taiga_sim::made::sim(1, 1), Layout::new(WINDOW));
        let middle = layout.size * layout.scale / 2.0;
        let mut map = Map::new(Vec3::ZERO, middle, Settings::default());
        act(&mut sim, |sim| map.mark(&layout, sim));
        assert!(map.is_editing() && map.press_switch(&layout).is_none());
        for (i, switch) in (0..).zip(Setting::ON_MAP) {
            map.move_cursor(&layout, (switch_at(i) + 5.0) * layout.scale);
            assert_eq!(map.press_switch(&layout), Some(switch));
            map.settings.switch(switch);
        }
        assert!(!map.is_editing());
        for at in [middle, middle * 1.5] {
            map.move_cursor(&layout, at);
            assert!(!act(&mut sim, |sim| map.mark(&layout, sim)) && !map.is_editing());
        }
        assert_eq!(sim.entities.me.waypoints.len(), 1);
    }

    #[test]
    fn the_torus_is_turned_and_starts_over_the_player() {
        let (mut sim, layout) = (taiga_sim::made::sim(1, 1), Layout::new(WINDOW));
        let mut settings = Settings::default();
        settings.switch(Setting::Torus);
        let open = |z: f32| Map::new(Vec3::new(9_000.0, 60.0, z), Vec2::new(800.0, 450.0), settings);
        let on_screen = |map: &Map, z: f32| map.copies(&layout, Vec2::new(9_000.0, z)).next();
        // Also on the inside of it.
        for z in (-16..=16).map(|z| z as f32 * 1000.0) {
            let at = on_screen(&open(z), z).unwrap_or_else(|| panic!("the player isn't seen at {z}"));
            assert!((at - layout.size / 2.0).abs().cmplt(layout.size / 4.0).all(), "{at} at {z}");
        }
        assert!(UNDER_SWITCHES > hud::TIME && switch_at(Setting::ON_MAP.len() as u8 - 1).y + SWITCH.y < UNDER_SWITCHES);
        let mut map = open(-5_000.0);
        let at = on_screen(&map, -5_000.0).unwrap();
        map.press();
        assert!(map.release() && !act(&mut sim, |sim| map.mark(&layout, sim)));
        map.press();
        map.move_cursor(&layout, Vec2::new(900.0, 450.0));
        assert!(!map.release() && on_screen(&map, -5_000.0).is_some_and(|now| now.x > at.x + 10.0));
    }

    #[test]
    fn the_whole_world_has_finer_sheets_only_where_something_is_known() {
        let coarse = Scope::Whole.sheets(&HashMap::new());
        assert!(coarse.len() == 64 && coarse.iter().all(|place| place.level == LEVELS - 1));
        let place = SheetPlace::of(LEVELS - 1, 0, 0);
        let shown = HashMap::from([(place, Shown { sheet: Arc::default(), before: None, came: None })]);
        let fine = &Scope::Whole.sheets(&shown)[coarse.len()..];
        // They're where that one is, and are drawn in a square of the picture.
        assert_eq!(fine.len(), 16);
        let drawn = Drawn::whole();
        let within = drawn.parts_of_sheet(place).next().unwrap();
        for part in fine.iter().map(|&place| drawn.parts_of_sheet(place).next().unwrap()) {
            assert!(part.from.cmpge(within.from).all() && part.to.cmple(within.to).all(), "{part:?} {within:?}");
        }
        assert!(Scope::Whole.is_in(drawn) && drawn.end() == IVec2::splat(AROUND / 2));
        assert_eq!(rows_of(&[within, Part { from: IVec2::ZERO, to: IVec2::ONE }]), 0..within.to.y);
    }

    #[test]
    fn past_the_edge_of_the_world_it_is_the_same_world_again() {
        assert!(repeats(10.0, 100.0, -95.0, 250.0).eq([-90.0, 10.0, 110.0, 210.0]));
        assert_eq!(repeats(10.0, 100.0, 20.0, 90.0).count(), 0);

        let (mut sim, layout) = (taiga_sim::made::sim(1, 1), Layout::new(WINDOW));
        let mut map = Map::new(Vec3::new(500.0, 60.0, 0.0), Vec2::new(1590.0, 450.0), Settings::default());
        (0..ZOOMS.len()).for_each(|_| map.zoom_out());
        // All of it is as high as the screen, so it's there again that far to the side.
        act(&mut sim, |sim| map.mark(&layout, sim));
        map.stop_editing();
        for x in [690.0, 1590.0] {
            map.move_cursor(&layout, Vec2::new(x, 450.0));
            assert!(!act(&mut sim, |sim| map.mark(&layout, sim)) && map.editing == Some(0));
            let editor = map.editor(&layout, &sim).unwrap();
            let away = editor.corner.x + EDITOR.x / 2.0 - x / layout.scale;
            assert!(away.abs() < EDITOR.x, "it's edited where it was clicked");
            map.stop_editing();
        }
        let before = map.at(&layout, map.cursor);
        (0..ZOOMS.len()).for_each(|_| map.zoom(&layout, -1));
        assert!(map.at(&layout, map.cursor).distance(before) < 1.0, "it zooms in on what's under the cursor");
    }

    #[test]
    fn the_rings_are_seen_from_near_them_and_with_the_whole_world() {
        let layout = Layout::new(WINDOW);
        let seen = |z: f32, zoom: usize| {
            let map = Map { zoom, ..Map::new(Vec3::new(0.0, 60.0, z), Vec2::ZERO, Settings::default()) };
            RINGS.map(|ring| {
                let mut ui = Painter::new(WINDOW);
                paint_ring(&mut ui, &layout, &map, ring);
                !ui.out.is_empty()
            })
        };
        assert_eq!(seen(0.0, 1), [false, false]);
        assert_eq!(seen(-7_950.0, 1), [true, false]);
        assert_eq!(seen(8_050.0, 1), [false, true]);
        // Also from the other side of the world.
        assert_eq!([0.0, 15_990.0, -15_990.0].map(|z| seen(z, ZOOMS.len())), [[true, true]; 3]);
    }

    #[test]
    fn the_land_is_only_drawn_anew_when_it_has_to_be() {
        let seen = |x: f32, width: f32| (Vec2::new(x, 0.0), Vec2::new(x + width, width));
        let drawn = Drawn::around(seen(0.0, 400.0));
        assert!(drawn.does_for(seen(0.0, 400.0)) && drawn.does_for(seen(50.0, 400.0)));
        assert!(!drawn.does_for(seen(5000.0, 400.0)), "that's elsewhere");
        assert!(!drawn.does_for(seen(0.0, 4000.0)), "that's farther out");
        // There's no more to see than the whole world.
        let all = seen(0.0, 1e6);
        assert!(Drawn::around(all).does_for(all));
        assert_eq!(Drawn::around(seen(0.0, 10.0)).texel, CELL, "it's never finer");

        assert!(is_recent(100.0, 100.0 + INTERVAL * 0.9) && !is_recent(100.0, 100.0 + INTERVAL * 1.1));
    }

    /// A bit of the map around the middle of the world, as it's drawn for a client.
    struct Bit {
        cartographer: Cartographer,
        area: Drawn,
        snow: Cover,
        pixels: Vec<[u8; 4]>,
    }

    impl Bit {
        fn new(server: &Sim, client: &Sim) -> Self {
            let area = Drawn::around((Vec2::splat(-200.0), Vec2::splat(200.0)));
            let mut bit = Self {
                cartographer: Cartographer::new(),
                area,
                snow: Cover::all_like(1, client.time, Vec2::ZERO),
                pixels: vec![[0; 4]; WIDTH * HEIGHT],
            };
            bit.catch_up(server, client);
            bit
        }

        fn draw(&mut self, client: &Sim, parts: Vec<Part>) {
            let request = Request {
                area: self.area,
                time: client.time,
                now: Instant::now(),
                snow: self.snow.clone(),
                parts: Some(parts),
                sheets: self.cartographer.sheets.shown.clone(),
                loaded: Arc::new(Loaded::of(client)),
            };
            draw(&request, &mut self.pixels);
        }

        /// Draw whatever changed. Returns whether any land did, rather than only ice.
        fn catch_up(&mut self, server: &Sim, client: &Sim) -> bool {
            let (Self { cartographer, area, .. }, seen) = (&mut *self, (Vec2::ZERO, Vec2::splat(64.0)));
            cartographer.wanted = sheets_of(seen, 0);
            cartographer.every = Duration::ZERO;
            let Some(Answer::Map(news)) = cartographer.ask().map(|ask| server.answer(&ask)) else { panic!() };
            cartographer.learn(&news);
            cartographer.changed.clear();
            cartographer.notice_changes(client);
            let changed = std::mem::take(&mut cartographer.changed);
            let mut parts: Vec<_> = changed.into_iter().flat_map(|pos| area.parts_of_chunk(pos)).collect();
            parts.extend(news.iter().flat_map(|news| area.parts_of_sheet(news.place)));
            self.draw(client, parts);
            !news.is_empty()
        }

        fn at(&self, p: IVec3) -> Vec3 {
            let pixel = (IVec2::new(p.x, p.z) - self.area.corner) / self.area.texel;
            rgb(self.pixels[pixel.y as usize * WIDTH + pixel.x as usize])
        }

        fn is_wet(&self, p: IVec3) -> bool {
            self.at(p).distance(rgb(far::water(WATER_LEVEL, 1, Block::Dirt))) < 3.0
        }
    }

    #[test]
    fn land_fades_in_over_what_was_known_of_it() {
        let now = Instant::now();
        let cell = |block: Block| {
            let mut sim = taiga_sim::made::sim(1, 1);
            let ground = sim.world.land.ground(0, 0);
            (0..16).for_each(|i| sim.world.set(IVec3::new(i / 4, ground, i % 4), block));
            sim.tick(&Default::default());
            let Answer::Map(news) = sim.answer(&Question::Map(vec![(SheetPlace::of(0, 0, 0), 0)])) else { panic!() };
            news[0].sheet.clone()
        };
        let (planks, stone) = (cell(Block::Planks), cell(Block::Stone));
        let area = Drawn { corner: IVec2::ZERO, texel: CELL, size: SIZE };
        let snow = Cover::all_like(1, 0.0, glam::Vec2::ZERO);
        let look = |before: Option<&Arc<Sheet>>, seconds: f32| {
            let came = Some(now.checked_sub(Duration::from_secs_f32(seconds)).unwrap());
            let shown = Shown { sheet: planks.clone(), before: before.cloned(), came };
            let request = Request {
                area,
                time: 0.0,
                now,
                snow: snow.clone(),
                parts: None,
                sheets: HashMap::from([(SheetPlace::of(0, 0, 0), shown)]),
                loaded: Arc::default(),
            };
            draw_part(&request, Part { from: IVec2::ZERO, to: IVec2::ONE })[0]
        };
        let whole = look(None, FADES);
        assert_eq!(whole[3], 255);
        let half = look(None, FADES / 2.0);
        assert!(half[..3] == whole[..3] && (120..135).contains(&half[3]), "{half:?}");
        assert_eq!(look(None, 0.0)[3], 0);
        // What was there stays until then.
        let was = look(Some(&stone), 0.0);
        assert!(was[3] == 255 && was != whole);
        let between = look(Some(&stone), FADES / 2.0);
        assert!(between[3] == 255 && between != was && between != whole);
    }

    #[test]
    fn until_a_sheet_is_there_the_map_goes_by_others() {
        let mut sim = taiga_sim::made::sim(1, 1);
        sim.tick(&Default::default());
        for (known, looked_at) in [(3, 0), (0, 3)] {
            let place = SheetPlace::of(known, 0, 0);
            let Answer::Map(news) = sim.answer(&Question::Map(vec![(place, 0)])) else { panic!() };
            let mut sheets = Sheets::default();
            sheets.learn(news[0].clone(), Instant::now(), false);
            let mut finder = Finder::new(&sheets.shown);
            assert!(finder.sheet(looked_at, 0, 0).is_none() && finder.guess(looked_at, 0, 0).is_known());
        }
    }

    #[test]
    fn sheets_are_asked_for_once_and_later_whether_they_changed() {
        let (mut sheets, now) = (Sheets::default(), Instant::now());
        let wanted = sheets_of((Vec2::ZERO, Vec2::splat(1500.0)), 0);
        assert!(wanted.len() > MOST_SHEETS && wanted.len() <= 4 * MOST_SHEETS);
        let mut asked = HashSet::new();
        loop {
            let ask = sheets.ask(&wanted, now, SOON);
            assert!(ask.len() <= MOST_SHEETS && ask.iter().all(|(place, _)| asked.insert(*place)));
            if ask.is_empty() {
                break;
            }
        }
        assert_eq!(asked.len(), wanted.len());
        sheets.learn(SheetNews { place: wanted[0], number: 7, sheet: Arc::default() }, now, true);
        assert_eq!(sheets.ask(&wanted, now + SOON, SOON)[0], (wanted[0], 7));
    }

    #[test]
    fn every_sheet_gets_its_turn_also_when_answers_take_long() {
        let (mut sheets, start) = (Sheets::default(), Instant::now());
        let wanted = sheets_of((Vec2::ZERO, Vec2::splat(3000.0)), 0);
        let rounds = wanted.len().div_ceil(MOST_SHEETS) as u32;
        let trip = Duration::from_millis(200);
        assert!(trip * rounds > 2 * SOON, "the first are due again before the last were asked for");
        let times = 3 * rounds;
        (0..times).for_each(|i| drop(sheets.ask(&wanted, start + trip * i, SOON)));
        let since = start + trip * (times - rounds);
        assert!(wanted.iter().all(|place| sheets.asked[place].0 >= since));
    }

    #[test]
    fn there_are_sheets_for_all_that_is_seen_also_at_the_seam() {
        let seam = Vec2::new(15_990.0, -15_990.0);
        let sizes = [1600.0, 4000.0, 8000.0, 16_000.0, 6e4];
        let at_seam = sizes.into_iter().flat_map(|size| [(seam, size), (-seam, size)]);
        for (middle, size) in [(Vec2::ZERO, 1600.0), (Vec2::splat(9e3), 6e4)].into_iter().chain(at_seam) {
            let seen = (middle - size / 2.0, middle + size / 2.0);
            let area = Drawn::around(seen);
            let sheets = sheets_of(seen, area.level());
            let half = (size / 2.0).min(AROUND as f32 / 2.0 - 1.0);
            for (x, z) in (0..=200).flat_map(|x| (0..=200).map(move |z| (x, z))) {
                let p = middle + (Vec2::new(x as f32, z as f32) / 100.0 - 1.0) * half;
                let cell = (p / area.texel as f32).floor().as_ivec2();
                let cell = cell.map(|v| wrap_cell(v, area.texel));
                assert!(sheets.contains(&SheetPlace::of(area.level(), cell.x, cell.y)), "{p}");
            }
        }
    }

    /// What a client of this world knows.
    fn tell(teller: &mut taiga_sim::news::Teller, client: &mut taiga_sim::client::Seen, sim: &Sim) {
        client.learn(teller.tell(sim, Vec::new(), usize::MAX));
    }

    #[test]
    fn ice_around_a_block_is_known_where_water_was_higher() {
        let mut chunk = Chunk::default();
        let y = WATER_LEVEL - 1;
        chunk.set(0, y, 0, Block::Fence);
        assert_eq!(chunk.water_top(0, 0), WATER_LEVEL);
        let soaked = HashMap::from([((0, 0), (y, Block::Ice))]);
        let loaded = Loaded(HashMap::from([(ChunkPos::new(0, 0), (Arc::new(chunk), soaked))]));
        assert!(loaded.ice(IVec2::ZERO).is_some_and(|ice| ice.thickness == 0.5));
    }

    #[test]
    fn the_map_shows_what_changes() {
        let mut sim = taiga_sim::made::sim(1, 4);
        sim.animals.spawning = false;
        let run = |sim: &mut Sim, seconds: u32| {
            for _ in 0..seconds * 60 {
                sim.heal();
                sim.tick(&Default::default());
            }
        };
        run(&mut sim, 2);
        let (mut teller, mut client) = (Default::default(), taiga_sim::client::Seen::new(4));
        tell(&mut teller, &mut client, &sim);
        let mut sheet = Bit::new(&sim, &client);

        // A basin, and a spot in it that water can only get to by flowing. It crosses chunks' edges.
        let ground = sim.world.land.ground(8, 8);
        let basin = |y: i32| (4..24).flat_map(move |x| (4..12).map(move |z| IVec3::new(x, y, z)));
        // In the middle of its cell of the map.
        let far = IVec3::new(22, ground, 10);
        assert!(!sheet.is_wet(far));
        basin(ground).for_each(|p| sim.world.set(p, Block::Air));
        basin(ground - 1).for_each(|p| sim.world.set(p, Block::Planks));
        run(&mut sim, 1);
        tell(&mut teller, &mut client, &sim);
        sheet.catch_up(&sim, &client);
        let planks = rgb(far::color(Block::Planks));
        assert!(sheet.at(far).distance(planks) < 30.0, "{} isn't like {planks}", sheet.at(far));

        for p in basin(ground).filter(|p| p.x < 16) {
            sim.world.set(p, Block::Water);
        }
        run(&mut sim, 5);
        tell(&mut teller, &mut client, &sim);
        sheet.catch_up(&sim, &client);
        assert!(sheet.is_wet(far), "it's {}", sheet.at(far));

        // Ice comes and goes without any land changing.
        for (block, is_frozen) in [(Block::ThickIce, true), (Block::Water, false)] {
            sim.world.set(far, block);
            assert_eq!(sim.world.at(far), Some(block));
            tell(&mut teller, &mut client, &sim);
            assert!(!sheet.catch_up(&sim, &client));
            assert_eq!(sheet.is_wet(far), !is_frozen, "it's {}", sheet.at(far));
        }

        // Drained, its bottom is seen again.
        basin(ground).for_each(|p| sim.world.set(p, Block::Air));
        run(&mut sim, 5);
        tell(&mut teller, &mut client, &sim);
        sheet.catch_up(&sim, &client);
        assert!(sheet.at(far).distance(planks) < 30.0, "it's {}", sheet.at(far));

        // All of that was only drawn where it is, and it looks as if it was all drawn now.
        let pixels = sheet.pixels.clone();
        let all = sheets_of((Vec2::ZERO, Vec2::splat(64.0)), 0).into_iter();
        let all = all.flat_map(|place| sheet.area.parts_of_sheet(place)).collect();
        sheet.draw(&client, all);
        assert!(sheet.pixels == pixels);
    }

    #[test]
    fn chunks_are_found_on_the_map_wherever_around_the_world_they_are() {
        for texel in [4, 8, 16, 32] {
            let area = Drawn { corner: IVec2::new(-512, 320) * texel, texel, size: SIZE };
            let laps = AROUND / chunk::SIZE;
            for (x, z) in [(0, 25 * texel), (laps, 25 * texel - laps)] {
                let parts: Vec<_> = area.parts_of_chunk(ChunkPos::new(x, z)).collect();
                let inside = (IVec2::new(0, 400 * texel) - area.corner) / texel;
                let has = |part: &Part| part.from.cmple(inside).all() && part.to.cmpgt(inside).all();
                assert!(parts.iter().filter(|part| has(part)).count() == 1, "{texel}");
                assert!(parts.iter().all(|part| part.width() <= 4 && part.height() <= 5));
            }
        }
        let small = Drawn { corner: IVec2::new(-512, 320) * CELL, texel: CELL, size: SIZE };
        assert_eq!(small.parts_of_chunk(ChunkPos::new(0, 700)).count(), 0);
        // The widest shows some of the world twice.
        let whole = Drawn { corner: IVec2::new(-512, -320) * COARSEST, texel: COARSEST, size: SIZE };
        assert_eq!(whole.parts_of_chunk(ChunkPos::new(990, 0)).count(), 2);
    }

    #[test]
    fn dragging_moves_the_land_with_the_cursor() {
        let layout = Layout::new(WINDOW);
        let mut map = Map::new(Vec3::ZERO, Vec2::new(100.0, 100.0), Settings::default());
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
        assert!(at_edge(size, Vec2::new(-8000.0, 5100.0)).unwrap().y < 600.0 - hud::VITALS_AND_BEDS.y);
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
            let is_over_vitals = edge.x < hud::VITALS_AND_BEDS.x && top.y + LETTER > size.y - hud::VITALS_AND_BEDS.y;
            assert!(!is_over_vitals, "{edge} {top}");
        }
    }

    #[test]
    fn what_is_drawn_covers_what_is_seen() {
        for window in [(1280, 720), (1600, 900), (560, 400), (1119, 799), (3840, 2160), (800, 1200)] {
            let layout = Layout::new(window);
            let mut map = Map::new(Vec3::new(-3000.3, 60.0, 77.7), Vec2::ZERO, Settings::default());
            for zoom in 0..=ZOOMS.len() {
                map.zoom = zoom;
                let seen = map.seen(&layout);
                assert!(Drawn::around(seen).shows(seen), "{window:?} {zoom}");
            }
        }
    }
}
