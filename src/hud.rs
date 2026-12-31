//! What's drawn over the world: how the player is doing, what they carry, and the inventory.

use crate::book::{self, Book};
use crate::chat::Chat;
use crate::clicks::Clicks;
use crate::command::Command;
use crate::feats;
use crate::figure;
use crate::map::{self, Map};
use crate::menu::{Menu, Page};
use crate::mesh::{self, FACES};
use crate::models::Model;
use crate::perspective::Viewpoint;
use crate::signs::Writing;
use crate::textures;
use crate::viewer::{self, Side, Viewer};
use glam::{IVec2, IVec3, Mat3, Mat4, Vec2, Vec3, Vec4};
use taiga_sim::character::LONGEST_NAME;
use taiga_sim::climate::year_and_day;
use taiga_sim::food::{Batch, Stored};
use taiga_sim::litter::{GRID, Litter};
use taiga_sim::shape::Part;
use taiga_sim::{
    ALL_SLOTS, ARMOR, Block, CHEST_FROM, CHEST_SLOTS, CLOTHES, CLOTHES_FROM, Character, HOTBAR, Inventory, Item, Metal,
    OFF_HAND, ON_CURSOR, Point, SLOTS, Season, Sim,
};

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    /// In clip space. The depth only matters for `OUTLINE`.
    pos: [f32; 3],
    /// Texture u and v (0 to 16), texture layer, and whether there is a texture, or else `OUTLINE`, `MAP` or `SHAPE`.
    tex: [u8; 4],
    pub color: [u8; 4],
}

/// Marks what's an outline, behind something, and what shows the land on the map.
pub const OUTLINE: u8 = 2;
pub const MAP: u8 = 3;
/// Marks what's only the shape of its texture, in one color.
pub const SHAPE: u8 = 4;

/// What the player has open.
pub enum Screen {
    Playing,
    /// Time stands still, unless there are others: see `Client::can_pause`.
    Menu(Menu),
    Inventory(Open),
    Map(Map),
    Feats(feats::Page),
    Naming(Naming),
    Writing(Writing),
    Command(Command),
    /// What's being typed to say to everyone.
    Chat(String),
}

/// What a tame animal is about to be called.
#[derive(Default)]
pub struct Naming {
    /// The `tag` of that.
    pub animal: u32,
    pub name: String,
}

impl Naming {
    /// Of the animal that's looked at, if the button would name it. It starts with what that's called now.
    pub fn of(sim: &Sim) -> Option<Self> {
        let tag = sim.to_name()?;
        let animal = sim.animals.all.iter().find(|a| a.tag() == tag)?;
        Some(Self { animal: tag, name: sim.name_of(animal).unwrap_or_default().into() })
    }

    fn paint(&self, ui: &mut Painter) {
        let size = Vec2::new(LONGEST_NAME as f32 * LETTER + 9.0, 18.0);
        // Under the crosshair, so that the animal can still be seen.
        let at = Vec2::new((ui.size.x - size.x) / 2.0, ui.size.y / 2.0 + 24.0).round();
        ui.boxed(at - 1.0, size + 2.0, None, GRAY);
        let [r, g, b, _] = PANEL;
        ui.boxed(at, size, None, [r, g, b, 255]);
        text_field(ui, at + Vec2::new(4.0, 5.0), "Name", &self.name);
    }
}

/// What's being typed, and where the next letter goes. Until there's one, it says what it's for.
pub fn text_field(ui: &mut Painter, at: Vec2, what: &str, typed: &str) {
    if typed.is_empty() {
        ui.text(at.x + 4.0, at.y, what, GRAY);
    }
    ui.text(at.x, at.y, typed, WHITE);
    let end = at.x + typed.chars().count() as f32 * LETTER;
    ui.rect(end, at.y - 1.0, 1.0, LETTER + 2.0, WHITE);
}

impl Screen {
    /// Whether the player is in the world, rather than its being only the view behind this.
    pub fn is_in_world(&self) -> bool {
        !matches!(self, Screen::Menu(menu) if !matches!(menu.page(), Page::Paused | Page::Settings { paused: true } | Page::Controls { paused: true } | Page::Character { paused: true }))
    }
}

/// The open inventory.
#[derive(Default)]
pub struct Open {
    pub book: Book,
    /// In pixels.
    pub cursor: Vec2,
    /// Whether it was moved since the search was last typed into, or something in it was erased.
    pub has_pointed: bool,
    pub clicks: Clicks,
    /// Whether it's open because of a chest, as in `Sim::open_chest`, which is there instead of the recipe book.
    pub chest: bool,
    /// Over all of it, if it's open.
    pub viewer: Viewer,
}

impl Open {
    pub fn move_cursor(&mut self, to: Vec2) {
        self.cursor = to;
        self.has_pointed = !self.book.search.is_empty();
    }

    /// Returns whether it's something that can be typed into the search.
    pub fn type_in(&mut self, text: &str) -> bool {
        self.has_pointed = false;
        self.book.type_in(text)
    }

    pub fn erase(&mut self) {
        self.has_pointed = false;
        self.book.erase();
    }

    /// Whether a key that looks things up does so while the search is typed into: only for who has pointed at something since
    /// they last typed or erased one, and if there's something to show. Otherwise it's a letter like any other.
    pub fn looks_up_from_search(&self, inventory: &Inventory, layout: &Layout, side: Side) -> bool {
        let has_answer = |item| viewer::shows(item, side);
        self.has_pointed && self.pointed_at(inventory, layout).is_some_and(has_answer)
    }

    /// The item in a slot or in the recipe book that's pointed at, unless something is being moved.
    fn pointed_at(&self, inventory: &Inventory, layout: &Layout) -> Option<Item> {
        let in_slot = || layout.slot_at(self.cursor).and_then(|i| inventory.at(i)).map(|slot| slot.0);
        let in_book = || match self.book.at(layout, self.cursor).filter(|_| !layout.chest)? {
            book::Spot::Entry(entry) => Some(entry.makes().0),
            _ => None,
        };
        in_slot().or_else(in_book).filter(|_| inventory.on_cursor().is_none())
    }

    /// Look up what's pointed at: in the viewer, a slot, or the recipe book. In the viewer, if that's nothing, it's the other side
    /// of what's shown already.
    pub fn look_up(&mut self, inventory: &Inventory, layout: &Layout, side: Side) {
        if self.viewer.is_open() {
            match self.viewer.item_at(inventory, layout, self.cursor) {
                Some(item) => self.viewer.open(item, side),
                None => self.viewer.turn(side),
            };
        } else if let Some(item) = self.pointed_at(inventory, layout) {
            self.viewer.open(item, side);
        }
    }

    /// Click on the open viewer: look up how to get something, or with the right button, what it's for.
    pub fn click_viewer(&mut self, inventory: &Inventory, layout: &Layout, right: bool) {
        match self.viewer.click(inventory, layout, self.cursor) {
            Some(viewer::Spot::Back) => self.viewer.back(),
            Some(spot) => {
                if let Some(item) = spot.item() {
                    self.viewer.open(item, if right { Side::Uses } else { Side::Ways });
                }
            }
            None => {}
        }
    }

    /// Click on the recipe book. Returns which of `RECIPES` to make, if it's one. Anything else that's in it is looked up.
    pub fn click_book(&mut self, layout: &Layout) -> Option<usize> {
        match self.book.click(layout, self.cursor)? {
            book::Entry::Recipe(i) => Some(i),
            entry => {
                self.viewer.open(entry.makes().0, Side::Ways);
                None
            }
        }
    }
}

pub type Color = [u8; 4];
pub const WHITE: Color = [240, 240, 235, 255];
pub const GRAY: Color = [150, 150, 150, 255];
pub const YELLOW: Color = [255, 214, 110, 255];
pub const RED: Color = [240, 90, 75, 255];
pub const ORANGE: Color = [240, 160, 70, 255];
pub const GREEN: Color = [130, 190, 90, 255];
pub const SHADE: Color = [10, 14, 18, 165];

/// How long it takes a sleeper's eyes to fall shut, in seconds of the game, which go by fast.
const SHUT: f32 = 24.0;

/// How long being hurt shows, in seconds.
const PAIN: f32 = 0.6;

pub const LETTER: f32 = 8.0;

