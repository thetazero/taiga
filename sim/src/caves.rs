//! Caves: a few rooms in a rocky hillside, with a mouth to walk in by. Few of them go on into the `depths`.

use crate::Block;
use crate::dark::{self, Span};
use crate::generate::{self, ROCKY, TREE_CELL, WATER_LEVEL, ground};
use crate::hash::{HashMap, HashSet};
use crate::noise::{along, noise_in, noise_over, place_hash, place_hash01, smoothstep};
use crate::{rock, stress, torus};
use glam::{IVec2, IVec3, Vec2, Vec3};
use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::f32::consts::{PI, TAU};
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
/// How far from the middle of a room the floor is level, so that one can lie there.
const LEVEL: f32 = 1.6;
/// How much farther in or out than usual walls are at most, in rooms, in blocks. Then how much farther in and how much
/// farther out in tunnels.
const RAGGED: f32 = 2.2;
const WORN: [f32; 2] = [1.5, 1.3];
/// How much higher or lower than usual ceilings are.
const UNEVEN: f32 = 0.35;
/// How high the floor rises by the walls of rooms, on average, in blocks.
const RISES: f32 = 1.9;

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
    /// Whether it's too far in for daylight.
    pub dark: bool,
}

impl Hollow {
    /// Whether one can walk from here to a column beside it, and back.
    fn leads_to(&self, other: &Self) -> bool {
        let low = self.floor.max(other.floor);
        (self.floor - other.floor).abs() <= 1 && low < self.ceiling.min(other.ceiling)
    }

    /// Whether light gets from here to a column beside it.
    fn lights(&self, other: &Self) -> bool {
        self.floor <= other.ceiling && other.floor <= self.ceiling
    }
}

