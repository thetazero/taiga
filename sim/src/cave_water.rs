//! Water in deep caves. In a few, a stream comes out of the rock, and runs down through the galleries to a lake in a hall.
//! There it leaves through cracks in the rock. Where the ground never thaws, part of it comes up hot from deep down, so it
//! doesn't freeze.
//!
//! It's only worked out here where water is at first. From then on it's like any other: see `water`.

use crate::Block;
use crate::climate::latitude_warmth;
use crate::hash::{HashMap, HashSet};
use crate::heat::HEAVIEST;
use crate::noise::{noise_over, place_hash01};
use crate::rivers::{HOT, Tier};
use crate::water::{PART, kept};
use glam::{IVec2, IVec3};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};

type At = (i32, i32);
/// The lowest and highest y of what's hollow, in a column.
type Span = [i32; 2];
pub(crate) type Hollows = HashMap<At, Vec<Span>>;

/// How many columns a lake has, at least and at most, and how many of them may be outside of its hall.
const LAKE: [usize; 2] = [60, 1100];
const OUTSIDE: usize = 40;
/// How much of the floor of the hall is at most as high as the lake, from the fullest on.
const FLOODED: [f32; 6] = [0.45, 0.35, 0.25, 0.15, 0.07, 0.0];
/// How deep one is at most, in blocks, and how much deeper it gets for each block from the shore.
const DEEPEST: i32 = 6;
const DEEPENS: f32 = 0.75;
/// How far from the middle of the lake the stream starts, in blocks: all of it is near whoever is at either end.
const FAR: [f32; 2] = [28.0, 76.0];
/// How long it has to be at least, in blocks, and how many ways for it are tried.
const LONG: usize = 34;
const TRIES: usize = 60;
/// How far down it has cut into the floor at most, in blocks, and how far it falls at once.
const CUT: i32 = 3;
const FALLS: i32 = 9;
/// Where its springs are, in blocks from where it starts.
const SPRINGS: [usize; 2] = [1, 3];
/// Where the rock that deep is colder than water can stay open, by how much warmer it is there than where the player
/// starts, in degrees.
const THAWED: f32 = 8.5;
/// How much of it there are no pools in, from -1 to 1.
const POOLS: f32 = 0.25;
/// How much rock there has to be under it, in blocks.
const ROOF: i32 = 3;
/// How far it runs down in all, at least, in blocks.
const DROPS: i32 = 3;
/// How many cracks the lake leaves by.
const CRACKS: usize = 3;
/// How far from the water there's no ice, if that's warm, in blocks.
const BANKS: i32 = 3;

const AROUND: [At; 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

/// The water in a column.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Wet {
    /// The y of its lowest and its highest block, and how high the floor was.
    pub bed: i32,
    pub top: i32,
    was: i32,
    /// How much warmer it is than other water, as in `Water`.
    pub warm: f32,
}

#[derive(Clone)]
pub struct CaveWater {
    pub(crate) wet: HashMap<At, Wet>,
    /// All that's within a few blocks of it.
    pub(crate) banks: HashSet<At>,
    pub springs: Vec<(IVec3, Tier)>,
    pub(crate) cracks: Vec<IVec3>,
    /// On the lake, in the middle.
    pub lake: IVec3,
}

/// Whether water in deep caves freezes at a z, unless it's warm.
pub(crate) fn freezes(z: f32) -> bool {
    latitude_warmth(z) < THAWED
}

fn beside((x, z): At) -> [At; 4] {
    AROUND.map(|(dx, dz)| (x + dx, z + dz))
}

fn spans(hollows: &Hollows, at: At) -> &[Span] {
    hollows.get(&at).map_or(&[], |spans| spans)
}

fn apart(a: At, b: At) -> f32 {
    ((a.0 - b.0) as f32).hypot((a.1 - b.1) as f32)
}

