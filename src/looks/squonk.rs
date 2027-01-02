use super::*;
use crate::textures::{TEARS, WARTY};

/// Its skin is far too big for it, and hangs in folds with warts on them. It looks at the ground, with big wet eyes.
pub(super) const LOOK: Look = Look {
    parts: &[
        part([-4.2, 3.0, -5.0], [4.2, 10.0, 5.0], WARTY),
        // The folds of its skin, which hang lower than its belly.
        part([-5.0, 1.6, -4.0], [5.0, 8.2, -1.6], WARTY),
        part([-5.4, 1.0, -0.6], [5.4, 8.8, 2.0], WARTY),
        part([-4.8, 1.8, 3.0], [4.8, 9.0, 6.0], WARTY),
        part([-1.0, 5.0, 6.0], [1.0, 6.6, 6.6], WARTY),
        // The head, which hangs, with its jowls.
        part([-3.6, 4.6, -10.0], [3.6, 11.0, -4.6], WARTY).head().down(1.6),
        part([-4.2, 3.2, -9.0], [4.2, 6.2, -5.4], WARTY).head().down(1.6),
        // A snout that droops, and its nose, which runs.
        part([-1.6, 4.6, -11.4], [1.6, 7.0, -10.0], WARTY).head().down(1.6),
        part([-1.1, 5.4, -11.6], [1.1, 6.8, -11.2], SKIN).head().down(1.6),
        // Ears like rags.
        part([-4.8, 4.4, -7.4], [-3.6, 10.6, -5.4], SKIN).head().down(1.6),
        part([3.6, 4.4, -7.4], [4.8, 10.6, -5.4], SKIN).head().down(1.6),
        // Its eyes, and the tears that run out of them.
        part([-3.2, 7.6, -10.3], [-1.0, 9.8, -9.8], PALE).head().shut(),
        part([1.0, 7.6, -10.3], [3.2, 9.8, -9.8], PALE).head().shut(),
        part([-2.5, 7.6, -10.5], [-1.3, 8.8, -10.1], DARK).head().shut(),
        part([1.3, 7.6, -10.5], [2.5, 8.8, -10.1], DARK).head().shut(),
        part([-3.0, 4.8, -10.25], [-2.0, 7.6, -9.8], TEARS).head().down(1.6),
        part([2.0, 4.8, -10.25], [3.0, 7.6, -9.8], TEARS).head().down(1.6),
        // Warts.
        part([-2.6, 10.0, -2.6], [-1.2, 11.0, -1.2], SKIN),
        part([1.4, 10.0, 1.2], [2.6, 10.8, 2.4], SKIN),
        part([0.6, 11.0, -7.6], [1.8, 12.0, -6.4], SKIN).head().down(1.6),
        part([-5.9, 5.6, 0.0], [-5.4, 6.8, 1.2], SKIN),
        part([5.4, 3.6, 0.2], [5.9, 4.8, 1.4], SKIN),
    ],
    legs: Legs { long: 3.0, thick: 2.4, aside: 2.8, along: 3.4, layer: WARTY },
    half: 5.4,
    middle: 6.0,
    lies: 1.0,
    girth: (1.0, 1.0),
    ..Look::DEFAULT
};
