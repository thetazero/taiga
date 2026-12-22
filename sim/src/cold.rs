//! Cold hurts animals, wild and tame: where it's colder than its kind endures, one gets weaker, and dies if it stays
//! there. It's as cold as the place where they are, so a burrow, deep snow, a shed or a fire help.

use crate::animals::{Animal, Kind, RESTLESS};
use crate::{DAY, Point, Sim, TICK, TICK_RATE};

/// By how many degrees it has to be too cold to kill a healthy animal in a day.
const FREEZES: f32 = 15.0;

impl Kind {
    /// How much of its health an animal loses in some days where it's this warm.
    fn loses_to_cold(self, temperature: f32, days: f32) -> f32 {
        ((self.species().stands - temperature) / FREEZES).max(0.0) * days
    }

    /// Whether it goes somewhere warmer when it's too cold for it.
    fn shelters(self) -> bool {
        self.sleeps_in_burrow(false) || self == Kind::Grouse
    }

    /// Whether it stays in its shelter when it's this warm outside.
    pub(crate) fn keeps_in_at(self, outside: f32) -> bool {
        self.shelters() && outside < self.species().stands
    }
}

impl Animal {
    /// Get weaker from the cold for some days, where it feels this warm.
    pub(crate) fn chill(&mut self, feels: f32, days: f32) {
        self.health -= self.life.health(self.kind) * self.kind.loses_to_cold(feels, days);
    }

    /// Whether it would rest now: if it's that late, or too cold outside, unless it's hungry. When it's cold, one with a
    /// bed only does so in that: see `beds`.
    pub(crate) fn is_tired(&self, hour: f32) -> bool {
        self.food > RESTLESS && (self.keeps_in && self.bed.is_none() || self.kind.sleeps(hour, self.habit))
    }
}

impl Sim {
    /// An animal near players gets weaker where it's too cold for it.
    pub(crate) fn chill_animal(&self, animal: &mut Animal) {
        let is_due = self.ticks.wrapping_add(animal.tag).is_multiple_of(TICK_RATE as u32);
        // What isn't loaded yet may be a warm room.
        if !is_due || animal.is_dead() || !self.is_home_loaded(animal) {
            return;
        }
        let has_bed = animal.life.tame && animal.bed.is_some();
        animal.keeps_in = (has_bed || animal.kind.shelters()) && self.is_colder_out(animal.kind, animal.pos);
        let days = TICK_RATE as f32 * TICK / DAY as f32;
        animal.chill(self.feels(animal.middle()), days);
    }

    /// Whether an animal stays in its shelter because of the weather.
    pub(crate) fn is_too_cold_out(&self, kind: Kind, pos: Point) -> bool {
        kind.keeps_in_at(self.weather().outdoors(pos))
    }

    /// Whether it's colder outside than such an animal endures.
    fn is_colder_out(&self, kind: Kind, pos: Point) -> bool {
        self.weather().outdoors(pos) < kind.species().stands
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    #[test]
    fn cold_weakens_and_then_kills_wild_and_tame_ones_near_players() {
        for tame in [false, true] {
            let mut deer = Animal::at(Kind::Deer, Vec3::ZERO);
            deer.life.tame = tame;
            let (healthy, stands) = (deer.health, Kind::Deer.species().stands);
            deer.chill(stands, 10.0);
            assert_eq!(deer.health, healthy);
            deer.chill(stands - FREEZES, 0.5);
            assert!((deer.health / healthy - 0.5).abs() < 0.01 && !deer.is_dead(), "{}", deer.health);
            deer.chill(stands - FREEZES, 0.51);
            assert!(deer.is_dead());
        }
    }
}
