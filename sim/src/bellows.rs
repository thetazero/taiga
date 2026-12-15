//! Bellows: while they're pumped, the fires next to them burn faster, and give off that much more heat.

use crate::Point;
use crate::heat::SIDES;
use crate::places::Places;
use crate::{Block, Sim, Sound, TICK};
use glam::IVec3;

/// How many times as fast a fire burns that's blown on.
pub const BLOWN: f32 = 4.0;
/// Seconds between strokes while the button is held.
pub(crate) const STROKE: f32 = 0.6;
/// Seconds in which a fire settles back.
const SETTLES: f32 = 3.0;

/// How hard a fire is blown on, 0 to 1.
fn blown(all: &Places<IVec3, f32>, fire: IVec3) -> f32 {
    all.get(&fire).map_or(0.0, |left| (left / SETTLES).min(1.0))
}

/// How many times as fast as usual a fire burns.
pub(crate) fn burns(all: &Places<IVec3, f32>, fire: IVec3) -> f32 {
    1.0 + (BLOWN - 1.0) * blown(all, fire)
}

impl Sim {
    /// How hard a fire is blown on, 0 to 1.
    pub fn blown(&self, fire: IVec3) -> f32 {
        blown(&self.blown, fire)
    }

    pub(crate) fn burns(&self, fire: IVec3) -> f32 {
        burns(&self.blown, fire)
    }

    /// A stroke of the bellows at a cell.
    pub(crate) fn pump(&mut self, bellows: IVec3) {
        for fire in SIDES.map(|side| bellows + side) {
            if self.world.at(fire).is_some_and(|b| b.fire() > 0.0) {
                // It only starts to settle once the next stroke is late.
                self.blown.insert(fire, SETTLES + STROKE + TICK);
            }
        }
        self.hands.until_next_use = STROKE;
        self.hands.swing = Some(0.0);
        self.make_noise(Sound::Pump, bellows.as_vec3() + 0.5);
    }

    pub(crate) fn settle_fires(&mut self) {
        let world = &self.world;
        self.blown.retain(|&p, left| {
            *left -= TICK;
            *left > 0.0 && world.at(p).is_some_and(|b: Block| b.fire() > 0.0)
        });
    }
}
