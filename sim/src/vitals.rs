use crate::TICK;

/// The player warms up when it feels warmer than this, and gets colder when it doesn't.
pub const COMFORTABLE: f32 = 6.0;

pub(crate) const FROZE: &str = "You froze to death.";
pub(crate) const CHOKED: &str = "You choked on smoke.";
pub(crate) const STARVED: &str = "You starved.";

/// Each 0 to 100.
#[derive(Clone, Copy, PartialEq, Debug)]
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

/// How fast warmth changes, per second.
pub fn warming(felt: f32) -> f32 {
    let over = felt - COMFORTABLE;
    if over >= 0.0 { (over * 0.1).min(1.5) } else { over * 0.04 }
}

impl Vitals {
    /// Returns what the player died of, if they did.
    pub(crate) fn tick(&mut self, felt: f32, smoke: bool, running: bool) -> Option<&'static str> {
        self.warmth = (self.warmth + warming(felt) * TICK).clamp(0.0, 100.0);
        // Running and being cold take energy.
        let effort = 1.0 + 0.8 * f32::from(u8::from(running)) + 0.5 * f32::from(u8::from(self.warmth < 50.0));
        self.food = (self.food - 0.1 * effort * TICK).max(0.0);

        let harms = [(self.warmth <= 0.0, 1.5, FROZE), (smoke, 2.0, CHOKED), (self.food <= 0.0, 0.4, STARVED)];
        let mut harmed = false;
        for (applies, rate, death) in harms {
            if applies {
                harmed = true;
                self.health -= rate * TICK;
                if self.health <= 0.0 {
                    self.health = 0.0;
                    return Some(death);
                }
            }
        }
        if !harmed && self.warmth > 40.0 && self.food > 25.0 {
            self.health = (self.health + 0.5 * TICK).min(100.0);
        }
        None
    }
}
