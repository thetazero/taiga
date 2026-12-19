//! What eats what, how it has young and what's faked, as a table and as a flowchart: `taiga ecology`.

use super::{Eggs, Food, Hours, Site, Species};
use crate::animals::Kind;
use crate::young::Life;
use std::fmt::Write;

const HEAD: [&str; 7] = ["Animal", "Eats", "Eaten by", "Young", "Lives, at most", "Stands", "Faked"];

const NOTES: &str = "
* marks food that isn't really in the world.
Greens are grass, shrubs, sedge and mushrooms.
Gnats live on cave fungi. Both come back all year, from nothing.
Only near you do animals eat crops, stored food and bait, or go for you.

Faked for all of them:
- Land that you come near for the first time already has animals on it.
- At the edge of the land you've been near, animals come from nowhere, about as many as leave.
- They need no mates.
";

impl Food {
    fn name(self) -> &'static str {
        match self {
            Food::Greens => "greens",
            Food::Berries => "berries",
            Food::Moss => "moss and lichen",
            Food::Fungi => "cave fungi",
            Food::Gnats => "gnats",
            Food::Bark { .. } => "bark and twigs",
            Food::Branches => "stored branches",
            Food::Crops => "crops",
            Food::Stores => "your stored food",
            Food::Bait => "bait",
            Food::MeatBait => "bait that's meat",
            Food::Tidbits => "seeds and insects",
            Food::Morsels => "small things in water",
            Food::Plenty => "always fed",
            Food::Prey { kind, .. } => kind.name(),
            Food::Player => "you",
        }
    }
}

/// Who eats an animal.
fn eaters(kind: Kind) -> Vec<String> {
    let you = match (kind.has_meat(), kind.nests().is_some()) {
        (true, true) => Some("you (its eggs too)"),
        (true, false) => Some("you"),
        (false, true) => Some("you (its eggs)"),
        (false, false) => None,
    };
    let hunters = Kind::ALL.into_iter().filter(|h| kind.is_hunted_by(*h)).map(|hunter| {
        let only_young = hunter.preys_on(kind, &Life::default()).is_none();
        format!("{}{}", hunter.name(), if only_young { " (young)" } else { "" })
    });
    hunters.chain(you.map(String::from)).collect()
}

fn eats(species: &Species) -> String {
    let marked = |f: &Food| match f {
        Food::Prey { only_young: true, .. } => format!("young {}", f.name()),
        _ => format!("{}{}", f.name(), if f.is_fake() { "*" } else { "" }),
    };
    let mut all = species.eats.iter().map(marked).collect::<Vec<_>>().join(", ");
    match species.hunts.as_ref().map(|h| h.hours) {
        Some(Hours::Day) => all += " (by day)",
        Some(Hours::Night) => all += " (at night)",
        _ => {}
    }
    if species.lean {
        all += "; greens don't make it fat";
    }
    if species.hibernates.is_some() {
        all += "; hibernates";
    }
    all
}

fn young(species: &Species) -> String {
    let y = &species.young;
    if y.a_day == 0.0 {
        return "none".into();
    }
    let when = if y.spring_only { "spring" } else { "spring and summer" };
    let what = match y.eggs {
        Eggs::Nest(_) => "eggs ",
        Eggs::None | Eggs::Faked => "",
    };
    let nest = match y.eggs {
        Eggs::Nest(Site::Ground) => "; nests on the ground",
        Eggs::Nest(Site::Shore) => "; nests on the shore",
        Eggs::Nest(Site::Branch) => "; nests on branches",
        Eggs::Nest(Site::Treetop) => "; nests in treetops",
        Eggs::Nest(Site::Lair) => "; nests in its lair",
        Eggs::None | Eggs::Faked => "",
    };
    let (fat, costs) = (y.fat * 100.0, y.costs * 100.0);
    format!("{} {what}a day in {when}, if {fat:.0}% fat; each costs {costs:.0}%{nest}", y.a_day)
}

