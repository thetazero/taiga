//! Who's on the server, which shows as long as Tab is held.

use crate::hud::{LETTER, Painter, SHADE, TIME, WHITE};
use taiga_sim::Sim;
use taiga_sim::character::LONGEST_NAME;

/// How many names go under each other before there's another column, and how many of those there's room for.
const ROWS: usize = 12;
const COLUMNS: usize = 4;
const ROW: f32 = 13.0;
/// The longest name, and the gap after it.
const COLUMN: f32 = (LONGEST_NAME + 1) as f32 * LETTER;

pub fn paint(ui: &mut Painter, sim: &Sim) {
    let names = names(sim);
    let rows = rows(names.len());
    let columns = names.len().div_ceil(rows) as f32;
    let (width, height) = (columns * COLUMN + LETTER, rows.min(names.len()) as f32 * ROW + 6.0);
    let left = ((ui.size.x - width) / 2.0).round();
    ui.rect(left, TIME, width, height, SHADE);
    for (i, name) in names.iter().enumerate() {
        let (column, row) = ((i / rows) as f32, (i % rows) as f32);
        ui.text(left + LETTER + column * COLUMN, TIME + 5.0 + row * ROW, name, WHITE);
    }
}

/// What everyone's called who's there, in order.
pub fn names(sim: &Sim) -> Vec<String> {
    sorted(sim.everyone().map(|p| p.character.name.clone()).collect())
}

/// By name, whatever the case. Those who haven't chosen one come last.
fn sorted(mut names: Vec<String>) -> Vec<String> {
    names.sort_by_cached_key(|name| (name.is_empty(), name.to_lowercase()));
    names.iter_mut().filter(|name| name.is_empty()).for_each(|name| *name = "Someone".into());
    names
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
        let names = ["bo", "", "Zoë", "Ada"].map(String::from).to_vec();
        assert_eq!(sorted(names), ["Ada", "bo", "Zoë", "Someone"]);
    }

    #[test]
    fn a_hundred_players_fit_in_the_smallest_window() {
        assert_eq!([1, 12, 48, 49].map(rows), [12, 12, 12, 13]);
        assert_eq!(scale(SMALLEST), 1.0);
        let (width, height) = (COLUMNS as f32 * COLUMN + LETTER, rows(100) as f32 * ROW + 6.0);
        assert!(width < SMALLEST.0 as f32 && TIME + height < SMALLEST.1 as f32, "{width} by {height}");
    }
}
