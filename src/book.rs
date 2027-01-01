//! The recipe book: what can be made, as icons in groups, above the inventory. That's by hand, or somewhere in the
//! world, which has a small picture of where. A click on something in it makes that. A key shows how to get what's pointed at, in
//! a big picture, in which a click on anything shows how to get that, and nothing is made.

use crate::hud::{
    self, CELL, GRAY, GREEN, LETTER, Layout, PANEL, POINTED_AT, Painter, RED, SLOT, WHITE, YELLOW, is_in,
};
use crate::scenes::{self, LARGE, Of, Scene};
use glam::Vec2;
use std::time::{Duration, Instant};
use taiga_sim::animals::Kind;
use taiga_sim::methods::{METHODS, Method, Way};
use taiga_sim::sources::{Deed, SOURCES, Source};
use taiga_sim::wood::Wood;
use taiga_sim::{Block, Group, HOTBAR, Inventory, Item, Need, RECIPES, Sim};

#[derive(Default)]
pub struct Book {
    pub group: Group,
    /// If it's not empty, it's looked for in all groups.
    pub search: String,
    /// Whether keys go to the search bar.
    typing: bool,
    /// When it last changed.
    typed_at: Option<Instant>,
    pub only_makeable: bool,
    /// What to show if it's only what can be made.
    makeable: Vec<Entry>,
    /// What's of other wood than spruce, and there's some of that wood for.
    of_wood: Vec<Entry>,
    /// How many rows are scrolled past.
    scrolled: usize,
    /// What there's a big picture of, over all else: the last of these. The others led to it.
    pictured: Vec<Topic>,
}

/// What there's a big picture of.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Topic {
    /// All ways to get it.
    Item(Item),
    /// How to do it, whatever it's done with.
    Way(Way),
}

impl Topic {
    pub fn named(name: &str) -> Option<Self> {
        let way = || Way::ALL.into_iter().find(|way| way.name() == name).map(Topic::Way);
        Item::named(name).map(Topic::Item).or_else(way)
    }

    fn name(self) -> &'static str {
        match self {
            Topic::Item(item) => item.name(),
            Topic::Way(way) => way.name(),
        }
    }

    /// What food gives, say.
    fn fills(self) -> Option<String> {
        if let Topic::Item(item) = self { hud::fills(item) } else { None }
    }

    fn is_empty(self) -> bool {
        matches!(self, Topic::Item(item) if Entry::ways(item).is_empty())
    }

    fn sections(self, inventory: &Inventory) -> Vec<Section> {
        match self {
            Topic::Item(item) => {
                Entry::ways(item).into_iter().map(|entry| Section::of_entry(entry, inventory)).collect()
            }
            Topic::Way(way) => vec![Section::new(vec![Step::Scene(Scene::of(Of::Way(way)))], Vec::new(), way.how())],
        }
    }
}

/// A way to get something.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Entry {
    /// One of `RECIPES`.
    Recipe(usize),
    /// One of `METHODS`, for all that are alike: the first of them.
    Method(usize),
    /// One of `SOURCES`. It's not in the book itself, but other things are made of what comes of it.
    Source(usize),
}

impl Entry {
    /// All ways to get an item: first where it comes from, and then how it's made.
    fn ways(item: Item) -> Vec<Self> {
        let sources = (0..SOURCES.len()).map(Entry::Source);
        sources.chain(Self::all()).filter(|entry| entry.makes().0 == item).collect()
    }

    /// Metal tools, armor and shields come last, as there are many, and it takes long to get there.
    fn all() -> impl Iterator<Item = Self> {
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
            Entry::Source(_) => None,
        }
    }

    fn makes(self) -> (Item, u32) {
        match self {
            Entry::Recipe(i) => RECIPES[i].makes,
            Entry::Method(i) => METHODS[i].makes(),
            Entry::Source(i) => (SOURCES[i].0, 1),
        }
    }

    /// Where it's found, if it just lies there.
    fn place(self) -> Option<String> {
        let Entry::Source(i) = self else { return None };
        if let Source::Found(place) = SOURCES[i].1 { Some(format!("Found {}.", place.name())) } else { None }
    }

    fn steps(self) -> Vec<Step> {
        match self {
            Entry::Method(i) => steps(&METHODS[i]),
            Entry::Recipe(i) => by_hand(i),
            Entry::Source(i) => from(SOURCES[i].0, &SOURCES[i].1),
        }
    }

    /// Whether it's of other wood than spruce for the look of it.
    fn is_of_other_wood(self) -> bool {
        let Item::Block(block) = self.makes().0 else { return false };
        block.wood().is_some_and(|wood| wood != Wood::Spruce) && !block.is_planks()
    }

    /// What it takes. Each of these will do.
    fn needs(self) -> Vec<&'static [(Need, u32)]> {
        match self {
            Entry::Recipe(i) => vec![RECIPES[i].needs],
            Entry::Method(i) => METHODS[i].alike().map(|method| &method.needs[..]).collect(),
            Entry::Source(_) => Vec::new(),
        }
    }

    /// Of all that are alike, the first that there's enough for, or else the first.
    fn chosen(self, inventory: &Inventory) -> Self {
        let Entry::Method(i) = self else { return self };
        let enough = METHODS[i].alike().find(|method| inventory.has(&method.needs));
        enough.and_then(|method| METHODS.iter().position(|other| other == method)).map_or(self, Entry::Method)
    }

    fn is_makeable(self, inventory: &Inventory) -> bool {
        self.needs().into_iter().any(|needs| inventory.has(needs))
    }

    /// Which of `RECIPES` it is, if it's made by hand.
    fn by_hand(self) -> Option<usize> {
        if let Entry::Recipe(i) = self { Some(i) } else { None }
    }
}

/// What the key does, as nobody would guess that.
const SHOWS: &str = "R: how to get it";

