//! What each weapon is like to fight with. A sword sweeps through all that's in front. A spear keeps others at a distance, does
//! more to whoever runs into it, and little up close. An axe is slow, and staggers whoever it hits. A knife does little, but for
//! from behind, or to those asleep.

use crate::damage::{Actor, Harm};
use crate::hands::HIT_INTERVAL;
use crate::item::Item;
use crate::metal::Tool;
use crate::senses::Who;
use crate::{Point, Sim};
use glam::Vec3;

/// How near someone is too near for a spear, in blocks, and how much of it that leaves.
const TOO_NEAR: f32 = 1.5;
const CRAMPED: f32 = 0.5;
/// How many blocks per second that someone comes at a spear make it hurt as much again.
const RUN_THROUGH: f32 = 8.0;
/// How much of it a sword does to those it goes on through, and how far they can be from where one looks, as the cosine of that:
/// a bit over 50 degrees.
const SWEEPS: f32 = 0.6;
const SWEPT: f32 = 0.6;
/// How many times as much a knife does from behind or to those asleep, and from how far behind, as the cosine of that.
const STABS: f32 = 3.0;
const BEHIND: f32 = 0.5;

/// How much a hit hurts, how far it reaches, in blocks, and how many seconds pass until the next one.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Weapon {
    pub hurts: f32,
    pub reach: f32,
    pub takes: f32,
}

/// How someone stands who is hit.
#[derive(Clone, Copy, Default)]
struct Stance {
    /// How far off they are, and how fast they come closer, in blocks per second.
    far: f32,
    comes: f32,
    /// Whether they can't see it coming.
    unaware: bool,
}

/// What one is like to hit with, or a bare hand or anything else.
pub(crate) fn of(weapon: Option<Item>) -> Weapon {
    let (hurts, reach, takes) = match weapon.and_then(Item::tool) {
        Some(Tool::Spear) => (20.0, 4.0, 0.6),
        Some(Tool::Axe) => (26.0, 3.0, 0.9),
        // 36 of copper.
        Some(Tool::Sword) => (25.0, 3.0, HIT_INTERVAL),
        Some(Tool::Knife) => (8.0, 3.0, HIT_INTERVAL),
        _ => (5.0, 3.0, HIT_INTERVAL),
    };
    Weapon { hurts: hurts * weapon.map_or(1.0, Item::sharpness), reach, takes }
}

/// How many times as much one does to someone who stands like that.
fn suits(weapon: Option<Item>, Stance { far, comes, unaware }: Stance) -> f32 {
    match weapon.and_then(Item::tool) {
        Some(Tool::Spear) => (if far < TOO_NEAR { CRAMPED } else { 1.0 }) * (1.0 + comes.max(0.0) / RUN_THROUGH),
        Some(Tool::Knife) if unaware => STABS,
        _ => 1.0,
    }
}

/// Whether someone who looks that way has whoever hits this way at their back.
fn is_behind(looks: Vec3, hits: Vec3) -> bool {
    looks.with_y(0.0).normalize_or_zero().dot(hits.with_y(0.0).normalize_or_zero()) > BEHIND
}

/// How many hits with a weapon a grown animal that's well takes.
#[cfg(test)]
pub(crate) fn hits_to_kill(kind: crate::animals::Kind, weapon: Item) -> u32 {
    (kind.health() / of(Some(weapon)).hurts).ceil() as u32
}

/// How much more it hurts with a knife in the other hand too.
fn second_hurts(knife: Item) -> f32 {
    3.0 * knife.sharpness()
}

impl Sim {
    /// What the player hits with.
    pub(crate) fn weapon(&self) -> Weapon {
        of(self.entities.me.inventory.weapon())
    }

    /// Where someone is, how fast they go, which way they look and whether they sleep.
    fn bearing(&self, who: Who) -> Option<(Point, Vec3, Vec3, bool)> {
        match who {
            Who::Animal(id) => {
                let animal = self.entities.animals.by_id(id)?;
                Some((animal.middle(), animal.velocity, animal.facing(), animal.asleep || animal.hibernating))
            }
            Who::Player(id) => {
                let someone = self.someone(id)?;
                let player = someone.player;
                Some((player.pos + Vec3::Y, player.velocity, player.look_direction(), someone.sleep.is_some()))
            }
        }
    }

