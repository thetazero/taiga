//! What's drawn over the world: how the player is doing, what they carry, and the inventory.

use crate::menu::{Menu, Page};
use crate::mesh::FACES;
use crate::models::Model;
use crate::textures;
use glam::{IVec3, Mat3, Mat4, Vec2, Vec3};
use taiga_sim::litter::{GRID, Litter};
use taiga_sim::{Block, HOTBAR, Item, RECIPES, SLOTS, Sim};

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    /// In clip space.
    pos: [f32; 2],
    /// Texture u and v (0 to 16), texture layer, and whether there is a texture, or else `BEHIND_HAND`.
    tex: [u8; 4],
    color: [u8; 4],
}

/// The shader knows this too.
const BEHIND_HAND: u8 = 2;

/// What the player has open.
pub enum Screen {
    Playing,
    /// Time stands still.
    Menu(Menu),
    Inventory(Open),
}

impl Screen {
    /// Whether the player is in the world, rather than its being only the view behind this.
    pub fn is_in_world(&self) -> bool {
        !matches!(self, Screen::Menu(menu) if menu.page() != Page::Paused)
    }
}

/// The open inventory.
#[derive(Clone, Copy, PartialEq, Default)]
pub struct Open {
    /// Which of `RECIPES` is selected.
    pub recipe: usize,
    /// In pixels.
    pub cursor: Vec2,
    /// The slot whose contents are on the cursor. They're still there until they're put somewhere else.
    pub moving: Option<usize>,
}

pub type Color = [u8; 4];
pub const WHITE: Color = [240, 240, 235, 255];
pub const GRAY: Color = [150, 150, 150, 255];
const YELLOW: Color = [255, 214, 110, 255];
pub const RED: Color = [240, 90, 75, 255];
const GREEN: Color = [130, 190, 90, 255];
pub const SHADE: Color = [10, 14, 18, 165];

/// How long it takes a sleeper's eyes to fall shut, in seconds of the game, which go by fast.
const SHUT: f32 = 24.0;

pub const LETTER: f32 = 8.0;

/// Draws in units of `scale` pixels, from the top left.
pub struct Painter {
    pub out: Vec<Vertex>,
    pub size: Vec2,
}

/// Pixels to a unit, in a window of this size.
pub fn scale((width, height): (u32, u32)) -> f32 {
    (height as f32 / 400.0).floor().min((width as f32 / 560.0).floor()).max(1.0)
}

impl Painter {
    pub fn new(window: (u32, u32)) -> Self {
        Self { out: Vec::new(), size: Layout::new(window).size }
    }

    /// Corners in order around it.
    fn quad(&mut self, corners: [Vec2; 4], layer: Option<u8>, color: Color) {
        let uvs = [[0, 16], [16, 16], [16, 0], [0, 0]];
        self.out.extend((0..4).map(|i| {
            let p = corners[i] / self.size * 2.0 - 1.0;
            let [u, v] = uvs[i];
            Vertex { pos: [p.x, -p.y], tex: [u, v, layer.unwrap_or(0), layer.is_some().into()], color }
        }));
    }

    fn boxed(&mut self, at: Vec2, size: Vec2, layer: Option<u8>, color: Color) {
        let (a, b) = (at, at + size);
        self.quad([Vec2::new(a.x, b.y), b, Vec2::new(b.x, a.y), a], layer, color);
    }

    /// An item, seen at an angle, in a square.
    fn item(&mut self, at: Vec2, size: f32, item: Item, [r, g, b]: [u8; 3]) {
        let model = Model::of(item);
        let turn = |x: f32, y: f32| Mat3::from_rotation_x(x.to_radians()) * Mat3::from_rotation_y(y.to_radians());
        // Blocks from a corner, and higher up.
        let (turn, scale) = if model.is_flat { (turn(8.0, -24.0), 1.0) } else { (turn(30.0, 45.0), 0.7) };
        let scale = size * scale / model.longest;
        let mut faces: Vec<_> = model
            .faces
            .chunks_exact(4)
            .map(|face| (face, std::array::from_fn(|i| turn * Vec3::from(face[i].pos))))
            .filter(|(_, p): &(_, [Vec3; 4])| (p[1] - p[0]).cross(p[2] - p[0]).z > 0.0)
            .collect();
        // Farthest first, so that nearer ones go on top.
        let depth = |p: &[Vec3; 4]| p.iter().map(|p| p.z).sum::<f32>();
        faces.sort_by(|a, b| depth(&a.1).total_cmp(&depth(&b.1)));
        for (face, corners) in faces {
            self.out.extend(face.iter().zip(corners).map(|(vertex, p)| {
                let on_screen = at + size / 2.0 + Vec2::new(p.x, -p.y) * scale;
                let pos = on_screen / self.size * 2.0 - 1.0;
                let [u, v, layer, light] = vertex.tex;
                let [r, g, b] = [r, g, b].map(|c| (u32::from(c) * u32::from(light) / 255) as u8);
                Vertex { pos: [pos.x, -pos.y], tex: [u, v, layer, 1], color: [r, g, b, 255] }
            }));
        }
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Color) {
        self.boxed(Vec2::new(x, y), Vec2::new(w, h), None, color);
    }

