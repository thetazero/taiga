//! Hardcore worlds, where dying keeps a player out for a while. That goes by the real time where the world runs, also while
//! it doesn't.

use crate::Sim;
use std::time::SystemTime;

/// What dying means in a world. It's picked when that's made.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Mode {
    /// Whoever dies can start again at once.
    #[default]
    Normal,
    /// They're out for `OUT` first.
    Hardcore,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Hardcore => "Hardcore",
        }
    }

    pub fn other(self) -> Self {
        match self {
            Self::Normal => Self::Hardcore,
            Self::Hardcore => Self::Normal,
        }
    }
}

/// How long dying keeps a player out, in real seconds.
const OUT: f64 = 10.0 * 60.0;

/// In seconds since 1970.
pub(crate) fn now() -> f64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0.0, |t| t.as_secs_f64())
}

/// How many more seconds someone is out who died then.
fn left(died_at: f64, now: f64) -> f64 {
    let since = now - died_at;
    // The clock may have been set since. If it was by a lot, there's no telling, and they shouldn't be out for years.
    if since.abs() < OUT { (OUT - since).min(OUT) } else { 0.0 }
}

impl Sim {
    /// Find out how long the player is still out.
    pub(crate) fn count_down(&mut self) {
        let died_at = self.died_at.filter(|_| self.mode == Mode::Hardcore && self.death.is_some());
        self.out_for = died_at.map_or(0, |at| left(at, now()).ceil() as u32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Action, Input, made, vitals};

    #[test]
    fn the_dead_are_out_for_ten_minutes() {
        let died = 1.8e9;
        assert_eq!([0.0, 1.0, 599.0, 600.0, 1e6].map(|since| left(died, died + since)), [600.0, 599.0, 1.0, 0.0, 0.0]);
        // The clock was set back, by a bit or by a lot.
        assert_eq!([-5.0, -1e6].map(|since| left(died, died + since)), [600.0, 0.0]);
    }

    /// One whose player just died.
    fn dead(mode: Mode) -> Sim {
        let mut sim = made::sim(1, 1);
        sim.mode = mode;
        sim.hurt_player(1000.0, vitals::FELL);
        sim.tick(&Input::default());
        assert!(sim.death.is_some());
        sim
    }

    #[test]
    fn only_in_hardcore_worlds_do_the_dead_have_to_wait() {
        let mut sim = dead(Mode::Normal);
        sim.act(&Action::Respawn);
        assert!(sim.death.is_none());

        let mut sim = dead(Mode::Hardcore);
        sim.act(&Action::Respawn);
        assert!(sim.death.is_some() && (590..=600).contains(&sim.out_for));
        *sim.died_at.as_mut().unwrap() -= OUT;
        sim.act(&Action::Respawn);
        assert!(sim.death.is_none() && sim.died_at.is_none());
    }

    #[test]
    fn loading_the_world_again_does_not_let_the_dead_back_in() {
        let mut sim = dead(Mode::Hardcore);
        sim.id = crate::PlayerId(4);
        let mut loaded = Sim::load_on(&sim.save(), 1, Some(made::land(1))).unwrap();
        assert_eq!((loaded.mode, loaded.died_at), (Mode::Hardcore, sim.died_at));
        loaded.act(&Action::Respawn);
        assert!(loaded.death.is_some());
        // Nor does leaving, and coming back once another has played.
        loaded.start_as(crate::PlayerId(5));
        let mut loaded = Sim::load_on(&loaded.save(), 1, Some(made::land(1))).unwrap();
        assert!(loaded.death.is_none());
        loaded.join(sim.id);
        loaded.as_player(sim.id, |back| {
            back.act(&Action::Respawn);
            assert!(back.death.is_some() && back.out_for > 590);
        });
    }
}
