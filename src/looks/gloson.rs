use super::*;
use crate::textures::EMBERS;

/// A white sow with a saw for a back, and eyes that glow. The runes on her stick glow too.
pub(super) const LOOK: Look = Look {
    parts: &[
        part([-6.5, 6.0, -9.0], [6.5, 18.0, 10.0], PALE).fat(1.0),
        // The shoulders, and the rump.
        part([-7.0, 7.0, -10.0], [7.0, 19.0, -1.0], PALE).fat(1.0),
        part([-6.0, 7.0, 9.0], [6.0, 16.5, 11.0], PALE).fat(1.0),
        // The saw. Each tooth gets narrower.
        part([-0.8, 19.0, -9.5], [0.8, 21.0, -6.5], DARK),
        part([-0.8, 21.0, -8.5], [0.8, 23.0, -7.0], DARK),
        part([-0.8, 19.0, -5.0], [0.8, 21.0, -2.0], DARK),
        part([-0.8, 21.0, -4.0], [0.8, 23.0, -2.5], DARK),
        part([-0.8, 18.0, -0.5], [0.8, 20.5, 2.5], DARK),
        part([-0.8, 20.5, 0.5], [0.8, 22.5, 2.0], DARK),
        part([-0.8, 18.0, 4.0], [0.8, 20.0, 7.0], DARK),
        part([-0.8, 20.0, 5.0], [0.8, 22.0, 6.5], DARK),
        part([-4.5, 8.0, -17.0], [4.5, 17.0, -10.0], PALE).head().down(4.0),
        part([-2.6, 8.6, -21.5], [2.6, 13.0, -17.0], PALE).head().down(4.0),
        part([-2.9, 9.0, -22.3], [2.9, 13.3, -21.5], SKIN).head().down(4.0),
        // The tusks.
        part([-3.5, 10.0, -20.0], [-2.6, 13.5, -19.0], ANTLER).head().down(4.0),
        part([2.6, 10.0, -20.0], [3.5, 13.5, -19.0], ANTLER).head().down(4.0),
        part([-5.0, 15.5, -13.5], [-2.0, 19.0, -12.3], PALE).head().down(4.0),
        part([2.0, 15.5, -13.5], [5.0, 19.0, -12.3], PALE).head().down(4.0),
        part([-4.0, 13.2, -17.4], [-2.0, 15.2, -16.8], EMBERS).head().shut(),
        part([2.0, 13.2, -17.4], [4.0, 15.2, -16.8], EMBERS).head().shut(),
        part([-0.6, 14.0, 11.0], [0.6, 16.5, 13.5], SKIN).down(4.0),
        // The stick, across her mouth, and its runes.
        part([-10.0, 7.6, -19.6], [10.0, 9.2, -18.0], BEAVER).stick().down(4.0),
        part([-8.6, 7.8, -19.9], [-7.6, 9.0, -19.5], EMBERS).stick().down(4.0),
        part([-6.4, 7.8, -19.9], [-5.4, 9.0, -19.5], EMBERS).stick().down(4.0),
        part([-4.2, 7.8, -19.9], [-3.2, 9.0, -19.5], EMBERS).stick().down(4.0),
        part([3.2, 7.8, -19.9], [4.2, 9.0, -19.5], EMBERS).stick().down(4.0),
        part([5.4, 7.8, -19.9], [6.4, 9.0, -19.5], EMBERS).stick().down(4.0),
        part([7.6, 7.8, -19.9], [8.6, 9.0, -19.5], EMBERS).stick().down(4.0),
    ],
    legs: Legs { long: 6.5, thick: 3.0, aside: 4.2, along: 6.8, layer: PALE },
    half: 7.0,
    middle: 12.5,
    lies: 5.5,
    girth: (0.95, 1.0),
    ..Look::DEFAULT
};
