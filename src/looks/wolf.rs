use super::*;

pub(super) const LOOK: Look = Look {
    parts: &[
        part([-3.5, 6.5, -3.0], [3.5, 13.0, 8.5], WOLF).fat(1.0),
        // The mane. Its collar is there, just behind the head.
        part([-4.2, 6.0, -8.0], [4.2, 14.5, -2.0], WOLF).fat(1.0).collar_ahead(0.66, 0.86),
        part([-3.2, 9.5, -13.0], [3.2, 15.5, -7.5], WOLF).head().down(4.0),
        part([-1.6, 9.7, -17.0], [1.6, 12.5, -13.0], PALE).head().down(4.0),
        part([-0.9, 11.6, -17.5], [0.9, 13.0, -16.4], DARK).head().down(4.0),
        part([-3.0, 15.5, -9.5], [-1.2, 18.0, -8.3], DARK).head().down(4.0),
        part([1.2, 15.5, -9.5], [3.0, 18.0, -8.3], DARK).head().down(4.0),
        part([-2.5, 13.0, -13.3], [-1.2, 14.0, -12.8], DARK).head().shut(),
        part([1.2, 13.0, -13.3], [2.5, 14.0, -12.8], DARK).head().shut(),
        part([-1.3, 8.0, 8.5], [1.3, 11.5, 16.0], WOLF).down(2.4),
        part([-1.0, 8.3, 16.0], [1.0, 11.0, 18.0], DARK).down(2.4),
        part([-3.0, 5.5, -7.0], [3.0, 6.5, 6.0], PALE).fat(1.0),
    ],
    legs: Legs { long: 7.0, thick: 2.2, aside: 2.3, along: 6.2, layer: WOLF },
    half: 4.2,
    middle: 9.0,
    lies: 5.3,
    ..Look::DEFAULT
};
