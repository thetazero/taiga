use super::*;
use crate::textures::EMBERS;

/// A falcon of soot and embers. The flames on its back are drawn by `flames`.
pub(super) const LOOK: Look = Look {
    parts: &[
        part([-2.2, 2.6, -2.8], [2.2, 7.0, 2.8], RUST).fat(0.5),
        // The breast glows.
        part([-1.6, 3.0, -3.3], [1.6, 7.3, -1.6], EMBERS).fat(0.5),
        // Its back and its folded wings are of soot, and go over its tail.
        part([-1.9, 6.0, -2.2], [1.9, 7.5, 4.6], DARK).fat(0.4),
        part([-1.4, 7.0, -3.9], [1.4, 9.7, -1.1], RUST).head().down(1.4),
        // A dark hood, and the stripe of a falcon below each eye.
        part([-1.5, 9.2, -3.7], [1.5, 10.0, -0.8], DARK).head().down(1.4),
        part([-1.6, 7.5, -3.3], [1.6, 8.4, -2.6], DARK).head().down(1.4),
        part([-1.6, 8.4, -3.4], [1.6, 9.0, -2.8], EMBERS).head().shut(),
        part([-0.5, 7.9, -4.8], [0.5, 8.8, -3.9], BEAK).head().down(1.4),
        part([-0.4, 7.4, -5.0], [0.4, 8.0, -4.4], DARK).head().down(1.4),
        // A long tail, which burns at its end.
        part([-1.3, 4.2, 2.6], [1.3, 5.2, 6.0], DARK),
        part([-1.7, 4.0, 6.0], [1.7, 5.0, 9.0], EMBERS),
    ],
    legs: Legs { long: 2.4, thick: 0.9, aside: 1.2, along: 0.0, layer: BEAK },
    half: 2.2,
    middle: 4.9,
    lies: 1.6,
    wings: Some(Wings {
        span: 13.0,
        thick: 0.6,
        along: (-2.4, 2.3),
        height: 6.5,
        layer: RUST,
        tip: EMBERS,
        beats: 13.0,
        swings: 0.8,
        leans: 0.0,
    }),
    ..Look::DEFAULT
};
