//! The recipe viewer, over the open inventory: where an item is found and how it's made, by hand or in the world, and all that's
//! done with it. Whatever is in it can be looked up in turn, also the blocks in its pictures of places.

use crate::book::{self, Entry};
use crate::hud::{self, CELL, GRAY, GREEN, LETTER, Layout, PANEL, POINTED_AT, Painter, SLOT, WHITE, is_in};
use crate::scenes::{SOURCE, Scene};
use crate::steps::{self, IN_FULL, IN_FULL_OF_SEVERAL, IN_ROW, Part, SOURCE_CELL};
use glam::Vec2;
use taiga_sim::methods::{METHODS, Way};
use taiga_sim::sources::{self, Source};
use taiga_sim::{Block, Inventory, Item, Need, RECIPES, uses};

/// What's shown of an item.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    /// How to get it.
    Ways,
    Uses,
}

#[derive(Clone, PartialEq, Debug)]
struct Page {
    item: Item,
    side: Side,
    /// How many lines are scrolled past.
    scrolled: usize,
}

#[derive(Default)]
pub struct Viewer {
    /// What was looked up, one from the other. The last is shown, and if there's none, it's closed.
    pages: Vec<Page>,
}

/// One way to get something, or one use of it.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Row {
    /// What it does by itself.
    Does,
    Found,
    Made(Entry),
    /// One of `METHODS`, and all that are alike, with what to do.
    InFull(usize),
    Sown,
    Fuel,
    EngineFuel,
}

/// Something to point at.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Spot {
    Back,
    /// An item, and what else would do for it.
    Item(Item, Option<Need>),
    /// Something in a picture, and the tool that helps to get what it gives.
    Thing(Source, Option<Item>),
}

impl Spot {
    pub fn item(self) -> Option<Item> {
        match self {
            Spot::Item(item, _) => Some(item),
            Spot::Thing(Source::Block(block), _) => Some(sources::item_of(block)),
            _ => None,
        }
    }
}

/// The most room it takes, and the gap around it. All that takes the most steps to make has to fit.
const SIZE: Vec2 = Vec2::new(384.0, 372.0);
const GAP: f32 = 6.0;
/// From the top to the rows, with the title in between.
const HEADER: f32 = 32.0;
const BACK: Vec2 = Vec2::new(44.0, 17.0);
/// How wide the bar on the right is that shows how far down it's scrolled, with a gap.
const BAR: f32 = 6.0;
/// Around what's in a row, and between rows.
const INSET: f32 = 5.0;
const APART: f32 = 4.0;
/// How high a line of text is.
const LINE: f32 = 12.0;
/// Rows that are side by side.
struct Line {
    high: f32,
    tiles: Vec<Tile>,
}

/// A row as it's drawn: how far right it is, how wide, and what's in it.
struct Tile {
    left: f32,
    wide: f32,
    parts: Vec<(Vec2, Part)>,
}

/// How long something burns, compared to a stick. Each is a flame.
fn sticks(seconds: f32) -> f32 {
    seconds / Item::Stick.fuel().expect("sticks burn")
}

/// Where it all is.
struct Place {
    corner: Vec2,
    size: Vec2,
}

impl Place {
    fn new(layout: &Layout) -> Self {
        let size = SIZE.min(layout.size - 2.0 * GAP).floor();
        Self { corner: ((layout.size - size) / 2.0).round(), size }
    }

    fn back(&self) -> Vec2 {
        self.corner + Vec2::new(self.size.x - GAP - BACK.x, 7.0)
    }

    fn rows(&self) -> Vec2 {
        self.corner + Vec2::new(GAP, HEADER)
    }

    /// The room for all rows, each of which is as wide.
    fn room(&self) -> Vec2 {
        self.size - Vec2::new(2.0 * GAP + BAR, HEADER + GAP)
    }
}

