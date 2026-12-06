//! The main menu and its pages, and the one shown while paused.

use crate::hud::{self, GRAY, LETTER, Painter, RED, SHADE, WHITE};
use crate::worlds::{self, Saved};
use glam::Vec2;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Page {
    Main,
    Load,
    Settings,
    Paused,
}

/// What a button does.
#[derive(Clone, PartialEq, Debug)]
pub enum Action {
    Show(Page),
    NewWorld,
    Load(PathBuf),
    Resume,
    /// Save, and go to the main menu.
    Leave,
    Quit,
}

pub struct Menu {
    page: Page,
    worlds: Vec<Saved>,
    /// Which button.
    selected: usize,
    /// How many worlds are scrolled past.
    scrolled: usize,
    /// What went wrong, if something did.
    pub error: Option<String>,
}

struct Button {
    label: String,
    /// On its right.
    note: String,
    action: Action,
}

const WIDTH: f32 = 280.0;
const ROW: f32 = 26.0;
const BUTTON_HEIGHT: f32 = 22.0;
/// How many worlds are shown at once.
const MAX_WORLDS: usize = 8;

impl Menu {
    pub fn new(page: Page) -> Self {
        let worlds = if page == Page::Load { worlds::list(Path::new(worlds::FOLDER)) } else { Vec::new() };
        Self { page, worlds, selected: 0, scrolled: 0, error: None }
    }

    pub fn page(&self) -> Page {
        self.page
    }

    fn buttons(&self) -> Vec<Button> {
        let button = |label: &str, action| Button { label: label.into(), note: String::new(), action };
        match self.page {
            Page::Main => vec![
                button("New world", Action::NewWorld),
                button("Load world", Action::Show(Page::Load)),
                button("Settings", Action::Show(Page::Settings)),
                button("Quit", Action::Quit),
            ],
            Page::Load => {
                let world = |w: &Saved| Button {
                    label: w.name.chars().take(22).collect(),
                    note: w.day.map_or_else(String::new, |day| format!("Day {day}")),
                    action: Action::Load(w.path.clone()),
                };
                let back = button("Back", Action::Show(Page::Main));
                self.worlds.iter().map(world).chain([back]).collect()
            }
            Page::Settings => vec![button("Back", Action::Show(Page::Main))],
            Page::Paused => {
                vec![button("Keep playing", Action::Resume), button("Save and go to main menu", Action::Leave)]
            }
        }
    }

    /// What Escape does.
    pub fn back(&self) -> Option<Action> {
        match self.page {
            Page::Main => None,
            Page::Load | Page::Settings => Some(Action::Show(Page::Main)),
            Page::Paused => Some(Action::Resume),
        }
    }

    pub fn selected(&self) -> Action {
        self.buttons().swap_remove(self.selected).action
    }

    /// Select another button, further down.
    pub fn step(&mut self, by: i32) {
        self.selected = (self.selected as i32 + by).rem_euclid(self.buttons().len() as i32) as usize;
        if self.selected < self.worlds.len() {
            self.scrolled = self.scrolled.clamp((self.selected + 1).saturating_sub(MAX_WORLDS), self.selected);
        }
    }

    /// Scroll the worlds.
    pub fn scroll(&mut self, by: i32) {
        let most = self.worlds.len().saturating_sub(MAX_WORLDS);
        self.scrolled = self.scrolled.saturating_add_signed(by as isize).min(most);
        if self.selected < self.worlds.len() {
            self.selected = self.selected.clamp(self.scrolled, self.scrolled + MAX_WORLDS - 1);
        }
    }

    /// Select the button at a pixel of a window of this size. Returns whether there is one.
    pub fn point(&mut self, at: Vec2, window: (u32, u32)) -> bool {
        let at = at / hud::scale(window);
        let on = |&(_, p): &(usize, Vec2)| at.cmpge(p).all() && at.cmplt(p + Vec2::new(WIDTH, BUTTON_HEIGHT)).all();
        let found = self.places(Painter::new(window).size).into_iter().find(on);
        if let Some((i, _)) = found {
            self.selected = i;
        }
        found.is_some()
    }

