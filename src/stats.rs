//! What's said of an item that's pointed at, in the inventory and the recipe book: a picture of what matters most about it,
//! like how much a coat insulates. Holding Shift shows the rest, and Ctrl shows numbers.

use crate::hud::{self, AGE_BAR, LETTER, PIP, PIPS, Painter, WHITE};
use crate::textures::{self, Symbol, symbol};
use glam::Vec2;
use taiga_sim::food::Batch;
use taiga_sim::{DAY, Item, Metal, heat};

/// How high a row is.
const ROW: f32 = 14.0;
/// How many flames there are in a row of them, and weights: one for a stick, and one more each time that it's so many times as
/// much. Coal and logs about fill them.
const FLAMES: u8 = 6;
const LONGER: f32 = 2.0;
const WEIGHTS: u8 = 5;
const HEAVIER: f32 = 3.0;

#[derive(PartialEq, Debug)]
enum Picture {
    /// This many of the same picture, by its layer, of which this much is filled, 0 to 1.
    Pips(u16, u8, f32),
    /// How much is left, 0 to 1.
    Bar(f32),
}

impl Picture {
    fn width(&self) -> f32 {
        match *self {
            Picture::Pips(_, count, _) => f32::from(count) * PIP + 4.0,
            Picture::Bar(_) => AGE_BAR.x + 6.0,
        }
    }
}

/// What's said of items.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Stat {
    /// Of what's worn.
    Warmth,
    Protection,
    Weight,
    Fuel,
    /// Of blocks.
    Insulation,
    Wear,
    Freshness,
}

impl Stat {
    /// What matters most about an item, if anything does.
    fn main_of(item: Item) -> Option<Self> {
        // Planks are rather built with, and charcoal doesn't burn in a campfire.
        let is_planks = matches!(item, Item::Block(block) if block.is_planks());
        let burns = item.is_fuel() && item.fuel().is_some() && !is_planks;
        match item {
            _ if item.insulation() > 0.0 => Some(Stat::Warmth),
            _ if item.protection() > 0.0 => Some(Stat::Protection),
            _ if item.durability().is_some() => Some(Stat::Wear),
            _ if item.keeps().is_some() => Some(Stat::Freshness),
            _ if burns => Some(Stat::Fuel),
            Item::Block(block) if heat::insulation(block).is_some() => Some(Stat::Insulation),
            _ => None,
        }
    }
}

/// How much is said.
#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct Detail {
    /// Everything, and not only what matters most: while Shift is held.
    pub all: bool,
    /// With numbers: while Ctrl is.
    pub numbers: bool,
}

/// Rows of pictures, with a number next to each if they're asked for.
pub struct Stats {
    rows: Vec<(Picture, String)>,
    main: Option<Stat>,
    detail: Detail,
}

impl Stats {
    /// Of so many of an item.
    pub fn of(item: Item, count: u32, detail: Detail) -> Self {
        let mut stats = Self { rows: Vec::new(), main: Stat::main_of(item), detail };
        let pips = |picture: u16, share: f32| Picture::Pips(picture, PIPS, share.min(1.0));
        // The same pictures as above the vitals, which these add up to.
        let leather = textures::icon(Item::Leather);
        let armor = textures::icon(Item::Armor(Metal::Iron));
        for (stat, picture, share) in
            [(Stat::Warmth, leather, item.insulation()), (Stat::Protection, armor, item.protection())]
        {
            if share > 0.0 {
                stats.add(stat, pips(picture, share), percent(share));
            }
        }
        let of_sticks = |picture, count: u8, sticks: f32, times: f32| {
            Picture::Pips(symbol(picture), count, (steps(sticks, times) / f32::from(count)).min(1.0))
        };
        let weight = item.weight();
        let weights = of_sticks(Symbol::Weight, WEIGHTS, weight / Item::Stick.weight(), HEAVIER);
        stats.add(Stat::Weight, weights, weighs(weight, count));
        if let (Some(burns), Some(stick)) = (item.fuel(), Item::Stick.fuel()) {
            stats.add(Stat::Fuel, of_sticks(Symbol::Fire, FLAMES, burns / stick, LONGER), time(burns));
        }
        // Walls are compared to other walls, not to clothes.
        if let Item::Block(block) = item
            && let Some(share) = heat::insulation(block)
        {
            stats.add(Stat::Insulation, pips(symbol(Symbol::Insulation), share), percent(share));
        }
        stats
    }