/// Those of `METHODS` that make something, one for all that are alike.
fn methods(item: Item) -> Vec<usize> {
    let of_it = |entry: Entry| match entry {
        Entry::Method(i) if METHODS[i].makes().0 == item => Some(i),
        _ => None,
    };
    Entry::all().filter_map(of_it).collect()
}

/// What just this takes, and not what's alike.
fn needs(entry: Entry) -> &'static [(Need, u32)] {
    match entry {
        Entry::Recipe(i) => RECIPES[i].needs,
        Entry::Method(i) => &METHODS[i].needs,
        Entry::Found(_) => &[],
    }
}

fn rows(item: Item, side: Side) -> Vec<Row> {
    match side {
        Side::Ways => {
            let by_hand = (0..RECIPES.len()).filter(|&i| RECIPES[i].makes.0 == item);
            let made = by_hand.map(|i| Row::Made(Entry::Recipe(i)));
            let found = sources::found(item).map(|_| Row::Found);
            found.into_iter().chain(made).chain(methods(item).into_iter().map(Row::InFull)).collect()
        }
        Side::Uses => {
            // Those that are alike take different things, so each is there by itself.
            let recipes = Entry::all().filter(|entry| matches!(entry, Entry::Recipe(_)));
            let made = recipes.chain((0..METHODS.len()).map(Entry::Method));
            let takes = |entry: &Entry| needs(*entry).iter().any(|(need, _)| need.items().contains(&item));
            // What's the same in every wood is there once, unless it's of this wood.
            let is_repeated = |entry: &Entry| {
                entry.is_of_other_wood() && needs(*entry).first().is_none_or(|(need, _)| !need.items().contains(&item))
            };
            let sown = sources::harvest(item).map(|_| Row::Sown);
            let fuel = [item.fuel().map(|_| Row::Fuel), item.engine_fuel().map(|_| Row::EngineFuel)];
            let made = made.filter(|entry| takes(entry) && !is_repeated(entry)).map(Row::Made);
            let does = uses::does(item).map(|_| Row::Does);
            does.into_iter().chain(made).chain(sown).chain(fuel.into_iter().flatten()).collect()
        }
    }
}

/// Whether there's anything to show. That something is good for nothing is worth showing too.
pub fn shows(item: Item, side: Side) -> bool {
    side == Side::Uses || !rows(item, side).is_empty()
}

fn heading(row: Row) -> &'static str {
    match row {
        Row::Does => "What it does",
        Row::Found => "In the world",
        Row::Sown => "Sown on tilled soil",
        Row::Fuel => "In a campfire",
        Row::EngineFuel => "In a steam engine",
        Row::Made(Entry::Method(i)) | Row::InFull(i) => match METHODS[i].way {
            Way::Mill => "In a hand mill",
            Way::Water => "At water",
            Way::Fire => "In a fire",
            Way::Boiling => "In boiling water",
            Way::Salt => "With salt in hand",
            Way::Drying => "On a rack",
            Way::Smoke => "On a rack over a fire",
            Way::Retort => "In a retort in the wall of a closed forge",
            Way::Cast => "In a cast in the wall of a closed forge",
            Way::Deer => "From a tame deer with young",
            Way::Sheep => "From a tame sheep",
        },
        Row::Made(_) => "By hand",
    }
}

