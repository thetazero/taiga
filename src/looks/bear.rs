use super::*;

pub(super) const LOOK: Look = Look {
    parts: &[
        part([-7.0, 7.0, -4.0], [7.0, 20.0, 13.0], BEAR).fat(1.0).sags(),
        // The shoulders, with their hump.
        part([-6.5, 7.5, -11.0], [6.5, 21.0, -4.0], BEAR).fat(0.6).sags(),
        part([-4.0, 21.0, -10.0], [4.0, 23.0, -2.0], BEAR).fat(0.4),
        // The rump.
        part([-6.0, 7.5, 13.0], [6.0, 18.0, 15.5], BEAR).fat(0.8).sags(),
        part([-1.5, 14.0, 15.5], [1.5, 16.5, 17.0], BEAR),
        // The head.
        part([-4.5, 12.5, -19.0], [4.5, 21.0, -11.0], BEAR).head().down(5.5),
        part([-2.4, 12.8, -23.5], [2.4, 16.5, -19.0], DEER).head().down(5.5),
        part([-1.3, 15.2, -24.0], [1.3, 17.0, -22.8], DARK).head().down(5.5),
        part([-4.9, 20.0, -14.5], [-2.2, 23.0, -13.0], BEAR).head().down(5.5),
        part([2.2, 20.0, -14.5], [4.9, 23.0, -13.0], BEAR).head().down(5.5),
        part([-3.2, 17.2, -19.3], [-2.0, 18.4, -18.8], DARK).head().shut(),
        part([2.0, 17.2, -19.3], [3.2, 18.4, -18.8], DARK).head().shut(),
    ],
    legs: Legs { long: 8.0, thick: 4.6, aside: 4.3, along: 9.5, layer: BEAR },
    half: 7.0,
    middle: 13.5,
    lies: 7.0,
    girth: (0.62, 1.4),
    belly: (-3.0, 3.5),
    ..Look::DEFAULT
};
