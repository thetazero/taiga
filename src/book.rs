//! The recipe book: what can be made, as icons in groups, above the inventory. That's by hand, with a click, or somewhere
//! in the world, which has a small picture of where, and with a click, a page of the recipe viewer that says what to do.

use crate::hud::{
    self, CELL, GRAY, GREEN, LETTER, Layout, PANEL, POINTED_AT, Painter, RED, SLOT, WHITE, YELLOW, is_in,
};
use crate::scenes;
use crate::steps::{self, NEXT_TO_CURSOR};
use crate::viewer::Spot as Pointed;
use glam::Vec2;
use taiga_sim::methods::METHODS;
use taiga_sim::sources;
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

/// Something that can be made, or found.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Entry {
    /// One of `RECIPES`.
    Recipe(usize),
    /// One of `METHODS`, for all that are alike: the first of them.
    Method(usize),
    /// Nobody can make it. It's only there if it's searched for.
    Found(Item),
}

impl Entry {
    /// All that's made. Metal tools, armor and shields come last, as there are many, and it takes long to get there.
    pub fn all() -> impl Iterator<Item = Self> {
        let recipes = |metal: bool| {
            let is_metal = |item| matches!(item, Item::Tool(..) | Item::Armor(_) | Item::RimmedShield(_));
            let is_listed = move |i: &usize| is_metal(RECIPES[*i].makes.0) == metal;
            (0..RECIPES.len()).filter(is_listed).map(Entry::Recipe)
        };
        let is_first = |i: &usize| METHODS[*i].alike().next() == Some(&METHODS[*i]);
        let methods = (0..METHODS.len()).filter(is_first).map(Entry::Method);
        recipes(false).chain(methods).chain(recipes(true))
    }

    fn group(self) -> Option<Group> {
        match self {
            Entry::Recipe(i) => Some(RECIPES[i].group),
            Entry::Method(i) => Some(METHODS[i].group),
            Entry::Found(_) => None,
        }
    }

    pub fn makes(self) -> (Item, u32) {
        match self {
            Entry::Recipe(i) => RECIPES[i].makes,
            Entry::Method(i) => METHODS[i].makes(),
            Entry::Found(item) => (item, 1),
        }
    }

    /// Whether it's of other wood than spruce for the look of it.
    pub fn is_of_other_wood(self) -> bool {
        let Item::Block(block) = self.makes().0 else { return false };
        block.wood().is_some_and(|wood| wood != Wood::Spruce) && !block.is_planks()
    }