impl CaveWater {
    /// Find where there's room for a lake in a hall, given the floors there, and for a stream that runs down to it. `keeps`
    /// is where the floor stays as it is in there, to walk on.
    pub(crate) fn find(
        seed: u32,
        hollows: &Hollows,
        hall: &[(At, i32)],
        keeps: impl Fn(At) -> bool,
        is_cold: bool,
    ) -> Option<Self> {
        let (level, mut wet) = lake(seed, hollows, hall, &keeps)?;
        // The column of it that's the farthest from the shore.
        let deepest = |(at, w): &(&At, &Wet)| (w.bed, apart(**at, hall[0].0) as i32, **at);
        let middle = *wet.iter().min_by_key(deepest)?.0;
        let path = stream(seed, hollows, &wet, (middle, level))?;
        let tiers = if is_cold { [Tier::Hot, Tier::Small] } else { [Tier::Small; 2] };
        let flow: u32 = tiers.iter().map(|t| t.gives()).sum();
        let hot: u32 = tiers.iter().filter(|t| **t == Tier::Hot).map(|t| t.gives()).sum();
        let comes_out = (HOT - HEAVIEST) * hot as f32 / flow as f32;
        let warm = |columns: usize| comes_out * kept(columns as f32, flow as f32 * PART);
        let in_lake = warm(path.len() + wet.len() / 2);
        wet.values_mut().for_each(|w| w.warm = in_lake);
        let springs = SPRINGS.iter().zip(tiers).map(|(&i, tier)| {
            let (at, w) = path[i];
            (IVec3::new(at.0, w.bed - 1, at.1), tier)
        });
        let springs = springs.collect();
        let lake = wet.keys().copied().collect::<HashSet<_>>();
        for (i, &(at, w)) in path.iter().enumerate() {
            wet.insert(at, Wet { warm: warm(i), ..w });
        }
        widen(seed, hollows, &mut wet, &path);
        let comes_in = path.last()?.0;
        let cracks = cracks(hollows, &lake, &wet, level, comes_in);
        let near = |&(x, z): &At| (-BANKS..=BANKS).flat_map(move |dx| (-BANKS..=BANKS).map(move |dz| (x + dx, z + dz)));
        let banks = wet.keys().flat_map(near).collect();
        let is_whole = cracks.len() == CRACKS && is_tight(hollows, &wet);
        is_whole.then_some(Self { wet, banks, springs, cracks, lake: IVec3::new(middle.0, level, middle.1) })
    }

    pub fn is_wet_at(&self, x: i32, z: i32) -> bool {
        self.wet.contains_key(&(x, z))
    }

    pub fn wet_at(&self, x: i32, z: i32) -> Option<[i32; 2]> {
        self.wet.get(&(x, z)).map(|w| [w.bed, w.top])
    }

    /// Dig its bed.
    pub(crate) fn dig(&self, hollows: &mut Hollows) {
        for (at, w) in &self.wet {
            let spans = hollows.get_mut(at).into_iter().flatten();
            spans.filter(|s| s[0] == w.was).for_each(|s| s[0] = w.bed);
        }
    }

    /// The blocks that it comes and goes through.
    pub(crate) fn ways_through_rock(&self) -> impl Iterator<Item = (IVec3, Block)> {
        let springs = self.springs.iter().map(|&(p, tier)| (p, tier.block()));
        springs.chain(self.cracks.iter().map(|&p| (p, Block::Crack)))
    }

    /// The water over a floor in a column.
    pub(crate) fn over(&self, at: At, floor: i32) -> Option<Wet> {
        self.wet.get(&at).copied().filter(|w| w.bed == floor)
    }

    /// The same, as seen from elsewhere around the world.
    pub(crate) fn moved(&self, by: IVec2) -> Self {
        let at = |&(x, z): &At| (x + by.x, z + by.y);
        let by3 = IVec3::new(by.x, 0, by.y);
        Self {
            wet: self.wet.iter().map(|(p, &w)| (at(p), w)).collect(),
            banks: self.banks.iter().map(at).collect(),
            springs: self.springs.iter().map(|&(p, tier)| (p + by3, tier)).collect(),
            cracks: self.cracks.iter().map(|&p| p + by3).collect(),
            lake: self.lake + by3,
        }
    }
}

