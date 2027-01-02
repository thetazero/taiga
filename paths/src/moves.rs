//! Which steps a body can take from where it is, and what each costs, in tenths of blocks.

use crate::footing::{Spot, Treads, filled, fits};
use crate::overland::{Key, STANDS};
use crate::{Gait, Ground, center, clearing_time};
use glam::{IVec3, Vec3};
use std::cell::RefCell;
use taiga_chunks::chunk_manager::DEEPEST_SNOW;
use taiga_chunks::lookup::Lookup;
use taiga_matter::bodies::{SAFE_FALL, STEP, cells_between, columns_between};
use taiga_matter::hash::HashSet;
use taiga_matter::places::{PlaceSet, Places, same};
use taiga_matter::{Block, FLAT_SIDES, Point};

/// How far down they go at once, in blocks.
pub(crate) const DOWN: i32 = 4;
/// What a second of digging is worth in tenths of blocks of walking, and getting closer to what it flees from.
const DIGGING: f32 = 40.0;
const NEARS: u32 = 60;
/// How full the topmost block of water has to be for them to swim as high up as `footing` has it. In less, they're lower
/// down or stand on the bottom.
const AFLOAT_IN: f32 = 0.8;
/// Half as wide as any of them is, with some room.
const HALF: f32 = 0.46;

/// How a body with some gait gets from one cell to the next. Those that swim, fly or dig go by the blocks.
pub(crate) struct Moves<'a> {
    pub ground: Ground<'a>,
    pub gait: &'a Gait,
    blocks: Lookup<'a>,
    pub treads: Treads<'a>,
    /// What's known of `work`.
    worked: RefCell<Places<IVec3, Option<u32>>>,
}

impl<'a> Moves<'a> {
    pub fn new(ground: Ground<'a>, gait: &'a Gait) -> Self {
        Self {
            ground,
            gait,
            blocks: Lookup::new(ground.chunks),
            treads: Treads::new(ground),
            worked: RefCell::default(),
        }
    }

    /// How much of a cell is in the way, from the bottom.
    pub fn filled(&self, p: IVec3) -> f32 {
        let Some(block) = self.blocks.at(p).filter(|_| p.y >= 0) else { return 1.0 };
        if self.gait.fits_flaps && block.is_flap() { 0.0 } else { filled(block) }
    }

    fn is_water(&self, p: IVec3) -> bool {
        self.blocks.at(p).is_some_and(Block::is_water)
    }

    /// Whether a fish or a bird gets through a cell.
    fn is_free(&self, p: IVec3) -> bool {
        if self.gait.flies { !self.ground.stops_flight(p) } else { self.is_water(p) }
    }

    /// How high it stands in a cell, or swims, if it can.
    pub fn floor(&self, p: IVec3) -> Option<f32> {
        self.treads.at(p).filter(|spot| self.gait.fits_flaps || !spot.is_flap()).map(Spot::height)
    }

    /// How far up it gets from a cell, which may be of water.
    pub fn leaps_from(&self, p: IVec3, is_wet: bool) -> f32 {
        match is_wet {
            false => self.gait.leaps,
            true if self.ground.chunks.fill(p) >= AFLOAT_IN => self.gait.leaps_out,
            true => self.gait.leaps_from_shallows,
        }
    }

    /// What it takes to get a cell out of the way.
    pub fn work(&self, p: IVec3) -> Option<u32> {
        let claws = self.gait.claws.as_ref()?;
        let time = || clearing_time(self.ground.chunks, p, claws).map(|t| (t * DIGGING) as u32);
        *self.worked.borrow_mut().entry(p).or_insert_with(time)
    }

    /// What's in the way from one cell, where it's at a height, to another where it'll be at another.
    pub fn in_the_way(&self, from: (IVec3, f32), to: (IVec3, f32)) -> impl Iterator<Item = IVec3> {
        let top = (from.1.max(to.1) + self.gait.tall - 0.02).ceil() as i32;
        // Also as it steps up, its head is still over where it was.
        let above = if to.1 > from.1 { from.0.y + 1..top } else { 0..0 };
        // It may stand on what's in the cell, or else has to get that out of the way.
        let there = to.0.y + i32::from(to.1 > to.0.y as f32)..top;
        let cells = above.map(move |y| from.0.with_y(y)).chain(there.map(move |y| to.0.with_y(y)));
        cells.filter(|p| self.filled(*p) > 0.0)
    }

