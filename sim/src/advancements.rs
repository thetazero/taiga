//! What players earn, once each, when their `stats` reach something. There's a set of them in `advancements.json`, and whoever runs
//! a server can have others instead, in a file of their own: see `docs/advancements.md`.
//!
//! A player who has one is known by its name. So one that's new is earned at once by whoever has done what it takes.

use crate::stats::{By, Stat, Stats};
use crate::{Item, Sim, signs};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::{Arc, LazyLock};

const DEFAULT: &str = include_str!("advancements.json");
/// The screen shows the name of one in so many rows, of so many letters.
pub const NAME_ROWS: usize = 2;
pub const NAME_LETTERS: usize = 11;
/// The most letters in the name of a line of them, so that it fits, too.
pub const LONGEST_LINE: usize = 16;
/// How many of a line can be side by side, so that they fit in the smallest window.
pub const MOST_ABREAST: usize = 3;
/// The most that one can take, so that the screen has room to say them all.
pub const MOST_GOALS: usize = 3;
/// The most items that one gives of a kind.
const MOST_GIVEN: u32 = 1000;
/// The most kinds of items, so that they fit in a row.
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
    pub icon: Item,
    /// Which of its line it's shown under. It can be earned before that one.
    pub after: Option<usize>,
    /// All of these have to be reached.
    pub when: Vec<Goal>,
    pub gives: Vec<(Item, u32)>,
    /// Whether everyone is told who earned it.
    pub announce: bool,
}

/// Some that lead from one to the next.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Line {
    pub name: String,
    pub icon: Item,
    pub advancements: Vec<Advancement>,
}

impl Line {
    /// Where each is shown: how far across, where 1 is as wide as one of them, and how many are above it.
    pub fn places(&self) -> Vec<(f32, usize)> {
        /// Those under it go first, side by side, and it's in the middle above them.
        fn put(line: &Line, i: usize, down: usize, places: &mut [(f32, usize)], next: &mut f32) {
            let under: Vec<_> = (i + 1..places.len()).filter(|&j| line.advancements[j].after == Some(i)).collect();
            under.iter().for_each(|&j| put(line, j, down + 1, places, next));
            let across = match under[..] {
                [first, .., last] => (places[first].0 + places[last].0) / 2.0,
                [only] => places[only].0,
                [] => std::mem::replace(next, *next + 1.0),
            };
            places[i] = (across, down);
        }
        let (mut places, mut next) = (vec![(0.0, 0); self.advancements.len()], 0.0);
        for (i, _) in self.advancements.iter().enumerate().filter(|(_, one)| one.after.is_none()) {
            put(self, i, 0, &mut places, &mut next);
        }
        places
    }
}

/// All that can be earned in a world, in the order that they're shown in.
#[derive(Clone, PartialEq, Debug)]
pub struct Advancements(Arc<Vec<Line>>);

