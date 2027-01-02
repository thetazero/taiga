use super::*;
use crate::animals::STRAP_THICK;
use crate::textures::TANNED;

pub(super) const LOOK: Look = Look {
    parts: &[
        part([-7.6, 18.8, -13.8], [7.6, 32.5, 13.8], MOOSE).fat(1.0),
        part([-4.5, 24.4, -20.0], [4.5, 34.4, -11.2], MOOSE).down(3.8).collar(0.42, 0.62),
        part([-3.9, 26.5, -28.1], [3.9, 33.8, -17.5], MOOSE).head().down(5.5),
        // Its big nose hangs over its mouth.
        part([-3.3, 23.5, -35.0], [3.3, 30.5, -26.9], MOOSE).head().down(5.5),
        part([-4.2, 30.8, -25.0], [4.2, 32.2, -23.5], DARK).head().shut(),
        part([-8.4, 32.8, -19.5], [-3.6, 35.5, -17.8], MOOSE).head().down(5.5),
        part([3.6, 32.8, -19.5], [8.4, 35.5, -17.8], MOOSE).head().down(5.5),
        // Antlers: flat, with points along the edge.
        part([-6.5, 33.2, -21.8], [-2.5, 34.9, -20.0], ANTLER).grown().down(5.5),
        part([-10.8, 34.0, -24.5], [-5.8, 35.6, -15.8], ANTLER).grown().down(5.5),
        part([-15.5, 35.2, -25.5], [-10.2, 37.0, -14.8], ANTLER).grown().down(5.5),
        part([-15.8, 36.6, -25.2], [-14.1, 41.2, -23.8], ANTLER).grown().down(5.5),
        part([-16.0, 36.6, -21.8], [-14.4, 42.2, -20.2], ANTLER).grown().down(5.5),
        part([-15.8, 36.6, -18.2], [-14.1, 41.5, -16.8], ANTLER).grown().down(5.5),
        part([-12.2, 36.6, -16.1], [-10.8, 39.8, -14.5], ANTLER).grown().down(5.5),
        part([-8.2, 33.8, -29.2], [-6.8, 35.2, -24.1], ANTLER).grown().down(5.5),
        part([2.5, 33.2, -21.8], [6.5, 34.9, -20.0], ANTLER).grown().down(5.5),
        part([5.8, 34.0, -24.5], [10.8, 35.6, -15.8], ANTLER).grown().down(5.5),
        part([10.2, 35.2, -25.5], [15.5, 37.0, -14.8], ANTLER).grown().down(5.5),
        part([14.1, 36.6, -25.2], [15.8, 41.2, -23.8], ANTLER).grown().down(5.5),
        part([14.4, 36.6, -21.8], [16.0, 42.2, -20.2], ANTLER).grown().down(5.5),
        part([14.1, 36.6, -18.2], [15.8, 41.5, -16.8], ANTLER).grown().down(5.5),
        part([10.8, 36.6, -16.1], [12.2, 39.8, -14.5], ANTLER).grown().down(5.5),
        part([6.8, 33.8, -29.2], [8.2, 35.2, -24.1], ANTLER).grown().down(5.5),
        // The hump over its shoulders.
        part([-5.4, 31.2, -12.0], [5.4, 35.8, -3.2], MOOSE),
        // What hangs from its throat.
        part([-1.2, 19.5, -23.8], [1.2, 27.0, -20.8], DARK).down(1.3),
        part([-1.5, 27.5, 13.5], [1.5, 31.8, 15.0], MOOSE),
    ],
    legs: Legs { long: 19.4, thick: 3.6, aside: 4.8, along: 10.8, layer: RAT },
    half: 7.6,
    middle: 21.3,
    lies: 17.5,
    harness: Some(Harness { along: (-9.3, -7.0), tied: 23.8 }),
    saddle: Some(saddle),
    ..Look::DEFAULT
};

/// The saddle on a moose whose body is this wide, from its middle to its side: a strap around it, a flap over both sides,
/// and the seat between what's in front of it and behind it.
fn saddle(half: f32) -> [Part; 5] {
    let half = half + STRAP_THICK;
    [
        part([-half, 18.2, 2.5], [half, 33.0, 4.5], DARK),
        part([-half - 0.8, 23.8, -0.8], [half + 0.8, 33.5, 9.5], TANNED),
        part([-4.2, 33.2, -0.2], [4.2, 34.4, 9.0], TANNED),
        part([-2.4, 33.2, -2.0], [2.4, 36.8, -0.4], TANNED),
        part([-3.9, 33.2, 8.2], [3.9, 36.2, 10.0], TANNED),
    ]
}
