//! What's known of anything that moves, whatever it is.

use glam::Vec3;
use serde::{Deserialize, Serialize};
use taiga_matter::Point;

/// Something that moves. Animals, players, vehicles and items each have one in them, with what only their kind has around it.
/// See `is_entity`.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Entity {
    /// What others know it by, once it isn't 0: see `List`.
    pub id: u32,
    /// The middle of its bottom.
    pub pos: Point,
    /// Where it was a tick ago, for drawing in between.
    pub previous_pos: Point,
    /// How fast it goes on by itself, in blocks per second. If something else moves it too, that isn't in here: see `moved`.
    pub velocity: Vec3,
    /// Which way it's turned, in radians: 0 is along -z, and more is to the right.
    pub yaw: f32,
    pub on_ground: bool,
    /// Once it's 0, it's dead. What can't be hurt has no end of it.
    pub health: f32,
}

impl Default for Entity {
    fn default() -> Self {
        Self::at(Point::ZERO)
    }
}

impl Entity {
    /// One that stands still, and can't be hurt.
    pub fn at(pos: impl Into<Point>) -> Self {
        let pos = pos.into();
        Self { id: 0, pos, previous_pos: pos, velocity: Vec3::ZERO, yaw: 0.0, on_ground: false, health: f32::INFINITY }
    }

    pub fn is_dead(&self) -> bool {
        self.health <= 0.0
    }

    /// It's where it was a tick ago.
    pub fn hold_still(&mut self) {
        self.previous_pos = self.pos;
    }

    /// Where it's drawn, `t` (0 to 1) of the way from the last tick to this one.
    pub fn drawn_at(&self, t: f32) -> Point {
        self.previous_pos.lerp(self.pos, t)
    }

    /// How far it got in the last tick.
    pub fn moved(&self) -> Vec3 {
        self.pos - self.previous_pos
    }
}

/// Have what's known of any entity be known of these, which each have one as `entity`.
#[macro_export]
macro_rules! is_entity {
    ($($kind:ty),*) => {$(
        impl std::ops::Deref for $kind {
            type Target = $crate::Entity;

            #[inline]
            fn deref(&self) -> &$crate::Entity {
                &self.entity
            }
        }

        impl std::ops::DerefMut for $kind {
            #[inline]
            fn deref_mut(&mut self) -> &mut $crate::Entity {
                &mut self.entity
            }
        }
    )*};
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_drawn_between_where_it_was_and_where_it_is() {
        let mut entity = Entity::at(Vec3::Y);
        assert_eq!(entity.moved(), Vec3::ZERO);
        entity.pos += Vec3::X;
        assert_eq!((entity.moved(), entity.drawn_at(0.5)), (Vec3::X, Point::from(Vec3::new(0.5, 1.0, 0.0))));
        entity.hold_still();
        assert_eq!(entity.moved(), Vec3::ZERO);
    }
}
