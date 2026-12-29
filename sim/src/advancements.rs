//! What players earn, once each, when their `stats` reach something. There's a set of them in `advancements.json`, and whoever runs
//! a server can have others instead, in a file of their own: see `docs/advancements.md`.
//!
//! A player who has one is known by its name. So one that's new is earned at once by whoever has done what it takes.

use crate::stats::{Stat, Stats};
use crate::{Item, Sim};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::{Arc, LazyLock};

const DEFAULT: &str = include_str!("advancements.json");
/// The most letters in the name of one, so that it fits on the screen.
pub const LONGEST_ADVANCEMENT: usize = 26;
/// The most items that one gives of a kind.
const MOST_GIVEN: u32 = 1000;
/// The most kinds of items, so that they fit next to its name.
const MOST_KINDS: usize = 3;

/// What a stat has to get to.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Goal {
    pub stat: Stat,
    /// Only of this, or altogether.
    pub of: Option<String>,
    pub reaches: f64,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Advancement {
    pub name: String,
    /// All of these have to be reached.
    pub when: Vec<Goal>,
    pub gives: Vec<(Item, u32)>,
    /// Whether everyone is told who earned it.
    pub announce: bool,
}

/// All that can be earned in a world, in the order that they're shown in.
#[derive(Clone, PartialEq, Debug)]
pub struct Advancements(Arc<Vec<Advancement>>);

