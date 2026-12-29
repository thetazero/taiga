//! The recipe book: what can be made, as icons in groups, above the inventory. That's by hand, with a click, or somewhere
//! in the world, which has a small picture of where.

use crate::hud::{
    self, CELL, Color, GRAY, GREEN, LETTER, Layout, Open, PANEL, POINTED_AT, Painter, RED, SLOT, WHITE, YELLOW, is_in,
};
use crate::scenes::{self, Scene};
use crate::stats::Stats;
use glam::Vec2;
use taiga_sim::methods::{METHODS, Method};
use taiga_sim::wood::Wood;
use taiga_sim::{Block, Group, HOTBAR, Inventory, Item, Need, RECIPES, Sim};

#[derive(Default)]
pub struct Book {
    pub group: Group,
    /// If it's not empty, it's looked for in all groups.
    pub search: String,
    /// Whether keys go to the search bar.
    typing: bool,
    pub only_makeable: bool,
    /// What to show if it's only what can be made.
    makeable: Vec<Entry>,
    /// What's of other wood than spruce, and there's some of that wood for.
    of_wood: Vec<Entry>,
    /// How many rows are scrolled past.
    scrolled: usize,
}

/// Something that can be made.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Entry {
    /// One of `RECIPES`.
    Recipe(usize),
    /// One of `METHODS`.
    Method(usize),
}

impl Entry {
    /// Metal tools and armor come last, as there are many, and it takes long to get there.
    fn all() -> impl Iterator<Item = Self> {
        let recipes = |metal: bool| {
            let is_listed = move |i: &usize| matches!(RECIPES[*i].makes.0, Item::Tool(..) | Item::Armor(_)) == metal;
            (0..RECIPES.len()).filter(is_listed).map(Entry::Recipe)
        };
        recipes(false).chain((0..METHODS.len()).map(Entry::Method)).chain(recipes(true))
    }

    fn group(self) -> Group {
        match self {
            Entry::Recipe(i) => RECIPES[i].group,
            Entry::Method(i) => METHODS[i].group,
        }
    }

    fn makes(self) -> (Item, u32) {
        match self {
            Entry::Recipe(i) => RECIPES[i].makes,
            Entry::Method(i) => METHODS[i].makes(),
        }
    }

    /// Whether it's of other wood than spruce for the look of it.
    fn is_of_other_wood(self) -> bool {
        let Item::Block(block) = self.makes().0 else { return false };
        block.wood().is_some_and(|wood| wood != Wood::Spruce) && !block.is_planks()
    }

    fn needs(self) -> &'static [(Need, u32)] {
        match self {
            Entry::Recipe(i) => RECIPES[i].needs,
            Entry::Method(i) => &METHODS[i].needs,
        }
    }
}

/// Something to point at.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Spot {
    Group(Group),
    Search,
    /// Whether to hide what can't be made.
    Toggle,
    Entry(Entry),
}

const COLUMNS: usize = HOTBAR;
/// The most rows there are, in a window with room for them.
const MAX_ROWS: usize = 4;
/// From the top of the panel to the tabs, and on to the recipes.
const EDGE: f32 = 6.0;
const HEADER: f32 = EDGE + SLOT + 4.0;
/// What's drawn of a slot, without the gap.
const BOX: f32 = SLOT - 2.0;
/// The size of what a recipe needs, next to it.
const ICON: f32 = 14.0;
/// The line between what's said of something and how it's made, and the space above it and below.
const LINE: Color = [72, 77, 82, 255];
const ABOVE_LINE: f32 = 3.0;
const BELOW_LINE: f32 = 4.0;
/// The most letters that can be searched for, and how many of them fit in the bar, with the cursor after them.
const MAX_SEARCH: usize = 20;
const SEARCH_SHOWS: usize = 7;
const SEARCH: Vec2 = Vec2::new((SEARCH_SHOWS + 1) as f32 * LETTER + 8.0, 18.0);
/// How wide an arrow is, with the gaps beside it.
const ARROW: f32 = 18.0;

