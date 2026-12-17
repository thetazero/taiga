//! Deep cave systems: a few caves in hillsides go on from the room at the back. A passage winds down from there, almost to
//! the bottom of the world, to a tangle of galleries, halls and shafts. Walking through one shows far more rock than digging
//! does in the same time.
//!
//! All of it is under so much rock that nothing gets in from above, and everything but a few shafts can be walked.

use crate::animals::Random;
use crate::areas::{self, Area};
use crate::cave_water::{self, CaveWater, Wet};
use crate::caves::{self, Cave};
use crate::chunk::{Chunk, ChunkPos, SIZE, all_columns};
use crate::dripstone;
use crate::generate::{ground, under_bridge};
use crate::hash::{HashMap, HashSet};
use crate::noise::{mix, noise_in, noise_over, place_hash, place_hash01, smoothstep};
use crate::rock;
use crate::torus;
use crate::{Block, Flat, Point};
use glam::{IVec2, IVec3, Vec2, Vec3, Vec3Swizzles};
use std::collections::VecDeque;
use std::f32::consts::{PI, TAU};
use std::sync::{Arc, Mutex, OnceLock};

/// How many of the cells that caves are in would have one that goes on, if there were a cave in each.
const RARE: f32 = 0.04;
/// How far one reaches from the mouth, at most.
const REACH: i32 = 200;
/// The lowest floor there is, and the highest of the galleries. What's over that is the way down.
const LOWEST: i32 = 7;
const GALLERIES: i32 = 38;
/// How many places in the galleries passages lead to, and how many there are at least, or it isn't worth the way.
const PLACES: usize = 90;
const FEWEST: usize = 45;
/// How often to try to add one.
const TRIES: usize = 1500;
/// How many passages there are besides, at most, so that some go around in circles.
const LOOPS: usize = 30;
/// And how many shafts.
const SHAFTS: usize = 6;
/// How many blocks farther out walls are than they'd be if they were even, at most.
const RAGGED: f32 = 3.2;
/// The same for nearly all of them. There's enough rock around what's hollow for the rest.
const USUAL: f32 = 1.2;
/// How many of the passages between galleries are so tight that one only just gets through.
const SQUEEZES: f32 = 0.2;
/// How steep passages are at most: how far down for each block along.
const STEEP: f32 = 0.45;
/// How much rock there is over it, at least: next to the cave that it starts in, and everywhere else.
const ROOF: [i32; 2] = [3, 12];
/// How far from that cave it may still be as thin, in blocks.
const BY_CAVE: f32 = 24.0;
/// How much there is between passages that don't meet, in blocks.
const APART: i32 = 4;
/// The same for those over each other. Nothing is over rooms, or under them.
const OVER: i32 = 11;
/// How much of what roofs could carry they do at most, as in `structure`. Where it would be more, pillars are left standing.
const LOADED: f32 = 0.45;
/// How many times to look for where those are needed, at most.
const ROUNDS: usize = 30;
/// How much of it must be in reach of whoever walks in, and how often to try to make one like that.
const WALKED: f32 = 0.8;
const ATTEMPTS: u32 = 8;
/// How much higher or lower the floor of one may be than that of another, where they meet.
const STEPS: i32 = 2;
/// Halls are at least this wide from the middle.
const HALL: f32 = 7.0;
/// How much rock there is over spiders at least, in blocks: so much that they don't feel what's done up on the ground.
pub(crate) const UNFELT: i32 = 45;
/// How many halls have a nest of them, at most, how many live in one, and how far from each other those are, in blocks.
const NESTS: usize = 3;
const SPIDERS: [u32; 2] = [3, 5];
const NESTS_APART: f32 = 45.0;
/// How likely one lives by itself in any other place.
const LONERS: f32 = 0.08;
/// How many systems have a hall full of stalactites and stalagmites.
const DRIPPING: f32 = 0.3;
/// How many systems have a stream and a lake, if there's room for them.
const WET: f32 = 0.4;
/// How far around a column it's looked at how high the floor is for the ice on it, in blocks.
const AROUND_IT: i32 = 2;
/// How far from the middle of a nest webs are.
const WEBS: f32 = 12.0;

/// The lowest and highest y of what's hollow, in a column.
type Span = [i32; 2];

#[derive(Clone, Copy, PartialEq)]
enum Dug {
    Passage,
    Room,
    Shaft,
}

/// Where passages meet, or end: the middle of it, how far it is to the walls, and how high it is. In a narrow place there's
/// only the passage.
#[derive(Clone, Copy, Debug)]
struct Place {
    at: Vec2,
    floor: i32,
    radius: f32,
    height: f32,
}

/// Where cave spiders live.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct SpiderNest {
    /// On the floor, in the middle.
    pub at: IVec3,
    /// How many. One that's alone has no webs.
    pub spiders: u32,
}

impl SpiderNest {
    /// Its x and z, in the middle of its cell.
    pub(crate) fn middle(&self) -> Flat {
        Point::from(self.at.as_vec3() + 0.5).xz()
    }
}

/// A deep cave system.
pub struct System {
    /// Where to stand in front of it.
    pub mouth: IVec3,
    /// What's hollow by x and z, from the bottom up, without the cave that it starts in.
    pub hollows: HashMap<(i32, i32), Vec<Span>>,
    /// The floors of the columns that are in halls, but for where passages lead through.
    halls: HashMap<(i32, i32), i32>,
    /// The middles of the halls, on their floors.
    pub hall_middles: Vec<IVec3>,
    pub nests: Vec<SpiderNest>,
    /// The columns that one can walk by from place to place.
    ways: HashSet<(i32, i32)>,
    /// The middle of the hall that's full of stalactites and stalagmites, if there's one, and how far that reaches.
    pub dripping: Option<(IVec3, f32)>,
    pub water: Option<CaveWater>,
}

/// What's in a hollow column besides what lies on its floor.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
struct Filled {
    /// What stands on the floor, and how many blocks of it. Then how many layers of ice there are on top.
    on: Option<Block>,
    up: i32,
    layers: u8,
    /// How far down stalactites hang.
    down: i32,
}

impl System {
    /// How it's seen from some other way around the world.
    fn moved(&self, by: IVec2) -> Self {
        let by3 = IVec3::new(by.x, 0, by.y);
        Self {
            mouth: self.mouth + by3,
            hollows: self.hollows.iter().map(|(&(x, z), spans)| ((x + by.x, z + by.y), spans.clone())).collect(),
            halls: self.halls.iter().map(|(&(x, z), &floor)| ((x + by.x, z + by.y), floor)).collect(),
            hall_middles: self.hall_middles.iter().map(|&p| p + by3).collect(),
            nests: self.nests.iter().map(|n| SpiderNest { at: n.at + by3, ..*n }).collect(),
            ways: self.ways.iter().map(|&(x, z)| (x + by.x, z + by.y)).collect(),
            dripping: self.dripping.map(|(at, far)| (at + by3, far)),
            water: self.water.as_ref().map(|w| w.moved(by)),
        }
    }

