//! How much water goes from chunk to chunk.
//!
//! Water only moves in loaded chunks. The others are paused, and keep how much goes over their borders. So where a river
//! comes from one that's paused, as much comes in as when it last moved there.
//!
//! A chunk that's generated gets that from the plan of its rivers, but by chunks that there are already, it's what they say.
//! From then on it's only what really flows, and the plan is never asked again.

use crate::World;
use crate::chunk::{ChunkPos, SIZE, all_columns};
use crate::noise::along;
use crate::rivers::{Run, half};
use crate::water::{PART, SIDES};
use glam::{IVec2, Vec2};

/// How far from where a river crosses a border water is of that river, in blocks.
const WIDEST: i32 = 24;

/// Where water goes over the border of a chunk.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Crossing {
    /// The x or z along the border, from the corner of the chunk.
    pub along: i32,
    /// About how high.
    pub y: i32,
    /// How much comes in, in blocks per second, or less than 0 if it leaves.
    pub flow: f32,
}

/// Over each border of a chunk, as in `SIDES`.
pub(crate) type Borders = [Vec<Crossing>; 4];

/// How much water goes along x and z in the columns of a chunk that have a current, in sixteenths of a block per second. So
/// a river runs as soon as water moves there, rather than piling up until it does.
pub(crate) type Within = Vec<(u8, [i8; 2])>;

const PARTS: f32 = 16.0;

/// One of `Within`, unless there's hardly a current.
pub(crate) fn current((x, z): (i32, i32), flow: Vec2) -> Option<(u8, [i8; 2])> {
    let flow = flow * PARTS;
    let flow = [flow.x, flow.y].map(|v| v.round().clamp(-127.0, 127.0) as i8);
    (flow != [0; 2]).then_some(((x * SIZE + z) as u8, flow))
}

/// How much goes through a column.
pub(crate) fn current_at(within: &Within, (x, z): (i32, i32)) -> Vec2 {
    let found = within.binary_search_by_key(&((x * SIZE + z) as u8), |c| c.0);
    found.map_or(Vec2::ZERO, |i| Vec2::from(within[i].1.map(f32::from)) / PARTS)
}

/// Whether water goes about the same in a chunk as before. It always changes a bit, which isn't worth saving that for.
pub(crate) fn goes_about_as(a: &Within, b: &Within) -> bool {
    /// How much of all that goes that may be, and in sixteenths of a block per second.
    const PART_OF: f32 = 0.25;
    const AT_LEAST: f32 = 16.0;
    let size = |all: &Within| all.iter().map(|c| Vec2::from(c.1.map(f32::from)).length()).sum::<f32>();
    let apart: f32 = all_columns().map(|c| (current_at(a, c) - current_at(b, c)).length() * PARTS).sum();
    apart <= size(a).max(size(b)) * PART_OF + AT_LEAST
}

/// The currents of rivers as they're planned.
pub(crate) fn planned_within(pos: ChunkPos, runs: &[Run]) -> Within {
    let corner = Vec2::new(pos.x as f32, pos.z as f32) * SIZE as f32;
    let of = |(x, z): (i32, i32)| {
        let p = corner + Vec2::new(x as f32, z as f32) + 0.5;
        let away = |run: &&Run| p.distance(run.from.lerp(run.to, along([run.from, run.to], p)));
        let run = runs.iter().filter(|r| r.from != r.to).min_by(|a, b| away(a).total_cmp(&away(b)))?;
        let half = half(run.flow as f32);
        let flow = (run.to - run.from).normalize() * run.flow as f32 * PART / (2.0 * half);
        current((x, z), flow).filter(|_| away(&run) < half)
    };
    all_columns().filter_map(of).collect()
}

/// The border of the chunk next to it that's the same.
pub(crate) fn opposite(side: usize) -> usize {
    side ^ 1
}

pub(crate) fn beside(pos: ChunkPos, side: usize) -> ChunkPos {
    ChunkPos::new(pos.x + SIDES[side].x, pos.z + SIDES[side].y)
}

