use super::*;

pub(super) const LOOK: Look = Look {
    parts: &[
        part([-1.6, 1.3, -2.4], [1.6, 4.3, 1.2], SQUIRREL).fat(1.0),
        // The haunches.
        part([-1.9, 1.0, 0.2], [1.9, 4.8, 3.2], SQUIRREL).fat(1.0),
        part([-1.3, 1.1, -2.6], [1.3, 2.6, 1.4], PALE).fat(1.0),
        part([-1.4, 3.0, -4.8], [1.4, 5.8, -2.0], SQUIRREL).head().down(1.2),
        part([-0.8, 3.1, -5.6], [0.8, 4.3, -4.6], PALE).head().down(1.2),
        part([-0.3, 3.9, -5.8], [0.3, 4.4, -5.4], DARK).head().down(1.2),
        part([-1.5, 4.4, -4.2], [1.5, 5.1, -3.5], DARK).head().shut(),
        // The ears, with tufts.
        part([-1.3, 5.7, -3.1], [-0.5, 7.0, -2.6], SQUIRREL).head().down(1.2),
        part([0.5, 5.7, -3.1], [1.3, 7.0, -2.6], SQUIRREL).head().down(1.2),
        part([-1.1, 7.0, -3.0], [-0.7, 7.8, -2.7], DARK).head().down(1.2),
        part([0.7, 7.0, -3.0], [1.1, 7.8, -2.7], DARK).head().down(1.2),
        // The tail, up behind its back, and bent away at the tip.
        part([-1.0, 1.8, 3.0], [1.0, 3.8, 5.0], SQUIRREL),
        part([-1.8, 2.6, 4.2], [1.8, 9.0, 7.4], SQUIRREL),
        part([-1.5, 8.6, 4.8], [1.5, 10.6, 8.2], SQUIRREL),
        part([-1.1, 8.2, 7.9], [1.1, 9.8, 9.0], SQUIRREL),
    ],
    legs: Legs { long: 1.6, thick: 1.0, aside: 1.2, along: 1.8, layer: SQUIRREL },
    half: 1.9,
    middle: 3.0,
    lies: 0.9,
    tail: Some(Tail { up: 2.8, back: 3.0, moves: Tails::Brushes }),
    on_snow: true,
    holds: Holds::Cone(([-1.7, 2.3, -7.0], [1.7, 3.7, -5.5])),
    ..Look::DEFAULT
};
