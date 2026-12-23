//! What's in crates, casts and mills, and on racks, tables and shelves. In crates, it lies in a heap.

use crate::light::Lights;
use crate::mesh::{FACES, Lit, Vertex, add_box, torch_boxes};
use crate::models::Model;
use crate::textures;
use glam::{IVec3, Mat3, Vec3};
use std::f32::consts::{FRAC_PI_2, TAU};
use taiga_sim::food::{CRATE_HOLDS, MILL_HOLDS, RACK_HOLDS, Stored};
use taiga_sim::noise::hash01;
use taiga_sim::shape::{BAR, HOLLOW, HOLLOW_HALF, HOLLOWS, is_rack_along_x};
use taiga_sim::tables::Thing;
use taiga_sim::{Block, Cure, Item, Point, Sim};

/// How far away it's drawn, in blocks.
const SEEN: f32 = 48.0;
/// The bottom of a crate, which isn't deep, so that what's in it can be seen from beside it.
pub const BOTTOM: f32 = 0.78;
/// How wide a crate is inside.
const INSIDE: f32 = 0.78;
/// How many things hang on a full rack, how big each is, and how high.
const HANGING: u32 = 4;
const HUNG_SIZE: f32 = 0.5;
const HUNG_AT: f32 = 0.52;
/// How far pictures lean back on a shelf, in radians.
const LEANS: f32 = 0.2;
/// How many pieces lie on a full mill.
const STREWN: u32 = 20;

pub fn paint(sim: &Sim, lights: &Lights, eye: Point) -> Vec<Vertex> {
    let mut out = Vec::new();
    for (&p, stored) in sim.crates.iter().filter(|(p, _)| eye.distance(p.as_vec3()) < SEEN) {
        let above = p + IVec3::Y;
        let lit = |cell: IVec3| Lit::at(sim, lights, p, cell.as_vec3() + 0.5);
        if sim.world.at(p).map(Block::in_spruce) == Some(Block::Rack) {
            let along_x = is_rack_along_x(|side| sim.world.at(p + side).unwrap_or(Block::Air));
            hang(&mut out, stored, p, along_x, lit(p));
        } else if sim.world.at(p) == Some(Block::Cast) {
            fill_cast(&mut out, stored, p, lit(p));
        } else if sim.world.at(p) == Some(Block::Pot) {
            // Its lid is on.
        } else if sim.world.at(p).is_some_and(Block::is_trap) {
            bait(&mut out, stored, p, lit(p));
        } else if sim.world.at(p) == Some(Block::Mill) {
            strew(&mut out, stored, p, lit(p));
        } else if sim.world.at(above) == Some(Block::Air) {
            // Otherwise, snow or a block on top hides it.
            fill(&mut out, stored, p, lit(above), |v| p.as_vec3() + v);
        }
    }
    for (&p, laid) in sim.tables.iter().filter(|(p, _)| eye.distance(p.as_vec3()) < SEEN) {
        let Some(on) = sim.world.at(p) else { continue };
        let lit = Lit::at(sim, lights, p, on.over(p).as_vec3() + 0.5);
        for (slot, thing) in laid.0.iter().enumerate() {
            if let Some(thing) = thing {
                lay(&mut out, thing, on, slot, p, lit);
            }
        }
    }
    out
}

