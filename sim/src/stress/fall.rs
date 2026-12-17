//! When to look at what may be overloaded, and how it creaks and comes down.

use crate::animals::Animal;
use crate::body::Body;
use crate::chunk::{ChunkPos, HEIGHT};
use crate::food::Batch;
use crate::hash::HashSet;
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
/// And between weighing what presses on blocks.
const WEIGH_TICKS: u32 = 5 * CHECK_TICKS;
/// Seconds that something creaks before it falls: the first block, and those after it.
const WARNING: f32 = 3.0;
const NEXT: f32 = 1.0;
/// Seconds between creaks.
const CREAK: f32 = 0.6;
/// Those this close together are about the same thing, in blocks.
const TOGETHER: f32 = 20.0;
/// How much what falls hurts, for each of its weight and block per second.
const HURTS: f32 = 1.0;
/// Slow enough to fall less than a block each tick.
const MAX_SPEED: f32 = 40.0;

impl World {
    /// The nearest chunk to check. What was built and what moved take turns, so that neither waits for all of the other.
    fn next_to_check(&mut self, centers: &[ChunkPos], turn: u32) -> Option<ChunkPos> {
        let nearest = |of: &HashSet<ChunkPos>| of.iter().min_by_key(|p| (chunks_from(centers, **p), p.x, p.z)).copied();
        let [built, moved] = [&self.disturbed, &self.shifted].map(nearest);
        let next = if turn.is_multiple_of(2) { built.or(moved) } else { moved.or(built) }?;
        self.disturbed.remove(&next);
        self.shifted.remove(&next);
        Some(next)
    }

    /// Something changed, so others may fall.
    pub(crate) fn disturb(&mut self, p: IVec3, before: Option<Block>, after: Block) {
        let is_stump = |b: Block| b == Block::Stump;
        if before.and_then(Block::bearing) != after.bearing() || before.is_some_and(is_stump) != is_stump(after) {
            self.disturbed.insert(ChunkPos::of_block(p.x, p.z));
        }
    }
}

/// Something creaks, as it's overloaded.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Creak {
    /// What will break off.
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
    /// What it gives if it doesn't stay a block.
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
        !animal.is_dead() && overlap(self.pos, animal.body()) && !overlap(self.previous_pos, before)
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
            if self.ticks.is_multiple_of(WEIGH_TICKS) {
                self.weigh(self.loads());
            }
            let centers = self.centers();
            if let Some(pos) = self.world.next_to_check(&centers, self.ticks / CHECK_TICKS)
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
            if let Some(next) = failing.next {
                self.last_fall = Some((next, self.time));
            }
            for p in failing.floating.into_iter().chain(failing.next) {
                self.let_fall(p);
            }
            self.world.disturbed.insert(ChunkPos::of_block(creak.at.x, creak.at.z));
        }
        self.tick_falling_blocks();
    }

    /// Have what nothing holds up fall in and around a chunk, and creak what's overloaded.
    fn check(&mut self, pos: ChunkPos) {
        let failing = self.world.failing(pos);
        for p in failing.floating {
            self.let_fall(p);
        }
        let Some(next) = failing.next else { return };
        let near = |p: IVec3| off(p, next).as_vec3().length() < TOGETHER;
        if !self.creaks.iter().any(|c| near(c.at)) {
            let going_on = self.last_fall.is_some_and(|(p, time)| near(p) && self.time - time < f64::from(2.0 * NEXT));
            let left = if going_on { NEXT } else { WARNING };
            self.creaks.push(Creak { at: next, left, until_heard: 0.0 });
        }
    }

    /// Not one for each of many that fall together.
    fn crash(&mut self, block: Block, p: IVec3) {
        if self.noises.iter().filter(|n| matches!(n.sound, Sound::Break(_))).count() < 4 {
            self.block_noise(Sound::Break, block, p);
        }
    }

    fn let_fall(&mut self, p: IVec3) {
        let Some(block) = self.world.at(p).filter(|b| b.bearing().is_some()) else { return };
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
        let mut landed = Vec::new();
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
        // The lowest first, so that they pile up.
        landed.extend(self.falling_blocks.extract_if(.., holds));
        landed.sort_by(|a: &FallingBlock, b| a.pos.y.total_cmp(&b.pos.y));
        for (i, hurts, at) in hit {
            // Others may have killed it.
            if !self.animals.all[i].is_dead() {
                // That's no one's fault.
                self.hurt(i, hurts, Vec3::ZERO, None, at);
            }
        }
        for (id, hurts) in hit_players {
            self.as_player(id, |sim| sim.hit_player(hurts, CRUSHED));
        }
        for falling in landed {
            self.land_block(falling);
        }
    }

    fn land_block(&mut self, falling: FallingBlock) {
        let mut p = falling.pos.floor().as_ivec3();
        // Out of others that just landed.
        let bears = |b: Block| b.bearing().is_some() && b != Block::Snow;
        while p.y < HEIGHT - 1 && (p.y < 0 || self.world.at(p).is_some_and(bears)) {
            p.y += 1;
        }
        let gives_way = |b: Block| b.can_be_crushed() || b.is_water() || b == Block::Snow;
        let room = self.world.at(p).is_some_and(gives_way);
        self.crash(falling.block, p);
        match falling.block.rubble().filter(|&b| room && !self.is_occupied(p, b)) {
            Some(rubble) => {
                self.world.set(p, rubble);
                self.chill(p);
            }
            None => {
                let at = p.as_vec3() + 0.5;
                for (item, batch) in falling.gives {
                    self.drop_item(item, batch, at);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made;

    #[test]
    fn what_is_built_and_what_moves_take_turns() {
        let mut world = made::world(1, 2);
        let [near, far, other] = [0, 1, 2].map(|x| ChunkPos::new(x, 0));
        world.disturbed = HashSet::from_iter([near, far]);
        world.shifted = HashSet::from_iter([near, other]);
        let order: Vec<_> = (0..4).map(|turn| world.next_to_check(&[near], turn)).collect();
        assert_eq!(order, [Some(near), Some(other), Some(far), None]);
    }
}
