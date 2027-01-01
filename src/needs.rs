//! What tame animals are called, just above them, and what they're missing, on a sign above that: a picture of hay, or
//! of meat for a wolf, if one is hungry, and otherwise of the bed that one without any needs. Those on the way to getting tame
//! have their hearts there instead of a name, and that picture when they're hungry. The tame one that's looked at has bars for
//! how healthy and how full it is, between its name and its sign.

use crate::animals;
use crate::hud::{self, Tag};
use crate::light::Lights;
use crate::mesh::{Lit, Vertex, add_box};
use crate::models::Model;
use crate::perspective::Viewpoint;
use crate::textures;
use glam::{Mat3, Vec3};
use taiga_sim::character::Dye;
use taiga_sim::{Animal, Item, Point, Sim};

/// How far off they're drawn, in blocks.
const SEEN: f32 = 24.0;
/// How far over an animal its name is, or its sign if it has none, and how far that is over its name, in blocks.
const GAP: f32 = 0.06;
/// How big half of a sign and the picture on it are, in blocks.
const SIGN: Vec3 = Vec3::new(0.21, 0.21, 0.01);
const PICTURE: f32 = 0.34;
/// A heart, as rows from the top: from which of its pixels to which. How big one of those is, in blocks, and how many are from
/// one heart to the next.
const HEART: [&[(u8, u8)]; 6] = [&[(1, 3), (4, 6)], &[(0, 7)], &[(0, 7)], &[(1, 6)], &[(2, 5)], &[(3, 4)]];
const PIXEL: f32 = 0.024;
const APART: f32 = 8.0;
/// Parts of an animal that are nearer than this, or behind the eye, count as this far ahead, in blocks.
const NEAREST: f32 = 0.1;
/// How far a sign stays from a ceiling, in blocks, and the least of the way to it that it's drawn at.
const ROOM: f32 = 0.02;
const LEAST: f32 = 0.1;

/// What an animal needs most, if anything.
fn need(animal: &Animal) -> Option<Item> {
    let bed = || animal.kind.needs_bed().filter(|_| animal.wants_bed()).map(Item::Block);
    animal.wants_food().then_some(animal.kind.fodder()).or_else(bed)
}

/// Where things are on the screen. Names are as big there however far off they are, unlike signs.
pub struct Screen<'a> {
    eye: Point,
    ahead: Vec3,
    /// Which way is up on it.
    up: Vec3,
    /// How big a unit of `hud::Painter` is one block ahead, in blocks.
    unit: f32,
    /// How far up it reaches one block ahead, in blocks.
    edge: f32,
    /// The tame animal that's looked at.
    looked_at: Option<&'a Animal>,
}

impl<'a> Screen<'a> {
    /// The field of view is in degrees, from top to bottom, and the window in pixels.
    pub fn new(view: &Viewpoint, field_of_view: f32, window: (u32, u32), looked_at: Option<&'a Animal>) -> Self {
        let ahead = view.direction;
        let up = ahead.cross(Vec3::Y).cross(ahead).try_normalize().unwrap_or(Vec3::Y);
        let edge = (field_of_view / 2.0).to_radians().tan();
        let unit = 2.0 * edge / hud::Painter::new(window).size.y;
        Self { eye: view.eye, ahead, up, unit, edge, looked_at }
    }

    fn has_bars(&self, animal: &Animal) -> bool {
        self.looked_at.is_some_and(|it| std::ptr::eq(it, animal))
    }

    /// Over the middle of an animal, as high on the screen as any of it, but for its ears or antlers if there would be no
    /// room for its name and a sign over them.
    fn top(&self, sim: &Sim, animal: &Animal, t: f32) -> Point {
        let (top, corners) = animals::outline(sim, animal, t);
        let back = animal.previous_pos.lerp(animal.pos, t) + Vec3::Y * animal.size().1;
        self.clear_of(top, back, &corners)
    }

    /// The point straight above or below `top` on the screen, and as far off, that's as high there as the highest of these.
    /// It leaves room for a name, bars and a sign, unless not even `back` does.
    fn clear_of(&self, top: Point, back: Point, points: &[Point]) -> Point {
        let seen = |p: Point| ((p - self.eye).dot(self.up), (p - self.eye).dot(self.ahead).max(NEAREST));
        let steep = |p: Point| {
            let (up, far) = seen(p);
            up / far
        };
        let (up, far) = seen(top);
        let (above, below) = hud::NAME_REACHES;
        let room = self.edge - (above + below + hud::BARS_REACH) * self.unit - (3.0 * GAP + 2.0 * SIGN.y) / far;
        let highest = points.iter().map(|p| steep(*p)).max_by(f32::total_cmp).unwrap_or(up / far);
        top + self.up * (highest.min(room.max(steep(back))) * far - up)
    }

