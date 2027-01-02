use crate::death::Hazard;
use crate::{Block, DAY, Item, TICK};
use serde::{Deserialize, Serialize};
use taiga_matter::bodies::SAFE_FALL;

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

/// How much health standing in a fire takes, per second.
const BURNING_HURTS: f32 = 10.0;
/// The same in lava. Nobody gets out of that alive but who's right at its edge.
const LAVA_HURTS: f32 = 40.0;
/// The same for having one's head in a block.
const SUFFOCATING_HURTS: f32 = 10.0;
/// The same for breathing smoke.
const SMOKE_HURTS: f32 = 2.0;
/// The same for drowning, once out of breath.
const DROWNING_HURTS: f32 = 10.0;
/// How many seconds a breath lasts with the head under water, and how many of those come back in each second out of it.
pub const BREATH: f32 = 20.0;
const CATCHES_BREATH: f32 = 5.0;
/// How much health each block takes that someone falls farther than `SAFE_FALL`.
const FALL_HURTS: f32 = 7.0;
/// The same as `SAFE_FALL` for a crash.
const SAFE_CRASH: f32 = 1.0;

/// How much health what burns someone takes, per second.
pub(crate) fn burning_hurts(by: Block) -> f32 {
    if by.is_lava() { LAVA_HURTS } else { BURNING_HURTS }
}

/// How much health a fall takes, from how many blocks: or that would end as fast as this one, if water or snow broke it.
pub(crate) fn fall_damage(fell: f32) -> f32 {
    (fell - SAFE_FALL).max(0.0) * FALL_HURTS
}

/// The same of being stopped by something in the way as hard as after such a fall. No legs soften that.
pub(crate) fn crash_damage(crashed: f32) -> f32 {
    (crashed - SAFE_CRASH).max(0.0) * FALL_HURTS
}

/// What's dangerous where anyone is, player or animal.
#[derive(Clone, Copy, Default)]
pub(crate) struct Dangers {
    /// How much health a fire or lava that they're in takes, per second: 0 if they're in none.
    pub burning: f32,
    /// Their head is in a block.
    pub smothered: bool,
    /// They breathe smoke.
    pub smoke: bool,
    /// Their head is under water, and they can't breathe there.
    pub under_water: bool,
}

impl Dangers {
    /// What of it hurts them: how much health each takes, per second, and what it is. `without_air` is for how many seconds they
    /// haven't breathed, which changes over these `seconds`.
    pub fn harms(self, without_air: &mut f32, seconds: f32) -> impl Iterator<Item = (f32, Hazard)> + use<> {
        let passes = if self.under_water { seconds } else { -CATCHES_BREATH * seconds };
        *without_air = (*without_air + passes).clamp(0.0, BREATH);
        let all = [
            (self.burning > 0.0, self.burning, Hazard::Fire),
            (self.smothered, SUFFOCATING_HURTS, Hazard::Buried),
            (self.smoke, SMOKE_HURTS, Hazard::Smoke),
            (self.under_water && *without_air >= BREATH, DROWNING_HURTS, Hazard::Water),
        ];
        all.into_iter().filter(|d| d.0).map(|(_, rate, hazard)| (rate, hazard))
    }
}

/// How many kcal a player who's full has, and how many just living takes, per second: that's 2,000 in a day.
const FULL: f32 = 2000.0;
const LIVING: f32 = 2000.0 / DAY as f32;
/// The most that a player eats in a bite, in percent of `FULL`, unless a single piece is more.
const BITE: f32 = 10.0;

/// The most health, warmth and food that a player can have.
pub const MOST: f32 = 100.0;

/// What of a player isn't seen. Warmth and food are 0 to 100, in percent. Their health is in their `Entity`. Food is how full
/// they are, of `FULL`.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Vitals {
    pub warmth: f32,
    pub food: f32,
    /// For how many seconds they haven't breathed, up to `BREATH`. Whoever joins has just taken a breath: it isn't saved.
    pub without_air: f32,
}

