use super::*;
use crate::textures::EMBERS;

/// A white sow with a saw for a back, and eyes that glow. The runes on her stick glow too.
pub(super) const LOOK: Look = Look {
    parts: &[
        part([-5.6, 6.0, -8.0], [5.6, 16.6, 7.0], PALE).fat(1.0),
        // The shoulders and the rump.
        part([-6.5, 6.8, -10.0], [6.5, 18.0, -2.5], PALE).fat(1.0),
        part([-4.0, 17.0, -9.6], [4.0, 19.0, -3.0], PALE),
        part([-5.0, 7.0, 6.0], [5.0, 15.2, 11.0], PALE).fat(1.0),
        // The saw, whose teeth get narrower.
        part([-0.9, 18.4, -9.4], [0.9, 20.2, -6.2], DARK),
        part([-0.8, 20.2, -8.5], [0.8, 21.3, -6.4], DARK),
        part([-0.6, 21.3, -7.6], [0.6, 22.5, -6.6], DARK),
        part([-0.9, 18.4, -6.0], [0.9, 20.2, -2.8], DARK),
        part([-0.8, 20.2, -5.1], [0.8, 21.3, -3.0], DARK),
        part([-0.6, 21.3, -4.2], [0.6, 22.5, -3.2], DARK),
        part([-0.9, 17.0, -2.6], [0.9, 19.0, 0.6], DARK),
        part([-0.8, 19.0, -1.7], [0.8, 20.4, 0.4], DARK),
        part([-0.6, 20.4, -0.8], [0.6, 21.8, 0.2], DARK),
        part([-0.9, 16.0, 0.8], [0.9, 18.0, 4.0], DARK),
        part([-0.8, 18.0, 1.7], [0.8, 19.4, 3.8], DARK),
        part([-0.6, 19.4, 2.6], [0.6, 20.8, 3.6], DARK),
        part([-0.9, 15.4, 4.2], [0.9, 17.2, 7.4], DARK),
        part([-0.8, 17.2, 5.1], [0.8, 18.4, 7.2], DARK),
        part([-0.6, 18.4, 6.0], [0.6, 19.6, 7.0], DARK),
        part([-0.9, 14.2, 7.4], [0.9, 16.0, 10.6], DARK),
        part([-0.8, 16.0, 8.3], [0.8, 17.2, 10.4], DARK),
        part([-0.6, 17.2, 9.2], [0.6, 18.4, 10.2], DARK),
        part([-4.4, 7.6, -17.5], [4.4, 16.6, -9.5], PALE).head().down(1.5),
        part([-2.7, 8.4, -21.5], [2.7, 13.0, -17.5], PALE).head().down(1.5),
        part([-3.0, 8.8, -22.3], [3.0, 13.4, -21.5], SKIN).head().down(1.5),
        // The tusks.
        part([-3.5, 10.0, -20.0], [-2.6, 13.5, -19.0], ANTLER).head().down(1.5),
        part([2.6, 10.0, -20.0], [3.5, 13.5, -19.0], ANTLER).head().down(1.5),
        part([-5.0, 15.0, -14.0], [-2.2, 19.0, -12.6], PALE).head().down(1.5),
        part([2.2, 15.0, -14.0], [5.0, 19.0, -12.6], PALE).head().down(1.5),
        part([-4.0, 13.0, -17.9], [-1.8, 15.2, -17.2], EMBERS).head().shut(),
        part([1.8, 13.0, -17.9], [4.0, 15.2, -17.2], EMBERS).head().shut(),
        part([-0.6, 11.5, 11.0], [0.6, 14.0, 13.5], SKIN).down(1.5),
        // The stick, across her mouth, and its runes.
        part([-10.0, 7.6, -19.6], [10.0, 9.2, -18.0], BEAVER).stick().down(1.5),
        part([-8.6, 7.8, -19.9], [-7.6, 9.0, -19.5], EMBERS).stick().down(1.5),
        part([-6.4, 7.8, -19.9], [-5.4, 9.0, -19.5], EMBERS).stick().down(1.5),
        part([-4.2, 7.8, -19.9], [-3.2, 9.0, -19.5], EMBERS).stick().down(1.5),
        part([3.2, 7.8, -19.9], [4.2, 9.0, -19.5], EMBERS).stick().down(1.5),
        part([5.4, 7.8, -19.9], [6.4, 9.0, -19.5], EMBERS).stick().down(1.5),
        part([7.6, 7.8, -19.9], [8.6, 9.0, -19.5], EMBERS).stick().down(1.5),
    ],
    legs: Legs { long: 6.5, thick: 3.0, aside: 3.9, along: 7.2, layer: PALE },
    half: 6.5,
    middle: 12.5,
    lies: 5.5,
    girth: (0.95, 1.0),
    ..Look::DEFAULT
};
