//! Rails, and how what's on them rolls. Each joins the rails beside it that either of them points to, and those a block
//! higher or lower, so what shape it has follows from what's around it. With three of them it's a junction, with a curve from
//! the one at the side to both others. With four, two lines cross. What's pushed goes whichever way it's pushed: at a
//! junction it takes that curve, and where lines cross it's turned in the middle. It also is at a junction on a slope, which
//! has no curves.

use crate::block::{Table, WAYS};
use crate::body::{Body, GAP};
use crate::{Block, Metal, Point, World};
use glam::{IVec3, Vec3};
use std::f32::consts::FRAC_PI_2;
use std::sync::LazyLock;

/// How high wheels are on them.
pub const RAIL: f32 = 0.14;
/// What they're of, where nothing is wood, then laid along z and along x.
const KINDS: [(Option<Metal>, [Block; 2]); 4] = [
    (None, [Block::Rails, Block::RailsX]),
    (Some(Metal::Copper), [Block::CopperRails, Block::CopperRailsX]),
    (Some(Metal::Iron), [Block::IronRails, Block::IronRailsX]),
    (Some(Metal::Steel), [Block::SteelRails, Block::SteelRailsX]),
];
/// How much more of its weight is felt when something rolls on them, for each layer of snow on them.
const IN_SNOW: f32 = 0.03;
/// How close to the middle of a cell something is there, in blocks.
const NEAR: f32 = 1e-4;
/// How much closer to one route than to another something is when it's on that one, and can't choose anymore.
const CHOSEN: f32 = 1e-3;
/// How far off rails something can be and still be on them, up or down.
const OFF: f32 = 0.4;

/// How much of its weight is felt when something rolls on rails of this with so many layers of snow on them.
pub(crate) fn resists(of: Option<Metal>, buried: u8) -> f32 {
    let rolls = match of {
        None => 0.04,
        Some(Metal::Copper) => 0.02,
        Some(Metal::Iron) => 0.015,
        Some(_) => 0.01,
    };
    rolls + IN_SNOW * f32::from(buried)
}

/// The most weight that rails of this hold in one cell: a cart with a full crate on wood, and one more on each metal.
pub(crate) fn holds(of: Option<Metal>) -> f32 {
    match of {
        None => 60.0,
        Some(Metal::Copper) => 100.0,
        Some(Metal::Iron) => 150.0,
        Some(_) => 200.0,
    }
}