    /// Hollow it out of a chunk.
    pub(crate) fn carve(&self, seed: u32, chunk: &mut Chunk, pos: ChunkPos) {
        for (cx, cz) in all_columns() {
            let (x, z) = (pos.x * SIZE + cx, pos.z * SIZE + cz);
            let Some(spans) = self.hollows.get(&(x, z)) else { continue };
            for &[floor, ceiling] in spans {
                (floor..=ceiling).for_each(|y| chunk.set(cx, y, cz, Block::Air));
                let (ground, lying) = self.floor_on(seed, (x, z), floor);
                if ground != Block::Stone && self.gathers((x, z), floor) && chunk.get(cx, floor - 1, cz) == Block::Stone
                {
                    chunk.set(cx, floor - 1, cz, ground);
                }
                if let Some(Wet { bed, top, .. }) = self.wet((x, z), floor) {
                    (bed..=top).for_each(|y| chunk.set(cx, y, cz, Block::Water));
                }
                let filled = self.filled(seed, (x, z), [floor, ceiling]);
                let Filled { on, up, layers, down } = filled;
                let low = floor + up;
                (floor..low).for_each(|y| chunk.set(cx, y, cz, on.unwrap_or_default()));
                (ceiling + 1 - down..=ceiling).for_each(|y| chunk.set(cx, y, cz, Block::Stalactite));
                if layers > 0 {
                    chunk.set(cx, low, cz, Block::of_ice(layers));
                }
                if on == Some(Block::Stalagmite) {
                    chunk.set(cx, floor - 1, cz, Block::Stone);
                } else if let Some(lying) = lying.filter(|_| filled.is_bare() && self.wet((x, z), floor).is_none()) {
                    chunk.set(cx, floor, cz, lying);
                }
                for (y, block) in self.webs(seed, (x, z), floor, [low, ceiling - down]).into_iter().flatten() {
                    // No eggs on the tip of a stalagmite.
                    if y > low || filled.is_bare() || layers == 0 && block == Block::Web {
                        chunk.set(cx, y, cz, block);
                    }
                }
            }
        }
        for (p, block) in self.water.iter().flat_map(CaveWater::ways_through_rock) {
            if ChunkPos::of_block(p.x, p.z) == pos {
                chunk.set(p.x - pos.x * SIZE, p.y, p.z - pos.z * SIZE, block);
            }
        }
    }

    /// The water on a floor.
    fn wet(&self, at: (i32, i32), floor: i32) -> Option<Wet> {
        self.water.as_ref()?.over(at, floor)
    }

    /// Whether what's loose stays on a floor: nothing beside it is lower.
    fn gathers(&self, (x, z): (i32, i32), floor: i32) -> bool {
        AROUND.iter().all(|(dx, dz)| {
            let beside = self.hollows.get(&(x + dx, z + dz)).into_iter().flatten();
            beside.into_iter().all(|&[low, high]| !(low..=high).contains(&(floor - 1)))
        })
    }

    /// All its floors in a square, but for that of the cave that it starts in.
    pub(crate) fn floors(&self, seed: u32, x: i32, z: i32, width: i32) -> Vec<caves::Floor> {
        let columns = (x..x + width).flat_map(|x| (z..z + width).map(move |z| (x, z)));
        let spans = columns.filter_map(|at| Some((at, self.hollows.get(&at)?)));
        let all = spans.flat_map(|(at, spans)| spans.iter().map(move |&span| (at, span)));
        all.filter(|&(at, span)| self.filled(seed, at, span).is_bare() && self.wet(at, span[0]).is_none())
            .map(|((x, z), [y, _])| {
                let fungi = self.floor_on(seed, (x, z), y).1 == Some(Block::CaveFungus);
                caves::Floor { at: IVec3::new(x, y, z), fungi }
            })
            .collect()
    }

    /// The webs and eggs in a column that's hollow from `low` to `high`, with rock under and over that. There are none where
    /// one walks through.
    fn webs(&self, seed: u32, (x, z): (i32, i32), floor: i32, [low, high]: Span) -> [Option<(i32, Block)>; 3] {
        let far = |n: &SpiderNest| Vec2::new((n.at.x - x) as f32, (n.at.z - z) as f32).length();
        let here = self.nests.iter().filter(|n| n.spiders > 1 && (n.at.y - floor).abs() <= 4).map(far);
        let far = here.fold(f32::MAX, f32::min);
        if far >= WEBS || high <= low || self.halls.get(&(x, z)) != Some(&floor) {
            return [None; 3];
        }
        let random = |salt: u32| place_hash01(seed ^ 0x3EB ^ (salt << 12) ^ (floor as u32) << 20, x, z);
        let dense = 1.0 - far / WEBS;
        let on_floor = match random(0) {
            r if r < 0.5 * dense * dense => Some(Block::SpiderEggs),
            r if r < 1.1 * dense => Some(Block::Web),
            _ => None,
        };
        // They hang down from the ceiling, some farther than others.
        let hangs = random(1) < 2.0 * dense && high > low + 1;
        let farther = hangs && random(2) < 0.5 && high > low + 4;
        [on_floor.map(|b| (low, b)), hangs.then_some((high, Block::Web)), farther.then_some((high - 1, Block::Web))]
    }

    /// What the part of it is like that a column is in.
    fn area(&self, seed: u32, (x, z): (i32, i32)) -> Area {
        let drips = |(at, far): (IVec3, f32)| ((at.x - x) as f32).hypot((at.z - z) as f32) < far;
        if self.dripping.is_some_and(drips) {
            return Area::Dripstone;
        }
        match areas::at(seed, x, z) {
            // It's too warm for that by the water.
            Area::Ice if self.water.as_ref().is_some_and(|w| w.banks.contains(&(x, z))) => Area::Plain,
            area => area,
        }
    }

    /// What stands on the floor of a column, or hangs from its ceiling. Only ice is where one walks through.
    fn filled(&self, seed: u32, at: (i32, i32), [floor, ceiling]: Span) -> Filled {
        if self.wet(at, floor).is_some() {
            return Filled::default();
        }
        let in_hall = self.halls.get(&at) == Some(&floor);
        let walks = self.ways.contains(&at);
        let room = ceiling + 1 - floor;
        match self.area(seed, at) {
            Area::Dripstone => {
                let lying = self.floor_on(seed, at, floor).1;
                let [up, down] = dripstone::grown(seed, at, room, (in_hall, lying), if in_hall { 3 } else { 4 });
                Filled { on: (up > 0).then_some(Block::Stalagmite), up, down, layers: 0 }
            }
            Area::Fallen if !walks => {
                let up = areas::rocks(seed, at, room);
                // They're of what's right over them.
                let on = (up > 0).then(|| rock::Column::new(seed, at.0, at.1).at(ceiling + 2));
                Filled { on, up, ..Filled::default() }
            }
            Area::Ice => {
                let layers = areas::ice(seed, at, room, walks, self.around(at, floor));
                let up = layers / 8;
                Filled { on: (up > 0).then_some(Block::IceBlock), up, layers: (layers % 8) as u8, down: 0 }
            }
            _ => Filled::default(),
        }
    }

    /// How far a floor is under those around it, on average, and how much of what's around is rock.
    fn around(&self, (x, z): (i32, i32), floor: i32) -> (f32, f32) {
        let around = (-AROUND_IT..=AROUND_IT).flat_map(|dx| (-AROUND_IT..=AROUND_IT).map(move |dz| (x + dx, z + dz)));
        let (mut higher, mut open, mut all) = (0, 0, 0);
        for at in around {
            all += 1;
            let mut spans = self.hollows.get(&at).into_iter().flatten();
            if let Some(beside) = spans.find(|s| s[0] <= floor + 2 && s[1] > floor) {
                open += 1;
                higher += (beside[0] - floor).clamp(-3, 3);
            }
        }
        (higher as f32 / open.max(1) as f32, 1.0 - open as f32 / all as f32)
    }

    /// What a floor that's this high is made of, and what's on it: not the same on every level.
    fn floor_on(&self, seed: u32, (x, z): (i32, i32), floor: i32) -> (Block, Option<Block>) {
        let area = self.area(seed, (x, z));
        let (ground, lying) = caves::floor(seed ^ (floor as u32 / 8) << 8, x, z, area == Area::Fungi);
        match area {
            // It's too cold for fungi.
            Area::Ice => (ground, lying.filter(|&b| b != Block::CaveFungus)),
            Area::Fallen => (Block::Gravel, lying),
            _ => (ground, lying),
        }
    }
}