/// What's in a slot of a table or a shelf: candles and blocks stand there. Pictures lie flat on a table, and lean back on
/// a shelf.
fn lay(out: &mut Vec<Vertex>, thing: &Thing, on: Block, slot: usize, p: IVec3, lit: Lit) {
    let at = p.as_vec3() + on.spot(slot) + Vec3::Y * 0.003;
    if let Some(candle) = thing.candle {
        return torch_boxes(out, candle.kind, candle.lit, lit, |v| at + v);
    }
    let model = Model::of(thing.block().map_or(thing.item(), Item::Block));
    // As if by hand.
    let by_hand = (hash01(0x7AB + slot as u32, p.x * 31 + p.y, p.z) - 0.5) * 0.4;
    // Away from the back of a shelf.
    let faces = on.shelf().map_or(0.0, |back| (-back.x as f32).atan2(-back.z as f32));
    let turn = Mat3::from_rotation_y(faces + by_hand);
    let most = on.thing_size();
    if model.is_flat {
        let size = most * 0.9;
        let scale = Vec3::new(size, size, 0.05 / model.size.z);
        if on.shelf().is_some() {
            let turn = turn * Mat3::from_rotation_x(-LEANS);
            let foot = Vec3::new(0.0, model.lowest, -0.5 * model.size.z) * scale;
            return model.paint(out, lit, |v| at + turn * (v * scale - foot));
        }
        let turn = turn * Mat3::from_rotation_x(-FRAC_PI_2);
        return model.paint(out, lit, |v| at + Vec3::Y * 0.025 + turn * (v * scale));
    }
    // Cubes are smaller than what has a shape of its own, so that they don't look like the blocks that they are.
    let is_cube = model.size.min_element() > 0.99;
    let scale = if is_cube { most * 0.6 } else { most * 0.95 / model.longest };
    model.paint(out, lit, |v| at + turn * (v * scale) + Vec3::Y * model.size.y * scale / 2.0);
}

/// How many of `most` things are seen, when that's how many are if it's full. `full` is how full it is, 0 to 1.
fn seen(stored: &Stored, full: f32, most: u32) -> u32 {
    ((full * most as f32).ceil() as u32).min(stored.pile.count()).clamp(1, most)
}

/// The same, in a crate. Light things are seen even though a lot more of them would fit.
fn seen_in_crate(stored: &Stored, most: u32) -> u32 {
    seen(stored, (stored.weight() / CRATE_HOLDS).sqrt(), most)
}

/// What each of the things that are seen is. Any that's bad shows, and how far along drying or smoking it is.
fn kinds(stored: &Stored, seen: u32, becoming: Option<(Item, f32)>) -> Vec<Item> {
    let (count, rotten) = (stored.pile.count(), stored.pile.rotten());
    let item = |i: u32| match becoming {
        _ if i * count < rotten * seen => stored.item.gone_bad(),
        Some((preserved, along)) if (i as f32 + 0.5) < along * seen as f32 => preserved,
        _ => stored.item,
    };
    (0..seen).map(item).collect()
}

fn hang(out: &mut Vec<Vertex>, stored: &Stored, p: IVec3, along_x: bool, lit: Lit) {
    let along = if along_x { Vec3::X } else { Vec3::Z };
    let shown = seen(stored, stored.pile.count() as f32 / RACK_HOLDS as f32, HANGING);
    for (i, item) in (0u32..).zip(kinds(stored, shown, stored.becoming())) {
        let random = |seed| hash01(seed + i, p.x * 31 + p.y, p.z) - 0.5;
        // From the middle out.
        let place = [1.0, 2.0, 0.0, 3.0][i as usize] - 1.5;
        let at = p.as_vec3() + Vec3::new(0.5, 0.0, 0.5) + along * (place * 0.21 + random(0x40) * 0.04);
        // Turned enough to be seen from the front and from the side.
        let turn = Mat3::from_rotation_y(0.8 + random(0x50) * 0.5);
        let at_height = at + Vec3::Y * HUNG_AT;
        Model::of(item).paint(out, lit, |v| at_height + turn * v * HUNG_SIZE);
        let (half, top) = (Vec3::new(0.012, 0.0, 0.012), Vec3::Y * BAR);
        add_box(out, Vec3::Y * HUNG_AT - half, top + half, textures::STRAW, lit, |v| at + v);
    }
}

/// The piece of food that lies under the stone of a trap.
fn bait(out: &mut Vec<Vertex>, stored: &Stored, p: IVec3, lit: Lit) {
    let item = if stored.pile.rotten() > 0 { stored.item.gone_bad() } else { stored.item };
    let model = Model::of(item);
    let turn = Mat3::from_rotation_y(hash01(0xBA17, p.x * 31 + p.y, p.z) * TAU) * Mat3::from_rotation_x(-FRAC_PI_2);
    let scale = Vec3::new(0.34, 0.34, 0.07 / model.size.z);
    let at = p.as_vec3() + Vec3::new(0.5, 0.04, 0.5);
    model.paint(out, lit, |v| at + turn * (v * scale));
}

