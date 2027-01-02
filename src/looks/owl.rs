use super::*;

pub(super) const LOOK: Look = Look {
    parts: &[
        // Upright.
        part([-2.6, 1.6, -2.0], [2.6, 8.5, 2.2], OWL).fat(1.0),
        part([-2.0, 2.0, -2.5], [2.0, 8.0, -1.9], PALE).fat(1.0),
        part([-3.0, 8.0, -2.6], [3.0, 13.0, 2.2], OWL).head().down(0.8),
        // The face.
        part([-2.6, 8.5, -3.0], [2.6, 12.4, -2.5], PALE).head().down(0.8),
        part([-0.4, 9.2, -3.7], [0.4, 10.3, -2.9], BEAK).head().down(0.8),
        part([-0.3, 10.3, -3.1], [0.3, 12.6, -2.7], OWL).head().down(0.8),
        part([-2.1, 10.2, -3.15], [-0.6, 11.7, -2.9], BEAK).head().shut(),
        part([0.6, 10.2, -3.15], [2.1, 11.7, -2.9], BEAK).head().shut(),
        part([-1.65, 10.6, -3.25], [-1.0, 11.3, -3.0], DARK).head().shut(),
        part([1.0, 10.6, -3.25], [1.65, 11.3, -3.0], DARK).head().shut(),
        // Tufts.
        part([-2.8, 13.0, -2.0], [-1.5, 14.6, -1.2], DARK).head().down(0.8),
        part([1.5, 13.0, -2.0], [2.8, 14.6, -1.2], DARK).head().down(0.8),
        // The tail.
        part([-1.8, 0.6, 1.6], [1.8, 3.6, 3.0], OWL),
    ],
    legs: Legs { long: 1.8, thick: 1.1, aside: 1.3, along: 0.0, layer: PALE },
    half: 2.6,
    middle: 6.0,
    lies: 1.2,
    wings: Some(Wings {
        span: 13.0,
        thick: 0.6,
        along: (-2.6, 3.2),
        height: 8.0,
        layer: OWL,
        tip: DARK,
        beats: 12.0,
        swings: 0.8,
        leans: 0.8,
    }),
    chick: Some(Chick { down: PALE, back: HARE }),
    ..Look::DEFAULT
};