/// Something to point at.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Spot {
    Group(Group),
    Search,
    /// Whether to hide what can't be made.
    Toggle,
    Entry(Entry),
}

/// How soon after a letter another may still come.
const TYPES: Duration = Duration::from_millis(700);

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
/// How big an arrow is, with the gaps beside it.
const ARROW: Vec2 = Vec2::new(18.0, 7.0);
/// How high a row for something that's needed is, and a line of text.
const ROW: f32 = 17.0;
const LINE: f32 = 12.0;
/// Around what's in the big picture, and how wide that is at least, for the text.
const INSET: f32 = 12.0;
const WIDE: f32 = 340.0;
/// The button to the picture before, and how far it moves the title.
const BACK: &str = "Back";
const BACK_WIDE: f32 = BACK.len() as f32 * LETTER + 12.0;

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
        Entry::all().filter(is_listed).collect()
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

    /// What's made by what's at a pixel.
    pub fn item_at(&self, layout: &Layout, pixel: Vec2) -> Option<Item> {
        if let Some(Spot::Entry(entry)) = self.at(layout, pixel) { Some(entry.makes().0) } else { None }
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
            Spot::Search => self.typed_at = None,
            Spot::Entry(entry) => return entry.by_hand(),
        }
        None
    }

    pub fn has_picture(&self) -> bool {
        !self.pictured.is_empty()
    }

    /// Returns whether there was one.
    pub fn close_picture(&mut self) -> bool {
        !std::mem::take(&mut self.pictured).is_empty()
    }

    /// Show this, if there's anything on it, one step deeper than what's shown.
    pub fn picture(&mut self, topic: Topic) -> Option<()> {
        if topic.is_empty() {
            return None;
        }
        self.typing = false;
        self.pictured.push(topic);
        Some(())
    }

    /// Show how to get what's at a pixel of the big picture.
    pub fn follow(&mut self, layout: &Layout, pixel: Vec2, inventory: &Inventory) {
        let link = self.big_picture(layout.size, inventory).and_then(|picture| picture.link_at(pixel / layout.scale));
        if let Some(Link::To(topic)) = link {
            self.pictured.push(topic);
        }
    }

    /// With the big picture open. A click outside closes it.
    pub fn click_picture(&mut self, layout: &Layout, pixel: Vec2, inventory: &Inventory) {
        let Some(picture) = self.big_picture(layout.size, inventory) else { return };
        let p = pixel / layout.scale;
        match picture.link_at(p) {
            Some(Link::Back) => {
                self.pictured.pop();
            }
            Some(Link::To(topic)) => self.pictured.push(topic),
            None if is_in(p, picture.at, picture.size) => {}
            None => self.pictured.clear(),
        }
    }

    fn big_picture<'a>(&self, window: Vec2, inventory: &'a Inventory) -> Option<Picture<'a>> {
        Some(Picture::new(*self.pictured.last()?, self.pictured.len() > 1, window, inventory))
    }

    pub fn is_typing(&self) -> bool {
        self.typing
    }

    pub fn stop_typing(&mut self) {
        self.typing = false;
    }

    /// The mouse moved onto an item. If something was searched for, keys are for that item again, and not for the search bar.
    /// But not if they may still be typing, and the mouse was only nudged.
    pub fn leave_search(&mut self, now: Instant) {
        if self.typed_at.is_some_and(|at| now.saturating_duration_since(at) >= TYPES) && !self.search.is_empty() {
            self.typing = false;
        }
    }

    /// Returns whether it's something that can be typed, rather than Escape, say.
    pub fn type_in(&mut self, text: &str) -> bool {
        if text.is_empty() || text.contains(char::is_control) {
            return false;
        }
        let room = MAX_SEARCH.saturating_sub(self.search.chars().count());
        self.search.extend(text.chars().take(room));
        self.typed_at = Some(Instant::now());
        self.scrolled = 0;
        true
    }

    pub fn erase(&mut self) {
        self.search.pop();
        self.typed_at = Some(Instant::now());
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
            let (item, count) = entry.chosen(&sim.entities.me.inventory).makes();
            cell(ui, at, Spot::Entry(entry), false);
            let can = entry.is_makeable(&sim.entities.me.inventory);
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
            Spot::Entry(entry) => entry.chosen(&sim.entities.me.inventory),
        };
        let makes = entry.makes();
        let title = if makes.1 > 1 { format!("{} {}", makes.1, makes.0.name()) } else { makes.0.name().into() };
        let fills = hud::fills(makes.0).map(|fills| if makes.1 > 1 { fills + " each" } else { fills });
        let rows = rows(entry, &sim.entities.me.inventory);
        let steps = if let Entry::Method(i) = entry { steps(&METHODS[i]) } else { Vec::new() };
        let steps_size = size_of(&steps, NEXT_TO_CURSOR);
        let letters = title.len().max(fills.as_ref().map_or(0, String::len)).max(SHOWS.len());
        let width = rows.iter().map(Row::width).fold(steps_size.x.max(letters as f32 * LETTER), f32::max);
        let top = if fills.is_some() { 32.0 } else { 19.0 };
        let below = if steps.is_empty() { top } else { top + steps_size.y + 5.0 };
        let size = Vec2::new(width + 12.0, below + 3.0 + rows.len() as f32 * ROW + LINE);
        let at = hud::tip(ui, layout, cursor, size);
        ui.text(at.x + 6.0, at.y + 6.0, &title, WHITE);
        if let Some(fills) = fills {
            ui.text(at.x + 6.0, at.y + 19.0, &fills, GREEN);
        }
        paint_steps(ui, &steps, at + Vec2::new(6.0, top), NEXT_TO_CURSOR);
        for (i, row) in rows.iter().enumerate() {
            row.paint(ui, at + Vec2::new(6.0, below + i as f32 * ROW));
        }
        ui.text(at.x + 6.0, at.y + below + 2.0 + rows.len() as f32 * ROW, SHOWS, GRAY);
    }

    /// The big picture, in the middle of the screen.
    pub fn paint_picture(&self, ui: &mut Painter, sim: &Sim, layout: &Layout, cursor: Vec2) {
        let Some(picture) = self.big_picture(ui.size, &sim.entities.me.inventory) else { return };
        let Picture { at, size, .. } = picture;
        ui.rect(0.0, 0.0, ui.size.x, ui.size.y, hud::SHADE);
        let [r, g, b, _] = PANEL;
        ui.boxed(at - 1.0, size + 2.0, None, GRAY);
        ui.boxed(at, size, None, [r, g, b, 255]);
        let p = cursor / layout.scale;
        for (_, at, size) in &picture.links {
            ui.boxed(*at, *size, None, if is_in(p, *at, *size) { POINTED_AT } else { CELL });
        }
        // These aren't things, so they have no boxes until they're pointed at.
        for (_, at, size) in picture.ways.iter().filter(|(_, at, size)| is_in(p, *at, *size)) {
            ui.boxed(*at, *size, None, POINTED_AT);
        }
        let mut title = at + INSET;
        if picture.has_back {
            ui.text(title.x, title.y, BACK, WHITE);
            title.x += BACK_WIDE;
        }
        ui.text(title.x, title.y, picture.topic.name(), WHITE);
        if let Some(fills) = picture.topic.fills() {
            ui.text(at.x + size.x - INSET - fills.len() as f32 * LETTER, title.y, &fills, GREEN);
        }
        for section in &picture.sections {
            paint_steps(ui, &section.steps, section.steps_at, IN_PICTURE);
            for (i, row) in section.rows.iter().enumerate() {
                row.paint(ui, section.row_at(i));
            }
            for (i, line) in section.lines.iter().enumerate() {
                let at = section.line_at(i);
                ui.text(at.x, at.y, line, WHITE);
            }
        }
        let name = match picture.link_at(p) {
            Some(Link::To(topic)) => Some(topic.name()),
            _ => picture.name_at(p),
        };
        if let Some(name) = name {
            let at = hud::tip(ui, layout, cursor, Vec2::new(name.len() as f32 * LETTER + 12.0, 19.0));
            ui.text(at.x + 6.0, at.y + 6.0, name, WHITE);
        }
    }
}

