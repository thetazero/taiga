//! Skeleton warriors: undead, that lie in dungeons as heaps of bones. One rises when anything alive gets near enough to be
//! heard, and goes for it with its sword, out of the dungeon too. Once it has lost everyone, it falls apart where it stands,
//! and waits for the next. Once it's killed, its heap is gone for good.
//!
//! They don't eat, sleep, or have young, and leave alone what doesn't live either.

use crate::animals::{Animal, Kind, Quarry};
use crate::chunk::{Chunk, ChunkPos};
use crate::dragons::{Attack, Strike};
use crate::paths::Aim;
use crate::senses::Creature;
use crate::{Block, Material, Point, Sim, Sound, TICK, World};
use glam::{IVec3, Vec3};

pub(crate) const KILLED_BY_SKELETON: &str = "A skeleton warrior killed you.";

pub const TALL: f32 = 1.8;
pub(crate) const SIZE: (f32, f32) = (0.6, TALL);
/// Blocks per second. The player walks at 4.5, and runs at 7.
pub(crate) const SPEED: f32 = 5.0;
/// How much health its sword takes, how far that reaches a player from its middle, in blocks, and how many seconds pass until
/// it strikes again.
pub(crate) const SWORD: f32 = 18.0;
pub(crate) const REACH: f32 = 1.5;
const STRIKES: f32 = 1.1;
/// How far off a heap of bones hears someone, of how far they're heard. So those who sneak by don't wake it.
const HEARS: f32 = 0.8;
/// How far it can be from whom it's after, in blocks.
const FOLLOWS: f32 = 32.0;
/// How many seconds it takes to rise, and for how many it waits for someone to come back.
const RISES: f32 = 1.2;
const WAITS: f32 = 8.0;

/// Whether someone who makes this much noise, in blocks, wakes a heap that's this far off.
fn wakes(distance: f32, noise: f32) -> bool {
    distance < noise * HEARS
}

impl Kind {
    /// Whether it's alive, unlike the undead and what's only snow.
    pub(crate) fn lives(self) -> bool {
        !matches!(self, Kind::Skeleton | Kind::FrostWalker)
    }
}

impl Animal {
    /// Whether skeletons go for it: not what's out of their reach, in a burrow, in the water or in the air.
    pub(crate) fn is_hunted_by_undead(&self) -> bool {
        self.kind.lives() && !self.is_dead() && !self.is_underground() && !self.kind.swims() && self.airborne <= 0.0
    }

    /// One that's about to rise from a heap of bones.
    fn from_bones(p: IVec3) -> Self {
        let pos = Point::from(p.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
        let mut skeleton = Self::at(Kind::Skeleton, pos);
        (skeleton.stands, skeleton.until_turn) = (0.0, WAITS);
        skeleton
    }
}

impl World {
    pub(crate) fn change_bones(&mut self, p: IVec3, before: Block, after: Block) {
        if after == Block::BoneHeap {
            self.bones.insert(p);
        } else if before == Block::BoneHeap {
            self.bones.remove(&p);
        }
    }

    pub(crate) fn find_bones(&mut self, pos: ChunkPos, chunk: &Chunk) {
        let bones = chunk.filled().filter(|(_, block)| *block == Block::BoneHeap);
        self.bones.extend(bones.map(|(i, _)| Chunk::cell(pos, i)));
    }
}

impl Sim {
    /// Have those rise that hear someone.
    pub(crate) fn wake_bones(&mut self, players: &[Creature]) {
        if self.world.bones.is_empty() {
            return;
        }
        let animals = self.animals.all.iter().enumerate().filter(|(_, a)| a.is_hunted_by_undead());
        let living: Vec<_> = players.iter().copied().chain(animals.map(|(i, a)| Creature::animal(i, a))).collect();
        let hears = |p: &IVec3| {
            let at = Point::from(p.as_vec3() + 0.5);
            living.iter().any(|c| wakes(c.pos.distance(at), c.noise))
        };
        let mut woken: Vec<_> = self.world.bones.iter().copied().filter(hears).collect();
        woken.sort_unstable_by_key(|p| p.to_array());
        woken.into_iter().for_each(|p| self.raise(p));
    }

    /// Have a warrior rise from its bones.
    pub(crate) fn raise(&mut self, p: IVec3) {
        self.world.set(p, Block::Air);
        let skeleton = Animal::from_bones(p);
        self.make_noise(Sound::Creak(Material::Stone), skeleton.middle());
        self.animals.all.push(skeleton);
    }

    /// What it does in a tick. Returns which animal it struck, if it did.
    pub(crate) fn tick_skeleton(
        &mut self,
        skeleton: &mut Animal,
        players: &[Creature],
        living: &[Creature],
    ) -> Option<usize> {
        skeleton.stands = (skeleton.stands + TALL * TICK / RISES).min(TALL);
        skeleton.fear -= TICK;
        let goes_on = |a: Attack| Attack { time: a.time + TICK, ..a };
        skeleton.attack = skeleton.attack.map(goes_on).filter(|a| a.time < a.strike.times().0);
        let foe = if skeleton.stands < TALL {
            None
        } else {
            skeleton.picks(players.iter().chain(living), FOLLOWS, |_| true).copied()
        };
        let Some(foe) = foe else {
            skeleton.step(&self.world, Vec3::ZERO, false);
            skeleton.until_turn -= TICK;
            if skeleton.until_turn <= 0.0 {
                self.fall_apart(skeleton);
            }
            return None;
        };
        skeleton.until_turn = WAITS;
        let was = skeleton.fear;
        let quarry = Quarry::noticed(skeleton, &foe, Aim::Foe);
        let struck = self.go_for(skeleton, quarry, None, &[]);
        if skeleton.fear > was {
            skeleton.fear = STRIKES;
            let way = (foe.pos - skeleton.pos).normalize_or_zero();
            skeleton.attack = Some(Attack { strike: Strike::Sword, time: 0.0, way });
        }
        struck
    }