/// What's in a row that's this wide, and how high it is.
fn lay_out(row: Row, item: Item, inventory: &Inventory, wide: f32) -> (Vec<(Vec2, Part)>, f32) {
    let mut out = vec![(Vec2::splat(INSET), Part::Text(heading(row).into(), GRAY))];
    let mut top = INSET + LINE;
    // Returns how high that is.
    let put_beside = |out: &mut Vec<_>, parts: Vec<Part>, left: f32, top: f32| {
        let high = steps::size_of(&parts).y;
        out.extend(steps::beside(parts, Vec2::new(left, top)));
        high
    };
    let add_text = |out: &mut Vec<_>, top: &mut f32, text: &str| {
        for line in hud::wrapped(text, ((wide - 2.0 * INSET) / LETTER) as usize) {
            out.push((Vec2::new(INSET, *top + 2.0), Part::Text(line, WHITE)));
            *top += LINE;
        }
    };
    match row {
        Row::Does => add_text(&mut out, &mut top, uses::does(item).unwrap_or_default()),
        Row::Found => {
            let across = ((wide - 2.0 * INSET) / SOURCE_CELL) as usize;
            let all = sources::sources(item);
            for (i, &source) in all.iter().enumerate() {
                let part = Part::Scene(Scene::alone(source), SOURCE, source.tool(item));
                let cell = Vec2::new((i % across) as f32, (i / across) as f32) * SOURCE_CELL;
                out.push((Vec2::new(INSET, top) + cell + ((SOURCE_CELL - part.size()) / 2.0).round(), part));
            }
            top += all.len().div_ceil(across) as f32 * SOURCE_CELL;
            add_text(&mut out, &mut top, sources::found(item).unwrap_or_default());
        }
        Row::Made(entry) => {
            // What was looked up, if that's one of those that will do.
            let steps = match entry {
                Entry::Method(i) => IN_ROW.steps(needs(entry), Some(METHODS[i].way), &METHODS[i].gives, Some(item)),
                _ => IN_ROW.steps(needs(entry), None, &[entry.makes()], Some(item)),
            };
            top += put_beside(&mut out, steps, INSET, top);
        }
        Row::InFull(i) => {
            let sizes = if methods(item).len() > 1 { IN_FULL_OF_SEVERAL } else { IN_FULL };
            // Of all that are alike, one that there's enough for.
            let Entry::Method(chosen) = Entry::Method(i).chosen(inventory) else { unreachable!("it's alike") };
            let chosen = &METHODS[chosen];
            let steps = sizes.steps(&chosen.needs, Some(chosen.way), &chosen.gives, None);
            let left = ((wide - steps::size_of(&steps).x) / 2.0).round();
            top += put_beside(&mut out, steps, left, top) + INSET;
            for needed in book::needed(Entry::Method(i), inventory) {
                // There's only room for one of all that will do.
                out.push((Vec2::new(INSET, top), Part::Needed(needed.with_one_icon())));
                top += book::ROW;
            }
            top += LINE / 2.0;
            add_text(&mut out, &mut top, &METHODS[i].how());
        }
        Row::Sown => {
            let (ripe, harvest) = sources::harvest(item).expect("it's sown");
            let grows = IN_ROW.scene(Scene::alone(Source::Block(ripe)));
            let mut parts = vec![IN_ROW.item(item, 1), IN_ROW.arrow(), grows, IN_ROW.arrow()];
            parts.extend(harvest.into_iter().map(|(item, count)| IN_ROW.item(item, count)));
            top += put_beside(&mut out, parts, INSET, top);
        }
        Row::Fuel | Row::EngineFuel => {
            let (seconds, fire) = match row {
                Row::Fuel => (item.fuel(), IN_ROW.scene(Scene::of(Way::Fire).expect("it's a place"))),
                _ => (item.engine_fuel(), IN_ROW.item(Item::Block(Block::SmallEngine), 1)),
            };
            let flames = Part::Flames(sticks(seconds.unwrap_or_default()));
            let parts = vec![IN_ROW.item(item, 1), IN_ROW.arrow(), fire, IN_ROW.arrow(), flames];
            top += put_beside(&mut out, parts, INSET, top);
        }
    }
    (out, top + INSET)
}

