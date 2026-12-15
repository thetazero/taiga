//! Where what moves about is. It wraps around the world by itself, and how far it is from anything else is always the short
//! way: see `torus`.

use crate::noise::hash01;
use crate::torus::{AROUND, start};
use glam::{DVec2, DVec3, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::ops::{Add, AddAssign, Sub, SubAssign};

const LAP: f64 = AROUND as f64;

/// Where something is along x or z. Less another, it's the short way between them. It can't be compared with `<`, as there's
/// no first place around the world.
///
/// It's kept more precisely than how far things are from each other, or what's slow would move differently the farther it is
/// from the middle of the world, or not at all.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(from = "f64", into = "f64")]
pub struct Along(f64);

impl Along {
    /// One of its coordinates, for what's only about this one.
    pub fn raw(self) -> f32 {
        self.0 as f32
    }

    /// Where the block that it's in starts.
    pub fn floor(self) -> f32 {
        self.0.floor() as f32
    }

    /// The coordinate it would have if the world didn't end between it and another.
    fn near(self, to: Self) -> f32 {
        (self.0 - ((self.0 - to.0) / LAP).round() * LAP) as f32
    }
}

impl From<f64> for Along {
    fn from(v: f64) -> Self {
        let start = f64::from(start());
        // Nearly always.
        if (start..start + LAP).contains(&v) {
            return Self(v);
        }
        let settled = v - ((v - start) / LAP).floor() * LAP;
        // It may be so little before the start that it's rounded to the end. What isn't a number stays that, for who checks.
        Self(if settled >= start + LAP { start } else { settled })
    }
}

impl From<f32> for Along {
    fn from(v: f32) -> Self {
        f64::from(v).into()
    }
}

impl From<Along> for f64 {
    fn from(v: Along) -> Self {
        v.0
    }
}

impl Sub for Along {
    type Output = f32;

    fn sub(self, from: Self) -> f32 {
        let by = self.0 - from.0;
        // Nearly always.
        (if by.abs() <= LAP / 2.0 { by } else { by - (by / LAP).round() * LAP }) as f32
    }
}

/// From a block's coordinate.
impl Sub<i32> for Along {
    type Output = f32;

    fn sub(self, from: i32) -> f32 {
        self - Self::from(f64::from(from))
    }
}

impl Add<f32> for Along {
    type Output = Self;

    fn add(self, by: f32) -> Self {
        (self.0 + f64::from(by)).into()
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

impl fmt::Display for Along {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        self.raw().fmt(f)
    }
}

impl PartialEq for Along {
    fn eq(&self, other: &Self) -> bool {
        *self - *other == 0.0
    }
}

/// One with a height.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct Point {
    pub x: Along,
    pub y: f32,
    pub z: Along,
}

/// One along x and z.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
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
        Self::new(p.x.raw(), p.y, p.z.raw())
    }
}

impl From<Flat> for Vec2 {
    fn from(p: Flat) -> Self {
        Self::new(p.x.raw(), p.z.raw())
    }
}

// As they're saved.
impl From<DVec3> for Point {
    fn from(v: DVec3) -> Self {
        Self { x: v.x.into(), y: v.y as f32, z: v.z.into() }
    }
}

impl From<DVec2> for Flat {
    fn from(v: DVec2) -> Self {
        Self { x: v.x.into(), z: v.y.into() }
    }
}

impl From<Point> for DVec3 {
    fn from(p: Point) -> Self {
        Self::new(p.x.0, p.y.into(), p.z.0)
    }
}

impl From<Flat> for DVec2 {
    fn from(p: Flat) -> Self {
        Self::new(p.x.0, p.z.0)
    }
}

