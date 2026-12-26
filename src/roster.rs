//! Who's on the server, which shows as long as Tab is held.

use crate::hud::{GRAY, LETTER, Painter, SHADE, TIME, WHITE};
use crate::map::{SMALL, small_skull};
use glam::Vec2;
use taiga_sim::Sim;
use taiga_sim::character::LONGEST_NAME;

/// How many names go under each other before there's another column, and how many of those there's room for.
const ROWS: usize = 12;
const COLUMNS: usize = 3;
const ROW: f32 = 13.0;
/// How often someone died goes up to this.
const MOST: u32 = 999;
/// The longest name, a skull with a number, and the gaps after both.
const COLUMN: f32 = (LONGEST_NAME + 6) as f32 * LETTER;

pub fn paint(ui: &mut Painter, sim: &Sim) {
    let players = players(sim);
    let rows = rows(players.len());
    let columns = players.len().div_ceil(rows) as f32;
    let (width, height) = (columns * COLUMN + LETTER, rows.min(players.len()) as f32 * ROW + 6.0);
    let left = ((ui.size.x - width) / 2.0).round();
    ui.rect(left, TIME, width, height, SHADE);
    for (i, (name, died)) in players.iter().enumerate() {
        let (column, row) = ((i / rows) as f32, (i % rows) as f32);
        let (x, y) = (left + LETTER + column * COLUMN, TIME + 5.0 + row * ROW);
        ui.text(x, y, name, WHITE);
        if *died > 0 {
            let died = died.min(&MOST).to_string();
            let x = x + COLUMN - LETTER * (died.len() + 1) as f32;
            ui.text(x, y, &died, GRAY);
            small_skull(ui, Vec2::new(x - SMALL - 2.0, y - 1.0));
        }
    }
}

/// What everyone's called who's there, in order, and how often they died.
pub fn players(sim: &Sim) -> Vec<(String, u32)> {
    sorted(sim.everyone().map(|p| (p.character.name.clone(), p.times_died)).collect())
}

/// By name, whatever the case. Those who haven't chosen one come last.
fn sorted(mut players: Vec<(String, u32)>) -> Vec<(String, u32)> {
    players.sort_by_cached_key(|(name, _)| (name.is_empty(), name.to_lowercase()));
    players.iter_mut().filter(|(name, _)| name.is_empty()).for_each(|(name, _)| *name = "Someone".into());
    players
}

/// How many go under each other, of so many.
fn rows(count: usize) -> usize {
    count.div_ceil(COLUMNS).max(ROWS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hud::{SMALLEST, scale};

    #[test]
    fn names_are_sorted_and_everyone_has_one() {
        let players = [("bo", 2), ("", 1), ("Zoë", 0), ("Ada", 3)].map(|(name, died)| (name.into(), died));
        let shown = [("Ada", 3), ("bo", 2), ("Zoë", 0), ("Someone", 1)].map(|(name, died)| (name.into(), died));
        assert_eq!(sorted(players.into()), shown);
    }

    #[test]
    fn eighty_players_fit_in_the_smallest_window() {
        assert_eq!([1, 12, 36, 37].map(rows), [12, 12, 12, 13]);
        assert_eq!(scale(SMALLEST), 1.0);
        let (width, height) = (COLUMNS as f32 * COLUMN + LETTER, rows(80) as f32 * ROW + 6.0);
        assert!(width < SMALLEST.0 as f32 && TIME + height < SMALLEST.1 as f32, "{width} by {height}");
    }
}