    /// Become a heap of bones again, if there's room for one. If not, it stands there, and tries again later.
    fn fall_apart(&mut self, skeleton: &mut Animal) {
        let p = (skeleton.pos + Vec3::Y * 0.1).floor().as_ivec3();
        let has_floor = self.world.at(p - IVec3::Y).is_some_and(Block::is_level);
        skeleton.until_turn = WAITS;
        if has_floor && self.world.at(p) == Some(Block::Air) {
            self.world.set(p, Block::BoneHeap);
            self.make_noise(Sound::Creak(Material::Stone), skeleton.middle());
            skeleton.fell_apart = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animals::hits_to_kill;
    use crate::body::cells_between;
    use crate::metal::{Metal, Tool};
    use crate::senses::{RUN_NOISE, WALK_NOISE};
    use crate::{Input, Item, made};

    #[test]
    fn who_walks_by_wakes_them_and_who_sneaks_does_not() {
        assert!(wakes(6.0, WALK_NOISE) && wakes(10.0, RUN_NOISE) && !wakes(4.0, WALK_NOISE * 0.5));
        assert!(!wakes(16.0, RUN_NOISE), "not those in the next room");
    }

    #[test]
    fn one_is_a_fair_fight_with_copper() {
        let hits = |metal| hits_to_kill(Kind::Skeleton, Item::Tool(Tool::Sword, metal));
        assert!((2..=8).contains(&hits(Metal::Copper)) && hits(Metal::Iron) <= hits(Metal::Copper));
        assert!((4..=8).contains(&((100.0 / SWORD).ceil() as u32)), "it takes a few blows to kill someone");
    }

    /// A closed room of stone, with a heap of bones in its middle.
    fn crypt() -> (Sim, IVec3) {
        let mut sim = made::sim(1, 3);
        sim.animals.spawning = false;
        (sim.collapses, sim.flows) = (false, false);
        made::settle(&mut sim);
        let middle = sim.player.pos.floor().as_ivec3().with_y(20);
        for p in cells_between(middle - 8, middle + 8) {
            let off = p - middle;
            let is_open = off.x.abs() <= 6 && off.z.abs() <= 6 && (0..4).contains(&off.y);
            sim.world.set(p, if is_open { Block::Air } else { Block::Stone });
        }
        sim.world.set(middle, Block::BoneHeap);
        sim.player.pos = Point::from(middle.as_vec3() + Vec3::Y * 60.0);
        (sim, middle)
    }

    fn wait(sim: &mut Sim, seconds: f32, until: impl Fn(&Sim) -> bool) -> bool {
        (0..(seconds / TICK) as u32).any(|_| {
            (sim.vitals.food, sim.vitals.warmth) = (100.0, 100.0);
            sim.player.velocity = Vec3::ZERO;
            sim.tick(&Input::default());
            until(sim)
        })
    }

    fn skeletons(sim: &Sim) -> usize {
        sim.animals.living().filter(|a| a.kind == Kind::Skeleton).count()
    }

    #[test]
    fn one_rises_kills_what_lives_and_lies_down_again() {
        let (mut sim, middle) = crypt();
        let hare = Animal::at(Kind::Hare, middle.as_vec3() + Vec3::new(3.5, 0.0, 0.5));
        sim.animals.all = vec![hare];
        assert!(wait(&mut sim, 2.0, |sim| skeletons(sim) == 1), "it hears the hare");
        assert_eq!(sim.world.at(middle), Some(Block::Air));
        assert!(wait(&mut sim, 20.0, |sim| !sim.animals.living().any(|a| a.kind == Kind::Hare)), "it kills it");
        assert!(wait(&mut sim, 2.0 * WAITS, |sim| skeletons(sim) == 0 && sim.world.bones.len() == 1));
    }

    #[test]
    fn once_killed_it_stays_dead() {
        let (mut sim, middle) = crypt();
        sim.raise(middle);
        sim.animals.all[0].health = 0.0;
        assert!(!wait(&mut sim, 12.0, |sim| skeletons(sim) > 0) && sim.world.bones.is_empty());
        let bones = sim.animals.all.first().map(|a| a.gives().into_iter().any(|g| g.0 == Item::Bone && g.1 > 0));
        assert_ne!(bones, Some(false));
    }

    #[test]
    fn an_old_chest_becomes_one_of_stone_with_loot_in_it_only_once() {
        let (mut sim, middle) = crypt();
        let p = middle + IVec3::X * 2;
        sim.world.set(p, Block::OldChest);
        sim.unseal(p);
        assert_eq!(sim.world.at(p), Some(Block::StoneChest));
        assert!(sim.chests[&p].items.count(Item::WeakPotion) > 0);
        sim.chests.remove(&p);
        sim.unseal(p);
        assert!(!sim.chests.contains_key(&p));
    }

    #[test]
    fn it_strikes_players_too() {
        let (mut sim, middle) = crypt();
        sim.player.pos = Point::from(middle.as_vec3() + Vec3::new(3.5, 0.01, 0.5));
        assert!(wait(&mut sim, 10.0, |sim| sim.vitals.health < 95.0));
    }
}