impl Default for Vitals {
    fn default() -> Self {
        Self { warmth: MOST, food: MOST, without_air: 0.0 }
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

/// How many whole pieces with so many kcal each fit in so many percent of `FULL`.
fn pieces_in(percent: f32, kcal: f32) -> u32 {
    // Float sums fall a little short.
    (percent / Vitals::filled_by(kcal) + 0.01) as u32
}

impl Vitals {
    /// Whether something to eat or drink does them any good now.
    pub(crate) fn have_use_for(&self, health: f32, item: Item) -> bool {
        if item.heals().is_some() { health < MOST } else { self.food < 99.0 }
    }

    /// How much fuller so many kcal make a player, in percent.
    pub(crate) fn filled_by(kcal: f32) -> f32 {
        kcal / FULL * 100.0
    }

    /// How many pieces with so many kcal each they have room for.
    pub(crate) fn fits(&self, kcal: f32) -> u32 {
        pieces_in(100.0 - self.food, kcal)
    }

    /// How many pieces with so many kcal each they eat in a bite, if they have that many: at least one.
    pub(crate) fn bite(&self, kcal: f32) -> u32 {
        self.fits(kcal).min(pieces_in(BITE, kcal)).max(1)
    }

    /// `warming` is how fast warmth changes, per second, and `exertion` is how many calories moving takes, compared to just
    /// living. Returns what hurts the player now: how much health each takes, and what they die of if that's too much.
    pub(crate) fn tick(
        &mut self,
        health: &mut f32,
        warming: f32,
        dangers: Dangers,
        exertion: f32,
    ) -> Vec<(f32, Hazard)> {
        self.warmth = (self.warmth + warming * TICK).clamp(0.0, MOST);
        // Moving and being cold take energy.
        let effort = 1.0 + exertion + 0.5 * f32::from(u8::from(self.warmth < 50.0));
        self.food = (self.food - Self::filled_by(LIVING) * effort * TICK).max(0.0);

        let harms = [(self.warmth <= 0.0, 1.5, Hazard::Cold), (self.food <= 0.0, 0.4, Hazard::Hunger)];
        let harms = harms.into_iter().filter(|h| h.0).map(|(_, rate, hazard)| (rate, hazard));
        let harms = dangers.harms(&mut self.without_air, TICK).chain(harms);
        let harms: Vec<_> = harms.map(|(rate, hazard)| (rate * TICK, hazard)).collect();
        if harms.is_empty() && self.warmth > 40.0 && self.food > 25.0 {
            *health = (*health + 0.5 * TICK).min(MOST);
        }
        harms
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Cure, Meat, Piece};

    #[test]
    fn a_bite_is_up_to_a_tenth_of_the_bar_and_no_more_than_there_is_room_for() {
        let bite = |food, kcal| Vitals { food, ..Vitals::default() }.bite(kcal);
        assert_eq!([10.0, 20.0, 47.0, 60.0, 120.0, 1000.0].map(|kcal| bite(50.0, kcal)), [20, 10, 4, 3, 1, 1]);
        assert_eq!(bite(95.0, 10.0), 10, "room for only 10 cones");
        assert_eq!(bite(98.0, 60.0), 1, "a piece is never cut up");
    }

    #[test]
    fn no_piece_of_meat_is_more_than_a_player_can_eat() {
        let most = Meat::Game(Piece::Large).food(Cure::Smoked);
        assert!(Vitals::filled_by(most) < 60.0);
    }

    #[test]
    fn farther_falls_hurt_more_and_kill() {
        let hurt = [5.0, 8.0, 12.0, 16.0, 20.0].map(fall_damage);
        assert!(hurt[0] > 0.0 && hurt.is_sorted_by(|a, b| a < b), "{hurt:?}");
        let health = MOST;
        assert!(hurt[3] < health && hurt[4] >= health, "{hurt:?}");
    }

    #[test]
    fn hunger_hurts_and_stops_healing() {
        let lives = |food| {
            let (mut health, mut vitals) = (50.0, Vitals { food, ..Vitals::default() });
            let harms = vitals.tick(&mut health, 0.0, Dangers::default(), 0.0);
            let hurt_by: Vec<_> = harms.into_iter().map(|h| h.1).collect();
            (hurt_by, health > 50.0)
        };
        assert_eq!((lives(0.0), lives(100.0)), ((vec![Hazard::Hunger], false), (vec![], true)));
    }

    #[test]
    fn a_breath_runs_out_under_water_and_soon_comes_back() {
        let mut without_air = 0.0;
        let mut drowns = |under_water: bool, seconds: f32| {
            let here = Dangers { under_water, ..Dangers::default() };
            let harms: Vec<_> = here.harms(&mut without_air, seconds).collect();
            harms == [(DROWNING_HURTS, Hazard::Water)]
        };
        assert_eq!([(true, BREATH - 1.0), (true, 1.0), (true, 9.0)].map(|(u, s)| drowns(u, s)), [false, true, true]);
        // A gulp of air is only worth a few more seconds.
        assert_eq!([(false, 1.0), (true, 4.0), (true, 1.0)].map(|(u, s)| drowns(u, s)), [false, false, true]);
        assert!(!drowns(false, BREATH / CATCHES_BREATH) && without_air == 0.0);
    }

    #[test]
    fn a_full_player_lives_for_as_long_as_their_kcal_last() {
        let mut vitals = Vitals::default();
        (0..60 * 100).for_each(|_| _ = vitals.tick(&mut 100.0, 0.0, Dangers::default(), 0.0));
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
