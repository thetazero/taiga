//! What's typed after a slash, in worlds with cheats on: `/weather rain`.

use crate::hud::{GRAY, LETTER, PANEL, Painter, WHITE};
use glam::Vec2;
use taiga_sim::{Action, Forced};

/// The one there is.
const WEATHER: &str = "/weather ";
const LONGEST: usize = 32;
/// How high a row of what it could become is.
const ROW: f32 = 11.0;

pub struct Command(String);

impl Default for Command {
    fn default() -> Self {
        Self("/".into())
    }
}

impl Command {
    pub fn type_in(&mut self, text: &str) {
        let room = LONGEST - self.0.chars().count();
        self.0.extend(text.chars().filter(|c| c.is_ascii_graphic() || *c == ' ').take(room));
    }

    /// Returns whether there's still something.
    pub fn erase(&mut self) -> bool {
        self.0.pop();
        !self.0.is_empty()
    }

    /// The kinds of weather that it could still become. Everything, until it's clear that it won't be one.
    fn kinds(&self) -> Vec<&'static str> {
        if WEATHER.starts_with(&*self.0) {
            return Forced::NAMES.to_vec();
        }
        let Some(kind) = self.0.strip_prefix(WEATHER) else { return Vec::new() };
        // As in other games.
        let kind = kind.trim_start();
        let kind = kind.strip_prefix("set ").unwrap_or(kind).trim_start().to_lowercase();
        Forced::NAMES.into_iter().filter(|name| name.starts_with(kind.trim_end())).collect()
    }

    /// Finish the word, if there's only one it could be.
    pub fn complete(&mut self) {
        match &self.kinds()[..] {
            [kind] => self.0 = format!("{WEATHER}{kind}"),
            [] => {}
            _ if WEATHER.starts_with(&*self.0) => self.0 = WEATHER.into(),
            _ => {}
        }
    }

    /// What to do, if it's anything. The first that it could be counts if it's all there.
    pub fn action(&self) -> Option<Action> {
        let is_all = |kind: &&&str| self.0.trim_end().to_lowercase().ends_with(**kind);
        let kinds = self.kinds();
        let kind = kinds.iter().find(is_all)?;
        self.0.starts_with(WEATHER).then(|| Action::Conjure((*kind).into()))
    }

    pub fn paint(&self, ui: &mut Painter) {
        let kinds = self.kinds();
        let rows = kinds.len().div_ceil(3) as f32;
        let size = Vec2::new(LONGEST as f32 * LETTER + 9.0, 18.0 + rows * ROW + if rows > 0.0 { 4.0 } else { 0.0 });
        let at = Vec2::new((ui.size.x - size.x) / 2.0, ui.size.y / 2.0 + 24.0).round();
        ui.boxed(at - 1.0, size + 2.0, None, GRAY);
        let [r, g, b, _] = PANEL;
        ui.boxed(at, size, None, [r, g, b, 255]);
        let text = at + Vec2::new(4.0, 5.0);
        ui.text(text.x, text.y, &self.0, WHITE);
        ui.rect(text.x + self.0.chars().count() as f32 * LETTER, text.y - 1.0, 1.0, LETTER + 2.0, WHITE);
        for (i, kind) in kinds.into_iter().enumerate() {
            // Three in a row.
            let at = text + Vec2::new((i % 3) as f32 * 11.0 * LETTER, 16.0 + (i / 3) as f32 * ROW);
            ui.text(at.x, at.y, kind, GRAY);
        }
    }

    /// One that's been typed already.
    pub fn of(text: &str) -> Self {
        Self(text.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_of_weather_can_be_typed() {
        for kind in Forced::NAMES {
            for text in [
                format!("/weather {kind}"),
                format!("/weather set {kind} "),
                format!("/weather {}", kind.to_uppercase()),
            ] {
                assert_eq!(Command::of(&text).action(), Some(Action::Conjure(kind.into())), "{text}");
            }
        }
        for text in ["/", "/weather", "/weather ", "/weather sno", "/weather frogs", "/time rain", "rain"] {
            assert_eq!(Command::of(text).action(), None, "{text}");
        }
    }

    #[test]
    fn words_can_be_finished() {
        let finished = |text: &str| {
            let mut command = Command::of(text);
            command.complete();
            command.0
        };
        assert_eq!(finished("/w"), "/weather ");
        assert_eq!(finished("/weather bl"), "/weather blizzard");
        assert_eq!(finished("/weather s"), "/weather s");
        assert_eq!(finished("/x"), "/x");
    }

    #[test]
    fn it_only_gets_so_long() {
        let mut command = Command::default();
        command.type_in(&"weather\n".repeat(9));
        assert_eq!(command.0.len(), LONGEST);
        assert!((1..LONGEST).all(|_| command.erase()) && !command.erase());
    }
}
