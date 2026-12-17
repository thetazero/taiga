//! Finds how far every corner of every block moves, fast: what spans many blocks is worked out with bigger cubes, each twice as
//! wide as the ones before, and the blocks themselves only have to make up for what those got wrong. What comes out is the
//! same as without them.

use rayon::prelude::*;
use std::sync::Arc;

pub(super) type Stiff = [[f32; 24]; 24];

const NONE: u32 = u32::MAX;
/// How many numbers one thread does at a time.
pub(super) const CHUNK: usize = 1 << 13;
/// How wide the strips of a layer are that are done at once, in cubes.
const STRIP: usize = 8;
/// There are no bigger cubes than when the world is so many wide.
const FEWEST: usize = 8;
/// How many times each size evens out what's next to each other, before and after the bigger ones, and the biggest.
const SMOOTH: usize = 2;
const SMOOTH_BIGGEST: usize = 10;
/// Which part of what's uneven each leaves to the bigger ones.
const LEAVES: f32 = 0.12;

pub(super) fn at_corner(c: usize) -> [usize; 3] {
    [c & 1, c >> 1 & 1, c >> 2 & 1]
}

/// A cube: how stiff it is, and the numbers of its corners.
pub(super) struct Cube {
    /// Its place, from x to z to y.
    pub at: usize,
    pub stiff: f32,
    /// Which of `mixed` it is, if it's not the same all through.
    mixed: u32,
    pub corners: [u32; 8],
}

/// All cubes of one size.
pub(super) struct Grid {
    /// How many there are along each axis.
    size: [usize; 3],
    pub cubes: Arc<Vec<Cube>>,
    mixed: Vec<Stiff>,
    /// Which can be done at once, one after another: from which cube to which.
    turns: [Vec<(usize, usize)>; 4],
    /// The number of each corner, by place, or `NONE`; and the other way around.
    number: Vec<u32>,
    pub spots: Vec<usize>,
    /// One over how stiff each corner is by itself, along each axis. 0 where it can't move.
    pub free: Vec<f32>,
    /// The fastest that anything swings back and forth.
    fastest: f32,
    goal: Vec<f32>,
    moved: Vec<f32>,
    left: Vec<f32>,
    step: Vec<f32>,
}

/// A pointer that threads may share, as no two of them write to the same place.
#[derive(Clone, Copy)]
struct Shared(*mut f32);
unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}
impl Shared {
    fn at(self, i: usize) -> *mut f32 {
        // Only used within the slice that it's of.
        unsafe { self.0.add(i) }
    }
}

impl Grid {
    /// `stiff` is how stiff each cube is, by place, or 0.
    fn new(size: [usize; 3], found: Vec<(usize, f32, u32)>, mixed: Vec<Stiff>) -> Self {
        let [wide, high, deep] = size;
        let (nw, nd) = (wide + 1, deep + 1);
        let spot = |i: usize, c: usize| {
            let (x, z, y) = (i % wide, i / wide % deep, i / (wide * deep));
            let [dx, dy, dz] = at_corner(c);
            ((y + dy) * nd + z + dz) * nw + x + dx
        };
        let mut number = vec![NONE; nw * nd * (high + 1)];
        for (i, ..) in &found {
            (0..8).for_each(|c| number[spot(*i, c)] = 0);
        }
        let mut spots = Vec::with_capacity(found.len() * 5 / 4);
        for (s, n) in number.iter_mut().enumerate() {
            if *n == 0 {
                *n = spots.len() as u32;
                spots.push(s);
            }
        }
        let cubes: Vec<Cube> = found
            .par_iter()
            .map(|&(at, stiff, mixed)| Cube { at, stiff, mixed, corners: std::array::from_fn(|c| number[spot(at, c)]) })
            .collect();
        // Those that share corners take turns.
        let mut turns: [Vec<(usize, usize)>; 4] = Default::default();
        let mut from = 0;
        let strip = |c: &Cube| (c.at / (wide * deep), c.at / wide % deep / STRIP);
        while from < cubes.len() {
            let (y, z) = strip(&cubes[from]);
            let to = from + cubes[from..].iter().take_while(|c| strip(c) == (y, z)).count();
            turns[y % 2 * 2 + z % 2].push((from, to));
            from = to;
        }
        let count = 3 * spots.len();
        let some = || vec![0.0f32; count];
        Self {
            size,
            cubes: Arc::new(cubes),
            mixed,
            turns,
            number,
            free: some(),
            fastest: 0.0,
            goal: some(),
            moved: some(),
            left: some(),
            step: some(),
            spots,
        }
    }

