use super::*;
use crate::textures::EMBERS;

/// A falcon of soot and embers. The flames on its back are drawn by `flames`.
pub(super) const LOOK: Look = Look {
    parts: &[
        part([-2.2, 2.4, -2.6], [2.2, 7.4, 3.0], RUST).fat(0.5),
        // The breast glows.
        part([-1.8, 2.8, -3.4], [1.8, 7.8, -1.8], EMBERS).fat(0.5),
        part([-1.6, 7.4, -4.0], [1.6, 10.8, -0.8], RUST).head().down(1.4),
        // A dark hood, and the stripe of a falcon below each eye.
        part([-1.7, 10.0, -3.8], [1.7, 11.0, -0.7], DARK).head().down(1.4),
        part([-1.8, 8.0, -3.2], [1.8, 9.4, -2.5], DARK).head().down(1.4),
        part([-1.8, 9.4, -3.4], [1.8, 10.0, -2.8], EMBERS).head().shut(),
        part([-0.5, 8.5, -5.2], [0.5, 9.6, -4.0], BEAK).head().down(1.4),
        part([-0.4, 7.9, -5.4], [0.4, 8.7, -4.8], DARK).head().down(1.4),
        // A long tail, which burns at its end.
        part([-1.6, 2.6, 3.0], [1.6, 3.8, 6.0], DARK),
        part([-1.9, 2.6, 6.0], [1.9, 3.6, 9.0], EMBERS),
    ],
    legs: Legs { long: 2.4, thick: 0.9, aside: 1.2, along: 0.0, layer: BEAK },
    half: 2.2,
    middle: 4.9,
    lies: 1.6,
    wings: Some(Wings {
        span: 13.0,
        thick: 0.6,
        along: (-2.6, 2.2),
        height: 6.8,
        layer: RUST,
        tip: EMBERS,
        beats: 13.0,
        swings: 0.8,
        leans: 0.0,
    }),
    ..Look::DEFAULT
};