    /// The same of what's just been made, where it's this warm.
    pub fn of_new((item, count): (Item, u32), temperature: f32, detail: Detail) -> Self {
        let mut stats = Self::of(item, count, detail);
        if let Some(uses) = item.durability() {
            stats.add_wear(item, uses);
        }
        if item.keeps().is_some() {
            let lasts = Batch { rot: 0.0, count }.lasts(item, temperature);
            stats.add(Stat::Freshness, Picture::Bar(1.0), keeps(lasts));
        }
        stats
    }

    /// How much more it can be used, as in `Item::durability`.
    pub fn add_wear(&mut self, item: Item, left: u32) {
        let share = item.durability().map_or(1.0, |all| left as f32 / all as f32);
        self.add(Stat::Wear, Picture::Bar(share), uses(item, left));
    }

    /// Say something, if it's asked for.
    fn add(&mut self, stat: Stat, picture: Picture, number: String) {
        if self.detail.all || self.main == Some(stat) {
            self.rows.push((picture, if self.detail.numbers { number } else { String::new() }));
        }
    }

    pub fn size(&self) -> Vec2 {
        let width = |(picture, number): &(Picture, String)| picture.width() + number.len() as f32 * LETTER;
        Vec2::new(self.rows.iter().map(width).fold(0.0, f32::max), self.rows.len() as f32 * ROW)
    }

    pub fn paint(&self, ui: &mut Painter, at: Vec2) {
        for (row, (picture, number)) in self.rows.iter().enumerate() {
            let at = at + Vec2::Y * ROW * row as f32;
            match *picture {
                Picture::Pips(layer, count, filled) => hud::pip_row(ui, at, layer, count, filled),
                Picture::Bar(left) => hud::bar(ui, at + Vec2::Y * 3.0, left, hud::how_good(left)),
            }
            ui.text(at.x + picture.width(), at.y + 2.0, number, WHITE);
        }
    }
}

/// How many pictures stand for as much as so many sticks: one for a stick, and one more each time that it's so many times as
/// much. Less than a stick is a part of one.
fn steps(sticks: f32, times: f32) -> f32 {
    if sticks < 1.0 { sticks } else { 1.0 + sticks.log(times) }
}

/// Of the best there is.
fn percent(share: f32) -> String {
    format!("{:.0}%", share * 100.0)
}

/// A number with up to two decimals.
fn short(number: f32) -> String {
    format!("{number:.2}").trim_end_matches('0').trim_end_matches('.').into()
}

fn weighs(one: f32, count: u32) -> String {
    let all = short(one * count as f32);
    if count > 1 { format!("{all} ({} each)", short(one)) } else { all }
}

/// How long some seconds are in the game, by its clock.
fn time(seconds: f32) -> String {
    let hours = seconds / DAY as f32 * 24.0;
    // To a tenth of a day, which only matters for the first ten.
    let days = if hours < 240.0 { (hours / 2.4).round() / 10.0 } else { (hours / 24.0).round() };
    match hours {
        _ if days == 1.0 => "1 day".into(),
        h if h >= 24.0 => format!("{days} days"),
        // Not 60 minutes.
        h if h * 60.0 >= 59.5 => format!("{h:.0} h"),
        h => format!("{:.0} min", h * 60.0),
    }
}

/// How long food lasts, by `Batch::lasts`.
pub fn keeps(seconds: f32) -> String {
    if seconds.is_finite() { time(seconds) } else { "frozen".into() }
}

