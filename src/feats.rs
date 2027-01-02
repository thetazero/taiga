//! What the player has done in this world. On the left are the lines of advancements, and stats. The one that's chosen is on the
//! right: each advancement of a line under the one that it comes after.

use crate::hud::{CELL, Color, GRAY, GREEN, LETTER, Layout, PANEL, POINTED_AT, Painter, WHITE, YELLOW, is_in};
use glam::Vec2;
use std::collections::BTreeSet;
use std::time::{Duration, Instant};
use taiga_sim::advancements::{Advancement, Feats, Goal, Line, MOST_GOALS, NAME_LETTERS, NAME_ROWS};
use taiga_sim::news::{Answer, Question};
use taiga_sim::stats::{By, Unit};
use taiga_sim::{Item, Stat, Stats, signs};

/// How often the server is asked while it's open.
const ASKS: Duration = Duration::from_millis(500);
/// How big it is, in units, where there's room, and how far it stays from the edges of the screen.
const SIZE: Vec2 = Vec2::new(660.0, 400.0);
const MARGIN: f32 = 10.0;
const PAD: f32 = 8.0;
/// Each of those on the left, and how far apart they are.
const ENTRY: Vec2 = Vec2::new(150.0, 24.0);
const ENTRY_ROW: f32 = 27.0;
/// The heading on the right.
const TOP: f32 = 20.0;
/// An advancement, and the gaps between them.
const CARD: Vec2 = Vec2::new(114.0, 30.0);
const GAP: Vec2 = Vec2::new(8.0, 18.0);
/// What's under the line: all about one of them, in as many rows as that ever takes.
const ABOUT: f32 = (2 + MOST_GOALS) as f32 * ROW + 2.0 * PAD - 4.0;
/// A column of stats.
const COLUMN: f32 = 210.0;
const BETWEEN: f32 = 2.0 * PAD;
const ROW: f32 = 12.0;
const INDENT: f32 = 12.0;
const ICON: f32 = 11.0;

const DARK: Color = [84, 88, 92, 255];
const EARNED: Color = [66, 56, 30, 255];
const BAR: Color = [60, 64, 68, 255];

#[derive(Default)]
pub struct Page {
    told: Feats,
    /// Until then, there's nothing to show.
    is_told: bool,
    asked: Option<Instant>,
    /// In pixels.
    pub cursor: Vec2,
    /// Which of those on the left. The last is the stats.
    chosen: usize,
    /// How many rows it's scrolled down.
    scrolled: usize,
}

struct Row {
    indent: f32,
    icon: Option<Item>,
    text: String,
    color: Color,
    value: String,
}

impl Row {
    fn new(text: impl Into<String>, color: Color, value: String) -> Self {
        Self { indent: 0.0, icon: None, text: text.into(), color, value }
    }
}

/// Where it all is, in units.
struct Places {
    corner: Vec2,
    size: Vec2,
    /// What's on the right, under its heading.
    at: Vec2,
    room: Vec2,
}

impl Places {
    fn new(screen: Vec2) -> Self {
        let size = SIZE.min(screen - 2.0 * MARGIN);
        let corner = ((screen - size) / 2.0).round();
        let left = PAD + ENTRY.x + 14.0;
        let room = size - Vec2::new(left + PAD, TOP + 2.0 * PAD);
        Self { corner, size, at: corner + Vec2::new(left, PAD + TOP), room }
    }

    /// How many of those on the left fit.
    fn entries(&self) -> usize {
        ((self.size.y - 2.0 * PAD) / ENTRY_ROW) as usize
    }

    fn entry(&self, row: usize) -> Vec2 {
        self.corner + PAD + Vec2::Y * row as f32 * ENTRY_ROW
    }

    /// How many rows of cards, or of stats, are shown at once.
    fn rows(&self, is_stats: bool) -> usize {
        (if is_stats { self.room.y / ROW } else { (self.room.y - ABOUT) / (CARD.y + GAP.y) }) as usize
    }

    fn columns(&self) -> usize {
        (((self.room.x + BETWEEN) / (COLUMN + BETWEEN)) as usize).max(1)
    }
}

/// How far someone is with an advancement.
#[derive(Clone, Copy, PartialEq, Debug)]
enum State {
    Earned,
    /// They have the one before it.
    Next,
    Later,
}

fn state(line: &Line, i: usize, earned: &BTreeSet<String>) -> State {
    let has = |i: usize| earned.contains(&line.advancements[i].name);
    match line.advancements[i].after {
        _ if has(i) => State::Earned,
        Some(before) if !has(before) => State::Later,
        _ => State::Next,
    }
}