/// Grain on the lower stone of a mill, around the upper one, and the flour it becomes.
fn strew(out: &mut Vec<Vertex>, stored: &Stored, p: IVec3, lit: Lit) {
    let shown = seen(stored, stored.pile.count() as f32 / MILL_HOLDS as f32, STREWN);
    for (i, item) in (0u32..).zip(kinds(stored, shown, stored.grinding())) {
        let random = |seed| hash01(seed + i, p.x * 31 + p.y, p.z) - 0.5;
        // On each side in turn.
        let side = Mat3::from_rotation_y((i % 4) as f32 * FRAC_PI_2);
        let at = side * Vec3::new(((i / 4) as f32 - 2.0) * 0.1 + random(0x40) * 0.03, 0.22, 0.39 + random(0x50) * 0.04);
        let turn = side * Mat3::from_rotation_y(random(0x60) * TAU);
        let (patch, half) = match item {
            Item::Flour => ([1, 6, 6, 1], Vec3::new(0.05, 0.018, 0.035)),
            _ => ([2, 2, 2, 1], Vec3::new(0.04, 0.014, 0.02)),
        };
        let middle = p.as_vec3() + Vec3::new(0.5, half.y, 0.5) + at;
        // None is just as high as the next, so that they don't flicker where they overlap.
        add_piece(out, item, patch, half, lit, |v| middle + Vec3::Y * (i / 4) as f32 * 0.002 + turn * v);
    }
}

/// One in each hollow.
fn fill_cast(out: &mut Vec<Vertex>, stored: &Stored, p: IVec3, lit: Lit) {
    let (bottom, top) = HOLLOW;
    let hollows = HOLLOWS.into_iter().flat_map(|z| HOLLOWS.map(|x| Vec3::new(x, bottom, z)));
    for (i, at) in (0..stored.pile.count()).zip(hollows) {
        let at = p.as_vec3() + at;
        if stored.molten().is_some() {
            let half = Vec3::new(HOLLOW_HALF - 0.002, 0.0, HOLLOW_HALF - 0.002);
            let max = half.with_y((top - bottom) * 0.8);
            add_box(out, -half.with_y(0.0), max, textures::MOLTEN, lit, |v| at + v);
            continue;
        }
        let model = Model::of(stored.item);
        let (turn, scale, height) = if model.is_flat {
            // Thick, as ingots are.
            let size = Vec3::new(1.0, 1.0, 0.08 / model.size.z / (HOLLOW_HALF * 2.0)) * HOLLOW_HALF * 2.0;
            (Mat3::from_rotation_x(-FRAC_PI_2), size, 0.04)
        } else {
            let size = HOLLOW_HALF * 1.4;
            (Mat3::IDENTITY, Vec3::splat(size), size * model.size.y / 2.0)
        };
        model.paint(out, lit, |v| at + turn * (v * scale) + Vec3::Y * (height + 0.003));
        if i < stored.charcoal {
            // A lump on top of each.
            let (half, on) = (Vec3::new(0.06, 0.0, 0.05), Vec3::Y * (height * 2.0 + 0.005));
            add_box(out, on - half, on + half.with_y(0.08), textures::CHAR, lit, |v| at + v);
        }
    }
}

/// Part of a picture of an item: the left, top, width and height, in its own pixels.
type Patch = [u8; 4];