/// The same, seen from the other side.
pub(crate) fn turned(crossings: &[Crossing]) -> Vec<Crossing> {
    crossings.iter().map(|c| Crossing { flow: -c.flow, ..*c }).collect()
}

/// The column in a chunk that's by a border.
pub(crate) fn column_at(pos: ChunkPos, side: usize, along: i32) -> IVec2 {
    let corner = IVec2::new(pos.x, pos.z) * SIZE;
    corner
        + match side {
            0 => IVec2::new(SIZE - 1, along),
            1 => IVec2::new(0, along),
            2 => IVec2::new(along, SIZE - 1),
            _ => IVec2::new(along, 0),
        }
}

/// Whether more comes in than leaves close to somewhere along a border.
fn comes_in(crossings: &[Crossing], along: i32) -> bool {
    crossings.iter().map(|c| c.flow / (1.0 + ((c.along - along) as f32).powi(2))).sum::<f32>() > 0.0
}

/// Whether it's a river coming in that's closest, rather than one that leaves, given how far away each crossing is and how
/// much comes in there.
pub(crate) fn is_by_incoming(crossings: impl Iterator<Item = (IVec2, f32)>) -> bool {
    let close = crossings.map(|(away, flow)| (away.length_squared(), flow > 0.0)).filter(|c| c.0 < WIDEST * WIDEST);
    // Where one only just leaves and comes back, it has to be able to leave.
    close.min().is_some_and(|(_, comes)| comes)
}

/// What goes over a border without eddies, where some of a river goes the other way: that's taken off the rest of it.
/// Doing that again changes nothing.
pub(crate) fn net(crossings: &[Crossing]) -> Vec<Crossing> {
    let all: Vec<_> = crossings.iter().map(|c| (c, comes_in(crossings, c.along))).collect();
    let is_eddy = |c: &Crossing, comes: bool| (c.flow > 0.0) != comes;
    let share = [false, true].map(|way| {
        let sum = |eddies: bool| -> f32 {
            let these = all.iter().filter(|&&(c, comes)| comes == way && is_eddy(c, comes) == eddies);
            these.map(|(c, _)| c.flow.abs()).sum()
        };
        let river = sum(false);
        if river > 0.0 { (1.0 - sum(true) / river).max(0.0) } else { 0.0 }
    });
    let rivers = all.iter().filter(|&&(c, comes)| !is_eddy(c, comes));
    rivers.map(|&(c, comes)| Crossing { flow: c.flow * share[usize::from(comes)], ..*c }).collect()
}

/// What's known of a border where water has stopped moving on the other side, given what it was and what crosses it now:
/// as much still comes in, and only what leaves is as it is now.
pub(crate) fn beyond_paused(known: &[Crossing], now: &[Crossing]) -> Vec<Crossing> {
    let coming = known.iter().filter(|c| c.flow > 0.0);
    let leaving = now.iter().filter(|c| c.flow < 0.0 && !comes_in(known, c.along));
    coming.chain(leaving).copied().collect()
}

/// Whether two that were noted of the same border are about the same. How much goes over it always changes a bit, which isn't
/// worth saving a chunk for.
fn is_about(a: &[Crossing], b: &[Crossing]) -> bool {
    /// How much of all that goes over it that may be, and in blocks per second.
    const PART_OF: f32 = 0.05;
    const AT_LEAST: f32 = 0.02;
    let size = |all: &[Crossing]| all.iter().map(|c| c.flow.abs()).sum::<f32>();
    let close = size(a).max(size(b)) * PART_OF + AT_LEAST;
    let at = |all: &[Crossing], c: &Crossing| -> f32 {
        all.iter().filter(|o| (o.along, o.y) == (c.along, c.y)).map(|o| o.flow).sum()
    };
    let all = |all: &[Crossing]| all.iter().map(|c| c.flow).sum::<f32>();
    (all(a) - all(b)).abs() <= close && a.iter().chain(b).all(|c| (at(a, c) - at(b, c)).abs() <= close)
}