/// What can be clicked in the big picture.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Link {
    Back,
    To(Topic),
}

/// The big picture.
struct Picture<'a> {
    topic: Topic,
    inventory: &'a Inventory,
    at: Vec2,
    size: Vec2,
    /// Whether another picture led to it.
    has_back: bool,
    sections: Vec<Section>,
    /// What can be clicked, besides the blocks in the scenes.
    links: Vec<(Link, Vec2, Vec2)>,
    /// The same for what's done.
    ways: Vec<(Link, Vec2, Vec2)>,
}

/// Part of it, from the top, and where that is: one way to get something, or how something is done.
struct Section {
    left: f32,
    steps: Vec<Step>,
    steps_at: Vec2,
    steps_size: Vec2,
    rows: Vec<Row>,
    text: String,
    /// That, wrapped.
    lines: Vec<String>,
}

impl Section {
    fn new(steps: Vec<Step>, rows: Vec<Row>, text: String) -> Self {
        let steps_size = size_of(&steps, IN_PICTURE);
        Self { left: 0.0, steps, steps_at: Vec2::ZERO, steps_size, rows, text, lines: Vec::new() }
    }

    fn of_entry(entry: Entry, inventory: &Inventory) -> Self {
        Self::new(entry.chosen(inventory).steps(), rows(entry, inventory), entry.place().unwrap_or_default())
    }

    fn width(&self) -> f32 {
        self.rows.iter().map(Row::width).fold(self.steps_size.x, f32::max)
    }

    fn height(&self) -> f32 {
        let below = if self.rows.is_empty() && self.lines.is_empty() { 0.0 } else { INSET / 2.0 };
        let text = if self.lines.is_empty() { 0.0 } else { LINE / 2.0 + self.lines.len() as f32 * LINE };
        self.steps_size.y + below + self.rows.len() as f32 * ROW + text
    }

    fn row_at(&self, i: usize) -> Vec2 {
        Vec2::new(self.left, self.steps_at.y + self.steps_size.y + INSET / 2.0 + i as f32 * ROW)
    }

    fn line_at(&self, i: usize) -> Vec2 {
        let at = self.row_at(self.rows.len()) + Vec2::Y * (0.5 + i as f32) * LINE;
        if self.lines.len() > 1 {
            return at;
        }
        // Right below the picture.
        let middle = self.steps_at.x + self.steps_size.x / 2.0;
        at.with_x((middle - self.lines[i].len() as f32 * LETTER / 2.0).round())
    }
}

impl<'a> Picture<'a> {
    /// In the middle of a window of this size.
    fn new(topic: Topic, has_back: bool, window: Vec2, inventory: &'a Inventory) -> Self {
        let mut sections = topic.sections(inventory);
        let back = if has_back { BACK_WIDE } else { 0.0 };
        let fills = topic.fills().map_or(0, |fills| fills.len() + 2);
        let title = back + (topic.name().len() + fills) as f32 * LETTER;
        let wide = sections.iter().map(Section::width).fold(WIDE.max(title), f32::max);
        for section in &mut sections {
            section.lines = hud::wrapped(&section.text, (wide / LETTER) as usize);
        }
        let gaps = sections.len().saturating_sub(1) as f32 * INSET;
        let high = ROW + gaps + sections.iter().map(Section::height).sum::<f32>();
        let size = Vec2::new(wide, high) + 2.0 * INSET;
        let at = ((window - size) / 2.0).round();
        let mut top = at.y + INSET + ROW;
        for section in &mut sections {
            section.left = at.x + INSET;
            section.steps_at = Vec2::new(at.x + ((size.x - section.steps_size.x) / 2.0).round(), top);
            top += section.height() + INSET;
        }
        let mut picture = Self { topic, inventory, at, size, has_back, sections, links: Vec::new(), ways: Vec::new() };
        picture.links = picture.find_links();
        picture.ways = picture.find_ways();
        picture
    }

