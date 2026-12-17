//! Caves: a few rooms in a rocky hillside, with a mouth to walk in by. Few of them go on into the `depths`.

use crate::Block;
use crate::dripstone;
use crate::generate::{self, ROCKY, TREE_CELL, WATER_LEVEL, ground};
use crate::hash::{HashMap, HashSet};
use crate::noise::{along, noise_over, place_hash, place_hash01};
use crate::torus;
use glam::{IVec2, IVec3, Vec2};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

/// Caves are kept apart by having at most one per square cell this wide.
pub(crate) const CELL: i32 = 128;
/// How far one reaches from its mouth, at most.
const REACH: i32 = 44;
/// How many places in a cell are looked at for one.
const TRIES: u32 = 96;
/// How much the hillside must rise over six blocks.
const STEEP: f32 = 6.0;
/// How far in the mouth's roof may be missing or thin, and how thick it is farther in.
const MOUTH: f32 = 5.5;
const ROOF: i32 = 2;
/// How far from the mouth the player must be able to walk, so that it's not up on a cliff.
const WAY_OUT: i32 = 14;
/// How far around it a sleeping bear needs the floor to be level.
const ROOMY: i32 = 1;
/// How far from the middle of the way to its first room there are no stalactites and stalagmites, in blocks: young dragons
/// live there.
const FREE: f32 = 3.0;

/// How likely fungi grow on a block of the floor, in the patches where they do and elsewhere.
const FUNGI: [f32; 2] = [0.16, 0.012];
/// How much of it those patches leave out, from -1 to 1.
const BARE: f32 = 0.2;

const AROUND: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

/// Part of the floor of a cave.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Floor {
    /// Where one stands on it.
    pub at: IVec3,
    /// Whether fungi grow there.
    pub fungi: bool,
}

/// What's hollow in a column.
#[derive(Clone, Copy, Debug)]
pub struct Hollow {
    /// The lowest and highest y of it.
    pub floor: i32,
    pub ceiling: i32,
    /// Whether there's no roof.
    pub open: bool,
}

pub struct Cave {
    /// Where to stand in front of it.
    pub mouth: IVec3,
    /// The middle of the floor of its first room, which is as high. It's a straight way there from the mouth.
    pub hall: IVec3,
    /// The middle of the room that's the farthest in.
    pub back: IVec3,
    /// By x and z.
    pub hollows: HashMap<(i32, i32), Hollow>,
}

impl Cave {
    /// The way in to where a bear sleeps: as far in as there's room to lie.
    pub(crate) fn den(&self) -> Option<Vec<IVec3>> {
        let fits =
            |a: &Hollow, b: &Hollow| (a.floor - b.floor).abs() <= 1 && a.floor.max(b.floor) < a.ceiling.min(b.ceiling);
        let start = (self.mouth.x, self.mouth.z);
        self.hollows.get(&start)?;
        let mut from = HashMap::from_iter([(start, start)]);
        let mut queue = VecDeque::from([start]);
        let mut bed = None;
        while let Some(p) = queue.pop_front() {
            let here = &self.hollows[&p];
            let mut roomy = (-ROOMY..=ROOMY).flat_map(|dx| (-ROOMY..=ROOMY).map(move |dz| (p.0 + dx, p.1 + dz)));
            let level = |q| self.hollows.get(&q).is_some_and(|h| h.floor == here.floor && !h.open);
            if roomy.all(level) {
                bed = Some(p);
            }
            for next in AROUND.map(|(dx, dz)| (p.0 + dx, p.1 + dz)) {
                if !from.contains_key(&next) && self.hollows.get(&next).is_some_and(|h| fits(here, h)) {
                    from.insert(next, p);
                    queue.push_back(next);
                }
            }
        }
        let mut p = bed?;
        let mut way = Vec::new();
        loop {
            way.push(IVec3::new(p.0, self.hollows[&p].floor, p.1));
            if p == start {
                break;
            }
            p = from[&p];
        }
        way.reverse();
        Some(way)
    }
}