/// The columns on the way from one point to another, each right beside the last.
fn columns_along(from: Vec2, to: Vec2) -> Vec<IVec2> {
    let (mut at, end) = (from.floor().as_ivec2(), to.floor().as_ivec2());
    let (way, step) = (to - from, (end - at).signum());
    // How much of the way it is to the next column along x and z.
    let next = |at: i32, step: i32, from: f32, way: f32| {
        if step == 0 { f32::INFINITY } else { ((at + step.max(0)) as f32 - from) / way }
    };
    let mut columns = vec![at];
    while at != end {
        let x = if at.x == end.x { f32::INFINITY } else { next(at.x, step.x, from.x, way.x) };
        let z = if at.y == end.y { f32::INFINITY } else { next(at.y, step.y, from.y, way.y) };
        if x <= z {
            at.x += step.x
        } else {
            at.y += step.y
        }
        columns.push(at);
    }
    columns
}

/// Where rivers cross the borders of a chunk as they're planned, given how high water is in its columns.
pub(crate) fn planned(pos: ChunkPos, runs: &[Run], level: impl Fn(i32, i32) -> i32) -> Borders {
    let mut borders = Borders::default();
    let corner = IVec2::new(pos.x, pos.z) * SIZE;
    let is_here = |c: IVec2| (c - corner).min_element() >= 0 && (c - corner).max_element() < SIZE;
    for run in runs {
        let mut cross = |here: IVec2, there: IVec2, flow: f32| {
            let side = SIDES.iter().position(|s| here + s == there).expect("they're side by side");
            let within = here - corner;
            let along = if side < 2 { within.y } else { within.x };
            borders[side].push(Crossing { along, y: level(within.x, within.y), flow });
        };
        let flow = run.flow as f32 * PART;
        for pair in columns_along(run.from, run.to).windows(2) {
            match (is_here(pair[0]), is_here(pair[1])) {
                (false, true) => cross(pair[1], pair[0], flow),
                (true, false) => cross(pair[0], pair[1], -flow),
                _ => {}
            }
        }
    }
    borders
}

impl World {
    /// What goes over the borders of a chunk that was just generated: by those that there are, as they have it.
    pub(crate) fn add_borders(&mut self, pos: ChunkPos, mut planned: Borders) {
        for (side, border) in planned.iter_mut().enumerate() {
            if let Some(known) = self.borders.get(&beside(pos, side)) {
                *border = turned(&known[opposite(side)]);
            }
        }
        self.borders.or_insert(pos, planned);
    }