/// Find out how far daylight gets in, from the mouth and wherever there's no roof.
pub(crate) fn find_dark(hollows: &mut HashMap<(i32, i32), Hollow>, mouth: (i32, i32)) {
    let mut next: Vec<_> = hollows.iter().filter(|(at, h)| h.open || **at == mouth).map(|(at, _)| *at).collect();
    let mut lit: HashSet<_> = next.iter().copied().collect();
    for _ in 0..dark::LIT {
        let mut on = Vec::new();
        for at in next {
            for to in AROUND.map(|(dx, dz)| (at.0 + dx, at.1 + dz)) {
                if hollows.get(&to).is_some_and(|there| hollows[&at].lights(there)) && lit.insert(to) {
                    on.push(to);
                }
            }
        }
        next = on;
    }
    hollows.iter_mut().for_each(|(at, h)| h.dark = !lit.contains(at));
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
                if !from.contains_key(&next) && self.hollows.get(&next).is_some_and(|h| here.leads_to(h)) {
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
    /// Its floor in a square, where it has a roof.
    pub(crate) fn floors(&self, seed: u32, x: i32, z: i32, width: i32) -> impl Iterator<Item = Floor> {
        let is_in = move |&(&(cx, cz), hollow): &(&(i32, i32), &Hollow)| {
            (x..x + width).contains(&cx) && (z..z + width).contains(&cz) && !hollow.open
        };
        let roofed = self.hollows.iter().filter(is_in);
        roofed.map(move |(&(x, z), h)| {
            let at = IVec3::new(x, h.floor, z);
            Floor { at, fungi: h.dark && dark::bears_fungus(seed, at) }
        })
    }

    /// What's dark of it, by column.
    pub(crate) fn dark(&self) -> impl Iterator<Item = ((i32, i32), Span)> {
        self.hollows.iter().filter(|(_, h)| h.dark).map(|(&at, h)| {
            let is_lit = |to: &Hollow| !to.dark && to.lights(h);
            let mouth = AROUND.iter().any(|(dx, dz)| self.hollows.get(&(at.0 + dx, at.1 + dz)).is_some_and(is_lit));
            (at, Span::of(at, [h.floor, h.ceiling], mouth))
        })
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
    /// The round ones that a room is made of: their middles, and how wide they are.
    lobes: Vec<(Vec2, f32)>,
}

impl Part {
    /// A room around a point, which isn't round itself, as `random` has it.
    fn room(middle: Vec2, floor: i32, radius: f32, height: f32, random: impl Fn(u32) -> f32) -> Self {
        let turn = random(0) * TAU;
        let lobe = |i: u32| {
            let off = Vec2::from_angle(turn + PI * (i as f32 + 0.6 * random(i + 1))) * (0.45 + 0.3 * random(i + 3));
            (middle + off * radius, radius * (0.5 + 0.3 * random(i + 5)))
        };
        let lobes = vec![(middle, radius * 0.8), lobe(0), lobe(1)];
        Self { ends: [middle; 2], floors: [floor; 2], radius, height, lobes }
    }

    fn tunnel(ends: [Vec2; 2], floors: [i32; 2], radius: f32, height: f32) -> Self {
        Self { ends, floors, radius, height, lobes: Vec::new() }
    }

    /// How far from its middle it gets at most, in blocks.
    fn reach(&self) -> f32 {
        let lobes = self.lobes.iter().map(|(at, wide)| at.distance(self.ends[0]) + wide);
        lobes.fold(self.radius, f32::max) + RAGGED
    }

    /// How far from its middle it's always hollow, so that there's room to walk, and to lie.
    fn kept(&self) -> f32 {
        if self.lobes.is_empty() { self.radius - WORN[0] } else { LEVEL }
    }

    /// What's hollow in a column, if the part gets there.
    fn hollow(&self, seed: u32, x: i32, z: i32) -> Option<(i32, i32)> {
        let p = Vec2::new(x as f32, z as f32);
        let along = along(self.ends, p);
        let from_middle = p.distance(self.ends[0].lerp(self.ends[1], along));
        let level = (self.floors[0] as f32 + (self.floors[1] - self.floors[0]) as f32 * along).round();
        let is_room = !self.lobes.is_empty();
        let kept = self.kept();
        if from_middle > self.reach() {
            return None;
        }
        let rock = rock::Column::new(seed, x, z);
        let high = self.height * (1.0 + UNEVEN * noise_over(seed ^ 0xCA6, p.x, p.y, 6.0));
        // How far up and down it's open, where its walls are so many blocks farther out.
        let open = |ragged: f32| {
            if !is_room {
                let out = from_middle / (self.radius + ragged.clamp(-WORN[0], WORN[1]));
                return (level + (out * out).min(1.0), level + 1.2 * high * arch(out));
            }
            let out = self.lobes.iter().map(|(at, wide)| p.distance(*at) / (wide + ragged)).fold(f32::MAX, f32::min);
            // What came down lies by the walls.
            let heap = (1.0 + noise_over(seed ^ 0xCA8, p.x, p.y, 4.0)) * RISES;
            let floor = level + heap * smoothstep(0.45, 1.1, out) * f32::from(from_middle > LEVEL);
            (floor, level + 1.1 * high * arch(out))
        };
        let is_open = |y: i32| {
            let at = Vec3::new(p.x, y as f32, p.y);
            let ragged = 3.4 * noise_in(seed ^ 0xCA5, at / Vec3::new(5.0, 4.0, 5.0)) - 0.6 * rock::hardness(&rock, y);
            let (floor, ceiling) = open(ragged.clamp(-RAGGED, RAGGED));
            (floor.round() as i32..ceiling.round() as i32).contains(&y)
        };
        let floor = level as i32;
        let whole = (from_middle <= kept).then(|| (floor, floor + self.height as i32 - 1));
        // Up from the lowest of it. There's only that in a column: nothing's over a ledge.
        let most = floor + (self.height * (1.0 + UNEVEN)).ceil() as i32;
        let worn = (floor..=most).find(|&y| is_open(y));
        let worn = worn.map(|low| (low, (low..=most).take_while(|&y| is_open(y)).last().unwrap_or(low)));
        match (whole, worn.filter(|(low, high)| high > low)) {
            (Some(a), Some(b)) => Some((a.0, if b.0 == a.0 { a.1.max(b.1) } else { a.1 })),
            (a, b) => a.or(b),
        }
    }
}

/// How high an arch is so far out, from 1 in the middle to 0 at 1.
fn arch(out: f32) -> f32 {
    (1.0 - out.powf(1.8)).max(0.0).powf(0.7)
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
    let room = |middle: Vec2, floor: i32, size: f32| {
        let at = middle.as_ivec2();
        let of_room = |salt: u32| place_hash01(seed ^ 0xCA9 ^ (salt << 12), at.x, at.y);
        Part::room(middle, floor, 3.4 + size * 2.4, 3.5 + size * 3.0, of_room)
    };
    let turned = |angle: f32| Vec2::from_angle(angle).rotate(inward);
    let step = |salt: u32| (random(salt) * 3.0) as i32 - 1;

    // A hall, a room to one side of it, and maybe one more, to the other side or farther in.
    let hall = mouth + turned(random(1) * 0.6 - 0.3) * (10.0 + random(2) * 3.0);
    let side = if random(3) < 0.5 { 1.0 } else { -1.0 };
    let second = hall + turned(side * (0.5 + random(4) * 0.5)) * (10.0 + random(5) * 2.0);
    let second_floor = floor + step(6);
    let mut parts = vec![
        // High enough to get in over the snow.
        Part::tunnel([mouth, hall], [floor; 2], 3.0, 4.0),
        room(hall, floor, random(7)),
        Part::tunnel([hall, second], [floor, second_floor], 2.2, 3.0),
        room(second, second_floor, random(8)),
    ];
    let (from, from_floor, turn) = match random(9) {
        r if r < 0.35 => (hall, floor, -side * (0.7 + random(10) * 0.4)),
        r if r < 0.7 => (second, second_floor, side * (random(10) * 0.6 - 0.5)),
        _ => return parts,
    };
    let third = from + turned(turn) * (9.0 + random(11) * 2.0);
    let third_floor = from_floor + step(12);
    parts.push(Part::tunnel([from, third], [from_floor, third_floor], 2.2, 3.0));
    parts.push(room(third, third_floor, random(13) * 0.6));
    parts
}

/// What's hollow, if the hill is high enough for it.
fn hollows(seed: u32, parts: &[Part], mouth: Vec2) -> Option<HashMap<(i32, i32), Hollow>> {
    // Most hills aren't, which is seen in the middle of each part already.
    let is_covered = |part: &Part| {
        let at = part.ends[1].round().as_ivec2();
        ground(seed, at.x, at.y) >= part.floors[1] + part.height as i32 - 1 + ROOF
    };
    if !parts.iter().all(is_covered) {
        return None;
    }
    // Carving takes much longer than seeing that it'd be in soil.
    if !is_in_rock(seed, &parts[0], mouth) {
        return None;
    }
    let mut hollows: HashMap<(i32, i32), Hollow> = HashMap::default();
    for part in parts {
        let reach = Vec2::splat(part.reach());
        let low = (part.ends[0].min(part.ends[1]) - reach).floor().as_ivec2();
        let high = (part.ends[0].max(part.ends[1]) + reach).ceil().as_ivec2();
        for (x, z) in (low.x..=high.x).flat_map(|x| (low.y..=high.y).map(move |z| (x, z))) {
            if let Some((floor, ceiling)) = part.hollow(seed, x, z) {
                let hollow = hollows.entry((x, z)).or_insert(Hollow { floor, ceiling, open: false, dark: false });
                hollow.floor = hollow.floor.min(floor);
                hollow.ceiling = hollow.ceiling.max(ceiling);
            }
        }
    }
    keep_reached(&mut hollows, (mouth.x as i32, mouth.y as i32));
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
    // There's nothing to hold on to out in the open.
    let high = hollows.values().map(|h| h.ceiling).max()? + 1;
    let columns =
        hollows.keys().flat_map(|&(x, z)| AROUND.map(|(dx, dz)| (x + dx, z + dz)).into_iter().chain([(x, z)]));
    let outside = columns.collect::<HashSet<_>>().into_iter().map(|at| (at, [ground(seed, at.0, at.1) + 1, high]));
    let spans: Vec<_> = hollows.iter().map(|(&at, h)| (at, [h.floor, h.ceiling])).chain(outside).collect();
    for (at, y) in loose(spans.into_iter()) {
        if let Some(h) = hollows.get_mut(&at).filter(|h| h.ceiling == y - 1) {
            (h.ceiling, h.open) = (y, h.open || ground(seed, at.0, at.1) <= y);
        }
    }
    // A hole in the ground isn't a mouth.
    let roofed_rock = hollows.iter().any(|(&(x, z), h)| {
        let near = mouth.distance(Vec2::new(x as f32, z as f32)) < MOUTH;
        near && !h.open && generate::top(seed, x, z).1 == Block::Stone
    });
    find_dark(&mut hollows, (mouth.x as i32, mouth.y as i32));
    roofed_rock.then_some(hollows)
}

/// Whether there's rock wherever the middle of the way in, which is always hollow, comes out of the ground.
fn is_in_rock(seed: u32, way_in: &Part, mouth: Vec2) -> bool {
    let (near, middle) = (MOUTH.ceil() as i32, mouth.as_ivec2());
    let columns = (-near..=near).flat_map(|dx| (-near..=near).map(move |dz| middle + IVec2::new(dx, dz)));
    let is_hollow = |p: &IVec2| {
        let p = p.as_vec2();
        let off = p.distance(way_in.ends[0].lerp(way_in.ends[1], along(way_in.ends, p)));
        off <= way_in.kept() && mouth.distance(p) < MOUTH
    };
    let mut hollow = columns.filter(is_hollow);
    let floor = way_in.floors[0];
    hollow.all(|p| {
        let is_open = (floor..floor + way_in.height as i32).contains(&ground(seed, p.x, p.y));
        !is_open || generate::top(seed, p.x, p.y).1 == Block::Stone
    })
}

/// Leave rock in all the columns that one can't walk to from here.
fn keep_reached(hollows: &mut HashMap<(i32, i32), Hollow>, from: (i32, i32)) {
    let mut seen = HashSet::from_iter([from]);
    let mut next = vec![from];
    while let Some(p) = next.pop() {
        let Some(&here) = hollows.get(&p) else { continue };
        for to in AROUND.map(|(dx, dz)| (p.0 + dx, p.1 + dz)) {
            if hollows.get(&to).is_some_and(|h| here.leads_to(h)) && seen.insert(to) {
                next.push(to);
            }
        }
    }
    hollows.retain(|at, _| seen.contains(at));
}

/// The rock that would fall from over what's hollow, by the lowest and highest y of that: what's too far from rock that has
/// something under it. The lowest is first.
pub(crate) fn loose(hollow: impl Iterator<Item = ((i32, i32), [i32; 2])>) -> Vec<((i32, i32), i32)> {
    let mut layers: BTreeMap<i32, HashSet<(i32, i32)>> = BTreeMap::new();
    for (at, [low, high]) in hollow {
        (low..=high).for_each(|y| _ = layers.entry(y).or_default().insert(at));
    }
    let (Some((&low, _)), Some((&high, _))) = (layers.first_key_value(), layers.last_key_value()) else {
        return Vec::new();
    };
    let mut loose = Vec::new();
    let mut under = HashSet::default();
    for y in low..=high + 1 {
        let mut here = layers.remove(&y).unwrap_or_default();
        let falls = too_far(&under, &here);
        here.extend(&falls);
        loose.extend(falls.into_iter().map(|at| (at, y)));
        under = here;
    }
    loose
}

/// The columns where rock in a layer would fall, by where that and the layer under it are hollow.
fn too_far(under: &HashSet<(i32, i32)>, here: &HashSet<(i32, i32)>) -> Vec<(i32, i32)> {
    let mut hanging: Vec<_> = under.difference(here).copied().collect();
    let mut held: HashSet<_> = HashSet::default();
    for step in 0..stress::REACH {
        let is_held = |at: &(i32, i32)| {
            let mut beside = AROUND.iter().map(|(dx, dz)| (at.0 + dx, at.1 + dz));
            beside.any(|at| if step == 0 { !under.contains(&at) && !here.contains(&at) } else { held.contains(&at) })
        };
        let (next, rest): (Vec<_>, Vec<_>) = hanging.into_iter().partition(is_held);
        (hanging, held) = (rest, next.into_iter().collect());
    }
    hanging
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

/// What the floor of a cave is made of, and what lies on it, but for fungi: see `dark`. In some, it's mostly mud.
pub(crate) fn floor(seed: u32, x: i32, z: i32, muddy: bool) -> (Block, Option<Block>) {
    if muddy {
        let mud = noise_over(seed ^ 0xCAF, x as f32, z as f32, 9.0) > -0.2;
        return (if mud { Block::Mud } else { Block::Stone }, None);
    }
    let gravel = noise_over(seed ^ 0xCAF, x as f32, z as f32, 5.0) > 0.15;
    let chance = if gravel { 0.1 } else { 0.03 };
    let pebbles = place_hash01(seed ^ 0xCAB, x, z) < chance;
    (if gravel { Block::Gravel } else { Block::Stone }, pebbles.then_some(Block::Pebbles))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_would_fall_is_only_what_is_far_from_walls_or_hangs() {
        let square = |wide: i32| (0..wide).flat_map(|x| (0..wide).map(move |z| (x, z))).collect::<HashSet<_>>();
        let none = HashSet::default();
        let reach = stress::REACH;
        assert!(too_far(&square(2 * reach), &none).is_empty());
        assert_eq!(too_far(&square(2 * reach + 1), &none), [(reach, reach)]);
        // A bump in the ceiling.
        let around: HashSet<_> = square(3).into_iter().filter(|&at| at != (1, 1)).collect();
        assert_eq!(too_far(&square(3), &around), [(1, 1)]);
    }

    #[test]
    fn a_bump_in_a_ceiling_is_loose_with_all_of_it_that_hangs() {
        // Two high, over the middle of a room, with a layer that's as low beside it only further up.
        let room = (0..3).flat_map(|x| (0..3).map(move |z| (x, z)));
        let spans = room.map(|at| (at, [0, if at == (1, 1) { 2 } else { 4 }]));
        assert_eq!(loose(spans), [((1, 1), 3), ((1, 1), 4)]);
    }

    #[test]
    fn rooms_are_level_in_the_middle_and_uneven_by_the_walls() {
        let columns = || (-12..=12).flat_map(|x| (-12..=12).map(move |z| (x, z)));
        let (mut floors, mut ceilings) = (0, 0);
        for seed in 0..20 {
            let room = Part::room(Vec2::ZERO, 60, 5.0, 5.0, |i| place_hash01(seed, i as i32, 0));
            let of = |(x, z): (i32, i32)| room.hollow(seed, x, z);
            let around = (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z)));
            assert!(around.filter_map(of).filter(|h| h.0 == 60 && h.1 > 62).count() == 9, "one can lie there");
            let all: Vec<_> = columns().filter_map(of).collect();
            let distinct = |of: fn(&(i32, i32)) -> i32| all.iter().map(of).collect::<HashSet<_>>().len();
            floors += distinct(|h| h.0);
            ceilings += distinct(|h| h.1);
        }
        assert!(floors >= 20 * 2 && ceilings >= 20 * 3, "they're boxes: {floors}, {ceilings}");
    }

    #[test]
    fn what_one_cannot_walk_to_is_left_out() {
        let of = |floor: i32| Hollow { floor, ceiling: floor + 3, open: false, dark: false };
        let mut hollows = HashMap::from_iter([((0, 0), of(5)), ((1, 0), of(6)), ((2, 0), of(8)), ((5, 0), of(5))]);
        keep_reached(&mut hollows, (0, 0));
        assert!(hollows.len() == 2 && hollows.contains_key(&(1, 0)));
    }

    #[test]
    fn some_fungi_grow_on_floors_in_patches() {
        let all: Vec<_> = (0..200).flat_map(|x| (0..200).map(move |z| (x, z))).collect();
        let grow: Vec<_> = all.iter().filter(|(x, z)| fungi(1, *x, *z)).collect();
        let share = grow.len() as f32 / all.len() as f32;
        assert!((0.005..0.03).contains(&share), "{share}");
        let beside = grow.iter().filter(|(x, z)| AROUND.iter().any(|(dx, dz)| fungi(1, x + dx, z + dz))).count();
        assert!(beside as f32 / grow.len() as f32 > 5.0 * share, "{beside} of {}", grow.len());
    }
}