/// How things lie in a crate.
enum Lying {
    /// Small things, each a box.
    Loose {
        /// How many fit side by side, and on top of each other.
        row: u32,
        high: u32,
        /// How big each is, for its share of the room.
        size: Vec3,
        /// What they look like, in the picture of the item, in turn.
        patches: &'static [Patch],
    },
    /// Its picture, flat and thick.
    Flat {
        /// How many lie side by side, and on top of each other.
        row: u32,
        high: u32,
        /// How wide, long and thick the picture is.
        size: Vec3,
    },
    /// Blocks, each row with one less in it than the one below.
    Stacked {
        /// How many are in the lowest row, and how many rows there are.
        row: u32,
        high: u32,
        /// How many there are of each in a line.
        deep: u32,
        /// How big each is. Upright ones are laid down, along z.
        size: Vec3,
    },
}

impl Lying {
    fn of(item: Item) -> Self {
        match item {
            // Some are leaves or stalks: the second, so that there's one even among a few.
            Item::Berries(_) | Item::DriedBerries(_) => {
                let patches =
                    &[[1, 4, 1, 1], [4, 1, 1, 1], [3, 4, 1, 1], [1, 4, 1, 1], [2, 4, 1, 1], [1, 4, 1, 1], [1, 4, 1, 1]];
                let size = if matches!(item, Item::Berries(_)) { 0.95 } else { 0.8 };
                Lying::Loose { row: 7, high: 2, size: Vec3::new(size, 1.0, size), patches }
            }
            Item::Grain | Item::DriedGrain => {
                Lying::Loose { row: 9, high: 3, size: Vec3::new(1.5, 1.0, 0.75), patches: &[[2, 2, 2, 1]] }
            }
            Item::Flour => Lying::Loose { row: 9, high: 3, size: Vec3::splat(1.4), patches: &[[1, 6, 6, 1]] },
            Item::Mushroom | Item::SmokedMushroom | Item::SaltedMushroom => {
                Lying::Flat { row: 2, high: 3, size: Vec3::new(0.54, 0.54, 0.08) }
            }
            Item::Cabbage | Item::Turnip => Lying::Flat { row: 2, high: 2, size: Vec3::new(0.4, 0.4, 0.16) },
            Item::Hide | Item::Rawhide | Item::Leather | Item::Fur | Item::Linen => {
                Lying::Flat { row: 1, high: 8, size: Vec3::new(0.74, 0.74, 0.028) }
            }
            Item::Block(block) if block.is_log() => {
                let (row, thick) = if block.is_thin_log() { (6, 0.12) } else { (4, 0.185) };
                Lying::Stacked { row, high: 3, deep: 1, size: Vec3::new(thick, thick, 0.76) }
            }
            Item::Block(block) if block.is_planks() => {
                Lying::Stacked { row: 4, high: 4, deep: 1, size: Vec3::new(0.18, 0.06, 0.76) }
            }
            Item::Block(block) if !Model::of(item).is_flat => {
                // Cubes are small, and other things big enough to tell what they are.
                let is_cube = Model::of(item).size.min_element() > 0.99;
                let (row, each) = if is_cube && !block.is_crate() { (3, 0.24) } else { (2, 0.36) };
                let model = Model::of(item);
                Lying::Stacked { row, high: 2, deep: row, size: model.size * each / model.longest }
            }
            _ if item.tool().is_some() || matches!(item, Item::FishingRod | Item::Stick | Item::Bow | Item::Arrow) => {
                Lying::Flat { row: 1, high: 6, size: Vec3::new(0.76, 0.76, 0.05) }
            }
            // They fill their picture to its corners.
            Item::Rock => Lying::Flat { row: 2, high: 3, size: Vec3::new(0.4, 0.4, 0.08) },
            Item::Flatbread => Lying::Flat { row: 2, high: 5, size: Vec3::new(0.4, 0.56, 0.05) },
            Item::DriedMushroom => Lying::Flat { row: 2, high: 5, size: Vec3::new(0.46, 0.46, 0.04) },
            Item::Meat(_, Cure::Dried) => Lying::Flat { row: 2, high: 5, size: Vec3::new(0.44, 0.44, 0.05) },
            _ => Lying::Flat { row: 2, high: 3, size: Vec3::new(0.46, 0.46, 0.08) },
        }
    }
}

