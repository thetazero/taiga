//! What ice dragons do with the animals that they kill: they carry them home in their claws, and eat them there. Not
//! players.

use crate::animals::{Animal, is_clear, share_catch};
use crate::carcasses::EATEN;
use crate::dragons::FLIES;
use crate::dragons::{Strike, reach};
use crate::eating::eat_prey;
use crate::lairs::Lair;
use crate::{Point, Setting, Sound, TICK, World, eases};
use glam::Vec3;
use serde::{Deserialize, Serialize};

/// How much health an animal has when it's well that one as big as a bear eats up in a second.
const EATS: f32 = 2.0;
/// Seconds between bites.
const BITES: f32 = 1.2;
/// How much farther than it can hit it gets hold of something, in blocks: what it hit may slide on a bit.
const GRABS: f32 = 1.0;
/// Seconds until it gives up on something that it can't get to.
const GIVES_UP: f32 = 30.0;
/// How far ahead of its middle its front claws are, how high its belly is, and how far ahead its mouth gets to the ground,
/// in blocks, for one as big as a bear.
const CLAWS: f32 = 0.3;
const BELLY: f32 = 0.47;
const EATS_AT: f32 = 1.9;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Grip {
    /// It lies somewhere, and has to be fetched.
    Lies,
    /// It's in its claws.
    Held,
    /// It lies in front of it at home, and is being eaten.
    Eaten,
}

impl Grip {
    const ALL: [Grip; 3] = [Grip::Lies, Grip::Held, Grip::Eaten];

    /// What it's saved as.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Grip::Lies => "lies",
            Grip::Held => "held",
            Grip::Eaten => "eaten",
        }
    }

    pub(crate) fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|grip| grip.name() == name)
    }
}

/// What a dragon killed, and will eat.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Kill {
    pub grip: Grip,
    /// Which animal it is.
    pub(crate) id: u32,
    /// Where its middle is.
    pub(crate) at: Point,
    /// For how many seconds it has been after it, or ate.
    pub(crate) time: f32,
}

impl Kill {
    pub(crate) fn of(prey: &Animal) -> Self {
        Self { grip: Grip::Lies, id: prey.id, at: prey.middle(), time: 0.0 }
    }

    /// As it's told to clients: only what's seen.
    pub fn seen(grip: Grip) -> Self {
        Self { grip, id: 0, at: Point::from(Vec3::ZERO), time: 0.0 }
    }

    fn now(&mut self, grip: Grip) {
        (self.grip, self.time) = (grip, 0.0);
    }
}

/// How long a dragon this big takes to eat an animal that has this much health when it's well, in seconds.
fn eat_time(health: f32, size: f32) -> f32 {
    health / (EATS * size)
}

impl Animal {
    pub fn has_in_grip(&self, grip: Grip) -> bool {
        self.kill.is_some_and(|k| k.grip == grip)
    }

    fn ahead(&self, far: f32) -> Point {
        self.pos + crate::heading::ahead(self.yaw) * far * self.life.size(self.kind)
    }

    /// Where a carcass is that it carries: under its belly, and not in the ground that it walks on.
    pub fn in_claws(&self, carcass: &Animal) -> Point {
        // It lies on its side.
        let room = BELLY * self.life.size(self.kind) - carcass.size().0;
        let down = if self.airborne > 0.0 { room.min(0.0) } else { 0.0 };
        self.ahead(CLAWS) + Vec3::Y * down
    }

    /// Where it puts a carcass to eat it: by its mouth, or closer if there's no room.
    pub fn at_mouth(&self, world: &World, carcass: &Animal) -> Point {
        let half = carcass.size().0 / 2.0;
        let is_free = |far: &f32| {
            let edge = self.ahead(*far) + crate::heading::ahead(self.yaw) * half + Vec3::Y * 0.3;
            is_clear(world, self.middle(), edge)
        };
        self.ahead([EATS_AT, 1.4, 0.9].into_iter().find(is_free).unwrap_or(CLAWS))
    }