    /// Unless that's what is shown.
    fn link_to(&self, item: Item) -> Option<Link> {
        let topic = Topic::Item(item);
        (topic != self.topic && !topic.is_empty()).then_some(Link::To(topic))
    }

    fn find_links(&self) -> Vec<(Link, Vec2, Vec2)> {
        let back = (Link::Back, self.at + INSET - 4.0, Vec2::new(BACK.len() as f32 * LETTER + 8.0, LETTER + 7.0));
        let links = self.sections.iter().flat_map(|section| self.links_of(section));
        self.has_back.then_some(back).into_iter().chain(links).collect()
    }

    fn find_ways(&self) -> Vec<(Link, Vec2, Vec2)> {
        let steps = self.sections.iter().flat_map(|s| placed(&s.steps, s.steps_at, IN_PICTURE));
        let ways = steps.filter_map(|(step, at, size)| match step {
            Step::Way(way, ..) => Some((Link::To(Topic::Way(*way)), at, size)),
            _ => None,
        });
        ways.collect()
    }

    fn links_of(&self, section: &Section) -> Vec<(Link, Vec2, Vec2)> {
        let steps = || placed(&section.steps, section.steps_at, IN_PICTURE);
        let items = steps().filter_map(|(step, at, size)| match step {
            Step::Item(item, _) => Some((self.link_to(*item)?, at, size - 2.0)),
            _ => None,
        });
        let rows = || section.rows.iter().enumerate().map(|(i, row)| (row, section.row_at(i) - Vec2::new(3.0, 1.0)));
        // Each of all that will do.
        let icons = rows().filter(|(row, _)| row.icons.len() > 1).flat_map(|(row, at)| {
            let links = row.icons.iter().enumerate();
            links.filter_map(move |(i, &item)| {
                Some((self.link_to(item)?, at + Vec2::new(2.0 + i as f32 * ICON, 0.0), Vec2::new(ICON, ROW - 1.0)))
            })
        });
        // Next to them, the first that there's enough to make, or else the first that leads anywhere.
        let texts = rows().filter_map(|(row, at)| {
            let links = || row.icons.iter().filter_map(|&item| self.link_to(item));
            let can = |item| Entry::ways(item).iter().any(|entry| entry.is_makeable(self.inventory));
            let is_makeable = |link: &Link| matches!(link, Link::To(Topic::Item(item)) if can(*item));
            let link = links().find(is_makeable).or_else(|| links().next())?;
            let left = if row.icons.len() > 1 { row.icons_width() } else { 0.0 };
            Some((link, at + Vec2::new(left, 0.0), Vec2::new(row.width() + 6.0 - left, ROW - 1.0)))
        });
        items.chain(icons).chain(texts).collect()
    }

    fn step_at(&self, p: Vec2) -> Option<(&Step, Vec2)> {
        self.sections.iter().find_map(|section| {
            let is_at = |(step, at, size): &(&Step, Vec2, Vec2)| match step {
                // It's so low that it would be hard to point at.
                Step::Arrow => is_in(p, at.with_y(section.steps_at.y), size.with_y(section.steps_size.y)),
                _ => is_in(p, *at, *size),
            };
            let (step, at, _) = placed(&section.steps, section.steps_at, IN_PICTURE).find(is_at)?;
            Some((step, p - at))
        })
    }

    fn link_at(&self, p: Vec2) -> Option<Link> {
        let in_scene = || match self.step_at(p)? {
            (Step::Scene(scene), p) => self.link_to(Item::Block(scene.block_at(p, LARGE)?.as_carried())),
            _ => None,
        };
        self.links
            .iter()
            .chain(&self.ways)
            .find(|(_, at, size)| is_in(p, *at, *size))
            .map(|link| link.0)
            .or_else(in_scene)
    }

    /// What something is called, or what's done with it.
    fn name_at(&self, p: Vec2) -> Option<&'static str> {
        match self.step_at(p)? {
            (Step::Item(item, _), _) => Some(item.name()),
            (Step::Any(icons), p) => {
                let is_at =
                    |i: &usize| is_in(p, place_of(*i, icons.len()) * IN_PICTURE.slot, Vec2::splat(IN_PICTURE.slot));
                (0..icons.len()).find(is_at).map(|i| icons[i].name())
            }
            (Step::Arrow, _) => Some("craft"),
            (Step::Way(way, ..), _) => Some(way.name()),
            (Step::Deed(deed), _) => Some(deed.name()),
            (Step::Scene(_), _) => None,
        }
    }
}

/// Something that's needed, and how much of it there is.
struct Row {
    /// All that will do, side by side.
    icons: Vec<Item>,
    text: String,
    is_enough: bool,
}

/// All that something takes. If there's a choice, each that comes after another says so, and all say how much it makes, if that
/// isn't the same.
fn rows(entry: Entry, inventory: &Inventory) -> Vec<Row> {
    let made: Vec<_> = match entry {
        Entry::Recipe(_) | Entry::Source(_) => vec![entry.makes().1],
        Entry::Method(i) => METHODS[i].alike().map(|method| method.makes().1).collect(),
    };
    let differs = made.iter().any(|count| *count != made[0]);
    let row = |choice: usize, i: usize, (need, count): &(Need, u32)| {
        let have = inventory.count_for(need);
        let or = if choice > 0 && i == 0 { "or " } else { "" };
        let makes = if differs && i == 0 { format!(", makes {}", made[choice]) } else { String::new() };
        Row {
            icons: need.items().to_vec(),
            text: format!("{or}{have}/{count} {}{makes}", need.name()),
            is_enough: have >= *count,
        }
    };
    let choices = entry.needs().into_iter().enumerate();
    choices
        .flat_map(|(choice, needs)| needs.iter().enumerate().map(move |(i, need)| (choice, i, need)))
        .map(|(choice, i, need)| row(choice, i, need))
        .collect()
}