impl Filled {
    /// Whether nothing stands on the floor.
    fn is_bare(&self) -> bool {
        self.up == 0 && self.layers == 0
    }
}

/// The systems that may reach into a square, given its lowest corner and its width.
pub fn near(seed: u32, x: i32, z: i32, width: i32) -> Vec<Arc<System>> {
    let cells = |v: i32| (v - REACH).div_euclid(caves::CELL)..=(v + width + REACH).div_euclid(caves::CELL);
    let mut systems = Vec::new();
    for (cx, cz) in cells(x).flat_map(|cx| cells(z).map(move |cz| (cx, cz))) {
        if luck(seed, cx, cz) < RARE
            && let Some(system) = in_cell(seed, cx, cz)
        {
            systems.push(system);
        }
    }
    systems
}

/// Less than `RARE` in the cells that may have one.
fn luck(seed: u32, cell_x: i32, cell_z: i32) -> f32 {
    place_hash01(seed ^ 0xDEE9, cell_x * caves::CELL, cell_z * caves::CELL)
}

/// Whether another, that comes first, could reach as far as the one in a cell does.
fn is_crowded(seed: u32, cell_x: i32, cell_z: i32) -> bool {
    let far = 2 * REACH / caves::CELL + 1;
    let around = (-far..=far).flat_map(|dx| (-far..=far).map(move |dz| (cell_x + dx, cell_z + dz)));
    let here = luck(seed, cell_x, cell_z);
    around.filter(|&(x, z)| luck(seed, x, z) < here).any(|(x, z)| caves::find(seed, x, z).is_some())
}

/// The one that starts in a cell, if there is one. Finding out takes a while, so all threads share it.
fn in_cell(seed: u32, cell_x: i32, cell_z: i32) -> Option<Arc<System>> {
    const MOST_KEPT: usize = 256;
    type Found = HashMap<(u32, i32, i32), Arc<OnceLock<Option<Arc<System>>>>>;
    static FOUND: Mutex<Option<Found>> = Mutex::new(None);
    let slot = {
        let mut found = FOUND.lock().unwrap();
        let found = found.get_or_insert_default();
        if found.len() > MOST_KEPT {
            found.clear();
        }
        found.entry((seed, cell_x, cell_z)).or_default().clone()
    };
    let find = || {
        let laps = torus::laps(cell_x * caves::CELL, cell_z * caves::CELL);
        if laps != IVec2::ZERO {
            let there = in_cell(seed, cell_x - laps.x / caves::CELL, cell_z - laps.y / caves::CELL)?;
            return Some(Arc::new(there.moved(laps)));
        }
        let cave = caves::find(seed, cell_x, cell_z)?;
        if is_crowded(seed, cell_x, cell_z) {
            return None;
        }
        // None of the other caves around may be in the way.
        let corner = |v: i32| v * caves::CELL - REACH;
        let others = caves::near(seed, corner(cell_x), corner(cell_z), caves::CELL + 2 * REACH);
        let others = others.iter().flat_map(|c| c.hollows.iter().map(|(&at, h)| (at, [h.floor, h.ceiling])));
        let others: Vec<_> = others.collect();
        let mut tops = HashMap::default();
        (0..ATTEMPTS).find_map(|i| Digger::new(seed, i, &cave, &others, &mut tops).dig(&cave)).map(Arc::new)
    };
    slot.get_or_init(find).clone()
}

/// Works out where one goes.
struct Digger<'a> {
    seed: u32,
    random: Random,
    mouth: IVec3,
    back: Vec2,
    places: Vec<Place>,
    /// Which of those have a passage between them.
    linked: Vec<[usize; 2]>,
    /// Everything that's hollow, with the cave that it starts in, and others.
    taken: HashMap<(i32, i32), Vec<Span>>,
    hollows: HashMap<(i32, i32), Vec<Span>>,
    halls: HashMap<(i32, i32), i32>,
    /// The columns that are in rooms, and in other caves.
    rooms: HashSet<(i32, i32)>,
    /// The columns that one can walk by from place to place. Rock is only left standing there if it has to be.
    ways: HashSet<(i32, i32)>,
    /// How high the ground is, or the rock under a bridge, where that was looked at.
    tops: &'a mut HashMap<(i32, i32), i32>,
}

/// What each block of rock weighs, and how much it carries, as in `structure`.
const WEIGHT: f32 = 2.6;
const STRENGTH: f32 = 100.0;
/// How much more what stands carries on top of it.
const UPRIGHT: f32 = 60.0;
const AROUND: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

/// All the rock over something hollow in a column, up to what's hollow over that, or the ground.
struct Roof {
    at: (i32, i32),
    weight: f32,
    beside: Vec<Beside>,
    /// How far it sags. At 1, it comes down.
    sags: f32,
}

/// What's beside a roof: how stiffly that holds it, if it sags less, and how stiffly the roof holds that if it doesn't.
struct Beside {
    at: (i32, i32),
    /// `None` is rock that stands.
    roof: Option<usize>,
    holds: f32,
    held: f32,
}

/// How much longer the lever is between rock and what holds it, by the lowest and highest y of both. What's higher than what
/// holds it tips over, and what arches over that leans on it.
fn lever(rock: Span, by: Span, stands: bool) -> f32 {
    let lower = rock[0] - by[usize::from(stands)];
    (1 + (rock[1] - by[1] - 1).max(0)) as f32 / (1 + lower.max(0)) as f32
}

/// Find how far roofs sag, with each passing what it carries on to those beside it that sag less.
fn settle(roofs: &mut [Roof]) {
    for _ in 0..1500 {
        let mut most = 0.0f32;
        for i in 0..roofs.len() {
            let roof = &roofs[i];
            let mut next = roof.sags;
            for _ in 0..3 {
                let (mut pull, mut stiff) = (roof.weight, 0.0);
                for b in &roof.beside {
                    let sags = b.roof.map_or(0.0, |by| roofs[by].sags);
                    let k = if sags < next { b.holds } else { b.held };
                    (pull, stiff) = (pull + k * sags, stiff + k);
                }
                next = pull / f32::max(stiff, 0.001);
            }
            let next = roof.sags + 1.3 * (next - roof.sags);
            most = most.max((next - roof.sags).abs());
            roofs[i].sags = next;
        }
        if most < 0.001 {
            return;
        }
    }
}

type Columns = Vec<((i32, i32), Span)>;

impl<'a> Digger<'a> {
    fn new(
        seed: u32,
        attempt: u32,
        cave: &Cave,
        caves: &[((i32, i32), Span)],
        tops: &'a mut HashMap<(i32, i32), i32>,
    ) -> Self {
        let random = Random(place_hash(seed ^ 0xDEE7 ^ attempt << 16, cave.mouth.x, cave.mouth.z));
        let mut taken = HashMap::default();
        caves.iter().for_each(|&(at, span)| add(taken.entry(at).or_default(), span));
        Self {
            seed,
            random,
            mouth: cave.mouth,
            back: cave.back.as_vec3().xz(),
            places: Vec::new(),
            linked: Vec::new(),
            taken,
            hollows: HashMap::default(),
            halls: HashMap::default(),
            // What's under them would leave their roofs with less to rest on.
            rooms: caves.iter().map(|c| c.0).collect(),
            ways: HashSet::default(),
            tops,
        }
    }

