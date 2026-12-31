//! Rails, and how what's on them rolls. Each joins the rails beside it that either of them points to, so what shape it has
//! follows from what's around it. With three of them it's a junction, with a curve from the one at the side to both others.
//! With four, two lines cross. What's pushed goes whichever way it's pushed: at a junction it takes that curve, and where
//! lines cross it's turned in the middle.
//!
//! Only straight ones climb: they join those a block higher or lower if both were laid that way, and then none at their
//! sides. So corners, junctions and crossings are level.

use crate::block::{Table, WAYS};
use crate::ranks::Sorts;
use crate::{Block, Metal};
use glam::{IVec3, Vec3};
use std::f32::consts::FRAC_PI_2;
use std::sync::LazyLock;

/// How high wheels are on them: a pixel over a layer of snow, so that they're seen in it.
pub const RAIL: f32 = 3.0 / 16.0;

/// What they're of, where nothing is wood, then laid along z and along x.
const KINDS: [(Option<Metal>, [Block; 2]); 4] = [
    (None, [Block::Rails, Block::RailsX]),
    (Some(Metal::Copper), [Block::CopperRails, Block::CopperRailsX]),
    (Some(Metal::Iron), [Block::IronRails, Block::IronRailsX]),
    (Some(Metal::Steel), [Block::SteelRails, Block::SteelRailsX]),
];

/// How much more of its weight is felt when something rolls on them, for each layer of snow on them.
const IN_SNOW: f32 = 0.03;
/// How much closer to one route than to another something is when it's on that one, and can't choose anymore.
const CHOSEN: f32 = 1e-3;

/// How much of its weight is felt when something rolls on rails of this with so many layers of snow on them.
pub fn resists(of: Option<Metal>, buried: u8) -> f32 {
    let rolls = match of {
        None => 0.04,
        Some(Metal::Copper) => 0.02,
        Some(Metal::Iron) => 0.015,
        Some(_) => 0.01,
    };
    rolls + IN_SNOW * f32::from(buried)
}

/// The most weight that rails of this hold in one cell: a cart with a full crate on wood, and one more on each metal.
pub fn holds(of: Option<Metal>) -> f32 {
    match of {
        None => 60.0,
        Some(Metal::Copper) => 100.0,
        Some(Metal::Iron) => 150.0,
        Some(_) => 200.0,
    }
}

/// How much of its weight pulls something down a slope, which is how far that goes up in a block.
pub fn pulls_down(slope: f32) -> f32 {
    slope / (1.0 + slope * slope).sqrt()
}

impl Block {
    /// The axis that rails were laid along, if it's those.
    pub fn rails(self) -> Option<IVec3> {
        // It's asked all the time.
        static AXES: LazyLock<Table<Option<IVec3>>> = LazyLock::new(|| {
            Block::table(|block| {
                let along_x = KINDS.iter().find_map(|kind| kind.1.iter().position(|&b| b == block))? == 1;
                Some(if along_x { IVec3::X } else { IVec3::Z })
            })
        });
        AXES[self as usize]
    }

    /// The metal that rails are of, if it's those and they aren't wooden.
    pub fn rail_metal(self) -> Option<Metal> {
        KINDS.iter().find(|kind| kind.1.contains(&self))?.0
    }

    /// The same rails along the axis that a direction is on. Anything else is as it is.
    pub fn rails_along(self, way: IVec3) -> Self {
        let kind = KINDS.iter().find(|kind| kind.1.contains(&self));
        kind.map_or(self, |(_, [along_z, along_x])| if way.x != 0 { *along_x } else { *along_z })
    }
}

/// Rails from the middle of a cell to one of its sides.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Leg {
    pub way: IVec3,
    /// How far it is to the cell of the rails that it goes on to, if there are any.
    pub to: Option<IVec3>,
}

impl Leg {
    pub fn goes_up(self) -> bool {
        self.to.is_some_and(|to| to.y > 0)
    }
}