/// How much of it is done, 0 to 1: as much as of what's left the most of.
fn done(one: &Advancement, stats: &Stats) -> f64 {
    let parts = one.when.iter().map(|goal| stats.total(goal.stat, goal.of.as_deref()) / goal.reaches);
    parts.fold(1.0, f64::min)
}

/// As much as there is of something, in a few letters.
fn shown(count: f64, unit: Unit) -> String {
    match unit {
        Unit::Times => format!("{count:.0}"),
        Unit::Seconds if count < 3600.0 => format!("{:.0} min", (count / 60.0).floor()),
        Unit::Seconds => format!("{:.0} h {:.0} min", (count / 3600.0).floor(), (count % 3600.0 / 60.0).floor()),
        Unit::Blocks if count < 1000.0 => format!("{:.0} m", count.floor()),
        // Never more than it is, or a goal would look reached.
        Unit::Blocks => {
            let km = (count / 100.0).floor() / 10.0;
            if km.fract() == 0.0 { format!("{km:.0} km") } else { format!("{km:.1} km") }
        }
    }
}

/// With its first letter as a capital.
pub fn capital(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().into_iter().flat_map(char::to_uppercase).chain(letters).collect()
}

/// Those that there's something of, each with the most of what it's counted by first.
fn stats(stats: &Stats) -> Vec<Row> {
    let mut rows = Vec::new();
    for (stat, count) in Stat::ALL.into_iter().filter_map(|stat| Some((stat, stats.get(stat)?))) {
        rows.push(Row::new(capital(stat.name()), WHITE, shown(count.all, stat.unit())));
        let mut each: Vec<_> = count.of.iter().collect();
        each.sort_by(|a, b| b.1.total_cmp(a.1).then(a.0.cmp(b.0)));
        rows.extend(each.into_iter().map(|(of, count)| Row {
            indent: INDENT,
            icon: Item::named(of).filter(|_| stat.by() == By::Item),
            ..Row::new(of, GRAY, shown(*count, stat.unit()))
        }));
    }
    rows
}

/// Those that are shown once it's scrolled down so many rows, which go across all of the columns.
fn in_view(rows: &[Row], scrolled: usize, columns: usize, fit: usize) -> &[Row] {
    let shown = &rows[(scrolled * columns).min(rows.len())..];
    &shown[..shown.len().min(fit * columns)]
}

/// About as many rows in each of so many columns, of at most `fit`. What a stat is made up of stays under it if it can.
fn columns(rows: &[Row], count: usize, fit: usize) -> Vec<&[Row]> {
    let least = rows.len().div_ceil(count);
    let mut from = 0;
    let mut columns = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        if i - from >= fit || i - from >= least && row.indent == 0.0 {
            columns.push(&rows[from..i]);
            from = i;
        }
    }
    columns.push(&rows[from..]);
    columns
}

fn goal(goal: &Goal, stats: &Stats) -> Row {
    let text = match &goal.of {
        // The way says it by itself.
        Some(way) if goal.stat.by() == By::Way => way.clone(),
        Some(of) => format!("{} {of}", goal.stat.name()),
        None => goal.stat.name().into(),
    };
    let has = stats.total(goal.stat, goal.of.as_deref());
    let [now, to] = [has.min(goal.reaches), goal.reaches].map(|count| shown(count, goal.stat.unit()));
    let color = if has >= goal.reaches { GREEN } else { GRAY };
    Row { indent: INDENT, ..Row::new(text, color, format!("{now}/{to}")) }
}

impl Page {
    /// With this on it already.
    pub fn of(told: Feats) -> Self {
        Self { told, is_told: true, ..Self::default() }
    }

    /// Ask how it is now, if that's due.
    pub fn ask(&mut self) -> Option<Question> {
        if self.asked.is_some_and(|at| at.elapsed() < ASKS) {
            return None;
        }
        self.asked = Some(Instant::now());
        Some(Question::Stats)
    }

    pub fn learn(&mut self, answer: &Answer) {
        if let Answer::Stats(told) = answer {
            (self.told, self.is_told) = (told.clone(), true);
        }
    }

    pub fn choose_stats(&mut self) {
        self.choose(self.told.lines.len());
    }

    fn choose(&mut self, i: usize) {
        (self.chosen, self.scrolled) = (i, 0);
    }