/// A file of them. What isn't known in it is probably a typo.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
    /// For those that don't say.
    #[serde(default = "yes")]
    announce: bool,
    advancements: Vec<WrittenOne>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenOne {
    name: String,
    when: Vec<WrittenGoal>,
    #[serde(default)]
    gives: Vec<WrittenGift>,
    announce: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenGoal {
    stat: String,
    of: Option<String>,
    reaches: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenGift {
    item: String,
    #[serde(default = "one")]
    count: u32,
}

fn yes() -> bool {
    true
}

fn one() -> u32 {
    1
}

impl WrittenGoal {
    fn read(self) -> Result<Goal, String> {
        let Self { stat: name, of, reaches } = self;
        let stat = Stat::named(&name).ok_or_else(|| {
            let known: Vec<_> = Stat::ALL.into_iter().map(Stat::name).collect();
            format!("there's no stat \"{name}\", only {}", known.join(", "))
        })?;
        if let Some(of) = of.as_ref().filter(|of| !stat.is_of(of)) {
            return Err(format!("\"{name}\" isn't counted of \"{of}\""));
        }
        if !(reaches.is_finite() && reaches > 0.0) {
            return Err(format!("\"{name}\" has to reach more than 0"));
        }
        Ok(Goal { stat, of, reaches })
    }
}

impl WrittenOne {
    fn read(self, announce: bool) -> Result<Advancement, String> {
        let Self { name, when, gives, announce: own } = self;
        if name.trim().is_empty() || name.chars().count() > LONGEST_ADVANCEMENT {
            return Err(format!("a name needs 1 to {LONGEST_ADVANCEMENT} letters"));
        }
        if when.is_empty() {
            return Err("it doesn't say when it's earned".into());
        }
        if gives.len() > MOST_KINDS {
            return Err(format!("it can give {MOST_KINDS} kinds of items at most"));
        }
        let gift = |WrittenGift { item, count }: WrittenGift| {
            if !(1..=MOST_GIVEN).contains(&count) {
                return Err(format!("it can give 1 to {MOST_GIVEN} of an item"));
            }
            Ok((Item::named(&item).ok_or_else(|| format!("there's no item \"{item}\""))?, count))
        };
        Ok(Advancement {
            when: when.into_iter().map(WrittenGoal::read).collect::<Result<_, _>>()?,
            gives: gives.into_iter().map(gift).collect::<Result<_, _>>()?,
            announce: own.unwrap_or(announce),
            name,
        })
    }
}

impl Advancement {
    /// Whether that's enough for it, given how much there is of a stat, of something or altogether.
    pub fn is_reached(&self, total: impl Fn(Stat, Option<&str>) -> f64) -> bool {
        self.when.iter().all(|goal| total(goal.stat, goal.of.as_deref()) >= goal.reaches)
    }
}

impl Default for Advancements {
    fn default() -> Self {
        static ALL: LazyLock<Advancements> =
            LazyLock::new(|| Advancements::parse(DEFAULT).expect("a test checks that they can be read"));
        ALL.clone()
    }
}

impl Advancements {
    pub fn all(&self) -> &[Advancement] {
        &self.0
    }

    fn parse(text: &str) -> Result<Self, String> {
        // Some editors on Windows put that at the start.
        let written: Written = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
        let mut all: Vec<Advancement> = Vec::new();
        for one in written.advancements {
            let name = one.name.clone();
            let one = one.read(written.announce).map_err(|error| format!("\"{name}\": {error}"))?;
            if all.iter().any(|other| other.name == name) {
                return Err(format!("there are two called \"{name}\""));
            }
            all.push(one);
        }
        Ok(Self(Arc::new(all)))
    }

    /// Those in this file.
    pub fn load(file: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(file).map_err(|error| error.to_string());
        text.and_then(|text| Self::parse(&text))
            .map_err(|error| format!("couldn't read the advancements in {}: {error}", file.display()))
    }
}

/// What a client is told of its player, once it asks.
#[derive(Clone, PartialEq, Default, Debug, Serialize, Deserialize)]
pub struct Feats {
    pub stats: Stats,
    /// All that there are, and whether they have each.
    pub advancements: Vec<(Advancement, bool)>,
}

/// What everyone is told. In a world of their own, someone may not have chosen a name.
fn told(name: &str, is_alone: bool, advancement: &str) -> String {
    let who = match name {
        "" if is_alone => "You",
        "" => "Someone",
        name => name,
    };
    format!("{who} earned an advancement: {advancement}.")
}

impl Sim {
    pub fn feats(&self) -> Feats {
        let all = self.advancements.all().iter();
        let advancements = all.map(|a| (a.clone(), self.earned.contains(&a.name))).collect();
        Feats { stats: self.all_stats(), advancements }
    }

    /// Give the player what they've earned by now.
    pub(crate) fn earn(&mut self) {
        let all = self.advancements.clone();
        for new in all.all().iter() {
            if self.earned.contains(&new.name) || !new.is_reached(|stat, of| self.total(stat, of)) {
                continue;
            }
            self.earned.insert(new.name.clone());
            new.gives.iter().for_each(|&(item, count)| self.inventory.add(item, count));
            if new.announce {
                self.to_say.push(told(&self.character.name, self.is_alone(), &new.name));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Input, made};

    #[test]
    fn those_that_come_with_the_game_can_be_read() {
        let all = Advancements::default();
        let has = |stat, of: Option<&str>| {
            all.all().iter().flat_map(|a| &a.when).any(|goal| goal.stat == stat && goal.of.as_deref() == of)
        };
        assert!(has(Stat::Around, Some("north to south")) && has(Stat::Killed, Some("ice dragon")));
        assert!(has(Stat::Smelted, Some("copper ingot")) && all.all().iter().all(|a| a.announce));
    }

    fn one(text: &str) -> Result<Advancements, String> {
        Advancements::parse(&format!(r#"{{"advancements": [{text}]}}"#))
    }

    #[test]
    fn what_makes_no_sense_in_a_file_is_told() {
        assert!(one(r#"{"name": "A", "when": [{"stat": "walked", "reaches": 1}]}"#).is_ok());
        for (wrong, why) in [
            (r#"{"name": "", "when": [{"stat": "walked", "reaches": 1}]}"#, "letters"),
            (r#"{"name": "A", "when": []}"#, "when"),
            (r#"{"name": "A", "when": [{"stat": "flown", "reaches": 1}]}"#, "only played"),
            (r#"{"name": "A", "when": [{"stat": "killed", "of": "unicorn", "reaches": 1}]}"#, "unicorn"),
            (r#"{"name": "A", "when": [{"stat": "walked", "reaches": 0}]}"#, "more than 0"),
            (r#"{"name": "A", "when": [{"stat": "walked", "reach": 1}]}"#, "reach"),
            (r#"{"name": "A", "when": [{"stat": "died", "reaches": 1}], "gives": [{"item": "luck"}]}"#, "luck"),
            (
                r#"{"name": "A", "when": [{"stat": "died", "reaches": 1}]}, {"name": "A", "when": [{"stat": "died", "reaches": 2}]}"#,
                "two",
            ),
        ] {
            let error = one(wrong).unwrap_err();
            assert!(error.contains(why), "{error}");
        }
    }

    #[test]
    fn who_is_told_of() {
        assert_eq!(told("Zoë", false, "Ahoy"), "Zoë earned an advancement: Ahoy.");
        assert_eq!(told("", true, "Ahoy"), "You earned an advancement: Ahoy.");
        assert_eq!(told("", false, "Ahoy"), "Someone earned an advancement: Ahoy.");
    }

    #[test]
    fn each_is_earned_once_with_what_it_gives_and_told_unless_it_is_not_to_be() {
        let mut sim = made::sim(1, 1);
        sim.advancements = one(
            r#"{"name": "Both", "when": [{"stat": "died", "reaches": 2}, {"stat": "killed", "of": "deer", "reaches": 1}],
                "gives": [{"item": "stick", "count": 3}]},
               {"name": "Quiet", "when": [{"stat": "killed", "reaches": 2}], "announce": false}"#,
        )
        .unwrap();
        let sticks = |sim: &Sim| sim.inventory.count(Item::Stick);
        let before = sticks(&sim);
        sim.stats.add_of(Stat::Killed, "deer", 1.0);
        sim.earn();
        assert!(sim.earned.is_empty());
        sim.times_died = 2;
        sim.stats.add_of(Stat::Killed, "wolf", 1.0);
        // It's looked at every second.
        (0..61).for_each(|_| sim.tick(&Input::default()));
        sim.earn();
        assert_eq!(sticks(&sim), before + 3);
        assert_eq!(sim.to_say, ["You earned an advancement: Both."]);
        assert!(sim.feats().advancements.iter().all(|(_, has)| *has));
    }
}