    /// What it costs to be somewhere, if it would be.
    pub fn cost(&self, p: IVec3) -> Option<u32> {
        let at = center(p);
        let shuns = self.gait.shuns.iter().any(|(p, far)| p.distance(at) < *far);
        if shuns {
            return None;
        }
        let nears = self.gait.flees.is_some_and(|(from, far)| from.distance(at) < far - 1.0);
        // Nobody walks into a fire, or lava, which may be deep.
        if self.ground.chunks.at(p).is_some_and(Block::burns_bodies) {
            return None;
        }
        let is_wet = self.is_water(p);
        let runs = || self.ground.chunks.flowing(p).map_or(0.0, |f| f.velocity.length());
        if is_wet && self.gait.stems.is_some_and(|most| runs() > most) {
            return None;
        }
        let wet = if is_wet { self.gait.wet? } else { 0 };
        Some(wet + if nears { NEARS } else { 0 })
    }

    /// Whether it walks straight from the bottom of one cell to another, without a jump.
    pub fn is_level(&self, start: Point, to: IVec3) -> bool {
        let from = start.floor().as_ivec3();
        if from.y != to.y || self.gait.swims || self.gait.flies {
            return false;
        }
        let way = center(to) - start;
        let count = (way.length() * 4.0).ceil() as i32;
        let wet = self.is_water(from);
        let mut last = [None; 4];
        (0..=count).all(|i| {
            let at = start + way * (i as f32 / count as f32);
            last.iter_mut().enumerate().all(|(corner, last)| {
                let side = |bit: usize| if corner & bit == 0 { -HALF } else { HALF };
                let p = (at + Vec3::new(side(1), 0.5, side(2))).floor().as_ivec3();
                if last.is_some_and(|l: (IVec3, Spot)| l.0 == p) {
                    return true;
                }
                let Some(spot) = self.treads.at(p).filter(|s| self.gait.fits_flaps || !s.is_flap()) else {
                    return false;
                };
                let before = last.map_or(spot, |l| l.1);
                *last = Some((p, spot));
                let same = before.rise(spot).abs() <= STEP && spot.is_wet() == wet && self.cost(p).is_some();
                same && fits(before.clearance(spot), self.gait.tall)
            })
        })
    }

    /// The cell that an animal here counts as in: the one it stands on most.
    pub fn start(&self, pos: Point, width: f32) -> Option<IVec3> {
        if self.gait.swims || self.gait.flies {
            let p = (pos + Vec3::Y * if self.gait.flies { 0.0 } else { 0.2 }).floor().as_ivec3();
            return Some(p).filter(|p| self.is_free(*p));
        }
        self.treads.under(pos, width)
    }
}

