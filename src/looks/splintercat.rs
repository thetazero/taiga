use super::*;

/// A big cat with fur like bark, and a forehead like a ram's.
pub(super) const LOOK: Look = Look {
    parts: &[
        part([-3.8, 6.0, -8.5], [3.8, 13.0, 1.0], BARK),
        // The rump, which is higher, as a lynx's.
        part([-3.5, 6.2, 0.5], [3.5, 13.6, 8.5], BARK),
        part([-3.0, 5.4, -7.5], [3.0, 6.4, 6.0], PALE),
        part([-3.6, 8.0, -14.5], [3.6, 15.0, -8.0], BARK).head().down(3.0),
        // The forehead, with cracks in it.
        part([-4.0, 11.6, -16.2], [4.0, 16.0, -11.5], ANTLER).head().down(3.0),
        part([0.6, 14.4, -16.4], [1.2, 16.0, -15.9], DARK).head().down(3.0),
        part([-0.2, 13.4, -16.4], [0.6, 14.6, -15.9], DARK).head().down(3.0),
        part([-0.8, 12.4, -16.4], [-0.2, 13.6, -15.9], DARK).head().down(3.0),
        part([-2.2, 8.2, -16.6], [2.2, 10.6, -14.0], PALE).head().down(3.0),
        part([-0.8, 10.0, -17.0], [0.8, 10.9, -16.2], DARK).head().down(3.0),
        part([-3.0, 10.7, -14.9], [-1.3, 11.6, -14.3], YELLOW).head().shut(),
        part([1.3, 10.7, -14.9], [3.0, 11.6, -14.3], YELLOW).head().shut(),
        // A lynx's ruff, and its ears, laid back.
        part([-4.3, 6.8, -11.5], [-2.6, 10.8, -8.8], PALE).head().down(3.0),
        part([2.6, 6.8, -11.5], [4.3, 10.8, -8.8], PALE).head().down(3.0),
        part([-3.6, 14.8, -10.6], [-1.8, 17.2, -8.6], BARK).head().down(3.0),
        part([1.8, 14.8, -10.6], [3.6, 17.2, -8.6], BARK).head().down(3.0),
        part([-3.1, 17.0, -9.6], [-2.4, 18.3, -8.5], DARK).head().down(3.0),
        part([2.4, 17.0, -9.6], [3.1, 18.3, -8.5], DARK).head().down(3.0),
        // A stub of a tail.
        part([-1.2, 11.0, 8.3], [1.2, 13.2, 11.0], BARK),
        part([-1.2, 12.0, 10.6], [1.2, 15.6, 12.3], DARK),
    ],
    legs: Legs { long: 6.5, thick: 2.6, aside: 2.4, along: 6.0, layer: BARK },
    half: 3.8,
    middle: 9.5,
    lies: 4.8,
    girth: (1.0, 1.0),
    ..Look::DEFAULT
};