    /// Which of those on the left is the first that's shown, so that the one that's chosen is.
    fn first(&self, places: &Places) -> usize {
        (self.chosen + 1).saturating_sub(places.entries())
    }

    /// The one of those on the left that the cursor is on.
    fn pointed_at(&self, places: &Places, scale: f32) -> Option<usize> {
        let first = self.first(places);
        let shown = (first..=self.told.lines.len()).take(places.entries());
        shown.into_iter().find(|i| is_in(self.cursor / scale, places.entry(i - first), ENTRY))
    }

    pub fn press(&mut self, layout: &Layout) {
        if let Some(i) = self.pointed_at(&Places::new(layout.size), layout.scale) {
            self.choose(i);
        }
    }

    /// On the left, this goes to the next one.
    pub fn scroll(&mut self, layout: &Layout, by: i32) {
        let places = Places::new(layout.size);
        if self.cursor.x / layout.scale < places.at.x - PAD {
            return self.choose(self.chosen.saturating_add_signed(by as isize).min(self.told.lines.len()));
        }
        let last = self.last(&places);
        self.scrolled = self.scrolled.saturating_add_signed(by as isize).min(last);
    }

    /// How many rows it can be scrolled down.
    fn last(&self, places: &Places) -> usize {
        let line = self.told.lines.get(self.chosen);
        let rows = match line {
            Some(line) => line.places().iter().map(|(_, down)| down + 1).max().unwrap_or(0),
            None => stats(&self.told.stats).len().div_ceil(places.columns()),
        };
        rows.saturating_sub(places.rows(line.is_none()))
    }

    pub fn paint(&self, ui: &mut Painter, layout: &Layout) {
        let places = Places::new(ui.size);
        ui.boxed(places.corner, places.size, None, PANEL);
        if !self.is_told {
            return;
        }
        self.paint_entries(ui, &places, layout.scale);
        let (last, heading) = (self.last(&places), places.at - Vec2::Y * TOP);
        let scrolled = self.scrolled.min(last);
        if last > 0 {
            // Where in it this is.
            let shown = places.rows(self.chosen >= self.told.lines.len()) as f32;
            let part = places.room.y / (shown + last as f32);
            let at = places.at + Vec2::new(places.room.x + 3.0, scrolled as f32 * part);
            ui.boxed(at, Vec2::new(2.0, shown * part), None, GRAY);
        }
        let Some(line) = self.told.lines.get(self.chosen) else {
            ui.text(heading.x, heading.y, "Stats", GREEN);
            let (rows, fit) = (stats(&self.told.stats), places.rows(true));
            let shown = in_view(&rows, scrolled, places.columns(), fit);
            for (i, column) in columns(shown, places.columns(), fit).into_iter().enumerate() {
                for (down, row) in column.iter().enumerate() {
                    let at = Vec2::new(i as f32 * (COLUMN + BETWEEN), down as f32 * ROW);
                    row.paint(ui, places.at + at, COLUMN);
                }
            }
            return;
        };
        let has = line.advancements.iter().filter(|one| self.told.earned.contains(&one.name)).count();
        Row::new(&*line.name, GREEN, format!("{has}/{}", line.advancements.len())).paint(ui, heading, places.room.x);
        self.paint_line(ui, &places, layout, line, scrolled);
    }

    fn paint_entries(&self, ui: &mut Painter, places: &Places, scale: f32) {
        let (first, pointed_at) = (self.first(places), self.pointed_at(places, scale));
        for (row, i) in (first..=self.told.lines.len()).take(places.entries()).enumerate() {
            let at = places.entry(row);
            let color = if pointed_at == Some(i) { POINTED_AT } else { CELL };
            if i == self.chosen {
                ui.boxed(at - 1.0, ENTRY + 2.0, None, GRAY);
            }
            ui.boxed(at, ENTRY, None, color);
            let Some(line) = self.told.lines.get(i) else {
                ui.item(at + 4.0, 16.0, Item::BirchBark, [255; 3]);
                ui.text(at.x + 22.0, at.y + 8.0, "Stats", WHITE);
                continue;
            };
            let all = line.advancements.len();
            let has = line.advancements.iter().filter(|one| self.told.earned.contains(&one.name)).count();
            ui.item(at + Vec2::new(2.0, 4.0), 16.0, line.icon, [255; 3]);
            ui.text(at.x + 20.0, at.y + 4.0, &line.name, if has == all { YELLOW } else { WHITE });
            bar(ui, at + Vec2::new(20.0, 16.0), ENTRY.x - 26.0, has as f64 / all.max(1) as f64, YELLOW);
        }
    }