    pub fn place_of(&self, spot: usize) -> [usize; 3] {
        let (nw, nd) = (self.size[0] + 1, self.size[2] + 1);
        [spot % nw, spot / (nw * nd), spot / nw % nd]
    }

    fn set_free(&mut self, k: &Stiff, fixed: &[bool]) {
        let mut own = vec![0.0f32; fixed.len()];
        for cube in self.cubes.iter() {
            for (c, n) in cube.corners.iter().enumerate() {
                for d in 0..3 {
                    let q = 3 * c + d;
                    own[3 * *n as usize + d] +=
                        if cube.mixed == NONE { cube.stiff * k[q][q] } else { self.mixed[cube.mixed as usize][q][q] };
                }
            }
        }
        let free = own.par_iter().zip(fixed).map(|(o, f)| if *f || *o <= 0.0 { 0.0 } else { 1.0 / o });
        self.free = free.collect();
    }

    /// What pulls on each corner when they're moved like this.
    pub fn pulls(&self, k: &Stiff, moved: &[f32], out: &mut [f32]) {
        assert!(moved.len() == 3 * self.spots.len() && out.len() == moved.len());
        out.par_chunks_mut(CHUNK).for_each(|o| o.fill(0.0));
        let out = Shared(out.as_mut_ptr());
        for turn in &self.turns {
            turn.par_iter().for_each(|&(from, to)| {
                for cube in &self.cubes[from..to] {
                    let (k, by) =
                        if cube.mixed == NONE { (k, cube.stiff) } else { (&self.mixed[cube.mixed as usize], 1.0) };
                    let mut sum = [0.0f32; 24];
                    for (c, n) in cube.corners.iter().enumerate() {
                        for d in 0..3 {
                            let by = moved[3 * *n as usize + d] * by;
                            for (s, k) in sum.iter_mut().zip(&k[3 * c + d]) {
                                *s += k * by;
                            }
                        }
                    }
                    for (c, n) in cube.corners.iter().enumerate() {
                        for d in 0..3 {
                            // SAFETY: cubes of one turn that are done by different threads are in different strips or
                            // layers with another in between, so they share no corner.
                            unsafe { *out.at(3 * *n as usize + d) += sum[3 * c + d] };
                        }
                    }
                }
            });
        }
    }

    /// How fast what swings the fastest does, a bit over.
    fn find_fastest(&mut self, k: &Stiff) {
        if self.mixed.is_empty() {
            // No faster than a single cube does.
            let mut way: [f32; 24] = std::array::from_fn(|i| (i * 7 % 11) as f32 - 5.0);
            for _ in 0..100 {
                let out: [f32; 24] = std::array::from_fn(|p| (0..24).map(|q| k[p][q] * way[q]).sum::<f32>() / k[p][p]);
                self.fastest = out.iter().fold(0.0, |a, o| a.max(o.abs()));
                way = out.map(|o| o / self.fastest);
            }
            self.fastest *= 1.02;
            return;
        }
        let mut way: Vec<f32> = (0..self.free.len()).map(|i| ((i * 7919 % 1013) as f32 / 1013.0) - 0.5).collect();
        let mut out = vec![0.0; way.len()];
        let mut fastest = 1.0f64;
        for _ in 0..12 {
            way.iter_mut().zip(&self.free).for_each(|(w, f)| *w *= f32::from(*f > 0.0));
            self.pulls(k, &way, &mut out);
            out.iter_mut().zip(&self.free).for_each(|(o, f)| *o *= f);
            let long = |v: &[f32]| dot(v, v).sqrt().max(1e-30);
            fastest = long(&out) / long(&way);
            let by = (1.0 / long(&out)) as f32;
            way.iter_mut().zip(&out).for_each(|(w, o)| *w = o * by);
        }
        self.fastest = fastest as f32 * 1.15;
    }