/// How much of its weight pulls something down a slope, which is how far that goes up in a block.
pub(crate) fn pulls_down(slope: f32) -> f32 {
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
    pub(crate) fn rails_along(self, way: IVec3) -> Self {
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
    pub(crate) fn goes_up(self) -> bool {
        self.to.is_some_and(|to| to.y > 0)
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
            let meets = |to: IVec3| next(to).rails().is_some_and(|other| [axis, other].contains(&way.abs()));
            let open = |to: IVec3| !next(to).is_solid();
            let (up, down) = (way + IVec3::Y, way - IVec3::Y);
            if meets(way) {
                Some(way)
            } else if open(IVec3::Y) && meets(up) {
                Some(up)
            } else {
                (open(way) && meets(down)).then_some(down)
            }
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
    fn turns_in_middle(&self) -> bool {
        self.legs.len() == 4 || self.legs.len() == 3 && !self.is_level()
    }

    /// All the ways through, straight ones first. Without a curve, one from the side of a line only gets to the middle of
    /// that: its other leg goes nowhere.
    pub fn routes(&self) -> Vec<Route> {
        let legs = self.legs.iter().enumerate();
        let pairs = legs.flat_map(|(i, &a)| self.legs[i + 1..].iter().map(move |&b| [a, b]));
        let evenly = self.legs.len() == 2;
        let mut routes: Vec<_> = pairs.map(|legs| Route { legs, evenly }).collect();
        if self.turns_in_middle() {
            routes.retain(|route| !route.is_bend());
            let is_alone = |leg: &&Leg| !self.legs.iter().any(|other| other.way == -leg.way);
            let alone = self.legs.iter().find(is_alone);
            routes.extend(alone.map(|&leg| Route { legs: [leg, Leg { way: -leg.way, to: None }], evenly }));
        }
        routes.sort_by_key(Route::is_bend);
        routes
    }

    /// The closest place to a point, from the corner of the cell: the route, which of its legs, and how far out. Where
    /// routes are still together, it's the one that goes to what's closest to `way`.
    fn nearest(&self, p: Vec3, way: Vec3) -> (Route, usize, f32) {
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
    fn entered(&self, side: IVec3, way: Vec3) -> Option<(Route, usize)> {
        let routes = self.routes().into_iter();
        let from = routes.filter_map(|route| Some((route, route.legs.iter().position(|leg| leg.way == side)?)));
        let along = |(route, leg): &(Route, usize)| route.legs[1 - leg].way.as_vec3().dot(way);
        from.reduce(|a, b| if along(&b) > along(&a) { b } else { a })
    }

    /// Where what came from one side to the middle goes on if it's turned there, by which way it's pushed.
    fn turned(&self, from: IVec3, way: Vec3) -> (Route, usize) {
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
    /// Whether it may go up evenly. At junctions all routes are as high in the middle.
    evenly: bool,
}

impl Route {
    pub fn is_bend(&self) -> bool {
        self.legs[0].way != -self.legs[1].way
    }

    /// Whether it goes up evenly from one side to the other.
    fn is_ramp(&self) -> bool {
        self.evenly && !self.is_bend() && self.legs[0].goes_up() != self.legs[1].goes_up()
    }

    /// How far a leg goes up in a block, from the middle out.
    pub fn slope(&self, leg: usize) -> f32 {
        match (self.is_ramp(), self.legs[leg].goes_up()) {
            (true, true) => 1.0,
            (true, false) => -1.0,
            // All of it in half a block.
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
    fn nearest(&self, p: Vec3) -> (usize, f32) {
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

/// A place on rails.
pub(crate) struct Spot {
    pub cell: IVec3,
    pub track: Track,
    pub route: Route,
    /// Which one of the route's.
    pub leg: usize,
    /// How far it is from the middle of the cell, 0 to 0.5.
    pub out: f32,
}

impl Spot {
    /// Where the bottom of wheels is there.
    pub fn pos(&self) -> Point {
        (self.cell.as_vec3() + self.route.place(self.leg, self.out) + Vec3::Y * (RAIL + GAP)).into()
    }

    /// Which way the rails go there, the one of the two that's closer to another direction, and how far up they go in a block.
    pub fn along(&self, way: Vec3) -> (Vec3, f32) {
        let (out, slope) = (self.route.way(self.leg, self.out), self.route.slope(self.leg));
        if out.dot(way) < 0.0 { (-out, -slope) } else { (out, slope) }
    }
}

/// How far something got.
pub(crate) struct Rolled {
    pub pos: Point,
    /// Which way it went at the end.
    pub way: Vec3,
    /// Whether it may go on: nothing is in its way, and there are more rails.
    pub goes_on: bool,
    /// Whether something was in its way after they ended.
    pub is_stopped: bool,
}

impl World {
    fn track(&self, cell: IVec3) -> Option<Track> {
        Some(Track::new(self.at(cell)?.rails()?, |to| self.at(cell + to).unwrap_or_default()))
    }

    /// How much of its weight is felt when something rolls on the rails in a cell.
    pub(crate) fn rails_resist(&self, cell: IVec3) -> f32 {
        resists(self.at(cell).and_then(Block::rail_metal), self.buried(cell))
    }

    /// Where on rails something is, if it is.
    pub(crate) fn on_rails(&self, pos: Point) -> Option<Spot> {
        self.on_rails_towards(pos, Vec3::ZERO)
    }

    /// The same for what goes some way, which matters where it can choose.
    pub(crate) fn on_rails_towards(&self, pos: Point, way: Vec3) -> Option<Spot> {
        let cell = (pos + Vec3::Y * 0.05).floor().as_ivec3();
        // What's at the top of a slope is in the cell above.
        [cell, cell - IVec3::Y].into_iter().find_map(|cell| {
            let track = self.track(cell)?;
            let (route, leg, out) = track.nearest(pos - Point::from(cell.as_vec3()), way);
            let spot = Spot { cell, track, route, leg, out };
            ((spot.pos().y - pos.y).abs() < OFF).then_some(spot)
        })
    }

    /// Roll so many blocks along the rails from somewhere on them, the way that's closest to `way`. At their end it goes on
    /// past them, unless something is in its way.
    pub(crate) fn roll(&self, body: Body, way: Vec3, far: f32) -> Option<Rolled> {
        let mut spot = self.on_rails_towards(body.pos, way)?;
        let mut left = far;
        let mut outward = spot.route.way(spot.leg, spot.out).dot(way) > 0.0;
        if !outward && spot.out <= NEAR {
            (spot.route, spot.leg) = if spot.track.turns_in_middle() {
                spot.track.turned(IVec3::ZERO, way)
            } else {
                (spot.route, 1 - spot.leg)
            };
            outward = true;
        }
        loop {
            let leg = spot.route.legs[spot.leg];
            if !outward {
                let step = left.min(spot.out);
                (spot.out, left) = (spot.out - step, left - step);
                if left <= 0.0 {
                    return Some(Rolled {
                        pos: spot.pos(),
                        way: -spot.route.way(spot.leg, spot.out),
                        goes_on: true,
                        is_stopped: false,
                    });
                }
                // Where lines cross, it can be turned.
                (spot.route, spot.leg) = if spot.track.turns_in_middle() {
                    spot.track.turned(leg.way, way)
                } else {
                    (spot.route, 1 - spot.leg)
                };
                outward = true;
                continue;
            }
            let Some(to) = leg.to else { return Some(self.roll_off(&spot, body, left)) };
            let step = left.min(0.5 - spot.out);
            (spot.out, left) = (spot.out + step, left - step);
            let next = spot.cell + to;
            let track = if left > 0.0 { self.track(next) } else { None };
            let from = track.as_ref().and_then(|t| t.entered(-leg.way, way));
            let (Some(track), Some((route, back))) = (track, from) else {
                let way = spot.route.way(spot.leg, spot.out);
                return Some(Rolled { pos: spot.pos(), way, goes_on: left <= 0.0, is_stopped: false });
            };
            spot = Spot { cell: next, track, route, leg: back, out: 0.5 };
            outward = false;
        }
    }

    /// The same where they end.
    fn roll_off(&self, spot: &Spot, body: Body, far: f32) -> Rolled {
        let (way, start) = (spot.route.legs[spot.leg].way, spot.pos());
        let axis = if way.x != 0 { 0 } else { 2 };
        // Not to where the world isn't loaded yet.
        let wanted = if self.at(spot.cell + way).is_some() { far } else { far.min(0.5 - spot.out) };
        let moved = Body { pos: start, ..body }.free_distance(self, axis, wanted * way[axis] as f32).abs();
        let out = spot.out + moved;
        let on = Spot { out: out.min(0.5), track: spot.track.clone(), ..*spot };
        let pos = on.pos() + way.as_vec3() * (out - on.out);
        Rolled { pos, way: way.as_vec3(), goes_on: moved == far && out < 0.5, is_stopped: moved != far }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::body::InSnow;
    use crate::food::CRATE_HOLDS;
    use crate::{Item, made};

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

    const BASE: IVec3 = IVec3::new(0, 120, 0);

    /// A world with these rails, on stone.
    fn world_with(rails: &[([i32; 3], IVec3)]) -> World {
        let mut world = made::world(1, 2);
        world.prepare(0, 0);
        for &(p, way) in rails {
            world.set(BASE + IVec3::from(p) - IVec3::Y, Block::Stone);
            world.set(BASE + IVec3::from(p), Block::Rails.rails_along(way));
        }
        world
    }

    /// The middle of the first of them.
    fn start(world: &World) -> Point {
        world.on_rails((BASE.as_vec3() + Vec3::new(0.5, RAIL, 0.5)).into()).unwrap().pos()
    }

    /// How far it rolls, and where that gets it, from the start of rails.
    fn rolled(rails: &[([i32; 3], IVec3)], way: Vec3, far: f32) -> (Vec3, Rolled) {
        let world = world_with(rails);
        let pos = start(&world);
        let rolled = world
            .roll(Body { pos, width: 0.9, height: 0.9, in_snow: InSnow::Solid, fits_flaps: false }, way, far)
            .unwrap();
        (rolled.pos - Point::from(BASE.as_vec3()) - Vec3::new(0.5, RAIL + GAP, 0.5), rolled)
    }

    #[test]
    fn it_rolls_around_bends_and_up() {
        let rails = [([0, 0, 0], Z), ([0, 0, 1], Z), ([1, 0, 1], X), ([2, 1, 1], X), ([3, 1, 1], X)];
        let (to, rolled) = rolled(&rails, Vec3::Z, 4.0);
        assert!(to.distance(Vec3::new(3.0, 1.0, 1.0)) < 1e-3 && rolled.goes_on, "{to}");
        assert!(rolled.way.distance(Vec3::X) < 1e-3, "{}", rolled.way);
    }

    /// A line along z, with one from the side of its second cell.
    const JUNCTION: [([i32; 3], IVec3); 4] = [([0, 0, 0], Z), ([0, 0, 1], Z), ([0, 0, 2], Z), ([1, 0, 1], X)];

    #[test]
    fn it_goes_where_it_is_pushed_at_junctions() {
        let aside = Vec3::new(0.8, 0.0, 0.6);
        for (way, to) in [(Vec3::Z, Vec3::Z * 2.0), (aside, Vec3::new(1.0, 0.0, 1.0))] {
            let (at, _) = rolled(&JUNCTION, way, 2.0);
            assert!(at.distance(to) < 1e-3, "{at}, not {to}");
        }
    }

    #[test]
    fn it_can_be_turned_where_lines_cross() {
        let mut rails = JUNCTION.to_vec();
        rails.push(([-1, 0, 1], X));
        for (way, to) in [(Vec3::Z, Vec3::Z * 2.0), (Vec3::new(0.8, 0.0, 0.6), Vec3::new(1.0, 0.0, 1.0))] {
            let (at, _) = rolled(&rails, way, 2.0);
            assert!(at.distance(to) < 1e-3, "{at}, not {to}");
        }
    }

    #[test]
    fn it_can_be_turned_at_junctions_on_slopes() {
        let rails = [([0, 0, 0], Z), ([0, 0, 1], Z), ([0, 0, 2], Z), ([1, 1, 1], X), ([2, 1, 1], X)];
        assert_eq!(track([0, 0, 1], &rails).routes().iter().filter(|route| route.is_bend()).count(), 0);
        for (way, to) in [(Vec3::Z, Vec3::Z * 2.0), (Vec3::new(0.8, 0.0, 0.6), Vec3::new(1.0, 1.0, 1.0))] {
            let (at, _) = rolled(&rails, way, 2.0);
            assert!(at.distance(to) < 1e-3, "{at}, not {to}");
        }
    }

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

    #[test]
    fn it_goes_on_the_same_way_a_bit_at_a_time() {
        let mut crossing = JUNCTION.to_vec();
        crossing.push(([-1, 0, 1], X));
        let mut slope = JUNCTION[..3].to_vec();
        slope.push(([1, 1, 1], X));
        let cell = |p: Point| (p - Point::from(BASE.as_vec3())).floor().as_ivec3();
        for (rails, aside) in [(&JUNCTION[..], X), (&crossing, X), (&slope, X + IVec3::Y)] {
            let world = world_with(rails);
            for step in [0.004, 0.05, 0.13] {
                // By itself it goes straight on. By someone who pushes it to the side, it's turned.
                for (push, to) in [(None, Z * 2), (Some(Vec3::new(0.8, 0.0, 0.6)), Z + aside)] {
                    let mut pos = start(&world);
                    let mut way = Vec3::Z;
                    for _ in 0..(1.8 / step) as u32 {
                        let body = Body { pos, width: 0.9, height: 0.9, in_snow: InSnow::Solid, fits_flaps: false };
                        let rolled = world.roll(body, push.unwrap_or(way), step).unwrap();
                        (pos, way) = (rolled.pos, rolled.way);
                    }
                    assert_eq!(cell(pos), to, "{rails:?} {step} {push:?}");
                }
            }
        }
    }

    #[test]
    fn it_rolls_off_the_end() {
        let (to, rolled) = rolled(&[([0, 0, 0], Z), ([0, 0, 1], Z)], Vec3::Z, 2.0);
        assert!(to.distance(Vec3::Z * 2.0) < 1e-3 && !rolled.goes_on, "{to}");
    }

    #[test]
    fn snow_makes_it_harder() {
        assert!(resists(None, 0) < 0.3 * resists(None, 4) && resists(None, 4) < resists(None, 8));
        assert!(resists(None, 8) < pulls_down(1.0));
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

    #[test]
    fn old_worlds_have_wooden_ones() {
        assert_eq!(["rails", "rails along x"].map(Block::named), [Some(Block::Rails), Some(Block::RailsX)]);
        assert_eq!(Item::named("rails"), Some(Item::Block(Block::Rails)));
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
}
