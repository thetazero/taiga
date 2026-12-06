//! What's drawn over the world: how the player is doing and why, what they carry, and crafting.

use crate::mesh::FACES;
use crate::textures;
use glam::{IVec3, Mat4, Vec2, Vec3};
use taiga_sim::heat::{Open, SMOKY_ROOM};
use taiga_sim::rocks::{GRID, Rocks};
use taiga_sim::vitals::warming;
use taiga_sim::{Block, Item, RECIPES, Sim};

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    /// In clip space.
    pos: [f32; 2],
    /// Texture u and v (0 or 1), texture layer, and whether there is a texture.
    tex: [u8; 4],
    color: [u8; 4],
}

/// What the player has open.
#[derive(Clone, Copy, PartialEq)]
pub enum Screen {
    Playing,
    Paused,
    /// With this one of `RECIPES` selected.
    Crafting(usize),
}

type Color = [u8; 4];
const WHITE: Color = [240, 240, 235, 255];
const GRAY: Color = [150, 150, 150, 255];
const YELLOW: Color = [255, 214, 110, 255];
const RED: Color = [240, 90, 75, 255];
const BLUE: Color = [140, 190, 255, 255];
const ORANGE: Color = [255, 160, 70, 255];
const GREEN: Color = [130, 190, 90, 255];
const SHADE: Color = [10, 14, 18, 165];

const LETTER: f32 = 8.0;
const LINE: f32 = 11.0;

/// Draws in units of `scale` pixels, from the top left.
struct Painter {
    out: Vec<Vertex>,
    size: Vec2,
}

impl Painter {
    /// Corners in order around it.
    fn quad(&mut self, corners: [Vec2; 4], layer: Option<u8>, color: Color) {
        let uvs = [[0, 1], [1, 1], [1, 0], [0, 0]];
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

    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Color) {
        self.boxed(Vec2::new(x, y), Vec2::new(w, h), None, color);
    }

    fn line(&mut self, a: Vec2, b: Vec2, width: f32, color: Color) {
        let side = (b - a).perp().normalize_or_zero() * width / 2.0;
        self.quad([a - side, b - side, b + side, a + side], None, color);
    }

    fn text(&mut self, x: f32, y: f32, text: &str, color: Color) {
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
                        let left = x + i as f32 * LETTER + from as f32;
                        self.rect(left, y + row as f32, length as f32, 1.0, color);
                    }
                    from += length.max(1);
                }
            }
        }
    }

    fn centered(&mut self, y: f32, text: &str, color: Color) {
        let width = text.chars().count() as f32 * LETTER;
        let x = ((self.size.x - width) / 2.0).round();
        self.rect(x - 4.0, y - 3.0, width + 8.0, LETTER + 6.0, SHADE);
        self.text(x, y, text, color);
    }

    fn panel(&mut self, x: f32, y: f32, lines: &[(String, Color)]) {
        let width = lines.iter().map(|l| l.0.chars().count()).max().unwrap_or(0) as f32 * LETTER;
        self.rect(x, y, width + 10.0, lines.len() as f32 * LINE + 7.0, SHADE);
        for (i, (text, color)) in lines.iter().enumerate() {
            self.text(x + 5.0, y + 5.0 + i as f32 * LINE, text, *color);
        }
    }
}

pub fn paint(sim: &Sim, screen: Screen, size: (u32, u32), view_proj: &Mat4) -> Vec<Vertex> {
    let size = Vec2::new(size.0 as f32, size.1 as f32);
    let scale = (size.y / 400.0).floor().min((size.x / 560.0).floor()).max(1.0);
    let mut ui = Painter { out: Vec::new(), size: size / scale };
    if sim.death.is_none() && screen == Screen::Playing {
        aim(&mut ui, sim, view_proj);
    }
    ui.panel(6.0, 6.0, &surroundings(sim));
    vitals(&mut ui, sim);
    carried(&mut ui, sim);
    let middle = (ui.size.y / 2.0).round();
    if let Some(death) = sim.death {
        ui.rect(0.0, 0.0, ui.size.x, ui.size.y, [60, 0, 0, 110]);
        ui.centered(middle - 20.0, death, WHITE);
        ui.centered(middle, "Enter: start again in the morning, with nothing", GRAY);
    }
    match screen {
        Screen::Playing => {}
        Screen::Paused => ui.centered(middle - 40.0, "Paused. Click to play", WHITE),
        Screen::Crafting(selected) => crafting(&mut ui, sim, selected),
    }
    ui.out
}