/// How far in front of the eye things have to be to have a place on the screen, in blocks.
const NEAREST: f32 = 0.01;
/// The outline of what the crosshair is on.
const EDGE: Color = [0, 0, 0, 150];

/// Draws in units of `scale` pixels, from the top left.
pub struct Painter {
    pub out: Vec<Vertex>,
    pub size: Vec2,
}

/// The smallest window that everything fits in, in units.
pub const SMALLEST: (u32, u32) = (560, 400);

/// Pixels to a unit, in a window of this size.
pub fn scale((width, height): (u32, u32)) -> f32 {
    (height / SMALLEST.1).min(width / SMALLEST.0).max(1) as f32
}

impl Painter {
    pub fn new(window: (u32, u32)) -> Self {
        Self { out: Vec::new(), size: Layout::new(window).size }
    }

    /// Corners in order around it.
    pub fn quad(&mut self, corners: [Vec2; 4], layer: Option<u16>, color: Color) {
        let uvs = [[0, 16], [16, 16], [16, 0], [0, 0]];
        self.out.extend((0..4).map(|i| {
            let p = corners[i] / self.size * 2.0 - 1.0;
            let [u, v] = uvs[i];
            let [u, v, shown] = textures::corner([u, v], layer.unwrap_or(0));
            Vertex { pos: [p.x, -p.y, 0.0], tex: [u, v, shown, layer.is_some().into()], color }
        }));
    }

    pub fn boxed(&mut self, at: Vec2, size: Vec2, layer: Option<u16>, color: Color) {
        let (a, b) = (at, at + size);
        self.quad([Vec2::new(a.x, b.y), b, Vec2::new(b.x, a.y), a], layer, color);
    }

    /// The land on the map, which the renderer has.
    pub fn land(&mut self, at: Vec2, size: Vec2) {
        self.boxed(at, size, Some(0), WHITE);
        let first = self.out.len() - 4;
        self.out[first..].iter_mut().for_each(|vertex| vertex.tex[3] = MAP);
    }

    /// An item, seen at an angle, in a square.
    pub fn item(&mut self, at: Vec2, size: f32, item: Item, [r, g, b]: [u8; 3]) {
        let model = Model::of(item);
        let turn = |x: f32, y: f32| Mat3::from_rotation_x(x.to_radians()) * Mat3::from_rotation_y(y.to_radians());
        // Blocks from a corner, and higher up.
        let (turn, scale) = if model.is_flat { (turn(8.0, -24.0), 1.0) } else { (turn(30.0, 45.0), 0.7) };
        self.solid(&model.faces, at + size / 2.0, turn, size * scale / model.longest, [r, g, b]);
    }

    /// Faces of something, turned, with its middle here.
    pub fn solid(&mut self, faces: &[mesh::Vertex], middle: Vec2, turn: Mat3, scale: f32, [r, g, b]: [u8; 3]) {
        let mut faces: Vec<_> = faces
            .chunks_exact(4)
            .map(|face| (face, std::array::from_fn(|i| turn * Vec3::from(face[i].pos))))
            .filter(|(_, p): &(_, [Vec3; 4])| (p[1] - p[0]).cross(p[2] - p[0]).z > 0.0)
            .collect();
        // Farthest first, so that nearer ones go on top.
        let depth = |p: &[Vec3; 4]| p.iter().map(|p| p.z).sum::<f32>();
        faces.sort_by(|a, b| depth(&a.1).total_cmp(&depth(&b.1)));
        for (face, corners) in faces {
            self.out.extend(face.iter().zip(corners).map(|(vertex, p)| {
                let on_screen = middle + Vec2::new(p.x, -p.y) * scale;
                let pos = on_screen / self.size * 2.0 - 1.0;
                let [u, v, layer, light] = vertex.tex;
                let [r, g, b] = [r, g, b].map(|c| (u32::from(c) * u32::from(light) / 255) as u8);
                Vertex { pos: [pos.x, -pos.y, 0.0], tex: [u, v, layer, 1], color: [r, g, b, 255] }
            }));
        }
    }

    /// A player, turned this far around, with their middle here, and a block this big.
    pub fn figure(&mut self, character: &Character, worn: &Inventory, middle: Vec2, around: f32, scale: f32) {
        let turn = Mat3::from_rotation_x(0.15) * Mat3::from_rotation_y(around);
        self.solid(&figure::faces(character, worn), middle, turn, scale, [255; 3]);
        // On top of all else, so not through the back of the head.
        if around.cos() > 0.0 {
            self.solid(&figure::eyes(), middle, turn, scale, [255; 3]);
        }
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Color) {
        self.boxed(Vec2::new(x, y), Vec2::new(w, h), None, color);
    }

    /// Hidden by what's in front of it, by the depth of its ends.
    fn line(&mut self, [a, b]: [Vec2; 2], depths: [f32; 2], width: f32, color: Color) {
        let side = (b - a).perp().normalize_or_zero() * width / 2.0;
        self.quad([a - side, b - side, b + side, a + side], None, color);
        let [a, b] = depths;
        let first = self.out.len() - 4;
        for (vertex, depth) in self.out[first..].iter_mut().zip([a, b, b, a]) {
            vertex.tex[3] = OUTLINE;
            vertex.pos[2] = depth;
        }
    }

    pub fn text(&mut self, x: f32, y: f32, text: &str, color: Color) {
        self.big_text(x, y, 1.0, text, color);
    }

    /// With letters this many times the size.
    pub fn big_text(&mut self, x: f32, y: f32, size: f32, text: &str, color: Color) {
        for (i, c) in text.chars().enumerate() {
            for [from, row, length] in strokes(c) {
                self.rect(x + (i as f32 * LETTER + from) * size, y + row * size, length * size, size, color);
            }
        }
    }

    pub fn centered(&mut self, y: f32, text: &str, color: Color) {
        let width = text.chars().count() as f32 * LETTER;
        let x = ((self.size.x - width) / 2.0).round();
        self.rect(x - 4.0, y - 3.0, width + 8.0, LETTER + 6.0, SHADE);
        self.text(x, y, text, color);
    }
}

/// Text in lines of up to so many letters.
pub fn wrapped(text: &str, letters: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        match lines.last_mut().filter(|line| line.chars().count() + 1 + word.chars().count() <= letters) {
            Some(line) => {
                line.push(' ');
                line.push_str(word);
            }
            None => lines.push(word.into()),
        }
    }
    lines
}

/// The pixels of a letter, of which those in a row are one: how far right and down that begins, and how long it is.
pub fn strokes(c: char) -> Vec<[f32; 3]> {
    let code = c as usize;
    let rows = match code {
        0..0x80 => font8x8::legacy::BASIC_LEGACY[code],
        0xA0..0x100 => font8x8::legacy::LATIN_LEGACY[code - 0xA0],
        _ => return Vec::new(),
    };
    let mut strokes = Vec::new();
    for (row, bits) in rows.into_iter().enumerate() {
        let mut from = 0;
        while from < 8 {
            let length = (bits >> from).trailing_ones() as usize;
            if length > 0 {
                strokes.push([from as f32, row as f32, length as f32]);
            }
            from += length.max(1);
        }
    }
    strokes
}