    fn dig(mut self, cave: &Cave) -> Option<System> {
        let first = Place { at: self.back, floor: cave.back.y, radius: 5.0, height: 3.0 };
        self.places.push(first);
        self.go_down((self.back - cave.mouth.as_vec3().xz()).to_angle())?;
        // Not from higher up.
        let way_down = self.places.len() - 1;
        self.spread_out(way_down);
        if self.places.len() - way_down < FEWEST {
            return None;
        }
        self.go_around(way_down);
        self.sink_shafts(way_down);
        if !self.leave_pillars() || self.walked((cave.back.x, cave.back.z), cave.back.y) < WALKED {
            return None;
        }
        let water = self.run_water(way_down, (cave.back.x, cave.back.z), cave.back.y);
        let halls = self.places.iter().filter(|p| p.radius >= HALL);
        let hall_middles =
            halls.map(|p| self.middle(p).unwrap_or(p.at.extend(p.floor as f32).xzy().as_ivec3())).collect();
        let nests = self.settle_spiders(way_down, water.as_ref());
        let dripping = self.drip(way_down, &nests);
        let Self { mouth, hollows, halls, ways, .. } = self;
        Some(System { mouth, hollows, halls, hall_middles, nests, ways, dripping, water })
    }

    /// Let a stream run down to a lake in one of the halls from a place on, if there's to be one, and room for that.
    fn run_water(&mut self, from: usize, back: (i32, i32), floor: i32) -> Option<CaveWater> {
        if self.random.next() >= WET {
            return None;
        }
        // As few ways as there can be lead through it, and it's far down.
        let mut halls: Vec<_> = (from..self.places.len()).filter(|&i| self.places[i].radius >= HALL).collect();
        halls.sort_by_key(|i| self.places[*i].floor + 3 * self.linked.iter().filter(|l| l.contains(i)).count() as i32);
        let is_cold = cave_water::freezes(self.back.y);
        halls.into_iter().find_map(|i| {
            let place = self.places[i];
            let near = |at: &(i32, i32)| place.at.distance(Vec2::new(at.0 as f32, at.1 as f32)) < 1.9 * place.radius;
            // Pillars stand in some of it.
            let is_open = |(at, floor): &((i32, i32), i32)| {
                self.hollows.get(at).is_some_and(|spans| spans.iter().any(|s| s[0] == *floor))
            };
            let floors = self.halls.iter().map(|(&at, &floor)| (at, floor));
            let mut hall: Vec<_> = floors.filter(|f| near(&f.0) && is_open(f)).collect();
            // In the same order on every computer.
            hall.sort_unstable();
            let water = CaveWater::find(self.seed, &self.taken, &hall, |at| self.ways.contains(&at), is_cold)?;
            let before = (self.taken.clone(), self.hollows.clone());
            [&mut self.taken, &mut self.hollows].map(|hollows| water.dig(hollows));
            if self.walked(back, floor) < WALKED {
                (self.taken, self.hollows) = before;
                return None;
            }
            water.wet.keys().for_each(|at| _ = self.halls.remove(at));
            Some(water)
        })
    }

    /// Nests in some of the halls from a place on, and spiders that live alone in other places.
    fn settle_spiders(&mut self, from: usize, water: Option<&CaveWater>) -> Vec<SpiderNest> {
        let mut nests: Vec<SpiderNest> = Vec::new();
        let places: Vec<_> = self.places[from..].to_vec();
        let (halls, others): (Vec<_>, Vec<_>) = places.into_iter().partition(|p| p.radius >= HALL);
        for (place, is_hall) in halls.into_iter().map(|p| (p, true)).chain(others.into_iter().map(|p| (p, false))) {
            let luck = self.random.next();
            let Some(at) = self.middle(&place) else { continue };
            if water.is_some_and(|w| w.banks.contains(&(at.x, at.z))) {
                continue;
            }
            if self.top(at.x, at.z) - at.y < UNFELT {
                continue;
            }
            let apart = |n: &SpiderNest| n.at.as_vec3().distance(at.as_vec3()) > NESTS_APART;
            if is_hall && nests.len() < NESTS && nests.iter().all(apart) {
                let spiders = SPIDERS[0] + (luck * (SPIDERS[1] - SPIDERS[0] + 1) as f32) as u32;
                nests.push(SpiderNest { at, spiders });
            } else if luck < LONERS {
                nests.push(SpiderNest { at, spiders: 1 });
            }
        }
        nests
    }

