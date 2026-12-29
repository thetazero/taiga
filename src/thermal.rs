//! Thermal vision: how warm things are, for the shader.

use crate::sight::Nearby;
use glam::IVec3;
use std::collections::HashSet;
use taiga_sim::chunk::{HEIGHT, SIZE};
use taiga_sim::news::{Answer, Question};
use taiga_sim::torus::near;
use taiga_sim::{Block, SIDES, Sim};

/// How many sections around the player it sees, along each axis. Past them, things are as cold as outdoors.
pub const SECTIONS: i32 = 8;
/// How many sections it asks about again at a time.
const AT_A_TIME: usize = 4;
/// And how many for the first time, at most.
const NEW_AT_A_TIME: usize = 40;

/// How warm animals look, and the player's mittens, of 255.
pub const BODY: u8 = 255;
pub const MITTEN: u8 = 100;

/// How warm fire looks, at least. The colors end there.
pub const FIRE: f32 = 60.0;

/// How far away the temperature of what's looked at is told, in blocks. The texture reaches this far on every side.
const TOLD: f32 = ((SECTIONS / 2 - 1) * SIZE) as f32;

pub struct Thermal {
    /// The section that the player is in.
    pub center: IVec3,
    pub nearby: Nearby<IVec3>,
    /// Which is next to be looked at again.
    next: usize,
    /// How warm the block that was looked at is.
    looked_at: Option<f32>,
}

impl Thermal {
    /// How often it has to catch up to see everything.
    pub const UPDATES: i32 = SECTIONS.pow(3) / NEW_AT_A_TIME as i32 + 1;

    pub fn new(device: &wgpu::Device) -> Self {
        let (parts, cells) = (IVec3::splat(SECTIONS), IVec3::splat(SIZE));
        let nearby = Nearby::new(device, parts, cells, wgpu::TextureFormat::Rgba8Unorm);
        Self { center: IVec3::ZERO, nearby, next: 0, looked_at: None }
    }

    /// While it's off. It's all out of date when it's next turned on.
    pub fn forget(&mut self, queue: &wgpu::Queue) {
        self.nearby.keep(queue, |_| false);
        self.looked_at = None;
    }

    /// Returns what to ask to catch up with the simulation.
    pub fn ask(&mut self, queue: &wgpu::Queue, sim: &Sim) -> Vec<Question> {
        // Counted on from where it was, so that what's held is still next to it across the seam of the world.
        let here = near(sim.player.pos.floor().as_ivec3(), self.center * SIZE);
        self.center = here.div_euclid(IVec3::splat(SIZE));
        let is_loaded = |s: &IVec3| {
            (0..HEIGHT / SIZE).contains(&s.y) && sim.world.chunk(taiga_sim::ChunkPos::new(s.x, s.z)).is_some()
        };
        let across = || -SECTIONS / 2..SECTIONS / 2;
        let cube = across().flat_map(|x| across().flat_map(move |y| across().map(move |z| IVec3::new(x, y, z))));
        let mut near: Vec<_> = cube.map(|d| self.center + d).filter(is_loaded).collect();
        // The nearest first.
        near.sort_by_key(|s| ((s - self.center).length_squared(), s.to_array()));
        let wanted: HashSet<_> = near.iter().copied().collect();
        self.nearby.keep(queue, |s| wanted.contains(s));
        let is_turn = |i: &usize| (i + near.len() - self.next % near.len()) % near.len() < AT_A_TIME;
        let turns = near.iter().enumerate().filter(|(i, _)| is_turn(i)).map(|(_, s)| *s);
        let new = near.iter().copied().filter(|s| !self.nearby.has(*s)).take(NEW_AT_A_TIME);
        let sections: HashSet<_> = turns.chain(new).collect();
        self.next = (self.next + AT_A_TIME) % near.len().max(1);
        let looked_at = told_of(sim).map(|(p, _)| Question::Temperature(p));
        sections.into_iter().map(Question::Warmth).chain(looked_at).collect()
    }

    pub fn learn(&mut self, queue: &wgpu::Queue, answer: &Answer) {
        match answer {
            Answer::Warmth(s, Some(cells)) => {
                let cells: Vec<_> = cells.iter().copied().map(texel).collect();
                self.nearby.put(queue, *s, bytemuck::cast_slice(&cells));
            }
            Answer::Temperature(temperature) => self.looked_at = Some(*temperature),
            _ => {}
        }
    }

    /// How warm the block that's looked at is, or the fire behind bellows.
    pub fn told(&self, sim: &Sim) -> Option<String> {
        let (_, is_behind) = told_of(sim)?;
        // Until there's an answer, that's still of what was looked at before.
        let temperature = self.looked_at?;
        // A whole number, so that it's never -0.
        let temperature = format!("{}°C", temperature.round() as i32);
        Some(if is_behind { format!("Fire: {temperature}") } else { temperature })
    }
}

/// The cell whose temperature is told, and whether that's of a fire behind bellows that are looked at: a forge is closed while
/// it's pumped, so there's no other way to see how hot it gets.
fn told_of(sim: &Sim) -> Option<(IVec3, bool)> {
    let p = sim.looked_at(TOLD)?;
    let fire = |p: &IVec3| sim.world.at(*p).map_or(0.0, Block::fire);
    let blown_on = SIDES.map(|side| p + side).into_iter().filter(|p| fire(p) > 0.0);
    let behind =
        blown_on.max_by(|a, b| fire(a).total_cmp(&fire(b))).filter(|_| sim.world.at(p) == Some(Block::Bellows));
    Some(behind.map_or((p, false), |fire| (fire, true)))
}

/// The temperature in two bytes, in steps of 1/256 of a degree from -128, then whether there is one.
fn texel(temperature: Option<f32>) -> [u8; 4] {
    let Some(temperature) = temperature else { return [0; 4] };
    let [high, low] = (((temperature + 128.0) * 256.0) as u16).to_be_bytes();
    [high, low, 0, 255]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temperatures_survive_packing() {
        for temperature in [-40.0, -0.5, 0.0, 23.75] {
            let [high, low, ..] = texel(Some(temperature));
            let unpacked = f32::from(u16::from_be_bytes([high, low])) / 256.0 - 128.0;
            assert!((unpacked - temperature).abs() < 0.01);
        }
    }
}