fn fakes(species: &Species) -> String {
    let food = species.eats.iter().filter(|f| f.is_fake()).map(|f| match f {
        Food::Plenty => "food from nothing".to_string(),
        _ => format!("{} aren't there", f.name()),
    });
    let eggs = (species.young.eggs == Eggs::Faked).then(|| "born without eggs".to_string());
    let all: Vec<_> = food.chain(eggs).chain(species.fakes.iter().map(|f| f.to_string())).collect();
    all.join("; ")
}

/// The table, which is Markdown too.
pub fn table() -> String {
    let mut rows = vec![HEAD.map(String::from)];
    for kind in Kind::ALL.into_iter().filter(|k| k.multiplies()) {
        let s = kind.species();
        let (lives, stands) = (format!("{} years", s.lives), format!("{} °C", s.stands));
        rows.push([kind.name().into(), eats(s), eaters(kind).join(", "), young(s), lives, stands, fakes(s)]);
    }
    let widths: [usize; HEAD.len()] = std::array::from_fn(|i| rows.iter().map(|r| r[i].len()).max().unwrap_or(0));
    rows.insert(1, widths.map(|w| "-".repeat(w)));
    let mut out = String::new();
    for row in rows {
        for (cell, width) in row.iter().zip(widths) {
            let _ = write!(out, "| {cell:width$} ");
        }
        out += "|\n";
    }
    out + NOTES
}

/// The flowchart, for Graphviz. Arrows go from what's eaten to what eats it.
pub fn flowchart() -> String {
    let mut out = String::from(
        "digraph {\nrankdir=LR; ranksep=1.2; nodesep=0.15; bgcolor=white; node [fontname=Helvetica, style=filled];\nedge [color=\"#555555\"];\n\"you\" [shape=octagon, fillcolor=\"#f4d35e\"];\n",
    );
    for kind in Kind::ALL.into_iter().filter(|k| k.multiplies()) {
        let species = kind.species();
        let color = match species.hunts {
            Some(_) => "#f2a490",
            None => "#f3e3c3",
        };
        // With a dashed edge if its young are faked, or how many come back in spring.
        let style = if species.young.eggs == Eggs::Faked || species.migrates { "filled,dashed" } else { "filled" };
        let _ = writeln!(out, "\"{}\" [shape=box, style=\"{style}\", fillcolor=\"{color}\"];", kind.name());
        for food in species.eats {
            let (from, to) = (food.name(), kind.name());
            match food {
                Food::Prey { .. } => {
                    let _ = writeln!(out, "\"{from}\" -> \"{to}\" [color=\"#c0392b\", penwidth=1.5];");
                }
                Food::Player => {
                    let _ =
                        writeln!(out, "\"{from}\" -> \"{to}\" [color=\"#c0392b\", penwidth=1.5, constraint=false];");
                }
                _ => {
                    let (style, color) =
                        if food.is_fake() { ("filled,dashed", "#dddddd") } else { ("filled", "#b7dba5") };
                    let edge = if food.is_fake() { " [style=dashed]" } else { "" };
                    let _ = writeln!(out, "\"{from}\" [style=\"{style}\", fillcolor=\"{color}\"];");
                    let _ = writeln!(out, "\"{from}\" -> \"{to}\"{edge};");
                }
            }
        }
        if kind.has_meat() || kind.nests().is_some() {
            let _ = writeln!(out, "\"{}\" -> \"you\" [color=\"#c9b458\"];", kind.name());
        }
    }
    let key = "An arrow goes from what's eaten to what eats it. Red: hunted by an animal. Yellow: hunted by you.\\l\
        Gray and dashed: food that isn't really there. Animals with a dashed edge: young are faked, or they migrate.\\l";
    let _ = writeln!(out, "label=\"{key}\"; labeljust=l; fontname=Helvetica;\n}}");
    out
}