    /// The hall that's full of stalactites and stalagmites, if there's to be one. Not where spiders nest.
    fn drip(&mut self, from: usize, nests: &[SpiderNest]) -> Option<(IVec3, f32)> {
        if self.random.next() >= DRIPPING {
            return None;
        }
        let halls: Vec<_> = self.places[from..].iter().filter(|p| p.radius >= HALL).copied().collect();
        let halls = halls.iter().filter_map(|p| Some((self.middle(p)?, 1.9 * p.radius)));
        let quiet = |(at, far): &(IVec3, f32)| {
            nests.iter().all(|n| n.spiders == 1 || n.at.as_vec3().distance(at.as_vec3()) > far + WEBS)
        };
        halls.filter(quiet).max_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// The middle of a place, on the floor, unless a pillar stands there.
    fn middle(&self, place: &Place) -> Option<IVec3> {
        let (x, z) = (place.at.x as i32, place.at.y as i32);
        let floors = self.hollows.get(&(x, z))?.iter().map(|s| s[0]);
        Some(IVec3::new(x, floors.min_by_key(|y| (y - place.floor).abs())?, z))
    }

    /// Wind down from the cave to where the galleries are.
    fn go_down(&mut self, mut angle: f32) -> Option<()> {
        // So that the floor of the cave stays as it is.
        let mut level = true;
        loop {
            let from = *self.places.last()?;
            if from.floor <= GALLERIES - 6 {
                return Some(());
            }
            let found = (0..120).find_map(|i| {
                // The way it's going, or else any.
                let turn = self.random.between(-1.0, 1.0) * (0.7 + i as f32 * 0.08).min(PI);
                let far = self.random.between(10.0, 18.0);
                let falls = if level { 0.0 } else { (far - 3.0) * STEEP * self.random.between(0.7, 1.0) };
                let radius = if self.random.next() < 0.25 { self.random.between(3.0, 5.0) } else { 0.0 };
                let to = Place {
                    at: from.at + Vec2::from_angle(angle + turn) * far,
                    floor: from.floor - falls as i32,
                    radius: if level { 0.0 } else { radius },
                    height: self.random.between(4.0, 6.0),
                };
                self.lead(self.places.len() - 1, to).then_some(angle + turn)
            });
            angle = found?;
            level = false;
        }
    }

    /// Make the galleries, from the place at the end of the way down.
    fn spread_out(&mut self, from: usize) {
        for _ in 0..TRIES {
            let count = self.places.len() - from;
            if count >= PLACES {
                return;
            }
            let i = from + (self.random.next() * count as f32) as usize;
            let here = self.places[i];
            let (radius, height) = match self.random.next() {
                // The first is one, so that it's plain what this is.
                // A few are huge.
                r if r < 0.03 || count == 1 => (self.random.between(17.0, 22.0), self.random.between(18.0, 26.0)),
                r if r < 0.15 => (self.random.between(HALL, 14.0), self.random.between(10.0, 17.0)),
                r if r < 0.4 => (self.random.between(4.0, 6.9), self.random.between(5.0, 9.0)),
                _ => (0.0, 4.0),
            };
            let far = here.radius + radius + self.random.between(9.0, 18.0);
            let most = (far - here.radius - radius) * STEEP;
            // More of them are far down.
            let rises = self.random.between(-most, 0.4 * most) as i32;
            let to = Place {
                at: here.at + Vec2::from_angle(self.random.between(0.0, TAU)) * far,
                floor: (here.floor + rises).clamp(LOWEST, GALLERIES),
                radius,
                height,
            };
            self.lead(i, to);
        }
    }

    /// Connect places that are close, so that there's more than one way.
    fn go_around(&mut self, from: usize) {
        let mut made = 0;
        for (i, j) in (from..self.places.len()).flat_map(|i| (from..i).map(move |j| (i, j))) {
            let (a, b) = (self.places[i], self.places[j]);
            let sloping = a.at.distance(b.at) - a.radius - b.radius;
            let steep = (a.floor - b.floor).abs() as f32 > sloping * STEEP;
            if !(6.0..28.0).contains(&sloping) || steep || self.linked.contains(&[j, i]) {
                continue;
            }
            if !self.fits(&self.passage(&a, &b, false), &[a, b], Dug::Passage) {
                continue;
            }
            let passage = self.passage(&a, &b, true);
            if let Some(way) = way_through(&passage, [a.at, b.at]) {
                self.ways.extend(way);
                self.put(passage, false);
                self.linked.push([j, i]);
                made += 1;
                if made == LOOPS {
                    return;
                }
            }
        }
    }

    /// Sink shafts from some places to others that are far below them.
    fn sink_shafts(&mut self, from: usize) {
        let mut made = 0;
        let all = from..self.places.len();
        for (i, j) in all.clone().flat_map(|i| all.clone().map(move |j| (i, j))) {
            let (above, below) = (self.places[i], self.places[j]);
            let far = above.at.distance(below.at) - above.radius;
            if above.floor - below.floor < OVER + 7 || below.radius > 0.0 || !(2.0..16.0).contains(&far) {
                continue;
            }
            let top = Place { at: below.at, floor: above.floor, radius: 0.0, height: 4.0 };
            let whole = Place { radius: 2.5, height: (above.floor + 3 - below.floor) as f32, ..below };
            let (way, shaft) = (self.passage(&above, &top, false), self.shaft(&whole, false));
            if self.fits(&way, &[above, top], Dug::Passage) && self.fits(&shaft, &[above, below], Dug::Shaft) {
                self.put(self.passage(&above, &top, true), false);
                self.put(self.shaft(&whole, true), false);
                made += 1;
                if made == SHAFTS {
                    return;
                }
            }
        }
    }

    /// Leave rock standing where roofs would carry too much, and more of it where what holds them would. Returns whether it
    /// all holds then.
    fn leave_pillars(&mut self) -> bool {
        for round in 0..ROUNDS {
            let mut roofs = self.roofs();
            settle(&mut roofs);
            let crushed = self.crushed(&roofs);
            let loaded: Vec<_> = roofs.iter().filter(|r| r.sags > LOADED).map(|r| (r.sags, r.at)).collect();
            if loaded.is_empty() && crushed.is_empty() {
                return true;
            }
            // Not more than it takes, so that passages stay open beside them.
            for at in worst(crushed, 3.0) {
                self.thicken(at, 1.0 + 0.1 * round as f32);
            }
            for at in worst(loaded, 10.0) {
                self.leave_pillar(at);
            }
        }
        false
    }

    /// Leave a pillar standing around a column.
    fn leave_pillar(&mut self, at: (i32, i32)) {
        let heights = self.hollows.get(&at).into_iter().flatten().map(|s| s[1] + 1 - s[0]);
        // Passages stay open beside it.
        let wide = match heights.max() {
            Some(7..) => 0.8 + 1.2 * place_hash01(self.seed ^ 0xD17, at.0, at.1),
            _ => 0.5,
        };
        self.thicken(at, wide);
    }

    /// Fill what's hollow up to so far from a column that stands. It's wider at the foot and at the ceiling.
    fn thicken(&mut self, (x, z): (i32, i32), wide: f32) {
        const REACH: i32 = 4;
        for (dx, dz) in (-REACH..=REACH).flat_map(|dx| (-REACH..=REACH).map(move |dz| (dx, dz))) {
            let at = (x + dx, z + dz);
            let ragged = 0.6 * noise_over(self.seed ^ 0xD18, at.0 as f32, at.1 as f32, 3.0);
            let far = (dx as f32).hypot(dz as f32) + ragged - wide;
            if (dx, dz) != (0, 0) && self.ways.contains(&at) {
                continue;
            }
            if (dx, dz) == (0, 0) || far <= 0.0 {
                if self.hollows.remove(&at).is_some() {
                    self.taken.remove(&at);
                }
                continue;
            }
            let Some(spans) = self.hollows.get_mut(&at) else { continue };
            if self.taken.get(&at) != Some(spans) {
                // It's part of the cave too.
                continue;
            }
            for [floor, ceiling] in spans.iter_mut() {
                let [foot, head] = flares(*ceiling + 1 - *floor, far);
                if let Some(hall) = self.halls.get_mut(&at).filter(|hall| **hall == *floor) {
                    *hall += foot;
                }
                (*floor, *ceiling) = (*floor + foot, *ceiling - head);
            }
            self.taken.insert(at, spans.clone());
        }
    }

    /// The columns that stand, and that roofs rest on too heavily.
    fn crushed(&mut self, roofs: &[Roof]) -> Vec<(f32, (i32, i32))> {
        let mut loads: HashMap<(i32, i32), f32> = HashMap::default();
        for roof in roofs {
            for b in roof.beside.iter().filter(|b| b.roof.is_none() && !self.taken.contains_key(&b.at)) {
                *loads.entry(b.at).or_default() += roof.sags * b.holds;
            }
        }
        let most = LOADED * UPRIGHT * STRENGTH;
        let mut crushed = Vec::new();
        for (at, load) in loads {
            let load = load + WEIGHT * self.top(at.0, at.1) as f32;
            if load > most {
                crushed.push((load, at));
            }
        }
        crushed
    }

    /// The rock over everything that's hollow, and what holds it.
    fn roofs(&mut self) -> Vec<Roof> {
        // In the same order on every computer.
        let mut all: Vec<_> = self.hollows.keys().copied().collect();
        all.sort_unstable();
        let mut known = HashMap::default();
        let mut runs = Vec::new();
        for at in all {
            let top = self.top(at.0, at.1);
            for (i, &[_, ceiling]) in self.hollows[&at].iter().enumerate() {
                known.insert((at, i), runs.len());
                let over = self.hollows[&at].get(i + 1).map_or(top, |next| next[0] - 1);
                runs.push((at, [ceiling + 1, over]));
            }
        }
        let mut roofs = Vec::with_capacity(runs.len());
        for &(at, [low, high]) in &runs {
            let mut beside = Vec::new();
            for next in AROUND.map(|(dx, dz)| (at.0 + dx, at.1 + dz)) {
                let top = self.top(next.0, next.1);
                let spans = self.taken.get(&next).map_or(&[][..], |s| s);
                // All the rock in the next column, from the bottom up.
                let mut bottom = 0;
                for i in 0..=spans.len() {
                    let end = spans.get(i).map_or(top, |s| s[0] - 1);
                    let shared = end.min(high) - bottom.max(low) + 1;
                    if shared > 0 {
                        // What's over other caves is held up already.
                        let roof = if i == 0 { None } else { known.get(&(next, i - 1)).copied() };
                        let (rock, by) = ([low, high], [bottom, end]);
                        let strength = STRENGTH * shared as f32;
                        let holds = strength / lever(rock, by, i == 0);
                        beside.push(Beside { at: next, roof, holds, held: strength / lever(by, rock, false) });
                    }
                    bottom = spans.get(i).map_or(top, |s| s[1]) + 1;
                }
            }
            roofs.push(Roof { at, weight: WEIGHT * (high - low + 1) as f32, beside, sags: 0.0 });
        }
        roofs
    }

    /// How much of it can be walked to from a place.
    fn walked(&self, from: (i32, i32), floor: i32) -> f32 {
        let seen = reached((from, floor), |at| self.taken.get(&at).map_or(&[], |spans| spans));
        let all = self.hollows.iter().flat_map(|(&at, spans)| spans.iter().map(move |s| (at, s[0])));
        let (count, walked) =
            all.fold((0, 0), |(count, walked), p| (count + 1, walked + i32::from(seen.contains_key(&p))));
        walked as f32 / count.max(1) as f32
    }

    /// Add a place, with a passage to it from another, if there's room for both.
    fn lead(&mut self, from: usize, to: Place) -> bool {
        let here = self.places[from];
        if to.at.distance(Vec2::new(self.mouth.x as f32, self.mouth.z as f32)) > REACH as f32 - 16.0 {
            return false;
        }
        let (passage, room) = (self.passage(&here, &to, false), self.room(&to, false));
        if !self.fits(&passage, &[here, to], Dug::Passage) || !self.fits(&room, &[here], Dug::Room) {
            return false;
        }
        let (passage, room) = (self.passage(&here, &to, true), self.room(&to, true));
        let Some(way) = way_through(&passage, [here.at, to.at]) else { return false };
        self.ways.extend(way);
        self.rooms.extend(room.iter().map(|r| r.0));
        self.put(room, to.radius >= HALL);
        self.put(passage, false);
        self.linked.push([from, self.places.len()]);
        self.places.push(to);
        true
    }

    /// Hollow out these columns.
    fn put(&mut self, columns: Columns, hall: bool) {
        for (at, span) in columns {
            for hollows in [&mut self.hollows, &mut self.taken] {
                add(hollows.entry(at).or_default(), span);
            }
            if hall {
                // Not what's in an alcove over it.
                let floor = self.halls.entry(at).or_insert(span[0]);
                *floor = span[0].min(*floor);
            } else {
                // What leads through a hall is clear.
                self.halls.remove(&at);
            }
        }
    }

    /// Whether there's enough rock around these columns, but for other hollows at the places that they lead to.
    fn fits(&mut self, columns: &Columns, leads_to: &[Place], kind: Dug) -> bool {
        let (in_room, is_shaft) = (kind == Dug::Room, kind == Dug::Shaft);
        let meets = |x: i32, z: i32, [floor, _]: Span| {
            leads_to.iter().any(|p| {
                let near = p.at.distance(Vec2::new(x as f32, z as f32)) < p.radius * 1.2 + 5.5;
                near && (floor - p.floor).abs() <= 7
            })
        };
        let apart = |&((x, z), [floor, ceiling]): &((i32, i32), Span)| {
            [(0, 0), (APART, 0), (-APART, 0), (0, APART), (0, -APART)].iter().all(|(dx, dz)| {
                let others = self.taken.get(&(x + dx, z + dz)).into_iter().flatten();
                let alone = in_room || self.rooms.contains(&(x + dx, z + dz));
                let touches = |o: &&Span| alone || (o[0] - OVER <= ceiling && floor <= o[1] + OVER);
                // Where they meet, it's all one: a sheet of rock between them wouldn't hold what's over it.
                let joins = |o: Span| o[0] <= ceiling + 3 && floor <= o[1] + 3;
                // Nor could one walk from one to the other.
                let level = |o: Span| (dx, dz) != (&0, &0) || (o[0] - floor).abs() <= STEPS || is_shaft;
                others
                    .filter(touches)
                    .all(|&o| joins(o) && level(o) && (meets(x, z, [floor, ceiling]) || meets(x, z, o)))
            })
        };
        columns.iter().all(apart) && columns.iter().all(|&((x, z), [_, ceiling])| self.is_roofed(x, z, ceiling))
    }

    /// Whether there's enough rock over a ceiling. It's not beside a cliff either.
    fn is_roofed(&mut self, x: i32, z: i32, ceiling: i32) -> bool {
        let by_cave = self.back.distance(Vec2::new(x as f32, z as f32)) < BY_CAVE;
        self.top(x, z) >= ceiling + ROOF[usize::from(!by_cave)]
            && [(2, 0), (-2, 0), (0, 2), (0, -2)].iter().all(|(dx, dz)| self.top(x + dx, z + dz) >= ceiling + 2)
    }

    /// The highest y up to which a column is solid, if nothing was hollowed out.
    fn top(&mut self, x: i32, z: i32) -> i32 {
        let seed = self.seed;
        *self.tops.entry((x, z)).or_insert_with(|| {
            let top = ground(seed, x, z);
            under_bridge(seed, x, z).map_or(top, |[low, _]| top.min(low - 1))
        })
    }

    /// How much higher or lower the ground is than it would be if it was even. It's the same for all that meets at a place.
    fn relief(&self, p: Vec2) -> f32 {
        let rolls =
            2.4 * noise_over(self.seed ^ 0xD5E, p.x, p.y, 15.0) + 0.4 * noise_over(self.seed ^ 0xD5F, p.x, p.y, 8.0);
        // The floor of the cave that it starts in stays as it is.
        rolls * smoothstep(8.0, 22.0, p.distance(self.back))
    }

    /// A passage between two places, which winds. Inside of them it only goes up and down as the ground there does. Without
    /// `detail`, it's all that could be hollow.
    fn passage(&self, a: &Place, b: &Place, detail: bool) -> Columns {
        let way = b.at - a.at;
        let length = way.length().max(0.01);
        let ahead = way / length;
        let sloping = (length - a.radius - b.radius).max(1.0);
        let salt = self.seed ^ 0xD3B ^ (a.floor as u32) << 8;
        let middle = a.at.midpoint(b.at).as_ivec2();
        let random = |i: u32| place_hash01(salt ^ i << 12, middle.x, middle.y);
        // Some are low and wide, and others are clefts.
        let narrow = random(1);
        let (wide, high) = match random(4) {
            // It's narrow all the way down, until there's a hall.
            _ if a.floor.max(b.floor) > GALLERIES => (mix([2.6, 1.6], narrow), mix([3.4, 6.5], narrow * narrow)),
            r if r < SQUEEZES => (1.5, 2.8),
            _ if areas::at(self.seed, middle.x, middle.y) == Area::Clefts => {
                (mix([2.3, 1.8], narrow), mix([8.0, 15.0], narrow))
            }
            _ => (mix([3.8, 2.2], narrow), mix([4.4, 8.0], narrow * narrow)),
        };
        let sways = [random(2) - 0.5, random(3) - 0.5].map(|r| r * (0.5 * sloping).min(9.0));
        columns(a.at.min(b.at), a.at.max(b.at), 9.0, |p| {
            let from = p - a.at;
            let along = from.dot(ahead).clamp(0.0, length);
            let down = ((along - a.radius) / sloping).clamp(0.0, 1.0);
            let (aside, steep) = winds(sways, down);
            let beside =
                (from - ahead * along - ahead.perp() * aside).length() / (1.0 + (steep / sloping).powi(2)).sqrt();
            if beside > 1.5 * wide {
                return Vec::new();
            }
            let wide = wide * (1.0 + 0.3 * noise_over(salt, p.x, p.y, 9.0));
            let level = a.floor as f32 + (b.floor - a.floor) as f32 * down + self.relief(p);
            let high = high * (1.0 + 0.35 * noise_over(salt ^ 1, p.x, p.y, 14.0));
            self.worn(p, detail, |ragged| {
                let out = beside / (wide + 0.5 * ragged);
                [level + 1.8 * out.powi(4), level + high * dome(out)]
            })
        })
    }

    /// How many blocks farther out than elsewhere walls are at a place, at most `RAGGED`. It's different at each height, so they
    /// bulge, lean and have alcoves, and hard layers of rock are ledges.
    fn ragged(&self, p: IVec3, rock: &rock::Column) -> f32 {
        let wide = noise_in(self.seed ^ 0xD3C, p.as_vec3() / Vec3::new(12.0, 8.0, 12.0));
        let small = noise_in(self.seed ^ 0xD3D, p.as_vec3() / 5.0);
        (3.2 * wide + 0.5 * small - 0.9 * rock::hardness(rock, p.y)).clamp(-RAGGED, RAGGED)
    }

    /// What's hollow in a column: between the floor and the ceiling that `at` says there are where walls are so many blocks
    /// farther out. Both are the farther apart, the farther out they are.
    fn worn(&self, p: Vec2, detail: bool, at: impl Fn(f32) -> [f32; 2]) -> Vec<Span> {
        let [floor, ceiling] = at(if detail { RAGGED } else { USUAL });
        let Some([low, high]) = hollow(floor, ceiling) else { return Vec::new() };
        if !detail {
            return vec![[low, high]];
        }
        let (x, z) = (p.x as i32, p.y as i32);
        let rock = rock::Column::new(self.seed, x, z);
        let is_hollow = |y: i32| {
            let [floor, ceiling] = at(self.ragged(IVec3::new(x, y, z), &rock)).map(|v| v.round() as i32);
            (floor..ceiling).contains(&y)
        };
        runs(low, high, is_hollow)
    }

    fn room(&self, place: &Place, detail: bool) -> Columns {
        if place.radius == 0.0 {
            return Vec::new();
        }
        let salt = self.seed ^ 0xD4A ^ (place.floor as u32) << 8;
        let at = place.at.as_ivec2();
        let random = |i: u32| place_hash01(salt ^ i << 12, at.x, at.y);
        // It's a few round ones in one, so that it isn't round.
        let turn = random(1) * TAU;
        let lobe = |i: u32| {
            let off = Vec2::from_angle(turn + PI * (i as f32 + 0.5 * random(i + 2))) * (0.4 + 0.25 * random(i + 4));
            (place.at + off * place.radius, place.radius * (0.55 + 0.25 * random(i + 6)))
        };
        let lobes = [(place.at, place.radius * 0.85), lobe(0), lobe(1)];
        let area = areas::at(self.seed, at.x, at.y);
        // Where it came down, more of it lies there, and is missing from the ceiling.
        let (heaped, uneven) = if area == Area::Fallen { (2.0, 0.6) } else { (1.0, 0.35) };
        columns(place.at, place.at, place.radius * 1.9, |p| {
            let q = if area == Area::Clefts { areas::squeezed(self.seed, place.at, p) } else { p };
            let out = lobes.iter().map(|(at, radius)| q.distance(*at) / radius).fold(f32::MAX, f32::min);
            if out > 1.5 {
                return Vec::new();
            }
            let level = place.floor as f32 + self.relief(p);
            // Rock that came down lies in heaps, most of it by the walls.
            let heaps = heaped
                * noise_over(salt ^ 4, p.x, p.y, 9.0).max(0.0)
                * (0.5 + noise_over(salt ^ 5, p.x, p.y, 5.0)).max(0.0);
            let high = place.height * (1.0 + uneven * noise_over(salt ^ 6, p.x, p.y, 14.0));
            self.worn(p, detail, |ragged| {
                let out = out / (1.0 + ragged / place.radius);
                let floor = level + 0.28 * place.radius * out.powi(3) * (0.5 + heaps) + 1.5 * heaps;
                [floor, level + high * dome(out)]
            })
        })
    }

    fn shaft(&self, place: &Place, detail: bool) -> Columns {
        let salt = self.seed ^ 0xD6C;
        columns(place.at, place.at, 1.5 * place.radius, |p| {
            let floor = place.floor + self.relief(p).round() as i32;
            let wide = place.radius * (1.1 + 0.4 * noise_over(salt, p.x, p.y, 4.0));
            let (floor, top) = (floor as f32, (place.floor + place.height as i32) as f32);
            self.worn(p, detail, |ragged| {
                [floor, if p.distance(place.at) < wide + 0.5 * (ragged - RAGGED) { top } else { floor }]
            })
        })
    }
}

type Floor = ((i32, i32), i32);

/// All floors that can be walked to from one, up and down steps of a block, each with the one before it.
fn reached<'a>(from: Floor, spans: impl Fn((i32, i32)) -> &'a [Span]) -> HashMap<Floor, Floor> {
    let mut seen = HashMap::from_iter([(from, from)]);
    let mut next = VecDeque::from([from]);
    while let Some(from) = next.pop_front() {
        let ((x, z), here) = from;
        for at in AROUND.map(|(dx, dz)| (x + dx, z + dz)) {
            for &[floor, ceiling] in spans(at) {
                if (floor - here).abs() <= 1 && ceiling > floor.max(here) && !seen.contains_key(&(at, floor)) {
                    seen.insert((at, floor), from);
                    next.push_back((at, floor));
                }
            }
        }
    }
    seen
}

