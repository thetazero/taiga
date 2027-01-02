use super::*;

pub(super) const LOOK: Look = Look {
    parts: &[
        part([-3.2, 3.2, -5.0], [3.2, 8.8, 5.0], RAT).fat(1.0),
        part([-2.6, 3.8, -6.4], [2.6, 9.2, -4.0], PALE).fat(1.0),
        part([-2.6, 2.7, -4.0], [2.6, 3.4, 6.0], PALE).fat(1.0),
        // The neck and the head.
        part([-1.1, 7.5, -7.0], [1.1, 14.5, -4.8], DARK)
            .down(4.5)
            .flies([-1.1, 6.6, -12.0], [1.1, 8.6, -5.0])
            .collar(0.42, 0.62),
        part([-1.4, 13.5, -8.2], [1.4, 16.4, -4.6], DARK).head().down(4.5).flies([-1.4, 6.4, -15.2], [1.4, 9.2, -11.6]),
        part([-0.8, 13.7, -10.2], [0.8, 14.9, -8.2], RUST)
            .head()
            .down(4.5)
            .flies([-0.8, 6.7, -17.2], [0.8, 7.9, -15.2]),
        part([-1.5, 13.4, -6.8], [1.5, 15.0, -5.4], PALE).head().down(4.5).flies([-1.5, 6.3, -13.8], [1.5, 8.0, -12.4]),
        // The tail.
        part([-2.4, 4.6, 5.0], [2.4, 8.0, 7.0], PALE),
        part([-2.2, 6.4, 6.0], [2.2, 7.6, 9.0], DARK),
    ],
    legs: Legs { long: 3.4, thick: 1.0, aside: 1.5, along: 0.0, layer: RUST },
    half: 3.3,
    middle: 6.0,
    lies: 2.6,
    wings: Some(Wings {
        span: 17.0,
        thick: 0.8,
        along: (-3.8, 3.2),
        height: 8.2,
        layer: RAT,
        tip: DARK,
        beats: 12.0,
        swings: 0.55,
        leans: 0.0,
    }),
    chick: Some(Chick { down: YELLOW, back: OLIVE }),
    floats: Some(Floats { up: 0.5, draft: 4.9 }),
    ..Look::DEFAULT
};