/// All of it, from the top down. What's made by hand takes half the width.
fn lines(item: Item, side: Side, inventory: &Inventory, wide: f32) -> Vec<Line> {
    let is_small = |row: &Row| matches!(row, Row::Made(Entry::Recipe(_)));
    let all = rows(item, side);
    let half = ((wide - APART) / 2.0).floor();
    let line = |row: &[Row]| {
        let wide = if row.iter().all(is_small) { half } else { wide };
        let mut high = 0.0f32;
        let tiles = row.iter().enumerate().map(|(i, &row)| {
            let (parts, tall) = lay_out(row, item, inventory, wide);
            high = high.max(tall);
            Tile { left: i as f32 * (half + APART), wide, parts }
        });
        let tiles = tiles.collect();
        Line { high, tiles }
    };
    all.chunk_by(|a, b| is_small(a) && is_small(b)).flat_map(|same| same.chunks(2)).map(line).collect()
}

impl Viewer {
    pub fn is_open(&self) -> bool {
        !self.pages.is_empty()
    }

    pub fn close(&mut self) {
        self.pages.clear();
    }

    /// Return to what was looked up before that, or close it.
    pub fn back(&mut self) {
        self.pages.pop();
    }

    fn has_back(&self) -> bool {
        self.pages.len() > 1
    }

    /// What's looked up.
    #[cfg(test)]
    pub fn item(&self) -> Option<Item> {
        self.pages.last().map(|page| page.item)
    }

    /// Look something up. Returns whether there's anything to show.
    pub fn open(&mut self, item: Item, side: Side) -> bool {
        if !shows(item, side) {
            return false;
        }
        if self.pages.last().is_none_or(|page| (page.item, page.side) != (item, side)) {
            self.pages.push(Page { item, side, scrolled: 0 });
        }
        true
    }

    /// Show the other side of the same. Returns whether there's anything on it.
    pub fn turn(&mut self, side: Side) -> bool {
        let Some(page) = self.pages.last_mut() else { return false };
        if !shows(page.item, side) {
            return false;
        }
        if page.side != side {
            (page.side, page.scrolled) = (side, 0);
        }
        true
    }

    /// The first line that's shown, of those that are this high: the last ones fill the room.
    fn first_line(scrolled: usize, heights: &[f32], room: f32) -> usize {
        let from_end = heights.iter().rev().scan(0.0, |sum, high| {
            *sum += high + APART;
            Some(*sum)
        });
        let fit = from_end.take_while(|sum| *sum - APART <= room).count().max(1);
        scrolled.min(heights.len().saturating_sub(fit))
    }

    pub fn scroll(&mut self, inventory: &Inventory, layout: &Layout, by: i32) {
        let room = Place::new(layout).room();
        let Some(page) = self.pages.last_mut() else { return };
        let heights: Vec<_> = lines(page.item, page.side, inventory, room.x).iter().map(|line| line.high).collect();
        let first = Self::first_line(page.scrolled, &heights, room.y);
        page.scrolled = Self::first_line(first.saturating_add_signed(by as isize), &heights, room.y);
    }

    /// The lines in view, and where each is. Also which is the first, and how many there are.
    fn shown(&self, inventory: &Inventory, place: &Place) -> (Vec<(Vec2, Line)>, usize, usize) {
        let Some(page) = self.pages.last() else { return Default::default() };
        let room = place.room();
        let all = lines(page.item, page.side, inventory, room.x);
        let heights: Vec<_> = all.iter().map(|line| line.high).collect();
        let (first, count) = (Self::first_line(page.scrolled, &heights, room.y), all.len());
        let mut top = 0.0;
        let mut shown = Vec::new();
        for line in all.into_iter().skip(first) {
            let bottom = top + line.high;
            if bottom > room.y {
                break;
            }
            shown.push((place.rows() + Vec2::Y * top, line));
            top = bottom + APART;
        }
        (shown, first, count)
    }

    /// What's at a pixel.
    pub fn at(&self, inventory: &Inventory, layout: &Layout, pixel: Vec2) -> Option<Spot> {
        let (place, p) = (Place::new(layout), pixel / layout.scale);
        if !self.is_open() {
            return None;
        }
        if self.has_back() && is_in(p, place.back(), BACK) {
            return Some(Spot::Back);
        }
        let tiles = self
            .shown(inventory, &place)
            .0
            .into_iter()
            .flat_map(|(at, line)| line.tiles.into_iter().map(move |tile| (at, tile)));
        tiles
            .flat_map(|(at, tile)| tile.parts.into_iter().map(move |(to, part)| (at + Vec2::X * tile.left + to, part)))
            .find_map(|(at, part)| part.at(p - at))
    }