/// A box that looks like part of an item's picture on each side.
fn add_piece(out: &mut Vec<Vertex>, item: Item, patch: Patch, half: Vec3, lit: Lit, place: impl Fn(Vec3) -> Vec3) {
    let layer = textures::icon(item);
    let texels = 16 / textures::SPRITE as u8;
    let [left, top, width, height] = patch.map(|n| n * texels);
    for (face, right, up, face_light) in FACES {
        out.extend([(-1, -1), (1, -1), (1, 1), (-1, 1)].map(|(r, u)| {
            let uv = [if r > 0 { left + width } else { left }, if u < 0 { top + height } else { top }];
            let pos = place(half * (face + right * r + up * u).as_vec3());
            lit.times(face_light).vertex(pos, uv, layer)
        }));
    }
}

/// From the corner of the crate; `place` puts it in the world. `p` is what makes it look different from others.
pub fn fill(out: &mut Vec<Vertex>, stored: &Stored, p: IVec3, lit: Lit, place: impl Fn(Vec3) -> Vec3) {
    let bottom = Vec3::new(0.5, BOTTOM, 0.5);
    // -0.5 to 0.5.
    let random = |seed: u32, i: u32| hash01(seed + i, p.x * 31 + p.y, p.z) - 0.5;
    // The middle of a place in a row of them, from the middle of the crate.
    let across = |i: u32, row: u32| ((i as f32 + 0.5) / row as f32 - 0.5) * INSIDE;
    let cell = |i: u32, row: u32| Vec3::new(across(i % row, row), 0.0, across(i / row, row));
    match Lying::of(stored.item) {
        Lying::Loose { row, high, size, patches } => {
            let pitch = INSIDE / row as f32;
            // How high it's heaped at each place.
            let columns = heap(row, high, seen_in_crate(stored, row * row * high), |i| random(0x1000, i));
            let kinds = kinds(stored, columns.len() as u32, stored.becoming());
            for (n, (&(i, layers), item)) in columns.iter().zip(kinds).enumerate() {
                // Never just as high as one next to it, or they'd flicker where they overlap.
                let apart = 0.0015 * (i % row % 3 + i / row % 3 * 3) as f32;
                let height = ((layers as f32 + random(0x2000, i) * 0.5) * pitch / 0.015).round() * 0.015 + apart;
                let patch = patches[n % patches.len()];
                let turn = Mat3::from_rotation_y(random(0x4000, i) * TAU);
                let jitter = Vec3::new(random(0x5000, i), 0.0, random(0x6000, i)) * pitch * 0.3;
                let at = bottom + cell(i, row) + jitter + Vec3::Y * height / 2.0;
                let half = Vec3::new(size.x * pitch, height, size.z * pitch) / 2.0;
                // Darker deep down.
                let lit = lit.times(0.75 + 0.2 * layers as f32 / high as f32 + random(0x7000, i) * 0.3);
                add_piece(out, item, patch, half, lit, |v| place(at + turn * v));
            }
        }
        Lying::Flat { row, high, size } => {
            let each = row * row;
            // The first few are all seen.
            let shown = seen_in_crate(stored, each * high).max(stored.pile.count().min(each.max(3)));
            // Those on top of each other are alike, so that as many are bad as look it.
            let kinds = kinds(stored, shown.min(each), stored.becoming());
            for i in 0..shown {
                let item = kinds[(i % each) as usize];
                let model = Model::of(item);
                // Each is a bit higher than the last, so that they don't flicker where they overlap.
                let height = (i / each) as f32 * size.z + (i % each) as f32 * 0.005 + size.z / 2.0 + 0.005;
                // Two are in opposite corners. Not so far out that they'd stick through the sides.
                let spot = if shown == 1 { Vec3::ZERO } else { cell(i * 3 % each, row) * 0.87 };
                let at = bottom + spot + Vec3::Y * height;
                // A lone stack stays in line with the crate.
                let yaw =
                    if row == 1 { random(0x1000, i) * 0.2 + i as f32 * FRAC_PI_2 } else { random(0x1000, i) * TAU };
                let turn = Mat3::from_rotation_y(yaw) * Mat3::from_rotation_x(-FRAC_PI_2);
                // What's bad has a bigger picture than mushrooms.
                let size = if item == Item::Rotten { size.min(Vec3::new(0.46, 0.46, 1.0)) } else { size };
                let scale = Vec3::new(size.x, size.y, size.z / model.size.z);
                let lit = lit.times(0.92 + random(0x2000, i) * 0.16);
                // Mushrooms are at the bottom left of their pictures.
                let is_mushroom = matches!(item, Item::Mushroom | Item::SmokedMushroom | Item::SaltedMushroom);
                let middle = if is_mushroom { Vec3::new(-0.06, -0.19, 0.0) } else { Vec3::ZERO };
                model.paint(out, lit, |v| place(at + turn * ((v - middle) * scale)));
            }
        }
        Lying::Stacked { row, high, deep, size } => {
            let spots = stack(row, high, deep);
            let shown = seen_in_crate(stored, spots.len() as u32);
            let model = Model::of(stored.item);
            let is_laid = matches!(stored.item, Item::Block(block) if block.is_log());
            let lay = if is_laid { Mat3::from_rotation_x(FRAC_PI_2) } else { Mat3::IDENTITY };
            for (i, spot) in (0..shown).zip(spots) {
                // Those next to each other aren't as high or as big, so that they don't flicker where they overlap.
                let nth = (i % 5) as f32;
                let aside = Vec3::new(spot.x, 0.0, spot.z) * INSIDE;
                let at = bottom + aside + Vec3::Y * ((spot.y + 0.5) * size.y + 0.012 + 0.003 * nth);
                // What lies lengthwise reaches from end to end.
                let turn = Mat3::from_rotation_y(random(0x1000, i) * if deep == 1 { 0.04 } else { 0.3 });
                let lit = lit.times(0.92 + random(0x2000, i) * 0.16);
                let scale = size / (lay * model.size).abs() * (1.0 - 0.008 * nth);
                model.paint(out, lit, |v| place(at + turn * (lay * v * scale)));
            }
        }
    }
}