    /// Even out `moved` so many times, so that it's nearer to what `goal` asks for (Chebyshev's way).
    fn smooth(&mut self, k: &Stiff, times: usize, leaves: f32, from_nothing: bool) {
        let (high, low) = (self.fastest, self.fastest * leaves);
        let (mid, half) = ((high + low) / 2.0, (high - low) / 2.0);
        let mut rate = half / mid;
        let mut moved = std::mem::take(&mut self.moved);
        let mut left = std::mem::take(&mut self.left);
        let mut step = std::mem::take(&mut self.step);
        for n in 0..times {
            let is_nothing = n == 0 && from_nothing;
            if !is_nothing {
                self.pulls(k, &moved, &mut left);
            }
            let (keep, by) = if n == 0 {
                (0.0, 1.0 / mid)
            } else {
                let next = 1.0 / (2.0 * mid / half - rate);
                let both = (next * rate, 2.0 * next / half);
                rate = next;
                both
            };
            moved
                .par_chunks_mut(CHUNK)
                .zip(step.par_chunks_mut(CHUNK))
                .zip(left.par_chunks(CHUNK))
                .zip(self.goal.par_chunks(CHUNK))
                .zip(self.free.par_chunks(CHUNK))
                .for_each(|((((m, s), l), g), f)| {
                    for i in 0..m.len() {
                        let off = if is_nothing { g[i] } else { g[i] - l[i] };
                        s[i] = if n == 0 { by * f[i] * off } else { keep * s[i] + by * f[i] * off };
                        m[i] = if is_nothing { s[i] } else { m[i] + s[i] };
                    }
                });
        }
        (self.moved, self.left, self.step) = (moved, left, step);
    }
}

pub(super) fn dot(a: &[f32], b: &[f32]) -> f64 {
    let part = |(a, b): (&[f32], &[f32])| {
        a.chunks(16)
            .zip(b.chunks(16))
            .map(|(a, b)| f64::from(a.iter().zip(b).map(|(a, b)| a * b).sum::<f32>()))
            .sum::<f64>()
    };
    a.par_chunks(CHUNK).zip(b.par_chunks(CHUNK)).map(part).sum()
}

/// What each corner of a cube that's half as wide, and in this one of its corners, gets from each corner of the whole.
fn parts(child: usize) -> [[f32; 8]; 8] {
    let from = at_corner(child);
    std::array::from_fn(|f| {
        let to = at_corner(f);
        std::array::from_fn(|c| {
            let far = at_corner(c);
            let part = |d: usize| {
                let at = (from[d] + to[d]) as f32 / 2.0;
                if far[d] == 1 { at } else { 1.0 - at }
            };
            part(0) * part(1) * part(2)
        })
    })
}

/// How stiff a cube is made by one half as wide in it.
fn widen(k: &Stiff, parts: &[[f32; 8]; 8]) -> Stiff {
    let mut half = [[0.0f32; 24]; 24];
    for (f, row) in parts.iter().enumerate() {
        for (c, &part) in row.iter().enumerate().filter(|(_, p)| **p != 0.0) {
            for d in 0..3 {
                for (h, k) in half[3 * c + d].iter_mut().zip(&k[3 * f + d]) {
                    *h += part * k;
                }
            }
        }
    }
    let mut whole = [[0.0f32; 24]; 24];
    for (whole, half) in whole.iter_mut().zip(&half) {
        for (f, row) in parts.iter().enumerate() {
            for (c, &part) in row.iter().enumerate() {
                for d in 0..3 {
                    whole[3 * c + d] += part * half[3 * f + d];
                }
            }
        }
    }
    whole
}

/// The same cubes in all sizes, the smallest first.
pub(super) struct Grids {
    k: Stiff,
    all: Vec<Grid>,
}

