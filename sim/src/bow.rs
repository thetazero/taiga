//! The bow. Arrows that are shot fly like spears that are thrown.

use crate::food::Batch;
use crate::item::Item;
use crate::{Drop, Sim, Sound};
use glam::Vec3;

/// How fast an arrow is if the bow is drawn all the way, in blocks per second, and how much of that if it's barely drawn.
const SPEED: f32 = 48.0;
const WEAKEST: f32 = 0.4;
/// How much the fastest hurts: two kill a deer.
const DAMAGE: f32 = 25.0;

/// How much an arrow this fast hurts.
pub(crate) fn arrow_damage(velocity: Vec3) -> f32 {
    DAMAGE * (velocity.length() / SPEED).min(1.0)
}

impl Sim {
    /// Shoot with the bow that's in hand. `drawn` is how far it is, 0 to 1. `ago` is as for `throw_spear`.
    pub(crate) fn shoot(&mut self, drawn: f32, ago: u32) {
        let Some(arrow) = self.nock(drawn) else { return };
        self.wear_tool(Item::Bow, 1);
        self.make_noise(Sound::Shoot, arrow.pos);
        self.let_fly(arrow, ago);
    }

    /// Take the arrow that's about to fly.
    pub(crate) fn nock(&mut self, drawn: f32) -> Option<Drop> {
        if !self.entities.me.inventory.take(Item::Arrow, 1) {
            return None;
        }
        let (eye, way) = (self.entities.me.player.eye(1.0), self.entities.me.player.look_direction());
        let mut arrow = Drop::at(Item::Arrow, Batch { rot: 0.0, count: 1 }, eye);
        arrow.velocity = way * SPEED * (WEAKEST + (1.0 - WEAKEST) * drawn);
        arrow.points = Some(way);
        arrow.flying = true;
        arrow.thrown_by = Some(self.entities.me.id);
        Some(arrow)
    }
}