/// A file of them. What isn't known in it is probably a typo.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
    /// For those that don't say.
    #[serde(default = "yes")]
    announce: bool,
    lines: Vec<WrittenLine>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenLine {
    name: String,
    icon: String,
    advancements: Vec<WrittenOne>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenOne {
    name: String,
    icon: Option<String>,
    after: Option<String>,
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

fn item(name: &str) -> Result<Item, String> {
    Item::named(name).ok_or_else(|| format!("there's no item \"{name}\""))
}

/// Whether a name isn't empty, and takes no more than so many rows of so many letters.
fn check_name(name: &str, rows: usize, letters: usize) -> Result<(), String> {
    let fits = !name.trim().is_empty() && signs::rows(name, letters).len() <= rows;
    fits.then_some(()).ok_or_else(|| {
        format!("a name has to fit in {rows} row{} of {letters} letters", if rows == 1 { "" } else { "s" })
    })
}

impl WrittenLine {
    fn read(self, announce: bool) -> Result<Line, String> {
        check_name(&self.name, 1, LONGEST_LINE)?;
        let mut line = Line { icon: item(&self.icon)?, name: self.name, advancements: Vec::new() };
        for one in self.advancements {
            let name = one.name.clone();
            let one = one.read(announce, &line).map_err(|error| format!("\"{name}\": {error}"))?;
            line.advancements.push(one);
        }
        if line.places().iter().any(|&(across, _)| across > (MOST_ABREAST - 1) as f32) {
            return Err(format!("more than {MOST_ABREAST} are side by side in it"));
        }
        Ok(line)
    }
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
    /// `line` has those before it.
    fn read(self, announce: bool, line: &Line) -> Result<Advancement, String> {
        let Self { name, icon, after, when, gives, announce: own } = self;
        check_name(&name, NAME_ROWS, NAME_LETTERS)?;
        if when.is_empty() {
            return Err("it doesn't say when it's earned".into());
        }
        if when.len() > MOST_GOALS {
            return Err(format!("it can have {MOST_GOALS} goals at most"));
        }
        if gives.len() > MOST_KINDS {
            return Err(format!("it can give {MOST_KINDS} kinds of items at most"));
        }
        // Or it's shown as what it's about, if that's an item.
        let about = when.iter().filter(|goal| Stat::named(&goal.stat).is_some_and(|stat| stat.by() == By::Item));
        let about = about.filter_map(|goal| Item::named(goal.of.as_ref()?)).next();
        let icon = icon.map_or(Ok(about.unwrap_or(line.icon)), |icon| item(&icon))?;
        let after = after.map(|after| {
            let before = line.advancements.iter().position(|one| one.name == after);
            before.ok_or_else(|| format!("there's no \"{after}\" before it in its line"))
        });
        let gift = |WrittenGift { item: name, count }: WrittenGift| {
            if !(1..=MOST_GIVEN).contains(&count) {
                return Err(format!("it can give 1 to {MOST_GIVEN} of an item"));
            }
            Ok((item(&name)?, count))
        };
        Ok(Advancement {
            when: when.into_iter().map(WrittenGoal::read).collect::<Result<_, _>>()?,
            gives: gives.into_iter().map(gift).collect::<Result<_, _>>()?,
            announce: own.unwrap_or(announce),
            after: after.transpose()?,
            icon,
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
    pub fn all(&self) -> impl Iterator<Item = &Advancement> {
        self.0.iter().flat_map(|line| &line.advancements)
    }

    pub fn lines(&self) -> &[Line] {
        &self.0
    }

    fn parse(text: &str) -> Result<Self, String> {
        // Some editors on Windows put that at the start.
        let written: Written = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
        let mut lines = Vec::new();
        for line in written.lines {
            let name = line.name.clone();
            lines.push(line.read(written.announce).map_err(|error| format!("\"{name}\": {error}"))?);
        }
        let all = Self(Arc::new(lines));
        let mut names = BTreeSet::new();
        if let Some(again) = all.all().find(|one| !names.insert(&one.name)) {
            return Err(format!("there are two called \"{}\"", again.name));
        }
        Ok(all)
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
    /// All that there are: none in a world without them.
    pub lines: Vec<Line>,
    /// What those that they have are called.
    pub earned: BTreeSet<String>,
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
        let stats = self.all_stats();
        if !self.rules.advancements {
            return Feats { stats, ..Feats::default() };
        }
        Feats { stats, lines: self.advancements.lines().to_vec(), earned: self.entities.me.earned.clone() }
    }

    /// Give the player what they've earned by now, in a world with advancements.
    pub(crate) fn earn(&mut self) {
        if !self.rules.advancements {
            return;
        }
        let all = self.advancements.clone();
        for new in all.all() {
            if self.entities.me.earned.contains(&new.name) || !new.is_reached(|stat, of| self.total(stat, of)) {
                continue;
            }
            self.entities.me.earned.insert(new.name.clone());
            new.gives.iter().for_each(|&(item, count)| self.entities.me.inventory.add(item, count));
            if new.announce {
                self.around.to_say.push(told(&self.entities.me.character.name, self.is_alone(), &new.name));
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
            all.all().flat_map(|a| &a.when).any(|goal| goal.stat == stat && goal.of.as_deref() == of)
        };
        assert!(has(Stat::Around, Some("north to south")) && has(Stat::Killed, Some("ice dragon")));
        assert!(has(Stat::Smelted, Some("copper ingot")) && all.all().all(|a| a.announce));
    }

    fn one(text: &str) -> Result<Advancements, String> {
        Advancements::parse(&format!(r#"{{"lines": [{{"name": "L", "icon": "stick", "advancements": [{text}]}}]}}"#))
    }

    fn walk(name: u8, after: Option<u8>) -> String {
        let after = after.map(|after| format!(r#""after": "{}","#, after as char)).unwrap_or_default();
        format!(r#"{{"name": "{}", {after} "when": [{{"stat": "walked", "reaches": 1}}]}}"#, name as char)
    }

    #[test]
    fn those_that_come_after_one_are_side_by_side_under_it() {
        let all = [(b'A', None), (b'B', Some(b'A')), (b'C', Some(b'B')), (b'D', Some(b'A')), (b'E', None)];
        let all = one(&all.map(|(name, after)| walk(name, after)).join(",")).unwrap();
        assert_eq!(all.lines()[0].places(), [(0.5, 0), (0.0, 1), (0.0, 2), (1.0, 1), (2.0, 0)]);
    }

    #[test]
    fn each_has_an_icon_even_if_the_file_gives_none() {
        let icon =
            |goal: &str| one(&format!(r#"{{"name": "A", "when": [{goal}]}}"#)).unwrap().lines()[0].advancements[0].icon;
        assert_eq!(icon(r#"{"stat": "crafted", "of": "bow", "reaches": 1}"#), Item::Bow);
        assert_eq!(icon(r#"{"stat": "died", "reaches": 1}"#), Item::Stick);
    }

    #[test]
    fn what_makes_no_sense_in_a_file_is_told() {
        assert!(one(r#"{"name": "A", "when": [{"stat": "walked", "reaches": 1}]}"#).is_ok());
        for (wrong, why) in [
            (r#"{"name": "", "when": [{"stat": "walked", "reaches": 1}]}"#, "letters"),
            // Only 22 letters, but in three rows.
            (r#"{"name": "Knights of the big lake", "when": [{"stat": "walked", "reaches": 1}]}"#, "letters"),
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
            (r#"{"name": "A", "after": "B", "when": [{"stat": "died", "reaches": 1}]}"#, "before it"),
            (&(b'A'..b'E').map(|c| walk(c, None)).collect::<Vec<_>>().join(","), "side by side"),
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
        sim.rules.advancements = true;
        sim.advancements = one(
            r#"{"name": "Both", "when": [{"stat": "died", "reaches": 2}, {"stat": "killed", "of": "deer", "reaches": 1}],
                "gives": [{"item": "stick", "count": 3}]},
               {"name": "Quiet", "when": [{"stat": "killed", "reaches": 2}], "announce": false}"#,
        )
        .unwrap();
        let sticks = |sim: &Sim| sim.entities.me.inventory.count(Item::Stick);
        let before = sticks(&sim);
        sim.entities.me.stats.add_of(Stat::Killed, "deer", 1.0);
        sim.earn();
        assert!(sim.entities.me.earned.is_empty());
        sim.entities.me.times_died = 2;
        sim.entities.me.stats.add_of(Stat::Killed, "wolf", 1.0);
        // It's looked at every second.
        (0..61).for_each(|_| sim.tick(&Input::default()));
        sim.earn();
        assert_eq!(sticks(&sim), before + 3);
        assert_eq!(sim.to_say, ["You earned an advancement: Both."]);
        assert_eq!(sim.feats().earned.len(), 2);
    }

    #[test]
    fn a_world_without_them_only_counts() {
        let mut sim = made::sim(1, 1);
        assert!(!sim.rules.advancements);
        sim.entities.me.earned.insert("Ahoy".into());
        sim.entities.me.stats.add_of(Stat::Smelted, "copper ingot", 1.0);
        sim.earn();
        assert!(sim.entities.me.earned.len() == 1 && sim.to_say.is_empty());
        let Feats { stats, lines, earned } = sim.feats();
        assert!(lines.is_empty() && earned.is_empty() && stats.total(Stat::Smelted, None) == 1.0);
    }
}
