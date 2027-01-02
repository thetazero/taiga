//! What a client shows of its player's blows, and plays of what their hands do, before the server has done them: spears and
//! arrows that fly, whom they hit, and how that sounds. It's gone once the server tells of the same.

use crate::blows::{Blow, What};
use crate::senses::Who;
use crate::{Drop, Noise, Sim, Sound, TICK, shields};
use glam::Vec3;

/// Seconds for which a hit is known to be the player's own, and for which the server may still tell how it sounds.
const KNOWN: f32 = 1.0;
const SOUNDS: f32 = 1.5;
/// How far from where it was heard the server may have a sound, in blocks: whoever made it may have moved.
const ASIDE: f32 = 6.0;

/// An animal that was hit, by its `id`.
struct Struck {
    id: u32,
    since: f32,
}

#[derive(Default)]
pub(crate) struct Ahead {
    /// What flies, and the number of the action that it's from.
    flying: Vec<(u64, Drop)>,
    /// How many of those are in `Entities::drops`, at the end.
    shown: usize,
    struck: Vec<Struck>,
    /// What's to be heard next.
    noises: Vec<Noise>,
    /// What was heard already, and how many seconds ago.
    heard: Vec<(Noise, f32)>,
}

impl Ahead {
    /// The player does this, which is the action with this number.
    pub fn deal(&mut self, sim: &mut Sim, blow: &Blow, number: u64) {
        let eye = sim.entities.me.player.eye(1.0);
        match blow.what {
            What::Strike => {
                if let Some(victim) = sim.victim_in_reach() {
                    let noise = self.strike(sim, victim, None);
                    self.noises.extend(noise);
                }
            }
            What::Throw(_) | What::Shoot(_) => {
                if let Some(drop) = sim.spend(blow) {
                    let sound = if drop.item().is_spear() { Sound::Throw } else { Sound::Shoot };
                    self.noises.push(Noise::new(sound, eye, 1.0));
                    self.flying.push((number, drop));
                }
            }
        }
    }

    /// Someone was hit, by what flew this way if it did. Returns how that sounds.
    fn strike(&mut self, sim: &Sim, victim: Who, flew: Option<Vec3>) -> Option<Noise> {
        let at = match victim {
            Who::Animal(id) => {
                let animal = sim.entities.animals.by_id(id)?;
                self.struck.push(Struck { id: animal.id, since: 0.0 });
                animal.middle()
            }
            Who::Player(id) => {
                let who = sim.someone(id)?;
                let feet = who.player.pos;
                let from = flew.map_or_else(|| sim.entities.me.player.pos - feet, |way| -way);
                if shields::stops(&who, from) {
                    return Some(Noise::new(shields::BLOCKED, feet + Vec3::Y, 1.0));
                }
                feet + Vec3::Y
            }
        };
        Some(Noise::new(Sound::Strike, at, 1.0))
    }

    /// Before there's news.
    pub fn take_back(&mut self, sim: &mut Sim) {
        let left = sim.entities.drops.len().saturating_sub(std::mem::take(&mut self.shown));
        sim.entities.drops.truncate(left);
    }

    /// After news of another tick, unless time stands still. The server has done as many actions as that by now.
    pub fn go_on(&mut self, sim: &mut Sim, done: u64, passes: bool) {
        self.flying.retain(|(number, _)| *number > done);
        // Not twice, also if the server already tells of what's yet to be heard.
        let mine = std::mem::take(&mut self.noises);
        self.heard.extend(mine.iter().map(|noise| (*noise, 0.0)));
        self.heard.retain(|(noise, _)| {
            let is_it = |n: &Noise| n.sound == noise.sound && n.at.distance(noise.at) < ASIDE;
            let same = sim.noises.iter().position(is_it);
            same.map(|i| sim.noises.remove(i)).is_none()
        });
        if passes {
            self.heard.iter_mut().for_each(|(_, ago)| *ago += TICK);
            self.heard.retain(|(_, ago)| *ago < SOUNDS);
            self.struck.iter_mut().for_each(|s| s.since += TICK);
            self.struck.retain(|s| s.since < KNOWN);
            let told = sim.noises.len();
            let mut flying = std::mem::take(&mut self.flying);
            for (_, drop) in &mut flying {
                if !drop.flying {
                    drop.step(&sim.world);
                } else if let Some((victim, direction)) = sim.fly_on(drop, 0) {
                    let noise = self.strike(sim, victim, Some(direction));
                    sim.noises.extend(noise);
                    drop.bounce_off(direction);
                }
            }
            self.flying = flying;
            self.heard.extend(sim.noises[told..].iter().map(|noise| (*noise, 0.0)));
        }
        sim.noises.extend(mine);
        for struck in &self.struck {
            let is_it = |a: &&mut crate::Animal| a.id == struck.id && struck.id != 0;
            // As the server has it, it would have been later, and it would flash again.
            sim.entities.animals.iter_mut().filter(is_it).for_each(|a| {
                (a.since_hit, a.was_struck) = (struck.since, a.can_flinch());
            });
        }
        self.shown = self.flying.len();
        sim.entities.drops.extend(self.flying.iter().map(|(_, drop)| drop.clone()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made;

    #[test]
    fn what_was_heard_already_is_not_heard_again() {
        let mut sim = made::sim(1, 1);
        let mut ahead = Ahead::default();
        let at = sim.entities.me.player.pos;
        let noise = |sound: Sound, at| Noise::new(sound, at, 1.0);
        ahead.noises.push(noise(Sound::Strike, at));
        sim.noises.clear();
        ahead.go_on(&mut sim, 0, true);
        assert_eq!(sim.noises, [noise(Sound::Strike, at)]);
        // The server's own comes later, and then someone else's.
        let far = noise(Sound::Strike, at + Vec3::X * 20.0);
        for left in [0, 1] {
            sim.noises = vec![far, noise(Sound::Strike, at + Vec3::X)];
            ahead.go_on(&mut sim, 1, true);
            assert_eq!(sim.noises.len(), 1 + left);
            assert_eq!(sim.noises[0], far);
        }
    }

    #[test]
    fn a_hit_on_a_shield_sounds_like_one() {
        let sounds = |looks_at_them: bool| {
            let mut sim = made::sim(1, 1);
            let input = crate::Input { use_held: true, ..Default::default() };
            sim.entities.me.inventory = crate::Inventory::default();
            sim.entities.me.inventory.add(crate::Item::Shield, 1);
            sim.entities.me.player.look_along(if looks_at_them { Vec3::X } else { Vec3::NEG_X });
            (0..30).for_each(|_| sim.use_hands(&input));
            // Then it's the turn of someone who hits them.
            let who = sim.entities.me.id;
            let hitter = crate::PlayerId(5);
            sim.join(hitter);
            sim.as_player(hitter, |sim| {
                sim.entities.me.player.pos = sim.someone(who).expect("they're here").player.pos + Vec3::X;
                Ahead::default().strike(sim, Who::Player(who), None).map(|noise| noise.sound)
            })
            .flatten()
        };
        assert_eq!([true, false].map(sounds), [Some(shields::BLOCKED), Some(Sound::Strike)]);
    }
}