    /// It needs its claws for something else.
    pub(crate) fn let_go(&mut self) {
        if let Some(kill) = self.kill.as_mut().filter(|k| k.grip != Grip::Lies) {
            kill.now(Grip::Lies);
        }
    }
}

impl Setting {
    /// Fetch what it killed, get home with it, and eat it there.
    pub(crate) fn bring_home(&mut self, dragon: &mut Animal, lair: &Lair, mut kill: Kill) {
        dragon.asleep = false;
        kill.time += TICK;
        match kill.grip {
            Grip::Lies => {
                if dragon.away_from(kill.at) < reach(Strike::Claws, dragon.life.size(dragon.kind)) + GRABS {
                    kill.now(Grip::Held);
                } else if kill.time > GIVES_UP {
                    dragon.kill = None;
                    return;
                }
                self.soar(dragon, kill.at, FLIES);
            }
            Grip::Held if !dragon.is_at(lair.middle()) => self.soar(dragon, lair.middle(), FLIES),
            Grip::Held => {
                dragon.step(&self.world, Vec3::ZERO, false);
                if dragon.on_ground {
                    kill.now(Grip::Eaten);
                }
            }
            Grip::Eaten => dragon.step(&self.world, Vec3::ZERO, false),
        }
        dragon.kill = Some(kill);
    }
}