fn icon(group: Group) -> Item {
    match group {
        Group::Tools => Item::Hatchet,
        Group::Building => Item::Block(Block::Planks),
        Group::Home => Item::Block(Block::Crate),
        Group::Food => Item::Flatbread,
        Group::Clothes => Item::LeatherCoat,
        Group::Boats => Item::Ribs,
    }
}

/// Where the book is.
struct Place {
    /// The top left of the first tab.
    corner: Vec2,
    /// How many rows of recipes it has room for.
    rows: usize,
}

impl Place {
    fn new(layout: &Layout) -> Self {
        // Right above the inventory.
        let slots = layout.slot(HOTBAR);
        let bottom = slots.y - hud::PANEL_TOP - 4.0;
        // Leaving some for the names of tabs.
        let room = (bottom - 14.0 - HEADER - 4.0) / SLOT;
        let rows = (room.max(1.0) as usize).min(MAX_ROWS);
        let top = bottom - 4.0 - rows as f32 * SLOT - HEADER;
        let left = slots.x.min(layout.size.x - COLUMNS as f32 * SLOT - EDGE).max(EDGE);
        Self { corner: Vec2::new(left, top + EDGE), rows }
    }

    fn size(&self) -> Vec2 {
        Vec2::new(COLUMNS as f32 * SLOT + 10.0, HEADER + self.rows as f32 * SLOT + 4.0)
    }

    /// The `i`th place for a recipe.
    fn cell(&self, i: usize) -> Vec2 {
        self.corner + Vec2::new((i % COLUMNS) as f32 * SLOT, HEADER - EDGE + (i / COLUMNS) as f32 * SLOT)
    }

    fn group(&self, group: Group) -> Vec2 {
        self.corner + Vec2::new(group as usize as f32 * SLOT, 0.0)
    }

    fn toggle(&self) -> Vec2 {
        self.corner + Vec2::new((COLUMNS - 1) as f32 * SLOT, 0.0)
    }

    fn search(&self) -> Vec2 {
        // Left of the toggle.
        self.toggle() + Vec2::new(-4.0 - SEARCH.x, (BOX - SEARCH.y) / 2.0)
    }
}

impl Book {
    /// What to show. What's made of other wood than spruce is only there with some of what it's made of, like its planks, or if
    /// it's looked for: it would be the same over and over.
    fn listed(&self) -> Vec<Entry> {
        let search = self.search.trim().to_lowercase();
        let is_listed = |entry: &Entry| {
            let has_wood = || !entry.is_of_other_wood() || self.of_wood.contains(entry);
            let found = match search.as_str() {
                "" => entry.group() == self.group && has_wood(),
                search => entry.makes().0.name().contains(search),
            };
            found && (!self.only_makeable || self.makeable.contains(entry))
        };
        Entry::all().filter(is_listed).collect()
    }

    /// Notice what there's enough for now. Not while a recipe is pointed at, or making the last of it would put another
    /// under the cursor.
    pub fn update(&mut self, inventory: &Inventory, layout: &Layout, cursor: Vec2) {
        if !matches!(self.at(layout, cursor), Some(Spot::Entry(_))) {
            let has_some = |need: &(Need, u32)| {
                need.0.items().iter().any(|&item| matches!(item, Item::Block(_)) && inventory.count(item) > 0)
            };
            let has_wood = |entry: &Entry| entry.is_of_other_wood() && entry.needs().iter().any(has_some);
            self.of_wood = Entry::all().filter(has_wood).collect();
            self.makeable = Entry::all().filter(|entry| inventory.has(entry.needs())).collect();
        }
    }

    /// The next time it's opened, it's in the same group, but isn't searching.
    pub fn close(&mut self) {
        *self = Self { group: self.group, only_makeable: self.only_makeable, ..Self::default() };
    }

    /// The first row that's shown, when this many recipes are listed.
    fn first_row(&self, rows: usize, listed: usize) -> usize {
        self.scrolled.min(listed.div_ceil(COLUMNS).saturating_sub(rows))
    }

    pub fn scroll(&mut self, layout: &Layout, by: i32) {
        let (rows, listed) = (Place::new(layout).rows, self.listed().len());
        self.scrolled = self.first_row(rows, listed).saturating_add_signed(by as isize);
        self.scrolled = self.first_row(rows, listed);
    }