impl Cave {
    /// How high a stalagmite stands in a column, and how far down a stalactite hangs, where there are any. Stalagmites are out
    /// of the way of what sleeps there and has to get in, and there's always a way around each: it's narrower here than in the
    /// halls of the `depths`, which have whole clusters.
    pub(crate) fn dripstone(&self, seed: u32) -> Vec<((i32, i32), Hollow, [i32; 2])> {
        let way: HashSet<_> = self.den().unwrap_or_default().iter().map(|p| (p.x, p.z)).collect();
        let around = |(x, z): (i32, i32)| {
            (-1..=1).flat_map(move |dx| (-1..=1).map(move |dz| (x + dx, z + dz))).filter(move |&at| at != (x, z))
        };
        let to_hall = [self.mouth, self.hall].map(|p| Vec2::new(p.x as f32, p.z as f32));
        let is_clear = |at: (i32, i32)| {
            let p = Vec2::new(at.0 as f32, at.1 as f32);
            p.distance(to_hall[0].lerp(to_hall[1], along(to_hall, p))) > FREE
        };
        let columns = self.hollows.iter().filter(|(at, hollow)| !hollow.open && is_clear(**at));
        let found = columns.map(|(&at, hollow)| {
            let drips = dripstone::drips(seed, at);
            let on_way = way.contains(&at) || around(at).any(|at| way.contains(&at));
            let stands = !on_way
                && around(at).all(|next| {
                    let level = |h: &Hollow| !h.open && (h.floor - hollow.floor).abs() <= 1;
                    self.hollows.get(&next).is_some_and(level) && dripstone::drips(seed, next) < drips
                });
            let room = hollow.ceiling + 1 - hollow.floor;
            (at, *hollow, dripstone::grown(seed, at, room, (stands, floor(seed, at.0, at.1).1), 3))
        });
        found.filter(|f| f.2 != [0; 2]).collect()
    }

    /// Its floor in a square, where it has a roof.
    pub(crate) fn floors(&self, seed: u32, x: i32, z: i32, width: i32) -> impl Iterator<Item = Floor> {
        let is_in = move |&(&(cx, cz), hollow): &(&(i32, i32), &Hollow)| {
            (x..x + width).contains(&cx) && (z..z + width).contains(&cz) && !hollow.open
        };
        let roofed = self.hollows.iter().filter(is_in);
        roofed.map(move |(&(x, z), h)| Floor { at: IVec3::new(x, h.floor, z), fungi: fungi(seed, x, z) })
    }

    /// The same one, as seen from elsewhere around the world.
    pub(crate) fn moved(&self, by: IVec2) -> Self {
        let hollows = self.hollows.iter().map(|(&(x, z), &hollow)| ((x + by.x, z + by.y), hollow)).collect();
        let by = IVec3::new(by.x, 0, by.y);
        Self { mouth: self.mouth + by, hall: self.hall + by, back: self.back + by, hollows }
    }
}

/// Part of a cave: between two points, which are the same for a room.
struct Part {
    ends: [Vec2; 2],
    floors: [i32; 2],
    radius: f32,
    height: f32,
}

impl Part {
    /// What's hollow in a column, if the part gets there.
    fn hollow(&self, seed: u32, x: i32, z: i32) -> Option<(i32, i32)> {
        let p = Vec2::new(x as f32, z as f32);
        let [a, b] = self.ends;
        let along = along([a, b], p);
        let is_room = a == b;
        let ragged = noise_over(seed ^ 0xCA5, p.x, p.y, 3.0) * if is_room { 1.0 } else { 0.3 };
        let out = p.distance(a.lerp(b, along)) / (self.radius + ragged);
        if out >= 1.0 {
            return None;
        }
        let floor = (self.floors[0] as f32 + (self.floors[1] - self.floors[0]) as f32 * along).round() as i32;
        let height = if is_room { (self.height * (1.0 - out * out).sqrt()).round().max(2.0) } else { self.height };
        Some((floor, floor + height as i32 - 1))
    }
}