    /// What it takes. Each of these will do.
    pub fn needs(self) -> Vec<&'static [(Need, u32)]> {
        match self {
            Entry::Recipe(i) => vec![RECIPES[i].needs],
            Entry::Method(i) => METHODS[i].alike().map(|method| &method.needs[..]).collect(),
            Entry::Found(_) => Vec::new(),
        }
    }

    /// Of all that are alike, the first that there's enough for, or else the first.
    pub fn chosen(self, inventory: &Inventory) -> Self {
        let Entry::Method(i) = self else { return self };
        let enough = METHODS[i].alike().find(|method| inventory.has(&method.needs));
        enough.and_then(|method| METHODS.iter().position(|other| other == method)).map_or(self, Entry::Method)
    }

    fn is_makeable(self, inventory: &Inventory) -> bool {
        self.needs().into_iter().any(|needs| inventory.has(needs))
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
/// The most letters that can be searched for, and how many of them fit in the bar, with the cursor after them.
const MAX_SEARCH: usize = 20;
const SEARCH_SHOWS: usize = 7;
const SEARCH: Vec2 = Vec2::new((SEARCH_SHOWS + 1) as f32 * LETTER + 8.0, 18.0);
/// The most letters in a line about where something is found.
const FOUND_LETTERS: usize = 36;
/// How high a row for something that's needed is, and a line of text.
pub const ROW: f32 = 17.0;
const LINE: f32 = 12.0;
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
                "" => entry.group() == Some(self.group) && has_wood(),
                search => entry.makes().0.name().contains(search),
            };
            found && (!self.only_makeable || self.makeable.contains(entry))
        };
        Entry::all().chain(sources::found_items().map(Entry::Found)).filter(is_listed).collect()
    }

    /// Notice what there's enough for now. Not while a recipe is pointed at, or making the last of it would put another
    /// under the cursor.
    pub fn update(&mut self, inventory: &Inventory, layout: &Layout, cursor: Vec2) {
        if !matches!(self.at(layout, cursor), Some(Spot::Entry(_))) {
            let has_some = |need: &(Need, u32)| {
                need.0.items().iter().any(|&item| matches!(item, Item::Block(_)) && inventory.count(item) > 0)
            };
            let has_wood =
                |entry: &Entry| entry.is_of_other_wood() && entry.needs().into_iter().flatten().any(has_some);
            self.of_wood = Entry::all().filter(has_wood).collect();
            self.makeable = Entry::all().filter(|entry| entry.is_makeable(inventory)).collect();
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

    /// Returns what was clicked, if that's something to make or to look up.
    pub fn click(&mut self, layout: &Layout, pixel: Vec2) -> Option<Entry> {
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
            Spot::Search => {}
            Spot::Entry(entry) => return Some(entry),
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
            let (item, count) = entry.chosen(&sim.inventory).makes();
            cell(ui, at, Spot::Entry(entry), false);
            let can = entry.is_makeable(&sim.inventory);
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
    pub fn describe(&self, ui: &mut Painter, sim: &Sim, layout: &Layout, spot: Spot, cursor: Vec2) {
        let place = Place::new(layout);
        let entry = match spot {
            Spot::Group(group) => return hud::label(ui, place.group(group), group.name()),
            Spot::Toggle => return hud::label(ui, place.toggle(), "only what you can make"),
            Spot::Search => return,
            Spot::Entry(entry) => entry.chosen(&sim.inventory),
        };
        let makes = entry.makes();
        let title = if makes.1 > 1 { format!("{} {}", makes.1, makes.0.name()) } else { makes.0.name().into() };
        let fills = hud::fills(makes.0).map(|fills| if makes.1 > 1 { fills + " each" } else { fills });
        let rows = needed(entry, &sim.inventory);
        let steps = match entry {
            Entry::Method(i) => {
                let method = &METHODS[i];
                NEXT_TO_CURSOR.steps(&method.needs, Some(method.way), &method.gives, None)
            }
            Entry::Recipe(_) | Entry::Found(_) => Vec::new(),
        };
        let steps_size = steps::size_of(&steps);
        let found = if let Entry::Found(item) = entry { sources::found(item) } else { None };
        let found = hud::wrapped(found.unwrap_or_default(), FOUND_LETTERS);
        let found_wide = found.iter().map(String::len).max().unwrap_or(0);
        let letters = title.len().max(fills.as_ref().map_or(0, String::len)).max(found_wide);
        let width = rows.iter().map(Needed::width).fold(steps_size.x.max(letters as f32 * LETTER), f32::max);
        let top = if fills.is_some() { 32.0 } else { 19.0 };
        let below = if steps.is_empty() { top } else { top + steps_size.y + 5.0 };
        let size = Vec2::new(width + 12.0, below + 3.0 + rows.len() as f32 * ROW + found.len() as f32 * LINE);
        let at = hud::tip(ui, layout, cursor, size);
        ui.text(at.x + 6.0, at.y + 6.0, &title, WHITE);
        if let Some(fills) = fills {
            ui.text(at.x + 6.0, at.y + 19.0, &fills, GREEN);
        }
        for (i, line) in found.iter().enumerate() {
            ui.text(at.x + 6.0, at.y + top + 1.0 + i as f32 * LINE, line, GRAY);
        }
        for (at, part) in steps::beside(steps, at + Vec2::new(6.0, top)) {
            part.paint(ui, at, None);
        }
        for (i, row) in rows.iter().enumerate() {
            row.paint(ui, at + Vec2::new(6.0, below + i as f32 * ROW));
        }
    }
}

/// Something that's needed, and how much of it there is.
pub struct Needed {
    /// All that will do, side by side.
    icons: Vec<Item>,
    text: String,
    is_enough: bool,
    /// What it is to who points at it.
    pub spot: Pointed,
}

/// All that something takes. If there's a choice, each that comes after another says so, and all say how much it makes, if that
/// isn't the same.
pub fn needed(entry: Entry, inventory: &Inventory) -> Vec<Needed> {
    let made: Vec<_> = match entry {
        Entry::Recipe(_) | Entry::Found(_) => vec![entry.makes().1],
        Entry::Method(i) => METHODS[i].alike().map(|method| method.makes().1).collect(),
    };
    let differs = made.iter().any(|count| *count != made[0]);
    let row = |choice: usize, i: usize, (need, count): &(Need, u32)| {
        let have = inventory.count_for(need);
        let or = if choice > 0 && i == 0 { "or " } else { "" };
        let makes = if differs && i == 0 { format!(", makes {}", made[choice]) } else { String::new() };
        Needed {
            icons: need.items().to_vec(),
            text: format!("{or}{have}/{count} {}{makes}", need.name()),
            is_enough: have >= *count,
            spot: steps::spot_of(need.items()[0], need),
        }
    };
    let choices = entry.needs().into_iter().enumerate();
    choices
        .flat_map(|(choice, needs)| needs.iter().enumerate().map(move |(i, need)| (choice, i, need)))
        .map(|(choice, i, need)| row(choice, i, need))
        .collect()
}

impl Needed {
    pub fn with_one_icon(mut self) -> Self {
        self.icons.truncate(1);
        self
    }

    fn icons_width(&self) -> f32 {
        self.icons.len() as f32 * ICON + 6.0
    }

    fn width(&self) -> f32 {
        self.icons_width() + self.text.len() as f32 * LETTER
    }

    pub fn size(&self) -> Vec2 {
        Vec2::new(self.width(), ROW)
    }

    pub fn paint(&self, ui: &mut Painter, at: Vec2) {
        for (i, &item) in self.icons.iter().enumerate() {
            ui.item(at + Vec2::new(i as f32 * ICON, 0.0), ICON, item, [255; 3]);
        }
        let color = if self.is_enough { WHITE } else { RED };
        ui.text(at.x + self.icons_width(), at.y + 4.0, &self.text, color);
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
            assert!(!names(&book).is_empty() && book.listed().iter().all(|e| e.group() == Some(group)));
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
        let Some(Entry::Recipe(spear)) = book.click(&layout, on_spear) else { panic!("it can be made") };
        let spear = &RECIPES[spear];
        assert!(spear.makes.0 == Item::Spear && book.listed().len() == 1);
        assert!(inventory.craft(spear));
        book.update(&inventory, &layout, on_spear);
        assert_eq!(book.listed().len(), 1);
        book.update(&inventory, &layout, Vec2::ZERO);
        assert!(book.listed().is_empty());
    }

    #[test]
    fn what_nobody_makes_is_there_only_if_it_is_searched_for() {
        let mut book = Book::default();
        let salt = Entry::Found(Item::Salt);
        assert!(Group::ALL.into_iter().all(|group| !Book { group, ..Book::default() }.listed().contains(&salt)));
        assert!(book.type_in("salt") && book.listed().contains(&salt));
        book.update(&Inventory::default(), &Layout::new((1280, 720)), Vec2::ZERO);
        book.only_makeable = true;
        assert!(!book.listed().contains(&salt));
    }

    #[test]
    fn what_is_made_the_same_way_of_other_things_is_there_once() {
        let made = |item| Entry::all().filter(|entry| entry.makes().0 == item).collect::<Vec<_>>();
        let [charcoal] = made(Item::Charcoal)[..] else { panic!("it's there once") };
        let mut inventory = Inventory::default();
        assert!(!charcoal.is_makeable(&inventory));
        inventory.add(Item::Block(Block::ThinPineLog), 1);
        assert!(charcoal.is_makeable(&inventory));
        let texts: Vec<_> = needed(charcoal, &inventory).into_iter().map(|row| row.text).collect();
        assert_eq!(texts, ["0/1 any thick log, makes 2", "or 1/1 any thin log, makes 1"]);
        // It says how much it makes of what there is.
        assert_eq!(charcoal.chosen(&inventory).makes().1, 1);
        assert_eq!(charcoal.chosen(&Inventory::default()), charcoal);
        inventory.add(Item::Block(Block::BirchLog), 1);
        assert_eq!(charcoal.chosen(&inventory).makes().1, 2);
        // At water, and in a fire.
        assert_eq!(made(Item::Dough).len(), 2);
        for method in METHODS.iter() {
            assert_eq!(
                made(method.makes().0)
                    .iter()
                    .filter(|e| matches!(e, Entry::Method(i) if METHODS[*i].way == method.way))
                    .count(),
                1
            );
        }
    }
}
