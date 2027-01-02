//! How sounds get to someone's ears: straight there, through what's between, or around it.
//!
//! Rays go out from the ears every way and bounce off what they hit. Each place that they get to is one that could be heard
//! from. So something behind a wall is heard from wherever a ray came by that it can get to, like a corner or a door, unless
//! more of it comes through the wall. A storm is all over the open air, and heard from where rays get out to that. And how
//! long rays go on between walls is how long sounds do, as an echo.
//!
//! It's all in two parts, low and high, as walls and corners take more of what's high.

use crate::block::Table;
use crate::hands::{Step, march};
use crate::heat::lets_air_by;
use crate::noise::hash01;
use crate::{Block, Material, Point, World};
use glam::{IVec3, Vec2, Vec3};
use std::ops::Range;
use std::sync::LazyLock;
use taiga_chunks::lookup::Lookup;

/// How many rays go out from the ears, and how far each goes in all, in blocks.
const RAYS: usize = 192;
const REACH: f32 = 64.0;
/// Something may be heard from places on one in so many of them, which are so far apart. Looking from each is what takes the
/// longest.
const HEARD_FROM: usize = 3;
const APART: f32 = 4.0;
/// How far ears may be from where it was worked out what they hear, in blocks. Nothing gets that far in a few ticks by itself.
const MOVED: f32 = 8.0;
/// So many of the 8 columns this far around what's in the open air are clear too.
const CLEAR: usize = 3;
const WIDE: i32 = 3;
/// What has lost this much isn't heard anymore.
const LOST: f32 = 6.0;
/// How rough walls are: 0 is a mirror.
const ROUGH: f32 = 0.3;
/// What a sound loses by turning right around. It's half of that by turning a corner.
const TURN: Loss = Loss::new(1.0, 2.4);

/// How much quieter something gets, its low part and its high one. Losses add up: with each 1 of it, it's e times quieter.
type Loss = Vec2;

/// What a block does to sound.
#[derive(Clone, Copy)]
struct Stuff {
    /// What's lost through a block of it.
    through: Loss,
    /// What's lost by bouncing off it. Nothing does off what's not a wall, like leaves.
    bounce: Option<Loss>,
    /// From where to where it fills its cell, from the bottom up.
    fills: [f32; 2],
}

impl Stuff {
    /// What's lost on the way through its cell. There's air over a low slab.
    fn lost(&self, from: Vec3, way: Vec3, step: &Step) -> Loss {
        self.through * within(self.fills, from.y - step.pos.y as f32, way.y, [step.enters, step.leaves])
    }
}

/// How much of a ray is between two heights, from one distance along it to another. It starts at a height, and rises by so much
/// with each block.
fn within([bottom, top]: [f32; 2], height: f32, rises: f32, [mut enters, mut leaves]: [f32; 2]) -> f32 {
    if rises.abs() < 1e-6 {
        return if (bottom..top).contains(&height) { leaves - enters } else { 0.0 };
    }
    let (a, b) = ((bottom - height) / rises, (top - height) / rises);
    enters = enters.max(a.min(b));
    leaves = leaves.min(a.max(b));
    (leaves - enters).max(0.0)
}

/// `None` is air, or lets it by.
#[inline]
fn stuff(block: Block) -> Option<Stuff> {
    static STUFF: LazyLock<Table<Option<Stuff>>> = LazyLock::new(|| Block::table(find_stuff));
    STUFF[block as usize]
}

fn find_stuff(block: Block) -> Option<Stuff> {
    let material = Material::of(block).filter(|_| !lets_air_by(block))?;
    let (through, bounce) = match material {
        Material::Leaves => ((0.02, 0.06), None),
        Material::Water => ((0.1, 0.6), None),
        Material::Snow => ((0.8, 2.2), Some((0.6, 1.2))),
        Material::Grass => ((0.7, 1.8), Some((0.5, 0.9))),
        Material::Earth => ((1.6, 3.2), Some((0.25, 0.45))),
        Material::Wood => ((0.9, 2.2), Some((0.18, 0.22))),
        Material::Stone => ((1.7, 3.5), Some((0.06, 0.14))),
    };
    let fills = match block {
        _ if block.is_top_slab() => [0.5, 1.0],
        _ if block.is_low_slab() => [0.0, 0.5],
        _ if block.is_low_ice() => [0.0, block.height()],
        _ => [0.0, 1.0],
    };
    Some(Stuff { through: through.into(), bounce: bounce.map(Loss::from), fills })
}

