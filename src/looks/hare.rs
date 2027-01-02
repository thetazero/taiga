use super::*;

pub(super) const LOOK: Look = Look {
    parts: &[
        part([-2.5, 2.0, -3.5], [2.5, 6.5, 4.0], HARE),
        part([-2.0, 4.5, -6.5], [2.0, 8.0, -2.5], HARE),
        part([-1.7, 8.0, -4.2], [-0.5, 12.0, -3.2], HARE),
        part([0.5, 8.0, -4.2], [1.7, 12.0, -3.2], HARE),
        part([-2.2, 6.0, -5.5], [2.2, 7.0, -4.7], DARK),
        part([-1.0, 4.0, 4.0], [1.0, 6.0, 5.2], PALE),
    ],
    legs: Legs { long: 2.5, thick: 1.5, aside: 1.5, along: 2.5, layer: HARE },
    half: 2.5,
    middle: 4.5,
    lies: 1.8,
    ..Look::DEFAULT
};
