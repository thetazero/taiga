//! How animals grow up and get old.

use crate::animals::Kind;
use crate::climate::YEAR;
use crate::noise::hash01;
use crate::{Animal, DAY};
use glam::{Vec2, Vec3, Vec3Swizzles};

/// How many days a year has.
const YEAR_DAYS: f32 = (YEAR / DAY) as f32;
/// How many days it takes to grow up.
const GROWN: f32 = YEAR_DAYS;
/// How big one that was just born is, of a grown one, and how fast.
const BORN_SIZE: f32 = 0.45;
const BORN_SPEED: f32 = 0.65;
/// How wide and how high it is at least, so that it can be hit.
const SMALLEST: Vec2 = Vec2::new(0.3, 0.35);
/// How much of what a grown one feeds whoever catches it.
const YOUNG_FEEDS: f32 = 0.3;
/// How far from its mother it gets, in blocks, and how much farther until it runs to her.
const STAYS_CLOSE: f32 = 3.5;
const LAGS: f32 = 6.0;

impl Kind {
    /// How many years it gets to live, at most.
    fn lives(self) -> f32 {
        match self {
            Kind::Rat => 4.0,
            Kind::Hare | Kind::Chipmunk | Kind::Grouse | Kind::Songbird => 6.0,
            Kind::Jay | Kind::Perch | Kind::Salmon => 8.0,
            Kind::Wolf | Kind::Beaver | Kind::Deer | Kind::Owl | Kind::Goose | Kind::Pike => 12.0,
            Kind::Eagle => 20.0,
            Kind::Bear => 25.0,
        }
    }
}

/// How old an animal is, and whose young.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Life {
    /// In days.
    pub age: f32,
    /// What its young know it by. 0 if it never had any.
    pub id: u32,
    /// Its mother's. 0 if she isn't known.
    pub mother: u32,
}

impl Default for Life {
    fn default() -> Self {
        Self { age: GROWN, id: 0, mother: 0 }
    }
}

impl Life {
    /// Of a grown animal that turned up here. They aren't all the same age.
    pub(crate) fn grown(kind: Kind, at: Vec2) -> Self {
        let share = hash01(0xA6E, (at.x * 16.0) as i32, (at.y * 16.0) as i32);
        let age = GROWN + (kind.lives() * YEAR_DAYS - GROWN) * 0.6 * share;
        Self { age, ..Self::default() }
    }

    pub fn is_young(&self) -> bool {
        self.age < GROWN
    }

    pub(crate) fn is_over(&self, kind: Kind) -> bool {
        self.age >= kind.lives() * YEAR_DAYS
    }

    /// How big it is, of a grown one.
    pub fn size(&self) -> f32 {
        BORN_SIZE + (1.0 - BORN_SIZE) * self.grown_up()
    }

    /// How far it is from being born to grown, 0 to 1.
    pub(crate) fn grown_up(&self) -> f32 {
        (self.age / GROWN).clamp(0.0, 1.0)
    }

    /// How much health it has at most.
    pub fn health(&self, kind: Kind) -> f32 {
        kind.health() * self.size()
    }

    /// How much it feeds predators, of what a grown one does.
    pub(crate) fn feeds(&self) -> f32 {
        if self.is_young() { YOUNG_FEEDS } else { 1.0 }
    }
}

impl Animal {
    pub fn is_young(&self) -> bool {
        self.life.is_young()
    }

    /// Whether it hunts, and fights back. The young only run.
    pub(crate) fn fights(&self) -> bool {
        self.kind.fights() && !self.is_young()
    }

    /// Width and height.
    pub fn size(&self) -> (f32, f32) {
        let (width, height) = self.kind.size();
        let size = (Vec2::new(width, height) * self.life.size()).max(SMALLEST);
        (size.x, size.y)
    }

    /// Blocks per second, at most.
    pub(crate) fn speed(&self) -> f32 {
        self.kind.speed() * (BORN_SPEED + (1.0 - BORN_SPEED) * self.life.grown_up())
    }

    /// Whether it sleeps through winter in its mother's den.
    pub(crate) fn shares_den(&self) -> bool {
        self.kind == Kind::Bear && self.is_young()
    }

    /// Where its mother is, if it's young and too far from her.
    pub(crate) fn strayed_from(&self) -> Option<Vec3> {
        self.mother_at.filter(|m| self.is_young() && m.xz().distance(self.pos.xz()) > STAYS_CLOSE)
    }

    /// Go to its mother, if it's too far from her: how it moves.
    pub(crate) fn follow(&mut self) -> Option<Vec3> {
        let to = self.strayed_from()? - self.pos;
        let speed = if to.xz().length() > STAYS_CLOSE + LAGS { 0.6 * self.speed() } else { 1.6 };
        Some(self.walk_around(to, speed))
    }
}
