//! Which way something faces: how far it's turned from north, which is -z, towards the east, which is x. In radians.

use glam::Vec3;
use std::f32::consts::{PI, TAU};

/// What it's turned by to face this way. How steep that is doesn't matter.
pub fn yaw(way: Vec3) -> f32 {
    way.x.atan2(-way.z)
}

/// The way that something faces which is turned by this much.
pub fn ahead(yaw: f32) -> Vec3 {
    Vec3::new(yaw.sin(), 0.0, -yaw.cos())
}

/// The same angle, from -PI to PI. Of how far it is from one yaw to another, that's the short way.
pub fn angle(a: f32) -> f32 {
    (a + PI).rem_euclid(TAU) - PI
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_turned_to_where_it_faces() {
        assert_eq!([Vec3::NEG_Z, Vec3::X, Vec3::NEG_X].map(yaw), [0.0, PI / 2.0, -PI / 2.0]);
        for i in -3..4 {
            let way = i as f32 * 0.9;
            assert!((yaw(ahead(way) * 3.0 + Vec3::Y) - way).abs() < 1e-5, "{way}");
        }
    }

    #[test]
    fn it_turns_the_short_way() {
        assert!((angle(TAU - 0.1 - 0.1) + 0.2).abs() < 1e-5);
        assert!((angle(0.1 - (TAU - 0.1)) - 0.2).abs() < 1e-5);
    }
}