impl Moves<'_> {
    /// Every cell that a fish or a bird gets to from another in a step, and what that costs.
    pub fn free_steps(&self, from: IVec3, go: &mut dyn FnMut(IVec3, u32)) {
        if self.gait.flies {
            let sides = || -1..=1;
            for d in sides().flat_map(|x| sides().flat_map(move |y| sides().map(move |z| IVec3::new(x, y, z)))) {
                // Not across corners.
                let (lo, hi) = (d.min(IVec3::ZERO), d.max(IVec3::ZERO));
                let mut cells = cells_between(lo, hi);
                if d != IVec3::ZERO && cells.all(|c| self.is_free(from + c)) {
                    go(from + d, [10, 14, 17][d.abs().element_sum() as usize - 1]);
                }
            }
            return;
        }
        for side in FLAT_SIDES.into_iter().chain([IVec3::Y, IVec3::NEG_Y]) {
            if self.is_free(from + side) {
                go(from + side, 10);
            }
        }
    }

    /// Whether it gets from a spot at one of the `goals` beside it that it can't stand in: it's not too high, and nothing else
    /// is in between.
    fn gets_at(&self, from: IVec3, here: Spot, goal: IVec3, goals: &PlaceSet<IVec3>) -> bool {
        let leaps = self.leaps_from(from, here.is_wet());
        let (height, to) = (here.height(), goal.y as f32);
        to - height <= leaps && self.in_the_way((from, height), (goal, to)).all(|p| goals.contains(&p))
    }

    /// Where one stands that gets at what's in a cell from beside it.
    pub fn reaches_from(&self, goal: IVec3, goals: &PlaceSet<IVec3>) -> impl Iterator<Item = IVec3> {
        let ys = goal.y - self.gait.leaps.ceil() as i32..=goal.y + DOWN;
        FLAT_SIDES.into_iter().flat_map(move |side| {
            let (p, ys) = (goal + side, ys.clone());
            let spots = self.treads.column(p.x, p.z).iter().filter(move |spot| ys.contains(&spot.y()));
            let spots = spots.map(move |spot| (p.with_y(spot.y()), *spot));
            spots.filter(move |(p, spot)| self.gets_at(*p, *spot, goal, goals)).map(|(p, _)| p)
        })
    }

    /// Every spot that it walks to from another in a step, if that's in the `corridor`, and what that costs.
    pub fn steps(
        &self,
        from: IVec3,
        goals: &PlaceSet<IVec3>,
        corridor: Option<&HashSet<Key>>,
        go: &mut dyn FnMut(IVec3, u32),
    ) {
        let (gait, treads) = (self.gait, &self.treads);
        let Some(here) = treads.at(from) else { return };
        let mut go_on = |to: IVec3, cost: u32| {
            if corridor.is_none_or(|areas| treads.area(to).is_some_and(|area| areas.contains(&area))) {
                go(to, cost);
            }
        };
        let gets_to = |spot: Spot, most: f32| {
            let is_open = gait.fits_flaps || !spot.is_flap();
            is_open && here.rise(spot) <= most && fits(here.clearance(spot), gait.tall)
        };
        let leaps = self.leaps_from(from, here.is_wet());
        let mut level = [false; 4];
        for (i, side) in FLAT_SIDES.into_iter().enumerate() {
            let beside = from + side;
            for spot in treads.column(beside.x, beside.z) {
                let (to, dy) = (beside.with_y(spot.y()), spot.y() - from.y);
                if here.rise(*spot) < -SAFE_FALL || !gets_to(*spot, leaps) {
                    continue;
                }
                let Some(cost) = self.cost(to) else { continue };
                level[i] |= dy == 0 && here.rise(*spot).abs() <= STEP;
                go_on(to, cost + 10 + 8 * dy.unsigned_abs());
            }
        }
        for (x, z) in [(0, 2), (0, 3), (1, 2), (1, 3)] {
            let to = from + FLAT_SIDES[x] + FLAT_SIDES[z];
            if level[x]
                && level[z]
                && let Some(spot) = treads.at(to)
                && here.rise(spot) >= -STEP
                && gets_to(spot, STEP)
                && let Some(cost) = self.cost(to)
            {
                go_on(to, 14 + cost);
            }
        }
        if gait.reaches_in {
            for goal in FLAT_SIDES
                .into_iter()
                .flat_map(|side| (-DOWN..=gait.leaps.ceil() as i32).map(move |dy| from + side + IVec3::Y * dy))
            {
                if goals.contains(&goal) && treads.at(goal).is_none() && self.gets_at(from, here, goal, goals) {
                    go(goal, 10 + 8 * (goal.y - from.y).unsigned_abs());
                }
            }
        }
    }

    /// Every cell that it gets to from another in a step if it digs, and what that costs.
    pub fn digs(&self, from: IVec3, goals: &PlaceSet<IVec3>, go: &mut dyn FnMut(IVec3, u32)) {
        // Those it brings down, or digs up, whoever is over or under it.
        let in_column = |p: IVec3| self.gait.digs_up && goals.iter().any(|g| same((p.x, p.z), (g.x, g.z)));
        let floor = self.floor(from);
        let height = floor.unwrap_or(from.y as f32);
        let stands = floor.is_some() || self.filled(from - IVec3::Y) > 0.0;
        let up = self.gait.leaps.ceil() as i32;
        let leaps = self.leaps_from(from, self.is_water(from));
        let here = self.treads.at(from);
        let rise = |to: IVec3, h: f32| here.zip(self.treads.at(to)).map_or(h - height, |(a, b)| a.rise(b));
        for side in FLAT_SIDES.into_iter().filter(|_| stands) {
            for dy in -DOWN..=up {
                let to = from + side + IVec3::Y * dy;
                let is_goal = goals.contains(&to);
                // What's too high may be dug down.
                let floor = self.floor(to).filter(|h| rise(to, *h) <= leaps);
                let h = match floor {
                    Some(h) => h,
                    None if is_goal => to.y as f32,
                    // Nobody digs down more than a block at a time.
                    None if dy < -1 => continue,
                    None if self.filled(to) == 0.0 && !in_column(to) => continue,
                    None if self.filled(to - IVec3::Y) == 0.0 && !in_column(to) => continue,
                    None => to.y as f32,
                };
                if h - height > leaps || h - height < -SAFE_FALL {
                    continue;
                }
                let Some(cost) = self.cost(to) else { continue };
                let mut in_the_way = self.in_the_way((from, height), (to, h)).filter(|p| !goals.contains(p));
                let work = in_the_way.try_fold(0, |all, p| Some(all + self.work(p).filter(|_| dy >= -1)?));
                if let Some(work) = work {
                    go(to, cost + 10 + 8 * dy.unsigned_abs() + work);
                }
            }
        }
        if in_column(from) {
            let near_ground = (1..=up).any(|down| self.filled(from - IVec3::Y * down) > 0.0);
            for to in [from - IVec3::Y, from + IVec3::Y] {
                let ways = from.y > to.y || self.filled(from) > 0.0 || near_ground;
                let work = if self.filled(to) == 0.0 || goals.contains(&to) { Some(0) } else { self.work(to) };
                if let Some(work) = work.filter(|_| ways) {
                    go(to, 10 + work);
                }
            }
        }
    }
}

