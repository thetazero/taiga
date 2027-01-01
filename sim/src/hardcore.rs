//! Hardcore worlds, where dying keeps a player out for a while. That goes by the real time where the world runs, also while
//! it doesn't.

use crate::players::PlayerId;
use crate::{Action, Sim};
use std::collections::HashMap;
use std::sync::{Arc, PoisonError, RwLock};
use std::time::{Duration, SystemTime};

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

/// When those died who may still be out, for whoever lets players in. All copies are of the same one.
#[derive(Clone, Default)]
pub(crate) struct Outs(Arc<RwLock<HashMap<PlayerId, f64>>>);

impl Outs {
    pub fn set(&self, died: HashMap<PlayerId, f64>) {
        *self.0.write().unwrap_or_else(PoisonError::into_inner) = died;
    }

    /// How much longer this player is out. None if they can come in.
    pub fn left(&self, player: PlayerId) -> Option<Duration> {
        let died_at = *self.0.read().unwrap_or_else(PoisonError::into_inner).get(&player)?;
        Some(left(died_at, now())).filter(|left| *left > 0.0).map(Duration::from_secs_f64)
    }
}

impl Sim {
    /// When everyone died who's dead, in a hardcore world, also those who aren't here.
    pub(crate) fn deaths_of_players(&self) -> HashMap<PlayerId, f64> {
        let others = self.entities.me.others().chain(&self.away).map(|p| (p.id, p.death, p.died_at));
        let all =
            std::iter::once((self.entities.me.id, self.entities.me.death, self.entities.me.died_at)).chain(others);
        all.filter_map(|(id, death, died_at)| Some((id, death.and(died_at)?))).filter(|_| self.rules.hardcore).collect()
    }

    /// Whoever comes back after they were out starts again at once.
    pub(crate) fn come_back(&mut self) {
        if self.rules.hardcore && self.entities.me.death.is_some() {
            self.act(&Action::Respawn);
        }
    }

    /// Find out how long the player is still out.
    pub(crate) fn count_down(&mut self) {
        let died_at = self.entities.me.died_at.filter(|_| self.rules.hardcore && self.entities.me.death.is_some());
        self.entities.me.out_for = died_at.map_or(0, |at| left(at, now()).ceil() as u32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::death::{Death, Hazard};
    use crate::{Input, made};

    #[test]
    fn the_dead_are_out_for_ten_minutes() {
        let died = 1.8e9;
        assert_eq!([0.0, 1.0, 599.0, 600.0, 1e6].map(|since| left(died, died + since)), [600.0, 599.0, 1.0, 0.0, 0.0]);
        // The clock was set back, by a bit or by a lot.
        assert_eq!([-5.0, -1e6].map(|since| left(died, died + since)), [600.0, 0.0]);
    }

    /// One whose player just died.
    fn dead(hardcore: bool) -> Sim {
        let mut sim = made::sim(1, 1);
        sim.rules.hardcore = hardcore;
        sim.turn().damage_player(1000.0, Hazard::Fall);
        sim.tick(&Input::default());
        assert!(sim.entities.me.death.is_some());
        sim
    }

    #[test]
    fn only_in_hardcore_worlds_do_the_dead_have_to_wait() {
        let mut sim = dead(false);
        sim.act(&Action::Respawn);
        assert!(sim.entities.me.death.is_none());

        let mut sim = dead(true);
        sim.act(&Action::Respawn);
        assert!(sim.entities.me.death.is_some() && (590..=600).contains(&sim.entities.me.out_for));
        *sim.entities.me.died_at.as_mut().unwrap() -= OUT;
        sim.act(&Action::Respawn);
        assert!(sim.entities.me.death.is_none() && sim.entities.me.died_at.is_none());
    }

    #[test]
    fn who_died_in_an_older_world_stays_dead_and_does_not_die_again() {
        let sim = dead(true);
        let mut save = sim.save();
        // It said so in another way.
        save.state.died_of = None;
        let mut loaded = made::load(&save, 1).unwrap();
        let known = |sim: &Sim| (sim.entities.me.died_at, sim.entities.me.times_died, sim.entities.me.deaths.clone());
        for _ in 0..2 {
            assert_eq!(loaded.entities.me.death, Some(Death::Unknown));
            assert_eq!(known(&loaded), known(&sim));
            loaded.tick(&Input::default());
        }
    }

    #[test]
    fn who_was_killed_right_before_the_world_was_saved_still_dies() {
        let mut sim = made::sim(1, 1);
        sim.turn().damage_player(1000.0, Hazard::Fall);
        let mut loaded = made::load(&sim.save(), 1).unwrap();
        assert_eq!((loaded.entities.me.death, loaded.entities.me.times_died), (None, 0));
        loaded.tick(&Input::default());
        assert!(loaded.entities.me.death.is_some() && loaded.entities.me.died_at.is_some());
        assert_eq!(loaded.entities.me.times_died, 1);
    }

    #[test]
    fn it_is_known_who_is_out_also_once_they_left() {
        let (me, friend) = (PlayerId(4), PlayerId(5));
        let outs = |sim: &Sim| {
            let outs = Outs::default();
            outs.set(sim.deaths_of_players());
            [me, friend].map(|id| outs.left(id).map(|left| left.as_secs_f64().ceil()))
        };
        let mut sim = dead(true);
        sim.entities.me.id = me;
        sim.join(friend);
        assert_eq!(outs(&sim), [Some(OUT), None]);
        sim.part(me);
        assert_eq!(outs(&sim), [Some(OUT), None]);
        // They start again once they're back, but not any earlier.
        sim.join(me);
        for (since, is_out) in [(0.0, true), (OUT, false)] {
            sim.as_player(me, |sim| {
                sim.entities.me.died_at = sim.entities.me.died_at.map(|at| at - since);
                sim.come_back();
                assert_eq!(sim.entities.me.death.is_some(), is_out);
            });
            assert_eq!(outs(&sim)[0].is_some(), is_out);
        }
        assert_eq!(outs(&dead(false)), [None; 2]);
    }

    #[test]
    fn loading_the_world_again_does_not_let_the_dead_back_in() {
        let mut sim = dead(true);
        sim.entities.me.id = crate::PlayerId(4);
        let mut loaded = Sim::load_on(&sim.save(), 1, Some(made::land(1))).unwrap();
        assert_eq!((loaded.rules, loaded.entities.me.died_at), (sim.rules, sim.entities.me.died_at));
        loaded.act(&Action::Respawn);
        assert!(loaded.entities.me.death.is_some());
        // Nor does leaving, and coming back once another has played.
        loaded.start_as(crate::PlayerId(5));
        let mut loaded = Sim::load_on(&loaded.save(), 1, Some(made::land(1))).unwrap();
        assert!(loaded.entities.me.death.is_none());
        loaded.join(sim.entities.me.id);
        loaded.as_player(sim.entities.me.id, |back| {
            back.act(&Action::Respawn);
            assert!(back.entities.me.death.is_some() && back.entities.me.out_for > 590);
        });
    }
}