/// The crosshair, and what it's on.
fn aim(ui: &mut Painter, sim: &Sim, view_proj: &Mat4) {
    let middle = (ui.size / 2.0).floor();
    let target = sim.target();
    if let Some(target) = target {
        let (eye, block) = (sim.player.eye(1.0), sim.world.at(target.pos));
        if block == Some(Block::Pebbles) {
            outline_rocks(ui, eye, target.pos, view_proj);
        } else {
            outline(ui, eye, target.pos, block.map_or(1.0, Block::height), view_proj);
        }
    }
    ui.rect(middle.x - 4.0, middle.y, 9.0, 1.0, WHITE);
    ui.rect(middle.x, middle.y - 4.0, 1.0, 9.0, WHITE);
    if sim.hands.progress > 0.0 {
        ui.rect(middle.x - 20.0, middle.y + 10.0, 41.0, 3.0, SHADE);
        ui.rect(middle.x - 20.0, middle.y + 10.0, 41.0 * sim.hands.progress, 3.0, WHITE);
    }
    let block = target.and_then(|t| Some((t.pos, sim.world.at(t.pos)?)));
    let hint = match block {
        Some((_, Block::BerryBush)) => "Right click: pick berries".into(),
        Some((_, Block::Mushroom)) => "Right click: pick the mushroom".into(),
        Some((_, Block::Pebbles)) => "Right click: pick up rocks".into(),
        Some((_, Block::Door)) => "Right click: open".into(),
        Some((_, Block::OpenDoor)) => "Right click: close".into(),
        Some((pos, Block::LitCampfire)) => {
            let minutes = sim.fires.get(&pos).copied().unwrap_or(0.0) / 60.0;
            format!("Burns for {minutes:.0} more min. Right click with wood: add it")
        }
        Some((_, Block::Campfire)) => "Right click with wood: light it".into(),
        _ if sim.inventory.held().is_some_and(|i| i.food().is_some()) => "Right click: eat".into(),
        _ => return,
    };
    ui.centered(middle.y + 22.0, &hint, WHITE);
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

/// The outline of each scattered stone, as seen from the eye.
fn outline_rocks(ui: &mut Painter, eye: Vec3, pos: IVec3, view_proj: &Mat4) {
    let rocks = Rocks::at(pos);
    let place = |p: Vec3| pos.as_vec3() + p / GRID as f32;
    let filled = |cell: IVec3| rocks.stone_in(cell).is_some();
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
                if rocks.is_hit(place(middle), to_eye.normalize_or_zero(), to_eye.length()) {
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

/// When it is, how warm it is, and why.
fn surroundings(sim: &Sim) -> Vec<(String, Color)> {
    let (heat, hour) = (&sim.heat, sim.hour());
    let outdoors = heat.outdoors.round() as i32;
    let minute = hour.fract() * 60.0;
    let mut lines = vec![(format!("Day {}, {:02}:{:02}", sim.day(), hour as u32, minute as u32), WHITE)];
    let mut line = |text: String, color| lines.push((text, color));
    match heat.room() {
        Ok(room) => {
            line(format!("Indoors {}°, outdoors {}°", room.temperature.round() as i32, outdoors), WHITE);
            if room.is_smoky() {
                let has = room.cells.len();
                line(format!("Smoke! Too small for a fire: {has} blocks of air, needs {SMOKY_ROOM}"), RED);
            }
            match room.fires {
                0 => line("No fire in this room".into(), GRAY),
                1 => line("A fire heats this room".into(), ORANGE),
                n => line(format!("{n} fires heat this room"), ORANGE),
            }
            if room.roof_strain >= 0.6 {
                line("The roof creaks under the snow. Shovel it off!".into(), RED);
            }
            if let Some((wall, share)) = room.worst_wall() {
                if room.kept_by_snow >= 0.01 {
                    let kept = room.kept_by_snow * 100.0;
                    line(format!("Snow against the walls and roof keeps in {kept:.0}% of the heat"), BLUE);
                }
                line(format!("{:.0}% of the heat is lost through {}", share * 100.0, wall.name()), GRAY);
            }
        }
        Err(open) => {
            line(format!("Outdoors {outdoors}°"), WHITE);
            if heat.fire_warmth >= 0.5 {
                line(format!("+{:.0}° from the fire. It'd heat a closed room", heat.fire_warmth), ORANGE);
            }
            match open {
                Open::Sky => {}
                Open::Leak(p) => line(format!("Under cover, but open {}", whereabouts(sim, p)), GRAY),
                Open::TooBig => line("Under cover, but not a closed room".into(), GRAY),
            }
        }
    }
    match sim.snowfall() {
        s if s > 0.6 => line("It's snowing hard".into(), BLUE),
        s if s > 0.0 => line("It's snowing".into(), BLUE),
        _ => {}
    }
    if heat.in_water {
        line("The water is icy".into(), BLUE);
    }
    match warming(heat.felt()) {
        rate if rate < -0.4 => line("You're freezing".into(), BLUE),
        rate if rate < 0.0 => line("You're getting colder".into(), BLUE),
        _ if sim.vitals.warmth < 99.0 => line("You're warming up".into(), ORANGE),
        _ => line("You're warm".into(), GREEN),
    }
    lines
}

/// Where something is, as the player looks: "3 blocks to the left".
fn whereabouts(sim: &Sim, p: IVec3) -> String {
    let to = p.as_vec3() + 0.5 - sim.player.pos;
    let (sin, cos) = sim.player.yaw.sin_cos();
    let (right, ahead) = (to.x * cos + to.z * sin, to.x * sin - to.z * cos);
    let direction = match () {
        _ if to.y - 1.0 > right.abs().max(ahead.abs()) => "above",
        _ if right.abs() > ahead.abs() => ["to the left", "to the right"][usize::from(right > 0.0)],
        _ => ["behind you", "ahead"][usize::from(ahead > 0.0)],
    };
    let distance = to.length().round().max(1.0);
    format!("{distance} block{} {direction}", if distance == 1.0 { "" } else { "s" })
}

fn vitals(ui: &mut Painter, sim: &Sim) {
    let v = sim.vitals;
    let bars = [("Health", v.health, RED), ("Warmth", v.warmth, ORANGE), ("Food", v.food, GREEN)];
    let top = ui.size.y - 46.0;
    ui.rect(6.0, top - 5.0, 136.0, 45.0, SHADE);
    for (i, (name, value, color)) in bars.into_iter().enumerate() {
        let y = top + i as f32 * 13.0;
        ui.text(11.0, y, name, if value < 25.0 { RED } else { WHITE });
        ui.rect(66.0, y, 70.0, 8.0, [0, 0, 0, 160]);
        ui.rect(66.0, y, (70.0 * value / 100.0).ceil(), 8.0, color);
    }
}

const SLOT: f32 = 26.0;

fn carried(ui: &mut Painter, sim: &Sim) {
    let stacks = sim.inventory.stacks();
    // As many as fit, around the selected one.
    let fit = (((ui.size.x - 150.0) / SLOT) as usize).max(1);
    let first = (sim.inventory.selected() + 1).saturating_sub(fit);
    let shown = stacks.len().min(fit);
    let left = (150.0 + (ui.size.x - 150.0 - shown as f32 * SLOT) / 2.0).round();
    let top = ui.size.y - SLOT - 6.0;
    for (i, &(item, count)) in stacks.iter().enumerate().skip(first).take(fit) {
        let x = left + (i - first) as f32 * SLOT;
        let selected = i == sim.inventory.selected();
        if selected {
            ui.rect(x - 1.0, top - 1.0, SLOT, SLOT, YELLOW);
        }
        ui.rect(x, top, SLOT - 2.0, SLOT - 2.0, if selected { [40, 44, 48, 255] } else { SHADE });
        ui.boxed(Vec2::new(x + 4.0, top + 2.0), Vec2::splat(16.0), Some(textures::icon(item)), [255; 4]);
        if count > 1 {
            let text = count.to_string();
            let at = x + SLOT - 3.0 - text.len() as f32 * LETTER;
            ui.text(at + 1.0, top + 16.0, &text, [0, 0, 0, 255]);
            ui.text(at, top + 15.0, &text, WHITE);
        }
        if selected {
            let name = item.name();
            let width = name.len() as f32 * LETTER;
            let x = (x + SLOT / 2.0 - width / 2.0).round().clamp(150.0, ui.size.x - width - 6.0);
            ui.text(x + 1.0, top - 12.0, name, [0, 0, 0, 255]);
            ui.text(x, top - 13.0, name, WHITE);
        }
    }
}

fn crafting(ui: &mut Painter, sim: &Sim, selected: usize) {
    const ROW: f32 = 22.0;
    let (width, height) = (400.0, RECIPES.len() as f32 * ROW + 46.0);
    let (x, y) = (((ui.size.x - width) / 2.0).round(), ((ui.size.y - height) / 2.0).round());
    ui.rect(x, y, width, height, [14, 18, 22, 252]);
    ui.text(x + 10.0, y + 9.0, "Craft", WHITE);
    let amount = |(item, count): (Item, u32)| format!("{count} {}", item.name());
    for (i, recipe) in RECIPES.iter().enumerate() {
        let top = y + 24.0 + i as f32 * ROW;
        let color = if sim.inventory.can_craft(recipe) { WHITE } else { GRAY };
        if i == selected {
            ui.rect(x + 4.0, top, width - 8.0, ROW - 2.0, [70, 80, 60, 255]);
        }
        ui.boxed(Vec2::new(x + 10.0, top + 2.0), Vec2::splat(16.0), Some(textures::icon(recipe.makes.0)), [255; 4]);
        ui.text(x + 34.0, top + 6.0, &amount(recipe.makes), color);
        let needs: Vec<_> = recipe.needs.iter().map(|&n| amount(n)).collect();
        ui.text(x + 190.0, top + 6.0, &format!("from {}", needs.join(", ")), color);
    }
    ui.text(x + 10.0, y + height - 14.0, "W/S: choose   Click: craft   E: close", GRAY);
}