impl Treads<'_> {
    /// How high something this wide stands with its middle over a spot, if it fits there: on the highest that's under any of
    /// it.
    pub fn holds(&self, p: IVec3, width: f32, gait: &Gait) -> Option<f32> {
        let here = self.at(p)?;
        let (half, most) = (Vec3::new(width, 0.0, width) / 2.0, here.height() + gait.leaps + width / 2.0);
        let (lo, hi) = ((center(p).raw() - half).floor().as_ivec3(), (center(p).raw() + half).floor().as_ivec3());
        let mut room = (here.height(), here.ceiling());
        for (x, z) in columns_between(lo, hi) {
            let spot = self.column(x, z).iter().rev().find(|spot| spot.height() <= most)?;
            room = (room.0.max(spot.height()), room.1.min(spot.ceiling()));
        }
        fits(room.1 - room.0, gait.tall).then_some(room.0)
    }

    /// The spot that something this wide is on, or in the loose snow over.
    pub fn under(&self, pos: Point, width: f32) -> Option<IVec3> {
        let half = width / 2.0;
        let (lo, hi) = ((pos.raw() - half).floor().as_ivec3(), (pos.raw() + half).floor().as_ivec3());
        let spots = columns_between(lo, hi).flat_map(|(x, z)| {
            let spots = self.column(x, z).iter().filter(|spot| spot.height() < pos.y + 3.0);
            spots.map(move |spot| (IVec3::new(x, spot.y(), z), *spot))
        });
        let far = spots.filter_map(|(p, spot)| {
            // Anywhere in the snow is as good.
            let up = pos.y - spot.height();
            let snowy = |y: i32| self.ground.chunks.is_full_of_loose_snow(p.with_y(y));
            let up = if (p.y..pos.y.floor() as i32).all(snowy) { up.min(0.0) } else { up };
            let is_near = up.abs() <= DOWN as f32 + 1.0;
            is_near.then(|| (p, 2.0 * up.abs() + (center(p) - pos).with_y(0.0).length()))
        });
        far.min_by(|a, b| a.1.total_cmp(&b.1)).map(|c| c.0)
    }

    /// The spot to stand on for what's in a cell: that one, or the one under the loose snow that it's on.
    pub fn spot_for(&self, p: IVec3) -> Option<IVec3> {
        // Nobody stands in what's solid.
        if self.ground.chunks.at(p).is_none_or(|b| !b.is_flap() && filled(b) >= 1.0) {
            return None;
        }
        let snowy = (1..=DEEPEST_SNOW)
            .map(|down| p - IVec3::Y * down)
            .take_while(|p| self.ground.chunks.is_full_of_loose_snow(*p));
        std::iter::once(p).chain(snowy).find(|p| self.at(*p).is_some())
    }
}