    /// The item that's pointed at.
    pub fn item_at(&self, inventory: &Inventory, layout: &Layout, pixel: Vec2) -> Option<Item> {
        self.at(inventory, layout, pixel)?.item()
    }

    /// Returns what's clicked. Anywhere else than on the panel, a click closes it.
    pub fn click(&mut self, inventory: &Inventory, layout: &Layout, pixel: Vec2) -> Option<Spot> {
        let place = Place::new(layout);
        let spot = self.at(inventory, layout, pixel);
        if spot.is_none() && !is_in(pixel / layout.scale, place.corner, place.size) {
            self.close();
        }
        spot
    }

    pub fn paint(&self, ui: &mut Painter, inventory: &Inventory, layout: &Layout, cursor: Vec2) {
        let Some(page) = self.pages.last() else { return };
        let place = Place::new(layout);
        let pointed_at = self.at(inventory, layout, cursor);
        ui.boxed(place.corner - 1.0, place.size + 2.0, None, GRAY);
        let [r, g, b, _] = PANEL;
        ui.boxed(place.corner, place.size, None, [r, g, b, 255]);
        ui.item(place.corner + Vec2::new(GAP, 4.0), 22.0, page.item, [255; 3]);
        ui.text(place.corner.x + 34.0, place.corner.y + 11.0, page.item.name(), WHITE);
        if let Some(fills) = hud::fills(page.item) {
            // Clear of the button.
            let left = place.back().x - GAP - fills.len() as f32 * LETTER;
            ui.text(left, place.corner.y + 11.0, &fills, GREEN);
        }
        if self.has_back() {
            let at = place.back();
            ui.boxed(at, BACK, None, if pointed_at == Some(Spot::Back) { POINTED_AT } else { CELL });
            ui.text(at.x + 6.0, at.y + 5.0, "Back", WHITE);
        }
        let (shown, first, count) = self.shown(inventory, &place);
        if shown.is_empty() {
            ui.text(place.rows().x + INSET, place.rows().y + INSET, "Nothing is made of it.", GRAY);
        }
        let room = place.room();
        let in_view = shown.len();
        for (at, line) in shown {
            for Tile { left, wide, parts } in line.tiles {
                let corner = at + Vec2::X * left;
                ui.boxed(corner, Vec2::new(wide, line.high), None, CELL);
                for (to, part) in parts {
                    part.paint(ui, corner + to, Some(cursor / layout.scale));
                }
            }
        }
        if in_view < count {
            // Where in the list this is.
            let per_row = room.y / count as f32;
            let at = place.rows() + Vec2::new(room.x + BAR - 3.0, first as f32 * per_row);
            ui.boxed(at, Vec2::new(3.0, in_view as f32 * per_row), None, GRAY);
        }
        if let Some(spot) = pointed_at {
            describe(ui, layout, spot, cursor);
        }
    }
}