    fn stance(&self, who: Who) -> Stance {
        let Some((at, velocity, looks, sleeps)) = self.bearing(who) else { return Stance::default() };
        let to = at - self.entities.me.player.eye(1.0);
        let hits = self.entities.me.player.look_direction();
        // Not how high it is.
        let far = to.with_y(0.0).length();
        Stance {
            far,
            comes: -velocity.dot(to.with_y(0.0).normalize_or_zero()),
            unaware: sleeps || is_behind(looks, hits),
        }
    }

    /// Who else a sword goes on through, after the one that it's meant for.
    fn swept(&self, victim: Who, reach: f32) -> Vec<Who> {
        let (eye, looks) = (self.entities.me.player.eye(1.0), self.entities.me.player.look_direction());
        let spared = [Who::Player(self.entities.me.id), victim];
        let mount = self.mount().map(|i| Who::Animal(self.entities.animals[i].id));
        let players = self.those_up().map(|p| Who::Player(p.id));
        let all = self.entities.living().map(|a| Who::Animal(a.id)).chain(players);
        let is_in_it = |who: &Who| {
            let Some((at, ..)) = self.bearing(*who) else { return false };
            let to = at - eye;
            to.length() < reach
                && looks.with_y(0.0).normalize_or_zero().dot(to.with_y(0.0).normalize_or_zero()) > SWEPT
                && crate::animals::is_clear(&self.world, eye, at)
        };
        all.filter(|who| !spared.contains(who) && Some(*who) != mount).filter(is_in_it).collect()
    }