/// The way that a sound takes to the ears.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Way {
    /// Where it seems to be: as far as its way is long, and to the side that it comes from.
    pub from: Vec3,
    /// What's left of its low part and of its high one, 0 to 1, besides what's lost by how far that is.
    pub left: [f32; 2],
}

impl Way {
    pub fn straight(from: Vec3) -> Self {
        Self { from, left: [1.0; 2] }
    }
}

/// How loud something is by how far away it is, if it's heard as far as `reach`.
pub fn fades(distance: f32, reach: f32) -> f32 {
    (1.0 - distance / reach).max(0.0).powi(2)
}

/// What's heard of what's everywhere in the open air, next to standing there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outside {
    /// How much gets in, 0 to 1.
    pub all: f32,
    /// And from where: the more, the more of it comes from one side.
    pub from: Vec3,
}

impl Outside {
    pub const OPEN: Self = Self { all: 1.0, from: Vec3::ZERO };
}

/// Where on a ray something could be heard from.
struct Place {
    at: Vec3,
    /// The way that the ray goes on from there, and the one that it left the ears.
    heading: Vec3,
    left_ears: Vec3,
    distance: f32,
    loss: Loss,
    /// How much is left with that, on average.
    left: f32,
}

/// What a ray found.
#[derive(Default)]
struct Found {
    /// How far it was to the open air, along the ray and straight through what was in its way, and what that lost.
    around: Option<(f32, Loss)>,
    through: Option<(f32, Loss)>,
    /// How far it went to each wall, times what was left after that, for the low part and the high one.
    echo: Vec2,
    /// What was left in the end, if it's still between walls.
    left: Vec2,
}

/// What can be heard from where someone is.
pub struct Hearing {
    ears: Vec3,
    places: Vec<Place>,
    found: Vec<(Vec3, Found)>,
}

impl Hearing {
    pub fn new(world: &World, ears: Point) -> Self {
        let mut hearing = Self::begin(ears);
        hearing.go_on(world, 1);
        hearing
    }

    /// One that's not of use until it's done.
    pub fn begin(ears: Point) -> Self {
        Self { ears: ears.raw(), places: Vec::new(), found: Vec::new() }
    }

    /// Whether it's still of use to ears that are here now, and weren't taken far away at once.
    pub fn is_near(&self, ears: Point) -> bool {
        ears.distance(self.ears) < MOVED
    }

    /// Do one of so many parts of it. Returns whether it's done.
    pub fn go_on(&mut self, world: &World, parts: usize) -> bool {
        let blocks = Lookup::new(&world.chunks);
        for i in (self.found.len()..RAYS).take(RAYS.div_ceil(parts)) {
            let way = spread(i);
            let found = self.follow(world, &blocks, i, way);
            self.found.push((way, found));
        }
        self.found.len() == RAYS
    }

