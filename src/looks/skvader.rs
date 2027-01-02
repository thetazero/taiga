use super::*;

/// The front and the legs of a hare, and the back, wings and tail of a capercaillie hen.
pub(super) const LOOK: Look = Look {
    parts: &[
        part([-2.5, 2.0, -3.5], [2.5, 6.5, 0.4], HARE).fat(1.0),
        part([-2.4, 2.2, 0.4], [2.4, 6.3, 4.2], PLUMAGE).fat(1.0),
        part([-2.0, 4.5, -6.5], [2.0, 8.0, -2.5], HARE).head().down(2.3),
        // Its ears lie back in the wind.
        part([-1.7, 8.0, -4.2], [-0.5, 12.0, -3.2], HARE)
            .head()
            .lies([-1.7, 5.7, -4.0], [-0.5, 6.9, 0.5])
            .flies([-1.7, 6.9, -3.2], [-0.5, 7.9, 1.0]),
        part([0.5, 8.0, -4.2], [1.7, 12.0, -3.2], HARE)
            .head()
            .lies([0.5, 5.7, -4.0], [1.7, 6.9, 0.5])
            .flies([0.5, 6.9, -3.2], [1.7, 7.9, 1.0]),
        part([-2.2, 6.0, -5.5], [2.2, 7.0, -4.7], DARK).head().shut(),
        // The tail, which is a fan.
        part([-1.7, 4.0, 4.0], [1.7, 5.4, 5.6], PLUMAGE),
        part([-2.6, 4.1, 5.6], [2.6, 5.3, 7.2], RUST),
        part([-3.2, 4.1, 7.2], [3.2, 5.3, 8.2], DARK),
        part([-3.2, 4.1, 8.2], [3.2, 5.3, 8.8], PALE),
    ],
    legs: Legs { long: 2.5, thick: 1.5, aside: 1.5, along: 2.5, layer: HARE },
    half: 2.5,
    middle: 4.5,
    lies: 1.8,
    wings: Some(Wings {
        span: 9.5,
        thick: 0.6,
        along: (-1.4, 3.4),
        height: 6.0,
        layer: PLUMAGE,
        tip: DARK,
        // Short wings for all that hare.
        beats: 30.0,
        swings: 0.9,
        leans: 0.0,
    }),
    ..Look::DEFAULT
};
