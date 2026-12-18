//! When to look at what may be overloaded, and how it creaks and comes down.

use crate::animals::Animal;
use crate::body::Body;
use crate::chunk::{ChunkPos, HEIGHT};
use crate::food::Batch;
use crate::item::Item;
use crate::player::{self, GRAVITY};
use crate::players::PlayerId;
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
const NEXT: f32 = 0.2;
/// Those this many seconds after another are still about the same collapse.
const AFTER: f64 = 8.0;
/// Seconds between creaks.
const CREAK: f32 = 0.6;
/// Those this close together are about the same thing, in blocks.
const TOGETHER: f32 = 20.0;
/// How much what falls hurts, for each of its weight and block per second.
const HURTS: f32 = 1.0;
/// Slow enough to fall less than a block each tick.
const MAX_SPEED: f32 = 40.0;

impl World {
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
            if let Some(verdict) = self.push.finished() {
                self.judge(verdict);
            }
            if let Some(&here) = centers.first() {
                self.push.go_on(&mut self.world, here);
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
            self.last_fall = Some((creak.at, self.time));
            // With something right under it, it would only land where it was, and still be overloaded.
            let below = self.world.at(creak.at - IVec3::Y);
            if below.is_some_and(|b| b.is_solid()) {
                self.shatter(creak.at)
            } else {
                self.let_fall(creak.at)
            }
            // The rest may hold without it. It's looked at again first.
            self.creaks.retain(|c| off(c.at, creak.at).as_vec3().length() >= TOGETHER);
        }
        self.tick_falling_blocks();
    }

    /// Have what nothing holds up fall, and creak what's overloaded: each place for itself.
    fn judge(&mut self, verdict: super::push::Verdict) {
        for p in verdict.floating {
            if std::env::var("STRESS_WHAT").is_ok() {
                eprintln!("loose: {p} {:?} on {:?}", self.world.at(p), self.world.at(p - IVec3::Y));
            }
            self.let_fall(p);
        }
        for p in verdict.shattering {
            self.shatter(p);
        }
        let near = |a: IVec3, b: IVec3| off(a, b).as_vec3().length() < TOGETHER;
        // What's propped up by now, or has less on it, is safe.
        let is_there = |at: IVec3| verdict.acts.contains(&ChunkPos::of_block(at.x, at.z));
        self.creaks.retain(|c| !is_there(c.at) || verdict.breaking.iter().any(|(p, _)| near(*p, c.at)));
        // Some may have come off since that was worked out.
        let is_left = |p: IVec3| self.world.at(p).is_some_and(|b| b.bearing().is_some());
        let breaking: Vec<_> = verdict.breaking.into_iter().filter(|(p, _)| is_left(*p)).collect();
        for (p, _) in breaking {
            if let Some(creak) = self.creaks.iter_mut().find(|c| near(c.at, p)) {
                // Something else may be the worst by now.
                creak.at = p;
                continue;
            }
            let going_on = self.last_fall.is_some_and(|(at, time)| near(p, at) && self.time - time < AFTER);
            self.creaks.push(Creak { at: p, left: if going_on { NEXT } else { WARNING }, until_heard: 0.0 });
        }
    }

    /// Not one for each of many that fall together.
    fn crash(&mut self, block: Block, p: IVec3) {
        if self.noises.iter().filter(|n| matches!(n.sound, Sound::Break(_))).count() < 4 {
            self.block_noise(Sound::Break, block, p);
        }
    }

    /// It's so overloaded that nothing is left of it but items.
    fn shatter(&mut self, p: IVec3) {
        let Some(block) = self.world.at(p).filter(|b| b.bearing().is_some()) else { return };
        if block.snow().is_some() {
            self.let_fall(p);
            return;
        }
        self.crash(block, p);
        for (item, batch) in self.gather(p, block) {
            self.drop_item(item, batch, p.as_vec3() + 0.5);
        }
        self.world.drop_snow(p);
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
