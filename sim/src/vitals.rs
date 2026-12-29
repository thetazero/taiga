use crate::animals::{KILLED_BY_BEAR, KILLED_BY_WOLVES};
use crate::bees::STUNG;
use crate::cave_life::KILLED_BY_BEETLE;
use crate::damage::{KILLED_BY_OWN, KILLED_BY_PLAYER};
use crate::dragons::KILLED_BY_DRAGON;
use crate::spiders::KILLED_BY_SPIDER;
use crate::{Item, TICK};
use serde::{Deserialize, Serialize};

/// Without clothes, the player warms up when it feels warmer than this, and gets colder when it doesn't.
pub const COMFORTABLE: f32 = 6.0;

/// How warm a body is, in °C.
const BODY: f32 = 37.0;
/// How much warmth a body loses for each °C that the air is colder than it, per second.
const HEAT_LOSS: f32 = 0.04;
/// How much warmth a body makes, per second: what it loses when it's just comfortable.
const BODY_HEAT: f32 = HEAT_LOSS * (BODY - COMFORTABLE);

/// How many times as fast as air water takes a body's heat, or gives it some. Far less than the 25 times as well that it
/// conducts it, as flesh is in the way of either.
const WATER_TAKES: f32 = 5.0;

pub(crate) const FROZE: &str = "You froze to death.";
pub(crate) const BURNED: &str = "You burned to death.";
pub(crate) const CHOKED: &str = "You choked on smoke.";
pub(crate) const SUFFOCATED: &str = "You suffocated.";
pub(crate) const FELL: &str = "You fell to your death.";
pub(crate) const CRASHED: &str = "You skied into something.";
pub(crate) const CRUSHED: &str = "You were crushed.";
pub(crate) const STARVED: &str = "You starved.";
/// Only animals do.
pub(crate) const AGED: &str = "You died of old age.";

/// What the player died of, from a save or a server. If it's no longer in the game, they froze.
pub(crate) fn death_named(death: &str) -> &'static str {
    let attacked = [
        KILLED_BY_WOLVES,
        KILLED_BY_BEAR,
        KILLED_BY_DRAGON,
        KILLED_BY_SPIDER,
        KILLED_BY_BEETLE,
        KILLED_BY_PLAYER,
        KILLED_BY_OWN,
        STUNG,
    ];
    let deaths = [FROZE, BURNED, CHOKED, SUFFOCATED, STARVED, FELL, CRASHED, CRUSHED].into_iter().chain(attacked);
    deaths.into_iter().find(|d| *d == death).unwrap_or(FROZE)
}

/// How much health standing in a fire takes, per second.
const BURNING_HURTS: f32 = 10.0;
/// The same for having one's head in a block.
const SUFFOCATING_HURTS: f32 = 10.0;
/// The same for breathing smoke.
const SMOKE_HURTS: f32 = 2.0;
/// The farthest fall that doesn't hurt, in blocks, and how much health each block more takes.
pub(crate) const SAFE_FALL: f32 = 4.0;
const FALL_HURTS: f32 = 7.0;
/// The same as `SAFE_FALL` for a crash.
const SAFE_CRASH: f32 = 1.0;

/// How much health a fall takes, from how many blocks: or that would end as fast as this one, if water or snow broke it.
pub(crate) fn fall_damage(fell: f32) -> f32 {
    (fell - SAFE_FALL).max(0.0) * FALL_HURTS
}

/// The same of being stopped by something in the way as hard as after such a fall. No legs soften that.
pub(crate) fn crash_damage(crashed: f32) -> f32 {
    (crashed - SAFE_CRASH).max(0.0) * FALL_HURTS
}

/// What hurts anyone who's in a fire, has their head in a block, or breathes smoke: how much health each takes, per second,
/// and what players die of then.
pub(crate) fn dangers(burning: bool, smothered: bool, smoke: bool) -> impl Iterator<Item = (f32, &'static str)> {
    let all =
        [(burning, BURNING_HURTS, BURNED), (smothered, SUFFOCATING_HURTS, SUFFOCATED), (smoke, SMOKE_HURTS, CHOKED)];
    all.into_iter().filter(|d| d.0).map(|(_, rate, death)| (rate, death))
}

/// How many kcal a player who's full has, and how many just living takes, per second: that's 17,280 in a day. A
/// year has only 24 days, so in each they eat for more than a week.
const FULL: f32 = 18_000.0;
const LIVING: f32 = 18.0;

/// Each 0 to 100, in percent. Food is how full they are, of `FULL`.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Vitals {
    pub health: f32,
    pub warmth: f32,
    pub food: f32,
}

impl Default for Vitals {
    fn default() -> Self {
        Self { health: 100.0, warmth: 100.0, food: 100.0 }
    }
}

/// How fast warmth changes, per second: the heat a body makes, less what it loses to air that feels like `felt`.
/// `lost` is how much of that clothes let through, 0 to 1.
pub fn warming(felt: f32, lost: f32) -> f32 {
    BODY_HEAT - HEAT_LOSS * lost * (BODY - felt)
}

/// The same in water that's this warm. Clothes don't help: it soaks them, and it's the air in them that insulates.
pub fn warming_in_water(water: f32) -> f32 {
    BODY_HEAT - HEAT_LOSS * WATER_TAKES * (BODY - water)
}

impl Vitals {
    /// How much fuller so many kcal make a player, in percent.
    pub(crate) fn filled_by(kcal: f32) -> f32 {
        kcal / FULL * 100.0
    }

    /// Whether eating or drinking one of these would do them any good now.
    pub(crate) fn wants(&self, item: Item) -> bool {
        (item.food().is_some() && self.food < 99.0) || (item.heals().is_some() && self.health < 99.0)
    }