impl Row {
    fn icons_width(&self) -> f32 {
        self.icons.len() as f32 * ICON + 6.0
    }

    fn width(&self) -> f32 {
        self.icons_width() + self.text.len() as f32 * LETTER
    }

    fn paint(&self, ui: &mut Painter, at: Vec2) {
        for (i, &item) in self.icons.iter().enumerate() {
            ui.item(at + Vec2::new(i as f32 * ICON, 0.0), ICON, item, [255; 3]);
        }
        let color = if self.is_enough { WHITE } else { RED };
        ui.text(at.x + self.icons_width(), at.y + 4.0, &self.text, color);
    }
}

/// Part of the picture of how something is made, from left to right.
enum Step {
    Item(Item, u32),
    /// What's before it is used up, by hand.
    Arrow,
    /// What's done somewhere in the world, with this tool, if there's one, and what's written below it.
    Way(Way, Option<Item>, Option<String>),
    /// What's done where nothing is used up.
    Deed(Deed),
    Scene(&'static Scene),
    /// Any of these, in rows.
    Any(Vec<Icon>),
}

/// One of several that something comes from.
#[derive(Clone, Copy)]
enum Icon {
    Item(Item),
    Animal(Kind),
}

impl Icon {
    fn name(self) -> &'static str {
        match self {
            Icon::Item(item) => item.name(),
            Icon::Animal(kind) => kind.name(),
        }
    }

    /// With the top left of its slot there.
    fn paint(self, ui: &mut Painter, at: Vec2, slot: f32) {
        match self {
            Icon::Item(item) => ui.item(at + 2.0, slot - 6.0, item, [255; 3]),
            Icon::Animal(kind) => {
                paint_in_slot(ui, Scene::of(Of::Animal(kind)), at, slot);
            }
        }
    }
}

fn paint_in_slot(ui: &mut Painter, scene: &Scene, at: Vec2, slot: f32) {
    let frame = scenes::in_slot(slot);
    scene.paint(ui, at + ((slot - scene.size(frame)) / 2.0).round(), frame);
}

/// What does it, as a picture as small as that of a tool.
fn sign_of(way: Way) -> Sign {
    match way {
        Way::Mill => Sign::Item(Item::Block(Block::Mill)),
        Way::Boiling => Sign::Item(Item::Block(Block::PotOfWater)),
        Way::Water => Sign::Drawn(&DROP),
        Way::Drying => Sign::Drawn(&SUN),
        Way::Smoke => Sign::Drawn(&SMOKE),
        Way::Fire | Way::Retort | Way::Cast => Sign::Drawn(&FLAME),
        Way::Deer => Sign::Item(Item::Bucket),
        Way::Sheep => Sign::Item(Item::Shears),
    }
}