impl Setting {
    /// Have what dragons killed be where they have it, after all animals moved, and let them eat.
    pub(crate) fn tend_kills(&mut self, all: &mut [Animal]) {
        for i in 0..all.len() {
            let Some(mut kill) = all[i].kill else { continue };
            let carcass = all.iter().position(|a| a.id == kill.id && a.is_dead() && !a.eaten);
            let Some(j) = carcass.filter(|_| !all[i].is_dead()) else {
                // Someone else took it, or it's dead itself.
                all[i].kill = None;
                continue;
            };
            let Ok([dragon, carcass]) = all.get_disjoint_mut([i, j]) else { continue };
            let size = dragon.life.size(dragon.kind);
            let mut is_done = false;
            match kill.grip {
                Grip::Lies => {}
                Grip::Held => {
                    // It comes along at once, and gets into its claws from where it lay bit by bit.
                    let along = carcass.previous_pos + dragon.moved();
                    carcass.pos = along + (dragon.in_claws(carcass) - along) * eases(8.0);
                    (carcass.velocity, carcass.airborne) = (Vec3::ZERO, 0.0);
                }
                Grip::Eaten => {
                    let to = dragon.at_mouth(&self.world, carcass) - carcass.pos;
                    carcass.pos += to.with_y(0.0) * eases(8.0);
                    let bites = |time: f32| (time / BITES).floor();
                    if bites(kill.time) != bites(kill.time - TICK) {
                        self.make_noise_as_loud(Some(dragon.who()), Sound::Cut, carcass.pos, size.sqrt());
                    }
                    carcass.cut += TICK / eat_time(carcass.life.health(carcass.kind), size);
                    is_done = carcass.cut >= 1.0;
                }
            }
            kill.at = carcass.middle();
            dragon.kill = Some(kill);
            if is_done {
                dragon.kill = None;
                // Nothing is left of it, and it's gone in a moment.
                carcass.dead_for = EATEN / 2.0;
                let (eater, pos) = ((dragon.kind, dragon.life), carcass.pos);
                let eaten = eat_prey(carcass);
                // Its young get some too.
                share_catch(all.iter_mut(), (eater.0, &eater.1), eaten, pos);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Sim;
    use crate::animals::Kind;
    use crate::young::Life;
    use crate::{Player, World};

    #[test]
    fn bigger_ones_eat_faster_and_bigger_animals_take_longer() {
        let [deer, bear] = [Kind::Deer, Kind::Bear].map(Kind::health);
        assert!(eat_time(deer, 1.0) > 2.0 * eat_time(deer, 3.0) && eat_time(bear, 2.0) > eat_time(deer, 2.0));
        assert!((3.0..60.0).contains(&eat_time(deer, 2.0)));
    }

    #[test]
    fn it_lets_go_but_remembers() {
        let mut dragon = Animal::at(Kind::IceDragon, Vec3::ZERO);
        dragon.kill = Some(Kill { time: 9.0, ..Kill::seen(Grip::Held) });
        dragon.let_go();
        assert_eq!(dragon.kill, Some(Kill::seen(Grip::Lies)));
    }

    #[test]
    fn clients_elsewhere_see_what_it_has() {
        for kill in [None, Some(Kill::seen(Grip::Held)), Some(Kill::seen(Grip::Eaten))] {
            let mut dragon = Animal::at(Kind::IceDragon, Vec3::ZERO);
            dragon.kill = kill;
            assert_eq!(Animal::of_row(&dragon.row()).unwrap().kill, kill);
        }
    }

    #[test]
    fn it_carries_what_it_killed_home_and_eats_it_there() {
        let mut sim = crate::made::sim(1, 2);
        crate::made::settle(&mut sim);
        let home = sim.entities.me.player.pos;
        let mut dragon = Animal::at(Kind::IceDragon, home);
        (dragon.life, dragon.food, dragon.id) = (Life::aged(100.0), 0.5, 1);
        let mut deer = Animal::at(Kind::Deer, home + Vec3::X * 20.0);
        (deer.health, deer.id) = (0.0, 2);
        dragon.kill = Some(Kill::of(&deer));
        let lair = Lair { at: home.floor().as_ivec3(), age: 0.0 };
        let mut all = [dragon, deer];
        let mut high = 0.0f32;
        let ate = (0..(60.0 / TICK) as u32).any(|_| {
            sim.ticks += 1;
            sim.animals.looks.set(0);
            all.iter_mut().for_each(|a| a.hold_still());
            let kill = all[0].kill.expect("it still has it");
            sim.bring_home(&mut all[0], &lair, kill);
            sim.tend_kills(&mut all);
            let [dragon, deer] = &all;
            if dragon.has_in_grip(Grip::Held) {
                assert!(deer.pos.distance(dragon.pos) < 4.0, "it isn't in its claws");
                high = high.max(deer.pos.y - home.y);
            }
            assert!(deer.cut == 0.0 || dragon.is_at(home), "it eats on the way");
            deer.eaten
        });
        let [dragon, deer] = &all;
        assert!(ate && dragon.food > 0.55 && dragon.kill.is_none(), "{}", dragon.food);
        assert!(high > 1.0, "it didn't fly with it");
        assert!(deer.pos.distance(home) < 6.0, "it isn't eaten at home");
    }

    #[test]
    fn its_young_get_some() {
        let mut sim = Sim::empty(World::new(1, 2), Player::at(Vec3::ZERO));
        let mut mother = Animal::at(Kind::IceDragon, Vec3::ZERO);
        (mother.life, mother.food, mother.id) = (Life { id: 1, ..Life::aged(50.0) }, 0.9, 1);
        let mut young = Animal::at(Kind::IceDragon, Vec3::X * 5.0);
        (young.life, young.food, young.id) = (Life { age: 1.0, mother: 1, ..Life::default() }, 0.3, 2);
        let mut deer = Animal::at(Kind::Deer, Vec3::ZERO);
        (deer.health, deer.cut, deer.id) = (0.0, 0.9999, 3);
        mother.kill = Some(Kill { grip: Grip::Eaten, ..Kill::of(&deer) });
        let mut all = [mother, young, deer];
        sim.tend_kills(&mut all);
        assert!(all[2].eaten && all[0].kill.is_none());
        assert!(all[1].food > 0.35 && all[0].food == 0.9, "{}", all[1].food);
    }
}