    /// They eat or drink so many of these. Returns whether as many more would do them good, with nothing going to waste.
    pub(crate) fn swallow(&mut self, item: Item, count: u32) -> bool {
        let fills = Self::filled_by(item.food().unwrap_or(0.0) * count as f32);
        let heals = item.heals().unwrap_or(0.0) * count as f32;
        self.food = (self.food + fills).min(100.0);
        self.health = (self.health + heals).min(100.0);
        self.food + fills <= 100.0 && self.health + heals <= 100.0
    }

    /// `warming` is how fast warmth changes, per second, and `exertion` is how many calories moving takes, compared to just
    /// living. Returns what hurts the player now: how much health each takes, and what they die of if that's too much.
    pub(crate) fn tick(
        &mut self,
        warming: f32,
        burning: bool,
        smoke: bool,
        smothered: bool,
        exertion: f32,
    ) -> Vec<(f32, &'static str)> {
        self.warmth = (self.warmth + warming * TICK).clamp(0.0, 100.0);
        // Moving and being cold take energy.
        let effort = 1.0 + exertion + 0.5 * f32::from(u8::from(self.warmth < 50.0));
        self.food = (self.food - Self::filled_by(LIVING) * effort * TICK).max(0.0);

        let harms = [(self.warmth <= 0.0, 1.5, FROZE), (self.food <= 0.0, 0.4, STARVED)];
        let harms = harms.into_iter().filter(|h| h.0).map(|(_, rate, death)| (rate, death));
        let harms = dangers(burning, smothered, smoke).chain(harms);
        let harms: Vec<_> = harms.map(|(rate, death)| (rate * TICK, death)).collect();
        if harms.is_empty() && self.warmth > 40.0 && self.food > 25.0 {
            self.health = (self.health + 0.5 * TICK).min(100.0);
        }
        harms
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Cure, Meat, Piece};

    #[test]
    fn no_piece_of_meat_is_more_than_a_player_can_eat() {
        let most = Meat::Game(Piece::Large).food(Cure::Roast);
        assert!(Vitals::filled_by(most) < 60.0);
    }

    #[test]
    fn a_potion_heals_and_does_nothing_else() {
        let potion = Item::WeakPotion;
        let mut vitals = Vitals { health: 45.0, food: 50.0, ..Vitals::default() };
        assert!(vitals.wants(potion));
        assert!(!vitals.swallow(potion, 1), "some of another would go to waste");
        assert_eq!(vitals, Vitals { health: 75.0, food: 50.0, ..Vitals::default() });
        vitals.swallow(potion, 1);
        assert_eq!(vitals.health, 100.0);
        assert!(!vitals.wants(potion), "even who's hungry");
        assert!(Vitals { health: 20.0, ..vitals }.swallow(potion, 1), "there's room for two");
    }

    #[test]
    fn farther_falls_hurt_more_and_kill() {
        let hurt = [5.0, 8.0, 12.0, 16.0, 20.0].map(fall_damage);
        assert!(hurt[0] > 0.0 && hurt.is_sorted_by(|a, b| a < b), "{hurt:?}");
        let health = Vitals::default().health;
        assert!(hurt[3] < health && hurt[4] >= health, "{hurt:?}");
        assert_eq!(death_named(FELL), FELL, "it's saved by its name");
    }

    #[test]
    fn hunger_hurts_and_stops_healing() {
        let lives = |food| {
            let mut vitals = Vitals { health: 50.0, food, ..Vitals::default() };
            let hurt_by: Vec<_> = vitals.tick(0.0, false, false, false, 0.0).into_iter().map(|h| h.1).collect();
            (hurt_by, vitals.health > 50.0)
        };
        assert_eq!((lives(0.0), lives(100.0)), ((vec![STARVED], false), (vec![], true)));
    }

    #[test]
    fn a_full_player_lives_for_as_long_as_their_kcal_last() {
        let mut vitals = Vitals::default();
        (0..60 * 100).for_each(|_| _ = vitals.tick(0.0, false, false, false, 0.0));
        let used = (100.0 - vitals.food) / Vitals::filled_by(1.0);
        assert!((used / (6000.0 * TICK * LIVING) - 1.0).abs() < 0.01, "{used}");
        assert_eq!(Vitals::filled_by(FULL), 100.0);
    }

    #[test]
    fn warmth_comes_and_goes_at_one_rate() {
        for (felt, seconds) in [(-30.0, -70.0), (-15.0, -120.0), (0.0, -420.0), (12.0, 420.0), (24.0, 140.0)] {
            let takes = 100.0 / warming(felt, 1.0);
            assert!((takes / seconds - 1.0).abs() < 0.02, "{felt}: {takes}");
        }
    }

    #[test]
    fn cold_water_takes_warmth_far_faster_than_the_coldest_air() {
        let takes = -100.0 / warming_in_water(0.0);
        assert!((10.0..20.0).contains(&takes), "{takes}");
        assert!(warming_in_water(0.0) < 4.0 * warming(-30.0, 1.0));
        // Ten seconds of swimming in summer is only a chill.
        assert!(warming_in_water(20.0) * 10.0 > -25.0);
    }

    #[test]
    fn water_warmer_than_a_body_warms_it_as_fast_as_colder_water_chills_it() {
        let [colder, same, warmer] = [-5.0, 0.0, 5.0].map(|by| warming_in_water(BODY + by));
        assert!((same - BODY_HEAT).abs() < 1e-4 && (warmer - same - (same - colder)).abs() < 1e-4);
        assert!(warmer - same > 4.0 * (warming(BODY + 5.0, 1.0) - BODY_HEAT));
    }
}
