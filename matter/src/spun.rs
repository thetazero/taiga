//! Blocks after quarter turns, seen from above.

use crate::Block;
use glam::IVec3;

impl Block {
    /// The same after some quarter turns to the right, seen from above.
    pub fn spun(self, turns: u8) -> Self {
        if let Some(way) = self.way() {
            return self.put_to(spin(way, turns));
        }
        if let Some(axis) = self.rails() {
            return self.rails_along(spin(axis, turns));
        }
        self.sign_spun(turns).unwrap_or_else(|| self.turned(spin(self.axis(), turns)))
    }
}

/// Turn a direction to the right, seen from above.
pub fn spin(d: IVec3, turns: u8) -> IVec3 {
    (0..turns % 4).fold(d, |d, _| IVec3::new(-d.z, d.y, d.x))
}