/// `named` is what other players are called and where that goes, `told` is what's told about what's looked at, and `chat` is
/// what was said.
pub fn paint(
    sim: &Sim,
    screen: &Screen,
    size: (u32, u32),
    view_proj: &Mat4,
    from: &Viewpoint,
    named: &[(Vec3, String)],
    told: Option<String>,
    chat: &Chat,
) -> Vec<Vertex> {
    let layout = Layout { chest: sim.open_chest.is_some(), ..Layout::new(size) };
    let mut ui = Painter::new(size);
    if let Screen::Menu(menu) = screen
        && !screen.is_in_world()
    {
        menu.paint(&mut ui);
        return ui.out;
    }
    let open = if let Screen::Inventory(open) = screen { Some(open) } else { None };
    let is_up = sim.sleep.is_none() && sim.is_up();
    let is_aiming = is_up && matches!(screen, Screen::Playing);
    if sim.sleep.is_none() {
        names(&mut ui, view_proj, named);
    }
    if let Some(sleep) = &sim.sleep {
        // Their eyes fall shut, almost.
        let shut = (sleep.time / SHUT).min(1.0);
        ui.rect(0.0, 0.0, ui.size.x, ui.size.y, [4, 5, 10, (shut * 215.0) as u8]);
    } else if is_aiming {
        aim(&mut ui, sim, view_proj, from);
        if from.is_aimed()
            && let Some(text) = told.or_else(|| sim.boat_lacks())
        {
            beside_crosshair(&mut ui, &text);
        }
    }
    if let Screen::Map(map) = screen {
        map::paint(&mut ui, sim, &layout, map);
    }
    let pain = (1.0 - sim.since_hurt / PAIN).max(0.0);
    if pain > 0.0 && sim.death.is_none() {
        red_edges(&mut ui, pain);
    }
    // With what's being dragged where it would go.
    let moved = open.map(|open| {
        let now = sim.inventory_and_chest();
        open.clicks.preview(&now).unwrap_or(now)
    });
    let seen = moved.as_ref().unwrap_or(&sim.inventory);
    let has_body = !sim.player.is_spectating();
    // That's about as big as the smallest screen, and needs all of it.
    let is_covered = matches!(screen, Screen::Feats(_));
    if has_body && !is_covered {
        vitals(&mut ui, sim, pain);
        pelts_and_armor(&mut ui, sim);
    }
    // The inventory's clothes go there.
    if open.is_none()
        && !is_covered
        && let Some(text) = players_in_bed(sim.in_bed())
    {
        let bottom = ui.size.y - if has_body { VITALS.y } else { 6.0 };
        ui.rect(6.0, bottom - 18.0, text.chars().count() as f32 * LETTER + 10.0, 18.0, SHADE);
        ui.text(11.0, bottom - 13.0, &text, WHITE);
    }
    if !is_covered {
        time_and_air(&mut ui, sim);
    }
    let stored = sim.stored_in_reach().filter(|_| is_aiming);
    if has_body && !is_covered && !matches!(screen, Screen::Map(_)) {
        hotbar(&mut ui, seen, &layout, open, stored.is_none());
    }
    if let Some((block, stored)) = stored {
        describe_stored(&mut ui, &layout, block, stored);
    }
    let middle = (ui.size.y / 2.0).round();
    if let Some(death) = sim.died_of()
        && !matches!(screen, Screen::Menu(_))
    {
        ui.rect(0.0, 0.0, ui.size.x, ui.size.y, [60, 0, 0, 110]);
        ui.centered(middle - 20.0, &death, WHITE);
        match sim.out_for {
            0 => ui.centered(middle, "Enter: start again", GRAY),
            seconds => ui.centered(middle, &countdown(seconds), WHITE),
        }
    } else if sim.won && !matches!(screen, Screen::Menu(_)) {
        ui.rect(0.0, 0.0, ui.size.x, ui.size.y, [20, 34, 24, 120]);
        ui.centered(middle - 20.0, "You made it through the winter.", YELLOW);
        ui.centered(middle, "Enter: keep playing", GRAY);
    }
    match screen {
        // What's open would cover it, or be covered.
        Screen::Map(_) => {}
        Screen::Feats(page) => page.paint(&mut ui, &layout),
        Screen::Playing => chat.paint(&mut ui, None),
        Screen::Chat(typed) => chat.paint(&mut ui, Some(typed)),
        Screen::Naming(naming) => naming.paint(&mut ui),
        Screen::Writing(writing) => writing.paint(&mut ui),
        Screen::Command(command) => command.paint(&mut ui),
        Screen::Menu(menu) => menu.paint(&mut ui),
        Screen::Inventory(open) => inventory(&mut ui, sim, seen, &layout, open),
    }
    ui.out
}

/// Who the night waits for: how many are in bed, of how many who are up. Only once someone is, and not for one alone.
fn players_in_bed((in_bed, all): (usize, usize)) -> Option<String> {
    (in_bed > 0 && all > 1).then(|| format!("{in_bed}/{all} players in bed"))
}

/// How far what's behind a name reaches out over and under it.
const NAME_PAD: f32 = 2.0;
/// How far up from where it goes a name reaches, with that, and how far down.
pub const NAME_REACHES: (f32, f32) = (LETTER + NAME_PAD, NAME_PAD);

/// Each in the middle over whoever has it.
fn names(ui: &mut Painter, view_proj: &Mat4, named: &[(Vec3, String)]) {
    for (at, name) in named {
        let Some((at, _)) = on_screen(view_proj, ui.size, *at) else { continue };
        let width = name.chars().count() as f32 * LETTER;
        let corner = (at - Vec2::new(width / 2.0, LETTER)).round();
        ui.rect(corner.x - 3.0, corner.y - NAME_PAD, width + 6.0, LETTER + 2.0 * NAME_PAD, [10, 14, 18, 110]);
        ui.text(corner.x, corner.y, name, WHITE);
    }
}

/// Where a point of the world is on a screen of this size, and how deep. Behind the eye, it's nowhere.
fn on_screen(view_proj: &Mat4, size: Vec2, p: Vec3) -> Option<(Vec2, f32)> {
    let p = *view_proj * p.extend(1.0);
    (p.w > NEAREST).then(|| flattened(p, size))
}

/// The same for one in clip space that's in front of the eye.
fn flattened(p: Vec4, size: Vec2) -> (Vec2, f32) {
    (Vec2::new(p.x / p.w + 1.0, 1.0 - p.y / p.w) / 2.0 * size, p.z / p.w)
}

/// Like `9:59`.
fn countdown(seconds: u32) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// The crosshair, and an outline of what it's on. Seen from the front, the player looks at something else than the middle.
fn aim(ui: &mut Painter, sim: &Sim, view_proj: &Mat4, from: &Viewpoint) {
    let middle = (ui.size / 2.0).floor();
    if sim.victim_in_reach().is_some() {
        // They would be hit, rather than what's behind them.
        if !from.is_aimed() {
            return;
        }
        ui.rect(middle.x - 5.0, middle.y - 1.0, 11.0, 3.0, RED);
        ui.rect(middle.x - 1.0, middle.y - 5.0, 3.0, 11.0, RED);
    } else if let Some(target) = sim.target() {
        let eye = from.eye;
        if let Some(litter) = Litter::at(&sim.world, target.pos) {
            outline_litter(ui, eye, litter, view_proj);
        }
        let is_boxy = |b: Block| {
            !b.is_campfire() && b.torch().is_none() && (!b.is_plant() || b.is_litter() || b.is_nest() || b.is_hive())
        };
        if sim.world.at(target.pos).is_some_and(|b| b == Block::Rug || b.is_animal_bed() || b.rails().is_some()) {
            // Not each of its rows, boards or steps.
            let whole = sim.world.shape(target.pos).into_iter().reduce(Part::around);
            whole.into_iter().for_each(|part| outline(ui, eye, part, view_proj));
        } else if !sim.world.at(target.pos).is_some_and(is_boxy) {
            outline_drawn(ui, eye, &mesh::of_block(&sim.world, target.pos), view_proj);
        } else {
            for part in sim.world.shape(target.pos) {
                outline(ui, eye, part, view_proj);
            }
        }
    }
    if !from.is_aimed() {
        return;
    }
    ui.rect(middle.x - 4.0, middle.y, 9.0, 1.0, WHITE);
    ui.rect(middle.x, middle.y - 4.0, 1.0, 9.0, WHITE);
    if let Some(tool) = sim.hands.needs {
        // Its picture.
        let at = middle + Vec2::new(-7.0, 10.0);
        ui.boxed(at, Vec2::splat(16.0), Some(textures::icon(tool)), [255, 255, 255, 150]);
    }
}

/// Something about what the crosshair is on.
fn beside_crosshair(ui: &mut Painter, text: &str) {
    let at = (ui.size / 2.0).floor() + Vec2::new(14.0, -4.0);
    ui.boxed(at - 4.0, Vec2::new(text.chars().count() as f32 * LETTER + 8.0, LETTER + 8.0), None, SHADE);
    ui.text(at.x, at.y, text, WHITE);
}