    /// What's in view, and where.
    fn shown(&self, place: &Place) -> Vec<(Entry, Vec2)> {
        let listed = self.listed();
        let first = self.first_row(place.rows, listed.len()) * COLUMNS;
        let shown = listed.into_iter().skip(first).take(place.rows * COLUMNS);
        shown.enumerate().map(|(i, entry)| (entry, place.cell(i))).collect()
    }

    /// Whether the book is at a pixel.
    pub fn covers(layout: &Layout, pixel: Vec2) -> bool {
        let place = Place::new(layout);
        is_in(pixel / layout.scale, place.corner - EDGE, place.size())
    }

    /// What's at a pixel.
    pub fn at(&self, layout: &Layout, pixel: Vec2) -> Option<Spot> {
        let (place, p) = (Place::new(layout), pixel / layout.scale);
        let on = |at, size| is_in(p, at, size);
        let slot = Vec2::splat(SLOT);
        if on(place.search(), SEARCH) {
            Some(Spot::Search)
        } else if on(place.toggle(), slot) {
            Some(Spot::Toggle)
        } else if let Some(group) = Group::ALL.into_iter().find(|&g| on(place.group(g), slot)) {
            Some(Spot::Group(group))
        } else {
            self.shown(&place).into_iter().find(|&(_, at)| on(at, slot)).map(|(entry, _)| Spot::Entry(entry))
        }
    }

    /// Returns which of `RECIPES` to make, if one was clicked.
    pub fn click(&mut self, layout: &Layout, pixel: Vec2) -> Option<usize> {
        let spot = self.at(layout, pixel);
        self.typing = spot == Some(Spot::Search);
        match spot? {
            Spot::Group(group) => {
                self.group = group;
                self.search.clear();
                self.scrolled = 0;
            }
            Spot::Toggle => {
                self.only_makeable = !self.only_makeable;
                self.scrolled = 0;
            }
            Spot::Search | Spot::Entry(Entry::Method(_)) => {}
            Spot::Entry(Entry::Recipe(i)) => return Some(i),
        }
        None
    }

    pub fn is_typing(&self) -> bool {
        self.typing
    }

    pub fn stop_typing(&mut self) {
        self.typing = false;
    }

    /// Returns whether it's something that can be typed, rather than Escape, say.
    pub fn type_in(&mut self, text: &str) -> bool {
        if text.is_empty() || text.contains(char::is_control) {
            return false;
        }
        let room = MAX_SEARCH.saturating_sub(self.search.chars().count());
        self.search.extend(text.chars().take(room));
        self.scrolled = 0;
        true
    }

    pub fn erase(&mut self) {
        self.search.pop();
        self.scrolled = 0;
    }

