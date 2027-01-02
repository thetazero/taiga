use super::*;

pub(super) const LOOK: Look = Look {
    parts: &[
        part([-3.2, 6.8, -6.3], [3.2, 13.0, 6.3], PALE).fat(1.0).wool([-5.3, 5.0, -7.7], [5.3, 15.2, 8.2]),
        part([-1.9, 10.0, -9.2], [1.9, 15.5, -5.6], PALE)
            .down(1.5)
            .collar(0.42, 0.62)
            .wool([-3.3, 9.0, -10.2], [3.3, 16.3, -5.0]),
        part([-1.9, 13.0, -12.6], [1.9, 17.2, -8.0], DARK).head().down(4.5),
        part([-1.4, 12.6, -14.8], [1.4, 15.2, -12.4], DARK).head().down(4.5),
        part([-2.1, 15.2, -11.6], [2.1, 16.1, -10.7], YELLOW).head().shut(),
        part([-4.1, 14.6, -9.6], [-1.8, 15.5, -8.3], DARK).head().down(4.5),
        part([1.8, 14.6, -9.6], [4.1, 15.5, -8.3], DARK).head().down(4.5),
        // Horns, which curl back, down and ahead again.
        part([-3.1, 16.4, -10.4], [-1.1, 18.2, -6.6], HARE).head().grown().down(4.5),
        part([1.1, 16.4, -10.4], [3.1, 18.2, -6.6], HARE).head().grown().down(4.5),
        part([-4.0, 13.2, -7.8], [-2.5, 17.4, -6.0], HARE).head().grown().down(4.5),
        part([2.5, 13.2, -7.8], [4.0, 17.4, -6.0], HARE).head().grown().down(4.5),
        part([-4.5, 12.4, -10.4], [-3.2, 13.8, -7.0], HARE).head().grown().down(4.5),
        part([3.2, 12.4, -10.4], [4.5, 13.8, -7.0], HARE).head().grown().down(4.5),
        // The tail.
        part([-0.9, 8.8, 6.0], [0.9, 12.2, 7.4], PALE),
    ],
    legs: Legs { long: 7.2, thick: 1.7, aside: 2.1, along: 4.7, layer: DARK },
    half: 5.3,
    middle: 10.0,
    lies: 5.4,
    ..Look::DEFAULT
};