impl Ground<'_> {
    /// The cell that something this wide counts as in here: the one it stands on most.
    pub fn start(self, gait: &Gait, (pos, width): (Point, f32)) -> Option<IVec3> {
        Moves::new(self, gait).start(pos, width)
    }

    /// Of the cells in the column of one where a body fits and that suit it, the one that's least far up or down.
    pub fn nearest_in_column(self, gait: &Gait, cell: IVec3, suits: impl Fn(IVec3) -> bool) -> Option<IVec3> {
        let treads = Treads::new(self);
        let spots = treads.column(cell.x, cell.z).iter().filter(|s| fits(s.clearance(**s), gait.tall));
        spots.map(|s| cell.with_y(s.y())).filter(|p| suits(*p)).min_by_key(|p| (p.y - cell.y).abs())
    }

    /// Whether what's in a cell and on top of that isn't higher than so far over a point.
    pub fn is_low_enough(self, gait: &Gait, pos: Point, cell: IVec3, leaps: f32) -> bool {
        let moves = Moves::new(self, gait);
        let top = |y: i32| y as f32 + moves.filled(cell.with_y(y));
        let filled = |y: &i32| top(*y) > *y as f32;
        (cell.y..cell.y + 4).take_while(filled).last().is_some_and(|y| top(y) - pos.y <= leaps)
    }

    /// What's in the way from here to the next cell, and can be dug.
    pub fn obstacle(self, gait: &Gait, pos: Point, next: IVec3) -> Option<IVec3> {
        let moves = Moves::new(self, gait);
        let here = (pos + Vec3::Y * 0.1).floor().as_ivec3();
        // Ways go along the ground under the snow that one floats in, and it goes down where it has to.
        let under = || {
            let p = moves.treads.under(pos, 0.0)?;
            Some((p, moves.treads.at(p)?.height()))
        };
        let floats = [here, here - IVec3::Y].into_iter().any(|p| self.chunks.is_full_of_loose_snow(p));
        let from = if floats { under() } else { None }.unwrap_or((here, pos.y));
        let height = moves.floor(next).filter(|h| h - from.1 <= gait.leaps).unwrap_or(next.y as f32);
        let mut in_the_way = moves.in_the_way(from, (next, height));
        in_the_way.find(|p| moves.work(*p).is_some())
    }

    /// Where something stands, floats or is about to land: the cell that others go to.
    pub fn cell_under(self, pos: Point) -> IVec3 {
        let p = (pos + Vec3::Y * 0.1).floor().as_ivec3();
        let p = if self.chunks.at(p).is_some_and(Block::has_step) { p + IVec3::Y } else { p };
        if self.chunks.has_water(p) {
            let up = (0..8).find(|y| !self.chunks.has_water(p + IVec3::Y * (y + 1)));
            let top = p + IVec3::Y * up.unwrap_or(0);
            // Around some blocks, like ladders, nothing can stay, as their cells count as if they were dry.
            if !self.chunks.is_soaked(top) || Treads::new(self).at(top).is_some() {
                return top;
            }
        }
        // As deep in loose snow as it is, or on top of that.
        if [p, p - IVec3::Y].into_iter().any(|p| self.chunks.is_full_of_loose_snow(p)) {
            return p;
        }
        // Only what fits through it is in one.
        if self.chunks.at(p).is_some_and(Block::is_flap) {
            return p;
        }
        // It may hang over an edge.
        Treads::new(self).under(pos, STANDS).unwrap_or(p)
    }
}
