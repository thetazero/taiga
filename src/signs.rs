//! What's written on signs, and typing it.

use crate::hud::{GRAY, LETTER, PANEL, Painter, WHITE, strokes};
use crate::light::Lights;
use crate::mesh::{Lit, Vertex};
use crate::textures;
use glam::{IVec3, Vec2, Vec3};
use taiga_sim::shape::{SIGN_FACE, sign_board};
use taiga_sim::signs::{LETTERS, ROWS, rows, type_on};
use taiga_sim::{Point, Sim};
use winit::keyboard::PhysicalKey;

/// How far away it's drawn, in blocks. Farther off, the letters are too small to read.
const SEEN: f32 = 32.0;
/// How big a pixel of a letter is, and how high a row, in blocks.
const PIXEL: f32 = 0.86 / (LETTERS as f32 * LETTER);
const ROW: f32 = 0.11;
/// How far it's in front of the board, so that it doesn't flicker.
const OUT: f32 = 0.004;

pub fn paint(sim: &Sim, lights: &Lights, eye: Point) -> Vec<Vertex> {
    let mut out = Vec::new();
    for (&p, text) in sim.signs.iter().filter(|(p, _)| eye.distance(p.as_vec3()) < SEEN) {
        let Some(sign) = sim.world.at(p).and_then(|block| block.sign()) else { continue };
        let (middle, turn) = sign_board(sign);
        let front = p.as_vec3() + middle + turn.z_axis * (SIGN_FACE.z + OUT);
        // It's only on the front.
        if sim.world.buried(p) >= 8 || (eye - front.into()).dot(turn.z_axis) <= 0.0 {
            continue;
        }
        let lit = Lit::at(sim, lights, p, p.as_vec3() + 0.5).times(0.5);
        for [from, to] in marks(text) {
            let corners = [(from.x, from.y), (to.x, from.y), (to.x, to.y), (from.x, to.y)];
            out.extend(corners.map(|(x, y)| lit.vertex(front + turn * Vec3::new(x, y, 0.0), [8, 8], textures::CHAR)));
        }
    }
    out
}

/// What's painted on a board: from the lower left corner to the upper right one of each stroke, from its middle.
fn marks(text: &str) -> Vec<[Vec2; 2]> {
    let rows = rows(text, LETTERS);
    let mut marks = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        let left = -(row.chars().count() as f32) * LETTER * PIXEL / 2.0;
        let top = ((rows.len() as f32 / 2.0 - i as f32) * ROW) - (ROW - LETTER * PIXEL) / 2.0;
        for (j, c) in row.chars().enumerate() {
            marks.extend(strokes(c).into_iter().map(|[right, down, length]| {
                let from = Vec2::new(left + (j as f32 * LETTER + right) * PIXEL, top - (down + 1.0) * PIXEL);
                [from, from + Vec2::new(length, 1.0) * PIXEL]
            }));
        }
    }
    marks
}

/// How high a row is while it's typed, in units.
const TYPED_ROW: f32 = 11.0;
/// How far the bottom of what's typed is from that of the screen, with the hint and the hotbar under it.
const OVER_HOTBAR: f32 = 66.0;
const HINT: &str = "Enter: next row   Esc: done";

/// What's being written on a sign.
#[derive(Default)]
pub struct Writing {
    pub at: IVec3,
    pub text: String,
    /// What it said before.
    was: String,
    /// The keys that were pressed since this opened.
    pressed: Vec<PhysicalKey>,
}

impl Writing {
    /// On the sign that's here. It starts with what that says now.
    pub fn of(sim: &Sim, at: IVec3) -> Self {
        let was = sim.signs.get(&at).cloned().unwrap_or_default();
        Self { at, text: was.clone(), was, pressed: Vec::new() }
    }

    /// Whether a key that's pressed, or that repeats as it's held, is for this. One that's held since before isn't: it may
    /// be for walking.
    pub fn takes(&mut self, key: PhysicalKey, repeats: bool) -> bool {
        if !repeats && !self.pressed.contains(&key) {
            self.pressed.push(key);
        }
        self.pressed.contains(&key)
    }

    /// What it says now, if that's something else than before. Or else someone who only looks would undo what others write
    /// meanwhile.
    pub fn changed(&self) -> Option<String> {
        (self.text != self.was).then(|| self.text.clone())
    }

    pub fn type_in(&mut self, text: &str) {
        type_on(&mut self.text, text);
    }

    pub fn paint(&self, ui: &mut Painter) {
        let size = Vec2::new(LETTERS as f32 * LETTER + 13.0, ROWS as f32 * TYPED_ROW + 9.0);
        // Over the hotbar, so that the sign can still be seen.
        let at = Vec2::new((ui.size.x - size.x) / 2.0, ui.size.y - size.y - OVER_HOTBAR).round();
        ui.boxed(at - 1.0, size + 2.0, None, GRAY);
        let [r, g, b, _] = PANEL;
        ui.boxed(at, size, None, [r, g, b, 255]);
        let rows = rows(&self.text, LETTERS);
        let middle = ui.size.x / 2.0;
        let mut end = Vec2::ZERO;
        for (i, row) in rows.iter().enumerate() {
            let width = row.chars().count() as f32 * LETTER;
            let (x, y) = ((middle - width / 2.0).round(), at.y + 6.0 + i as f32 * TYPED_ROW);
            ui.text(x, y, row, WHITE);
            end = Vec2::new(x + width, y);
        }
        ui.rect(end.x, end.y - 1.0, 1.0, LETTER + 2.0, WHITE);
        ui.centered(at.y + size.y + 7.0, HINT, GRAY);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winit::keyboard::KeyCode;

    #[test]
    fn keys_held_since_before_are_not_typed() {
        let mut writing = Writing::default();
        let [w, shift] = [KeyCode::KeyW, KeyCode::ShiftLeft].map(PhysicalKey::Code);
        assert!(!writing.takes(w, true));
        // That others are pressed changes nothing.
        assert!(writing.takes(shift, false) && !writing.takes(w, true));
        assert!(writing.takes(w, false) && writing.takes(w, true));
    }

    #[test]
    fn only_what_was_changed_is_written() {
        let mut writing = Writing { text: "Home".into(), was: "Home".into(), ..Writing::default() };
        assert_eq!(writing.changed(), None);
        writing.type_in("s");
        assert_eq!(writing.changed().as_deref(), Some("Homes"));
    }

    #[test]
    fn all_that_fits_is_on_the_board() {
        let full = ["Ågj_|WM@"; ROWS].join("\n");
        for text in ["i", &full, &"W".repeat(ROWS * LETTERS)] {
            let marks = marks(text);
            assert!(!marks.is_empty());
            for corner in marks.into_iter().flatten() {
                assert!(corner.x.abs() < SIGN_FACE.x && corner.y.abs() < SIGN_FACE.y, "{text}: {corner}");
            }
        }
    }
}
