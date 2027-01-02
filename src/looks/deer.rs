use super::*;

pub(super) const LOOK: Look = Look {
    parts: &[
        part([-4.0, 11.0, -9.0], [4.0, 19.0, 9.0], DEER).fat(1.0),
        part([-3.0, 16.0, -12.0], [3.0, 25.0, -7.0], DEER).down(6.0).collar(0.42, 0.62),
        part([-2.5, 22.0, -18.0], [2.5, 27.0, -9.0], DEER).head().down(10.5),
        part([-1.7, 22.2, -18.4], [1.7, 24.2, -17.0], DARK).head().down(10.5),
        part([-2.8, 24.6, -14.5], [2.8, 25.8, -13.3], DARK).head().shut(),
        part([-5.0, 25.5, -11.0], [-2.5, 27.5, -9.5], DEER).head().down(10.5),
        part([2.5, 25.5, -11.0], [5.0, 27.5, -9.5], DEER).head().down(10.5),
        // Antlers.
        part([-3.0, 27.0, -11.5], [-2.0, 34.0, -10.5], PALE).grown().down(10.5),
        part([2.0, 27.0, -11.5], [3.0, 34.0, -10.5], PALE).grown().down(10.5),
        part([-6.0, 31.0, -11.5], [-3.0, 32.0, -10.5], PALE).grown().down(10.5),
        part([3.0, 31.0, -11.5], [6.0, 32.0, -10.5], PALE).grown().down(10.5),
        part([-6.0, 32.0, -11.5], [-5.0, 35.0, -10.5], PALE).grown().down(10.5),
        part([5.0, 32.0, -11.5], [6.0, 35.0, -10.5], PALE).grown().down(10.5),
        part([-1.5, 15.0, 9.0], [1.5, 19.0, 10.5], PALE),
        // The udder.
        part([-2.0, 9.0, 3.5], [2.0, 11.5, 7.5], PALE).milk(),
    ],
    legs: Legs { long: 11.5, thick: 2.2, aside: 2.6, along: 7.2, layer: DEER },
    half: 4.0,
    middle: 13.0,
    lies: 10.5,
    harness: Some(Harness { along: (-5.6, -4.2), tied: 14.0 }),
    ..Look::DEFAULT
};
