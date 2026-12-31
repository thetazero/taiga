//! When to look at what may hang too far out, and how it creaks and comes down.

use crate::body::Body;
use crate::chunk::chunks_from;
use crate::chunk::{ChunkPos, HEIGHT};
use crate::damage::{Damage, Harm, Victim};
use crate::food::Batch;
use crate::item::Item;
use crate::player::GRAVITY;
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
const HURTS: f32 = 0.1;
/// Slow enough to fall less than a block each tick.
const MAX_SPEED: f32 = 40.0;

/// How much health a block takes from whoever it falls on.
fn hurts(block: Block, speed: f32) -> f32 {
    block.weight() * speed * HURTS
}

impl World {
    /// Whether what falls stops at what's in a cell, which may be ice around a block that wouldn't stop it.
    pub(crate) fn stops_falling(&self, p: IVec3) -> bool {
        self.at(p).is_some_and(|block| block.stops_falling() || self.is_iced_with(p, block))
    }

    /// The nearest chunk to check.
    fn next_to_check(&mut self, centers: &[ChunkPos]) -> Option<ChunkPos> {
        let next = self.disturbed.iter().min_by_key(|p| (chunks_from(centers, **p), p.x, p.z)).copied()?;
        self.disturbed.remove(&next);
        Some(next)
    }

    /// Something changed, so others may fall.
    pub(crate) fn disturb(&mut self, p: IVec3, before: Option<Block>, after: Block) {
        // Nothing hangs from a stump, and only a pot stands over a campfire.
        let holds = |b: Block| (b.reach(), b == Block::Stump, b.is_campfire());
        if holds(before.unwrap_or(Block::Air)) != holds(after) {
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
}

impl FallingBlock {
    pub(crate) fn hold_still(&mut self) {
        self.previous_pos = self.pos;
    }

    pub(crate) fn middle(&self) -> Point {
        self.pos + Vec3::splat(0.5)
    }

    /// Whether it only now hits any of someone's bodies, which have moved by this much since a tick ago, so that it hurts each
    /// once.
    fn hits(&self, bodies: &[Body], moved: Vec3) -> bool {
        let overlap =
            |pos: Point, moved: Vec3| bodies.iter().any(|b| Body { pos: b.pos + -moved, ..*b }.touches(pos, Vec3::ONE));
        overlap(self.pos, Vec3::ZERO) && !overlap(self.previous_pos, moved)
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
        let Some(whole) = self.world.at(p).filter(|b| b.holds()) else { return };
        // Gathering cones leaves the leaves that they were on.
        let cones = if whole.has_cones() { self.gather(p, whole) } else { Vec::new() };
        let block = whole.without_cones();
        self.crash(block, p);
        if let Some((layers, _)) = block.snow() {
            self.world.set(p, Block::Air);
            self.world.drop_snow(p);
            self.world.pile_below(p, i32::from(layers));
            return;
        }
        let mut snow = p;
        snow.y = self.world.door_at(p).map_or(p.y, |other| p.y.max(other.y));
        let mut gives = self.gather(p, block);
        gives.extend(cones);
        // The ice that was around it stays, with the snow on that.
        if !self.world.at(snow).is_some_and(Block::is_ice) {
            self.world.drop_snow(snow);
        }
        let pos = p.as_vec3();
        self.falling_blocks.push(FallingBlock { block, pos: pos.into(), previous_pos: pos.into(), speed: 0.0, gives });
    }

    #[cfg(test)]
    pub(crate) fn drop_block(&mut self, block: Block, p: IVec3) {
        self.world.set(p, block);
        self.let_fall(p);
    }

    pub(crate) fn tick_falling_blocks(&mut self) {
        let mut hit = Vec::new();
        // Narrower than a cell, so that what falls beside a bed misses who's in it.
        let narrow = |body: Body| Body { width: body.width.min(0.9), ..body };
        let players = self.those_up().map(|p| {
            let bodies: Vec<_> = p.bodies().map(narrow).collect();
            (Victim::Player(p.id), bodies, p.body().pos - p.was_at())
        });
        let players: Vec<_> = players.collect();
        let world = &self.world;
        for falling in &mut self.falling_blocks {
            falling.hold_still();
            falling.speed = (falling.speed + GRAVITY * TICK).min(MAX_SPEED);
            falling.pos.y -= falling.speed * TICK;
            let hurts = hurts(falling.block, falling.speed);
            let animals = self.animals.all.iter().enumerate().filter(|(_, a)| !a.is_dead());
            let animals = animals.filter(|(_, a)| falling.hits(&[a.body()], a.pos - a.previous_pos));
            let players = players.iter().filter(|(_, bodies, moved)| falling.hits(bodies, *moved));
            let those = animals.map(|(i, _)| Victim::Animal(i)).chain(players.map(|(who, ..)| *who));
            hit.extend(those.map(|who| (who, hurts, falling.middle())));
        }
        let holds = |f: &mut FallingBlock| {
            let cell = f.pos.floor().as_ivec3();
            cell.y < 0 || world.at(cell).is_none() || world.stops_falling(cell)
        };
        let landed: Vec<_> = self.falling_blocks.extract_if(.., holds).collect();
        for (who, hurts, at) in hit {
            let through = match who {
                Victim::Player(id) => self.someone(id).map_or(1.0, |p| p.inventory.lets_falling_through()),
                Victim::Animal(_) => 1.0,
            };
            self.harm(who, Harm::accident(Damage::Physical, hurts * through, CRUSHED, Some(at)));
        }
        for falling in landed {
            self.land_block(falling);
        }
    }

    /// Whatever it is, it breaks.
    fn land_block(&mut self, falling: FallingBlock) {
        let mut p = falling.pos.floor().as_ivec3();
        while p.y < HEIGHT - 1 && (p.y < 0 || self.world.stops_falling(p)) {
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

    #[test]
    fn snow_stays_on_the_ice_around_what_falls() {
        let mut sim = crate::made::sim(1, 1);
        sim.world.prepare(0, 0);
        let p = IVec3::Y * (crate::made::GROUND + 20);
        sim.world.set(p - IVec3::Y, Block::Water);
        sim.world.set(p, Block::Water);
        sim.world.set(p, Block::Slab);
        sim.world.freeze(p, Block::Ice);
        sim.world.pile(p, 3);
        assert_eq!(sim.world.snow_on(p), 3);
        sim.let_fall(p);
        assert_eq!((sim.world.at(p), sim.world.snow_on(p)), (Some(Block::Ice), 3));
    }

    #[test]
    fn leaves_with_cones_come_down_whole() {
        let mut sim = crate::made::sim(1, 1);
        let p = sim.world.prepare(0, 0).floor().as_ivec3() + IVec3::Y * 9;
        sim.world.set(p, Block::PineCones);
        sim.let_fall(p);
        assert_eq!(sim.world.at(p), Some(Block::Air));
        let falling = &sim.falling_blocks[0];
        assert_eq!(falling.block, Block::PineLeaves);
        assert!(falling.gives.iter().any(|(item, batch)| *item == crate::Item::Cone && batch.count == 1));
    }

    #[test]
    fn heavier_and_faster_blocks_hurt_more_but_a_tree_does_not_kill() {
        assert!(hurts(Block::Stone, 10.0) > hurts(Block::Planks, 10.0));
        assert!(hurts(Block::Planks, 20.0) > hurts(Block::Planks, 10.0));
        // All 8 logs of a thick tree, each as fast as after some 5 blocks.
        let tree = 8.0 * hurts(Block::SpruceLog, 15.0);
        assert!((20.0..60.0).contains(&tree), "{tree}");
    }
}
