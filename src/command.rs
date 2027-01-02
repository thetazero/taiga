//! What's typed after a slash by those who have cheats: `/weather rain`, or `/tp Zoë`.

use crate::hud::{GRAY, LETTER, PANEL, Painter, WHITE};
use glam::Vec2;
use taiga_sim::animals::Kind;
use taiga_sim::chat::type_message;
use taiga_sim::ops::{self, Names, Order};
use taiga_sim::{Action, Block, Forced};

const WEATHER: &str = "/weather ";
/// How many letters show. If there are more, it's the end of them.
const LETTERS: usize = 44;
/// How high a row of what it could become is, and how many go in one, and at all.
const ROW: f32 = 11.0;
const IN_ROW: usize = 3;
const MOST: usize = 18;

/// What a command does.
#[derive(PartialEq, Debug)]
pub enum Does {
    Act(Action),
    /// Something for the server, which knows all players.
    Order(ops::Command),
}

pub struct Command {
    typed: String,
    /// Whether they may do what's only for ops.
    is_op: bool,
    /// Whom it could be about, once the server has told.
    names: Names,
}

/// Something that it could become: how that shows, and all that would be typed then.
#[derive(PartialEq, Debug)]
struct Choice {
    shows: String,
    typed: String,
}

/// Whether a name begins with what was typed, in small or big letters.
fn begins(name: &str, typed: &str) -> bool {
    name.to_lowercase().starts_with(&typed.to_lowercase())
}

impl Command {
    pub fn new(is_op: bool) -> Self {
        Self::of("/", is_op, Names::default())
    }

    /// One that's been typed already.
    pub fn of(typed: &str, is_op: bool, names: Names) -> Self {
        Self { typed: typed.into(), is_op, names }
    }

    pub fn learn(&mut self, names: Names) {
        self.names = names;
    }

    pub fn type_in(&mut self, text: &str) {
        type_message(&mut self.typed, text);
    }

    /// Returns whether there's still something.
    pub fn erase(&mut self) -> bool {
        self.typed.pop();
        !self.typed.is_empty()
    }

    /// The order that was typed, and what's after it.
    fn order(&self) -> Option<(Order, &str)> {
        let (name, rest) = self.typed.strip_prefix('/')?.split_once(' ')?;
        let order = Order::ALL.into_iter().find(|order| order.name() == name)?;
        (self.is_op || !order.is_for_ops()).then_some((order, rest.trim_start()))
    }