/// The y of a lake's surface, and its columns, if one fits in a hall.
fn lake(
    seed: u32,
    hollows: &Hollows,
    hall: &[(At, i32)],
    keeps: &impl Fn(At) -> bool,
) -> Option<(i32, HashMap<At, Wet>)> {
    let mut floors: Vec<_> = hall.iter().map(|f| f.1).collect();
    floors.sort_unstable();
    let lowest = *floors.first()?;
    FLOODED.iter().find_map(|share| {
        let level = floors[(share * (floors.len() - 1) as f32) as usize].min(lowest + 3) - 1;
        // What's higher than the shore is dug out.
        let dug = hall.iter().filter(|&&(at, floor)| floor <= level || floor <= level + 2 && !keeps(at));
        let mut left: HashMap<At, i32> = dug.copied().collect();
        // Where it's all one.
        let mut starts: Vec<_> = left.keys().copied().collect();
        starts.sort_unstable();
        let mut biggest: Vec<(At, i32)> = Vec::new();
        for start in starts {
            let Some(floor) = left.remove(&start) else { continue };
            let mut all = vec![(start, floor)];
            let mut i = 0;
            while i < all.len() {
                for next in beside(all[i].0) {
                    all.extend(left.remove(&next).map(|floor| (next, floor)));
                }
                i += 1;
            }
            if all.len() > biggest.len() {
                biggest = all;
            }
        }
        // And wherever else its water gets to.
        let mut wet: HashMap<At, i32> = biggest.iter().copied().collect();
        let inside = wet.len();
        let mut next = biggest;
        while let Some((at, floor)) = next.pop() {
            for to in beside(at) {
                let low = spans(hollows, to).iter().find(|s| s[0] <= level && s[1] >= floor);
                if let Some(low) = low
                    && !wet.contains_key(&to)
                {
                    wet.insert(to, low[0]);
                    next.push((to, low[0]));
                }
            }
            if wet.len() > inside + OUTSIDE {
                return None;
            }
        }
        (LAKE[0]..LAKE[1]).contains(&wet.len()).then(|| (level, deepened(seed, level, &wet, keeps)))
    })
}

/// A lake that gets deeper away from its shore, given how high the floor is in each of its columns.
fn deepened(seed: u32, level: i32, floors: &HashMap<At, i32>, keeps: &impl Fn(At) -> bool) -> HashMap<At, Wet> {
    let is_shore = |at: &&At| beside(**at).iter().any(|to| !floors.contains_key(to));
    let mut far: HashMap<At, i32> = floors.keys().filter(is_shore).map(|&at| (at, 0)).collect();
    let mut next: VecDeque<_> = far.keys().copied().collect();
    while let Some(at) = next.pop_front() {
        let here = far[&at];
        for to in beside(at) {
            if floors.contains_key(&to) && !far.contains_key(&to) {
                far.insert(to, here + 1);
                next.push_back(to);
            }
        }
    }
    let wet = |(&at, &floor): (&At, &i32)| {
        let uneven = noise_over(seed ^ 0xCA4E, at.0 as f32, at.1 as f32, 8.0);
        let deep = (far.get(&at).copied().unwrap_or(0) as f32 * DEEPENS + uneven).round() as i32;
        let bed = if keeps(at) { level } else { (level - deep.clamp(0, DEEPEST - 1)).max(3) };
        (at, Wet { bed: bed.min(floor), top: level, was: floor, warm: 0.0 })
    };
    floors.iter().map(wet).collect()
}

/// Where a stream runs, from where it starts to the lake.
fn stream(seed: u32, hollows: &Hollows, lake: &HashMap<At, Wet>, (middle, level): (At, i32)) -> Option<Vec<(At, Wet)>> {
    type Floor = (At, i32);
    // The shortest ways down to the lake, along the bottoms of valleys. From there on up.
    let mut best: HashMap<Floor, (u32, Option<Floor>)> = HashMap::default();
    let mut next = BinaryHeap::new();
    let shore = lake.keys().flat_map(|&at| beside(at)).filter(|at| !lake.contains_key(at));
    for at in shore {
        for span in spans(hollows, at).iter().filter(|s| (level + 1..=level + 1 + CUT).contains(&s[0])) {
            best.insert((at, span[0]), (0, None));
            next.push(Reverse((0, (at, span[0]))));
        }
    }
    let mut ends = Vec::new();
    while let Some(Reverse((cost, here))) = next.pop() {
        let (at, floor) = here;
        if best[&here].0 < cost {
            continue;
        }
        let far = apart(at, middle);
        if (FAR[0]..FAR[1]).contains(&far) {
            ends.push(here);
        }
        for to in beside(at).into_iter().filter(|to| !lake.contains_key(to) && apart(*to, middle) < FAR[1]) {
            let ceiling = spans(hollows, at).iter().find(|s| s[0] == floor).map_or(floor, |s| s[1]);
            let reach = |s: &&Span| s[0] > level && s[0] >= floor - CUT && s[0] <= floor + FALLS && s[0] < ceiling;
            for span in spans(hollows, to).iter().filter(reach).filter(|s| s[1] > floor) {
                // It'd run off to the side where that's lower.
                let sides = beside(to).into_iter().filter(|&side| side != at && !lake.contains_key(&side));
                let lowest = sides.filter_map(|side| floor_by(hollows, side, *span)).min().unwrap_or(span[0]);
                let drops = (span[0] - lowest).clamp(0, 6) as u32 + (floor - span[0]).max(0) as u32;
                let random = (6.0 * place_hash01(seed ^ 0xCA4F, to.0, to.1)) as u32;
                let cost = cost + 8 + random + 40 * drops;
                let to = (to, span[0]);
                if best.get(&to).is_none_or(|b| cost < b.0) {
                    best.insert(to, (cost, Some(here)));
                    next.push(Reverse((cost, to)));
                }
            }
        }
    }
    // The farther up and away, the better.
    ends.sort_by_key(|&(at, floor)| Reverse(((4 * floor) + apart(at, middle) as i32, at)));
    let mut tried: Vec<At> = Vec::new();
    ends.into_iter()
        .filter(|&(at, _)| {
            let is_new = tried.iter().all(|&t| apart(at, t) > 4.0);
            if is_new {
                tried.push(at);
            }
            is_new
        })
        .take(TRIES)
        .find_map(|end| {
            let path: Vec<Floor> = std::iter::successors(Some(end), |at| best[at].1).collect();
            if path.len() < LONG { None } else { runs_down(seed, hollows, lake, &path, level) }
        })
}

