use super::*;

pub(super) const LOOK: Look = Look {
    parts: &[
        part([-2.2, 1.25, -4.6], [2.2, 4.0, 5.0], SALAMANDER).fat(1.0),
        part([-1.8, 0.9, -4.2], [1.8, 1.4, 4.6], YELLOW).fat(1.0),
        // The head, which is wide and flat.
        part([-2.5, 1.5, -9.2], [2.5, 4.2, -4.4], SALAMANDER).head(),
        part([-2.0, 1.2, -8.8], [2.0, 1.7, -5.0], YELLOW).head(),
        part([-2.3, 3.6, -7.8], [-1.1, 4.9, -6.4], DARK).head().shut(),
        part([1.1, 3.6, -7.8], [2.3, 4.9, -6.4], DARK).head().shut(),
        // The tail.
        part([-1.4, 1.2, 4.8], [1.4, 3.8, 10.0], SALAMANDER),
        part([-0.8, 1.4, 9.8], [0.8, 3.2, 15.0], SALAMANDER),
    ],
    legs: Legs { long: 2.0, thick: 1.1, aside: 2.2, along: 3.6, layer: SALAMANDER },
    half: 2.2,
    middle: 2.6,
    lies: 0.8,
    tail: Some(Tail { up: 0.0, back: 4.6, moves: Tails::Follows }),
    sprawls: 0.75,
    ..Look::DEFAULT
};