    /// The kinds of weather that it could still become.
    fn kinds(&self) -> Vec<&'static str> {
        let Some(kind) = self.typed.strip_prefix(WEATHER) else { return Vec::new() };
        // As in other games.
        let kind = kind.trim_start();
        let kind = kind.strip_prefix("set ").unwrap_or(kind).trim_start().to_lowercase();
        Forced::NAMES.into_iter().filter(|name| name.starts_with(kind.trim_end())).collect()
    }

    /// The names that it could still become: of the first player, or if that one's there, of the second. Or those of animals.
    fn names(&self, order: Order, who: &str) -> Vec<Choice> {
        let Names { known, here, ops, banned } = &self.names;
        let kinds: Vec<_>;
        let all = match order {
            Order::Teleport | Order::Ban | Order::Op => known,
            Order::Kill | Order::Kick => here,
            Order::Spawn => {
                let egg = Block::RarogEgg.name();
                kinds = Kind::ALL.iter().map(|kind| kind.name()).chain([egg]).map(String::from).collect();
                &kinds
            }
            Order::Unban => banned,
            Order::Deop => ops,
        };
        let first = [(String::new(), who)].into_iter();
        let second = all.iter().filter(|_| order == Order::Teleport).filter_map(|name| {
            let rest = who.get(name.len()..).filter(|rest| rest.starts_with(' ') && begins(who, name))?;
            Some((format!("{name} "), rest.trim_start()))
        });
        let choices = first.chain(second).flat_map(|(before, typed)| {
            let fits = all.iter().filter(move |name| begins(name, typed));
            fits.map(move |name| Choice { shows: name.clone(), typed: format!("/{} {before}{name}", order.name()) })
        });
        choices.collect()
    }

    /// All that it could still become.
    fn choices(&self) -> Vec<Choice> {
        if let Some((order, who)) = self.order() {
            return self.names(order, who);
        }
        if self.typed.starts_with(WEATHER) {
            let choice = |kind: &str| Choice { shows: kind.into(), typed: format!("{WEATHER}{kind}") };
            return self.kinds().into_iter().map(choice).collect();
        }
        let orders = Order::ALL.into_iter().filter(|order| self.is_op || !order.is_for_ops());
        let all = std::iter::once(WEATHER.trim().to_string()).chain(orders.map(|order| format!("/{}", order.name())));
        let fits = all.filter(|name| name.starts_with(&self.typed));
        fits.map(|name| Choice { typed: format!("{name} "), shows: name }).collect()
    }

    /// Finish the word or the name, if there's only one it could be.
    pub fn complete(&mut self) {
        if let [only] = &mut self.choices()[..] {
            self.typed = std::mem::take(&mut only.typed);
        }
    }

    /// What to do, if it's anything. The first kind of weather that it could be counts if it's all there.
    pub fn does(&self) -> Option<Does> {
        if let Some((order, who)) = self.order() {
            let who = who.trim().to_string();
            return (!who.is_empty()).then_some(Does::Order(ops::Command { order, who }));
        }
        let is_all = |kind: &&&str| self.typed.trim_end().to_lowercase().ends_with(**kind);
        let kinds = self.kinds();
        kinds.iter().find(is_all).map(|kind| Does::Act(Action::Conjure((*kind).into())))
    }

    pub fn paint(&self, ui: &mut Painter) {
        let mut choices = self.choices();
        choices.truncate(MOST);
        let longest = choices.iter().map(|choice| choice.shows.chars().count()).max().unwrap_or(0);
        let in_row = (LETTERS / (longest + 1)).clamp(1, IN_ROW);
        let rows = choices.len().div_ceil(in_row) as f32;
        let size = Vec2::new(LETTERS as f32 * LETTER + 9.0, 18.0 + rows * ROW + if rows > 0.0 { 4.0 } else { 0.0 });
        let at = Vec2::new((ui.size.x - size.x) / 2.0, ui.size.y / 2.0 + 24.0).round();
        ui.boxed(at - 1.0, size + 2.0, None, GRAY);
        let [r, g, b, _] = PANEL;
        ui.boxed(at, size, None, [r, g, b, 255]);
        let text = at + Vec2::new(4.0, 5.0);
        // The end of it, with room for the next letter.
        let count = self.typed.chars().count();
        let typed: String = self.typed.chars().skip((count + 1).saturating_sub(LETTERS)).collect();
        ui.text(text.x, text.y, &typed, WHITE);
        ui.rect(text.x + typed.chars().count() as f32 * LETTER, text.y - 1.0, 1.0, LETTER + 2.0, WHITE);
        let wide = (LETTERS / in_row) as f32 * LETTER;
        for (i, choice) in choices.iter().enumerate() {
            let at = text + Vec2::new((i % in_row) as f32 * wide, 16.0 + (i / in_row) as f32 * ROW);
            ui.text(at.x, at.y, &choice.shows, GRAY);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use taiga_sim::chat::LONGEST_MESSAGE;

    fn of(typed: &str, is_op: bool) -> Command {
        let all = |names: &[&str]| names.iter().map(ToString::to_string).collect();
        let names = Names {
            known: all(&["Bo", "Bo the 2nd", "Max", "Zoë"]),
            here: all(&["Bo", "Zoë"]),
            ops: all(&["Zoë"]),
            banned: all(&["Max"]),
        };
        Command::of(typed, is_op, names)
    }

    #[test]
    fn every_kind_of_weather_can_be_typed() {
        for kind in Forced::NAMES {
            for text in [
                format!("/weather {kind}"),
                format!("/weather set {kind} "),
                format!("/weather {}", kind.to_uppercase()),
            ] {
                assert_eq!(of(&text, false).does(), Some(Does::Act(Action::Conjure(kind.into()))), "{text}");
            }
        }
        for text in ["/", "/weather", "/weather ", "/weather sno", "/weather frogs", "/time rain", "rain"] {
            assert_eq!(of(text, false).does(), None, "{text}");
        }
    }

    #[test]
    fn orders_are_for_the_server_and_most_only_for_ops() {
        for order in Order::ALL {
            let text = format!("/{}  Bo the 2nd ", order.name());
            let does = Does::Order(ops::Command { order, who: "Bo the 2nd".into() });
            assert_eq!(of(&text, true).does(), Some(does));
            assert_eq!(of(&text, false).does().is_some(), !order.is_for_ops(), "{text}");
            assert_eq!(of(&format!("/{} ", order.name()), true).does(), None);
        }
    }

    #[test]
    fn words_and_names_can_be_finished() {
        for (typed, finished) in [
            ("/w", "/weather "),
            ("/weather bl", "/weather blizzard"),
            ("/weather s", "/weather s"),
            ("/x", "/x"),
            ("/t", "/tp "),
            // That could be /kill or /kick.
            ("/ki", "/ki"),
            ("/tp z", "/tp Zoë"),
            ("/tp bo", "/tp bo"),
            ("/tp zoë m", "/tp Zoë Max"),
            ("/tp Bo the 2nd z", "/tp Bo the 2nd Zoë"),
            // Only those who are here, or on that list.
            ("/kill b", "/kill Bo"),
            ("/kick m", "/kick m"),
            ("/spawn mo", "/spawn moose"),
            ("/spawn Great", "/spawn great tit"),
            ("/spawn s", "/spawn s"),
            ("/unban ", "/unban Max"),
            ("/deop ", "/deop Zoë"),
        ] {
            let mut command = of(typed, true);
            command.complete();
            assert_eq!(command.typed, finished);
        }
        let mut command = of("/unb", false);
        command.complete();
        assert_eq!(command.typed, "/unb", "only ops can");
    }

    #[test]
    fn it_only_gets_so_long() {
        let mut command = Command::new(false);
        command.type_in(&"weather\n".repeat(20));
        assert_eq!(command.typed.len(), LONGEST_MESSAGE);
        assert!((1..LONGEST_MESSAGE).all(|_| command.erase()) && !command.erase());
    }
}