/// The way to walk through a passage, if one can.
fn way_through(passage: &Columns, [a, b]: [Vec2; 2]) -> Option<Vec<(i32, i32)>> {
    let mut columns: HashMap<(i32, i32), Vec<Span>> = HashMap::default();
    passage.iter().for_each(|&(at, span)| columns.entry(at).or_default().push(span));
    let [a, b] = [a, b].map(|p| p.round().as_ivec2()).map(|p| (p.x, p.y)).map(|p| Some((p, columns.get(&p)?[0][0])));
    let (a, mut at) = (a?, b?);
    let seen = reached(a, |at| columns.get(&at).map_or(&[], |spans| spans));
    let mut way = vec![at.0];
    while at != a {
        at = *seen.get(&at)?;
        way.push(at.0);
    }
    Some(way)
}

/// The columns that carry the most, at least so far apart. Once something is done there, those around them may be fine.
fn worst(mut loads: Vec<(f32, (i32, i32))>, apart: f32) -> Vec<(i32, i32)> {
    loads.sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut worst: Vec<(i32, i32)> = Vec::new();
    for (_, (x, z)) in loads {
        if worst.iter().all(|p| ((p.0 - x) as f32).hypot((p.1 - z) as f32) > apart) {
            worst.push((x, z));
        }
    }
    worst
}