    /// Follow a ray as it bounces.
    fn follow(&mut self, world: &World, blocks: &Lookup, ray: usize, left_ears: Vec3) -> Found {
        let mut found = Found::default();
        let is_heard_from = ray.is_multiple_of(HEARD_FROM);
        let (mut at, mut way) = (self.ears, left_ears);
        let (mut distance, mut loss) = (0.0, Loss::ZERO);
        if world.is_outdoors(cell(at)) {
            found.around = Some((0.0, Loss::ZERO));
        }
        for bounce in 0.. {
            let mut next = APART;
            let mut hit = None;
            for step in march(at, way, REACH - distance) {
                while next < step.enters {
                    let there = at + way * next;
                    let far = distance + next;
                    if is_heard_from {
                        self.places.push(Place {
                            at: there,
                            heading: way,
                            left_ears,
                            distance: far,
                            loss,
                            left: left(loss),
                        });
                    }
                    if found.around.is_none() && world.is_outdoors(cell(there)) {
                        found.around = Some((far, loss));
                    }
                    next += APART;
                }
                // Where nothing's loaded, it doesn't come back from.
                let Some(block) = blocks.at(step.pos) else { return found };
                let Some(stuff) = stuff(block) else { continue };
                if let Some(back) = stuff.bounce {
                    hit = Some((step, back));
                    break;
                }
                loss += stuff.through * (step.leaves - step.enters);
            }
            let Some((step, back)) = hit else {
                let is_out = found.around.is_some() && world.is_outdoors(cell(at + way * (REACH - distance)));
                if !is_out {
                    found.left = (loss * -2.0).exp();
                }
                return found;
            };
            // A bit before the wall.
            let there = at + way * (step.enters - 0.01).max(0.0);
            distance += step.enters;
            if bounce == 0 && found.around.is_none() {
                found.through = straight_out(world, blocks, at, way);
            }
            if found.around.is_none() && world.is_outdoors(step.front) {
                found.around = Some((distance, loss));
            }
            loss += back;
            // Its energy, which is what adds up.
            found.echo += step.enters * (loss * -2.0).exp();
            let normal = (step.front - step.pos).as_vec3();
            (at, way) = (there, scatter(way.reflect(normal), normal, ray, bounce));
            if loss.x > LOST || distance >= REACH {
                return found;
            }
            if is_heard_from {
                self.places.push(Place { at, heading: way, left_ears, distance, loss, left: left(loss) });
            }
        }
        found
    }

    /// The way that most of something gets here, if it's heard as far as `reach`. Nothing, if it can't be heard.
    pub fn way(&self, world: &World, from: Point, reach: f32) -> Option<Way> {
        let blocks = Lookup::new(&world.chunks);
        let from = surface(&blocks, from.near(Point::from(self.ears)));
        let straight = between(&blocks, self.ears, from, LOST).unwrap_or(Loss::INFINITY);
        let heard = |distance: f32, loss: Loss| fades(distance, reach) * left(loss);
        let mut best = (heard(from.distance(self.ears), straight), Way { from, left: (-straight).exp().into() });
        // Nothing's in its way.
        if straight.x < 0.1 {
            return Some(best.1);
        }
        for place in &self.places {
            let on = from - place.at;
            let distance = place.distance + on.length();
            // Most of them can't be louder even with nothing in the way, and are quickly passed over.
            if fades(distance, reach) * place.left <= best.0 {
                continue;
            }
            let loss = place.loss + turn(place.heading, on.normalize_or(place.heading));
            let most = heard(distance, loss);
            if most <= best.0 {
                continue;
            }
            // What loses more than that is less loud than the best.
            let spare = (most / best.0).ln().min(LOST);
            let Some(rest) = between(&blocks, place.at, from, spare) else { continue };
            let loss = loss + rest;
            let loud = heard(distance, loss);
            if loud > best.0 {
                let way = Way { from: self.ears + place.left_ears * distance, left: (-loss).exp().into() };
                best = (loud, way);
            }
        }
        (best.0 > (-LOST).exp()).then_some(best.1)
    }

    /// What's heard of something that's all over the open air: its low part, and its high one. Each place there is heard as
    /// far as `reach`.
    pub fn outside(&self, reach: f32) -> [Outside; 2] {
        let mut all = Vec2::ZERO;
        let mut from = [Vec3::ZERO; 2];
        for (way, found) in &self.found {
            let ways = [found.around, found.through].into_iter().flatten();
            let energy = ways.map(|(distance, loss)| fades(distance, reach).powi(2) * (loss * -2.0).exp());
            let energy = energy.sum::<Vec2>().min(Vec2::ONE) / RAYS as f32;
            all += energy;
            from[0] += *way * energy.x;
            from[1] += *way * energy.y;
        }
        [Outside { all: all.x, from: from[0] }, Outside { all: all.y, from: from[1] }]
    }

