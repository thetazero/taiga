//! Blocks after quarter turns, seen from above.

use crate::Block;
use crate::block::Torch;
use glam::IVec3;

impl Block {
    /// The same after some quarter turns to the right, seen from above.
    pub fn spun(self, turns: u8) -> Self {
        if let Some(bed) = self.bed() {
            return Block::of_bed(bed.is_head, spin(bed.way, turns));
        }
        if let Some(to_other) = self.large_bed() {
            return Block::of_large_bed(spin(to_other, turns));
        }
        if let Some(stairs) = self.stairs() {
            return self.up_to(spin(stairs.way, turns));
        }
        if let Some(axis) = self.rails() {
            return self.rails_along(spin(axis, turns));
        }
        if let Some(on) = self.ladder() {
            return self.hung_on(spin(on, turns));
        }
        if let Some(trapdoor) = self.trapdoor() {
            return self.hinged_on(spin(trapdoor.hinge, turns));
        }
        if let Some(back) = self.chair() {
            return self.backed_to(spin(back, turns));
        }
        if let Some(back) = self.shelf() {
            return self.shelf_on(spin(back, turns));
        }
        if let Some(on) = self.antlers() {
            return Block::antlers_on(spin(on, turns));
        }
        if let Some(on) = self.tooth() {
            return Block::tooth_on(spin(on, turns));
        }
        if self.is_sign() {
            return self.sign_spun(turns);
        }
        let torch = self.torch().and_then(|t| Torch { on: spin(t.on, turns), ..t }.block());
        torch.unwrap_or_else(|| self.turned(spin(self.axis(), turns)))
    }
}

/// Turn a direction to the right, seen from above.
pub fn spin(d: IVec3, turns: u8) -> IVec3 {
    (0..turns % 4).fold(d, |d, _| IVec3::new(-d.z, d.y, d.x))
}