    /// Where the name goes of an animal whose top is here, then its bars, and the middle of its sign: each over what there is
    /// of those before.
    fn over(&self, top: Point, is_named: bool, has_bars: bool) -> [Point; 3] {
        let unit = self.unit * (top - self.eye).dot(self.ahead).max(0.0);
        let (above, below) = hud::NAME_REACHES;
        let name = top + self.up * (GAP + below * unit);
        let under_bars = if is_named { name + self.up * above * unit } else { top };
        let bars = under_bars + self.up * GAP;
        let under_sign = if has_bars { bars + self.up * hud::BARS_REACH * unit } else { under_bars };
        [name, bars, under_sign + self.up * (GAP + SIGN.y)]
    }
}

/// How many hearts players see over an animal, and how many of them are full, if it's on the way to getting tame.
fn hearts(animal: &Animal) -> Option<(u8, f32)> {
    let life = &animal.life;
    (life.hearts > 0.0 && !life.tame && !animal.is_dead()).then(|| (animal.kind.hearts(), life.hearts))
}

/// Whether the eye can see an animal, whatever hides its sign. The one that's looked at is, also over or through a fence.
fn is_seen(sim: &Sim, screen: &Screen, animal: &Animal, t: f32) -> bool {
    let pos = animal.previous_pos.lerp(animal.pos, t);
    let is_clear = || sim.is_clear(screen.eye, pos + Vec3::Y * animal.size().1 * 0.8);
    screen.has_bars(animal) || pos.distance(screen.eye) < SEEN && is_clear()
}

/// The middle of a sign, or lower if there's a ceiling over the animal. It's for those whose names aren't shown, as behind
/// glass, or it could cover that.
fn under_ceiling(sim: &Sim, animal: &Animal, at: Point, t: f32) -> Point {
    let pos = animal.previous_pos.lerp(animal.pos, t);
    // Not from in the snow that it's in, which would be in the way like a ceiling.
    let from = pos.with_y((pos.y + animal.size().1 * 0.8).max(sim.world.on_snow(pos) + 2.0 * ROOM));
    let up = (at - from).y + SIGN.y;
    at + Vec3::NEG_Y * (up - sim.room_toward(from, Vec3::Y, up.max(0.0), ROOM)).max(0.0)
}

/// Where the middles of an animal's hearts and of its sign go. A ceiling lowers both by as much, so that they don't cover each
/// other: by what the higher of them that's there needs.
fn places(sim: &Sim, screen: &Screen, animal: &Animal, t: f32, is_seen: bool) -> (Point, Point) {
    let top = screen.top(sim, animal, t);
    let high = HEART.len() as f32 * PIXEL;
    let hearts_at = top + screen.up * (GAP + high / 2.0);
    let under_sign = if hearts(animal).is_some() { top + screen.up * (GAP + high) } else { top };
    let [.., sign_at] = screen.over(under_sign, sim.name_of(animal).is_some(), screen.has_bars(animal));
    let highest = if need(animal).is_some() { sign_at } else { hearts_at };
    let lower = if is_seen { Vec3::ZERO } else { under_ceiling(sim, animal, highest, t) - highest };
    (hearts_at + lower, sign_at + lower)
}

/// How much of the way from the eye to a sign there's nothing in, such as a ceiling, 0 to 1. `side` is from its middle to
/// its right. Drawn that much nearer, and smaller, it looks the same and isn't hidden.
fn unhidden(sim: &Sim, eye: Point, at: Point, side: Vec3) -> f32 {
    let free = [-side, Vec3::ZERO, side].map(|side| {
        let to = at + side + Vec3::Y * SIGN.y - eye;
        sim.room_toward(eye, to.normalize_or_zero(), to.length(), ROOM) / to.length().max(ROOM)
    });
    free.into_iter().fold(1.0, f32::min).max(LEAST)
}

/// Whether the player rides it: then all that's over it would be in their face.
fn is_under(sim: &Sim, animal: &Animal) -> bool {
    sim.player.rides == Some(animal.life.id)
}