    fn paint_line(&self, ui: &mut Painter, places: &Places, layout: &Layout, line: &Line, scrolled: usize) {
        let all = line.places();
        let across = all.iter().fold(0.0, |most: f32, (across, _)| most.max(across + 1.0));
        let deep = all.iter().map(|(_, down)| down + 1).max().unwrap_or(0).min(places.rows(false));
        // In the middle of the room there is.
        let taken = Vec2::new(across, deep as f32) * (CARD + GAP) - GAP;
        let aside = (places.room - Vec2::Y * (ABOUT + GAP.y) - taken) / 2.0;
        let shown = scrolled..scrolled + places.rows(false);
        let corner = |i: usize| {
            let (across, down) = all[i];
            let down = down as f32 - scrolled as f32;
            (places.at + aside + Vec2::new(across, down) * (CARD + GAP)).round()
        };
        // Those that lead to what they have go on top.
        let mut links: Vec<_> = (0..all.len()).filter_map(|i| Some((line.advancements[i].after?, i))).collect();
        links.sort_by_key(|&(_, i)| state(line, i, &self.told.earned) == State::Earned);
        for (from, to) in links.into_iter().filter(|&(from, to)| [from, to].iter().all(|i| shown.contains(&all[*i].1)))
        {
            let color = match state(line, to, &self.told.earned) {
                State::Earned => YELLOW,
                State::Next => GRAY,
                State::Later => BAR,
            };
            let (a, b) = (corner(from) + Vec2::new(CARD.x / 2.0, CARD.y), corner(to) + Vec2::new(CARD.x / 2.0, 0.0));
            let (a, b) = (a.round(), b.round());
            let middle = a.y + GAP.y / 2.0;
            ui.rect(a.x - 1.0, a.y, 2.0, middle - a.y + 1.0, color);
            ui.rect(a.x.min(b.x) - 1.0, middle - 1.0, (a.x - b.x).abs() + 2.0, 2.0, color);
            ui.rect(b.x - 1.0, middle - 1.0, 2.0, b.y - middle + 1.0, color);
        }
        let pointed_at =
            (0..all.len()).find(|&i| shown.contains(&all[i].1) && is_in(self.cursor / layout.scale, corner(i), CARD));
        // Or what they could do next.
        let next = || (0..all.len()).find(|&i| state(line, i, &self.told.earned) == State::Next);
        let about = pointed_at.or_else(next);
        for i in (0..all.len()).filter(|i| shown.contains(&all[*i].1)) {
            if about == Some(i) {
                ui.boxed(corner(i) - 2.0, CARD + 4.0, None, WHITE);
            }
            self.paint_card(ui, corner(i), &line.advancements[i], state(line, i, &self.told.earned));
        }
        if let Some(i) = about {
            self.paint_about(ui, places, &line.advancements[i]);
        }
    }

    fn paint_card(&self, ui: &mut Painter, at: Vec2, one: &Advancement, state: State) {
        let (edge, inside, text, light) = match state {
            State::Earned => (YELLOW, EARNED, YELLOW, 255),
            State::Next => (GRAY, CELL, WHITE, 255),
            State::Later => (BAR, PANEL, DARK, 90),
        };
        ui.boxed(at, CARD, None, edge);
        ui.boxed(at + 1.0, CARD - 2.0, None, inside);
        ui.item(at + Vec2::new(4.0, 7.0), 16.0, one.icon, [light; 3]);
        let rows = signs::rows(&one.name, NAME_LETTERS);
        let shown = rows.len().min(NAME_ROWS);
        let top = at.y + ((CARD.y - shown as f32 * 10.0) / 2.0).round() + 1.0;
        for (i, row) in rows.iter().take(NAME_ROWS).enumerate() {
            ui.text(at.x + 23.0, top + i as f32 * 10.0, row, text);
        }
        let done = done(one, &self.told.stats);
        if state != State::Earned && done > 0.0 {
            bar(ui, at + Vec2::new(1.0, CARD.y - 3.0), CARD.x - 2.0, done, GREEN);
        }
    }

