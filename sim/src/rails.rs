//! Rails, and how what's on them rolls. Each joins the rails beside it that either of them points to, and those a block
//! higher or lower, so what shape it has follows from what's around it. With more than two of them it's a junction, where
//! what's pushed goes whichever way it's pushed.

use crate::block::WAYS;
use crate::body::{Body, GAP};
use crate::{Block, Point, World};
use glam::{IVec3, Vec3};
use std::f32::consts::FRAC_PI_2;

/// How high wheels are on them.
pub const RAIL: f32 = 0.14;
/// How much of its weight is felt when something rolls on them, and how much more for each layer of snow on them.
const ROLLS: f32 = 0.02;
const IN_SNOW: f32 = 0.03;
/// How close to the middle of a cell something is there, in blocks.
const NEAR: f32 = 1e-4;
/// How far off rails something can be and still be on them, up or down.
const OFF: f32 = 0.4;

/// How much of its weight is felt when something rolls on rails with this many layers of snow on them.
pub(crate) fn resists(buried: u8) -> f32 {
    ROLLS + IN_SNOW * f32::from(buried)
}

/// How much of its weight pulls something down a slope, which is how far that goes up in a block.
pub(crate) fn pulls_down(slope: f32) -> f32 {
    slope / (1.0 + slope * slope).sqrt()
}

impl Block {
    /// The axis that rails were laid along, if it's those.
    pub fn rails(self) -> Option<IVec3> {
        match self {
            Block::Rails => Some(IVec3::Z),
            Block::RailsX => Some(IVec3::X),
            _ => None,
        }
    }

