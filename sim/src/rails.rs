//! Rails, and how what's on them rolls. Each joins the rails beside it that either of them points to, and those a block
//! higher or lower, so what shape it has follows from what's around it. With three of them it's a junction, with a curve from
//! the one at the side to both others. With four, two lines cross. What's pushed goes whichever way it's pushed: at a
//! junction it takes that curve, and where lines cross it's turned in the middle. It also is at a junction on a slope, which
//! has no curves.

pub use taiga_matter::rails::*;
use crate::block::{Table, WAYS};
use crate::body::{Body, GAP};
use crate::{Block, Metal, Point, World};
use glam::{IVec3, Vec3};
use std::f32::consts::FRAC_PI_2;
use std::sync::LazyLock;

/// How close to the middle of a cell something is there, in blocks.
const NEAR: f32 = 1e-4;
/// How far off rails something can be and still be on them, up or down.
const OFF: f32 = 0.4;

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
