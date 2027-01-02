use super::*;
use glam::Vec3;

pub(super) const LOOK: Look = Look {
    parts: &[
        part([-7.0, 7.0, -4.0], [7.0, 20.0, 13.0], BEAR).fat(1.0).sags(),
        // The shoulders, with their hump.
        part([-6.5, 7.5, -11.0], [6.5, 21.0, -4.0], BEAR).fat(0.6).sags(),
        part([-4.0, 21.0, -10.0], [4.0, 23.0, -2.0], BEAR).fat(0.4),
        // The rump.
        part([-6.0, 7.5, 13.0], [6.0, 18.0, 15.5], BEAR).fat(0.8).sags(),
        part([-1.5, 14.0, 15.5], [1.5, 16.5, 17.0], BEAR),
        // The head.
        part([-4.5, 12.5, -19.0], [4.5, 21.0, -11.0], BEAR).head().down(5.5),
        part([-2.4, 12.8, -23.5], [2.4, 16.5, -19.0], DEER).head().down(5.5),
        part([-1.3, 15.2, -24.0], [1.3, 17.0, -22.8], DARK).head().down(5.5),
        part([-4.9, 20.0, -14.5], [-2.2, 23.0, -13.0], BEAR).head().down(5.5),
        part([2.2, 20.0, -14.5], [4.9, 23.0, -13.0], BEAR).head().down(5.5),
        part([-3.2, 17.2, -19.3], [-2.0, 18.4, -18.8], DARK).head().shut(),
        part([2.0, 17.2, -19.3], [3.2, 18.4, -18.8], DARK).head().shut(),
    ],
    legs: Legs { long: 8.0, thick: 4.6, aside: 4.3, along: 9.5, layer: BEAR },
    half: 7.0,
    middle: 13.5,
    lies: 7.0,
    girth: (0.62, 1.4),
    belly: (-3.0, 3.5),
    leg_girth: (0.8, 1.1),
    stance: (0.75, 1.2),
    ..Look::DEFAULT
};

/// How high its mouth is when it stands on all fours, and at most on its hind legs, in blocks.
const MOUTH: (f32, f32) = (0.9, 2.9);
/// How steep it stands then, in radians, how much farther up its hips are, in blocks, and its paws, in radians.
const STEEPEST: f32 = 1.4;
const HIPS_UP: f32 = 0.31;
const PAWS_UP: f32 = 1.0;
/// From its hips to its mouth, in blocks: ahead, and up.
const TO_MOUTH: (f32, f32) = (2.06, 0.41);
/// How far its hips are behind the middle of it.
const HIPS_BACK: f32 = 0.59;
/// How far its mouth is from the middle of the nest, in blocks.
const EATS_FROM: f32 = 0.5;

/// How a bear stands to eat from a bees' nest.
#[derive(Debug)]
pub struct Rears {
    /// How far it's up, 0 to 1.
    pub up: f32,
    /// In radians.
    pub pitch: f32,
    /// How far its hips are over where they usually are, and ahead of that, in blocks.
    pub hips: f32,
    pub ahead: f32,
    /// How far its paws are up, in radians.
    pub paws: f32,
    /// How far its head is down, in sixteenths of a block, for a nest near the ground.
    pub head_down: f32,
}

impl Rears {
    /// How far its head moves while it eats, in sixteenths of a block, and its paws, as a part of how far they're up.
    pub const CHEWS: f32 = 0.6;
    pub const PAWS: f32 = 0.3;

    /// Where the nest's middle is from its feet, in blocks as big as it, and how far it's up, 0 to 1.
    pub fn to(nest: Vec3, up: f32) -> Self {
        let height = nest.y.min(MOUTH.1);
        let steep = ((height - MOUTH.0) / (MOUTH.1 - MOUTH.0)).clamp(0.0, 1.0);
        let pitch = (steep * STEEPEST.sin()).asin();
        // Where its mouth would be if it didn't move ahead.
        let mouth = TO_MOUTH.0 * pitch.cos() - TO_MOUTH.1 * pitch.sin() - HIPS_BACK;
        Self {
            up,
            pitch: pitch * up,
            hips: HIPS_UP * steep * up,
            ahead: (nest.with_y(0.0).length() - EATS_FROM - mouth) * up,
            paws: PAWS_UP * steep * up,
            head_down: ((MOUTH.0 - height).clamp(0.0, 0.5)) * 16.0 * up,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Mat3;

    #[test]
    fn a_bears_mouth_gets_to_a_nest() {
        for up in 0..=3 {
            let nest = Vec3::new(0.0, up as f32 + 0.5, -1.1);
            let rears = Rears::to(nest, 1.0);
            let hips = Vec3::new(0.0, 0.5 + rears.hips, HIPS_BACK - rears.ahead);
            let to_mouth = Vec3::new(0.0, TO_MOUTH.1 - rears.head_down / 16.0, -TO_MOUTH.0);
            let mouth = hips + Mat3::from_rotation_x(rears.pitch) * to_mouth;
            assert!(mouth.distance(nest) < 0.85, "{up} up: {mouth}, {rears:?}");
        }
    }
}
