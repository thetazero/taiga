//! When to look at what may hang too far out, and how it creaks and comes down.

use crate::animals::Animal;
use crate::body::Body;
use crate::chunk::{ChunkPos, HEIGHT};
use crate::damage::Damage;
use crate::food::Batch;
use crate::item::Item;
use crate::player::{self, GRAVITY};
use crate::players::{PlayerId, chunks_from};
use crate::torus::off;
use crate::vitals::CRUSHED;
use crate::{Block, Point, Sim, Sound, TICK, World};
use glam::{IVec3, Vec3};
use serde::{Deserialize, Serialize};
/// Ticks between looking at places where something changed.
const CHECK_TICKS: u32 = 6;
/// Seconds that something creaks before it all falls.
const WARNING: f32 = 1.5;
/// Seconds between creaks.
const CREAK: f32 = 0.6;
/// Those this close together are about the same thing, in blocks.
const TOGETHER: f32 = 20.0;
/// How much what falls hurts, for each of its weight and block per second.
const HURTS: f32 = 1.0;
/// Slow enough to fall less than a block each tick.
const MAX_SPEED: f32 = 40.0;

impl Block {
    /// Whether it stops what falls. Only snow doesn't, unless it's been made into a block to build with.
    fn stops_falling(self) -> bool {
        self.is_solid() && self != Block::Snow
    }
}

impl World {
    /// The nearest chunk to check.
    fn next_to_check(&mut self, centers: &[ChunkPos]) -> Option<ChunkPos> {
        let next = self.disturbed.iter().min_by_key(|p| (chunks_from(centers, **p), p.x, p.z)).copied()?;
        self.disturbed.remove(&next);
        Some(next)
    }

    /// Something changed, so others may fall.
    pub(crate) fn disturb(&mut self, p: IVec3, before: Option<Block>, after: Block) {
        let is_stump = |b: Block| b == Block::Stump;
        if before.and_then(Block::reach) != after.reach() || before.is_some_and(is_stump) != is_stump(after) {
            self.disturbed.insert(ChunkPos::of_block(p.x, p.z));
        }
    }
}

/// Something creaks, as it's too far from what holds it.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Creak {
    /// The first of what will fall.
    pub at: IVec3,
    /// Seconds until it does.
    left: f32,
    until_heard: f32,
}

/// A block that's coming down.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct FallingBlock {
    pub block: Block,
    /// Its lowest corner.
    pub pos: Point,
    /// Where it was a tick ago, for drawing in between.
    pub previous_pos: Point,
    speed: f32,
    /// What it breaks into.
    pub(crate) gives: Vec<(Item, Batch)>,
    /// Each only once.
    has_hurt: Vec<PlayerId>,
}

impl FallingBlock {
    pub(crate) fn hold_still(&mut self) {
        self.previous_pos = self.pos;
    }

    pub(crate) fn middle(&self) -> Point {
        self.pos + Vec3::splat(0.5)
    }

    /// Whether it only now hits an animal, so that it hurts each once.
    fn hits(&self, animal: &Animal) -> bool {
        let overlap = |pos: Point, body: Body| body.touches(pos, Vec3::ONE);
        let before = Body { pos: animal.previous_pos, ..animal.body() };
        // Beavers know how to stay clear of a tree that comes down.
        let dodges = animal.kind.has_lodge() && (self.block.is_log() || self.block.is_leaves());
        !dodges && !animal.is_dead() && overlap(self.pos, animal.body()) && !overlap(self.previous_pos, before)
    }

    fn touches(&self, player: &player::Player) -> bool {
        let half = player::WIDTH / 2.0;
        let to = player.pos - self.pos;
        let beside = |v: f32| (-half..1.0 + half).contains(&v);
        beside(to.x) && beside(to.z) && (-player.body().height..1.0).contains(&to.y)
    }
}

impl Sim {
    pub(crate) fn tick_structures(&mut self) {
        if !self.collapses {
            return;
        }
        if self.ticks.is_multiple_of(CHECK_TICKS) {
            let centers = self.centers();
            if let Some(pos) = self.world.next_to_check(&centers)
                && self.world.chunk(pos).is_some()
            {
                self.check(pos);
            }
        }
        let mut heard = Vec::new();
        for creak in &mut self.creaks {
            creak.left -= TICK;
            creak.until_heard -= TICK;
            if creak.until_heard <= 0.0 {
                creak.until_heard = CREAK;
                heard.push(creak.at);
            }
        }
        for at in heard {
            let block = self.world.at(at).unwrap_or_default();
            self.block_noise(Sound::Creak, block, at);
        }
        for creak in self.creaks.extract_if(.., |c| c.left <= 0.0).collect::<Vec<_>>() {
            // It may have been propped up.
            let failing = self.world.failing(ChunkPos::of_block(creak.at.x, creak.at.z));
            for p in failing.floating.into_iter().chain(failing.too_far) {
                self.let_fall(p);
            }
            self.world.disturbed.insert(ChunkPos::of_block(creak.at.x, creak.at.z));
        }
        self.tick_falling_blocks();
    }

