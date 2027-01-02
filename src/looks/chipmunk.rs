use super::*;

pub(super) const LOOK: Look = Look {
    parts: &[
        part([-1.7, 1.0, -2.2], [1.7, 4.0, 3.0], DEER).fat(1.0),
        part([-1.4, 0.8, -2.0], [1.4, 1.2, 2.6], PALE).fat(1.0),
        // The stripes along its back.
        part([-1.75, 3.2, -2.1], [-1.1, 4.1, 2.9], DARK).fat(1.0),
        part([-0.3, 3.5, -2.1], [0.3, 4.1, 2.9], DARK).fat(1.0),
        part([1.1, 3.2, -2.1], [1.75, 4.1, 2.9], DARK).fat(1.0),
        part([-1.1, 3.5, -2.1], [-0.3, 4.05, 2.9], PALE).fat(1.0),
        part([0.3, 3.5, -2.1], [1.1, 4.05, 2.9], PALE).fat(1.0),
        part([-1.4, 2.2, -4.6], [1.4, 4.8, -2.0], DEER).head().down(1.2),
        part([-0.7, 2.3, -5.4], [0.7, 3.4, -4.6], PALE).head().down(1.2),
        part([-0.3, 3.0, -5.6], [0.3, 3.5, -5.3], DARK).head().down(1.2),
        part([-1.5, 3.6, -4.1], [1.5, 4.2, -3.5], DARK).head().shut(),
        // The cheeks, which it hoards with.
        part([-1.6, 2.4, -4.4], [1.6, 3.4, -2.6], PALE).head().down(1.2),
        part([-1.4, 4.6, -3.0], [-0.5, 5.7, -2.6], DEER).head().down(1.2),
        part([0.5, 4.6, -3.0], [1.4, 5.7, -2.6], DEER).head().down(1.2),
        // The tail.
        part([-0.7, 2.0, 3.0], [0.7, 3.4, 5.0], DEER),
        part([-0.9, 2.6, 4.6], [0.9, 7.0, 6.2], DEER).lies([-0.9, 1.6, 4.6], [0.9, 3.3, 9.0]),
        part([-0.7, 7.0, 4.8], [0.7, 7.8, 6.0], DARK).lies([-0.7, 1.8, 9.0], [0.7, 3.1, 9.8]),
    ],
    legs: Legs { long: 1.4, thick: 0.9, aside: 1.2, along: 1.7, layer: DEER },
    half: 1.7,
    middle: 2.6,
    lies: 0.8,
    on_snow: true,
    ..Look::DEFAULT
};