/// The edges of a part of a block that face the eye.
fn outline(ui: &mut Painter, eye: Point, part: Part, view_proj: &Mat4) {
    let (center, half) = ((part.min + part.max) / 2.0, (part.max - part.min) / 2.0 + 0.002);
    for (out, right, up, _) in FACES {
        let face = center + out.as_vec3() * half;
        if (eye - face.into()).dot(out.as_vec3()) <= 0.0 {
            continue;
        }
        let corners = [(-1, -1), (1, -1), (1, 1), (-1, 1)].map(|(r, u)| face + (right * r + up * u).as_vec3() * half);
        for i in 0..4 {
            edge(ui, corners[i], corners[(i + 1) % 4], EDGE, view_proj);
        }
    }
}

/// The outline of whatever is drawn, which needn't be like a box at all.
fn outline_drawn(ui: &mut Painter, eye: Point, faces: &[mesh::Vertex], view_proj: &Mat4) {
    let mut edges: Vec<[Vec3; 2]> = Vec::new();
    for face in faces.chunks_exact(4) {
        let [start, right, up] = [0, 1, 3].map(|i| Vec3::from(face[i].pos));
        let (right, up) = (right - start, up - start);
        if (eye - start.into()).dot(right.cross(up)) > 0.0 {
            edges.extend(picture_edges(face).into_iter().map(|e| e.map(|p| start + right * p.x + up * p.y)));
        }
    }
    let is_same = |a: &[Vec3; 2], b: &[Vec3; 2]| {
        let near = |a: Vec3, b: Vec3| a.distance_squared(b) < 1e-6;
        (near(a[0], b[0]) && near(a[1], b[1])) || (near(a[0], b[1]) && near(a[1], b[0]))
    };
    for e in &edges {
        // Between two faces that are both seen, there's no outline.
        if edges.iter().filter(|other| is_same(e, other)).count() == 1 {
            edge(ui, e[0], e[1], EDGE, view_proj);
        }
    }
}

/// The lines around what's filled of a face's picture, without the holes in it: how far right and up, 0 to 1.
fn picture_edges(face: &[mesh::Vertex]) -> Vec<[Vec2; 2]> {
    let corner = |i: usize| textures::from_corner([face[i].tex[0], face[i].tex[1], face[i].tex[2]]);
    let layer = corner(0).1;
    let [start, right, up] = [0, 1, 3].map(|i| Vec2::from(corner(i).0.map(f32::from)));
    let (right, up) = (right - start, up - start);
    let (wide, high) = (right.length().round() as i32, up.length().round() as i32);
    let size = IVec2::new(wide, high);
    let inside = |p: IVec2| p.cmpge(IVec2::ZERO).all() && p.cmplt(size).all();
    let is_filled = |p: IVec2| {
        let at = (p.as_vec2() + 0.5) / size.as_vec2();
        let texel = start + right * at.x + up * at.y;
        inside(p) && textures::is_seen(layer, texel.x as i32, texel.y as i32)
    };
    // What's empty and connected to what's around the picture.
    let mut outside = vec![false; ((wide + 2) * (high + 2)) as usize];
    let index = |p: IVec2| ((p.y + 1) * (wide + 2) + p.x + 1) as usize;
    let mut reached = vec![IVec2::NEG_ONE];
    while let Some(p) = reached.pop() {
        let around = p.cmpge(IVec2::NEG_ONE).all() && p.cmple(size).all();
        if around && !is_filled(p) && !std::mem::replace(&mut outside[index(p)], true) {
            reached.extend([IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y].map(|side| p + side));
        }
    }
    let mut edges = Vec::new();
    for side in [IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y] {
        let along = IVec2::ONE - side.abs();
        let is_edge = |p: IVec2| is_filled(p) && outside[index(p + side)];
        for p in (0..wide * high).map(|i| IVec2::new(i % wide, i / wide)) {
            // Those in a row are one.
            if is_edge(p) && !is_edge(p - along) {
                let length = (1..).find(|&i| !is_edge(p + along * i)).unwrap_or(1);
                let from = p + side.max(IVec2::ZERO);
                edges.push([from, from + along * length].map(|p| p.as_vec2() / size.as_vec2()));
            }
        }
    }
    edges
}

/// The outline of each scattered piece, as seen from the eye.
fn outline_litter(ui: &mut Painter, eye: Point, litter: Litter, view_proj: &Mat4) {
    let place = |p: Vec3| litter.corner() + p / GRID as f32;
    let filled = |cell: IVec3| litter.piece_in(cell).is_some();
    let cells = (0..GRID.pow(3)).map(|i| IVec3::new(i % GRID, i / GRID % GRID, i / GRID / GRID));
    for cell in cells.filter(|&c| filled(c)) {
        let center = cell.as_vec3() + 0.5;
        let faces_eye = |out: IVec3| (eye - place(center + out.as_vec3() * 0.5).into()).dot(out.as_vec3()) > 0.0;
        for (out, right, up, _) in FACES {
            if filled(cell + out) || !faces_eye(out) {
                continue;
            }
            for (side, along) in [(right, up), (-right, up), (up, right), (-up, right)] {
                // Only where the surface turns away from the eye.
                if filled(cell + side) || filled(cell + side + out) || faces_eye(side) {
                    continue;
                }
                let middle = center + (out + side).as_vec3() * 0.502;
                let to_eye = eye - place(middle).into();
                if litter.is_hit(place(middle), to_eye.normalize_or_zero(), to_eye.length()) {
                    continue;
                }
                let half = along.as_vec3() * 0.5;
                edge(ui, place(middle - half), place(middle + half), EDGE, view_proj);
            }
        }
    }
}

/// A line between two points in the world: as much of it as is in front of the eye.
pub fn edge(ui: &mut Painter, a: Vec3, b: Vec3, color: Color, view_proj: &Mat4) {
    let Some([a, b]) = in_front([a, b].map(|p| *view_proj * p.extend(1.0))) else { return };
    let [(a, depth_a), (b, depth_b)] = [a, b].map(|p| flattened(p, ui.size));
    ui.line([a, b], [depth_a, depth_b], 1.0, color);
}

/// The part of a line in clip space that isn't behind the eye, nor right at it, if there's any.
fn in_front([a, b]: [Vec4; 2]) -> Option<[Vec4; 2]> {
    if a.w.max(b.w) <= NEAREST {
        return None;
    }
    let cut = |p: Vec4, other: Vec4| {
        if p.w >= NEAREST { p } else { p.lerp(other, (NEAREST - p.w) / (other.w - p.w)) }
    };
    Some([cut(a, b), cut(b, a)])
}

/// The edges of the screen turn red when the player is hurt, 0 to 1. The middle stays clear.
fn red_edges(ui: &mut Painter, pain: f32) {
    let (size, deep) = (ui.size, ui.size.y * 0.16);
    let outer = [Vec2::ZERO, Vec2::new(size.x, 0.0), size, Vec2::new(0.0, size.y)];
    let inner = outer.map(|p| p.clamp(Vec2::splat(deep), size - deep));
    for i in 0..4 {
        let next = (i + 1) % 4;
        ui.quad([outer[i], outer[next], inner[next], inner[i]], None, [150, 0, 0, (pain * 100.0) as u8]);
        let first = ui.out.len() - 2;
        ui.out[first..].iter_mut().for_each(|vertex| vertex.color[3] = 0);
    }
}

/// How far right and up the vitals, the pelts and the armor reach, with a gap, from the bottom left.
pub const VITALS: Vec2 = Vec2::new(148.0, 100.0);
/// The same with who's in bed above those, for up to 99 players. The map always keeps clear of it, so that nothing on it
/// jumps as someone goes to bed.
pub const VITALS_AND_BEDS: Vec2 = Vec2::new(184.0, VITALS.y + 22.0);
/// How far down the time reaches, with a gap.
pub const TIME: f32 = 41.0;

/// How much the player's clothes insulate: a row of pelts above the vitals, which the best clothes fill. Above those,
/// how much their armor helps: a row of it, which the best armor fills.
fn pelts_and_armor(ui: &mut Painter, sim: &Sim) {
    let inventory = &sim.inventory;
    // Always iron's picture, whatever metal is worn.
    pips(ui, ui.size.y - 96.0, Item::Armor(Metal::Iron), inventory.protection());
    pips(ui, ui.size.y - 80.0, Item::Leather, inventory.insulation());
}