/// The floor beside a span that water gets to from that, if there is one.
fn floor_by(hollows: &Hollows, at: At, [low, high]: Span) -> Option<i32> {
    spans(hollows, at).iter().filter(|s| s[0] <= high && s[1] >= low - CUT).map(|s| s[0]).min()
}

/// The bed of a stream along these floors, if it can run down along them without cutting too deep, or running off.
fn runs_down(
    seed: u32,
    hollows: &Hollows,
    lake: &HashMap<At, Wet>,
    path: &[(At, i32)],
    level: i32,
) -> Option<Vec<(At, Wet)>> {
    let on_path: HashSet<At> = path.iter().map(|p| p.0).collect();
    if on_path.len() < path.len() {
        return None;
    }
    let mut top = i32::MAX;
    let mut bed = Vec::with_capacity(path.len());
    for &(at, floor) in path {
        let ceiling = spans(hollows, at).iter().find(|s| s[0] == floor)?[1];
        let sides = beside(at).into_iter().filter(|side| !on_path.contains(side) && !lake.contains_key(side));
        let banks = sides.filter_map(|side| floor_by(hollows, side, [floor, ceiling])).min().unwrap_or(floor);
        top = top.min(floor - 1).min(banks - 1);
        if top < level || floor - top > CUT {
            return None;
        }
        if bed.is_empty() && top < level + DROPS {
            return None;
        }
        bed.push((at, Wet { bed: top, top, was: floor, warm: 0.0 }));
    }
    // Where it comes out, and here and there besides, it's deeper.
    for (i, (at, w)) in bed.iter_mut().enumerate() {
        let is_pool = noise_over(seed ^ 0xCA51, at.0 as f32, at.1 as f32, 6.0) > POOLS;
        if SPRINGS.contains(&i) || is_pool {
            w.bed -= 1;
        }
    }
    Some(bed)
}

/// Make a stream wider here and there, where it stays in its bed.
fn widen(seed: u32, hollows: &Hollows, wet: &mut HashMap<At, Wet>, path: &[(At, Wet)]) {
    for &(at, here) in path {
        let w = wet[&at];
        for to in beside(at) {
            let wide = noise_over(seed ^ 0xCA50, to.0 as f32, to.1 as f32, 7.0) > -0.15;
            if !wide || wet.contains_key(&to) {
                continue;
            }
            let Some(span) = spans(hollows, to).iter().find(|s| (here.top + 1..=here.top + 2).contains(&s[0])) else {
                continue;
            };
            let stays = beside(to).into_iter().all(|side| {
                let is_bank = || floor_by(hollows, side, *span).is_none_or(|floor| floor > here.top);
                wet.get(&side).map_or_else(is_bank, |w| w.top == here.top)
            });
            if stays {
                wet.insert(to, Wet { was: span[0], ..w });
            }
        }
    }
}