    /// Hit someone.
    pub(crate) fn strike(&mut self, victim: Who) {
        let weapon = self.entities.me.inventory.weapon();
        let Weapon { mut hurts, reach, .. } = of(weapon);
        let tool = weapon.and_then(Item::tool);
        let second = self.entities.me.inventory.second_knife();
        if let Some(weapon) = weapon {
            self.wear_tool(weapon, 1);
        }
        if let Some(knife) = second {
            hurts += second_hurts(knife);
            // What's worn is the one in the main hand, if they're the same.
            self.entities.me.inventory.swap_hands();
            self.wear_tool(knife, 1);
            self.entities.me.inventory.swap_hands();
        }
        hurts *= suits(weapon, self.stance(victim));
        let also = if tool == Some(Tool::Sword) { self.swept(victim, reach) } else { Vec::new() };
        let all = std::iter::once((victim, hurts)).chain(also.into_iter().map(|who| (who, hurts * SWEEPS)));
        let (from, way) = (self.entities.me.player.pos, self.entities.me.player.look_direction());
        let actor = self.entities.me.id;
        for (who, hurts) in all {
            let harm = Harm { staggers: tool == Some(Tool::Axe), ..Harm::weapon(hurts, from, way) };
            self.turn().hurt(Actor::Player(actor), who, harm);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animals::Kind;
    use crate::dragons::{Attack, Strike};
    use crate::metal::Metal;
    use crate::{Animal, made};

    fn iron(tool: Tool) -> Item {
        Item::Tool(tool, Metal::Iron)
    }

    /// How much health each of these loses to a hit of someone who looks north, with such a weapon.
    fn hit(weapon: Item, all: Vec<Animal>) -> Vec<f32> {
        let mut sim = made::sim(1, 1);
        sim.entities.me.inventory = crate::Inventory::default();
        sim.entities.me.inventory.add(weapon, 1);
        sim.entities.me.player.look_along(Vec3::NEG_Z);
        let at = sim.entities.me.player.pos;
        sim.entities.animals = all
            .into_iter()
            .enumerate()
            .map(|(i, mut animal)| {
                animal.pos = at + animal.pos.raw();
                animal.id = i as u32 + 7;
                animal
            })
            .collect::<Vec<_>>()
            .into();
        let before: Vec<_> = sim.entities.animals.iter().map(|a| a.health).collect();
        sim.strike(Who::Animal(7));
        sim.entities.animals.iter().zip(before).map(|(a, before)| before - a.health).collect()
    }

    /// A miner this far north, and this far east, that faces the player.
    fn miner(north: f32, east: f32) -> Animal {
        let mut miner = Animal::at(Kind::Skeleton, Vec3::new(east, 0.0, -north));
        miner.yaw = crate::heading::yaw(Vec3::Z);
        miner
    }

    #[test]
    fn a_sword_sweeps_through_all_in_front_and_nothing_else_does() {
        let all = || vec![miner(2.0, 0.0), miner(1.8, 1.2), miner(-1.5, 0.0), miner(6.0, 0.0)];
        let sword = hit(iron(Tool::Sword), all());
        assert!(sword[0] > sword[1] && sword[1] > 0.0 && sword[2..] == [0.0, 0.0], "{sword:?}");
        assert_eq!(hit(iron(Tool::Spear), all())[1..], [0.0; 3]);
    }

    #[test]
    fn a_spear_is_for_those_who_come_and_not_for_up_close() {
        let hurts = |far: f32, comes: f32| {
            let mut miner = miner(far, 0.0);
            miner.velocity = Vec3::Z * comes;
            hit(iron(Tool::Spear), vec![miner])[0]
        };
        assert!(hurts(3.0, 8.0) > 1.8 * hurts(3.0, 0.0) && hurts(1.0, 0.0) < 0.6 * hurts(3.0, 0.0));
        assert_eq!(hurts(3.0, -8.0), hurts(3.0, 0.0), "nor less to those who leave");
    }

    #[test]
    fn a_knife_is_for_backs_and_for_those_asleep() {
        let hurts = |turned: bool, asleep: bool| {
            let mut miner = miner(1.5, 0.0);
            miner.asleep = asleep;
            miner.yaw += if turned { std::f32::consts::PI } else { 0.0 };
            hit(iron(Tool::Knife), vec![miner])[0]
        };
        let usual = hurts(false, false);
        for more in [hurts(true, false), hurts(false, true)] {
            assert!((more / usual - STABS).abs() < 0.01, "{more}, and {usual} from the front");
        }
    }

    #[test]
    fn an_axe_breaks_off_a_blow_that_has_yet_to_come_down_but_is_slow() {
        let strikes_on = |weapon: Item| {
            let mut miner = miner(2.0, 0.0);
            miner.attack = Some(Attack { strike: Strike::Pick, time: 0.2, way: Vec3::Z });
            let harm = Harm { staggers: weapon.tool() == Some(Tool::Axe), ..Harm::weapon(1.0, miner.pos, Vec3::Z) };
            miner.caught(&harm);
            miner.attack.is_some()
        };
        assert!(!strikes_on(iron(Tool::Axe)) && strikes_on(iron(Tool::Sword)));
        let each_second = |tool| of(Some(iron(tool))).hurts / of(Some(iron(tool))).takes;
        assert!(each_second(Tool::Axe) < 0.7 * each_second(Tool::Sword));
    }

    #[test]
    fn metal_hurts_more_than_stone_and_spears_reach_farther() {
        let [spear, sword] = [Tool::Spear, Tool::Sword].map(|tool| of(Some(Item::Tool(tool, Metal::Copper))));
        let stone = of(Some(Item::Spear));
        assert!(spear.hurts > stone.hurts && spear.reach == stone.reach && spear.reach > sword.reach + 0.5);
        assert_eq!(hits_to_kill(Kind::Beaver, Item::Spear), 1);
    }

    #[test]
    fn knives_are_bad_weapons_and_two_are_a_bit_less_bad() {
        let hurts = |item| of(item).hurts;
        let made =
            |tool: Tool, metal: Option<Metal>| metal.map_or(tool.of_stone(), |metal| Some(Item::Tool(tool, metal)));
        for metal in [None].into_iter().chain(Metal::ALL.map(Some)) {
            let knife = made(Tool::Knife, metal).expect("there's one of each");
            let (one, two) = (hurts(Some(knife)), hurts(Some(knife)) + second_hurts(knife));
            assert!(hurts(None) < one && one < two && two < 1.5 * one, "{knife:?}: {one}, {two}");
            for weapon in [Tool::Axe, Tool::Spear, Tool::Sword].into_iter().filter_map(|tool| made(tool, metal)) {
                assert!(two < hurts(Some(weapon)), "{knife:?}, {weapon:?}");
            }
        }
    }
}
