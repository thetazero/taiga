//! Rooms: air with walls around it, which has a temperature of its own, and smoke. What makes it warm or smoky, and what's a
//! room at all, isn't known here.

use crate::places::{PlaceSet, Places};
use crate::torus::near;
use glam::IVec3;
use serde::{Deserialize, Serialize};
use std::borrow::Borrow;
use std::collections::BTreeMap;
use std::sync::Arc;
use taiga_matter::SIDES;

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Room {
    pub cells: PlaceSet<IVec3>,
    /// Where it's open to the outdoors: cells of it, and a side of each that is.
    pub holes: Vec<(IVec3, IVec3)>,
    /// Where it's open to other rooms, through open doors and small openings: cells of it, and those of the others that they
    /// touch.
    pub doors: Vec<(IVec3, IVec3)>,
    /// What makes smoke: those with flames, engines and tallow candles.
    pub fires: Vec<IVec3>,
    pub temperature: f32,
    /// How much smoke is in it, in blocks of air, and the cells where that is, or will be.
    pub smoke: f32,
    pub smoky: PlaceSet<IVec3>,
    /// Open doors join it to so much that no smoke gathers in it, as if it were no room.
    pub too_big: bool,
}

impl Room {
    /// How smoke from a fire in it spreads, until it gets out.
    pub fn spread(&self, fire: IVec3) -> Spread {
        let outside: PlaceSet<_> = self.holes.iter().map(|&(p, side)| p + side).collect();
        spread(fire, |p| self.cells.contains(&p) || outside.contains(&p), |p| outside.contains(&p), usize::MAX)
    }

    /// The cells that smoke from a fire in it goes through: to where it gathers, or once that's full, to the first one
    /// outside. The second is whether it gets there.
    pub fn smoke_way(&self, fire: IVec3) -> (Vec<IVec3>, bool) {
        let spread = self.spread(fire);
        let is_full = self.smoke > spread.trapped().len() as f32 - 0.5;
        match spread.out.filter(|_| is_full) {
            Some(out) => (spread.way_to(out), true),
            None => (spread.way_to(spread.highest()), false),
        }
    }

    /// How thick smoke is in the cells with any, at each height, 0 to 1. It rises, so it fills them from the top.
    pub fn thickness(&self) -> BTreeMap<i32, f32> {
        let mut heights = BTreeMap::<i32, f32>::new();
        for p in &self.smoky {
            *heights.entry(p.y).or_default() += 1.0;
        }
        let mut left = self.smoke;
        for count in heights.values_mut().rev() {
            let here = left.min(*count);
            left -= here;
            *count = here / *count;
        }
        heights
    }

    /// The cells with smoke in them, and how thick it is, 0 to 1.
    pub fn smoke(&self) -> impl Iterator<Item = (IVec3, f32)> {
        let thickness = self.thickness();
        self.smoky.iter().map(move |&p| (p, thickness[&p.y])).filter(|s| s.1 > 0.0)
    }

    /// These as one, as far as smoke goes: open doors between them don't hold that up. `None` if that's too big for smoke
    /// to gather in.
    pub fn joined<R: Borrow<Self>>(rooms: &[R], which: &[usize]) -> Option<Self> {
        let rooms = || which.iter().map(|&i| rooms[i].borrow());
        if rooms().any(|room| room.too_big) {
            return None;
        }
        // They may have been found from both sides of the seam.
        let first = *rooms().next()?.cells.iter().next()?;
        let by = |p: &IVec3| near(*p, first);
        let mut all = Self::default();
        for room in rooms() {
            all.cells.extend(room.cells.iter().map(by));
            all.holes.extend(room.holes.iter().map(|(p, side)| (by(p), *side)));
            all.fires.extend(room.fires.iter().map(by));
            all.smoke += room.smoke;
            all.smoky.extend(room.smoky.iter().map(by));
        }
        // What's beyond the others isn't simulated.
        let others = rooms().flat_map(|room| &room.doors).filter(|(_, beyond)| !all.cells.contains(beyond));
        all.holes.extend(others.map(|(p, beyond)| (by(p), *beyond - *p)));
        Some(all)
    }

