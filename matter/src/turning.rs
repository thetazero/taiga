//! Axles, and the wheels, sails and engines on them.

use crate::block::{EngineSize, Turner};
use crate::grid::grid;
use glam::{IVec3, Vec3};

/// How far paddles and sails reach from the axis, in blocks.
pub const PADDLES: f32 = 1.45;
pub const SAILS: f32 = 3.4;

impl Turner {
    /// How hard it is to get to turn, and to stop.
    pub fn inertia(self) -> f32 {
        match self {
            Turner::Axle => 0.2,
            Turner::WaterWheel => 5.0,
            Turner::Windmill => 15.0,
            Turner::Engine(EngineSize::Small) => 4.0,
            Turner::Engine(EngineSize::Medium) => 10.0,
            Turner::Engine(EngineSize::Large) => 25.0,
        }
    }

    /// How much it holds back what turns it.
    pub fn rubs(self) -> f32 {
        match self {
            Turner::Axle => 0.05,
            Turner::WaterWheel | Turner::Windmill | Turner::Engine(_) => 0.1,
        }
    }

    /// How far from the axis it reaches, if that's out of its cell.
    fn reach(self) -> Option<f32> {
        match self {
            Turner::Axle | Turner::Engine(_) => None,
            Turner::WaterWheel => Some(PADDLES),
            Turner::Windmill => Some(SAILS),
        }
    }

    /// The other cells that it turns through, from its own.
    pub fn sweeps(self, axis: IVec3) -> impl Iterator<Item = IVec3> {
        let reach = self.reach().unwrap_or(0.0);
        let cells = reach.ceil() as i32;
        let across = IVec3::Y.cross(axis);
        let all = grid(-cells..=cells, -cells..=cells).map(move |(a, up)| across * a + IVec3::Y * up);
        // By the corner that's the nearest.
        all.filter(move |d| *d != IVec3::ZERO && (d.as_vec3().abs() - 0.5).max(Vec3::ZERO).length() < reach)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheels_turn_through_what_they_reach() {
        for axis in [IVec3::X, IVec3::Z] {
            let cells = |turner: Turner| turner.sweeps(axis).inspect(|d| assert_eq!(d.dot(axis), 0)).count();
            assert_eq!([Turner::Axle, Turner::WaterWheel, Turner::Windmill].map(cells), [0, 8, 44]);
        }
    }
}