/// How far a passage is to the side of the straight way, and how fast that changes, so far along it, from 0 to 1. It's on it
/// at both ends.
fn winds([bow, wave]: [f32; 2], along: f32) -> (f32, f32) {
    let (a, b) = (PI * along, TAU * along);
    (bow * a.sin() + 0.5 * wave * b.sin(), PI * (bow * a.cos() + wave * b.cos()))
}

/// How high the ceiling is, as a share of that in the middle, so far out to the wall.
fn dome(out: f32) -> f32 {
    (1.0 - out * out).max(0.0).powf(0.65)
}

/// What's hollow between these, if one fits in there.
fn hollow(floor: f32, ceiling: f32) -> Option<Span> {
    let span = [floor.round() as i32, ceiling.round() as i32 - 1];
    (span[1] > span[0]).then_some(span)
}

/// How much of what's hollow is filled this far from a pillar, down at the floor and up at the ceiling.
fn flares(height: i32, far: f32) -> [i32; 2] {
    let near = 1.0 / (1.0 + far * far);
    let [foot, head] = [0.25, 0.35].map(|most| (height as f32 * most * near).round() as i32);
    // One can walk around it.
    if height - foot - head < 3 { [0; 2] } else { [foot, head] }
}

/// What's hollow in the columns of a box that's so much bigger on every side.
fn columns(low: Vec2, high: Vec2, by: f32, hollow: impl Fn(Vec2) -> Vec<Span>) -> Columns {
    let (low, high) = ((low - by).floor().as_ivec2(), (high + by).ceil().as_ivec2());
    let all = (low.x..=high.x).flat_map(|x| (low.y..=high.y).map(move |z| (x, z)));
    all.flat_map(|(x, z)| hollow(Vec2::new(x as f32, z as f32)).into_iter().map(move |span| ((x, z), span))).collect()
}