/// A row of nine pictures of an item, of which this much is filled, 0 to 1.
fn pips(ui: &mut Painter, top: f32, item: Item, filled: f32) {
    let count = 9;
    let filled = filled * count as f32;
    ui.rect(6.0, top, 136.0, 16.0, SHADE);
    for i in 0..count {
        let at = Vec2::new(11.0 + i as f32 * 14.0, top + 2.0);
        pip(ui, at, item, 16, SHAPE, [72, 77, 82, 255]);
        // In whole pixels of the picture, which has 8.
        let part = ((filled - i as f32).clamp(0.0, 1.0) * 8.0).round() as u8 * 2;
        pip(ui, at, item, part, 1, WHITE);
    }
}

/// The left of an item's picture, of 16 parts.
fn pip(ui: &mut Painter, at: Vec2, item: Item, parts: u8, kind: u8, color: Color) {
    let size = 12.0;
    let layer = textures::icon(item);
    ui.boxed(at, Vec2::new(size * f32::from(parts) / 16.0, size), Some(layer), color);
    let first = ui.out.len() - 4;
    for vertex in &mut ui.out[first..] {
        let [u, v, low, _] = vertex.tex;
        let ([u, v], layer) = textures::from_corner([u, v, low]);
        let [u, v, low] = textures::corner([u.min(parts), v], layer);
        vertex.tex = [u, v, low, kind];
    }
}

fn vitals(ui: &mut Painter, sim: &Sim, pain: f32) {
    let v = sim.vitals;
    let bars = [("Health", v.health, RED), ("Warmth", v.warmth, ORANGE), ("Food", v.food, GREEN)];
    let top = ui.size.y - 59.0;
    ui.rect(6.0, top - 5.0, 136.0, 58.0, SHADE);
    for (i, (name, value, color)) in bars.into_iter().enumerate() {
        let y = top + i as f32 * 13.0;
        ui.text(11.0, y, name, if value < 25.0 { RED } else { WHITE });
        ui.rect(66.0, y, 70.0, 8.0, [0, 0, 0, 160]);
        ui.rect(66.0, y, (70.0 * value / 100.0).ceil(), 8.0, color);
    }
    // Health flashes when it's lost.
    ui.rect(66.0, top, (70.0 * v.health / 100.0).ceil(), 8.0, [255, 255, 255, (pain * 200.0) as u8]);
    weight(ui, sim, top + bars.len() as f32 * 13.0);
}

/// How much the player carries. Left of a notch is what they don't notice. Right of it is the speed they lose, so it's
/// never quite full.
fn weight(ui: &mut Painter, sim: &Sim, y: f32) {
    let (left, notch, width) = (66.0, 20.0, 70.0);
    let slows = sim.slows();
    let color = match slows {
        s if s >= 0.5 => RED,
        s if s > 0.0 => YELLOW,
        _ => GRAY,
    };
    ui.text(11.0, y, "Weight", if slows >= 0.5 { RED } else { WHITE });
    ui.rect(left, y, width, 8.0, [0, 0, 0, 160]);
    let filled = notch * sim.inventory.unnoticed() + (width - notch) * slows;
    ui.rect(left, y, filled.ceil().min(width), 8.0, color);
    ui.rect(left + notch, y - 1.0, 1.0, 10.0, WHITE);
}

/// The season and the day, the time of day, and how warm the air around the player is, in the top right corner.
fn time_and_air(ui: &mut Painter, sim: &Sim) {
    // To ten minutes, which take a few seconds: single ones would flicker by.
    let tens = (sim.hour() * 6.0) as u32 % (24 * 6);
    // A whole number, so that it's never -0.
    let time = format!("{:02}:{}0  {}°C", tens / 6, tens % 6, sim.air().round() as i32);
    let season = match sim.season() {
        Season::LateSummer => "Late summer",
        Season::Autumn => "Autumn",
        Season::Winter => "Winter",
        Season::Spring => "Spring",
    };
    let (year, day) = year_and_day(sim.day());
    let lines = [format!("{season}  Year {year}, day {day}"), time];
    let width = |line: &String| line.chars().count() as f32 * LETTER;
    let widest = lines.iter().map(width).fold(0.0, f32::max);
    ui.rect(ui.size.x - widest - 16.0, 6.0, widest + 10.0, 31.0, SHADE);
    for (i, line) in lines.iter().enumerate() {
        ui.text(ui.size.x - width(line) - 11.0, 11.0 + i as f32 * 13.0, line, WHITE);
    }
}

/// A slot and the gap after it.
pub const SLOT: f32 = 26.0;
pub const PANEL: Color = [14, 18, 22, 252];
pub const CELL: Color = [34, 38, 43, 255];
/// What's pointed at.
pub const POINTED_AT: Color = [70, 80, 60, 255];
/// How far the panel of clothes sticks out below them.
const CLOTHES_EDGE: f32 = 6.0;
/// How far the panel of slots above the hotbar sticks out over them.
pub const PANEL_TOP: f32 = 18.0;

/// Where things are, in a window of some size.
pub struct Layout {
    /// Pixels per unit.
    pub scale: f32,
    pub size: Vec2,
    /// Whether a chest is open.
    pub chest: bool,
}

impl Layout {
    pub fn new(window: (u32, u32)) -> Self {
        let scale = scale(window);
        Self { scale, size: Vec2::new(window.0 as f32, window.1 as f32) / scale, chest: false }
    }

    /// The top left of a slot: the off-hand and the hotbar at the bottom of the screen, and the rest in rows above it, with clothes and
    /// armor beside those, and a chest above.
    pub fn slot(&self, i: usize) -> Vec2 {
        // In the middle, but clear of the vitals, with the off-hand in between.
        let off_hand = SLOT + 8.0;
        let left = ((self.size.x - HOTBAR as f32 * SLOT) / 2.0).round().max(150.0 + off_hand);
        let hotbar = self.size.y - SLOT - 6.0;
        if i == OFF_HAND {
            return Vec2::new(left - off_hand, hotbar);
        }
        if let Some(i) = i.checked_sub(CHEST_FROM) {
            let (column, up) = ((i % HOTBAR) as f32, (CHEST_SLOTS / HOTBAR - i / HOTBAR) as f32);
            return self.slot(HOTBAR) + Vec2::new(column * SLOT, -PANEL_TOP - 10.0 - up * SLOT);
        }
        if i == ARMOR {
            // On the other side of the player, next to the coat.
            return self.slot(CLOTHES_FROM + 1) - Vec2::new(FIGURE.x + SLOT, 0.0);
        }
        if i >= CLOTHES_FROM {
            // Clear of the vitals too.
            let up = (ARMOR - i) as f32 * SLOT + CLOTHES_EDGE;
            return Vec2::new(left - off_hand - 4.0, self.size.y - VITALS.y - up);
        }
        let top = match i / HOTBAR {
            0 => hotbar,
            row => hotbar - 22.0 - (SLOTS / HOTBAR - row) as f32 * SLOT,
        };
        Vec2::new(left + (i % HOTBAR) as f32 * SLOT, top)
    }

    /// The top left and the size of the panel of some slots.
    fn slots_panel(&self, first: usize, count: usize) -> (Vec2, Vec2) {
        let size = Vec2::new(HOTBAR as f32, (count / HOTBAR) as f32) * SLOT + Vec2::new(10.0, 24.0);
        (self.slot(first) - Vec2::new(6.0, PANEL_TOP), size)
    }

    /// The same, of the player and what they wear.
    fn clothes_panel(&self) -> (Vec2, Vec2) {
        let left = self.slot(CLOTHES_FROM).x - self.slot(ARMOR).x + 4.0;
        (self.slot(CLOTHES_FROM) - Vec2::new(left, 4.0), Vec2::new(left + SLOT + 2.0, FIGURE.y + 4.0 + CLOTHES_EDGE))
    }

    /// Whether a pixel is outside of all that the open inventory consists of.
    pub fn is_outside(&self, pixel: Vec2) -> bool {
        let top = if self.chest { self.slots_panel(CHEST_FROM, CHEST_SLOTS) } else { (Vec2::ZERO, Vec2::ZERO) };
        let panels = [self.slots_panel(HOTBAR, SLOTS - HOTBAR), self.clothes_panel(), top];
        let on_panel = panels.into_iter().any(|(at, size)| is_in(pixel / self.scale, at, size));
        let on_book = !self.chest && Book::covers(self, pixel);
        !on_panel && !on_book && self.slot_at(pixel).is_none()
    }