    /// The same, of all that open doors join to the one around a cell.
    pub fn joined_at(rooms: &[Self], p: IVec3) -> Option<Self> {
        let at = |p: IVec3| rooms.iter().position(|r| r.cells.contains(&p));
        let i = at(p)?;
        Self::joined(rooms, &all_joined(rooms, at).into_iter().find(|all| all.contains(&i))?)
    }
}

/// All rooms, by which of them open doors join. Each is in one of these. `at` is which of them a cell is in.
pub fn all_joined<R: Borrow<Room>>(rooms: &[R], at: impl Fn(IVec3) -> Option<usize>) -> Vec<Vec<usize>> {
    // Where three meet at a door, only one of them has it, so not each has a way to all that have one to it.
    let mut beside = vec![Vec::new(); rooms.len()];
    for (i, room) in rooms.iter().map(R::borrow).enumerate() {
        for j in room.doors.iter().filter_map(|&(_, beyond)| at(beyond)) {
            beside[i].push(j);
            beside[j].push(i);
        }
    }
    let mut is_done = vec![false; rooms.len()];
    let mut all = Vec::new();
    for first in 0..rooms.len() {
        if std::mem::replace(&mut is_done[first], true) {
            continue;
        }
        let mut joined = vec![first];
        let mut next = 0;
        while let Some(&i) = joined.get(next) {
            joined.extend(beside[i].iter().filter(|&&j| !std::mem::replace(&mut is_done[j], true)));
            next += 1;
        }
        all.push(joined);
    }
    all
}

/// Where smoke went, see `spread`.
pub struct Spread {
    /// In that order.
    pub cells: Vec<IVec3>,
    /// Where it came from, to each.
    from: Places<IVec3, IVec3>,
    /// Where it got out, if it did. That's the last one.
    pub out: Option<IVec3>,
}

/// Smoke spreads like water, upside down: up if it can, or else along what's over it to the nearest place where it
/// can go up, and down only once there's nowhere else left.
pub fn spread(start: IVec3, is_free: impl Fn(IVec3) -> bool, is_out: impl Fn(IVec3) -> bool, most: usize) -> Spread {
    let mut spread = Spread { cells: Vec::new(), from: Places::default(), out: None };
    spread.from.insert(start, start);
    // By height, and then those found first.
    let mut queue = BTreeMap::from([((-start.y, 0), start)]);
    while let Some((_, p)) = queue.pop_first() {
        spread.cells.push(p);
        if is_out(p) {
            spread.out = Some(p);
            break;
        }
        if spread.cells.len() >= most {
            break;
        }
        for next in SIDES.map(|side| p + side) {
            if !spread.from.contains_key(&next) && is_free(next) {
                queue.insert((-next.y, spread.from.len()), next);
                spread.from.insert(next, p);
            }
        }
    }
    spread
}

impl Spread {
    /// From the start to a cell, with both.
    pub fn way_to(&self, to: IVec3) -> Vec<IVec3> {
        let mut way = vec![to];
        let mut p = to;
        while self.from[&p] != p {
            p = self.from[&p];
            way.push(p);
        }
        way.reverse();
        way
    }

    /// The first of the highest cells it got to, besides where it got out.
    pub fn highest(&self) -> IVec3 {
        let inside = &self.cells[..self.cells.len() - usize::from(self.out.is_some())];
        inside.iter().copied().min_by_key(|p| -p.y).unwrap_or(self.cells[0])
    }

    /// How high up it gets out, if it does.
    pub fn out_at(&self) -> Option<i32> {
        self.out.map(|out| out.y.min(self.from[&out].y))
    }

    /// The cells it fills up: those above where it gets out, or all.
    pub fn trapped(&self) -> Vec<IVec3> {
        let (Some(out), Some(height)) = (self.out, self.out_at()) else { return self.cells.clone() };
        self.cells.iter().copied().filter(|&p| p.y > height && p != out).collect()
    }
}

/// They're made anew each time, so these are the same only if it's the same ones.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Rooms(pub Arc<Vec<Room>>);

impl std::ops::Deref for Rooms {
    type Target = [Room];

    fn deref(&self) -> &[Room] {
        &self.0
    }
}

impl PartialEq for Rooms {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