enum Sign {
    Item(Item),
    Drawn(&'static Drawing),
}

/// Which column and row one of so many is in.
fn place_of(i: usize, icons: usize) -> Vec2 {
    let columns = columns(icons);
    Vec2::new((i % columns) as f32, (i / columns) as f32)
}

/// How many of so many are next to each other.
fn columns(icons: usize) -> usize {
    match icons {
        0..=3 => icons.max(1),
        4 => 2,
        5..=9 => 3,
        _ => 5,
    }
}

/// How big those are drawn.
#[derive(Clone, Copy)]
struct Sizes {
    /// The room for an item.
    slot: f32,
    /// How many times its size an arrow is.
    arrow: f32,
}

impl Sizes {
    /// How big the picture of what's done is.
    fn sign(self) -> f32 {
        (self.slot * DEED).round()
    }
}

const NEXT_TO_CURSOR: Sizes = Sizes { slot: SLOT, arrow: 1.0 };
const IN_PICTURE: Sizes = Sizes { slot: 2.0 * SLOT, arrow: 2.0 };

/// What goes in, where, and what comes out.
fn steps(method: &Method) -> Vec<Step> {
    let name = method.temperature().map(|hot| format!("{} {hot}°C", method.way.name()));
    let comes_out = method.gives.iter().map(|&(item, count)| Step::Item(item, count));
    if let Some(animal) = method.way.animal() {
        let tool = method.needs[0].0.items()[0];
        // It's still there, which goes without saying.
        let comes_out = comes_out.filter(|step| !matches!(step, Step::Item(item, _) if *item == tool));
        let done = [Step::Any(vec![Icon::Animal(animal)]), Step::Way(method.way, Some(tool), name)];
        return done.into_iter().chain(comes_out).collect();
    }
    let goes_in = method.needs.iter().map(|(need, count)| Step::Item(need.items()[0], *count));
    goes_in.chain([Step::Way(method.way, None, name)]).chain(comes_out).collect()
}

/// The same for one of `RECIPES`, which takes no place.
fn by_hand(i: usize) -> Vec<Step> {
    let goes_in = RECIPES[i].needs.iter().map(|(need, count)| Step::Item(need.items()[0], *count));
    let (item, count) = RECIPES[i].makes;
    goes_in.chain([Step::Arrow, Step::Item(item, count)]).collect()
}

/// Where something comes from, and that.
fn from(item: Item, source: &Source) -> Vec<Step> {
    let scene = |of| Step::Scene(Scene::of(of));
    let before = match source {
        Source::Animals(kinds) => vec![Step::Any(kinds.iter().copied().map(Icon::Animal).collect())],
        Source::Trees(saplings) => vec![Step::Any(saplings.iter().copied().map(Icon::Item).collect())],
        Source::Sown(sown) => vec![Step::Item(sown.seed(), 1), Step::Deed(Deed::Sow), scene(Of::Crop(*sown))],
        Source::In(block) => vec![scene(Of::Block(*block))],
        Source::Found(_) => Vec::new(),
    };
    before.into_iter().chain(source.deed(item).map(Step::Deed)).chain([Step::Item(item, 1)]).collect()
}

/// A small picture, and what's done without a tool is an open hand.
type Drawing = [&'static str; 12];
const HAND: Drawing = [
    "     h      ",
    "   h h h    ",
    "   h h h h  ",
    "   h h h h  ",
    "   h h h h  ",
    "   h h h h  ",
    "h  hhhhhhh  ",
    "hh hhhhhhh  ",
    " hhhhhhhhh  ",
    "  hhhhhhhh  ",
    "   hhhhhh   ",
    "    hhhh    ",
];
const SMOKE: Drawing = [
    "     aaa    ",
    "    aaaab   ",
    "    aaabb   ",
    "  aaabbb    ",
    " aaaaab     ",
    " aaaabbaa   ",
    "  abbbaaaab ",
    "    aaaaabb ",
    "   aaaaabbb ",
    "   aaaabbbc ",
    "    bbbbcc  ",
    "     ccc    ",
];
const FLAME: Drawing = [
    "     r      ",
    "     rr     ",
    "  r  rrr    ",
    "  rr roor   ",
    "   rrooor r ",
    "  rroooor rr",
    "  rooyyoorr ",
    " rroyyyyoor ",
    " rooyyyyyor ",
    " royyyyyyor ",
    "  royyyyor  ",
    "   rrooorr  ",
];
const DROP: Drawing = [
    "     ww     ",
    "     ww     ",
    "    wwww    ",
    "    wwww    ",
    "   wwwwww   ",
    "  wlwwwwww  ",
    "  wlwwwwww  ",
    " wwlwwwwwww ",
    " wwlwwwwwdw ",
    " wwwlwwwddw ",
    "  wwwwdddw  ",
    "   wwwwww   ",
];
const SUN: Drawing = [
    "     oo     ",
    " o   oo   o ",
    "  o      o  ",
    "    oooo    ",
    "   oyyyyo   ",
    "oo oyyyyo oo",
    "oo oyyyyo oo",
    "   oyyyyo   ",
    "    oooo    ",
    "  o      o  ",
    " o   oo   o ",
    "     oo     ",
];

/// What the letters in a drawing stand for.
fn color(letter: u8) -> Option<hud::Color> {
    let [r, g, b] = match letter {
        b'h' => [226, 178, 140],
        b'a' => [205, 205, 205],
        b'b' => [165, 165, 165],
        b'c' => [120, 120, 120],
        b'r' => [225, 90, 30],
        b'o' => [250, 165, 50],
        b'y' => [255, 230, 130],
        b'w' => [70, 130, 205],
        b'l' => [175, 215, 245],
        b'd' => [45, 90, 160],
        _ => return None,
    };
    Some([r, g, b, 255])
}

/// How big the picture of what's done is, of a slot.
const DEED: f32 = 0.62;

fn paint_drawing(ui: &mut Painter, drawing: &Drawing, at: Vec2, size: f32) {
    let pixel = size / drawing.len() as f32;
    for (y, row) in drawing.iter().enumerate() {
        for (x, color) in row.bytes().enumerate().filter_map(|(x, letter)| Some((x, color(letter)?))) {
            ui.boxed(at + Vec2::new(x as f32, y as f32) * pixel, Vec2::splat(pixel), None, color);
        }
    }
}

/// How much room they take, side by side.
fn size_of(steps: &[Step], sizes: Sizes) -> Vec2 {
    steps.iter().map(|step| step.size(sizes)).fold(Vec2::ZERO, |a, b| Vec2::new(a.x + b.x, a.y.max(b.y)))
}

/// Where each of them is and how big, with their top left there: in the middle of the row.
fn placed(steps: &[Step], at: Vec2, sizes: Sizes) -> impl Iterator<Item = (&Step, Vec2, Vec2)> {
    let high = size_of(steps, sizes).y;
    steps.iter().scan(at.x, move |left, step| {
        let size = step.size(sizes);
        let corner = Vec2::new(*left, at.y + ((high - size.y) / 2.0).round());
        *left += size.x;
        Some((step, corner, size))
    })
}

fn paint_steps(ui: &mut Painter, steps: &[Step], at: Vec2, sizes: Sizes) {
    placed(steps, at, sizes).for_each(|(step, at, _)| step.paint(ui, at, sizes));
}

impl Step {
    fn size(&self, sizes: Sizes) -> Vec2 {
        match self {
            Step::Item(..) => Vec2::splat(sizes.slot),
            Step::Arrow => ARROW * sizes.arrow,
            // It's in line with the rest, with as much room above it as the text takes below.
            Step::Way(_, _, Some(text)) => {
                let wide = (text.chars().count() + 2) as f32 * LETTER;
                Vec2::new(wide.max(sizes.slot), sizes.slot.max(sizes.sign() + 2.0 * LINE))
            }
            Step::Way(_, _, None) => Vec2::splat(sizes.slot),
            Step::Deed(_) => Vec2::splat(sizes.slot),
            Step::Scene(scene) => scene.size(LARGE),
            Step::Any(icons) => {
                let columns = columns(icons.len());
                Vec2::new(columns as f32, icons.len().div_ceil(columns) as f32) * sizes.slot
            }
        }
    }

    fn paint(&self, ui: &mut Painter, at: Vec2, sizes: Sizes) {
        match *self {
            Step::Any(ref icons) => {
                for (i, icon) in icons.iter().enumerate() {
                    icon.paint(ui, at + place_of(i, icons.len()) * sizes.slot, sizes.slot);
                }
            }
            Step::Item(item, count) => {
                ui.item(at + 2.0, sizes.slot - 6.0, item, [255; 3]);
                if count > 1 {
                    // In the corner.
                    hud::amount(ui, at + sizes.slot - SLOT + Vec2::new(0.0, 16.0), count, WHITE);
                }
            }
            Step::Deed(deed) => {
                let size = sizes.sign();
                let at = at + ((sizes.slot - size) / 2.0).round();
                match deed.tool() {
                    Some(tool) => ui.item(at, size, tool, [255; 3]),
                    None => paint_drawing(ui, &HAND, at, size),
                }
            }
            Step::Way(way, tool, ref text) => {
                let (size, sign) = (self.size(sizes), sizes.sign());
                let corner = at + ((size - sign) / 2.0).round();
                match tool.map_or(sign_of(way), Sign::Item) {
                    Sign::Item(item) => ui.item(corner, sign, item, [255; 3]),
                    Sign::Drawn(drawing) => paint_drawing(ui, drawing, corner, sign),
                }
                if let Some(text) = text {
                    let left = (size.x - text.chars().count() as f32 * LETTER) / 2.0;
                    ui.text((at.x + left).round(), corner.y + sign + 3.0, text, WHITE);
                }
            }
            Step::Arrow => {
                let mut rect = |x: f32, y: f32, wide: f32, high: f32| {
                    let k = sizes.arrow;
                    ui.rect(at.x + x * k, at.y + y * k, wide * k, high * k, WHITE);
                };
                rect(4.0, 3.0, 10.0, 1.0);
                for i in 1..4 {
                    let i = i as f32;
                    rect(13.0 - i, 3.0 - i, 1.0, 2.0 * i + 1.0);
                }
            }
            Step::Scene(scene) => scene.paint(ui, at, LARGE),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use taiga_sim::{ALL_SLOTS, Metal};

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
        let spear = &RECIPES[book.click(&layout, on_spear).expect("it can be made")];
        assert!(spear.makes.0 == Item::Spear && book.listed().len() == 1);
        assert!(inventory.craft(spear));
        book.update(&inventory, &layout, on_spear);
        assert_eq!(book.listed().len(), 1);
        book.update(&inventory, &layout, Vec2::ZERO);
        assert!(book.listed().is_empty());
    }

    #[test]
    fn what_is_made_the_same_way_of_other_things_is_there_once() {
        let made = |item| Entry::all().filter(|entry| entry.makes().0 == item).collect::<Vec<_>>();
        let [charcoal] = made(Item::Charcoal)[..] else { panic!("it's there once") };
        let mut inventory = Inventory::default();
        assert!(!charcoal.is_makeable(&inventory));
        inventory.add(Item::Block(Block::ThinPineLog), 1);
        assert!(charcoal.is_makeable(&inventory));
        let texts: Vec<_> = rows(charcoal, &inventory).into_iter().map(|row| row.text).collect();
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

    #[test]
    fn every_big_picture_fits_in_the_smallest_window() {
        let window = Vec2::new(hud::SMALLEST.0 as f32, hud::SMALLEST.1 as f32);
        let items = Item::all().map(Topic::Item).filter(|topic| !topic.is_empty());
        for topic in items.chain(Way::ALL.map(Topic::Way)) {
            let inventory = Inventory::default();
            let size = Picture::new(topic, true, window, &inventory).size;
            assert!(size.cmplt(window).all(), "{topic:?} is {size}");
        }
    }

    #[test]
    fn whatever_is_built_to_make_something_shows_how_to_make_it() {
        let built = [
            Block::Mill,
            Block::Rack,
            Block::LitCampfire,
            Block::PotOfWater,
            Block::Bellows,
            Block::OpenForgeDoor,
            Block::Cast,
            Block::Retort,
        ];
        for block in built {
            assert!(!Entry::ways(Item::Block(block.as_carried())).is_empty(), "{block:?}");
        }
    }

    #[test]
    fn a_click_makes_something_in_the_book_and_shows_how_to_get_it_in_the_big_picture() {
        let layout = Layout::new((1280, 720));
        let place = Place::new(&layout);
        let inventory = Inventory::default();
        for group in Group::ALL {
            let mut book = Book { group, ..Book::default() };
            for (entry, at) in book.shown(&place) {
                let (item, at) = (entry.makes().0, pixel(&layout, at));
                assert_eq!(book.click(&layout, at), entry.by_hand());
                assert!(!book.has_picture());
                assert_eq!(book.item_at(&layout, at), Some(item));
                let item = Topic::Item(item);
                book.picture(item).unwrap();
                for (link, at, _) in book.big_picture(layout.size, &inventory).unwrap().links {
                    let Link::To(to) = link else { continue };
                    assert_ne!(to, item);
                    // The key does the same.
                    for by_key in [false, true] {
                        if by_key {
                            book.follow(&layout, pixel(&layout, at), &inventory);
                        } else {
                            book.click_picture(&layout, pixel(&layout, at), &inventory);
                        }
                        assert_eq!(book.pictured, [item, to]);
                        book.pictured.truncate(1);
                    }
                }
                book.close_picture();
            }
        }
    }

    #[test]
    fn whatever_something_is_made_of_shows_how_to_get_it() {
        let needs = Entry::all().flat_map(Entry::needs).flatten();
        for item in needs.flat_map(|(need, _)| need.items()) {
            // Nobody knows yet where metals like these come from, and birches never get thick.
            let is_nowhere =
                matches!(item, Item::Ingot(Metal::Titanium | Metal::Mystery) | Item::Block(Block::BirchLog));
            assert_eq!(Entry::ways(*item).is_empty(), is_nowhere, "{item:?}");
        }
    }

    #[test]
    fn a_picture_has_all_ways_to_get_something_and_says_what_is_done() {
        let inventory = Inventory::default();
        let [dropped, made] = Entry::ways(Item::Hide)[..] else { panic!("animals, and fur") };
        assert!(matches!(dropped, Entry::Source(_)) && made.by_hand().is_some());
        let window = Layout::new((1280, 720)).size;
        let picture = Picture::new(Topic::Item(Item::Hide), false, window, &inventory);
        // Animals lead nowhere, but have names.
        let animals = picture.sections[0].steps_at + 5.0;
        assert_eq!((picture.link_at(animals), picture.name_at(animals)), (None, Some("hare")));
        // And so does what's done with them, or with the fur.
        let done = |section: usize, step: usize| {
            let section = &picture.sections[section];
            let (_, at, size) = placed(&section.steps, section.steps_at, IN_PICTURE).nth(step).unwrap();
            picture.name_at(at + size / 2.0)
        };
        assert_eq!([done(0, 1), done(1, 1)], [Some("hunt"), Some("craft")]);
    }

    #[test]
    fn what_is_done_to_an_animal_starts_with_it_and_the_tool_is_not_shown_again() {
        let of = |item| steps(METHODS.iter().find(|method| method.makes().0 == item).unwrap());
        let wool = of(Item::Wool);
        assert!(matches!(
            wool[..],
            [Step::Any(_), Step::Way(Way::Sheep, Some(Item::Shears), _), Step::Item(Item::Wool, _)]
        ));
        let steel = of(Item::Ingot(Metal::Steel));
        assert!(
            steel.iter().any(|step| matches!(step, Step::Way(Way::Cast, None, Some(text)) if text == "smelt 1600°C"))
        );
    }

    #[test]
    fn drawings_are_square_and_have_colors() {
        let drawn = Way::ALL.into_iter().filter_map(|way| match sign_of(way) {
            Sign::Drawn(drawing) => Some(drawing),
            Sign::Item(_) => None,
        });
        for row in drawn.chain([&HAND]).flatten() {
            assert!(row.len() == HAND.len() && row.bytes().all(|b| b == b' ' || color(b).is_some()), "{row:?}");
        }
    }

    #[test]
    fn all_that_something_is_made_of_can_be_clicked_in_its_picture() {
        let inventory = Inventory::default();
        for entry in Entry::all() {
            let window = Layout::new((1280, 720)).size;
            let picture = Picture::new(Topic::Item(entry.makes().0), false, window, &inventory);
            // By where they are, as one may hide another.
            let led_to: Vec<_> =
                picture.links.iter().filter_map(|(_, at, size)| picture.link_at(at + size / 2.0)).collect();
            for item in entry.needs().into_iter().flatten().flat_map(|(need, _)| need.items()) {
                let link = picture.link_to(*item);
                assert!(link.is_none_or(|link| led_to.contains(&link)), "{item:?} for {entry:?}");
            }
        }
    }

    #[test]
    fn a_click_in_the_big_picture_goes_a_step_deeper_and_back_goes_up() {
        let layout = Layout::new((1280, 720));
        let inventory = Inventory::default();
        let shown = |book: &Book| book.pictured.last().copied();
        let click = |book: &mut Book, to: Topic| {
            let picture = book.big_picture(layout.size, &inventory).unwrap();
            let leads = |link| link == Link::To(to);
            let at = picture.links.iter().chain(&picture.ways).find(|link| leads(link.0)).expect("it can be clicked").1;
            book.click_picture(&layout, pixel(&layout, at), &inventory);
            assert_eq!(shown(book), Some(to));
        };
        let mut book = Book::default();
        book.picture(Topic::Item(Item::Ingot(Metal::Iron))).unwrap();
        click(&mut book, Topic::Item(Item::Charcoal));
        click(&mut book, Topic::Way(Way::Retort));
        // The retort, in the scene. It's made by hand.
        let picture = book.big_picture(layout.size, &inventory).unwrap();
        let retort = Link::To(Topic::Item(Item::Block(Block::Retort)));
        let points = (0..layout.size.x as i32)
            .map(|x| Vec2::new(x as f32, picture.sections[0].steps_at.y + picture.sections[0].steps_size.y / 2.0));
        let on_retort = points.into_iter().find(|&p| picture.link_at(p) == Some(retort)).expect("it's in the scene");
        book.click_picture(&layout, on_retort * layout.scale, &inventory);
        assert_eq!(shown(&book), Some(Topic::Item(Item::Block(Block::Retort))));
        let [charcoal, iron] = [Item::Charcoal, Item::Ingot(Metal::Iron)].map(Topic::Item);
        for before in [Topic::Way(Way::Retort), charcoal, iron] {
            let back = book.big_picture(layout.size, &inventory).unwrap().at + INSET;
            book.click_picture(&layout, pixel(&layout, back), &inventory);
            assert_eq!(shown(&book), Some(before));
        }
        // There's nothing before the first. Next to what can be clicked, nothing happens, and outside closes it.
        let corner = book.big_picture(layout.size, &inventory).unwrap().at;
        book.click_picture(&layout, (corner + INSET) * layout.scale, &inventory);
        assert_eq!(shown(&book), Some(iron));
        book.click_picture(&layout, Vec2::ZERO, &inventory);
        assert!(!book.has_picture());
    }

    #[test]
    fn the_mouse_only_ends_a_search_once_it_was_typed() {
        let mut book = Book { typing: true, ..Book::default() };
        let later = || Instant::now() + 2 * TYPES;
        book.leave_search(later());
        assert!(book.is_typing(), "nothing was typed yet");
        assert!(book.type_in("leat"));
        book.leave_search(Instant::now());
        assert!(book.is_typing(), "there may be more");
        book.leave_search(later());
        assert!(!book.is_typing());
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
        assert!(!book.has_picture());
        book.picture(Topic::Item(book.item_at(&layout, pixel(&layout, at)).unwrap()));
        assert!(!book.is_typing());
        // It shows how, until that's closed.
        assert!(book.has_picture() && book.close_picture() && !book.close_picture());
    }
}