/// Whether there's rock between all of it and what's hollow below.
fn is_tight(hollows: &Hollows, wet: &HashMap<At, Wet>) -> bool {
    wet.iter().all(|(&at, w)| {
        let is_below = |to: At| {
            let own = wet.get(&to).map(|w| w.was);
            spans(hollows, to).iter().any(|s| own != Some(s[0]) && s[0] < w.bed && s[1] >= w.bed - ROOF)
        };
        !is_below(at) && !beside(at).into_iter().any(is_below)
    })
}

/// Where the water of a lake leaves: in the rock around it, away from where it comes in.
fn cracks(hollows: &Hollows, lake: &HashSet<At>, wet: &HashMap<At, Wet>, level: i32, comes_in: At) -> Vec<IVec3> {
    let is_rock = |at: At| spans(hollows, at).iter().all(|s| !(s[0] - 1..=s[1] + 1).contains(&level));
    let around = lake.iter().flat_map(|&at| beside(at)).filter(|&at| !wet.contains_key(&at) && is_rock(at));
    let mut all: Vec<At> = around.collect::<HashSet<_>>().into_iter().collect();
    all.sort_by_key(|&at| Reverse(((10.0 * apart(at, comes_in)) as i32, at)));
    let mut cracks: Vec<At> = Vec::new();
    for at in all {
        if cracks.len() < CRACKS && cracks.iter().all(|&c| apart(c, at) > 4.0) {
            cracks.push(at);
        }
    }
    cracks.into_iter().map(|(x, z)| IVec3::new(x, level, z)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A passage that comes down to a round hall, whose floor is at 20.
    fn hall() -> (Hollows, Vec<(At, i32)>) {
        let columns = (-14..=14).flat_map(|x| (-14..=14).map(move |z| (x, z)));
        let round = |&at: &At| apart(at, (0, 0)) < 13.0;
        let floors: Vec<_> = columns.filter(round).map(|at| (at, 20 + (apart(at, (0, 0)) / 5.0) as i32)).collect();
        let mut hollows: Hollows = floors.iter().map(|&(at, floor)| (at, vec![[floor, 32]])).collect();
        for (x, z) in (10..60).flat_map(|x: i32| (-2i32..=2).map(move |z| (x, z))) {
            let floor = 22 + (x - 10) / 4 + i32::from(z.abs() == 2);
            hollows.entry((x, z)).or_insert(vec![[floor, floor + 4]]);
        }
        (hollows, floors)
    }

    #[test]
    fn a_stream_runs_down_to_a_lake_and_neither_runs_off() {
        let (mut hollows, floors) = hall();
        let water = CaveWater::find(1, &hollows, &floors, |_| false, true).expect("there's room");
        water.dig(&mut hollows);
        assert!(water.wet.values().any(|w| w.top - w.bed > 2), "it's deep");
        assert!(water.wet.keys().any(|at| at.0 > 30), "it comes from afar");
        for (&at, w) in &water.wet {
            for to in beside(at) {
                let lower = floor_by(&hollows, to, [w.bed, w.top + 1]).filter(|&floor| floor <= w.top);
                assert!(lower.is_none() || water.wet.contains_key(&to), "{at:?} runs off to {to:?}");
            }
        }
        for (p, _) in &water.springs {
            assert!(spans(&hollows, (p.x, p.z)).iter().all(|s| s[0] == p.y + 1), "{p} is under it");
        }
        assert!(water.cracks.iter().all(|p| p.y == water.lake.y && !hollows.contains_key(&(p.x, p.z))));
    }

    #[test]
    fn it_is_warm_only_where_it_would_freeze() {
        let (hollows, floors) = hall();
        let warm = |is_cold: bool| {
            let water = CaveWater::find(1, &hollows, &floors, |_| false, is_cold).expect("there's room");
            let at = |p: IVec3| water.wet[&(p.x, p.z)].warm;
            [at(water.springs[0].0), at(water.lake)]
        };
        assert_eq!(warm(false), [0.0; 2]);
        let [spring, lake] = warm(true);
        assert!(spring > lake && lake > 1.0, "{spring} {lake}");
    }

    #[test]
    fn there_is_no_lake_where_it_would_run_out() {
        let (mut hollows, floors) = hall();
        // A passage right under it.
        for x in -30..30 {
            hollows.entry((x, 0)).or_default().insert(0, [12, 17]);
        }
        assert!(CaveWater::find(1, &hollows, &floors, |_| false, true).is_none());
    }
}