    /// The slot at a pixel.
    pub fn slot_at(&self, pixel: Vec2) -> Option<usize> {
        let chest = if self.chest { CHEST_FROM..CHEST_FROM + CHEST_SLOTS } else { 0..0 };
        (0..ALL_SLOTS).chain(chest).find(|&i| is_in(pixel / self.scale, self.slot(i), Vec2::splat(SLOT)))
    }
}

pub fn is_in(p: Vec2, at: Vec2, size: Vec2) -> bool {
    p.cmpge(at).all() && p.cmplt(at + size).all()
}

/// What food that's going bad looks like by the time it has.
const STALE: Vec3 = Vec3::new(150.0, 180.0, 110.0);

/// The color of food that's this bad, 0 to 1.
fn stale(rot: f32) -> [u8; 3] {
    Vec3::splat(255.0).lerp(STALE, rot).to_array().map(|c| c as u8)
}

/// Food that's less bad than this, out of 1, is fresh.
const FRESH: f32 = 0.1;

/// The color of a bar for how much is left of a tool, or how fresh food is, 0 to 1.
fn how_good(left: f32) -> Color {
    match left {
        l if l > 0.5 => GREEN,
        l if l > 0.2 => YELLOW,
        _ => RED,
    }
}

/// How high a row for food of one age is.
const AGE: f32 = 11.0;
/// How big its bar is.
const AGE_BAR: Vec2 = Vec2::new(50.0, 6.0);

/// A bar that's filled this much, 0 to 1, in a row.
fn bar(ui: &mut Painter, at: Vec2, filled: f32, color: Color) {
    ui.boxed(at, AGE_BAR, None, [0, 0, 0, 200]);
    ui.boxed(at, Vec2::new((AGE_BAR.x * filled).ceil(), AGE_BAR.y), None, color);
}

/// How wide the rows for food of each age are.
fn ages_width(ages: &[Batch]) -> f32 {
    let text = |b: &Batch| b.count.to_string().len() as f32 * LETTER;
    ages.iter().map(|b| AGE_BAR.x + 6.0 + text(b)).fold(0.0, f32::max)
}

/// A row for food of each age: how fresh it is, and how many there are.
fn paint_ages(ui: &mut Painter, at: Vec2, ages: &[Batch]) {
    for (row, batch) in ages.iter().enumerate() {
        let at = at + Vec2::Y * AGE * row as f32;
        let left = 1.0 - batch.rot;
        bar(ui, at + Vec2::Y, left, how_good(left));
        let color = if batch.rot >= 1.0 { RED } else { WHITE };
        ui.text(at.x + AGE_BAR.x + 6.0, at.y, &batch.count.to_string(), color);
    }
}

/// What's in a crate, a cast, a mill, a retort or a pot, or on a rack, above the hotbar.
fn describe_stored(ui: &mut Painter, layout: &Layout, block: Block, stored: &Stored) {
    // Tools wear, and only food goes bad.
    let worn = stored.wear();
    let ages = if stored.item.goes_bad() { stored.pile.batches() } else { worn.batches() };
    let becoming = match block {
        Block::Rack => stored.becoming(),
        Block::Cast | Block::Retort | Block::PotOfWater => stored.heating(block),
        Block::Mill => stored.grinding(),
        _ => None,
    };
    // How much of the charcoal it needs is there, then what it's becoming.
    let charcoal = stored.has_charcoal().filter(|_| block == Block::Cast).map(|has| (Item::Charcoal, has));
    let bars: Vec<_> = charcoal.into_iter().chain(becoming).collect();
    let molten = if stored.molten().is_some() { "molten " } else { "" };
    let title = format!("{} {molten}{}", stored.pile.count(), stored.item.name());
    let left = 30.0;
    let holds = block.is_crate().then(|| (self::title(block), filled(stored.weight(), block.capacity())));
    let holds_wide = holds.as_ref().map_or(0, |(name, (filled, _))| name.len() + 2 + filled.len());
    let wide = (title.len().max(holds_wide) as f32 * LETTER).max(ages_width(ages));
    let (ages_high, down) = (ages.len() as f32 * AGE, if holds.is_some() { 13.0 } else { 0.0 });
    let size = Vec2::new(left + wide + 6.0, 24.0 + down + ages_high + 18.0 * bars.len() as f32);
    let hotbar = layout.slot(0);
    let at = Vec2::new(hotbar.x + (HOTBAR as f32 * SLOT - size.x) / 2.0, hotbar.y - 3.0 - size.y).round();
    ui.boxed(at, size, None, SHADE);
    if let Some((name, (filled, color))) = holds {
        ui.text(at.x + 6.0, at.y + 6.0, &name, WHITE);
        ui.text(at.x + size.x - 6.0 - filled.len() as f32 * LETTER, at.y + 6.0, &filled, color);
    }
    let at = at + Vec2::Y * down;
    ui.item(at + Vec2::new(6.0, 3.0), 18.0, stored.item, [255; 3]);
    ui.text(at.x + left, at.y + 8.0, &title, WHITE);
    paint_ages(ui, at + Vec2::new(left, 22.0), ages);
    for (i, (item, along)) in bars.into_iter().enumerate() {
        let row = at + Vec2::new(0.0, 22.0 + ages_high + 18.0 * i as f32);
        ui.item(row + Vec2::new(8.0, 0.0), 14.0, item, [255; 3]);
        bar(ui, row + Vec2::new(left, 4.0), along, WHITE);
    }
}

/// What's in a slot.
fn stack(ui: &mut Painter, inventory: &Inventory, at: Vec2, slot: usize) {
    if let Some(i) = slot.checked_sub(CHEST_FROM) {
        return inventory.chest().into_iter().for_each(|chest| stack(ui, chest, at, i));
    }
    let Some((item, count)) = inventory.slots()[slot] else { return };
    // How much is left of a tool, 0 to 1.
    let condition = inventory.condition_in(slot);
    ui.item(at + Vec2::new(3.0, 1.0), 18.0, item, stale(inventory.rot(item)));
    if let Some((bait, batch)) = inventory.bait(slot) {
        // Where a rod's picture is empty.
        ui.item(at + Vec2::splat(1.0), 11.0, bait, stale(batch.rot));
        amount(ui, Vec2::new(at.x, at.y + 10.0), batch.count, WHITE);
    }
    let rot = inventory.rot(item);
    let freshness = (rot >= FRESH).then_some(1.0 - rot);
    if let Some(left) = condition.filter(|&left| left < 1.0).or(freshness) {
        ui.rect(at.x + 3.0, at.y + 19.0, 18.0, 3.0, [0, 0, 0, 200]);
        ui.rect(at.x + 3.0, at.y + 19.0, (18.0 * left).ceil(), 2.0, how_good(left));
    }
    if count > 1 {
        // Clear of how worn a tool is, or how fresh food is.
        let has_bar = condition.is_some() || item.goes_bad();
        let y = at.y + if has_bar { 1.0 } else { 15.0 };
        amount(ui, Vec2::new(at.x, y), count, WHITE);
    }
}

/// How many are in a slot, on its right.
pub fn amount(ui: &mut Painter, at: Vec2, count: u32, color: Color) {
    let text = count.to_string();
    let x = at.x + SLOT - 3.0 - text.len() as f32 * LETTER;
    ui.text(x + 1.0, at.y + 1.0, &text, [0, 0, 0, 255]);
    ui.text(x, at.y, &text, color);
}

/// The name of what's in a slot, above it, but clear of the vitals.
pub fn label(ui: &mut Painter, slot: Vec2, name: &str) {
    let width = name.len() as f32 * LETTER;
    let x = (slot.x + SLOT / 2.0 - width / 2.0).round().min(ui.size.x - width - 6.0).max(VITALS.x);
    ui.rect(x - 3.0, slot.y - 15.0, width + 6.0, 12.0, SHADE);
    ui.text(x, slot.y - 13.0, name, WHITE);
}