    /// The hand hides it.
    fn line(&mut self, a: Vec2, b: Vec2, width: f32, color: Color) {
        let side = (b - a).perp().normalize_or_zero() * width / 2.0;
        self.quad([a - side, b - side, b + side, a + side], None, color);
        for vertex in self.out.iter_mut().rev().take(4) {
            vertex.tex[3] = BEHIND_HAND;
        }
    }

    pub fn text(&mut self, x: f32, y: f32, text: &str, color: Color) {
        self.big_text(x, y, 1.0, text, color);
    }

    /// With letters this many times the size.
    pub fn big_text(&mut self, x: f32, y: f32, size: f32, text: &str, color: Color) {
        for (i, c) in text.chars().enumerate() {
            let code = c as usize;
            let rows = match code {
                0..0x80 => font8x8::legacy::BASIC_LEGACY[code],
                0xA0..0x100 => font8x8::legacy::LATIN_LEGACY[code - 0xA0],
                _ => continue,
            };
            for (row, bits) in rows.into_iter().enumerate() {
                // Pixels in a row are one box.
                let mut from = 0;
                while from < 8 {
                    let length = (bits >> from).trailing_ones() as usize;
                    if length > 0 {
                        let left = x + (i as f32 * LETTER + from as f32) * size;
                        self.rect(left, y + row as f32 * size, length as f32 * size, size, color);
                    }
                    from += length.max(1);
                }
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

pub fn paint(sim: &Sim, screen: &Screen, size: (u32, u32), view_proj: &Mat4) -> Vec<Vertex> {
    let layout = Layout::new(size);
    let mut ui = Painter::new(size);
    if let Screen::Menu(menu) = screen
        && !screen.is_in_world()
    {
        menu.paint(&mut ui);
        return ui.out;
    }
    let open = if let Screen::Inventory(open) = screen { Some(open) } else { None };
    if let Some(sleep) = &sim.sleep {
        // Their eyes fall shut, almost.
        let shut = (sleep.time / SHUT).min(1.0);
        ui.rect(0.0, 0.0, ui.size.x, ui.size.y, [4, 5, 10, (shut * 215.0) as u8]);
    } else if sim.death.is_none() && !sim.won && matches!(screen, Screen::Playing) {
        aim(&mut ui, sim, view_proj);
    }
    // A flash of red where a wolf bit.
    let pain = (1.0 - sim.since_hurt / 0.5).max(0.0);
    if pain > 0.0 && sim.death.is_none() {
        ui.rect(0.0, 0.0, ui.size.x, ui.size.y, [150, 0, 0, (pain * 110.0) as u8]);
    }
    vitals(&mut ui, sim);
    hotbar(&mut ui, sim, &layout, open);
    let middle = (ui.size.y / 2.0).round();
    if let Some(death) = sim.death
        && !matches!(screen, Screen::Menu(_))
    {
        ui.rect(0.0, 0.0, ui.size.x, ui.size.y, [60, 0, 0, 110]);
        ui.centered(middle - 20.0, death, WHITE);
        ui.centered(middle, "Enter: start again, with nothing", GRAY);
    } else if sim.won && !matches!(screen, Screen::Menu(_)) {
        ui.rect(0.0, 0.0, ui.size.x, ui.size.y, [20, 34, 24, 120]);
        ui.centered(middle - 20.0, "You made it through the winter.", YELLOW);
        ui.centered(middle, "Enter: keep playing", GRAY);
    }
    match screen {
        Screen::Playing => {}
        Screen::Menu(menu) => menu.paint(&mut ui),
        Screen::Inventory(open) => inventory(&mut ui, sim, &layout, open),
    }
    ui.out
}

/// The crosshair, and an outline of what it's on.
fn aim(ui: &mut Painter, sim: &Sim, view_proj: &Mat4) {
    let middle = (ui.size / 2.0).floor();
    if sim.animal_in_reach().is_some() {
        // It would be hit, rather than what's behind it.
        ui.rect(middle.x - 5.0, middle.y - 1.0, 11.0, 3.0, RED);
        ui.rect(middle.x - 1.0, middle.y - 5.0, 3.0, 11.0, RED);
    } else if let Some(target) = sim.target() {
        let (eye, block) = (sim.player.eye(1.0), sim.world.at(target.pos));
        if let Some(litter) = Litter::at(&sim.world, target.pos) {
            outline_litter(ui, eye, litter, view_proj);
        } else {
            outline(ui, eye, target.pos, block.map_or(1.0, Block::height), view_proj);
        }
    }
    ui.rect(middle.x - 4.0, middle.y, 9.0, 1.0, WHITE);
    ui.rect(middle.x, middle.y - 4.0, 1.0, 9.0, WHITE);
    if let Some(tool) = sim.hands.needs {
        // Its picture.
        let at = middle + Vec2::new(-7.0, 10.0);
        ui.boxed(at, Vec2::splat(16.0), Some(textures::icon(tool)), [255, 255, 255, 150]);
    }
}

/// The edges of a block that face the eye.
fn outline(ui: &mut Painter, eye: Vec3, pos: IVec3, height: f32, view_proj: &Mat4) {
    let half = Vec3::new(0.502, height / 2.0 + 0.002, 0.502);
    let center = pos.as_vec3() + Vec3::new(0.5, height / 2.0, 0.5);
    for (out, right, up, _) in FACES {
        let face = center + out.as_vec3() * half;
        if (eye - face).dot(out.as_vec3()) <= 0.0 {
            continue;
        }
        let corners = [(-1, -1), (1, -1), (1, 1), (-1, 1)].map(|(r, u)| face + (right * r + up * u).as_vec3() * half);
        for i in 0..4 {
            edge(ui, corners[i], corners[(i + 1) % 4], view_proj);
        }
    }
}

/// The outline of each scattered piece, as seen from the eye.
fn outline_litter(ui: &mut Painter, eye: Vec3, litter: Litter, view_proj: &Mat4) {
    let place = |p: Vec3| litter.corner() + p / GRID as f32;
    let filled = |cell: IVec3| litter.piece_in(cell).is_some();
    let cells = (0..GRID.pow(3)).map(|i| IVec3::new(i % GRID, i / GRID % GRID, i / GRID / GRID));
    for cell in cells.filter(|&c| filled(c)) {
        let center = cell.as_vec3() + 0.5;
        let faces_eye = |out: IVec3| (eye - place(center + out.as_vec3() * 0.5)).dot(out.as_vec3()) > 0.0;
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
                let to_eye = eye - place(middle);
                if litter.is_hit(place(middle), to_eye.normalize_or_zero(), to_eye.length()) {
                    continue;
                }
                let half = along.as_vec3() * 0.5;
                edge(ui, place(middle - half), place(middle + half), view_proj);
            }
        }
    }
}

/// A line between two points in the world.
fn edge(ui: &mut Painter, a: Vec3, b: Vec3, view_proj: &Mat4) {
    let size = ui.size;
    let on_screen = |p: Vec3| {
        let p = *view_proj * p.extend(1.0);
        // Behind the eye, there's no such point on the screen.
        (p.w > 0.01).then(|| Vec2::new(p.x / p.w + 1.0, 1.0 - p.y / p.w) / 2.0 * size)
    };
    if let (Some(a), Some(b)) = (on_screen(a), on_screen(b)) {
        ui.line(a, b, 1.0, [0, 0, 0, 150]);
    }
}

fn vitals(ui: &mut Painter, sim: &Sim) {
    let v = sim.vitals;
    let bars = [("Health", v.health, RED), ("Food", v.food, GREEN)];
    let top = ui.size.y - 33.0;
    ui.rect(6.0, top - 5.0, 136.0, 32.0, SHADE);
    for (i, (name, value, color)) in bars.into_iter().enumerate() {
        let y = top + i as f32 * 13.0;
        ui.text(11.0, y, name, if value < 25.0 { RED } else { WHITE });
        ui.rect(66.0, y, 70.0, 8.0, [0, 0, 0, 160]);
        ui.rect(66.0, y, (70.0 * value / 100.0).ceil(), 8.0, color);
    }
}

/// A slot and the gap after it.
const SLOT: f32 = 26.0;
const RECIPE: Vec2 = Vec2::new(392.0, 14.0);
/// From one recipe to the next.
const RECIPE_ROW: f32 = 14.0;
const PANEL: Color = [14, 18, 22, 252];

/// Where things are, in a window of some size.
pub struct Layout {
    /// Pixels per unit.
    scale: f32,
    size: Vec2,
}

impl Layout {
    pub fn new(window: (u32, u32)) -> Self {
        let scale = scale(window);
        Self { scale, size: Vec2::new(window.0 as f32, window.1 as f32) / scale }
    }

    /// The top left of a slot: the hotbar at the bottom of the screen, and the rest in rows above it.
    fn slot(&self, i: usize) -> Vec2 {
        // In the middle, but clear of the vitals.
        let left = ((self.size.x - HOTBAR as f32 * SLOT) / 2.0).round().max(150.0);
        let hotbar = self.size.y - SLOT - 6.0;
        let top = match i / HOTBAR {
            0 => hotbar,
            row => hotbar - 22.0 - (SLOTS / HOTBAR - row) as f32 * SLOT,
        };
        Vec2::new(left + (i % HOTBAR) as f32 * SLOT, top)
    }

    /// The top left of one of `RECIPES`.
    fn recipe(&self, i: usize) -> Vec2 {
        let height = RECIPES.len() as f32 * RECIPE_ROW;
        let lowest = self.slot(HOTBAR).y - 34.0 - height;
        let top = ((self.size.y - height) / 2.0).min(lowest).round();
        Vec2::new(((self.size.x - RECIPE.x) / 2.0).round(), top + i as f32 * RECIPE_ROW)
    }

    /// The slot at a pixel.
    pub fn slot_at(&self, pixel: Vec2) -> Option<usize> {
        (0..SLOTS).find(|&i| is_in(pixel / self.scale, self.slot(i), Vec2::splat(SLOT)))
    }

    /// The recipe at a pixel.
    pub fn recipe_at(&self, pixel: Vec2) -> Option<usize> {
        (0..RECIPES.len()).find(|&i| is_in(pixel / self.scale, self.recipe(i), RECIPE))
    }
}

fn is_in(p: Vec2, at: Vec2, size: Vec2) -> bool {
    p.cmpge(at).all() && p.cmplt(at + size).all()
}

/// What food that's going bad looks like by the time it has.
const STALE: Vec3 = Vec3::new(150.0, 180.0, 110.0);

fn stack(ui: &mut Painter, sim: &Sim, at: Vec2, (item, count): (Item, u32)) {
    // How much is left of a tool, 0 to 1.
    let condition = sim.inventory.condition(item);
    let color = Vec3::splat(255.0).lerp(STALE, sim.inventory.rot(item)).to_array().map(|c| c as u8);
    ui.item(at + Vec2::new(3.0, 1.0), 18.0, item, color);
    if let Some(left) = condition.filter(|&left| left < 1.0) {
        let color = match left {
            l if l > 0.5 => GREEN,
            l if l > 0.2 => YELLOW,
            _ => RED,
        };
        ui.rect(at.x + 3.0, at.y + 19.0, 18.0, 3.0, [0, 0, 0, 200]);
        ui.rect(at.x + 3.0, at.y + 19.0, (18.0 * left).ceil(), 2.0, color);
    }
    if count > 1 {
        // Clear of how worn a tool is.
        let y = at.y + if condition.is_some() { 1.0 } else { 15.0 };
        let text = count.to_string();
        let x = at.x + SLOT - 3.0 - text.len() as f32 * LETTER;
        ui.text(x + 1.0, y + 1.0, &text, [0, 0, 0, 255]);
        ui.text(x, y, &text, WHITE);
    }
}

/// The name of what's in a slot, above it.
fn label(ui: &mut Painter, slot: Vec2, name: &str) {
    let width = name.len() as f32 * LETTER;
    let x = (slot.x + SLOT / 2.0 - width / 2.0).round().min(ui.size.x - width - 6.0);
    ui.rect(x - 3.0, slot.y - 15.0, width + 6.0, 12.0, SHADE);
    ui.text(x, slot.y - 13.0, name, WHITE);
}

fn slot(ui: &mut Painter, sim: &Sim, layout: &Layout, i: usize, open: Option<&Open>) {
    let at = layout.slot(i);
    let selected = i == sim.inventory.selected();
    if selected {
        ui.rect(at.x - 1.0, at.y - 1.0, SLOT, SLOT, YELLOW);
    }
    let pointed_at = open.is_some_and(|o| layout.slot_at(o.cursor) == Some(i));
    let color = match () {
        _ if pointed_at => [70, 80, 60, 255],
        _ if selected => [40, 44, 48, 255],
        _ if i >= HOTBAR => [34, 38, 43, 255],
        _ => SHADE,
    };
    ui.rect(at.x, at.y, SLOT - 2.0, SLOT - 2.0, color);
    if let Some(contents) = sim.inventory.slots()[i]
        && open.is_none_or(|o| o.moving != Some(i))
    {
        stack(ui, sim, at, contents);
    }
}

fn hotbar(ui: &mut Painter, sim: &Sim, layout: &Layout, open: Option<&Open>) {
    for i in 0..HOTBAR {
        slot(ui, sim, layout, i, open);
    }
    if let (Some(item), None) = (sim.inventory.held(), open) {
        label(ui, layout.slot(sim.inventory.selected()), item.name());
    }
}

/// Crafting, the slots above the hotbar, and what's being moved.
fn inventory(ui: &mut Painter, sim: &Sim, layout: &Layout, open: &Open) {
    crafting(ui, sim, layout, open.recipe);
    let first = layout.slot(HOTBAR);
    let size = Vec2::new(HOTBAR as f32, (SLOTS / HOTBAR - 1) as f32) * SLOT + Vec2::new(10.0, 24.0);
    ui.boxed(first - Vec2::new(6.0, 18.0), size, None, PANEL);
    ui.text(first.x, first.y - 13.0, "Inventory", WHITE);
    for i in HOTBAR..SLOTS {
        slot(ui, sim, layout, i, Some(open));
    }
    let slots = sim.inventory.slots();
    if let Some(contents) = open.moving.and_then(|i| slots[i]) {
        // The cursor is on the middle of its picture.
        stack(ui, sim, (open.cursor / layout.scale).round() - Vec2::new(12.0, 10.0), contents);
    } else if let Some(i) = layout.slot_at(open.cursor)
        && let Some((item, _)) = slots[i]
    {
        label(ui, layout.slot(i), item.name());
    }
}

fn crafting(ui: &mut Painter, sim: &Sim, layout: &Layout, selected: usize) {
    let first = layout.recipe(0);
    let height = RECIPES.len() as f32 * RECIPE_ROW + 28.0;
    ui.rect(first.x - 4.0, first.y - 24.0, RECIPE.x + 8.0, height, PANEL);
    ui.text(first.x + 6.0, first.y - 15.0, "Craft", WHITE);
    let amount = |(item, count): (Item, u32)| format!("{count} {}", item.name());
    for (i, recipe) in RECIPES.iter().enumerate() {
        let at = layout.recipe(i);
        let color = if sim.inventory.can_craft(recipe) { WHITE } else { GRAY };
        if i == selected {
            ui.boxed(at, RECIPE, None, [70, 80, 60, 255]);
        }
        ui.item(at + Vec2::new(7.0, 0.5), 14.0, recipe.makes.0, [255; 3]);
        ui.text(at.x + 30.0, at.y + 4.0, &amount(recipe.makes), color);
        let needs: Vec<_> = recipe.needs.iter().map(|&(item, n)| amount((sim.inventory.serving(item), n))).collect();
        ui.text(at.x + 150.0, at.y + 4.0, &format!("from {}", needs.join(", ")), color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cursor_finds_what_is_drawn() {
        for size in [(1280, 720), (1600, 900), (560, 400), (3840, 2160)] {
            let layout = Layout::new(size);
            let pixel = |p: Vec2| (p + 5.0) * layout.scale;
            for i in 0..SLOTS {
                assert_eq!(layout.slot_at(pixel(layout.slot(i))), Some(i));
                assert_eq!(layout.recipe_at(pixel(layout.slot(i))), None);
                assert!(is_in(layout.slot(i) + SLOT, Vec2::ZERO, layout.size), "{size:?}");
            }
            for i in 0..RECIPES.len() {
                assert_eq!(layout.recipe_at(pixel(layout.recipe(i))), Some(i));
                assert!(layout.recipe(i).y >= 24.0, "{size:?}");
            }
            assert_eq!(layout.slot_at(Vec2::ZERO), None);
        }
    }
}