/// What tame animals that the eye can see are called, and how the one that's looked at is doing, and where that goes, from
/// the eye.
pub fn tags(sim: &Sim, screen: &Screen, t: f32) -> Vec<(Vec3, Tag)> {
    let mut tags = Vec::new();
    for animal in sim.animals.all.iter().filter(|a| !is_under(sim, a)) {
        let (name, has_bars) = (sim.name_of(animal), screen.has_bars(animal));
        if name.is_none() && !has_bars || !is_seen(sim, screen, animal, t) {
            continue;
        }
        let [name_at, bars_at, _] = screen.over(screen.top(sim, animal, t), name.is_some(), has_bars);
        tags.extend(name.map(|name| (name_at - screen.eye, Tag::Name(name.into()))));
        tags.extend(has_bars.then(|| (bars_at - screen.eye, Tag::Bars(hud::condition(animal)))));
    }
    tags
}

/// They face the eye.
pub fn paint(sim: &Sim, lights: &Lights, screen: &Screen, t: f32) -> Vec<Vertex> {
    let mut out = Vec::new();
    for animal in &sim.animals.all {
        let pos = animal.previous_pos.lerp(animal.pos, t);
        let (item, hearts) = (need(animal), hearts(animal));
        if item.is_none() && hearts.is_none() || pos.distance(screen.eye) >= SEEN || is_under(sim, animal) {
            continue;
        }
        let is_seen = is_seen(sim, screen, animal, t);
        let (hearts_at, sign_at) = places(sim, screen, animal, t, is_seen);
        let mut put = |at: Point, wide: f32, paint: &dyn Fn(&mut Vec<Vertex>, Lit, &dyn Fn(Vec3) -> Vec3)| {
            let to = screen.eye - at;
            let turn = Mat3::from_rotation_y(to.x.atan2(to.z));
            let near = if is_seen { unhidden(sim, screen.eye, at, turn * Vec3::X * wide) } else { 1.0 };
            let at = (at + to * (1.0 - near)).raw();
            let lit = Lit { shade: 1.0, level: lights.at(at) };
            paint(&mut out, lit, &|p| at + turn * p * near);
        };
        if let Some((all, full)) = hearts {
            let wide = f32::from(all) * APART * PIXEL / 2.0;
            put(hearts_at, wide, &|out, lit, place| paint_hearts(out, (all, full), lit, place));
        }
        if let Some(item) = item {
            put(sign_at, SIGN.x, &|out, lit, place| paint_sign(out, item, lit, place));
        }
    }
    out
}

fn paint_sign(out: &mut Vec<Vertex>, item: Item, lit: Lit, place: impl Fn(Vec3) -> Vec3) {
    add_box(out, -SIGN, SIGN, textures::LINEN, lit, &place);
    let front = Vec3::Z * SIGN.z;
    Model::picture(item).paint(out, lit, |p| place(front + p * PICTURE));
}