/// The runs of hollow cells between two heights, from the bottom up, that are high enough to be of use.
fn runs(low: i32, high: i32, is_hollow: impl Fn(i32) -> bool) -> Vec<Span> {
    let mut spans: Vec<Span> = Vec::new();
    for y in (low..=high).filter(|&y| is_hollow(y)) {
        match spans.last_mut() {
            Some(last) if last[1] == y - 1 => last[1] = y,
            _ => spans.push([y, y]),
        }
    }
    spans.retain(|s| s[1] > s[0]);
    spans
}

/// Add what's hollow to what else is in a column. They stay in order, and what would leave only a thin sheet of rock
/// between is all one.
fn add(spans: &mut Vec<Span>, span: Span) {
    spans.push(span);
    spans.sort_unstable();
    let mut joined: Vec<Span> = Vec::with_capacity(spans.len());
    for &[floor, ceiling] in spans.iter() {
        match joined.last_mut() {
            Some(last) if floor <= last[1] + 3 => last[1] = last[1].max(ceiling),
            _ => joined.push([floor, ceiling]),
        }
    }
    *spans = joined;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty() -> System {
        System {
            mouth: IVec3::ZERO,
            hollows: HashMap::default(),
            halls: HashMap::default(),
            hall_middles: Vec::new(),
            nests: Vec::new(),
            ways: HashSet::default(),
            dripping: None,
            water: None,
        }
    }

    #[test]
    fn what_is_too_low_to_be_in_is_not_hollow() {
        assert_eq!(runs(0, 12, |y| [0, 1, 2, 5, 8, 9].contains(&y)), [[0, 2], [8, 9]]);
        assert_eq!(runs(3, 4, |_| true), [[3, 4]]);
        assert!(runs(0, 5, |_| false).is_empty());
    }

    #[test]
    fn gravel_gathers_only_where_it_is_lowest() {
        let hollows = HashMap::from_iter([((0, 0), vec![[20, 25]]), ((1, 0), vec![[21, 26]]), ((2, 0), vec![[5, 9]])]);
        let halls = HashMap::default();
        let system = System { hollows, halls, ..empty() };
        assert!(system.gathers((0, 0), 20));
        assert!(!system.gathers((1, 0), 21), "it would fall down to the side");
    }

    #[test]
    fn what_is_hollow_in_a_column_stays_in_order() {
        let mut spans = Vec::new();
        for span in [[20, 23], [8, 11], [22, 26], [13, 15]] {
            add(&mut spans, span);
        }
        assert_eq!(spans, [[8, 15], [20, 26]]);
    }

    #[test]
    fn dripstone_is_only_in_one_hall() {
        let columns = || (0..60).flat_map(|x| (0..60).map(move |z| (x, z)));
        let halls = columns().filter(|at| at.0 < 30).map(|at| (at, 20)).collect();
        let dripping = Some((IVec3::new(30, 20, 30), 20.0));
        let system = System { halls, dripping, ..empty() };
        let of = |at| system.filled(1, at, [20, 29]);
        let is_in = |(x, z): (i32, i32)| ((x - 30) as f32).hypot((z - 30) as f32) < 20.0;
        let stands = |at| of(at).on == Some(Block::Stalagmite);
        assert!(columns().any(stands) && columns().all(|at| at.0 < 30 && is_in(at) || !stands(at)));
        assert!(columns().any(|at| of(at).down > 1) && columns().all(|at| is_in(at) || of(at).down == 0));
    }

    #[test]
    fn webs_are_only_in_nests_and_denser_in_the_middle() {
        let halls = (0..40).flat_map(|x| (0..40).map(move |z| ((x, z), 20))).collect();
        let nests = vec![
            SpiderNest { at: IVec3::new(20, 20, 20), spiders: 4 },
            SpiderNest { at: IVec3::new(3, 20, 3), spiders: 1 },
        ];
        let system = System { halls, nests, ..empty() };
        let count = |range: std::ops::Range<f32>| {
            let cells = (0..40).flat_map(|x| (0..40).map(move |z| (x, z)));
            let cells = cells.filter(|&(x, z)| range.contains(&((x - 20) as f32).hypot((z - 20) as f32)));
            let each: Vec<_> = cells.map(|at| system.webs(1, at, 20, [20, 30]).iter().flatten().count()).collect();
            each.iter().sum::<usize>() as f32 / each.len() as f32
        };
        assert!(count(0.0..4.0) > 2.0 * count(8.0..12.0) && count(8.0..12.0) > 0.0);
        assert_eq!(count(12.0..40.0), 0.0);
        assert_eq!(system.webs(1, (20, 20), 20, [20, 20]), [None; 3], "there's no room");
    }

    #[test]
    fn passages_wind_but_end_where_they_should() {
        for along in [0.0, 1.0] {
            assert!(winds([4.0, 2.0], along).0.abs() < 0.001);
        }
        assert!(winds([4.0, 2.0], 0.5).0 > 3.9);
        // How steep that says it is, it is.
        let steep = (winds([4.0, 2.0], 0.31).0 - winds([4.0, 2.0], 0.29).0) / 0.02;
        assert!((winds([4.0, 2.0], 0.3).1 - steep).abs() < 0.1);
    }

    #[test]
    fn pillars_are_wider_at_both_ends_but_leave_room_to_walk() {
        assert!(flares(14, 0.5).iter().all(|&f| f > 1));
        assert!(flares(14, 3.0)[0] < flares(14, 0.5)[0]);
        for height in 3..20 {
            assert!(height - flares(height, 0.1).iter().sum::<i32>() >= 3);
        }
    }

    #[test]
    fn a_way_goes_up_steps_but_not_up_a_ledge() {
        let passage = |floors: [i32; 4]| (0..4).map(|x| ((x, 0), [floors[x as usize], 20])).collect::<Columns>();
        let ends = [Vec2::ZERO, Vec2::new(3.0, 0.0)];
        assert_eq!(way_through(&passage([7, 8, 8, 9]), ends).map(|way| way.len()), Some(4));
        assert_eq!(way_through(&passage([7, 8, 10, 10]), ends), None);
        assert_eq!(way_through(&passage([18, 19, 20, 20]), ends), None, "it's too low");
    }

    #[test]
    fn what_carries_the_most_is_seen_to_first() {
        let loads = vec![(1.0, (0, 0)), (3.0, (1, 0)), (2.0, (9, 0))];
        assert_eq!(worst(loads, 3.0), [(1, 0), (9, 0)]);
    }

    /// How far the roof over a hollow sags that's so wide, and goes on forever the other way.
    fn sags(wide: usize) -> f32 {
        let beside = |i: usize| {
            let next = [i.checked_sub(1), Some(i + 1).filter(|&n| n < wide)];
            let beside = next.map(|roof| Beside { at: (0, 0), roof, holds: 100.0, held: 100.0 });
            Roof { at: (i as i32, 0), weight: WEIGHT, beside: beside.into(), sags: 0.0 }
        };
        let mut roofs: Vec<_> = (0..wide).map(beside).collect();
        settle(&mut roofs);
        roofs.iter().map(|r| r.sags).fold(0.0, f32::max)
    }

    #[test]
    fn wide_roofs_sag_more() {
        // As a cable does: by its weight, and the square of how wide it is.
        for wide in [5, 15] {
            let expected = WEIGHT / STRENGTH * (wide as f32 + 1.0).powi(2) / 8.0;
            assert!((sags(wide) / expected - 1.0).abs() < 0.05, "{wide}: {} {expected}", sags(wide));
        }
    }

    #[test]
    fn what_is_higher_tips_over_and_arches_lean() {
        assert_eq!(lever([10, 50], [0, 50], true), 1.0);
        assert_eq!(lever([10, 53], [0, 50], true), 3.0);
        assert_eq!(lever([10, 50], [7, 50], false), 0.25);
    }
}