/// How many calories are in one of these, if it can be eaten, or how much weight fits in it, if it's a chest or a crate.
pub fn fills(item: Item) -> Option<String> {
    match item {
        Item::Block(block) if block.is_chest() || block.is_crate() => Some(format!("holds {}", block.capacity())),
        _ => item.food().map(|kcal| format!("{kcal} kcal")),
    }
}

/// A box by the cursor, hiding what's behind it, for what's said of what's pointed at. Returns its top left.
pub fn tip(ui: &mut Painter, layout: &Layout, cursor: Vec2, size: Vec2) -> Vec2 {
    let at = cursor / layout.scale + Vec2::new(12.0, 4.0);
    let at = at.min(ui.size - size - 2.0).max(Vec2::splat(2.0)).round();
    let [r, g, b, _] = PANEL;
    ui.boxed(at - 1.0, size + 2.0, None, GRAY);
    ui.boxed(at, size, None, [r, g, b, 255]);
    at
}

fn slot(ui: &mut Painter, seen: &Inventory, layout: &Layout, i: usize, open: Option<&Open>) {
    let at = layout.slot(i);
    let selected = i == seen.selected();
    if selected {
        ui.rect(at.x - 1.0, at.y - 1.0, SLOT, SLOT, YELLOW);
    }
    let pointed_at = open.is_some_and(|o| !o.viewer.is_open() && layout.slot_at(o.cursor) == Some(i));
    let color = match () {
        _ if pointed_at => POINTED_AT,
        _ if selected => [40, 44, 48, 255],
        _ if i >= HOTBAR => CELL,
        _ => SHADE,
    };
    ui.rect(at.x, at.y, SLOT - 2.0, SLOT - 2.0, color);
    if (CLOTHES_FROM..ALL_SLOTS).contains(&i) && seen.at(i).is_none() {
        // What goes there.
        let usual = CLOTHES.get(i - CLOTHES_FROM).copied().unwrap_or(Item::Armor(Metal::Iron));
        ui.item(at + Vec2::new(3.0, 1.0), 18.0, usual, [75; 3]);
    }
    stack(ui, seen, at, i);
}

fn hotbar(ui: &mut Painter, seen: &Inventory, layout: &Layout, open: Option<&Open>, name_held: bool) {
    for i in 0..HOTBAR {
        slot(ui, seen, layout, i, open);
    }
    if open.is_some() || seen.off_hand().is_some() {
        slot(ui, seen, layout, OFF_HAND, open);
    }
    if let (Some(item), None) = (seen.held().filter(|_| name_held), open) {
        label(ui, layout.slot(seen.selected()), item.name());
    }
}

/// What a chest or a crate is of, as over a list of what's in it. Which wood isn't said, as it changes nothing.
fn title(block: Block) -> String {
    let of = match block {
        _ if block.is_iron_bound() => "Iron-bound",
        _ if block.is_sturdy_store() => "Stone",
        _ => "Wooden",
    };
    format!("{of} {}", if block.is_chest() { "chest" } else { "crate" })
}

/// How much of the weight that fits in something is in it, like `7.5 / 15`, which is red once it's full.
fn filled(weight: f32, holds: f32) -> (String, Color) {
    let tenths = |weight: f32| (weight * 10.0).round() / 10.0;
    (format!("{} / {}", tenths(weight), tenths(holds)), if weight > 0.99 * holds { RED } else { GRAY })
}

/// What's in the open chest, which is this block, and how heavy that is.
fn chest(ui: &mut Painter, block: Block, seen: &Inventory, layout: &Layout, open: &Open) {
    let Some(chest) = seen.chest() else { return };
    let first = layout.slot(CHEST_FROM);
    let (corner, size) = layout.slots_panel(CHEST_FROM, CHEST_SLOTS);
    ui.boxed(corner, size, None, PANEL);
    ui.text(first.x, first.y - 13.0, &title(block), WHITE);
    let right = first.x + HOTBAR as f32 * SLOT - 2.0;
    let (filled, color) = filled(chest.weight(), chest.capacity());
    ui.text(right - filled.len() as f32 * LETTER, first.y - 13.0, &filled, color);
    for i in CHEST_FROM..CHEST_FROM + CHEST_SLOTS {
        slot(ui, seen, layout, i, Some(open));
    }
}

/// The recipe book or the open chest, the slots above the hotbar, what the player wears, and what's being moved.
fn inventory(ui: &mut Painter, sim: &Sim, seen: &Inventory, layout: &Layout, open: &Open) {
    let is_free = sim.inventory.on_cursor().is_none();
    let pointed_at = open.book.at(layout, open.cursor).filter(|_| is_free && !layout.chest && !open.viewer.is_open());
    if layout.chest {
        chest(ui, sim.open_chest_block().unwrap_or(Block::Chest), seen, layout, open);
    } else {
        open.book.paint(ui, sim, layout, pointed_at);
    }
    let first = layout.slot(HOTBAR);
    let (corner, size) = layout.slots_panel(HOTBAR, SLOTS - HOTBAR);
    ui.boxed(corner, size, None, PANEL);
    ui.text(first.x, first.y - 13.0, "Inventory", WHITE);
    for i in HOTBAR..SLOTS {
        slot(ui, seen, layout, i, Some(open));
    }
    clothes(ui, &sim.character, seen, layout, open);
    if open.viewer.is_open() {
        return open.viewer.paint(ui, &sim.inventory, layout, open.cursor);
    }
    if sim.inventory.on_cursor().is_some() {
        // The cursor is on the middle of its picture.
        let at = (open.cursor / layout.scale).round() - Vec2::new(12.0, 10.0);
        stack(ui, seen, at, ON_CURSOR);
    } else if let Some(i) = layout.slot_at(open.cursor)
        && let Some((item, _)) = seen.at(i)
    {
        let holder = seen.chest().filter(|_| i >= CHEST_FROM).unwrap_or(seen);
        // What's on a fishing rod.
        let bait = seen.bait(i);
        let on_it = bait.map(|b| b.0.name()).or((item == Item::FishingRod).then_some("click it with bait"));
        let fills = fills(item);
        let second = on_it.map(|on_it| (on_it, GRAY)).or(fills.as_deref().map(|fills| (fills, GREEN)));
        let bait = bait.map(|b| b.1);
        let ages = if bait.is_some() { bait.as_slice() } else { holder.ages(item) };
        let letters = item.name().len().max(second.map_or(0, |s| s.0.len()));
        let width = (letters as f32 * LETTER).max(ages_width(ages));
        let top = if second.is_some() { 32.0 } else { 19.0 };
        let size = Vec2::new(width + 12.0, top + 1.0 + ages.len() as f32 * AGE);
        let at = tip(ui, layout, open.cursor, size);
        ui.text(at.x + 6.0, at.y + 6.0, item.name(), WHITE);
        if let Some((text, color)) = second {
            ui.text(at.x + 6.0, at.y + 19.0, text, color);
        }
        paint_ages(ui, at + Vec2::new(6.0, top), ages);
    } else if let Some(spot) = pointed_at {
        open.book.describe(ui, sim, layout, spot, open.cursor);
    }
}

/// How big the player is in the inventory.
const FIGURE: Vec2 = Vec2::new(60.0, CLOTHES.len() as f32 * SLOT);

