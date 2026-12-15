//! Where what moves about is. It has as many coordinates as there are ways around the world to it, and how far it is from
//! anything else is always the short way: see `torus`.

use crate::torus::AROUND;
use glam::{Vec2, Vec3, Vec3Swizzles};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::ops::{Add, AddAssign, Deref, DerefMut, Sub, SubAssign};

fn short(v: f32) -> f32 {
    const HALF: f32 = AROUND as f32 / 2.0;
    // Nearly always.
    if v.abs() <= HALF { v } else { v - (v / AROUND as f32).round() * AROUND as f32 }
}

fn off(v: Vec3) -> Vec3 {
    Vec3::new(short(v.x), v.y, short(v.z))
}

fn flat_off(v: Vec2) -> Vec2 {
    Vec2::new(short(v.x), short(v.y))
}

/// One with a height.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Point(Vec3);

/// One along x and z.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Flat(Vec2);

macro_rules! point {
    ($point:ident, $vec:ident, $off:ident) => {
        impl $point {
            pub const ZERO: Self = Self($vec::ZERO);

            /// Its coordinates, for what's only about this one, like which blocks are there.
            pub fn raw(self) -> $vec {
                self.0
            }

            pub fn distance(self, to: impl Into<Self>) -> f32 {
                (self - to.into()).length()
            }

            pub fn distance_squared(self, to: impl Into<Self>) -> f32 {
                (self - to.into()).length_squared()
            }

            /// Part of the way to another.
            pub fn lerp(self, to: impl Into<Self>, share: f32) -> Self {
                // Exactly there in the end.
                let there = self + (to.into() - self);
                Self(self.0.lerp(there.0, share))
            }

            /// With the coordinates that are the closest to another.
            pub fn near(self, to: impl Into<Self>) -> Self {
                let to = to.into();
                let by = self.0 - to.0;
                // So that nothing is rounded.
                Self(self.0 + ($off(by) - by).round())
            }
        }

        impl $point {
            /// The middle of some, if there are any.
            pub fn middle_of(all: impl IntoIterator<Item = Self>) -> Option<Self> {
                let mut all = all.into_iter();
                let first = all.next()?;
                let (sum, count) = all.fold(($vec::ZERO, 1.0), |(sum, count), p| (sum + (p - first), count + 1.0));
                Some(first + sum / count)
            }
        }

        impl Deref for $point {
            type Target = $vec;

            fn deref(&self) -> &$vec {
                &self.0
            }
        }

        impl DerefMut for $point {
            fn deref_mut(&mut self) -> &mut $vec {
                &mut self.0
            }
        }

        impl From<$vec> for $point {
            fn from(v: $vec) -> Self {
                Self(v)
            }
        }

        impl From<$point> for $vec {
            fn from(p: $point) -> Self {
                p.0
            }
        }

        impl fmt::Display for $point {
            fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
                self.0.fmt(f)
            }
        }

        impl PartialEq for $point {
            fn eq(&self, other: &Self) -> bool {
                *self - *other == $vec::ZERO
            }
        }

        impl Sub for $point {
            type Output = $vec;

            fn sub(self, from: Self) -> $vec {
                $off(self.0 - from.0)
            }
        }

        /// From a point to a place.
        impl Sub<$point> for $vec {
            type Output = $vec;

            fn sub(self, from: $point) -> $vec {
                $off(self - from.0)
            }
        }

        // There's none for a point less a vector: that may be a place or a way, which would be for the caller to know.

        impl Add<$vec> for $point {
            type Output = Self;

            fn add(self, by: $vec) -> Self {
                Self(self.0 + by)
            }
        }

        impl AddAssign<$vec> for $point {
            fn add_assign(&mut self, by: $vec) {
                self.0 += by;
            }
        }

        impl SubAssign<$vec> for $point {
            fn sub_assign(&mut self, by: $vec) {
                self.0 -= by;
            }
        }
    };
}

point!(Point, Vec3, off);
point!(Flat, Vec2, flat_off);

impl Point {
    /// The angle along x and z that it's at from another, as for `Vec2::from_angle`.
    pub fn angle_from(self, from: Self) -> f32 {
        let by = self - from;
        by.z.atan2(by.x)
    }

    pub fn xz(self) -> Flat {
        Flat(self.0.xz())
    }

    pub fn with_y(self, y: f32) -> Self {
        Self(self.0.with_y(y))
    }
}

impl Flat {
    pub fn new(x: f32, z: f32) -> Self {
        Self(Vec2::new(x, z))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_the_short_way_around() {
        let a = Point::from(Vec3::new(AROUND as f32 / 2.0 - 1.0, 60.0, 5.0));
        let b = Point::from(Vec3::new(-AROUND as f32 / 2.0 + 2.0, 62.0, 5.0 + 3.0 * AROUND as f32));
        assert_eq!((b - a, b.raw() - a), (Vec3::new(3.0, 2.0, 0.0), Vec3::new(3.0, 2.0, 0.0)));
        assert_eq!((b.near(a), a.lerp(b, 1.0)), (a + (b - a), b));
        assert_eq!(b.near(a).raw(), a.raw() + Vec3::new(3.0, 2.0, 0.0));
        assert!((a.lerp(b, 0.5).distance(a) - b.distance(a) / 2.0).abs() < 1e-2);
        assert!(b.with_y(60.0).angle_from(a).abs() < 1e-3 && a.angle_from(b).abs() > 3.0);
        assert_eq!(Point::middle_of([a, b]), Some(a + (b - a) / 2.0));
        assert!(a.xz().distance(b.xz()) == 3.0 && a == a + Vec3::X * AROUND as f32 && a != b);
    }
}
