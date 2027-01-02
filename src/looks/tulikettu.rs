use super::*;
use crate::textures::EMBERS;

/// A red fox, whose tail is on fire. That glows, so that it's seen from afar at night.
pub(super) const LOOK: Look = Look {
    parts: &[
        part([-2.3, 5.6, -5.5], [2.3, 10.0, 6.0], SQUIRREL).fat(1.0),
        // The chest.
        part([-2.6, 5.3, -6.2], [2.6, 10.6, -1.5], SQUIRREL).fat(1.0),
        part([-1.8, 5.0, -6.8], [1.8, 9.0, -3.0], PALE).fat(1.0),
        part([-2.6, 8.8, -10.0], [2.6, 13.0, -5.6], SQUIRREL).head().down(4.0),
        // Its cheeks, and its snout, which is pale below.
        part([-3.0, 8.6, -9.2], [3.0, 10.4, -6.6], PALE).head().down(4.0),
        part([-1.1, 9.5, -13.0], [1.1, 10.9, -10.0], SQUIRREL).head().down(4.0),
        part([-0.9, 8.8, -12.6], [0.9, 9.5, -10.0], PALE).head().down(4.0),
        part([-0.5, 10.2, -13.5], [0.5, 11.1, -12.8], DARK).head().down(4.0),
        // The ears, which get narrower.
        part([-2.6, 13.0, -7.8], [-0.7, 14.5, -6.8], SQUIRREL).head().down(4.0),
        part([0.7, 13.0, -7.8], [2.6, 14.5, -6.8], SQUIRREL).head().down(4.0),
        part([-2.3, 14.5, -7.7], [-1.1, 16.0, -6.9], DARK).head().down(4.0),
        part([1.1, 14.5, -7.7], [2.3, 16.0, -6.9], DARK).head().down(4.0),
        part([-2.1, 11.0, -10.3], [-1.1, 12.0, -9.9], DARK).head().shut(),
        part([1.1, 11.0, -10.3], [2.1, 12.0, -9.9], DARK).head().shut(),
        // The tail, a big brush.
        part([-1.1, 7.6, 6.0], [1.1, 9.6, 8.0], SQUIRREL).down(1.0),
        part([-2.1, 6.4, 8.0], [2.1, 10.4, 11.0], RUST).down(1.0),
        part([-2.6, 5.6, 11.0], [2.6, 10.6, 17.0], EMBERS).down(1.0),
        part([-1.5, 6.6, 17.0], [1.5, 9.6, 19.5], EMBERS).down(1.0),
    ],
    legs: Legs { long: 5.6, thick: 1.5, aside: 1.5, along: 4.6, layer: DARK },
    half: 2.5,
    middle: 7.5,
    lies: 4.6,
    girth: (0.95, 1.1),
    tail: Some(Tail { up: 8.4, back: 6.0, moves: Tails::Follows }),
    on_snow: true,
    ..Look::DEFAULT
};