    /// Rails along the axis that a direction is on.
    pub(crate) fn of_rails(way: IVec3) -> Self {
        if way.x != 0 { Block::RailsX } else { Block::Rails }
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
    fn goes_up(self) -> bool {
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

    pub fn is_bend(&self) -> bool {
        self.legs.len() == 2 && !self.is_straight()
    }

    fn is_straight(&self) -> bool {
        self.legs.len() == 2 && self.legs[0].way == -self.legs[1].way
    }

    /// Whether it goes up evenly from one side to the other.
    fn is_ramp(&self) -> bool {
        self.is_straight() && self.legs[0].goes_up() != self.legs[1].goes_up()
    }

    pub fn is_level(&self) -> bool {
        !self.legs.iter().any(|leg| leg.goes_up())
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
        let out = |leg: &Leg| from.dot(leg.way.as_vec3());
        let legs = self.legs.iter().map(out).enumerate();
        let (leg, out) = legs.max_by(|a, b| a.1.total_cmp(&b.1)).expect("it has legs");
        (leg, out.clamp(0.0, 0.5))
    }

    /// The leg that goes that way the most, other than one.
    fn towards(&self, way: Vec3, except: Option<usize>) -> usize {
        let along = |&i: &usize| self.legs[i].way.as_vec3().dot(way);
        let legs = (0..self.legs.len()).filter(|&i| Some(i) != except);
        legs.max_by(|a, b| along(a).total_cmp(&along(b))).expect("it has at least two")
    }
}

/// A place on rails.
pub(crate) struct Spot {
    pub cell: IVec3,
    pub track: Track,
    pub leg: usize,
    /// How far it is from the middle of the cell, 0 to 0.5.
    pub out: f32,
}

impl Spot {
    /// Where the bottom of wheels is there.
    pub fn pos(&self) -> Point {
        (self.cell.as_vec3() + self.track.place(self.leg, self.out) + Vec3::Y * (RAIL + GAP)).into()
    }

    /// Which way the rails go there, the one of the two that's closer to another direction, and how far up they go in a block.
    pub fn along(&self, way: Vec3) -> (Vec3, f32) {
        let (out, slope) = (self.track.way(self.leg, self.out), self.track.slope(self.leg));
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
}

impl World {
    fn track(&self, cell: IVec3) -> Option<Track> {
        Some(Track::new(self.at(cell)?.rails()?, |to| self.at(cell + to).unwrap_or_default()))
    }

    /// Where on rails something is, if it is.
    pub(crate) fn on_rails(&self, pos: Point) -> Option<Spot> {
        let cell = (pos + Vec3::Y * 0.05).floor().as_ivec3();
        // What's at the top of a slope is in the cell above.
        [cell, cell - IVec3::Y].into_iter().find_map(|cell| {
            let track = self.track(cell)?;
            let (leg, out) = track.nearest(pos - Point::from(cell.as_vec3()));
            let spot = Spot { cell, track, leg, out };
            ((spot.pos().y - pos.y).abs() < OFF).then_some(spot)
        })
    }

    /// Roll so many blocks along the rails from somewhere on them, the way that's closest to `way`. At their end it goes on
    /// past them, unless something is in its way.
    pub(crate) fn roll(&self, body: Body, way: Vec3, far: f32) -> Option<Rolled> {
        let mut spot = self.on_rails(body.pos)?;
        let mut left = far;
        let mut outward = if spot.out > NEAR {
            spot.track.way(spot.leg, spot.out).dot(way) > 0.0
        } else {
            spot.leg = spot.track.towards(way, None);
            true
        };
        loop {
            let leg = spot.track.legs[spot.leg];
            if !outward {
                let step = left.min(spot.out);
                (spot.out, left) = (spot.out - step, left - step);
                if left <= 0.0 {
                    return Some(Rolled { pos: spot.pos(), way: -spot.track.way(spot.leg, spot.out), goes_on: true });
                }
                spot.leg = spot.track.towards(way, Some(spot.leg));
                outward = true;
                continue;
            }
            let Some(to) = leg.to else { return Some(self.roll_off(&spot, body, left)) };
            let step = left.min(0.5 - spot.out);
            (spot.out, left) = (spot.out + step, left - step);
            let next = spot.cell + to;
            let track = if left > 0.0 { self.track(next) } else { None };
            let back = track.as_ref().and_then(|t| t.legs.iter().position(|l| l.way == -leg.way));
            let (Some(track), Some(back)) = (track, back) else {
                return Some(Rolled { pos: spot.pos(), way: spot.track.way(spot.leg, spot.out), goes_on: left <= 0.0 });
            };
            spot = Spot { cell: next, track, leg: back, out: 0.5 };
            outward = false;
        }
    }

    /// The same where they end.
    fn roll_off(&self, spot: &Spot, body: Body, far: f32) -> Rolled {
        let (way, start) = (spot.track.legs[spot.leg].way, spot.pos());
        let axis = if way.x != 0 { 0 } else { 2 };
        // Not to where the world isn't loaded yet.
        let wanted = if self.at(spot.cell + way).is_some() { far } else { far.min(0.5 - spot.out) };
        let moved = Body { pos: start, ..body }.free_distance(self, axis, wanted * way[axis] as f32).abs();
        let out = spot.out + moved;
        let on = Spot { out: out.min(0.5), track: spot.track.clone(), ..*spot };
        let pos = on.pos() + way.as_vec3() * (out - on.out);
        Rolled { pos, way: way.as_vec3(), goes_on: moved == far && out < 0.5 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made;

    /// Rails, by where they are, and stone under all of them.
    fn laid(rails: &[([i32; 3], IVec3)]) -> impl Fn(IVec3) -> Block {
        let rails: Vec<_> = rails.iter().map(|&(p, way)| (IVec3::from(p), way)).collect();
        move |p| {
            let here = rails.iter().find(|r| r.0 == p).map(|r| Block::of_rails(r.1));
            let holds = rails.iter().any(|r| r.0 - IVec3::Y == p);
            here.unwrap_or(if holds { Block::Stone } else { Block::Air })
        }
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
        let track = track([0, 0, 0], &rails);
        assert!(track.is_straight());
        assert_eq!(track.legs[0], Leg { way: Z, to: Some(Z) });
        assert_eq!(track.legs[1], Leg { way: -Z, to: None });
    }

    #[test]
    fn rails_bend_whichever_way_the_corner_was_laid() {
        for corner in [X, Z] {
            let track = track([0, 0, 0], &[([0, 0, 0], corner), ([0, 0, 1], Z), ([1, 0, 0], X)]);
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
            for (i, leg) in here.legs.iter().enumerate() {
                let Some(to) = leg.to else { continue };
                let next = IVec3::from(at) + to;
                let there = track(next.to_array(), &rails);
                let back = there.legs.iter().position(|l| l.to == Some(-to)).expect("it's joined from both sides");
                let a = IVec3::from(at).as_vec3() + here.place(i, 0.5);
                let b = next.as_vec3() + there.place(back, 0.5);
                assert!(a.distance(b) < 1e-5, "{at:?} to {next}: {a} and {b}");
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
            let track = track([0, 0, 0], &rails);
            for (leg, out) in (0..2).flat_map(|leg| [0.1, 0.3, 0.5].map(|out| (leg, out))) {
                let (found, at) = track.nearest(track.place(leg, out));
                assert!(found == leg && (at - out).abs() < 1e-4, "{found} {at}, not {leg} {out}");
                // It goes where its places do.
                let ahead = (track.place(leg, out) - track.place(leg, out - 0.01)).with_y(0.0).normalize();
                assert!(ahead.dot(track.way(leg, out)) > 0.99, "{ahead}");
            }
        }
    }

    /// How far it rolls, and where that gets it, from the start of rails laid on flat ground.
    fn rolled(rails: &[([i32; 3], IVec3)], way: Vec3, far: f32) -> (Vec3, Rolled) {
        let mut world = made::world(1, 2);
        world.prepare(0, 0);
        let base = IVec3::new(0, 120, 0);
        for &(p, way) in rails {
            world.set(base + IVec3::from(p) - IVec3::Y, Block::Stone);
            world.set(base + IVec3::from(p), Block::of_rails(way));
        }
        let pos = world.on_rails((base.as_vec3() + Vec3::new(0.5, RAIL, 0.5)).into()).unwrap().pos();
        let rolled = world.roll(Body { pos, width: 0.9, height: 0.9, sinks: 0 }, way, far).unwrap();
        (rolled.pos - Point::from(base.as_vec3()) - Vec3::new(0.5, RAIL + GAP, 0.5), rolled)
    }

    #[test]
    fn it_rolls_around_bends_and_up() {
        let rails = [([0, 0, 0], Z), ([0, 0, 1], Z), ([1, 0, 1], X), ([2, 1, 1], X), ([3, 1, 1], X)];
        let (to, rolled) = rolled(&rails, Vec3::Z, 4.0);
        assert!(to.distance(Vec3::new(3.0, 1.0, 1.0)) < 1e-3 && rolled.goes_on, "{to}");
        assert!(rolled.way.distance(Vec3::X) < 1e-3, "{}", rolled.way);
    }

    #[test]
    fn it_goes_where_it_is_pushed_at_junctions() {
        let rails = [([0, 0, 0], Z), ([0, 0, 1], Z), ([0, 0, 2], Z), ([1, 0, 1], X)];
        for (way, to) in [(Vec3::Z, Vec3::Z * 2.0), (Vec3::new(0.8, 0.0, 0.6), Vec3::new(1.0, 0.0, 1.0))] {
            let (at, _) = rolled(&rails, way, 2.0);
            assert!(at.distance(to) < 1e-3, "{at}, not {to}");
        }
    }

    #[test]
    fn it_rolls_off_the_end() {
        let (to, rolled) = rolled(&[([0, 0, 0], Z), ([0, 0, 1], Z)], Vec3::Z, 2.0);
        assert!(to.distance(Vec3::Z * 2.0) < 1e-3 && !rolled.goes_on, "{to}");
    }

    #[test]
    fn snow_makes_it_harder() {
        assert!(resists(0) < 0.2 * resists(4) && resists(4) < resists(8));
        assert!(resists(8) < pulls_down(1.0));
    }
}
