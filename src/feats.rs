//! What the player has done in this world: their stats on the left, each with what it's made up of, and advancements on the right.

use crate::hud::{Color, GRAY, GREEN, LETTER, PANEL, Painter, WHITE, YELLOW, amount, scale};
use glam::Vec2;
use std::time::{Duration, Instant};
use taiga_sim::advancements::{Advancement, Feats, Goal};
use taiga_sim::news::{Answer, Question};
use taiga_sim::stats::{By, Unit};
use taiga_sim::{Item, Stat, Stats};

/// How often the server is asked while it's open.
const ASKS: Duration = Duration::from_millis(500);
/// How big it is, in units, where there's room, and how far it stays from the edges of the screen.
const SIZE: Vec2 = Vec2::new(540.0, 480.0);
const MARGIN: f32 = 10.0;
const PAD: f32 = 10.0;
/// How much of it the stats take, across.
const STATS: f32 = 0.47;
const ROW: f32 = 12.0;
/// The headings.
const TOP: f32 = 20.0;
const INDENT: f32 = 12.0;
const ICON: f32 = 11.0;

#[derive(Default)]
pub struct Page {
    told: Feats,
    asked: Option<Instant>,
    /// In pixels.
    pub cursor: Vec2,
    /// How many rows each half is scrolled down.
    scrolled: [usize; 2],
}

struct Row {
    indent: f32,
    icon: Option<Item>,
    text: String,
    color: Color,
    value: String,
    gives: Vec<(Item, u32)>,
}

impl Row {
    fn new(text: impl Into<String>, color: Color, value: String) -> Self {
        Self { indent: 0.0, icon: None, text: text.into(), color, value, gives: Vec::new() }
    }
}

/// Where a half of it is, inside of the edges, and how many rows fit in it.
struct Half {
    at: Vec2,
    width: f32,
    rows: usize,
}

fn halves(size: Vec2) -> [Half; 2] {
    let whole = SIZE.min(size - 2.0 * MARGIN);
    let at = ((size - whole) / 2.0).round();
    let left = (whole.x * STATS).round();
    let rows = ((whole.y - TOP - PAD) / ROW) as usize;
    [(0.0, left), (left, whole.x - left)].map(|(x, width)| Half {
        at: at + Vec2::new(x + PAD, PAD),
        width: width - 2.0 * PAD,
        rows,
    })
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

fn capital(text: &str) -> String {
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

/// What it takes only shows until they have it.
fn advancements(all: &[(Advancement, bool)], stats: &Stats) -> Vec<Row> {
    let rows = all.iter().flat_map(|(one, has)| {
        let name = Row::new(&*one.name, if *has { YELLOW } else { WHITE }, String::new());
        let goals = one.when.iter().filter(move |_| !has).map(|when| goal(when, stats));
        std::iter::once(Row { gives: one.gives.clone(), ..name }).chain(goals)
    });
    rows.collect()
}

impl Page {
    /// With this on it already.
    pub fn of(told: Feats) -> Self {
        Self { told, ..Self::default() }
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
            self.told = told.clone();
        }
    }

    fn rows(&self) -> [Vec<Row>; 2] {
        let Feats { stats: all, advancements: earned } = &self.told;
        [stats(all), advancements(earned, all)]
    }

    /// The half under the cursor, in a window of this size.
    pub fn scroll(&mut self, window: (u32, u32), by: i32) {
        let scale = scale(window);
        let halves = halves(Vec2::new(window.0 as f32, window.1 as f32) / scale);
        let i = usize::from(self.cursor.x / scale >= halves[1].at.x - PAD);
        let last = self.rows()[i].len().saturating_sub(halves[i].rows);
        self.scrolled[i] = self.scrolled[i].saturating_add_signed(by as isize).min(last);
    }

    pub fn paint(&self, ui: &mut Painter) {
        let halves = halves(ui.size);
        let whole = SIZE.min(ui.size - 2.0 * MARGIN);
        ui.boxed(halves[0].at - PAD, whole, None, PANEL);
        let earned = self.told.advancements.iter().filter(|(_, has)| *has).count();
        let headings =
            [("Stats", String::new()), ("Advancements", format!("{earned}/{}", self.told.advancements.len()))];
        for (((half, rows), scrolled), (title, value)) in
            halves.iter().zip(self.rows()).zip(self.scrolled).zip(headings)
        {
            Row::new(title, GREEN, value).paint(ui, half.at, half.width);
            let first = scrolled.min(rows.len().saturating_sub(half.rows));
            let top = half.at + Vec2::Y * TOP;
            for (i, row) in rows.iter().skip(first).take(half.rows).enumerate() {
                row.paint(ui, top + Vec2::Y * i as f32 * ROW, half.width);
            }
            if rows.len() > half.rows {
                // Where in the list this is.
                let per_row = half.rows as f32 * ROW / rows.len() as f32;
                ui.rect(
                    half.at.x + half.width + 4.0,
                    top.y + first as f32 * per_row,
                    2.0,
                    half.rows as f32 * per_row,
                    GRAY,
                );
            }
        }
    }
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
        let given = self.gives.len() as f32 * 2.0 * ICON;
        let room = ((width - value - given - left) / LETTER - 1.0).max(0.0) as usize;
        let text: String = self.text.chars().take(room.max(1)).collect();
        ui.text(at.x + left, at.y, &text, self.color);
        for (i, &(item, count)) in self.gives.iter().rev().enumerate() {
            let at = at + Vec2::new(width - (i + 1) as f32 * 2.0 * ICON, -2.0);
            ui.item(at, ICON, item, [255; 3]);
            if count > 1 {
                amount(ui, at + Vec2::new(0.0, 4.0), count, WHITE);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hud::SMALLEST;
    use taiga_sim::Advancements;
    use taiga_sim::advancements::LONGEST_ADVANCEMENT;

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

    #[test]
    fn what_an_advancement_takes_shows_until_it_is_earned() {
        let one = Advancements::default().all()[0].clone();
        let rows = |has| advancements(&[(one.clone(), has)], &Stats::default()).len();
        assert_eq!((rows(false), rows(true)), (2, 1));
    }

    #[test]
    fn it_all_fits_in_the_smallest_window() {
        let size = Vec2::new(SMALLEST.0 as f32, SMALLEST.1 as f32);
        let [left, right] = halves(size);
        assert!(left.rows > 20 && right.at.x + right.width < size.x);
        assert!(LONGEST_ADVANCEMENT as f32 * LETTER < right.width);
        for one in Advancements::default().all() {
            for when in &one.when {
                let row = goal(when, &Stats::default());
                let letters = row.text.chars().count() + 1 + row.value.chars().count();
                assert!(letters as f32 * LETTER + INDENT <= right.width, "{}", row.text);
            }
        }
        for stat in Stat::ALL {
            // More than anyone gets to.
            let most = if stat.unit() == Unit::Seconds { 9999.0 * 3600.0 + 3599.0 } else { 9_999_999.0 };
            let letters = stat.name().len() + 1 + shown(most, stat.unit()).len();
            assert!(letters as f32 * LETTER <= left.width, "{}", stat.name());
        }
    }
}
