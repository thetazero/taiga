//! How far north or south a place is, and how warm that makes it.

use crate::torus::AROUND;

/// How much warmer it is at the far south than where the player starts, and colder at the far north, in degrees.
const SOUTH_WARMER: f32 = 22.0;
const NORTH_COLDER: f32 = 18.0;
/// The z of the lines around the world that are the farthest north and south. Going on past one, it's back the other way.
pub const NORTH_RING: i32 = -AROUND / 4;
pub const SOUTH_RING: i32 = AROUND / 4;
/// How sharply the climate turns back there, 0 to 1.
const TURNS: f32 = 0.98;

/// How far north or south a place is, by its z: from -1 in the far north, over 0 where the player starts, to 1 in the far
/// south. Past those it turns back, so it's 0 again halfway around the world.
pub fn latitude(z: f32) -> f32 {
    // Steadily, but for the ends.
    (TURNS * (z / AROUND as f32 * std::f32::consts::TAU).sin()).asin() / TURNS.asin()
}

/// How much warmer it is there, in degrees.
pub fn latitude_warmth(z: f32) -> f32 {
    let latitude = latitude(z);
    latitude * if latitude > 0.0 { SOUTH_WARMER } else { NORTH_COLDER }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_turns_back_at_the_rings() {
        for (ring, farthest) in [(NORTH_RING, -1.0), (SOUTH_RING, 1.0)] {
            let at = |by: i32| latitude((ring + by) as f32) * farthest;
            assert!((at(0) - 1.0).abs() < 1e-3 && at(-500) < at(0) && at(500) < at(0));
        }
    }
}