/// How far it is from rails at `at`, laid along `axis`, to those that they join a block higher or lower at one of their ends.
fn climb(at: IVec3, way: IVec3, next: impl Fn(IVec3) -> Block, axis: IVec3) -> Option<IVec3> {
    let is_open = |to: IVec3| !next(at + to).is_solid();
    let goes_on = |to: IVec3| next(at + to).rails() == Some(axis);
    let (up, down) = (way + IVec3::Y, way - IVec3::Y);
    if next(at + way).rails().is_some() {
        None
    } else if is_open(IVec3::Y) && goes_on(up) {
        Some(up)
    } else {
        (is_open(way) && goes_on(down)).then_some(down)
    }
}

/// The rails in a cell. There are always at least two legs.
#[derive(Clone, PartialEq, Debug)]
pub struct Track {
    pub legs: Vec<Leg>,
}

impl Track {
    /// `next` is the block that's some way from them.
    pub fn new(axis: IVec3, next: impl Fn(IVec3) -> Block) -> Self {
        let joined = |way: IVec3| {
            let Some(other) = next(way).rails() else {
                return (way.abs() == axis).then(|| climb(IVec3::ZERO, way, &next, axis)).flatten();
            };
            // Each is joined at its ends, and at its sides if it doesn't climb.
            let is_open = |at: IVec3, along: IVec3| {
                way.abs() == along || [along, -along].into_iter().all(|to| climb(at, to, &next, along).is_none())
            };
            let meets = [axis, other].contains(&way.abs());
            (meets && is_open(IVec3::ZERO, axis) && is_open(way, other)).then_some(way)
        };
        let mut legs: Vec<_> = WAYS.into_iter().filter_map(|way| Some(Leg { way, to: Some(joined(way)?) })).collect();
        match legs[..] {
            [] => legs.extend([axis, -axis].map(|way| Leg { way, to: None })),
            [only] => legs.push(Leg { way: -only.way, to: None }),
            _ => {}
        }
        Self { legs }
    }

    pub fn is_level(&self) -> bool {
        !self.legs.iter().any(|leg| leg.goes_up())
    }

    /// Whether what's on it is turned in the middle, and not on curves.
    pub fn turns_in_middle(&self) -> bool {
        self.legs.len() == 4
    }

    /// All the ways through, straight ones first.
    pub fn routes(&self) -> Vec<Route> {
        let legs = self.legs.iter().enumerate();
        let pairs = legs.flat_map(|(i, &a)| self.legs[i + 1..].iter().map(move |&b| [a, b]));
        let mut routes: Vec<_> = pairs.map(|legs| Route { legs }).collect();
        if self.turns_in_middle() {
            routes.retain(|route| !route.is_bend());
        }
        routes.sort_by_rank(Route::is_bend);
        routes
    }

    /// The closest place to a point, from the corner of the cell: the route, which of its legs, and how far out. Where
    /// routes are still together, it's the one that goes to what's closest to `way`.
    pub fn nearest(&self, p: Vec3, way: Vec3) -> (Route, usize, f32) {
        let found = self.routes().into_iter().map(|route| {
            let (leg, out) = route.nearest(p);
            let far = (route.place(leg, out) - p).with_y(0.0).length();
            (far, route, leg, out)
        });
        let found: Vec<_> = found.collect();
        let closest = found.iter().map(|f| f.0).fold(f32::INFINITY, f32::min);
        let along = |(_, route, leg, out): &(f32, Route, usize, f32)| {
            let to = if route.way(*leg, *out).dot(way) < 0.0 { 1 - leg } else { *leg };
            route.legs[to].way.as_vec3().dot(way)
        };
        let together = found.into_iter().filter(|f| f.0 < closest + CHOSEN);
        let best = together.reduce(|a, b| if along(&b) > along(&a) { b } else { a });
        let (_, route, leg, out) = best.expect("there's at least one");
        (route, leg, out)
    }

    /// The route from one side that goes to what's closest to `way`, and which of its legs is at that side.
    pub fn entered(&self, side: IVec3, way: Vec3) -> Option<(Route, usize)> {
        let routes = self.routes().into_iter();
        let from = routes.filter_map(|route| Some((route, route.legs.iter().position(|leg| leg.way == side)?)));
        let along = |(route, leg): &(Route, usize)| route.legs[1 - leg].way.as_vec3().dot(way);
        from.reduce(|a, b| if along(&b) > along(&a) { b } else { a })
    }