    pub fn paint(&self, ui: &mut Painter, sim: &Sim, layout: &Layout, pointed_at: Option<Spot>) {
        let place = Place::new(layout);
        ui.boxed(place.corner - EDGE, place.size(), None, PANEL);
        let cell = |ui: &mut Painter, at: Vec2, spot, chosen| {
            if chosen {
                ui.rect(at.x - 1.0, at.y - 1.0, SLOT, SLOT, YELLOW);
            }
            let color = if pointed_at == Some(spot) { POINTED_AT } else { CELL };
            ui.boxed(at, Vec2::splat(BOX), None, color);
        };
        for group in Group::ALL {
            let at = place.group(group);
            cell(ui, at, Spot::Group(group), self.search.trim().is_empty() && group == self.group);
            ui.item(at + 3.0, 18.0, icon(group), [255; 3]);
        }

        let at = place.search();
        ui.boxed(at, SEARCH, None, if pointed_at == Some(Spot::Search) { POINTED_AT } else { CELL });
        let text = at + Vec2::new(4.0, 5.0);
        if self.search.is_empty() && !self.typing {
            ui.text(text.x, text.y, "Search", GRAY);
        }
        // The end of it, which is being typed.
        let letters = self.search.chars().count();
        let shown: String = self.search.chars().skip(letters.saturating_sub(SEARCH_SHOWS)).collect();
        ui.text(text.x, text.y, &shown, WHITE);
        if self.typing {
            let x = text.x + letters.min(SEARCH_SHOWS) as f32 * LETTER;
            ui.rect(x, text.y - 1.0, 1.0, LETTER + 2.0, WHITE);
        }

        let at = place.toggle();
        cell(ui, at, Spot::Toggle, self.only_makeable);
        // A check mark.
        let color = if self.only_makeable { GREEN } else { GRAY };
        for (x, y) in [(5, 11), (7, 13), (9, 15), (11, 13), (13, 11), (15, 9), (17, 7)] {
            ui.rect(at.x + x as f32, at.y + y as f32 - 2.0, 2.0, 4.0, color);
        }

        for (entry, at) in self.shown(&place) {
            let (item, count) = entry.makes();
            cell(ui, at, Spot::Entry(entry), false);
            let can = sim.inventory.has(entry.needs());
            ui.item(at + Vec2::new(3.0, 1.0), 18.0, item, [255; 3]);
            if let Entry::Method(i) = entry
                && let Some(sign) = scenes::sign(METHODS[i].way)
            {
                ui.item(at + Vec2::new(0.0, 12.0), 12.0, sign, [255; 3]);
            }
            if !can {
                // Grayed out.
                ui.boxed(at, Vec2::splat(BOX), None, [60, 64, 68, 190]);
            }
            if count > 1 {
                hud::amount(ui, at + Vec2::new(0.0, 15.0), count, if can { WHITE } else { GRAY });
            }
        }
        let listed = self.listed().len();
        let all = listed.div_ceil(COLUMNS);
        if all > place.rows {
            // Where in the list this is.
            let per_row = (place.rows as f32 * SLOT - 2.0) / all as f32;
            let at = place.cell(0) + Vec2::new(COLUMNS as f32 * SLOT - 1.0, 0.0);
            let y = at.y + self.first_row(place.rows, listed) as f32 * per_row;
            ui.rect(at.x, y, 3.0, place.rows as f32 * per_row, GRAY);
        }
    }

    /// What's pointed at, next to it.
    pub fn describe(&self, ui: &mut Painter, sim: &Sim, layout: &Layout, spot: Spot, open: &Open) {
        let place = Place::new(layout);
        let entry = match spot {
            Spot::Group(group) => return hud::label(ui, place.group(group), group.name()),
            Spot::Toggle => return hud::label(ui, place.toggle(), "only what you can make"),
            Spot::Search => return,
            Spot::Entry(entry) => entry,
        };
        let name = |(item, count): (Item, u32)| format!("{count} {}", item.name());
        let (makes, needs) = (entry.makes(), entry.needs());
        let title = if makes.1 > 1 { name(makes) } else { makes.0.name().into() };
        let fills = hud::fills(makes.0).map(|fills| if makes.1 > 1 { fills + " each" } else { fills });
        let have = |need: &Need| sim.inventory.count_for(need);
        let text = |(need, count): &(Need, u32)| format!("{}/{count} {}", have(need), need.name());
        // All that will do, side by side.
        let icons = |need: &Need| need.items().len() as f32 * ICON + 6.0;
        let widths = needs.iter().map(|n| icons(&n.0) + text(n).len() as f32 * LETTER);
        let steps = if let Entry::Method(i) = entry { steps(&METHODS[i]) } else { Vec::new() };
        let steps_size = steps.iter().map(Step::size).fold(Vec2::ZERO, |a, b| Vec2::new(a.x + b.x, a.y.max(b.y)));
        let letters = title.len().max(fills.as_ref().map_or(0, String::len));
        let stats = Stats::of_new(makes, sim.heat.air(), open.detail);
        let shown = stats.size();
        let width = widths.fold(steps_size.x.max(letters as f32 * LETTER).max(shown.x), f32::max);
        let stats_from = if fills.is_some() { 32.0 } else { 19.0 };
        let line = stats_from + shown.y + ABOVE_LINE;
        let top = line + 1.0 + BELOW_LINE;
        let below = if steps.is_empty() { top } else { top + steps_size.y + 5.0 };
        let size = Vec2::new(width + 12.0, below + 3.0 + needs.len() as f32 * 17.0);
        let at = hud::tip(ui, layout, open.cursor, size);
        ui.text(at.x + 6.0, at.y + 6.0, &title, WHITE);
        if let Some(fills) = fills {
            ui.text(at.x + 6.0, at.y + 19.0, &fills, GREEN);
        }
        stats.paint(ui, at + Vec2::new(6.0, stats_from));
        ui.rect(at.x + 6.0, at.y + line, width, 1.0, LINE);
        let mut left = at.x + 6.0;
        for step in &steps {
            let size = step.size();
            step.paint(ui, Vec2::new(left, at.y + top + ((steps_size.y - size.y) / 2.0).round()));
            left += size.x;
        }
        for (row, need) in needs.iter().enumerate() {
            let line = at + Vec2::new(6.0, below + row as f32 * 17.0);
            for (i, &item) in need.0.items().iter().enumerate() {
                ui.item(line + Vec2::new(i as f32 * ICON, 0.0), ICON, item, [255; 3]);
            }
            let color = if have(&need.0) >= need.1 { WHITE } else { RED };
            ui.text(line.x + icons(&need.0), line.y + 4.0, &text(need), color);
        }
    }
}

