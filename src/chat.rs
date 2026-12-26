//! What players say to each other, and who came, left or died: in the bottom left, for a few seconds, or as long as something
//! is being typed.

use crate::hud::{Color, LETTER, Painter, SHADE, VITALS_AND_BEDS, WHITE, YELLOW, text_field};
use glam::Vec2;
use std::collections::VecDeque;
use std::time::{Duration, Instant};
use taiga_sim::chat::Said;

/// How long something shows, and how much of that it fades for.
const SHOWS: Duration = Duration::from_secs(10);
const FADES: Duration = Duration::from_secs(2);
/// How many rows show at most, and how high each is.
const ROWS: usize = 10;
const ROW: f32 = 11.0;
/// How many letters go in a row.
const LETTERS: usize = 44;
const WIDTH: f32 = LETTERS as f32 * LETTER + 10.0;
const LEFT: f32 = 6.0;
/// How far under the middle of the screen it has to stay, where the crosshair is, and what shows when the player dies.
const UNDER_MIDDLE: f32 = 12.0;

/// What was said lately, and when it got here.
#[derive(Default)]
pub struct Chat(VecDeque<(Instant, Said)>);

impl Chat {
    pub fn hear(&mut self, said: Vec<Said>) {
        let now = Instant::now();
        self.0.extend(said.into_iter().map(|said| (now, said)));
        // Each takes a row or more.
        self.0.drain(..self.0.len().saturating_sub(ROWS));
    }

    /// With what's being typed under it, if anything is.
    pub fn paint(&self, ui: &mut Painter, typed: Option<&str>) {
        let mut y = ui.size.y - VITALS_AND_BEDS.y - ROW - 3.0;
        if let Some(typed) = typed {
            ui.rect(LEFT, y - 2.0, WIDTH, ROW + 1.0, SHADE);
            // The end of it, with room for the next letter.
            let end: String = typed.chars().skip((typed.chars().count() + 1).saturating_sub(LETTERS)).collect();
            text_field(ui, Vec2::new(LEFT + 5.0, y), "Message", &end);
            y -= ROW + 3.0;
        }
        let mut left = room(y, ui.size.y);
        for (at, said) in self.0.iter().rev() {
            let shown = if typed.is_some() { 1.0 } else { shown(at.elapsed()) };
            let color = if matches!(said, Said::Event(_)) { YELLOW } else { WHITE };
            for row in rows(&said.to_string()).iter().rev() {
                if left == 0 || shown == 0.0 {
                    return;
                }
                ui.rect(LEFT, y - 2.0, WIDTH, ROW, faded(SHADE, shown));
                ui.text(LEFT + 5.0, y, row, faded(color, shown));
                (y, left) = (y - ROW, left - 1);
            }
        }
    }
}

/// How many rows there's room for, from the lowest at `y` up, on a screen this high.
fn room(y: f32, height: f32) -> usize {
    let above = (y - 2.0 - height / 2.0 - UNDER_MIDDLE) / ROW;
    if above < 0.0 { 0 } else { (above as usize + 1).min(ROWS) }
}

/// How much is still seen of what was said this long ago, 0 to 1.
fn shown(ago: Duration) -> f32 {
    (SHOWS.saturating_sub(ago).as_secs_f32() / FADES.as_secs_f32()).min(1.0)
}

fn faded([r, g, b, a]: Color, shown: f32) -> Color {
    [r, g, b, (f32::from(a) * shown) as u8]
}

/// What goes in each row: whole words, unless one is longer than that.
fn rows(text: &str) -> Vec<String> {
    let letters: Vec<char> = text.chars().collect();
    let (mut rest, mut rows) = (&letters[..], Vec::new());
    while rest.len() > LETTERS {
        let space = rest[..=LETTERS].iter().rposition(|&c| c == ' ').filter(|&i| i > 0);
        let (row, after) = rest.split_at(space.unwrap_or(LETTERS));
        rows.push(row.iter().collect());
        rest = if space.is_some() { &after[1..] } else { after };
    }
    rows.push(rest.iter().collect());
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_said_fades_after_a_while() {
        assert_eq!([0, 8, 9, 10, 60].map(|s| shown(Duration::from_secs(s))), [1.0, 1.0, 0.5, 0.0, 0.0]);
    }

    #[test]
    fn long_messages_take_more_rows() {
        assert_eq!(rows("Hello"), ["Hello"]);
        let text = "wolves ".repeat(14);
        let split = rows(text.trim());
        assert!(split.len() == 3 && split.iter().all(|row| row.len() <= LETTERS && !row.starts_with(' ')), "{split:?}");
        assert_eq!(split.join(" "), text.trim());
        let word = "a".repeat(LETTERS + 1);
        assert_eq!(rows(&word), [&word[1..], "a"]);
    }

    #[test]
    fn it_stays_under_the_middle_of_the_screen() {
        assert_eq!([(664.0, 800.0), (264.0, 400.0), (200.0, 400.0)].map(|(y, height)| room(y, height)), [10, 5, 0]);
        let highest = 264.0 - 4.0 * ROW - 2.0;
        assert!(highest >= 200.0 + UNDER_MIDDLE && highest - ROW < 200.0 + UNDER_MIDDLE);
    }

    #[test]
    fn only_the_last_few_are_kept() {
        let mut chat = Chat::default();
        chat.hear((0..50).map(|i| Said::Event(i.to_string())).collect());
        assert_eq!((chat.0.len(), &chat.0[ROWS - 1].1), (ROWS, &Said::Event("49".into())));
    }
}