impl Grids {
    /// `stiff` is how stiff each block is, by place, or 0 if there's none. `fixed` says which corners can't move, along each
    /// axis, once they have numbers.
    pub fn new(
        k: Stiff,
        size: [usize; 3],
        solid: &[usize],
        stiff: impl Fn(usize) -> f32 + Sync,
        fixed: impl FnOnce(&Grid) -> Vec<bool>,
        has_bigger: bool,
    ) -> Self {
        let found = solid.par_iter().map(|&i| (i, stiff(i), NONE)).collect();
        let mut first = Grid::new(size, found, Vec::new());
        let mut fixed = fixed(&first);
        first.set_free(&k, &fixed);
        let mut all = vec![first];
        let parts: [_; 8] = std::array::from_fn(parts);
        let even: [Stiff; 8] = std::array::from_fn(|c| widen(&k, &parts[c]));
        while has_bigger && all.last().expect("there's one").size[0] >= 2 * FEWEST {
            let bigger = {
                let last = all.last_mut().expect("there's one");
                last.find_fastest(&k);
                let bigger = Self::bigger(last, &parts, &even);
                fixed = Self::fixed(last, &fixed, &bigger);
                bigger
            };
            all.push(bigger);
            all.last_mut().expect("it was added").set_free(&k, &fixed);
        }
        if has_bigger {
            all.last_mut().expect("there's one").find_fastest(&k);
        }
        Self { k, all }
    }

    pub fn blocks(&self) -> &Grid {
        &self.all[0]
    }

    pub fn pulls(&self, moved: &[f32], out: &mut [f32]) {
        self.all[0].pulls(&self.k, moved, out);
    }

    /// Cubes that are twice as wide, and exactly as stiff as what's in them.
    fn bigger(small: &Grid, parts: &[[[f32; 8]; 8]; 8], even: &[Stiff; 8]) -> Grid {
        let [wide, high, deep] = small.size;
        let size = small.size.map(|s| s.div_ceil(2));
        let mut within = vec![[NONE; 8]; size[0] * size[1] * size[2]];
        for (n, cube) in small.cubes.iter().enumerate() {
            let (x, z, y) = (cube.at % wide, cube.at / wide % deep, cube.at / (wide * deep));
            debug_assert!(y < high);
            let at = (y / 2 * size[2] + z / 2) * size[0] + x / 2;
            within[at][x % 2 + 2 * (y % 2) + 4 * (z % 2)] = n as u32;
        }
        let there: Vec<_> = within.iter().enumerate().filter(|(_, w)| w.iter().any(|n| *n != NONE)).collect();
        let is_even = |w: &[u32; 8]| {
            let of = |n: u32| small.cubes.get(n as usize).filter(|c| c.mixed == NONE).map(|c| c.stiff);
            of(w[0]).filter(|first| w[1..].iter().all(|&n| of(n) == Some(*first)))
        };
        let mut uneven = Vec::new();
        let found = there
            .iter()
            .map(|(at, w)| match is_even(w) {
                Some(stiff) => (*at, 2.0 * stiff, NONE),
                None => {
                    uneven.push(**w);
                    (*at, 0.0, uneven.len() as u32 - 1)
                }
            })
            .collect();
        let mix = |w: &[u32; 8]| {
            let mut sum = [[0.0f32; 24]; 24];
            for (c, &n) in w.iter().enumerate().filter(|(_, n)| **n != NONE) {
                let cube = &small.cubes[n as usize];
                let (k, by) = if cube.mixed == NONE {
                    (even[c], cube.stiff)
                } else {
                    (widen(&small.mixed[cube.mixed as usize], &parts[c]), 1.0)
                };
                for (sum, k) in sum.iter_mut().flatten().zip(k.iter().flatten()) {
                    *sum += k * by;
                }
            }
            sum
        };
        Grid::new(size, found, uneven.par_iter().map(mix).collect())
    }

    /// Which corners of the bigger cubes can't move: where those of the smaller ones can't.
    fn fixed(small: &Grid, fixed: &[bool], big: &Grid) -> Vec<bool> {
        let (nw, nd) = (small.size[0] + 1, small.size[2] + 1);
        let mut out = vec![false; 3 * big.spots.len()];
        for (n, &s) in big.spots.iter().enumerate() {
            let [x, y, z] = big.place_of(s);
            let is_edge = [x == 0 || x == big.size[0], y == 0, z == 0 || z == big.size[2]];
            // There may be one more than fits in what's twice as small.
            let at = [2 * x, 2 * y, 2 * z];
            let is_in = (0..3).all(|d| at[d] <= small.size[d]);
            let same = if is_in { small.number[(at[1] * nd + at[2]) * nw + at[0]] } else { NONE };
            for d in 0..3 {
                out[3 * n + d] = if same == NONE { is_edge[d] } else { fixed[3 * same as usize + d] };
            }
        }
        out
    }