/// The caves that may reach into a square, given its lowest corner and its width.
pub fn near(seed: u32, x: i32, z: i32, width: i32) -> Vec<Rc<Cave>> {
    const MOST_KEPT: usize = 1024;
    type Found = HashMap<(u32, i32, i32), Option<Rc<Cave>>>;
    thread_local! {
        static FOUND: RefCell<Found> = RefCell::default();
    }
    let cells = |v: i32| (v - REACH).div_euclid(CELL)..=(v + width + REACH).div_euclid(CELL);
    let mut caves = Vec::new();
    FOUND.with_borrow_mut(|found| {
        if found.len() > MOST_KEPT {
            found.clear();
        }
        for (cx, cz) in cells(x).flat_map(|cx| cells(z).map(move |cz| (cx, cz))) {
            caves.extend(found.entry((seed, cx, cz)).or_insert_with(|| find(seed, cx, cz).map(Rc::new)).clone());
        }
    });
    caves
}

/// The cave in a cell, if there is one.
pub(crate) fn find(seed: u32, cell_x: i32, cell_z: i32) -> Option<Cave> {
    let laps = torus::laps(cell_x * CELL, cell_z * CELL);
    if laps != IVec2::ZERO {
        return Some(find(seed, cell_x - laps.x / CELL, cell_z - laps.y / CELL)?.moved(laps));
    }
    (0..TRIES).find_map(|i| {
        let h = place_hash(seed ^ 0xCA7E ^ (i << 16), cell_x * CELL, cell_z * CELL);
        // Away from those in the cells around it.
        let width = (CELL - REACH) as u32;
        cave_at(seed, cell_x * CELL + (h % width) as i32, cell_z * CELL + (h / 1024 % width) as i32)
    })
}

/// A cave with its mouth here, if there's a good place for one.
fn cave_at(seed: u32, x: i32, z: i32) -> Option<Cave> {
    let y = ground(seed, x, z);
    if y - WATER_LEVEL <= ROCKY {
        return None;
    }
    // Into the hill, from its foot.
    let rise = |dx: i32, dz: i32| (ground(seed, x + dx, z + dz) - ground(seed, x - dx, z - dz)) as f32;
    let slope = Vec2::new(rise(3, 0), rise(0, 3));
    if slope.length() < STEEP {
        return None;
    }
    let inward = slope.normalize();
    let mouth = Vec2::new(x as f32, z as f32);
    let ahead = |distance: f32| {
        let p = (mouth + inward * distance).round().as_ivec2();
        ground(seed, p.x, p.y) - y
    };
    if ahead(MOUTH) < 5 || ahead(10.0) < 8 {
        return None;
    }
    // With a ledge in front of it, or gentler ground.
    if ahead(-3.0) < -3 || ahead(-6.0) < -7 {
        return None;
    }

    let floor = y + 1;
    let parts = parts(seed, mouth, inward, floor);
    let hollows = hollows(seed, &parts, mouth)?;
    let mouth_at = IVec3::new(x, floor, z);
    if trees_near(seed, mouth, inward) || !has_way_out(seed, mouth_at, &hollows) {
        return None;
    }
    let hall = parts[1].ends[0].floor().as_ivec2();
    let last = parts.last()?;
    let back = last.ends[1].round().as_ivec2();
    let (hall, back) = (IVec3::new(hall.x, floor, hall.y), IVec3::new(back.x, last.floors[1], back.y));
    Some(Cave { mouth: mouth_at, hall, back, hollows })
}

fn parts(seed: u32, mouth: Vec2, inward: Vec2, floor: i32) -> Vec<Part> {
    let random = |salt: u32| place_hash01(seed ^ 0xCA0 ^ (salt << 12), mouth.x as i32, mouth.y as i32);
    let room = |middle: Vec2, floor: i32, size: f32| Part {
        ends: [middle; 2],
        floors: [floor; 2],
        radius: 3.0 + size * 1.5,
        height: 3.5 + size * 2.0,
    };
    let tunnel = |ends: [Vec2; 2], floors: [i32; 2], radius: f32, height: f32| Part { ends, floors, radius, height };
    let turned = |angle: f32| Vec2::from_angle(angle).rotate(inward);
    let step = |salt: u32| (random(salt) * 3.0) as i32 - 1;

    // A hall, a room to one side of it, and maybe one more, to the other side or farther in.
    let hall = mouth + turned(random(1) * 0.6 - 0.3) * (10.0 + random(2) * 3.0);
    let side = if random(3) < 0.5 { 1.0 } else { -1.0 };
    let second = hall + turned(side * (0.5 + random(4) * 0.5)) * (10.0 + random(5) * 2.0);
    let second_floor = floor + step(6);
    let mut parts = vec![
        // High enough to get in over the snow.
        tunnel([mouth, hall], [floor; 2], 2.2, 4.0),
        room(hall, floor, random(7)),
        tunnel([hall, second], [floor, second_floor], 1.4, 3.0),
        room(second, second_floor, random(8)),
    ];
    let (from, from_floor, turn) = match random(9) {
        r if r < 0.35 => (hall, floor, -side * (0.7 + random(10) * 0.4)),
        r if r < 0.7 => (second, second_floor, side * (random(10) * 0.6 - 0.5)),
        _ => return parts,
    };
    let third = from + turned(turn) * (9.0 + random(11) * 2.0);
    let third_floor = from_floor + step(12);
    parts.push(tunnel([from, third], [from_floor, third_floor], 1.4, 3.0));
    parts.push(room(third, third_floor, random(13) * 0.6));
    parts
}

