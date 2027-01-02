//! Cold hurts animals, wild and tame: where it's colder than its kind endures, one gets weaker, and dies if it stays
//! there. It's as cold as the place where they are, so a burrow, deep snow, a shed or a fire help. On land that isn't loaded,
//! where they're only numbers, some die below the same temperature, unless their kind has somewhere to shelter.
//!
//! Before that, it makes them hungry: the colder it is where they are, the more food they use up, near players and far away.
//!
//! A sheep stands less while its fleece is short: see `wool`.

use crate::animals::{Animal, Kind, RESTLESS};
use crate::death::Hazard;
use crate::ecology::HEALS;
use crate::paths;
use crate::species::Home;
use crate::vitals::COMFORTABLE;
use crate::{DAY, Point, Setting, Sim, TICK, TICK_RATE, Turn};

/// By how many degrees it has to be too cold to kill a healthy animal in a day.
const FREEZES: f32 = 15.0;
/// How much more food an animal uses up in the worst cold that its kind stands, of what it does where it's warm: as much
/// more as a player who's cold.
const SHIVERS: f32 = 0.5;
/// The coldest that one endures without its fleece.
const SHORN_STANDS: f32 = -10.0;
/// How warm it is outdoors where players start, on average over a winter.
#[cfg(test)]
pub(crate) const USUAL_WINTER: f32 = -19.4;

/// How much of its health one that stands so much cold loses in some days where it's this warm.
fn lost_to_cold(stands: f32, temperature: f32, days: f32) -> f32 {
    ((stands - temperature) / FREEZES).max(0.0) * days
}

/// How many times as much food as where it's warm it uses up where it feels this warm.
fn burned(stands: f32, feels: f32) -> f32 {
    1.0 + SHIVERS * ((COMFORTABLE - feels) / (COMFORTABLE - stands)).max(0.0)
}

impl Kind {
    /// How much of its health an animal loses in some days where it's this warm.
    fn loses_to_cold(self, temperature: f32, days: f32) -> f32 {
        lost_to_cold(self.species().stands, temperature, days)
    }

    /// How many times as much food as where it's warm an animal uses up where it feels this warm.
    pub(crate) fn burns(self, feels: f32) -> f32 {
        burned(self.species().stands, feels)
    }

    /// How warm it feels to those that are only numbers, if it's this warm outdoors. Water, lodges and caves don't
    /// freeze, and what else has somewhere to shelter goes there once it's too cold for it.
    pub(crate) fn feels_away(self, outdoors: f32) -> f32 {
        if self.swims() || self.has_lodge() || self.lives_in_caves() {
            outdoors.max(0.0)
        } else if self.sits_out_cold() {
            outdoors.max(self.species().stands)
        } else {
            outdoors
        }
    }

    /// Whether it goes somewhere warmer when it's too cold for it.
    fn shelters(self) -> bool {
        matches!(self.species().home, Home::Burrow(_) | Home::Snow)
    }

    /// Whether those that are only numbers sit out the cold somewhere: in a burrow, a den, a lodge, snow, or under the ice.
    fn sits_out_cold(self) -> bool {
        self.shelters() || self.digs_holes() || self.has_lodge() || self.swims()
    }

    /// How many of those that are only numbers die of cold in some days where it's this warm, 0 to 1: as much as a real one
    /// would lose of its health, and not heal meanwhile. That's only about the same: a real one gets weaker first, and may
    /// live through a short cold snap in which some of those die.
    pub(crate) fn freezes(self, temperature: f32, days: f32) -> f32 {
        if self.sits_out_cold() { 0.0 } else { (self.loses_to_cold(temperature, days) - HEALS * days).clamp(0.0, 1.0) }
    }

    /// Whether it stays in its shelter when it's this warm outside.
    pub(crate) fn keeps_in_at(self, outside: f32) -> bool {
        (self.shelters() || self.has_lodge()) && outside < self.species().stands
    }
}

impl Animal {
    /// Be for some days where it feels this warm. Returns how much health the cold takes.
    fn chill(&mut self, feels: f32, days: f32) -> f32 {
        self.feels = feels;
        self.life.health(self.kind) * lost_to_cold(self.stands_cold(), feels, days)
    }

    /// The coldest that it endures. That's less cold while its fleece is short.
    pub(crate) fn stands_cold(&self) -> f32 {
        let stands = self.kind.species().stands;
        stands + (SHORN_STANDS - stands).max(0.0) * self.life.shorn
    }

    /// How many times as much food as where it's warm it uses up where it is.
    pub(crate) fn burns(&self) -> f32 {
        burned(self.stands_cold(), self.feels)
    }