    /// About how far the corners have to move to make up for what's `left`, into `eased`.
    pub fn ease(&mut self, left: &[f32], eased: &mut [f32]) {
        if self.all.len() == 1 {
            let free = self.all[0].free.par_chunks(CHUNK);
            eased.par_chunks_mut(CHUNK).zip(left.par_chunks(CHUNK)).zip(free).for_each(|((e, l), f)| {
                e.iter_mut().zip(l).zip(f).for_each(|((e, l), f)| *e = l * f);
            });
            return;
        }
        self.all[0].goal.copy_from_slice(left);
        Self::cycle(&self.k, &mut self.all);
        eased.copy_from_slice(&self.all[0].moved);
    }

    fn cycle(k: &Stiff, grids: &mut [Grid]) {
        let (first, bigger) = grids.split_first_mut().expect("there's one");
        let Some(next) = bigger.first_mut() else {
            first.smooth(k, SMOOTH_BIGGEST, 0.03, true);
            return;
        };
        first.smooth(k, SMOOTH, LEAVES, true);
        let mut left = std::mem::take(&mut first.left);
        first.pulls(k, &first.moved, &mut left);
        let goal = first.goal.par_chunks(CHUNK).zip(first.free.par_chunks(CHUNK));
        left.par_chunks_mut(CHUNK).zip(goal).for_each(|(l, (g, f))| {
            for i in 0..l.len() {
                l[i] = if f[i] > 0.0 { g[i] - l[i] } else { 0.0 };
            }
        });
        // Each corner of the bigger ones takes what's left around it.
        let (nw, nd, high) = (first.size[0] + 1, first.size[2] + 1, first.size[1] + 1);
        {
            let (spots, size, free) = (&next.spots, next.size, &next.free);
            let number = &first.number;
            next.goal.par_chunks_mut(3 * 256).enumerate().for_each(|(i, goal)| {
                for (n, goal) in goal.chunks_mut(3).enumerate() {
                    let n = 256 * i + n;
                    let s = spots[n];
                    let (bw, bd) = (size[0] + 1, size[2] + 1);
                    let (x, y, z) = (2 * (s % bw), 2 * (s / (bw * bd)), 2 * (s / bw % bd));
                    let mut sum = [0.0f32; 3];
                    for y_ in y.saturating_sub(1)..(y + 2).min(high) {
                        for z_ in z.saturating_sub(1)..(z + 2).min(nd) {
                            for x_ in x.saturating_sub(1)..(x + 2).min(nw) {
                                let m = number[(y_ * nd + z_) * nw + x_];
                                if m != NONE {
                                    let away = u32::from(x_ != x) + u32::from(y_ != y) + u32::from(z_ != z);
                                    let part = 1.0 / (1 << away) as f32;
                                    (0..3).for_each(|d| sum[d] += part * left[3 * m as usize + d]);
                                }
                            }
                        }
                    }
                    (0..3).for_each(|d| goal[d] = if free[3 * n + d] > 0.0 { sum[d] } else { 0.0 });
                }
            });
        }
        first.left = left;
        Self::cycle(k, bigger);
        let next = &bigger[0];
        // And each of the smaller ones goes along with those around it.
        let (bw, bd) = (next.size[0] + 1, next.size[2] + 1);
        let (spots, free) = (&first.spots, &first.free);
        first.moved.par_chunks_mut(3 * 1024).enumerate().for_each(|(i, moved)| {
            for (n, moved) in moved.chunks_mut(3).enumerate() {
                let n = 1024 * i + n;
                let s = spots[n];
                let (x, y, z) = (s % nw, s / (nw * nd), s / nw % nd);
                let mut sum = [0.0f32; 3];
                let mut count = 0.0;
                for y_ in y / 2..=y.div_ceil(2) {
                    for z_ in z / 2..=z.div_ceil(2) {
                        for x_ in x / 2..=x.div_ceil(2) {
                            let m = 3 * next.number[(y_ * bd + z_) * bw + x_] as usize;
                            (0..3).for_each(|d| sum[d] += next.moved[m + d]);
                            count += 1.0;
                        }
                    }
                }
                for d in 0..3 {
                    if free[3 * n + d] > 0.0 {
                        moved[d] += sum[d] / count;
                    }
                }
            }
        });
        first.smooth(k, SMOOTH, LEAVES, false);
    }
}