    /// How far sounds go on between walls until they're e times weaker, in blocks: their low part, and their high one.
    pub fn echo(&self) -> [f32; 2] {
        let sum = |of: fn(&Found) -> Vec2| self.found.iter().map(|(_, f)| of(f)).sum::<Vec2>() / RAYS as f32;
        // Rays end before all of that's gone. What's left goes on like that.
        (sum(|f| f.echo) / (1.0 - sum(|f| f.left)).max(Vec2::splat(0.05))).into()
    }
}

/// How much of a sound is left on average, 0 to 1.
fn left(loss: Loss) -> f32 {
    (-loss).exp().element_sum() / 2.0
}

fn cell(p: Vec3) -> IVec3 {
    p.floor().as_ivec3()
}

/// One of the ways that rays go out, evenly spread.
fn spread(i: usize) -> Vec3 {
    let y = 1.0 - (2 * i + 1) as f32 / RAYS as f32;
    let (sin, cos) = (i as f32 * 2.399_963).sin_cos();
    let flat = (1.0 - y * y).sqrt();
    Vec3::new(cos * flat, y, sin * flat)
}

/// Where a ray goes on from a wall that would mirror it that way, but is rough. It's the same each time, or what's heard would
/// waver.
fn scatter(mirrored: Vec3, normal: Vec3, ray: usize, bounce: i32) -> Vec3 {
    let random = |i: u32| hash01(0x5C47 + i, ray as i32, bounce) * 2.0 - 1.0;
    let way = mirrored + Vec3::new(random(0), random(1), random(2)) * ROUGH;
    // Never into it.
    (way + normal * (0.05 - way.dot(normal)).max(0.0)).normalize()
}

/// What's lost by turning from one way to another.
fn turn(from: Vec3, to: Vec3) -> Loss {
    TURN * (1.0 - from.dot(to)).max(0.0) / 2.0
}

/// Where something's heard from: in the topmost water, it's right over that. Else what's level with it would be in the way.
fn surface(blocks: &Lookup, at: Vec3) -> Vec3 {
    let p = cell(at);
    let is_wet = blocks.at(p).is_some_and(|b| b.is_water() || b.is_spring());
    let is_top = is_wet && blocks.at(p + IVec3::Y).is_some_and(|b| stuff(b).is_none());
    if is_top { at.with_y(p.y as f32 + 1.01) } else { at }
}

/// From where to where the trunk goes that a cell is in: none, if it's in none.
fn trunk_at(blocks: &Lookup, p: IVec3) -> Range<i32> {
    let is_log = |y: &i32| blocks.at(p.with_y(*y)).is_some_and(Block::is_upright_log);
    let below = (0..=p.y).rev().take_while(is_log).count() as i32;
    let above = (p.y..).take_while(is_log).count() as i32;
    p.y - (below - 1).max(0)..p.y + above
}

/// What's lost from one place straight to another. What's in the same block as either isn't in the way, and neither is the rest
/// of a trunk that something sounds in, like one that groans. Nothing, if more than `most` is lost.
fn between(blocks: &Lookup, from: Vec3, to: Vec3, most: f32) -> Option<Loss> {
    let by = to - from;
    let (length, last) = (by.length(), cell(to));
    let mut loss = Loss::ZERO;
    if length < 1e-3 {
        return Some(loss);
    }
    let way = by / length;
    let trunk = trunk_at(blocks, last);
    let is_its_trunk = |p: IVec3| (p.x, p.z) == (last.x, last.z) && trunk.contains(&p.y);
    for mut step in march(from, way, length).take_while(|step| step.pos != last) {
        if is_its_trunk(step.pos) {
            continue;
        }
        // What isn't loaded is unknown, not a wall.
        if let Some(stuff) = blocks.at(step.pos).and_then(stuff) {
            step.leaves = step.leaves.min(length);
            loss += stuff.lost(from, way, &step);
            if loss.x > most {
                return None;
            }
        }
    }
    Some(loss)
}