/// In a row, around the middle. They fill from the left.
fn paint_hearts(out: &mut Vec<Vertex>, (all, full): (u8, f32), lit: Lit, place: impl Fn(Vec3) -> Vec3) {
    let (red, empty) = (textures::cloth(Dye::Red), textures::cloth(Dye::Gray));
    let width = f32::from(HEART[1][0].1);
    for i in 0..all {
        let left = (f32::from(i) - f32::from(all) / 2.0) * APART + (APART - width) / 2.0;
        let filled = (full - f32::from(i)).clamp(0.0, 1.0) * width;
        for (row, runs) in HEART.iter().enumerate() {
            let top = HEART.len() as f32 / 2.0 - row as f32;
            for &(from, to) in *runs {
                let (from, to) = (f32::from(from), f32::from(to));
                let ends = filled.clamp(from, to);
                for (from, to, layer) in [(from, ends, red), (ends, to, empty)].into_iter().filter(|b| b.1 > b.0) {
                    let (min, max) = (Vec3::new(left + from, top - 1.0, -0.5), Vec3::new(left + to, top, 0.5));
                    add_box(out, min * PIXEL, max * PIXEL, layer, lit, &place);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::IVec3;
    use taiga_sim::Block;
    use taiga_sim::animals::Kind;

    fn of(kind: Kind, tame: bool, food: f32) -> Animal {
        let mut animal = Animal::at(kind, Vec3::ZERO);
        (animal.life.tame, animal.food) = (tame, food);
        animal
    }

    #[test]
    fn a_name_is_just_above_an_animal_and_its_sign_above_that() {
        for (far, down) in [(2.0, 0.0), (2.0, 1.2), (10.0, 0.4), (SEEN, 0.0)] {
            let (up, ahead) = (Mat3::from_rotation_x(-down) * Vec3::Y, Mat3::from_rotation_x(-down) * Vec3::NEG_Z);
            let screen = Screen { eye: Point::ZERO, ahead, up, unit: 0.004, edge: 0.7, looked_at: None };
            let top = Point::ZERO + ahead * far;
            let [name, _, sign] = screen.over(top, true, false);
            let unit = screen.unit * far;
            let bottom = (name - top).dot(up) - hud::NAME_REACHES.1 * unit;
            assert!(bottom > 0.0 && bottom < 0.1, "{far} off, it's {bottom} over it");
            let between = (sign - name).dot(up) - SIGN.y - hud::NAME_REACHES.0 * unit;
            assert!(between > 0.0 && between < 0.1, "{far} off, the sign is {between} over the name");
            let [.., alone] = screen.over(top, false, false);
            assert!((alone - top).dot(up) - SIGN.y < 0.1, "nothing is between");
            let [name, bars, sign] = screen.over(top, true, true).map(|p| (p - top).dot(up));
            assert!(bars > name + hud::NAME_REACHES.0 * unit && sign - SIGN.y > bars + hud::BARS_REACH * unit);
        }
    }

    #[test]
    fn a_name_covers_no_ears_or_antlers_whichever_way_they_are() {
        let sim = Sim::new(1, 1);
        for kind in [Kind::Hare, Kind::Goose, Kind::Deer, Kind::Sheep] {
            for (i, (far, down)) in (0..8).flat_map(|i| [(2.5, 0.6), (5.0, 0.3), (15.0, 0.1)].map(|from| (i, from))) {
                let mut animal = Animal::at(kind, Vec3::Y * 100.0);
                (animal.yaw, animal.asleep, animal.life.age) = ((i / 2) as f32 * 1.6, i % 2 == 0, 1000.0);
                let turn = Mat3::from_rotation_x(-down);
                let (up, ahead) = (turn * Vec3::Y, turn * Vec3::NEG_Z);
                // There's always room on this one.
                let screen = Screen {
                    eye: animal.pos + (Vec3::Y * 0.5 - ahead * far),
                    ahead,
                    up,
                    unit: 0.004,
                    edge: 100.0,
                    looked_at: None,
                };
                let height = |p: Point| (p - screen.eye).dot(up) / (p - screen.eye).dot(ahead);
                let [name, ..] = screen.over(screen.top(&sim, &animal, 1.0), true, false);
                let highest = animals::outline(&sim, &animal, 1.0).1.into_iter().map(height).fold(f32::MIN, f32::max);
                let over = height(name) - hud::NAME_REACHES.1 * screen.unit - highest;
                let over = over * (name - screen.eye).dot(ahead);
                assert!((over - GAP).abs() < 0.01, "{kind:?}, {far} off: {over}");
            }
        }
    }

    #[test]
    fn the_name_and_sign_of_a_deer_up_close_are_on_the_screen() {
        let sim = Sim::new(1, 1);
        for (i, far) in (0..4).flat_map(|i| [1.0, 1.3, 1.5, 2.5].map(|far| (i, far))) {
            let mut deer = Animal::at(Kind::Deer, Vec3::Y * 100.0);
            (deer.yaw, deer.life.age) = (i as f32 * 1.6, 1000.0);
            let (eye, ahead) = (deer.pos + Vec3::new(0.0, 1.62, far), Vec3::NEG_Z);
            let screen = Screen { eye, ahead, up: Vec3::Y, unit: 0.0035, edge: 0.7, looked_at: None };
            let [name, _, sign] = screen.over(screen.top(&sim, &deer, 1.0), true, true);
            let highest = (sign - eye).y + SIGN.y;
            assert!(highest <= 0.7 * far + 0.01, "{far} off, turned {i} times: {highest}");
            assert!((name - deer.pos).y > deer.size().1, "it isn't over it");
        }
    }

    #[test]
    fn a_sign_in_a_ceiling_is_drawn_in_front_of_it() {
        let mut sim = taiga_sim::made::sim(1, 1);
        let floor = sim.player.pos.raw().floor();
        let eye = Point::from(floor + Vec3::new(0.5, 1.6, 0.5));
        let at = eye + Vec3::new(0.0, 1.5, -8.0);
        assert_eq!(unhidden(&sim, eye, at, Vec3::X * SIGN.x), 1.0, "it's in the open");
        let ceiling = floor.as_ivec3() + IVec3::Y * 3;
        for (x, z) in (-1..=1).flat_map(|x| (-10..=1).map(move |z| (x, z))) {
            sim.world.set(ceiling + IVec3::new(x, 0, z), Block::Planks);
        }
        let near = unhidden(&sim, eye, at, Vec3::X * SIGN.x);
        let top = eye + (at + Vec3::Y * SIGN.y - eye) * near;
        let under = ceiling.y as f32 - top.raw().y;
        assert!(near < 1.0 && under > 0.0 && under < 0.1, "{near} of the way, it's {under} under it");

        // Over a deer that's behind glass.
        let deer = Animal::at(Kind::Deer, floor + Vec3::new(0.5, 0.0, -7.5));
        let lower = under_ceiling(&sim, &deer, at, 1.0).raw().y + SIGN.y;
        assert!(lower < ceiling.y as f32 && lower > ceiling.y as f32 - 0.1, "{lower}");
        let low = deer.pos + Vec3::Y * 2.0;
        assert!(under_ceiling(&sim, &deer, low, 1.0).distance(low) < 0.001, "there's room");

        // It lowers the hearts of a hungry moose as far as its sign, so that they don't cover each other.
        let mut moose = Animal::at(Kind::Moose, deer.pos);
        (moose.life.hearts, moose.food) = (2.0, 0.6);
        let screen = Screen { eye, ahead: Vec3::NEG_Z, up: Vec3::Y, unit: 0.0035, edge: 0.7, looked_at: None };
        let [open, behind_glass] = [true, false].map(|is_seen| places(&sim, &screen, &moose, 1.0, is_seen));
        assert!(is_seen(&sim, &Screen { looked_at: Some(&moose), ..screen }, &moose, 1.0), "its bars show");
        let apart = |(hearts, sign): (Point, Point)| sign - hearts;
        assert!(behind_glass.1.raw().y + SIGN.y < ceiling.y as f32 && open.1.raw().y + SIGN.y > ceiling.y as f32);
        assert!(apart(open).abs_diff_eq(apart(behind_glass), 0.001) && apart(open).y > SIGN.y, "{}", apart(open));
    }

    #[test]
    fn the_snow_that_one_is_in_is_no_ceiling() {
        let mut sim = taiga_sim::made::sim(1, 1);
        let floor = sim.player.pos.raw().floor();
        for layers in [4, 6, 8] {
            sim.world.set(floor.as_ivec3(), Block::of_snow(layers));
            let surface = floor.y + f32::from(layers) / 8.0;
            // As high as it floats, and lower.
            for deep in [0.4, 0.45] {
                let hare = Animal::at(Kind::Hare, (floor + Vec3::new(0.5, 0.0, 0.5)).with_y(surface - deep));
                let at = hare.pos + Vec3::Y * 1.3;
                let lower = (at - under_ceiling(&sim, &hare, at, 1.0)).y;
                assert!(lower.abs() < 0.001, "in {layers} layers, {deep} deep, it's {lower} lower");
            }
        }
    }

    #[test]
    fn hearts_are_seen_from_the_first_bite_until_it_is_tame() {
        let mut moose = of(Kind::Moose, false, 0.6);
        assert_eq!((hearts(&moose), need(&moose)), (None, None));
        moose.life.hearts = 2.0;
        assert_eq!((hearts(&moose), need(&moose)), (Some((5, 2.0)), Some(Item::Fiber)));
        moose.food = 0.8;
        assert_eq!((hearts(&moose), need(&moose)), (Some((5, 2.0)), None), "it isn't hungry again yet");
        moose.life.tame = true;
        assert_eq!(hearts(&moose), None);
    }

    #[test]
    fn only_tame_ones_without_a_bed_need_one() {
        assert_eq!(need(&of(Kind::Deer, false, 0.8)), None);
        let mut deer = of(Kind::Deer, true, 0.8);
        assert_eq!(need(&deer), Some(Item::Block(Block::LargeBed)));
        deer.health = 0.0;
        assert_eq!(need(&deer), None);
        assert_eq!(need(&of(Kind::Goose, true, 0.8)), Some(Item::Block(Block::SmallBed)));
    }

    #[test]
    fn only_tame_ones_that_are_hungry_need_food_and_that_comes_first() {
        for kind in [Kind::Deer, Kind::Sheep, Kind::Goose, Kind::Hare, Kind::Wolf] {
            assert_eq!(need(&of(kind, false, 0.1)), None, "it's wild");
            let mut animal = of(kind, true, 0.1);
            assert_eq!(need(&animal), Some(kind.fodder()));
            animal.food = 0.7;
            assert_eq!(need(&animal), kind.needs_bed().map(Item::Block), "it has eaten");
            (animal.food, animal.health) = (0.1, 0.0);
            assert_eq!(need(&animal), None, "it's dead");
        }
    }
}