    /// Note what goes over a border now, for the chunks on both sides of it.
    pub(crate) fn note_border(&mut self, pos: ChunkPos, side: usize, crossings: Vec<Crossing>) {
        let other = beside(pos, side);
        for (pos, side, crossings) in [(other, opposite(side), turned(&crossings)), (pos, side, crossings)] {
            if self.borders.get(&pos).is_some_and(|b| !is_about(&b[side], &crossings)) {
                self.borders.or_default(pos)[side] = crossings;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_planned_river_has_a_current_in_its_bed() {
        let run = Run { from: Vec2::new(-5.0, 8.0), to: Vec2::new(20.0, 8.0), flow: 16 };
        let within = planned_within(ChunkPos::new(0, 0), &[run]);
        assert!(within.is_sorted());
        // All of it goes by each line across.
        for x in 0..SIZE {
            let all: Vec2 = (0..SIZE).map(|z| current_at(&within, (x, z))).sum();
            assert!((all.x - 16.0 * PART).abs() < 1.5 && all.y == 0.0, "{all}");
        }
        assert_eq!(current_at(&within, (3, 1)), Vec2::ZERO);
    }

    #[test]
    fn currents_are_noted_again_once_they_are_others() {
        let river = |by: i8| -> Within { (0..64).map(|i| (i, [by, 0])).collect() };
        assert!(goes_about_as(&river(20), &river(22)));
        assert!(!goes_about_as(&river(20), &river(2)), "dammed");
        assert!(!goes_about_as(&river(20), &river(-20)), "the other way");
        assert!(!goes_about_as(&Within::new(), &river(20)), "led there");
    }

    fn at(along: i32, flow: f32) -> Crossing {
        Crossing { along, y: 60, flow }
    }

    #[test]
    fn planned_rivers_come_in_and_leave_as_much() {
        let run = |from: Vec2, to: Vec2| Run { from, to, flow: 4 };
        // Over a corner of the chunk beside it, and on.
        let runs =
            [run(Vec2::new(12.5, 14.2), Vec2::new(17.5, 17.5)), run(Vec2::new(17.5, 17.5), Vec2::new(40.0, 20.0))];
        let of = |x, z| planned(ChunkPos::new(x, z), &runs, |_, _| 60);
        let sum = |b: &Borders| b.iter().flatten().map(|c| c.flow).sum::<f32>();
        assert_eq!(sum(&of(0, 0)), -4.0 * PART);
        assert_eq!(sum(&of(1, 1)), 0.0);
        assert_eq!(sum(&of(2, 1)), 4.0 * PART);
        // Both sides of each border agree.
        for (x, z) in (0..3).flat_map(|x| (0..2).map(move |z| (x, z))) {
            for side in 0..4 {
                let other = beside(ChunkPos::new(x, z), side);
                assert_eq!(of(x, z)[side], turned(&of(other.x, other.z)[opposite(side)]));
            }
        }
    }

    #[test]
    fn a_river_comes_in_by_all_of_its_bed() {
        let river = [at(2, 0.5), at(3, 2.0), at(4, -0.1), at(12, -3.0)];
        assert!([0, 2, 3, 4, 5].iter().all(|&along| comes_in(&river, along)));
        assert!([11, 12, 15].iter().all(|&along| !comes_in(&river, along)));
        assert!(!comes_in(&[], 3));
        // As much as really does.
        let all: f32 = net(&river).iter().filter(|c| c.flow > 0.0).map(|c| c.flow).sum();
        assert!((all - 2.4).abs() < 1e-5, "{all}");
        // The same from the other side, and if it's done again.
        assert_eq!(net(&turned(&river)), turned(&net(&river)));
        assert_eq!(net(&net(&river)), net(&river));
    }

    #[test]
    fn as_much_comes_from_a_paused_chunk_however_often_it_is_noted() {
        let mut known = vec![at(4, 10.0), at(14, -3.0)];
        for _ in 0..100 {
            known = beyond_paused(&known, &[at(3, -0.1), at(14, -2.0)]);
        }
        assert_eq!(known, [at(4, 10.0), at(14, -2.0)]);
    }

    #[test]
    fn a_river_is_one_across_the_corner_of_a_chunk() {
        let river = |x, z| [(IVec2::new(x, z), 5.0), (IVec2::new(x + 9, z), -5.0)].into_iter();
        assert!(is_by_incoming(river(3, 0)) && is_by_incoming(river(-3, 2)));
        assert!(!is_by_incoming(river(-8, 0)), "the other is closer");
        assert!(!is_by_incoming(river(30, 0)), "it's far away");
    }

    #[test]
    fn only_real_changes_are_noted() {
        let river = [at(3, 10.0), at(4, 10.0)];
        assert!(is_about(&river, &[at(3, 10.3), at(4, 9.8)]));
        assert!(!is_about(&river, &[at(3, 5.0), at(4, 15.0)]), "elsewhere");
        assert!(!is_about(&river, &[at(3, 9.0), at(4, 9.0)]), "less");
        assert!(!is_about(&river, &[Crossing { y: 50, ..at(3, 10.0) }, at(4, 10.0)]), "lower");
        assert!(!is_about(&[at(3, PART)], &[]), "a small spring");
    }
}
