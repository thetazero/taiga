//! How things fall, in blocks and seconds.

use crate::Entity;

/// How much faster what falls gets in each second.
pub const GRAVITY: f32 = 28.0;

/// How far something has to fall to get this fast, or gets up that jumps this fast.
pub fn height_for(speed: f32) -> f32 {
    speed.powi(2) / (2.0 * GRAVITY)
}

impl Entity {
    /// Get faster on its way down for so many seconds, but no faster than that.
    pub fn fall(&mut self, seconds: f32, fastest: f32) {
        self.velocity.y = (self.velocity.y - GRAVITY * seconds).max(-fastest);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    #[test]
    fn what_falls_gets_as_fast_as_that_height_takes_and_no_faster_than_it_may() {
        let mut entity = Entity::at(Vec3::ZERO);
        let mut fell = 0.0;
        for _ in 0..600 {
            entity.fall(0.001, 50.0);
            fell -= entity.velocity.y * 0.001;
        }
        assert!((height_for(entity.velocity.y) - fell).abs() < 0.01, "{fell}");
        entity.fall(10.0, 50.0);
        assert_eq!(entity.velocity.y, -50.0);
    }
}
