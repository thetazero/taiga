//! Running straight away from something, without looking for a way.

use crate::footing::{Spot, fits};
use crate::moves::{DOWN, Moves};
use crate::{Gait, Ground};
use glam::Vec3;
use std::f32::consts::FRAC_PI_2;
use taiga_matter::bodies::{GAP, burned_from};
use taiga_matter::{Block, Point, heading};

/// How far ahead those that run without looking for a way want it to be clear, or at least, where it's narrow, and every how
/// far they check, in blocks.
const CLEAR_AHEAD: [f32; 2] = [3.0, 1.0];
const CHECKS: f32 = 0.5;
/// By how much they turn aside for that, in radians: never back to what they run from.
const TURNS_ASIDE: [f32; 5] = [0.0, 0.4, 0.8, 1.2, FRAC_PI_2];

impl Ground<'_> {
    /// Which way to run from here for something this wide, straight `away` or only aside for what's right ahead, if any is
    /// open. Of two that are as good, it's the one on the side that it's `going` to already.
    pub fn way_off(self, gait: &Gait, (pos, width): (Point, f32), away: Vec3, going: Vec3) -> Option<Vec3> {
        let moves = Moves::new(self, gait);
        let find = |wet: bool| {
            let is_open = |way: Vec3, far| moves.runs_on(pos, width, way, far) == Some(wet);
            CLEAR_AHEAD.into_iter().find_map(|far| ways_off(away, going).find(|way| is_open(*way, far)))
        };
        // Only into water if there's nowhere else to go.
        find(false).or_else(|| find(true))
    }
}

impl Moves<'_> {
    /// Whether something this wide gets straight on this way for so many blocks, and if so, whether it goes
    /// into water there, or doesn't get out if it's in some.
    fn runs_on(&self, pos: Point, width: f32, way: Vec3, far: f32) -> Option<bool> {
        let start = self.treads.at(self.start(pos, width)?)?;
        let aside = aside(way, width);
        let (mut here, mut meets_water) = (start, false);
        let burns = |pos: Point| {
            burned_from(pos, width, 1.0).any(|p| self.ground.chunks.at(p).is_some_and(Block::burns_bodies))
        };
        let mut burning = burns(pos);
        let mut at = pos.floor().as_ivec3();
        for i in 1..=(far / CHECKS) as i32 {
            let leaps = self.leaps_from(at.with_y(here.y()), here.is_wet());
            let next = |side: Vec3, falls: f32| {
                let p = (pos + side + way * (i as f32 * CHECKS)).floor().as_ivec3();
                let gets_to = |spot: &&Spot| {
                    (-falls..=leaps).contains(&here.rise(**spot))
                        && fits(here.clearance(**spot), self.gait.tall)
                        && (self.gait.fits_flaps || !spot.is_flap())
                };
                self.treads.column(p.x, p.z).iter().rev().find(gets_to).copied()
            };
            // Its sides may be over a drop, however deep, as its middle holds it up.
            let sides = [next(aside, f32::INFINITY)?, next(-aside, f32::INFINITY)?];
            here = next(Vec3::ZERO, DOWN as f32)?;
            // They may not get over lava or a fire, though, only out of what it's in.
            let was_burning = burning;
            burning = burns((pos + way * (i as f32 * CHECKS)).with_y(here.height()));
            if burning && !was_burning {
                return None;
            }
            at = (pos + way * (i as f32 * CHECKS)).floor().as_ivec3();
            meets_water |= here.is_wet() || sides.into_iter().any(Spot::is_wet);
        }
        (!burning).then_some(if start.is_wet() { here.is_wet() } else { meets_water })
    }
}

/// How far it is from the middle of something this wide to its right side, as it goes this way.
pub fn aside(way: Vec3, width: f32) -> Vec3 {
    Vec3::new(-way.z, 0.0, way.x) * (width / 2.0 - GAP)
}

/// The ways that lead away from something, the straightest first. Of two that are as good, it's the one on the side that
/// it's `going` to already.
fn ways_off(away: Vec3, going: Vec3) -> impl Iterator<Item = Vec3> {
    let yaw = heading::yaw(away);
    let side = if heading::angle(heading::yaw(going) - yaw) < 0.0 { -1.0 } else { 1.0 };
    TURNS_ASIDE
        .into_iter()
        .flat_map(move |turn| [turn * side, -turn * side])
        .skip(1)
        .map(move |by| heading::ahead(yaw + by))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_turns_aside_as_little_as_it_can_and_never_back() {
        let ways: Vec<_> = ways_off(Vec3::X, Vec3::new(0.5, 0.0, 1.0)).collect();
        assert!(ways[0].distance(Vec3::X) < 1e-5);
        assert!(ways.windows(2).all(|w| w[0].x >= w[1].x - 1e-5) && ways.iter().all(|w| w.x > -1e-5));
        assert!(ways[1].z > 0.0 && ways[2].z < 0.0, "first the way it's going");
    }
}
