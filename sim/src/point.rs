//! Where what moves about is. It wraps around the world by itself, and how far it is from anything else is always the short
//! way: see `torus`.

use crate::noise::hash01;
use crate::torus::{AROUND, start};
use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::ops::{Add, AddAssign, Sub, SubAssign};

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

/// Where something is along x or z. Less another, it's the short way between them. It can't be compared with `<`, as there's
/// no first place around the world.
#[derive(Clone, Copy, Debug, Default)]
pub struct Along(f32);

impl Along {
    fn new(v: f32) -> Self {
        let (around, start) = (AROUND as f32, start() as f32);
        if (start..start + around).contains(&v) {
            return Self(v);
        }
        let settled = v - ((v - start) / around).floor() * around;
        // It may be so little before the start that it's rounded to the end.
        Self(if settled < start + around { settled } else { start })
    }

    /// One of its coordinates, for what's only about this one.
    pub fn raw(self) -> f32 {
        self.0
    }

    /// Where the block that it's in starts.
    pub fn floor(self) -> f32 {
        self.0.floor()
    }
}

impl Sub for Along {
    type Output = f32;

    fn sub(self, from: Self) -> f32 {
        short(self.0 - from.0)
    }
}

/// From a block's coordinate.
impl Sub<i32> for Along {
    type Output = f32;

    fn sub(self, from: i32) -> f32 {
        self - Self(from as f32)
    }
}

impl Add<f32> for Along {
    type Output = Self;

    fn add(self, by: f32) -> Self {
        Self::new(self.0 + by)
    }
}

impl AddAssign<f32> for Along {
    fn add_assign(&mut self, by: f32) {
        *self = *self + by;
    }
}

impl SubAssign<f32> for Along {
    fn sub_assign(&mut self, by: f32) {
        *self = *self + -by;
    }
}

impl From<f32> for Along {
    fn from(v: f32) -> Self {
        Self::new(v)
    }
}

impl fmt::Display for Along {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl PartialEq for Along {
    fn eq(&self, other: &Self) -> bool {
        *self - *other == 0.0
    }
}

/// One with a height.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(from = "Vec3", into = "Vec3")]
pub struct Point {
    pub x: Along,
    pub y: f32,
    pub z: Along,
}

/// One along x and z.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(from = "Vec2", into = "Vec2")]
pub struct Flat {
    pub x: Along,
    pub z: Along,
}

impl From<Vec3> for Point {
    fn from(v: Vec3) -> Self {
        Self { x: v.x.into(), y: v.y, z: v.z.into() }
    }
}

impl From<Vec2> for Flat {
    fn from(v: Vec2) -> Self {
        Self { x: v.x.into(), z: v.y.into() }
    }
}

impl From<Point> for Vec3 {
    fn from(p: Point) -> Self {
        Self::new(p.x.0, p.y, p.z.0)
    }
}

impl From<Flat> for Vec2 {
    fn from(p: Flat) -> Self {
        Self::new(p.x.0, p.z.0)
    }
}

macro_rules! point {
    ($point:ident, $vec:ident, $off:ident, $zero:expr) => {
        impl $point {
            pub const ZERO: Self = $zero;

            /// Its coordinates, for what's only about this one, like which blocks are there. Never compare or subtract them.
            pub fn raw(self) -> $vec {
                self.into()
            }

            /// The corner of the block it's in.
            pub fn floor(self) -> $vec {
                self.raw().floor()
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
                let there = self.raw() + (to.into() - self);
                self.raw().lerp(there, share).into()
            }

            /// The coordinates it would have if the world didn't end between it and another.
            pub fn near(self, to: impl Into<Self>) -> $vec {
                let to = to.into();
                let by = self.raw() - to.raw();
                // So that nothing is rounded.
                self.raw() + ($off(by) - by).round()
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

        impl fmt::Display for $point {
            fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
                self.raw().fmt(f)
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
                $off(self.raw() - from.raw())
            }
        }

        /// From a point to a place.
        impl Sub<$point> for $vec {
            type Output = $vec;

            fn sub(self, from: $point) -> $vec {
                $off(self - from.raw())
            }
        }

        // There's none for a point less a vector: that may be a place or a way, which would be for the caller to know.

        impl Add<$vec> for $point {
            type Output = Self;

            fn add(self, by: $vec) -> Self {
                (self.raw() + by).into()
            }
        }

        impl AddAssign<$vec> for $point {
            fn add_assign(&mut self, by: $vec) {
                *self = *self + by;
            }
        }

        impl SubAssign<$vec> for $point {
            fn sub_assign(&mut self, by: $vec) {
                *self = (self.raw() - by).into();
            }
        }
    };
}

point!(Point, Vec3, off, Self { x: Along(0.0), y: 0.0, z: Along(0.0) });
point!(Flat, Vec2, flat_off, Self { x: Along(0.0), z: Along(0.0) });

impl Flat {
    /// A number from 0 up to 1 that's random, but always the same for something that's exactly here.
    pub(crate) fn luck(self, seed: u32) -> f32 {
        let fine = |v: f32| (v * 16.0) as i32;
        let by = self - Self::ZERO;
        hash01(seed, fine(by.x), fine(by.y))
    }
}

impl Point {
    /// The angle along x and z that it's at from another, as for `Vec2::from_angle`.
    pub fn angle_from(self, from: Self) -> f32 {
        let by = self - from;
        by.z.atan2(by.x)
    }

    /// Move it along one axis.
    pub fn go(&mut self, axis: usize, by: f32) {
        *self += Vec3::AXES[axis] * by;
    }

    pub fn xz(self) -> Flat {
        Flat { x: self.x, z: self.z }
    }

    pub fn with_y(self, y: f32) -> Self {
        Self { y, ..self }
    }
}

impl Flat {
    pub fn with_y(self, y: f32) -> Point {
        Point { x: self.x, y, z: self.z }
    }

    pub fn new(x: f32, z: f32) -> Self {
        Vec2::new(x, z).into()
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
        assert_eq!(a.lerp(b, 1.0), b);
        assert_eq!(b.near(a), a.raw() + Vec3::new(3.0, 2.0, 0.0));
        assert!((a.lerp(b, 0.5).distance(a) - b.distance(a) / 2.0).abs() < 1e-2);
        assert!(b.with_y(60.0).angle_from(a).abs() < 1e-3 && a.angle_from(b).abs() > 3.0);
        assert_eq!((b.x - a.x, a.x - b.x, a.x - 16_001), (3.0, -3.0, -2.0));
        assert!(a.x + 3.0 == b.x && a.x != b.x && a.z == b.z);
        assert_eq!(Point::middle_of([a, b]), Some(a + (b - a) / 2.0));
        assert!(a.xz().distance(b.xz()) == 3.0 && a == a + Vec3::X * AROUND as f32 && a != b);
    }

    #[test]
    fn it_has_one_set_of_coordinates() {
        let around = AROUND as f32;
        let (start, end) = (start() as f32, start() as f32 + around);
        for v in [start, start - 0.5, start - 1e-9, end, end - 0.5, 5.0, 5.0 - 2.0 * around] {
            let at = Along::from(v).raw();
            assert!((start..end).contains(&at) && Along::from(at + around).raw() == at, "{v} is at {at}");
        }
        assert_eq!((Along::from(end - 0.5) + 1.0).raw(), start + 0.5);
    }
}
