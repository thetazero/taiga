use super::*;

pub(super) const LOOK: Look = Look {
    parts: &[
        part([-1.6, 0.8, -2.0], [1.6, 3.6, 3.0], RAT).fat(1.0),
        // The rump.
        part([-1.9, 0.7, 0.0], [1.9, 4.0, 2.7], RAT).fat(1.0),
        part([-1.2, 1.2, -4.0], [1.2, 3.3, -1.8], RAT).head().down(0.5),
        part([-0.7, 1.3, -5.2], [0.7, 2.5, -4.0], RAT).head().down(0.5),
        part([-0.35, 1.9, -5.5], [0.35, 2.5, -5.1], SKIN).head().down(0.5),
        part([-1.35, 2.4, -3.7], [1.35, 3.0, -3.2], DARK).head().shut(),
        part([-1.9, 2.9, -2.7], [-0.6, 4.3, -2.3], SKIN).head().down(0.5),
        part([0.6, 2.9, -2.7], [1.9, 4.3, -2.3], SKIN).head().down(0.5),
        // The tail.
        part([-0.4, 1.0, 3.0], [0.4, 1.8, 5.5], SKIN),
        part([-0.3, 0.6, 5.5], [0.3, 1.2, 8.5], SKIN),
    ],
    legs: Legs { long: 1.2, thick: 0.8, aside: 1.2, along: 1.5, layer: SKIN },
    half: 1.9,
    middle: 2.3,
    lies: 0.6,
    on_snow: true,
    ..Look::DEFAULT
};