/// Where things in rows on top of each other are, from the bottom up: across from -0.5 to 0.5, and which row up.
fn stack(row: u32, high: u32, deep: u32) -> Vec<Vec3> {
    let across = |i: u32, n: u32, of: u32| (i as f32 - (n as f32 - 1.0) / 2.0) / of as f32;
    let rows = (0..high.min(row)).map(|y| (y, row - y));
    rows.flat_map(|(y, n)| {
        let lines = if deep == 1 { 1 } else { n };
        let spot = move |i: u32| Vec3::new(across(i % n, n, row), y as f32, across(i / n, lines, deep));
        (0..n * lines).map(spot)
    })
    .collect()
}

/// Heap up this many things in a square, highest in the middle. Returns the places where there are any, from the middle
/// out, and how many are on top of each other there. `uneven` is -0.5 to 0.5 for each place.
fn heap(row: u32, high: u32, count: u32, uneven: impl Fn(u32) -> f32) -> Vec<(u32, u32)> {
    let middle = (row as f32 - 1.0) / 2.0;
    let slope = |i: u32| {
        let distance = ((i % row) as f32 - middle).hypot((i / row) as f32 - middle);
        // Not steep, so that a little of it covers more of the bottom.
        distance / row as f32 * 2.5 + uneven(i)
    };
    let places: Vec<_> = (0..row * row).map(|i| (i, slope(i))).collect();
    let mut spots: Vec<_> =
        places.iter().flat_map(|&(i, slope)| (0..high).map(move |layer| (layer as f32 + slope, i))).collect();
    spots.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut heights = vec![0; places.len()];
    let mut columns = Vec::new();
    for &(_, i) in spots.iter().take(count as usize) {
        if heights[i as usize] == 0 {
            columns.push(i);
        }
        heights[i as usize] += 1;
    }
    columns.into_iter().map(|i| (i, heights[i as usize])).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flicker;
    use taiga_sim::{Berry, Vessel};

    #[test]
    fn heaps_have_as_much_as_there_is() {
        for count in [1, 5, 40, 147] {
            let columns = heap(7, 3, count, |_| 0.0);
            assert_eq!(columns.iter().map(|c| c.1).sum::<u32>(), count);
            assert!(columns.iter().all(|c| c.0 < 49 && (1..=3).contains(&c.1)));
        }
    }

    #[test]
    fn stacks_are_inside() {
        for (row, high, deep, count) in [(4, 3, 1, 9), (3, 2, 3, 13), (2, 2, 2, 5)] {
            let spots = stack(row, high, deep);
            assert_eq!(spots.len(), count);
            let most = 0.5 - 0.5 / row as f32 + 0.001;
            assert!(spots.iter().all(|s| s.x.abs() <= most && s.z.abs() <= most));
        }
    }

    #[test]
    fn pieces_are_where_pictures_have_something() {
        let berries = Berry::ALL.into_iter().flat_map(|b| [Item::Berries(b), Item::DriedBerries(b)]);
        for item in berries.chain([Item::Grain, Item::DriedGrain]) {
            let patches = match Lying::of(item) {
                Lying::Loose { patches, .. } => patches,
                _ => panic!("{item:?} isn't loose"),
            };
            // What has gone bad has the same shape.
            for (item, &[left, top, width, height]) in
                [item, Item::Rotten].into_iter().flat_map(|item| patches.iter().map(move |patch| (item, patch)))
            {
                for (x, y) in (left..left + width).flat_map(|x| (top..top + height).map(move |y| (x, y))) {
                    assert!(textures::is_filled(textures::icon(item), x.into(), y.into()), "{item:?} at {x}, {y}");
                }
            }
        }
    }

    #[test]
    fn what_is_in_crates_and_on_racks_does_not_flicker() {
        let lit = Lit { shade: 1.0, level: crate::light::Level::OUTDOORS };
        let made = taiga_sim::RECIPES.iter().flat_map(taiga_sim::Recipe::items);
        let blocks = [Block::SpruceLog, Block::BirchLog, Block::Planks, Block::Stone, Block::Dirt].map(Item::Block);
        let mut failed = Vec::new();
        for item in made.chain(blocks).chain(Item::meats()).chain(Berry::ALL.map(Item::Berries)).chain([
            Item::Grain,
            Item::Turnip,
            Item::Cabbage,
            Item::Sauerkraut,
            Item::Milk(Vessel::Pot),
            Item::Milk(Vessel::Bucket),
            Item::Cheese,
            Item::Block(Block::Pot),
            Item::Charcoal,
        ]) {
            for count in [1, 3, 10, 40, 500] {
                let mut stored = Stored::new(item);
                stored.pile.add(taiga_sim::food::Batch { rot: 0.0, count });
                for p in [IVec3::ZERO, IVec3::new(5, 1, -3), IVec3::new(-8, 0, 13)] {
                    let mut out = Vec::new();
                    crate::mesh::crate_or_chest(&mut out, Block::Crate, lit, |p| p);
                    fill(&mut out, &stored, p, lit, |p| p);
                    let mut found = flicker::find_from_above(&out);
                    // The sides of small things that lie at random hardly ever meet, and are tiny.
                    let is_random = !matches!(Lying::of(item), Lying::Stacked { .. });
                    found.retain(|f| !is_random || f.1.y > 0.9);
                    if !found.is_empty() {
                        failed.push(format!("{item:?} {count} {p}: {} {:?}", found.len(), found[0]));
                    }
                    if !item.can_hang() {
                        continue;
                    }
                    let mut out = Vec::new();
                    hang(&mut out, &stored, IVec3::ZERO, true, lit);
                    let found = flicker::find_from_above(&out);
                    if !found.is_empty() {
                        failed.push(format!("{item:?} {count} hung: {} {:?}", found.len(), found[0]));
                    }
                }
            }
        }
        failed.dedup();
        assert!(failed.is_empty(), "{}", failed.join("\n"));
    }
}