/// The name of what's pointed at, next to it, and what else would do or what helps.
fn describe(ui: &mut Painter, layout: &Layout, spot: Spot, cursor: Vec2) {
    let (name, below, icons) = match spot {
        Spot::Back => return,
        // All that will do, side by side.
        Spot::Item(item, Some(need)) => (item.name(), Some(format!("or {}", need.name())), need.items().to_vec()),
        Spot::Item(item, None) => (item.name(), None, Vec::new()),
        Spot::Thing(source, tool) => (source.name(), tool.map(|tool| format!("with a {}", tool.name())), Vec::new()),
    };
    let letters = name.len().max(below.as_ref().map_or(0, String::len));
    let wide = (letters as f32 * LETTER).max(icons.len() as f32 * SLOT);
    let high = 19.0 + if below.is_some() { 13.0 } else { 0.0 } + if icons.is_empty() { 0.0 } else { SLOT };
    let at = hud::tip(ui, layout, cursor, Vec2::new(wide + 12.0, high));
    ui.text(at.x + 6.0, at.y + 6.0, name, WHITE);
    if let Some(below) = below {
        ui.text(at.x + 6.0, at.y + 19.0, &below, GRAY);
    }
    for (i, item) in icons.into_iter().enumerate() {
        ui.item(at + Vec2::new(6.0 + i as f32 * SLOT, 31.0), 20.0, item, [255; 3]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hud::SMALLEST;
    use taiga_sim::Metal;

    /// All that can be looked up.
    fn all() -> Vec<Item> {
        let made = Entry::all().flat_map(|e| {
            let needs = e.needs().into_iter().flatten().flat_map(|need| need.0.items().to_vec());
            needs.chain([e.makes().0]).collect::<Vec<_>>()
        });
        made.chain(sources::found_items()).collect()
    }

    #[test]
    fn everything_fits() {
        let room = Place::new(&Layout::new(SMALLEST)).room();
        for item in all() {
            for line in
                [Side::Ways, Side::Uses].into_iter().flat_map(|side| lines(item, side, &Inventory::default(), room.x))
            {
                assert!(line.high <= room.y, "{item:?}");
                for Tile { left, wide, parts } in line.tiles {
                    let right = parts.iter().map(|(at, part)| at.x + part.size().x).fold(0.0, f32::max);
                    assert!(right <= wide && left + wide <= room.x, "{item:?}: {right} of {wide}");
                }
            }
        }
    }

    #[test]
    fn whatever_a_recipe_takes_can_be_got() {
        let is_missing = |item| matches!(item, Item::Ingot(Metal::Titanium | Metal::Mystery));
        let lost: Vec<_> = all().into_iter().filter(|&i| rows(i, Side::Ways).is_empty() && !is_missing(i)).collect();
        assert!(lost.is_empty(), "{lost:?}");
    }

    #[test]
    fn uses_are_there_once_for_every_wood() {
        let makes = |item, block| {
            let is_it = |row: &Row| matches!(row, Row::Made(entry) if entry.makes().0 == Item::Block(block));
            rows(item, Side::Uses).iter().any(is_it)
        };
        assert!(makes(Item::Stick, Block::Fence) && !makes(Item::Stick, Block::PineFence));
        let planks = Item::Block(Block::PinePlanks);
        assert!(makes(planks, Block::PineFence) && !makes(planks, Block::Fence) && makes(planks, Block::Bed));
    }

    #[test]
    fn seeds_and_coal_have_a_use_and_salt_is_found() {
        assert_eq!(rows(Item::TurnipSeeds, Side::Uses), [Row::Sown]);
        assert_eq!(rows(Item::Coal, Side::Uses), [Row::Fuel, Row::EngineFuel]);
        assert_eq!(rows(Item::Salt, Side::Ways), [Row::Found]);
    }

    #[test]
    fn every_way_to_make_something_is_shown_after_where_it_is_found() {
        let made = |item| rows(item, Side::Ways);
        assert!(matches!(made(Item::Bow)[..], [Row::Made(Entry::Recipe(_))]));
        assert!(matches!(made(Item::Stick)[..], [Row::Found, Row::Made(Entry::Recipe(_))]));
        for item in RECIPES.iter().map(|recipe| recipe.makes.0) {
            let recipes = RECIPES.iter().filter(|recipe| recipe.makes.0 == item).count();
            assert_eq!(made(item).iter().filter(|row| matches!(row, Row::Made(_))).count(), recipes, "{item:?}");
        }
        // What's made in the world says what to do, once for all that are alike.
        assert!(matches!(made(Item::Charcoal)[..], [Row::InFull(_)]));
        assert!(matches!(made(Item::Dough)[..], [Row::InFull(_), Row::InFull(_)]), "at water, and in a fire");
        assert!(METHODS.iter().all(|method| !made(method.makes().0).is_empty()));
    }

    #[test]
    fn a_log_burns_as_long_as_eight_sticks() {
        let log = Item::Block(Block::SpruceLog).fuel().expect("it burns");
        assert_eq!([Item::Stick.fuel().expect("it burns"), log].map(sticks), [1.0, 8.0]);
    }

    /// The pixel of the first spot like this, looking everywhere on the panel.
    fn find(viewer: &Viewer, layout: &Layout, is_it: impl Fn(Spot) -> bool) -> Vec2 {
        let place = Place::new(layout);
        let points = (0..place.size.y as i32 / 2).flat_map(|y| (0..place.size.x as i32 / 2).map(move |x| (x, y)));
        let pixels = points.map(|(x, y)| (place.corner + Vec2::new(x as f32, y as f32) * 2.0) * layout.scale);
        let at = |p| viewer.at(&Inventory::default(), layout, p);
        pixels.into_iter().find(|&p| at(p).is_some_and(&is_it)).expect("it's there")
    }

    #[test]
    fn a_block_in_a_picture_can_be_looked_up_and_left_again() {
        let (layout, inventory) = (Layout::new((1280, 800)), Inventory::default());
        let mut viewer = Viewer::default();
        assert!(viewer.open(Item::Charcoal, Side::Ways));
        let bellows = Block::Bellows;
        let at = find(&viewer, &layout, |spot| spot == Spot::Thing(Source::Block(bellows), None));
        let clicked = viewer.click(&inventory, &layout, at).and_then(Spot::item).expect("it's an item");
        assert_eq!(clicked, Item::Block(bellows));
        assert!(viewer.open(clicked, Side::Uses));
        let at = find(&viewer, &layout, |spot| spot == Spot::Back);
        assert_eq!(viewer.click(&inventory, &layout, at), Some(Spot::Back));
        viewer.back();
        assert_eq!(viewer.item(), Some(Item::Charcoal));
        viewer.click(&inventory, &layout, Vec2::ONE);
        assert!(!viewer.is_open());
    }

    #[test]
    fn the_other_side_of_what_is_shown_can_be_left_again() {
        let mut viewer = Viewer::default();
        let page = |viewer: &Viewer| viewer.pages.last().map(|page| (page.item, page.side));
        assert!(viewer.open(Item::Charcoal, Side::Uses) && viewer.turn(Side::Ways));
        // As charcoal in its own picture is clicked.
        assert!(viewer.open(Item::Charcoal, Side::Uses));
        viewer.back();
        assert_eq!(page(&viewer), Some((Item::Charcoal, Side::Ways)));
        // What's there already isn't opened again.
        assert!(viewer.open(Item::Charcoal, Side::Ways));
        viewer.back();
        assert!(!viewer.is_open());
    }

    #[test]
    fn nothing_opens_for_what_nobody_can_get() {
        let mut viewer = Viewer::default();
        assert!(!viewer.open(Item::WeakPotion, Side::Ways) && !viewer.is_open());
        assert!(viewer.open(Item::WeakPotion, Side::Uses) && !viewer.turn(Side::Ways));
        assert_eq!(viewer.pages.last().map(|page| page.side), Some(Side::Uses));
    }

    #[test]
    fn every_line_can_be_scrolled_to() {
        let heights = [100.0, 50.0, 50.0, 200.0];
        // The last two are 254 high, with the gap.
        assert_eq!([0, 1, 9].map(|scrolled| Viewer::first_line(scrolled, &heights, 254.0)), [0, 1, 2]);
        assert_eq!(Viewer::first_line(9, &heights, 10.0), 3);
        assert_eq!(Viewer::first_line(9, &heights, 1000.0), 0);
        assert_eq!(Viewer::first_line(9, &[], 100.0), 0);
    }
}