/// The player, and the slots of what they wear.
fn clothes(ui: &mut Painter, character: &Character, seen: &Inventory, layout: &Layout, open: &Open) {
    let (panel, size) = layout.clothes_panel();
    ui.boxed(panel, size, None, PANEL);
    let corner = layout.slot(CLOTHES_FROM) - Vec2::new(FIGURE.x, 0.0);
    ui.figure(character, seen, corner + FIGURE / 2.0, -0.4, 50.0);
    for i in CLOTHES_FROM..ALL_SLOTS {
        slot(ui, seen, layout, i, Some(open));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_is_counted_down_in_minutes_and_seconds() {
        assert_eq!([600, 599, 65, 9].map(countdown), ["10:00", "9:59", "1:05", "0:09"]);
    }

    #[test]
    fn text_is_wrapped_between_words() {
        assert_eq!(wrapped("a bb ccc dddddd", 4), ["a bb", "ccc", "dddddd"]);
        assert!(wrapped("", 4).is_empty());
    }

    #[test]
    fn what_is_in_a_slot_is_looked_up_unless_something_is_being_moved() {
        let layout = Layout::new((1280, 800));
        let mut inventory = Inventory::default();
        inventory.add(Item::Salt, 2);
        let mut open = Open { cursor: (layout.slot(0) + 5.0) * layout.scale, ..Open::default() };
        inventory.lift(0, true);
        open.look_up(&inventory, &layout, Side::Ways);
        assert!(!open.viewer.is_open());
        inventory.put_down(0, false);
        open.look_up(&inventory, &layout, Side::Ways);
        assert!(open.viewer.is_open());
    }

    #[test]
    fn a_result_of_the_search_is_looked_up_only_once_it_is_pointed_at() {
        let layout = Layout::new((1280, 800));
        let inventory = Inventory::default();
        let mut open = Open::default();
        assert!(open.type_in("salt"));
        let is_result =
            |p: &Vec2| matches!(open.book.at(&layout, *p), Some(book::Spot::Entry(e)) if e.makes().0 == Item::Salt);
        let mut pixels = (0..80).flat_map(|y| (0..128).map(move |x| Vec2::new(x as f32, y as f32) * 10.0));
        let result = pixels.find(is_result).expect("it's found");
        open.cursor = result;
        assert!(!open.looks_up_from_search(&inventory, &layout, Side::Ways), "they're still typing");
        open.move_cursor(result);
        assert!(open.looks_up_from_search(&inventory, &layout, Side::Ways));
        open.erase();
        assert!(!open.looks_up_from_search(&inventory, &layout, Side::Ways), "they go on typing");
        open.move_cursor(result);
        open.look_up(&inventory, &layout, Side::Ways);
        assert!(open.viewer.is_open());
        open.move_cursor(Vec2::ZERO);
        assert!(!open.looks_up_from_search(&inventory, &layout, Side::Ways), "nothing is there");
    }

    #[test]
    fn a_letter_is_typed_if_it_would_look_up_nothing() {
        let layout = Layout::new((1280, 800));
        let mut inventory = Inventory::default();
        inventory.add(Item::WeakPotion, 1);
        let mut open = Open::default();
        assert!(open.type_in("salt"));
        open.move_cursor((layout.slot(0) + 5.0) * layout.scale);
        let looks_up = [Side::Ways, Side::Uses].map(|side| open.looks_up_from_search(&inventory, &layout, side));
        assert_eq!(looks_up, [false, true], "nobody can get one");
    }

    #[test]
    fn what_is_on_a_page_is_looked_up_and_left_again() {
        let (layout, inventory) = (Layout::new((1280, 800)), Inventory::default());
        let mut open = Open::default();
        assert!(open.viewer.open(Item::Charcoal, Side::Uses));
        // Nothing is pointed at, so it's the other side of the same.
        open.look_up(&inventory, &layout, Side::Ways);
        let find = |open: &Open, is_it: &dyn Fn(viewer::Spot) -> bool| {
            let mut pixels = (0..200).flat_map(|y| (0..320).map(move |x| Vec2::new(x as f32, y as f32) * 4.0));
            pixels.find(|p| open.viewer.at(&inventory, &layout, *p).is_some_and(is_it)).expect("it's on the page")
        };
        let bellows = Item::Block(Block::Bellows);
        let on_bellows = find(&open, &|spot| spot.item() == Some(bellows));
        for is_click in [true, false] {
            open.cursor = on_bellows;
            if is_click {
                open.click_viewer(&inventory, &layout, true);
            } else {
                open.look_up(&inventory, &layout, Side::Uses);
            }
            assert_eq!(open.viewer.item(), Some(bellows));
            open.cursor = find(&open, &|spot| spot == viewer::Spot::Back);
            open.click_viewer(&inventory, &layout, false);
            assert_eq!(open.viewer.item(), Some(Item::Charcoal));
        }
        open.cursor = Vec2::ONE;
        open.click_viewer(&inventory, &layout, false);
        assert!(!open.viewer.is_open());
    }

    #[test]
    fn a_click_in_the_book_makes_what_is_made_by_hand_and_looks_up_the_rest() {
        let layout = Layout::new((1280, 800));
        for (name, item, is_by_hand) in
            [("bow", Item::Bow, true), ("leather", Item::Leather, false), ("salt", Item::Salt, false)]
        {
            let mut open = Open::default();
            assert!(open.type_in(name));
            let is_it =
                |p: &Vec2| matches!(open.book.at(&layout, *p), Some(book::Spot::Entry(e)) if e.makes().0 == item);
            let mut pixels = (0..80).flat_map(|y| (0..128).map(move |x| Vec2::new(x as f32, y as f32) * 10.0));
            open.cursor = pixels.find(is_it).expect("it's found");
            assert_eq!(open.click_book(&layout).is_some(), is_by_hand, "{name}");
            assert_eq!(open.viewer.item(), (!is_by_hand).then_some(item));
        }
    }

    #[test]
    fn players_in_bed_are_counted_once_someone_is_and_nobody_is_alone() {
        assert_eq!([(0, 2), (0, 1), (1, 1), (0, 0)].map(players_in_bed), [const { None }; 4]);
        assert_eq!(
            [(1, 2), (3, 3)].map(players_in_bed).map(Option::unwrap),
            ["1/2 players in bed", "3/3 players in bed"]
        );
    }

    #[test]
    fn the_inventory_does_not_cover_the_vitals() {
        for size in [SMALLEST, (1280, 800), (1920, 1200)] {
            let layout = Layout::new(size);
            let bottom = layout.slot(ARMOR - 1).y + SLOT + CLOTHES_EDGE;
            assert!(bottom <= layout.size.y - VITALS.y && layout.slot(OFF_HAND).x >= VITALS.x, "{size:?}");
        }
    }

    #[test]
    fn a_part_of_a_pip_is_of_the_same_picture() {
        for item in [Item::Leather, Item::Armor(Metal::Iron)] {
            let mut ui = Painter::new(SMALLEST);
            pip(&mut ui, Vec2::ZERO, item, 6, 1, WHITE);
            let corner = |u, v| textures::corner([u, v], textures::icon(item));
            let shown: Vec<_> = ui.out.iter().map(|v| [v.tex[0], v.tex[1], v.tex[2]]).collect();
            assert_eq!(shown, [corner(0, 16), corner(6, 16), corner(6, 0), corner(0, 0)], "{item:?}");
        }
    }

    #[test]
    fn only_food_says_how_many_calories_it_has() {
        assert_eq!(fills(Item::RoastTurnip).as_deref(), Some("93 kcal"));
        assert_eq!(fills(Item::Stick), None);
        assert_eq!(fills(Item::Block(Block::IronBoundChest)).as_deref(), Some("holds 15"));
        let titles = [Block::DeadIronBoundChest, Block::StoneCrate, Block::PineChest].map(title);
        assert_eq!(titles, ["Iron-bound chest", "Stone crate", "Wooden chest"]);
        assert_eq!((filled(7.51, 15.0), filled(15.0, 15.0).1), (("7.5 / 15".into(), GRAY), RED));
    }

    #[test]
    fn the_cursor_finds_what_is_drawn() {
        for size in [(1280, 720), (1600, 900), (560, 400), (3840, 2160)] {
            let layout = Layout { chest: true, ..Layout::new(size) };
            let pixel = |p: Vec2| (p + 5.0) * layout.scale;
            for i in (0..ALL_SLOTS).chain(CHEST_FROM..CHEST_FROM + CHEST_SLOTS) {
                assert_eq!(layout.slot_at(pixel(layout.slot(i))), Some(i));
                assert!(is_in(layout.slot(i) + SLOT, Vec2::ZERO, layout.size), "{size:?}");
            }
            assert_eq!(layout.slot_at(Vec2::ZERO), None);
            assert!(layout.is_outside(Vec2::ZERO));
            for chest in [false, true] {
                let layout = Layout { chest, ..Layout::new(size) };
                for i in 0..ALL_SLOTS {
                    assert!(!layout.is_outside(pixel(layout.slot(i))));
                }
                // Between the panel's title and its edge.
                assert!(!layout.is_outside((layout.slot(HOTBAR) - Vec2::new(3.0, 5.0)) * layout.scale));
            }
        }
    }
}