/// What's hollow, if the hill is high enough for it.
fn hollows(seed: u32, parts: &[Part], mouth: Vec2) -> Option<HashMap<(i32, i32), Hollow>> {
    let mut hollows: HashMap<(i32, i32), Hollow> = HashMap::default();
    for part in parts {
        let reach = Vec2::splat(part.radius + 1.0);
        let low = (part.ends[0].min(part.ends[1]) - reach).floor().as_ivec2();
        let high = (part.ends[0].max(part.ends[1]) + reach).ceil().as_ivec2();
        for (x, z) in (low.x..=high.x).flat_map(|x| (low.y..=high.y).map(move |z| (x, z))) {
            if let Some((floor, ceiling)) = part.hollow(seed, x, z) {
                let hollow = hollows.entry((x, z)).or_insert(Hollow { floor, ceiling, open: false });
                hollow.floor = hollow.floor.min(floor);
                hollow.ceiling = hollow.ceiling.max(ceiling);
            }
        }
    }
    for (&(x, z), hollow) in &mut hollows {
        let top = ground(seed, x, z);
        let at_mouth = mouth.distance(Vec2::new(x as f32, z as f32)) < MOUTH;
        hollow.open = top <= hollow.ceiling;
        if generate::under_bridge(seed, x, z).is_some() {
            return None;
        }
        let wet = |x: i32, z: i32| generate::is_wet(seed, x, z);
        if wet(x, z) || AROUND.iter().any(|(dx, dz)| wet(x + dx, z + dz)) {
            return None;
        }
        let fine = if at_mouth {
            !hollow.open || top < hollow.floor || generate::top(seed, x, z).1 == Block::Stone
        } else {
            let walled = || AROUND.iter().all(|(dx, dz)| ground(seed, x + dx, z + dz) >= hollow.ceiling);
            top >= hollow.ceiling + ROOF && walled()
        };
        if !fine {
            return None;
        }
    }
    // A hole in the ground isn't a mouth.
    let roofed_rock = hollows.iter().any(|(&(x, z), h)| {
        let near = mouth.distance(Vec2::new(x as f32, z as f32)) < MOUTH;
        near && !h.open && generate::top(seed, x, z).1 == Block::Stone
    });
    roofed_rock.then_some(hollows)
}

/// Whether trees would be in the mouth, or their branches.
fn trees_near(seed: u32, mouth: Vec2, inward: Vec2) -> bool {
    let cells = |v: f32| (v as i32 - 8).div_euclid(TREE_CELL)..=(v as i32 + 8).div_euclid(TREE_CELL);
    cells(mouth.x).flat_map(|x| cells(mouth.y).map(move |z| (x, z))).any(|(cell_x, cell_z)| {
        generate::tree(seed, cell_x, cell_z).is_some_and(|tree| {
            let to = Vec2::new(tree.x as f32, tree.z as f32) - mouth;
            let along = to.dot(inward).clamp(-2.0, 4.0);
            to.distance(inward * along) < 5.0
        })
    })
}