/// How much more something can be used, in what wears it.
fn uses(item: Item, left: u32) -> String {
    match item {
        Item::Bow => format!("{left} arrows"),
        Item::FishingRod => format!("{left} fish"),
        Item::Shears => format!("{left} fleeces"),
        // They only wear while they're of use.
        Item::Skis => format!("{} on snow", time(left as f32)),
        _ if item.clothes().is_some() => format!("{} in the cold", time(left as f32)),
        // It's in tenths.
        Item::Armor(_) => format!("{} damage", left.div_ceil(10)),
        _ if item.torch().is_some() => time(left as f32),
        _ => format!("{left} uses"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use taiga_sim::methods::METHODS;
    use taiga_sim::{Block, RECIPES, Recipe, TORCH};

    const ALL: Detail = Detail { all: true, numbers: true };

    #[test]
    fn times_are_by_the_clock_of_the_game() {
        let day = DAY as f32;
        let times = [day / 48.0, day / 24.1, day / 6.0, day, day * 1.1, day * 2.5, day * 30.0].map(time);
        assert_eq!(times, ["30 min", "1 h", "4 h", "1 day", "1.1 days", "2.5 days", "30 days"]);
        assert_eq!(keeps(f32::INFINITY), "frozen");
    }

    #[test]
    fn a_stack_says_what_one_weighs_too() {
        assert_eq!(
            [(0.3, 1), (0.3, 10), (0.01, 5)].map(|(w, n)| weighs(w, n)),
            ["0.3", "3 (0.3 each)", "0.05 (0.01 each)"]
        );
    }

    #[test]
    fn wear_is_in_what_wears_it() {
        let counted = [Item::Bow, Item::FishingRod, Item::Shears, Item::Armor(Metal::Copper), Item::Hatchet];
        let said = counted.map(|item| uses(item, 960));
        assert_eq!(said, ["960 arrows", "960 fish", "960 fleeces", "96 damage", "960 uses"]);
        let timed = [Item::FurCoat, Item::Skis, TORCH].map(|item| uses(item, 960));
        assert_eq!(timed, ["1 day in the cold", "1 day on snow", "1 day"]);
    }

    #[test]
    fn each_step_is_so_many_times_as_much_and_the_most_fills_the_row() {
        assert_eq!([0.5, 1.0, 2.0, 4.0, 8.0].map(|sticks| steps(sticks, 2.0)), [0.5, 1.0, 2.0, 3.0, 4.0]);
        let log = Item::Block(Block::SpruceLog);
        let coal = steps(Item::Coal.fuel().unwrap() / Item::Stick.fuel().unwrap(), LONGER);
        let log = steps(log.weight() / Item::Stick.weight(), HEAVIER);
        for (most, count) in [(coal, FLAMES), (log, WEIGHTS)] {
            assert!((f32::from(count) - 0.5..=f32::from(count)).contains(&most), "{most} of {count}");
        }
    }

    #[test]
    fn there_is_something_to_say_of_everything() {
        let made = RECIPES.iter().flat_map(Recipe::items).chain(METHODS.iter().map(|m| m.makes().0));
        let blocks = Block::ALL.iter().filter(|&&b| b != Block::Air).map(|&b| Item::Block(b));
        for item in made.chain(Item::metals()).chain(blocks) {
            let rows = Stats::of_new((item, 1), 15.0, ALL).rows;
            let is_right = |(picture, _): &(Picture, String)| match *picture {
                Picture::Pips(_, _, filled) => filled > 0.0 && filled <= 1.0,
                Picture::Bar(left) => left == 1.0,
            };
            assert!(!rows.is_empty() && rows.iter().all(is_right), "{item:?}: {rows:?}");
            // What matters most is one of them.
            let main = Stats::of_new((item, 1), 15.0, Detail { all: false, ..ALL }).rows;
            assert_eq!(main.len(), usize::from(Stat::main_of(item).is_some()), "{item:?}");
            assert!(main.iter().all(|row| rows.contains(row)), "{item:?}: {main:?}");
        }
    }

    #[test]
    fn shift_shows_the_rest_and_ctrl_shows_numbers() {
        let numbers = |all, numbers| {
            let rows = Stats::of_new((Item::Block(Block::Planks), 4), 15.0, Detail { all, numbers }).rows;
            rows.into_iter().map(|row| row.1).collect::<Vec<_>>()
        };
        assert_eq!(numbers(false, false), [""]);
        assert_eq!(numbers(true, false), ["", "", ""]);
        assert_eq!(numbers(false, true), ["68%"]);
        assert_eq!(numbers(true, true), ["4 (1 each)", "1 h", "68%"]);
    }

    #[test]
    fn what_matters_most_is_what_it_is_for() {
        let main = |item| Stat::main_of(item);
        assert_eq!([Item::FurCoat, Item::Armor(Metal::Iron)].map(main), [Some(Stat::Warmth), Some(Stat::Protection)]);
        assert_eq!([Item::Hatchet, Item::Skis, TORCH].map(main), [Some(Stat::Wear); 3]);
        assert_eq!([Item::Block(Block::SpruceLog), Item::Stick, Item::Coal].map(main), [Some(Stat::Fuel); 3]);
        assert_eq!([Block::Planks, Block::Stone].map(Item::Block).map(main), [Some(Stat::Insulation); 2]);
        assert_eq!([Item::Egg, Item::Rock, Item::Charcoal].map(main), [Some(Stat::Freshness), None, None]);
    }
}
