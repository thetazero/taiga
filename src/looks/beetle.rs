use super::*;

pub(super) const LOOK: Look = Look {
    parts: &[
        // The abdomen, under two wing cases with a gap between them.
        part([-4.4, 2.2, -2.0], [4.4, 5.0, 8.2], DARK),
        part([-4.9, 4.0, -2.4], [-0.15, 7.4, 8.0], BEETLE),
        part([0.15, 4.0, -2.4], [4.9, 7.4, 8.0], BEETLE),
        part([-3.6, 7.2, -1.2], [-0.3, 8.4, 6.6], BEETLE),
        part([0.3, 7.2, -1.2], [3.6, 8.4, 6.6], BEETLE),
        part([-4.1, 2.6, -5.6], [4.1, 7.0, -2.2], BEETLE),
        // The head, its jaws and its feelers.
        part([-2.6, 2.6, -8.4], [2.6, 5.8, -5.4], DARK).head(),
        part([-2.3, 2.8, -11.2], [-1.3, 3.8, -8.2], RUST).head(),
        part([1.3, 2.8, -11.2], [2.3, 3.8, -8.2], RUST).head(),
        part([-1.5, 2.9, -11.8], [-0.6, 3.7, -10.8], RUST).head(),
        part([0.6, 2.9, -11.8], [1.5, 3.7, -10.8], RUST).head(),
        part([-4.4, 5.2, -13.4], [-3.8, 5.8, -7.4], DARK).head(),
        part([3.8, 5.2, -13.4], [4.4, 5.8, -7.4], DARK).head(),
        part([-4.2, 5.1, -7.7], [-2.2, 5.7, -7.1], DARK).head(),
        part([2.2, 5.1, -7.7], [4.2, 5.7, -7.1], DARK).head(),
    ],
    legs: Legs { long: 3.6, thick: 0.9, aside: 3.8, along: 4.4, layer: DARK },
    half: 4.9,
    middle: 5.2,
    lies: 1.4,
    hips: &SIX,
    sprawls: 0.75,
    ..Look::DEFAULT
};
