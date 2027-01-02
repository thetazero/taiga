use super::*;
use crate::textures::{STEEL, STRIP};

/// A dachshund with a body like an axe handle, and a head like its blade.
pub(super) const LOOK: Look = Look {
    parts: &[
        part([-2.2, 3.0, -9.0], [2.2, 7.2, 9.0], STRIP),
        // It's thicker at the shoulders, and at the end, as a handle is.
        part([-2.6, 2.6, -9.0], [2.6, 7.8, -5.0], STRIP),
        part([-2.6, 2.6, 6.0], [2.6, 7.8, 9.4], STRIP),
        part([-1.4, 5.0, -12.0], [1.4, 9.0, -8.0], STRIP).head().down(1.5),
        // The back of its head, and the blade, which gets higher to the edge.
        part([-2.0, 5.4, -13.0], [2.0, 10.2, -9.0], STEEL).head().down(1.5),
        part([-1.5, 4.6, -15.0], [1.5, 11.0, -13.0], STEEL).head().down(1.5),
        part([-1.0, 3.4, -16.4], [1.0, 12.0, -15.0], STEEL).head().down(1.5),
        part([-0.5, 2.6, -17.0], [0.5, 12.6, -16.4], PALE).head().down(1.5),
        // Ears that hang down, and eyes.
        part([-2.8, 4.8, -11.6], [-2.0, 9.6, -9.4], BEAVER).head().down(1.5),
        part([2.0, 4.8, -11.6], [2.8, 9.6, -9.4], BEAVER).head().down(1.5),
        part([-2.2, 8.2, -12.8], [-1.9, 9.4, -11.8], DARK).head().shut(),
        part([1.9, 8.2, -12.8], [2.2, 9.4, -11.8], DARK).head().shut(),
        part([-0.7, 6.4, 9.4], [0.7, 7.8, 13.0], STRIP).down(1.5),
        part([-0.5, 7.4, 13.0], [0.5, 9.6, 16.0], STRIP).down(1.5),
    ],
    legs: Legs { long: 3.2, thick: 1.8, aside: 1.7, along: 7.0, layer: STRIP },
    half: 2.6,
    middle: 5.2,
    lies: 2.2,
    girth: (1.0, 1.0),
    ..Look::DEFAULT
};