    /// Where what came from one side to the middle goes on if it's turned there, by which way it's pushed.
    pub fn turned(&self, from: IVec3, way: Vec3) -> (Route, usize) {
        let routes = self.routes().into_iter();
        let legs = routes
            .flat_map(|route| [0, 1].map(|leg| (route, leg)))
            .filter(|(r, leg)| r.legs[*leg].way != from && r.legs[*leg].to.is_some());
        let along = |(route, leg): &(Route, usize)| route.legs[*leg].way.as_vec3().dot(way);
        legs.max_by(|a, b| along(a).total_cmp(&along(b))).expect("there are at least two others")
    }
}

/// A way through a cell, from one side to another.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Route {
    pub legs: [Leg; 2],
}

impl Route {
    pub fn is_bend(&self) -> bool {
        self.legs[0].way != -self.legs[1].way
    }

    /// Whether it goes up evenly from one side to the other.
    fn is_ramp(&self) -> bool {
        self.legs[0].goes_up() != self.legs[1].goes_up()
    }

    /// How far a leg goes up in a block, from the middle out.
    pub fn slope(&self, leg: usize) -> f32 {
        match (self.is_ramp(), self.legs[leg].goes_up()) {
            (true, true) => 1.0,
            (true, false) => -1.0,
            // Up at both ends, so all of it in half a block.
            (false, true) => 2.0,
            (false, false) => 0.0,
        }
    }

    /// How far around a bend a place is, in radians, from the side that its first leg goes to.
    fn around(leg: usize, out: f32) -> f32 {
        (if leg == 0 { 0.5 - out } else { 0.5 + out }) * FRAC_PI_2
    }

    /// Where a place on a leg is, from the corner of the cell. `out` is how far that is from the middle, 0 to 0.5.
    pub fn place(&self, leg: usize, out: f32) -> Vec3 {
        let middle = if self.is_ramp() { 0.5 } else { 0.0 };
        let across = if self.is_bend() {
            let [a, b] = [0, 1].map(|i| self.legs[i].way.as_vec3());
            let (sin, cos) = Self::around(leg, out).sin_cos();
            (a + b - b * cos - a * sin) / 2.0
        } else {
            self.legs[leg].way.as_vec3() * out
        };
        Vec3::new(0.5, middle + self.slope(leg) * out, 0.5) + across
    }

    /// Which way a leg goes there, from the middle out, if it were level.
    pub fn way(&self, leg: usize, out: f32) -> Vec3 {
        if !self.is_bend() {
            return self.legs[leg].way.as_vec3();
        }
        let [a, b] = [0, 1].map(|i| self.legs[i].way.as_vec3());
        let (sin, cos) = Self::around(leg, out).sin_cos();
        let way = b * sin - a * cos;
        if leg == 0 { -way } else { way }
    }