    /// All there is to know of one of them: what it takes, and what it gives.
    fn paint_about(&self, ui: &mut Painter, places: &Places, one: &Advancement) {
        let has = self.told.earned.contains(&one.name);
        let at = places.at + Vec2::Y * (places.room.y - ABOUT);
        ui.boxed(at, Vec2::new(places.room.x, ABOUT), None, CELL);
        let (at, width) = (at + PAD, places.room.x - 2.0 * PAD);
        Row::new(&*one.name, if has { YELLOW } else { WHITE }, String::new()).paint(ui, at, width);
        for (i, when) in one.when.iter().enumerate() {
            goal(when, &self.told.stats).paint(ui, at + Vec2::Y * (i + 1) as f32 * ROW, width);
        }
        let mut left = at + Vec2::new(INDENT, (one.when.len() + 1) as f32 * ROW);
        for &(item, count) in &one.gives {
            let text = format!("+{count}");
            ui.item(left - Vec2::Y * 2.0, ICON, item, [255; 3]);
            ui.text(left.x + ICON + 3.0, left.y, &text, WHITE);
            left.x += ICON + 3.0 + (text.len() + 1) as f32 * LETTER;
        }
    }
}

fn bar(ui: &mut Painter, at: Vec2, width: f32, part: f64, color: Color) {
    ui.boxed(at, Vec2::new(width, 2.0), None, BAR);
    ui.boxed(at, Vec2::new((width * part.clamp(0.0, 1.0) as f32).round(), 2.0), None, color);
}