    /// Whether it would rest now: if it's that late, or too cold outside, unless it's hungry. When it's cold, one with a
    /// bed only does so in that, unless that's too cold: see `beds`. One with a lodge only does in there: see `lodges`.
    pub(crate) fn is_tired(&self, hour: f32) -> bool {
        self.food > RESTLESS && (self.lies_down_in_cold() || self.kind.sleeps(hour, self.habit))
    }

    fn lies_down_in_cold(&self) -> bool {
        self.keeps_in && (self.bed.is_none() || self.shuns_bed) && !self.kind.has_lodge()
    }
}

impl Turn<'_> {
    /// An animal near players gets weaker where it's too cold for it.
    pub(crate) fn chill_animal(&mut self, animal: &mut Animal) {
        let is_due = self.ticks.wrapping_add(animal.id).is_multiple_of(TICK_RATE as u32);
        // What isn't loaded yet may be a warm room.
        if !is_due || animal.is_dead() || !self.is_home_loaded(animal) {
            return;
        }
        let has_bed = animal.life.tame && animal.bed.is_some();
        animal.keeps_in = (has_bed || animal.kind.shelters() || self.has_open_lodge(animal))
            && self.weather().outdoors(animal.pos) < animal.stands_cold();
        self.mind_cold_bed(animal);
        let days = TICK_RATE as f32 * TICK / DAY as f32;
        let cold = animal.chill(self.feels(animal.middle()), days);
        self.drain(Hazard::Cold, animal, cold);
        self.drain(Hazard::Sun, animal, self.scorch(animal));
    }
}

impl Setting {
    /// Have a tame animal that digs burrows leave its bed for one if it's too cold for it there. If it can't dig one, the bed is
    /// still better than nothing, and it tries again some time later: see `turn_in`.
    fn mind_cold_bed(&self, animal: &mut Animal) {
        let bed = animal.bed.filter(|_| animal.life.tame && animal.kind.sleeps_in_burrow(false));
        let stands = animal.kind.species().stands;
        // One that isn't loaded may well be warm.
        let is_cold = |bed| self.world.at(bed).is_some() && self.feels(paths::center(bed)) < stands;
        if !bed.is_some_and(is_cold) {
            animal.shuns_bed = false;
            return;
        }
        if animal.home.is_none() {
            animal.until_home -= TICK_RATE as f32 * TICK;
        }
        let was = std::mem::replace(&mut animal.shuns_bed, animal.home.is_some() || animal.until_home <= 0.0);
        if animal.shuns_bed && !was && animal.home.is_none() {
            // It has to be up to look for one.
            (animal.asleep, animal.is_idle) = (false, false);
        }
    }
}