/// Part of the picture of how something is made, from left to right.
enum Step {
    Item(Item, u32),
    Arrow,
    Scene(&'static Scene),
}

/// What goes in, where, and what comes out.
fn steps(method: &Method) -> Vec<Step> {
    let goes_in = method.needs.iter().map(|(need, count)| Step::Item(need.items()[0], *count));
    let comes_out = method.gives.iter().map(|&(item, count)| Step::Item(item, count));
    let place = Scene::of(method.way).map(|scene| [Step::Arrow, Step::Scene(scene)]);
    goes_in.chain(place.into_iter().flatten()).chain([Step::Arrow]).chain(comes_out).collect()
}

impl Step {
    fn size(&self) -> Vec2 {
        match self {
            Step::Item(..) => Vec2::splat(SLOT),
            Step::Arrow => Vec2::new(ARROW, 7.0),
            Step::Scene(scene) => scene.size(),
        }
    }

    fn paint(&self, ui: &mut Painter, at: Vec2) {
        match *self {
            Step::Item(item, count) => {
                ui.item(at + 2.0, 20.0, item, [255; 3]);
                if count > 1 {
                    hud::amount(ui, at + Vec2::new(0.0, 16.0), count, WHITE);
                }
            }
            Step::Arrow => {
                ui.rect(at.x + 4.0, at.y + 3.0, 10.0, 1.0, WHITE);
                for i in 1..4 {
                    let i = i as f32;
                    ui.rect(at.x + 13.0 - i, at.y + 3.0 - i, 1.0, 2.0 * i + 1.0, WHITE);
                }
            }
            Step::Scene(scene) => scene.paint(ui, at),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use taiga_sim::ALL_SLOTS;

    const SIZES: [(u32, u32); 5] = [(1280, 720), (1600, 900), (560, 400), (3840, 2160), (800, 2000)];

    fn pixel(layout: &Layout, p: Vec2) -> Vec2 {
        (p + 5.0) * layout.scale
    }

    #[test]
    fn the_cursor_finds_what_is_drawn() {
        for size in SIZES {
            let layout = Layout::new(size);
            let place = Place::new(&layout);
            let book = Book::default();
            let at = |p| book.at(&layout, pixel(&layout, p));
            assert_eq!(at(place.search()), Some(Spot::Search));
            assert_eq!(at(place.toggle()), Some(Spot::Toggle));
            for group in Group::ALL {
                assert_eq!(at(place.group(group)), Some(Spot::Group(group)));
            }
            for (i, p) in book.shown(&place) {
                assert_eq!(at(p), Some(Spot::Entry(i)));
            }
            for i in 0..ALL_SLOTS {
                assert_eq!(at(layout.slot(i)), None);
            }
            assert!((place.corner - EDGE).min_element() >= 0.0, "{size:?}");
            for i in 0..place.rows * COLUMNS {
                assert!(is_in(place.cell(i) + BOX, Vec2::ZERO, layout.size), "{size:?}");
                assert_eq!(layout.slot_at(pixel(&layout, place.cell(i))), None, "{size:?}");
            }
        }
    }

    #[test]
    fn any_number_of_recipes_can_be_scrolled_to() {
        for size in SIZES {
            let rows = Place::new(&Layout::new(size)).rows;
            for listed in [0, 1, COLUMNS, 500] {
                let book = Book { scrolled: usize::MAX, ..Book::default() };
                let shown_to = (book.first_row(rows, listed) + rows) * COLUMNS;
                assert!(shown_to >= listed && book.first_row(rows, listed) * COLUMNS <= listed);
            }
        }
    }

    #[test]
    fn searches_every_group() {
        let mut book = Book::default();
        let names = |book: &Book| book.listed().iter().map(|e| e.makes().0.name()).collect::<Vec<_>>();
        for group in Group::ALL {
            book.group = group;
            assert!(!names(&book).is_empty() && book.listed().iter().all(|e| e.group() == group));
            book.search.clear();
            assert!(book.type_in("BE") && book.type_in("d"));
            assert_eq!(names(&book), ["bed", "small animal bed", "large animal bed"]);
            book.erase();
            book.erase();
            book.erase();
        }
        assert!(!book.type_in("\u{1b}"));
    }

    #[test]
    fn what_is_of_other_wood_is_there_with_some_to_make_it_of_or_if_it_is_searched_for() {
        let layout = Layout::new((1280, 720));
        let mut book = Book { group: Group::Building, ..Book::default() };
        let has = |book: &Book, block| book.listed().iter().any(|e| e.makes().0 == Item::Block(block));
        let mut inventory = Inventory::default();
        inventory.add(Item::Block(Block::PinePlanks), 1);
        book.update(&inventory, &layout, Vec2::ZERO);
        let stairs = [Block::Stairs, Block::PineStairs, Block::LarchStairs];
        assert_eq!(stairs.map(|block| has(&book, block)), [true, true, false]);
        assert!(has(&book, Block::LarchPlanks));
        // Shingles are split from logs.
        let shingles = [Block::Shingles, Block::PineShingles, Block::LarchShingles];
        assert_eq!(shingles.map(|block| has(&book, block)), [true, false, false]);
        inventory.add(Item::Block(Block::LarchLog), 1);
        book.update(&inventory, &layout, Vec2::ZERO);
        assert_eq!(shingles.map(|block| has(&book, block)), [true, false, true]);
        assert!(book.type_in("stairs"));
        assert_eq!(stairs.map(|block| has(&book, block)), [true; 3]);
    }

    #[test]
    fn hides_what_cannot_be_made_but_not_under_the_cursor() {
        let layout = Layout::new((1280, 720));
        let place = Place::new(&layout);
        let mut inventory = Inventory::default();
        inventory.add(Item::Stick, 3);
        inventory.add(Item::Rock, 1);
        let mut book = Book::default();
        assert!(book.click(&layout, pixel(&layout, place.toggle())).is_none());
        book.update(&inventory, &layout, Vec2::ZERO);
        let on_spear = pixel(&layout, place.cell(0));
        let spear = &RECIPES[book.click(&layout, on_spear).expect("it can be made")];
        assert!(spear.makes.0 == Item::Spear && book.listed().len() == 1);
        assert!(inventory.craft(spear));
        book.update(&inventory, &layout, on_spear);
        assert_eq!(book.listed().len(), 1);
        book.update(&inventory, &layout, Vec2::ZERO);
        assert!(book.listed().is_empty());
    }

    #[test]
    fn what_is_made_in_the_world_is_found_but_not_made_by_a_click() {
        let layout = Layout::new((1280, 720));
        let mut book = Book::default();
        assert!(book.type_in("leather"));
        let leather =
            book.listed().into_iter().find(|e| e.makes().0 == Item::Leather).expect("it's there from the start");
        let (_, at) = book.shown(&Place::new(&layout)).into_iter().find(|s| s.0 == leather).expect("it's in view");
        assert_eq!(book.click(&layout, pixel(&layout, at)), None);
        assert!(METHODS.iter().enumerate().all(|(i, _)| Entry::all().any(|e| e == Entry::Method(i))));
        assert_eq!(Entry::all().count(), RECIPES.len() + METHODS.len());
    }
}