/// Whether one can walk away from the mouth, and back.
fn has_way_out(seed: u32, mouth: IVec3, hollows: &HashMap<(i32, i32), Hollow>) -> bool {
    let mut seen = HashSet::from_iter([(mouth.x, mouth.z)]);
    let mut queue = VecDeque::from([(mouth.x, mouth.z, mouth.y - 1)]);
    while let Some((x, z, y)) = queue.pop_front() {
        if (x - mouth.x).abs().max((z - mouth.z).abs()) >= WAY_OUT {
            return true;
        }
        for (x, z) in AROUND.map(|(dx, dz)| (x + dx, z + dz)) {
            let next = match hollows.get(&(x, z)) {
                Some(hollow) if hollow.open => ground(seed, x, z).min(hollow.floor - 1),
                Some(_) => continue,
                None => ground(seed, x, z),
            };
            if (next - y).abs() <= 1 && seen.insert((x, z)) {
                queue.push_back((x, z, next));
            }
        }
    }
    false
}

/// What the floor of a cave is made of, and what lies on it.
pub(crate) fn floor(seed: u32, x: i32, z: i32) -> (Block, Option<Block>) {
    let gravel = noise_over(seed ^ 0xCAF, x as f32, z as f32, 5.0) > 0.15;
    let chance = if gravel { 0.1 } else { 0.03 };
    let pebbles = place_hash01(seed ^ 0xCAB, x, z) < chance;
    let lying = if fungi(seed, x, z) { Some(Block::CaveFungus) } else { pebbles.then_some(Block::Pebbles) };
    (if gravel { Block::Gravel } else { Block::Stone }, lying)
}

/// Whether fungi grow in a column, in patches.
fn fungi(seed: u32, x: i32, z: i32) -> bool {
    let in_patch = noise_over(seed ^ 0xF06, x as f32, z as f32, 7.0) > BARE;
    place_hash01(seed ^ 0xF07, x, z) < FUNGI[usize::from(!in_patch)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn some_fungi_grow_on_floors_in_patches() {
        let all: Vec<_> = (0..200).flat_map(|x| (0..200).map(move |z| (x, z))).collect();
        let grow: Vec<_> = all.iter().filter(|(x, z)| fungi(1, *x, *z)).collect();
        let share = grow.len() as f32 / all.len() as f32;
        assert!((0.02..0.1).contains(&share), "{share}");
        let beside = grow.iter().filter(|(x, z)| AROUND.iter().any(|(dx, dz)| fungi(1, x + dx, z + dz))).count();
        assert!(beside as f32 / grow.len() as f32 > 5.0 * share, "{beside} of {}", grow.len());
    }

    /// The columns that one can walk to from the mouth.
    fn walked(cave: &Cave, hollows: &HashMap<(i32, i32), Hollow>) -> HashSet<(i32, i32)> {
        let start = (cave.mouth.x, cave.mouth.z);
        let mut seen = HashSet::from_iter([start]);
        let mut queue = VecDeque::from([start]);
        while let Some(p) = queue.pop_front() {
            let here = hollows[&p];
            for next in AROUND.map(|(dx, dz)| (p.0 + dx, p.1 + dz)) {
                let fits = |h: &Hollow| {
                    (h.floor - here.floor).abs() <= 1 && h.floor.max(here.floor) < h.ceiling.min(here.ceiling)
                };
                if hollows.get(&next).is_some_and(fits) && seen.insert(next) {
                    queue.push_back(next);
                }
            }
        }
        seen
    }

    #[test]
    fn one_can_walk_around_dripstone_to_everywhere_in_a_cave() {
        let mut found = 0;
        for cave in near(1, -600, -600, 1200) {
            let mut left = cave.hollows.clone();
            let mut taken = HashSet::default();
            for (at, hollow, [up, down]) in cave.dripstone(1) {
                if up > 0 {
                    left.remove(&at);
                    taken.insert(at);
                } else {
                    left.insert(at, Hollow { ceiling: hollow.ceiling - down, ..hollow });
                }
            }
            found += taken.len();
            let before = walked(&cave, &cave.hollows);
            let after = walked(&cave, &left);
            let cut_off: Vec<_> = before.iter().filter(|at| !taken.contains(at) && !after.contains(at)).collect();
            assert!(cut_off.is_empty(), "{}: {cut_off:?}", cave.mouth);
        }
        assert!(found > 5, "{found}");
    }
}