macro_rules! point {
    ($point:ident, $vec:ident, $zero:expr) => {
        impl $point {
            pub const ZERO: Self = $zero;

            /// Its coordinates, for what's only about this one, like which blocks are there. Never compare or subtract them.
            pub fn raw(self) -> $vec {
                self.into()
            }

            pub fn distance(self, to: impl Into<Self>) -> f32 {
                (self - to.into()).length()
            }

            pub fn distance_squared(self, to: impl Into<Self>) -> f32 {
                (self - to.into()).length_squared()
            }

            /// Part of the way to another.
            pub fn lerp(self, to: impl Into<Self>, share: f32) -> Self {
                let to = to.into();
                // Exactly there in the end.
                if share == 1.0 { to } else { self + (to - self) * share }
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

        /// From a point to a place.
        impl Sub<$point> for $vec {
            type Output = $vec;

            fn sub(self, from: $point) -> $vec {
                $point::from(self) - from
            }
        }

        // There's none for a point less a vector: that may be a place or a way, which would be for the caller to know.

        impl AddAssign<$vec> for $point {
            fn add_assign(&mut self, by: $vec) {
                *self = *self + by;
            }
        }

        impl SubAssign<$vec> for $point {
            fn sub_assign(&mut self, by: $vec) {
                *self = *self + -by;
            }
        }
    };
}

point!(Point, Vec3, Self { x: Along(0.0), y: 0.0, z: Along(0.0) });
point!(Flat, Vec2, Self { x: Along(0.0), z: Along(0.0) });

impl Sub for Point {
    type Output = Vec3;

    fn sub(self, from: Self) -> Vec3 {
        Vec3::new(self.x - from.x, self.y - from.y, self.z - from.z)
    }
}

impl Sub for Flat {
    type Output = Vec2;

    fn sub(self, from: Self) -> Vec2 {
        Vec2::new(self.x - from.x, self.z - from.z)
    }
}

impl Add<Vec3> for Point {
    type Output = Self;

    fn add(self, by: Vec3) -> Self {
        Self { x: self.x + by.x, y: self.y + by.y, z: self.z + by.z }
    }
}

impl Add<Vec2> for Flat {
    type Output = Self;

    fn add(self, by: Vec2) -> Self {
        Self { x: self.x + by.x, z: self.z + by.y }
    }
}

impl Flat {
    /// A number from 0 up to 1 that's random, but always the same for something that's exactly here.
    pub(crate) fn luck(self, seed: u32) -> f32 {
        let fine = |v: f32| (v * 16.0) as i32;
        let by = self - Self::ZERO;
        hash01(seed, fine(by.x), fine(by.y))
    }
}

impl Point {
    /// The corner of the block it's in.
    pub fn floor(self) -> Vec3 {
        Vec3::new(self.x.floor(), self.y.floor(), self.z.floor())
    }

    /// The coordinates it would have if the world didn't end between it and another.
    pub fn near(self, to: impl Into<Self>) -> Vec3 {
        let to = to.into();
        Vec3::new(self.x.near(to.x), self.y, self.z.near(to.z))
    }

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
    /// The corner of the block it's in.
    pub fn floor(self) -> Vec2 {
        Vec2::new(self.x.floor(), self.z.floor())
    }

    /// The coordinates it would have if the world didn't end between it and another.
    pub fn near(self, to: impl Into<Self>) -> Vec2 {
        let to = to.into();
        Vec2::new(self.x.near(to.x), self.z.near(to.z))
    }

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
        let (start, end) = (f64::from(start()), f64::from(start()) + LAP);
        for v in [start, start - 0.5, start - 1e-9, start - 1e-13, end, end - 0.5, 5.0, 5.0 - 2.0 * LAP] {
            let at = Along::from(v).0;
            assert!((start..end).contains(&at) && (Along::from(at + LAP).0 - at).abs() < 1e-9, "{v} is at {at}");
        }
        assert_eq!((Along::from(end - 0.5) + 1.0).0, start + 0.5);
        assert!([f64::NAN, f64::INFINITY].iter().all(|&v| !Along::from(v).raw().is_finite()));
    }

    #[test]
    fn what_is_slow_gets_as_far_anywhere() {
        // Half an hour at a tenth of a block per second.
        let gets = |x: f32| {
            let mut at = Along::from(x);
            (0..30 * 60 * 60).for_each(|_| at += 0.1 / 60.0);
            at - Along::from(x)
        };
        for x in [0.0, 12_000.5, -15_900.0, 15_990.0] {
            assert!((gets(x) - 180.0).abs() < 1e-3, "{} from {x}", gets(x));
        }
    }
}