impl Sim {
    /// Whether an animal stays in its shelter because of the weather.
    pub(crate) fn is_too_cold_out(&self, kind: Kind, pos: Point) -> bool {
        kind.keeps_in_at(self.weather().outdoors(pos))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    #[test]
    fn those_far_away_freeze_below_what_they_stand_unless_they_shelter() {
        for kind in [Kind::Deer, Kind::Sheep, Kind::Wolf, Kind::Goose, Kind::Robin, Kind::Eagle] {
            let stands = kind.species().stands;
            assert_eq!(kind.freezes(stands - HEALS * FREEZES, 1.0), 0.0, "{kind:?} heals as fast");
            assert!((kind.freezes(stands - FREEZES, 1.0) - (1.0 - HEALS)).abs() < 1e-5, "{kind:?}");
            assert_eq!(kind.freezes(-200.0, 10.0), 1.0, "{kind:?}");
        }
        for kind in [Kind::Hare, Kind::Rat, Kind::Bear, Kind::Beaver, Kind::Grouse, Kind::Perch] {
            assert_eq!(kind.freezes(-200.0, 10.0), 0.0, "{kind:?}");
        }
    }

    #[test]
    fn a_beaver_doesnt_lie_down_outside_its_lodge_when_its_cold() {
        let is_tired = |kind, keeps_in| {
            let mut animal = Animal::at(kind, Vec3::ZERO);
            (animal.keeps_in, animal.food) = (keeps_in, 1.0);
            // When it doesn't sleep anyway.
            (0..24).any(|hour| animal.is_tired(hour as f32) && !kind.sleeps(hour as f32, animal.habit))
        };
        assert!(is_tired(Kind::Hare, true) && !is_tired(Kind::Hare, false) && !is_tired(Kind::Beaver, true));
    }

    #[test]
    fn a_hare_only_shuns_a_bed_that_it_can_tell_is_cold() {
        let mut sim = crate::made::sim(1, 1);
        let here = sim.entities.me.player.pos.floor().as_ivec3();
        let is_cold = |sim: &Sim| sim.feels(paths::center(here)) < Kind::Hare.species().stands - 1.0;
        while !is_cold(&sim) {
            sim.time += DAY / 8.0;
            assert!(sim.time < 200.0 * DAY);
        }
        let far = here + glam::IVec3::X * 200;
        assert!(sim.world.at(far).is_none());
        for (bed, shuns) in [(here, true), (far, false)] {
            let mut hare = Animal::at(Kind::Hare, sim.entities.me.player.pos);
            (hare.life.tame, hare.bed, hare.home) = (true, Some(bed), Some(here));
            sim.mind_cold_bed(&mut hare);
            assert_eq!(hare.shuns_bed, shuns);
        }
    }

    #[test]
    fn animals_near_players_get_weaker_by_how_cold_it_is_where_they_are() {
        let mut sim = crate::made::sim(1, 4);
        // It's left alone until all land around it is there.
        crate::made::settle(&mut sim);
        let mut deer = Animal::at(Kind::Deer, sim.entities.me.player.pos);
        let is_cold = |sim: &Sim| sim.feels(deer.middle()) < Kind::Deer.species().stands - 1.0;
        while !is_cold(&sim) {
            sim.time += DAY / 8.0;
            assert!(sim.time < 200.0 * DAY);
        }
        let was = deer.health;
        // It's only due once a second.
        for _ in 0..TICK_RATE as u32 {
            sim.turn().chill_animal(&mut deer);
            sim.ticks += 1;
        }
        assert_eq!(deer.feels, sim.feels(deer.middle()));
        assert!(deer.health < was, "{} of {was}", deer.health);
    }

    #[test]
    fn the_colder_it_is_the_more_food_animals_use_up() {
        for kind in Kind::ALL
            .into_iter()
            .filter(|k| !matches!(k, Kind::IceDragon | Kind::FrostWalker | Kind::Skeleton | Kind::Smith))
        {
            let stands = kind.species().stands;
            let burns = [30.0, COMFORTABLE, 0.0, stands, stands - 10.0].map(|feels| kind.burns(feels));
            assert_eq!(burns[..2], [1.0; 2], "{kind:?}");
            assert!(burns[1..].is_sorted_by(|a, b| a < b), "{kind:?}: {burns:?}");
            assert!((burns[3] - (1.0 + SHIVERS)).abs() < 1e-5, "{kind:?}: {burns:?}");
        }
        assert_eq!([Kind::IceDragon, Kind::FrostWalker].map(|kind| kind.burns(-60.0)), [1.0; 2]);
    }

    #[test]
    fn a_shorn_sheep_gets_cold_more_easily_until_its_wool_is_back() {
        let mut sheep = Animal::at(Kind::Sheep, Vec3::ZERO);
        let stands = |sheep: &mut Animal, shorn: f32| {
            (sheep.life.shorn, sheep.feels) = (shorn, -15.0);
            (sheep.stands_cold(), sheep.burns())
        };
        let [full, half, none] = [0.0, 0.5, 1.0].map(|shorn| stands(&mut sheep, shorn));
        assert_eq!((full.0, none.0), (Kind::Sheep.species().stands, SHORN_STANDS));
        assert!(full.0 < half.0 && half.0 < none.0, "{full:?} {half:?} {none:?}");
        assert!(full.1 < half.1 && half.1 < none.1, "it needs more food too: {full:?} {half:?} {none:?}");
        assert!(sheep.chill(-15.0, 1.0) > 0.0);
    }

    #[test]
    fn those_far_away_feel_the_cold_unless_they_shelter() {
        assert_eq!(Kind::Deer.feels_away(-50.0), -50.0);
        assert_eq!(Kind::Hare.feels_away(-10.0), -10.0);
        assert_eq!(Kind::Hare.feels_away(-50.0), Kind::Hare.species().stands);
        assert_eq!([Kind::Perch, Kind::Beaver, Kind::Bat].map(|kind| kind.feels_away(-50.0)), [0.0; 3]);
    }

    #[test]
    fn cold_weakens_and_then_kills_wild_and_tame_ones_near_players() {
        for tame in [false, true] {
            let mut deer = Animal::at(Kind::Deer, Vec3::ZERO);
            deer.life.tame = tame;
            let (healthy, stands) = (deer.health, Kind::Deer.species().stands);
            assert_eq!(deer.chill(stands, 10.0), 0.0);
            let lost = deer.chill(stands - FREEZES, 0.5);
            assert!((lost / healthy - 0.5).abs() < 0.01, "{lost}");
            assert!(lost + deer.chill(stands - FREEZES, 0.51) > healthy);
        }
    }
}
