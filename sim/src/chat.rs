//! What players say to each other, and who came, left or died. Everyone hears all of it, however far away, and it's not saved.

use crate::Character;
use crate::animals::Kind;
use crate::character::{checked_up_to, type_up_to};
use crate::death::Death;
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

/// What someone is told that they died of, with what the player who killed them is called, if one did and that's known.
pub(crate) fn with_killer(death: Death, killer: Option<&str>) -> String {
    died_to("you", death, killer).unwrap_or_else(|| death.told())
}

/// What others are told when someone with this name died, and who killed them, as in `with_killer`.
pub(crate) fn died(name: &str, death: Death, killer: Option<&str>) -> String {
    died_to(name, death, killer).unwrap_or_else(|| someone_died(name, &death.told()))
}

/// The same if it was a player whose name is known. Any of the names may have a "you" in it.
fn died_to(name: &str, death: Death, killer: Option<&str>) -> Option<String> {
    Some(format!("{} killed {name}.", killer.filter(|_| death == Death::Player)?))
}

/// The same for an animal, which may have a name.
pub(crate) fn animal_died(name: Option<&str>, kind: Kind, death: Death, killer: Option<&str>) -> String {
    let Some(name) = name else {
        let told = died(&format!("a tame {}", kind.name()), death, killer);
        let mut letters = told.chars();
        return letters.next().into_iter().flat_map(char::to_uppercase).chain(letters).collect();
    };
    died(name, death, killer)
}

/// What everyone is told when tame animals, which may have names, will soon starve. It's one message however many there are,
/// or a herd would push all else out of the chat.
pub(crate) fn animals_starve(all: &[(Option<&str>, Kind)]) -> Option<String> {
    let named = all.iter().find_map(|(name, _)| *name);
    Some(match (named, all) {
        (_, []) => return None,
        (Some(name), [_]) => format!("{name} is starving."),
        (None, [(_, kind)]) => format!("A tame {} is starving.", kind.name()),
        (Some(name), [_, _]) => format!("{name} and another tame animal are starving."),
        (Some(name), _) => format!("{name} and {} other tame animals are starving.", all.len() - 1),
        (None, _) => format!("{} tame animals are starving.", all.len()),
    })
}

/// What others are told, from what that one is `told`.
fn someone_died(name: &str, told: &str) -> String {
    let Some(what) = told.strip_prefix("You ") else { return told.replace("you", name) };
    let what = what.replace("your", "their");
    match what.strip_prefix("were ") {
        Some(what) => format!("{name} was {what}"),
        None => format!("{name} {what}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::death::Hazard;

    #[test]
    fn others_hear_what_someone_died_of() {
        for (death, told) in [
            (Hazard::Cold.into(), "Zoë froze to death."),
            (Hazard::Fall.into(), "Zoë fell to their death."),
            (Hazard::FallingBlock.into(), "Zoë was crushed."),
            (Hazard::Smoke.into(), "Zoë choked on smoke."),
            (Hazard::Water.into(), "Zoë drowned."),
            (Hazard::Command.into(), "Zoë was struck down."),
            (Death::Animal(Kind::Wolf), "Wolves killed Zoë."),
            (Death::Animal(Kind::Bear), "A bear killed Zoë."),
            (Death::Player, "Another player killed Zoë."),
            (Death::OwnWeapon, "Zoë died of their own weapon."),
            (Hazard::Bees.into(), "Bees stung Zoë to death."),
            (Death::Unknown, "Zoë died."),
        ] {
            assert_eq!(died("Zoë", death, None), told);
        }
        assert_eq!(died("Zoë", Death::Player, Some("Your youth")), "Your youth killed Zoë.");
        assert_eq!(with_killer(Death::Player, Some("Your youth")), "Your youth killed you.");
        assert_eq!(with_killer(Hazard::Fall.into(), None), "You fell to your death.");
    }

    #[test]
    fn others_hear_what_an_animal_died_of() {
        for (name, death, told) in [
            (Some("Bella"), Death::Animal(Kind::Bear), "A bear killed Bella."),
            (Some("bella"), Hazard::Hunger.into(), "bella starved."),
            (Some("Bella"), Hazard::Age.into(), "Bella died of old age."),
            (None, Death::Animal(Kind::Wolf), "Wolves killed a tame deer."),
            (None, Death::Animal(Kind::Eagle), "An eagle killed a tame deer."),
            (None, Hazard::Cold.into(), "A tame deer froze to death."),
        ] {
            assert_eq!(animal_died(name, Kind::Deer, death, None), told);
        }
        assert_eq!(animal_died(Some("Bella"), Kind::Deer, Death::Player, Some("Max")), "Max killed Bella.");
    }

    #[test]
    fn one_message_says_how_many_animals_starve() {
        let (bella, max, sheep) = ((Some("Bella"), Kind::Deer), (Some("Max"), Kind::Wolf), (None, Kind::Sheep));
        for (all, told) in [
            (&[bella][..], "Bella is starving."),
            (&[sheep], "A tame sheep is starving."),
            (&[sheep, bella], "Bella and another tame animal are starving."),
            (&[bella, max, sheep], "Bella and 2 other tame animals are starving."),
            (&[sheep; 12], "12 tame animals are starving."),
        ] {
            assert_eq!(animals_starve(all).as_deref(), Some(told));
        }
        assert_eq!(animals_starve(&[]), None);
    }

    #[test]
    fn messages_are_only_letters_and_only_so_long() {
        assert_eq!(checked_message("  Hello,\n Zoë! \u{1f43b}").as_deref(), Some("Hello, Zoë!"));
        assert_eq!(checked_message(&"a".repeat(1000)).unwrap().len(), LONGEST_MESSAGE);
        assert_eq!([" ", "\n", "\u{1f43b}"].map(checked_message), [const { None }; 3]);
    }
}