impl Row {
    fn paint(&self, ui: &mut Painter, at: Vec2, width: f32) {
        let value = self.value.chars().count() as f32 * LETTER;
        ui.text(at.x + width - value, at.y, &self.value, self.color);
        let mut left = self.indent;
        if let Some(icon) = self.icon {
            ui.item(at + Vec2::new(left, -2.0), ICON, icon, [255; 3]);
            left += ICON + 3.0;
        }
        // Whatever is too long is cut off.
        let room = ((width - value - left) / LETTER - 1.0).max(0.0) as usize;
        let text: String = self.text.chars().take(room.max(1)).collect();
        ui.text(at.x + left, at.y, &text, self.color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hud::SMALLEST;
    use taiga_sim::Advancements;
    use taiga_sim::advancements::{LONGEST_LINE, MOST_ABREAST};

    #[test]
    fn counts_are_shown_in_a_few_letters() {
        let blocks = [0.0, 999.9, 1000.0, 42_195.0, 999_960.0].map(|count| shown(count, Unit::Blocks));
        assert_eq!(blocks, ["0 m", "999 m", "1 km", "42.1 km", "999.9 km"]);
        assert_eq!([59.0, 3599.0, 7320.0].map(|s| shown(s, Unit::Seconds)), ["0 min", "59 min", "2 h 2 min"]);
        assert_eq!(shown(12.0, Unit::Times), "12");
    }

    #[test]
    fn the_most_comes_first_and_each_is_under_what_it_is_part_of() {
        let mut done = Stats::default();
        done.add_of(Stat::Killed, "bear", 1.0);
        done.add_of(Stat::Killed, "deer", 3.0);
        done.add(Stat::Walked, 5.0);
        let rows: Vec<_> = stats(&done).into_iter().map(|row| (row.text, row.value)).collect();
        let row = |text: &str, value: &str| (text.to_string(), value.to_string());
        assert_eq!(rows, [row("Walked", "5 m"), row("Killed", "4"), row("deer", "3"), row("bear", "1")]);
    }

    fn line(all: &[(&str, Option<usize>)]) -> Line {
        let goal = Goal { stat: Stat::Walked, of: None, reaches: 10.0 };
        let one = |&(name, after): &(&str, _)| Advancement {
            name: name.into(),
            icon: Item::Stick,
            after,
            when: vec![goal.clone()],
            gives: Vec::new(),
            announce: true,
        };
        Line { name: "Line".into(), icon: Item::Stick, advancements: all.iter().map(one).collect() }
    }

    #[test]
    fn columns_of_stats_are_split_between_them() {
        let rows = |indents: &str| -> Vec<Row> {
            let row = |c| Row { indent: if c == '-' { INDENT } else { 0.0 }, ..Row::new("", WHITE, String::new()) };
            indents.chars().map(row).collect()
        };
        let split = |indents: &str, fit| columns(&rows(indents), 2, fit).iter().map(|c| c.len()).collect::<Vec<_>>();
        assert_eq!(split("aaa---bb", 8), [6, 2]);
        assert_eq!(split("aaaa", 8), [2, 2]);
        // There's no room to wait for the next.
        assert_eq!(split("a-------", 4), [4, 4]);
    }

    #[test]
    fn columns_of_stats_never_go_past_the_edge() {
        for width in SMALLEST.0..1600 {
            let places = Places::new(Vec2::new(width as f32, 400.0));
            let taken = places.columns() as f32 * (COLUMN + BETWEEN) - BETWEEN;
            assert!(taken <= places.room.x, "{width}");
        }
    }

    #[test]
    fn all_stats_can_be_scrolled_to() {
        let mut done = Stats::default();
        Item::all().take(200).for_each(|item| done.add_of(Stat::Dug, item.name(), 1.0));
        let mut page = Page::of(Feats { stats: done.clone(), ..Feats::default() });
        page.choose_stats();
        for size in [SMALLEST, (1600, 900)] {
            let layout = Layout::new(size);
            let (places, rows) = (Places::new(layout.size), stats(&done));
            page.cursor = (places.at + 1.0) * layout.scale;
            page.scroll(&layout, -1000);
            page.scroll(&layout, 1000);
            let seen = in_view(&rows, page.scrolled, places.columns(), places.rows(true));
            assert!(page.scrolled > 0 && seen.last().unwrap().text == rows.last().unwrap().text);
        }
    }

    #[test]
    fn what_comes_after_something_is_next_once_they_have_that() {
        let line = line(&[("a", None), ("b", Some(0)), ("c", Some(1))]);
        let states = |earned: &[&str]| {
            let earned = earned.iter().map(|name| name.to_string()).collect();
            [0, 1, 2].map(|i| state(&line, i, &earned))
        };
        assert_eq!(states(&[]), [State::Next, State::Later, State::Later]);
        assert_eq!(states(&["a"]), [State::Earned, State::Next, State::Later]);
        // Nothing keeps them from earning a later one first.
        assert_eq!(states(&["b"]), [State::Next, State::Earned, State::Next]);
    }

    #[test]
    fn the_least_that_is_done_of_an_advancement_counts() {
        let mut one = line(&[("a", None)]).advancements.remove(0);
        one.when.push(Goal { stat: Stat::Died, of: None, reaches: 2.0 });
        let mut stats = Stats::default();
        stats.add(Stat::Walked, 100.0);
        assert_eq!(done(&one, &stats), 0.0);
        stats.add(Stat::Died, 1.0);
        assert_eq!(done(&one, &stats), 0.5);
    }

    #[test]
    fn clicking_and_scrolling_on_the_left_choose_a_line() {
        let layout = Layout::new(SMALLEST);
        let places = Places::new(layout.size);
        // Many more than fit.
        let lines = vec![line(&[("a", None)]); 40];
        let mut page = Page::of(Feats { lines, ..Feats::default() });
        page.cursor = places.entry(2) + 1.0;
        page.press(&layout);
        assert_eq!(page.chosen, 2);
        page.scroll(&layout, 100);
        assert_eq!(page.chosen, 40);
        // That one is the last that's shown now.
        page.cursor = places.entry(places.entries() - 1) + 1.0;
        assert_eq!(page.pointed_at(&places, layout.scale), Some(40));
    }

    #[test]
    fn it_all_fits_in_the_smallest_window() {
        let size = Vec2::new(SMALLEST.0 as f32, SMALLEST.1 as f32);
        let places = Places::new(size);
        assert!(MOST_ABREAST as f32 * (CARD.x + GAP.x) - GAP.x <= places.room.x);
        assert!(NAME_LETTERS as f32 * LETTER + 23.0 <= CARD.x && NAME_ROWS as f32 * 10.0 <= CARD.y);
        assert!(LONGEST_LINE as f32 * LETTER + 20.0 <= ENTRY.x && COLUMN <= places.room.x);
        let all = Advancements::default();
        assert!(all.lines().len() < places.entries());
        for line in all.lines() {
            // Without scrolling.
            assert!(line.places().iter().all(|(_, down)| *down < places.rows(false)), "{}", line.name);
        }
        for one in all.all() {
            for when in &one.when {
                let row = goal(when, &Stats::default());
                let letters = row.text.chars().count() + 1 + row.value.chars().count();
                assert!(letters as f32 * LETTER + INDENT <= places.room.x - 2.0 * PAD, "{}", row.text);
            }
        }
        for stat in Stat::ALL {
            // More than anyone gets to.
            let most = if stat.unit() == Unit::Seconds { 9999.0 * 3600.0 + 3599.0 } else { 9_999_999.0 };
            let letters = stat.name().len() + 1 + shown(most, stat.unit()).len();
            assert!(letters as f32 * LETTER <= COLUMN, "{}", stat.name());
        }
    }
}