/// How far it is straight through walls to the open air, and what that loses, if anything is left.
fn straight_out(world: &World, blocks: &Lookup, from: Vec3, way: Vec3) -> Option<(f32, Loss)> {
    let mut loss = Loss::ZERO;
    for step in march(from, way, REACH) {
        match stuff(blocks.at(step.pos)?) {
            Some(stuff) => loss += stuff.lost(from, way, &step),
            None if loss != Loss::ZERO && world.is_outdoors(step.pos) => return Some((step.enters, loss)),
            None => {}
        }
        if loss.x > LOST {
            return None;
        }
    }
    None
}

impl World {
    /// Whether a cell is out in the open air: nothing's over it but leaves, nor over enough of what's around. At the bottom of
    /// a shaft or under a hole in a roof, it isn't, but by a wall or in the corner of two, it is.
    fn is_outdoors(&self, p: IVec3) -> bool {
        let around =
            || (-1..=1).flat_map(|x| (-1..=1).map(move |z| IVec3::new(x, 0, z))).filter(|by| *by != IVec3::ZERO);
        let clear = || around().filter(|&by| self.is_under_sky(p + by * WIDE)).take(CLEAR).count();
        self.is_under_sky(p) && clear() == CLEAR
    }

    fn is_under_sky(&self, p: IVec3) -> bool {
        let Some(chunk) = self.chunk(crate::ChunkPos::of_block(p.x, p.z)) else { return true };
        let (x, z) = crate::chunk::in_chunk(p.x, p.z);
        let above = chunk.under_sky(x, z).get(p.y.max(0) as usize..).unwrap_or_default();
        // Snow that lies on leaves is no more of a roof than they are.
        let mut on_leaves = false;
        above.iter().all(|&b| {
            on_leaves = b.is_leaves() || on_leaves && b == Block::Snow;
            on_leaves || stuff(b).is_none_or(|stuff| stuff.bounce.is_none() && !b.is_water())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made;

    /// Where the houses and caves of these tests are, high up in the air, and someone's ears in there.
    const MIDDLE: IVec3 = IVec3::new(0, made::GROUND + 12, 0);

    fn ears() -> Point {
        Point::from(MIDDLE.as_vec3() + 0.5)
    }

    /// A world with a box of a block around the middle. It's hollow this far to each side, and its walls are so thick.
    fn boxed(block: Block, hollow: i32, thick: i32) -> World {
        let mut world = made::world(1, 3);
        world.prepare(0, 0);
        let all = hollow + thick;
        for (x, y, z) in (-all..=all).flat_map(|x| (-all..=all).flat_map(move |y| (-all..=all).map(move |z| (x, y, z))))
        {
            let p = IVec3::new(x, y, z);
            world.set(MIDDLE + p, if p.abs().max_element() > hollow { block } else { Block::Air });
        }
        world
    }

    #[test]
    fn walls_make_sounds_quieter_and_duller() {
        let from = ears() + Vec3::X * 6.0;
        let left = |block| {
            let world = boxed(block, 2, 1);
            Hearing::new(&world, ears()).way(&world, from, 32.0).map_or([0.0; 2], |way| way.left)
        };
        let [air, wood, stone] = [Block::Air, Block::Planks, Block::Stone].map(left);
        assert_eq!(air, [1.0; 2]);
        for [low, high] in [wood, stone] {
            assert!(low < 0.5 && high < 0.5 * low, "{low} {high}");
        }
        assert!(stone[0] < 0.6 * wood[0], "{stone:?} {wood:?}");
        // And nothing gets through a lot of it.
        let world = boxed(Block::Stone, 2, 5);
        assert_eq!(Hearing::new(&world, ears()).way(&world, ears() + Vec3::X * 10.0, 32.0), None);
    }

    #[test]
    fn what_is_around_a_corner_is_heard_from_there() {
        // A tunnel goes along x, and then along z.
        let mut world = boxed(Block::Stone, 0, 9);
        for (i, y) in (0..=7).flat_map(|i| [0, 1].map(|y| (i, y))) {
            world.set(MIDDLE + IVec3::new(i, y, 0), Block::Air);
            world.set(MIDDLE + IVec3::new(7, y, i), Block::Air);
        }
        let from = ears() + Vec3::new(7.0, 0.0, 6.0);
        let way = Hearing::new(&world, ears()).way(&world, from, 32.0).expect("it's heard");
        let by = Point::from(way.from) - ears();
        assert!(by.normalize().x > 0.95, "{by}");
        assert!((9.0..16.0).contains(&by.length()), "as far as the way around: {by}");
        assert!(way.left[0] > 0.3 && way.left[1] < 0.7 * way.left[0], "{:?}", way.left);
    }

    #[test]
    fn storms_are_heard_from_where_it_is_open() {
        let outside = |world: &World| Hearing::new(world, ears()).outside(48.0);
        let mut world = made::world(1, 3);
        world.prepare(0, 0);
        for heard in outside(&world) {
            assert!(heard.all > 0.99 && heard.from.length() < 0.05, "{heard:?}");
        }
        let mut world = boxed(Block::Planks, 2, 1);
        let shut = outside(&world);
        assert!((0.02..0.25).contains(&shut[0].all) && shut[1].all < 0.3 * shut[0].all, "{shut:?}");
        world.set(MIDDLE + IVec3::X * 3, Block::Air);
        let open = outside(&world);
        assert!(open[1].all > 2.0 * shut[1].all, "{open:?} {shut:?}");
        assert!(open[1].from.x > 0.5 * open[1].all, "{open:?}");
        // Right under a hole in the roof, it's still a house, and at the bottom of a deep shaft, there's nearly none.
        let mut world = boxed(Block::Planks, 2, 1);
        world.set(MIDDLE + IVec3::Y * 3, Block::Air);
        let under_hole = outside(&world)[0].all;
        assert!(under_hole > shut[0].all && under_hole < 0.4, "{under_hole} {shut:?}");
        let mut world = boxed(Block::Stone, 1, 9);
        (2..=10).for_each(|y| world.set(MIDDLE + IVec3::Y * y, Block::Air));
        assert!(outside(&world)[0].all < 0.1);
        // By a wall outdoors, it's not quieter.
        let mut world = boxed(Block::Air, 5, 0);
        (-5..=5).for_each(|i| (-5..=5).for_each(|y| world.set(MIDDLE + IVec3::new(1, y, i), Block::Stone)));
        assert!(outside(&world)[0].all > 0.99);
        // Deep in rock, there's none.
        assert_eq!(outside(&boxed(Block::Stone, 2, 7))[0].all, 0.0);
    }

    #[test]
    fn snow_on_treetops_is_no_roof_but_snow_on_roofs_is() {
        let is_open = |under: Block| {
            let mut world = boxed(Block::Air, 5, 0);
            for (x, z) in (-5..=5).flat_map(|x| (-5..=5).map(move |z| (x, z))) {
                for (y, block) in [(3, under), (4, Block::Snow), (5, Block::Snow)] {
                    world.set(MIDDLE + IVec3::new(x, y, z), block);
                }
            }
            world.is_outdoors(MIDDLE)
        };
        assert!(is_open(Block::SpruceLeaves));
        assert!(!is_open(Block::Planks));
        assert!(!is_open(Block::Air), "as in a hole dug in the snow");
    }

    /// How something is heard that's 10 blocks away and so high, on or in a floor of a block that's as high as `MIDDLE`.
    fn over_floor(floor: Block, high: f32) -> Way {
        let mut world = boxed(Block::Air, 12, 0);
        for (x, z) in (-12..=12).flat_map(|x| (-3..=3).map(move |z| (x, z))) {
            world.set(MIDDLE + IVec3::new(x, 0, z), floor);
        }
        let ears = ears() + Vec3::Y * 1.62;
        let from = Point::from(MIDDLE.as_vec3() + Vec3::new(10.5, high, 0.5));
        Hearing::new(&world, ears).way(&world, from, 32.0).expect("it's heard")
    }

    #[test]
    fn a_floor_is_not_in_the_way_of_what_is_on_it() {
        for (floor, high) in [(Block::Slab, 0.5), (Block::IceLayer1, 0.13)] {
            assert_eq!(over_floor(floor, high).left, [1.0; 2], "{floor:?}");
        }
        // It is, of what's under it.
        assert!(over_floor(Block::TopSlab, 0.1).left[1] < 0.5);
    }

    #[test]
    fn rivers_are_heard_from_their_surface() {
        for water in [Block::Water, Block::ThinIce] {
            assert_eq!(over_floor(water, 0.5).left, [1.0; 2], "{water:?}");
        }
    }

    #[test]
    fn a_trunk_that_groans_is_not_in_its_own_way() {
        let left = |logs: i32, trunks: &[i32]| {
            let mut world = boxed(Block::Air, 12, 0);
            let foot = MIDDLE - IVec3::Y;
            for (x, y) in trunks.iter().flat_map(|x| (0..logs).map(move |y| (*x, y))) {
                world.set(foot + IVec3::new(x, y, 0), Block::SpruceLog);
            }
            // As in `tick_wind`.
            let from = Point::from(foot.as_vec3() + Vec3::new(3.5, logs as f32 / 2.0, 0.5));
            Hearing::new(&world, ears()).way(&world, from, 48.0).expect("it's heard").left
        };
        for logs in [10, 11] {
            assert_eq!(left(logs, &[3]), [1.0; 2], "{logs}");
        }
        assert!(left(10, &[2, 3])[1] < 0.9, "another trunk still is");
    }

    #[test]
    fn a_trunk_is_of_upright_logs_without_gaps() {
        let mut world = boxed(Block::Air, 6, 0);
        let mut put = |y: i32, block| world.set(MIDDLE + IVec3::Y * y, block);
        (0..=3).for_each(|y| put(y, Block::SpruceLog));
        // A floor of lying logs over it, and one more log after a gap below.
        put(4, Block::SpruceLog.turned(IVec3::X));
        put(-2, Block::SpruceLog);
        let trunk = |y| trunk_at(&Lookup::new(&world.chunks), MIDDLE + IVec3::Y * y);
        assert_eq!([0, 2, 3].map(trunk), [0, 0, 0].map(|_| MIDDLE.y..MIDDLE.y + 4));
        assert!(trunk(4).is_empty() && trunk(-1).is_empty());
    }

    #[test]
    fn only_the_part_of_a_ray_at_the_height_of_something_goes_through_it() {
        let low = |height, rises| within([0.0, 0.5], height, rises, [1.0, 2.0]);
        assert_eq!([low(0.2, 0.0), low(0.7, 0.0)], [1.0, 0.0]);
        // Down into it halfway, and up out of it.
        assert_eq!([low(1.25, -0.5), low(-0.25, 0.5)], [0.5, 0.5]);
    }

    #[test]
    fn big_caves_echo_and_houses_do_not() {
        let echo = |block, hollow| Hearing::new(&boxed(block, hollow, 1), ears()).echo()[0];
        let (cave, house, snow) = (echo(Block::Stone, 9), echo(Block::Planks, 2), echo(Block::PackedSnow, 9));
        assert!(cave > 50.0, "{cave}");
        assert!(house < 0.2 * cave && snow < 0.2 * cave, "{house} {snow} {cave}");
        let world = made::world(1, 3);
        assert!(Hearing::new(&world, ears()).echo()[0] < 0.1 * cave);
    }

    /// How long it takes: `cargo test -p taiga-sim --lib report_hearing -- --ignored --nocapture`.
    #[test]
    #[ignore = "it's a report"]
    fn report_hearing() {
        let time = |what: &str, work: &dyn Fn()| {
            let start = std::time::Instant::now();
            (0..100).for_each(|_| work());
            println!("{what}: {:.3} ms", start.elapsed().as_secs_f32() * 10.0);
        };
        let far = ears() + Vec3::new(9.0, 9.0, 13.0);
        let worlds = [(Block::Air, 2, 1), (Block::Planks, 2, 1), (Block::Stone, 9, 3)];
        for (block, hollow, thick) in worlds {
            let world = boxed(block, hollow, thick);
            let hearing = Hearing::new(&world, ears());
            println!("{} {hollow}: {} places", block.name(), hearing.places.len());
            time("  rays", &|| _ = Hearing::new(&world, ears()));
            time("  a sound", &|| _ = hearing.way(&world, far, 32.0));
        }
    }
}