    /// The closest place on it to a point, from the corner of the cell: the leg, and how far out.
    pub(crate) fn nearest(&self, p: Vec3) -> (usize, f32) {
        let from = (p - 0.5).with_y(0.0);
        if self.is_bend() {
            let [a, b] = [0, 1].map(|i| self.legs[i].way.as_vec3());
            let to = from - (a + b) / 2.0;
            let around = (-to.dot(a)).atan2(-to.dot(b)) / FRAC_PI_2 - 0.5;
            return (usize::from(around > 0.0), around.abs().min(0.5));
        }
        let out = from.dot(self.legs[0].way.as_vec3());
        (usize::from(out < 0.0), out.abs().min(0.5))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Item;
    use crate::food::CRATE_HOLDS;

    /// Rails, by where they are, and stone under all of them.
    fn laid(rails: &[([i32; 3], IVec3)]) -> impl Fn(IVec3) -> Block {
        let rails: Vec<_> = rails.iter().map(|&(p, way)| (IVec3::from(p), way)).collect();
        move |p| {
            let here = rails.iter().find(|r| r.0 == p).map(|r| Block::Rails.rails_along(r.1));
            let holds = rails.iter().any(|r| r.0 - IVec3::Y == p);
            here.unwrap_or(if holds { Block::Stone } else { Block::Air })
        }
    }

    /// The only way through.
    fn route(at: [i32; 3], rails: &[([i32; 3], IVec3)]) -> Route {
        let routes = track(at, rails).routes();
        assert_eq!(routes.len(), 1);
        routes[0]
    }

    fn track(at: [i32; 3], rails: &[([i32; 3], IVec3)]) -> Track {
        let (at, next) = (IVec3::from(at), laid(rails));
        Track::new(next(at).rails().unwrap(), |to| next(at + to))
    }

    const X: IVec3 = IVec3::X;

    const Z: IVec3 = IVec3::Z;

    #[test]
    fn rails_side_by_side_are_not_joined() {
        let rails = [([0, 0, 0], Z), ([0, 0, 1], Z), ([1, 0, 0], Z), ([1, 0, 1], Z)];
        let track = route([0, 0, 0], &rails);
        assert!(!track.is_bend());
        assert_eq!(track.legs[0], Leg { way: Z, to: Some(Z) });
        assert_eq!(track.legs[1], Leg { way: -Z, to: None });
    }

    #[test]
    fn rails_bend_whichever_way_the_corner_was_laid() {
        for corner in [X, Z] {
            let track = route([0, 0, 0], &[([0, 0, 0], corner), ([0, 0, 1], Z), ([1, 0, 0], X)]);
            assert!(track.is_bend(), "{track:?}");
        }
    }

    #[test]
    fn joined_rails_meet() {
        let rails = [
            ([0, 0, 0], Z),
            ([0, 0, 1], Z),
            ([1, 0, 1], X),
            ([2, 1, 1], X),
            ([3, 1, 1], X),
            ([3, 1, 2], Z),
            ([3, 0, 3], Z),
            ([4, 1, 1], X),
        ];
        let mut joined = 0;
        for &(at, _) in &rails {
            let here = track(at, &rails);
            for leg in &here.legs {
                let Some(to) = leg.to else { continue };
                let next = IVec3::from(at) + to;
                let there = track(next.to_array(), &rails);
                assert!(there.legs.iter().any(|l| l.to == Some(-to)), "it's joined from both sides");
                // All the routes to that side end there.
                let ends = |track: &Track, way: IVec3| {
                    let routes = track.routes().into_iter();
                    let ends = routes.flat_map(|r| [0, 1].map(|i| (r.legs[i].way == way).then(|| r.place(i, 0.5))));
                    ends.flatten().collect::<Vec<_>>()
                };
                for a in ends(&here, leg.way) {
                    for b in ends(&there, -leg.way) {
                        let (a, b) = (IVec3::from(at).as_vec3() + a, next.as_vec3() + b);
                        assert!(a.distance(b) < 1e-5, "{at:?} to {next}: {a} and {b}");
                    }
                }
                joined += 1;
            }
        }
        assert_eq!(joined, 2 * (rails.len() - 1));
    }

    #[test]
    fn places_are_found_again() {
        let bend = [([0, 0, 0], Z), ([0, 0, 1], Z), ([1, 0, 0], X)];
        let ramp = [([0, 0, 0], Z), ([0, 1, 1], Z), ([0, 0, -1], Z)];
        for rails in [bend, ramp] {
            let track = route([0, 0, 0], &rails);
            for (leg, out) in (0..2).flat_map(|leg| [0.1, 0.3, 0.5].map(|out| (leg, out))) {
                let (found, at) = track.nearest(track.place(leg, out));
                assert!(found == leg && (at - out).abs() < 1e-4, "{found} {at}, not {leg} {out}");
                // It goes where its places do.
                let ahead = (track.place(leg, out) - track.place(leg, out - 0.01)).with_y(0.0).normalize();
                assert!(ahead.dot(track.way(leg, out)) > 0.99, "{ahead}");
            }
        }
    }

    #[test]
    fn snow_makes_it_harder() {
        assert!(resists(None, 0) < 0.3 * resists(None, 4) && resists(None, 4) < resists(None, 8));
        assert!(resists(None, 8) < pulls_down(1.0));
    }

    #[test]
    fn rails_of_all_kinds_join_and_turn() {
        for (metal, [along_z, along_x]) in KINDS {
            assert_eq!([along_z, along_x].map(Block::rails), [Some(Z), Some(X)]);
            assert_eq!([along_z, along_x].map(Block::rail_metal), [metal; 2]);
            assert_eq!([along_z.rails_along(X), along_x.rails_along(-Z)], [along_x, along_z]);
            let next = |to: IVec3| if to == Z { along_z } else { Block::Air };
            assert_eq!(Track::new(Z, next).legs.iter().filter(|leg| leg.to.is_some()).count(), 1, "{metal:?}");
        }
    }

    /// A line along z, with one from the side of its second cell.
    const JUNCTION: [([i32; 3], IVec3); 4] = [([0, 0, 0], Z), ([0, 0, 1], Z), ([0, 0, 2], Z), ([1, 0, 1], X)];

    #[test]
    fn it_stays_on_the_curve_it_took() {
        let junction = track([0, 0, 1], &JUNCTION);
        let routes = junction.routes();
        assert_eq!(routes.iter().map(Route::is_bend).collect::<Vec<_>>(), [false, true, true]);
        for route in routes {
            for (leg, out) in (0..2).flat_map(|leg| [0.0, 0.2, 0.4].map(|out| (leg, out))) {
                // Whichever way it goes there.
                for way in [Vec3::X, Vec3::Z, -Vec3::X, -Vec3::Z] {
                    let (found, _, _) = junction.nearest(route.place(leg, out), way);
                    assert_eq!(found, route, "{leg} {out} {way}");
                }
            }
        }
    }

    /// The ways to the rails that those at a place join.
    fn joins(at: [i32; 3], rails: &[([i32; 3], IVec3)]) -> Vec<IVec3> {
        track(at, rails).legs.iter().filter_map(|leg| leg.to).collect()
    }

    #[test]
    fn corners_do_not_climb() {
        // Up to a line across, and from a corner that was laid along that.
        for (corner, top) in [(Z, X), (X, Z), (X, X)] {
            let rails = [([0, 0, 0], Z), ([0, 0, 1], corner), ([0, 1, 2], top), ([1, 1, 2], X)];
            assert_eq!(joins([0, 0, 1], &rails), [-Z], "{corner} {top}");
            assert_eq!(joins([0, 1, 2], &rails), [X], "{corner} {top}");
        }
    }

    #[test]
    fn slopes_join_nothing_at_their_sides() {
        // At the foot of one, and at its top.
        let slope = [([0, 0, 0], Z), ([0, 0, 1], Z), ([0, 1, 2], Z), ([0, 1, 3], Z)];
        for side in [[1, 0, 1], [1, 1, 2]] {
            let mut rails = slope.to_vec();
            rails.extend([(side, X), ([-1, side[1], side[2]], X)]);
            assert_eq!(joins(side, &rails), [], "{side:?}");
            assert_eq!(joins([0, 0, 1], &rails).len(), 2);
            assert_eq!(joins([0, 1, 2], &rails).len(), 2);
            assert!(!track([0, 0, 1], &rails).is_level());
        }
    }

    #[test]
    fn slopes_end_at_level_corners() {
        // One goes up from the first corner to the second.
        let rails = [([0, 0, 0], Z), ([0, 0, 1], X), ([1, 0, 1], X), ([2, 1, 1], X), ([3, 1, 1], X), ([3, 1, 2], Z)];
        for (i, &(at, _)) in rails.iter().enumerate() {
            assert_eq!(joins(at, &rails).len(), if i == 0 || i == rails.len() - 1 { 1 } else { 2 }, "{at:?}");
        }
    }

    #[test]
    fn each_metal_rolls_more_easily_and_holds_another_crate() {
        let full = CRATE_HOLDS + Item::Block(Block::Crate).weight();
        for (i, pair) in KINDS.windows(2).enumerate() {
            let [(worse, _), (better, _)] = pair else { unreachable!() };
            assert!(resists(*better, 0) < resists(*worse, 0), "{better:?}");
            let cart = |crates: usize| Item::Cart.weight() + crates as f32 * full;
            assert!(cart(i + 1) < holds(*worse) && holds(*worse) < cart(i + 2), "{worse:?}");
            assert!(cart(i + 2) < holds(*better), "{better:?}");
        }
    }
}