    /// The buttons that are shown, and their top left corners.
    fn places(&self, size: Vec2) -> Vec<(usize, Vec2)> {
        let worlds = self.worlds.len();
        let shown = (self.scrolled..worlds.min(self.scrolled + MAX_WORLDS)).chain(worlds..self.buttons().len());
        let shown: Vec<_> = shown.collect();
        let corner = Vec2::new((size.x - WIDTH) / 2.0, (size.y - shown.len() as f32 * ROW) / 2.0 + 20.0).round();
        shown.into_iter().enumerate().map(|(row, i)| (i, corner + Vec2::new(0.0, row as f32 * ROW))).collect()
    }

    pub fn paint(&self, ui: &mut Painter) {
        let size = ui.size;
        ui.rect(0.0, 0.0, size.x, size.y, [10, 14, 18, 110]);
        let buttons = self.buttons();
        let places = self.places(size);
        let top = places[0].1.y;
        let (title, letter) = match self.page {
            Page::Main => ("TAIGA", 6.0),
            Page::Load => ("Load world", 2.0),
            Page::Settings => ("Settings", 2.0),
            Page::Paused => ("Paused", 2.0),
        };
        let x = ((size.x - title.len() as f32 * LETTER * letter) / 2.0).round();
        let y = top - 24.0 - LETTER * letter;
        ui.big_text(x + letter / 2.0, y + letter / 2.0, letter, title, [0, 0, 0, 200]);
        ui.big_text(x, y, letter, title, WHITE);
        if self.page == Page::Load && self.worlds.is_empty() {
            ui.centered(top - 18.0, "No saved worlds yet", GRAY);
        }
        for &(i, p) in &places {
            let color = if i == self.selected { [70, 80, 60, 255] } else { SHADE };
            ui.rect(p.x, p.y, WIDTH, BUTTON_HEIGHT, color);
            let Button { label, note, .. } = &buttons[i];
            // Worlds are a list; the rest are in the middle.
            let indent = if i < self.worlds.len() { 10.0 } else { (WIDTH - label.len() as f32 * LETTER) / 2.0 };
            ui.text(p.x + indent, p.y + 7.0, label, WHITE);
            ui.text(p.x + WIDTH - 10.0 - note.len() as f32 * LETTER, p.y + 7.0, note, GRAY);
        }
        if self.worlds.len() > MAX_WORLDS {
            // Where in the list this is.
            let (per_world, p) = (MAX_WORLDS as f32 * ROW / self.worlds.len() as f32, places[0].1);
            let length = MAX_WORLDS as f32 * per_world - (ROW - BUTTON_HEIGHT);
            ui.rect(p.x + WIDTH + 4.0, p.y + self.scrolled as f32 * per_world, 3.0, length, GRAY);
        }
        if let Some(error) = &self.error {
            let bottom = places.last().map_or(top, |p| p.1.y) + ROW;
            // What fits across.
            let fit = ((size.x / LETTER) as usize).saturating_sub(4);
            ui.centered(bottom + 8.0, &error.chars().take(fit).collect::<String>(), RED);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_worlds(count: usize) -> Menu {
        let world = |i| Saved::test(&format!("World {i}"));
        Menu { worlds: (0..count).map(world).collect(), ..Menu { page: Page::Load, ..Menu::new(Page::Main) } }
    }

    #[test]
    fn every_world_can_be_reached() {
        let mut menu = with_worlds(20);
        for i in 0..20 {
            assert_eq!(menu.selected(), Action::Load(format!("World {i}").into()));
            assert!(menu.places(Vec2::new(640.0, 400.0)).iter().any(|p| p.0 == i));
            menu.step(1);
        }
        assert_eq!(menu.selected(), Action::Show(Page::Main));
        menu.step(1);
        assert_eq!(menu.selected(), Action::Load("World 0".into()));
        assert_eq!(menu.scrolled, 0);
    }

    #[test]
    fn pointing_selects_what_is_there() {
        let mut menu = with_worlds(20);
        let window = (1280, 800);
        menu.scroll(100);
        for (i, p) in menu.places(Painter::new(window).size) {
            assert!(menu.point((p + 5.0) * hud::scale(window), window));
            assert_eq!(menu.selected, i);
        }
        assert!(!menu.point(Vec2::ZERO, window));
    }
}