    /// Have what nothing holds up fall in and around a chunk, and creak what's too far from what does.
    fn check(&mut self, pos: ChunkPos) {
        let failing = self.world.failing(pos);
        for p in failing.floating {
            self.let_fall(p);
        }
        let Some(&at) = failing.too_far.first() else { return };
        let near = |p: IVec3| off(p, at).as_vec3().length() < TOGETHER;
        if !self.creaks.iter().any(|c| near(c.at)) {
            self.creaks.push(Creak { at, left: WARNING, until_heard: 0.0 });
        }
    }

    /// Not one for each of many that fall together.
    fn crash(&mut self, block: Block, p: IVec3) {
        if self.noises.iter().filter(|n| matches!(n.sound, Sound::Break(_))).count() < 4 {
            self.block_noise(Sound::Break, block, p);
        }
    }

    fn let_fall(&mut self, p: IVec3) {
        let Some(block) = self.world.at(p).filter(|b| b.holds()) else { return };
        self.crash(block, p);
        if let Some((layers, _)) = block.snow() {
            self.world.set(p, Block::Air);
            self.world.drop_snow(p);
            self.world.pile_below(p, i32::from(layers));
            return;
        }
        let mut snow = p;
        snow.y = self.world.door_at(p).map_or(p.y, |other| p.y.max(other.y));
        let gives = self.gather(p, block);
        self.world.drop_snow(snow);
        let pos = p.as_vec3();
        self.falling_blocks.push(FallingBlock {
            block,
            pos: pos.into(),
            previous_pos: pos.into(),
            speed: 0.0,
            gives,
            has_hurt: Vec::new(),
        });
    }

    fn tick_falling_blocks(&mut self) {
        let mut hit = Vec::new();
        let mut hit_players = Vec::new();
        let players: Vec<_> = self.those_up().map(|p| (p.id, p.player.clone())).collect();
        let world = &self.world;
        for falling in &mut self.falling_blocks {
            falling.hold_still();
            falling.speed = (falling.speed + GRAVITY * TICK).min(MAX_SPEED);
            falling.pos.y -= falling.speed * TICK;
            let hurts = falling.block.weight() * falling.speed * HURTS;
            let animals = self.animals.all.iter().enumerate().filter(|(_, a)| falling.hits(a));
            hit.extend(animals.map(|(i, _)| (i, hurts, falling.middle())));
            for (id, player) in &players {
                if falling.touches(player) && !falling.has_hurt.contains(id) {
                    falling.has_hurt.push(*id);
                    hit_players.push((*id, hurts));
                }
            }
        }
        let holds = |f: &mut FallingBlock| {
            let cell = f.pos.floor().as_ivec3();
            cell.y < 0 || world.at(cell).is_none_or(Block::stops_falling)
        };
        let landed: Vec<_> = self.falling_blocks.extract_if(.., holds).collect();
        for (i, hurts, at) in hit {
            // Others may have killed it.
            if !self.animals.all[i].is_dead() {
                // That's no one's fault.
                self.hurt(i, hurts, Vec3::ZERO, None, at);
            }
        }
        for (id, hurts) in hit_players {
            self.as_player(id, |sim| sim.damage_player(Damage::Physical, hurts, CRUSHED));
        }
        for falling in landed {
            self.land_block(falling);
        }
    }

    /// Whatever it is, it breaks.
    fn land_block(&mut self, falling: FallingBlock) {
        let mut p = falling.pos.floor().as_ivec3();
        while p.y < HEIGHT - 1 && (p.y < 0 || self.world.at(p).is_some_and(Block::stops_falling)) {
            p.y += 1;
        }
        self.crash(falling.block, p);
        for (item, batch) in falling.gives {
            self.drop_item(item, batch, p.as_vec3() + 0.5);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animals::Kind;

    #[test]
    fn a_tree_that_comes_down_hurts_all_but_beavers() {
        let falls = |block| FallingBlock {
            block,
            pos: Vec3::Y.into(),
            previous_pos: (Vec3::Y * 9.0).into(),
            speed: 1.0,
            gives: Vec::new(),
            has_hurt: Vec::new(),
        };
        let at = |kind| Animal::at(kind, Point::from(Vec3::Y + 0.5));
        assert!(falls(Block::BirchLog).hits(&at(Kind::Wolf)) && falls(Block::Stone).hits(&at(Kind::Beaver)));
        assert!(!falls(Block::BirchLog).hits(&at(Kind::Beaver)));
    }
}
