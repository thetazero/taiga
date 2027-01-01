//! What players say to each other, and who came, left or died. Everyone hears all of it, however far away, and it's not saved.

use crate::Character;
use crate::animals::Kind;
use crate::character::{checked_up_to, type_up_to};
use crate::damage::ANOTHER_PLAYER;
use serde::{Deserialize, Serialize};
use std::fmt;

/// The most letters in a message.
pub const LONGEST_MESSAGE: usize = 100;

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Said {
    /// By someone who's called that.
    Message { name: String, text: String },
    /// What happened to someone.
    Event(String),
}

impl fmt::Display for Said {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Message { name, text } => write!(f, "{name}: {text}"),
            Self::Event(what) => write!(f, "{what}"),
        }
    }
}

/// Add to a message what can be in one, and fits.
pub fn type_message(message: &mut String, text: &str) {
    type_up_to(LONGEST_MESSAGE, message, text);
}

/// A message as others may get it, whatever a client says. None if there's nothing in it.
pub(crate) fn checked_message(text: &str) -> Option<String> {
    let checked = checked_up_to(LONGEST_MESSAGE, text);
    (!checked.is_empty()).then_some(checked)
}

/// What to call someone, who may not have chosen a name.
pub(crate) fn called(character: &Character) -> &str {
    if character.name.is_empty() { "Someone" } else { &character.name }
}

/// What someone died of, with what the player who killed them is called, if one did and that's known.
pub(crate) fn with_killer(death: &str, killer: Option<&str>) -> String {
    match (death.strip_prefix(ANOTHER_PLAYER), killer) {
        (Some(did), Some(killer)) => format!("{killer}{did}"),
        _ => death.into(),
    }
}

/// What others are told when someone with this name died, from what that one is told, as in `vitals`, and who killed them, as
/// in `with_killer`.
pub(crate) fn died(name: &str, death: &str, killer: Option<&str>) -> String {
    // Any of the names may have a "you" in it.
    with_killer(&someone_died(name, death), killer)
}

/// The same for an animal, which may have a name.
pub(crate) fn animal_died(name: Option<&str>, kind: Kind, death: &str, killer: Option<&str>) -> String {
    let Some(name) = name else {
        let told = died(&format!("a tame {}", kind.name()), death, killer);
        let mut letters = told.chars();
        return letters.next().into_iter().flat_map(char::to_uppercase).chain(letters).collect();
    };
    died(name, death, killer)
}

fn someone_died(name: &str, death: &str) -> String {
    let Some(what) = death.strip_prefix("You ") else { return death.replace("you", name) };
    let what = what.replace("your", "their");
    match what.strip_prefix("were ") {
        Some(what) => format!("{name} was {what}"),
        None => format!("{name} {what}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animals::{KILLED_BY_BEAR, KILLED_BY_EAGLE, KILLED_BY_WOLVES};
    use crate::bees::STUNG;
    use crate::damage::{KILLED_BY_OWN, KILLED_BY_PLAYER};
    use crate::vitals::{AGED, CHOKED, CRUSHED, FELL, FROZE, STARVED, STRUCK_DOWN};

    #[test]
    fn others_hear_what_someone_died_of() {
        for (death, told) in [
            (FROZE, "Zoë froze to death."),
            (FELL, "Zoë fell to their death."),
            (CRUSHED, "Zoë was crushed."),
            (CHOKED, "Zoë choked on smoke."),
            (STRUCK_DOWN, "Zoë was struck down."),
            (KILLED_BY_WOLVES, "Wolves killed Zoë."),
            (KILLED_BY_BEAR, "A bear killed Zoë."),
            (KILLED_BY_PLAYER, "Another player killed Zoë."),
            (KILLED_BY_OWN, "Zoë died of their own weapon."),
            (STUNG, "Bees stung Zoë to death."),
        ] {
            assert_eq!(died("Zoë", death, None), told);
        }
        assert_eq!(died("Zoë", KILLED_BY_PLAYER, Some("Your youth")), "Your youth killed Zoë.");
        assert_eq!(with_killer(KILLED_BY_PLAYER, Some("Your youth")), "Your youth killed you.");
        assert_eq!(with_killer(FELL, None), FELL);
    }

    #[test]
    fn others_hear_what_an_animal_died_of() {
        for (name, death, told) in [
            (Some("Bella"), KILLED_BY_BEAR, "A bear killed Bella."),
            (Some("bella"), STARVED, "bella starved."),
            (Some("Bella"), AGED, "Bella died of old age."),
            (None, KILLED_BY_WOLVES, "Wolves killed a tame deer."),
            (None, KILLED_BY_EAGLE, "An eagle killed a tame deer."),
            (None, FROZE, "A tame deer froze to death."),
        ] {
            assert_eq!(animal_died(name, Kind::Deer, death, None), told);
        }
        assert_eq!(animal_died(Some("Bella"), Kind::Deer, KILLED_BY_PLAYER, Some("Max")), "Max killed Bella.");
    }

    #[test]
    fn messages_are_only_letters_and_only_so_long() {
        assert_eq!(checked_message("  Hello,\n Zoë! \u{1f43b}").as_deref(), Some("Hello, Zoë!"));
        assert_eq!(checked_message(&"a".repeat(1000)).unwrap().len(), LONGEST_MESSAGE);
        assert_eq!([" ", "\n", "\u{1f43b}"].map(checked_message), [const { None }; 3]);
    }
}
