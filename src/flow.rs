//! How water flows, for the shader, and the flow view.

use crate::smoke;
use std::time::{Duration, Instant};
use taiga_sim::Sim;
use taiga_sim::news::{Answer, Question};
use taiga_sim::water::{FASTEST, Flowing, STEPS, Surface};

pub use taiga_sim::water::SHOWN as SIZE;
/// How often it's looked at again.
const EVERY: Duration = Duration::from_millis(100);
/// How far away what's looked at is told, in blocks.
const TOLD: f32 = 48.0;

#[derive(Default)]
pub struct Flow {
    updated: Option<Instant>,
    /// The water that may steam, if it's cold enough.
    pub warm: Vec<Surface>,
    /// What the water that was looked at does.
    looked_at: Option<Flowing>,
}

impl Flow {
    /// Ask about it again the next time, however soon that is.
    pub fn renew(&mut self) {
        self.updated = None;
    }

    /// `is_seen` is whether the flow view is on.
    pub fn ask(&mut self, sim: &Sim, is_seen: bool) -> Vec<Question> {
        let mut questions = Vec::new();
        if self.updated.is_none_or(|at| at.elapsed() >= EVERY) {
            self.updated = Some(Instant::now());
            questions.push(Question::Surfaces);
        }
        if is_seen {
            questions.extend(sim.looked_at(TOLD).map(Question::Flowing));
        }
        questions
    }

    /// Returns what to draw, if that's what it's about.
    pub fn learn(&mut self, answer: &Answer) -> Option<Vec<[u8; 4]>> {
        match answer {
            Answer::Surfaces(surfaces) => {
                self.warm = surfaces.iter().filter(|s| smoke::may_steam(s.temperature)).copied().collect();
                return Some(columns(surfaces));
            }
            Answer::Flowing(flowing) => self.looked_at = *flowing,
            _ => {}
        }
        None
    }

    /// How fast the water that's looked at goes, and how much of it.
    pub fn told(&self, sim: &Sim) -> Option<String> {
        sim.looked_at(TOLD)?;
        let flowing = self.looked_at?;
        Some(format!("{:.1} blocks/s  {:.1} blocks³/s", flowing.velocity.length(), flowing.amount))
    }
}

/// For each column, which repeat: how fast water goes along x and z, how white it is, and the y of the topmost block of
/// it, whose highest bit is next to how white it is.
fn columns(surfaces: &[Surface]) -> Vec<[u8; 4]> {
    let white = |v: f32| (v.clamp(0.0, 1.0) * STEPS).round() as u8;
    let speed = |v: f32| (v / FASTEST * STEPS).round().clamp(-STEPS, STEPS) as i32 + 128;
    let mut columns = vec![[128, 128, 0, 0]; SIZE * SIZE];
    for s in surfaces {
        let within = |v: i32| v.rem_euclid(SIZE as i32) as usize;
        let column = &mut columns[within(s.z) * SIZE + within(s.x)];
        // The one that's seen from above.
        if s.y >= y_of(*column) {
            let [low, high, ..] = s.y.to_le_bytes();
            *column = [speed(s.velocity.x) as u8, speed(s.velocity.y) as u8, white(s.white) | high << 7, low];
        }
    }
    columns
}

fn y_of(column: [u8; 4]) -> i32 {
    i32::from(column[2] >> 7) << 8 | i32::from(column[3])
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::IVec3;
    use taiga_sim::Block;
    use taiga_sim::grid::grid;

    #[test]
    fn water_is_found_at_any_height() {
        for y in [250, 300, 500] {
            let mut sim = taiga_sim::made::sim(1, 1);
            sim.collapses = false;
            let p = sim.player.pos.floor().as_ivec3().with_y(y);
            let around = grid(-1..=1, -1..=1).map(|(x, z)| IVec3::new(x, 0, z));
            around.for_each(|off| {
                [-IVec3::Y, IVec3::ZERO].iter().for_each(|&up| sim.world.set(p + off + up, Block::Stone))
            });
            sim.world.set(p, Block::Water);
            (0..40).for_each(|_| sim.tick(&taiga_sim::Input::default()));
            let found = Flow::default().learn(&sim.answer(&Question::Surfaces)).unwrap();
            let within = |v: i32| v.rem_euclid(SIZE as i32) as usize;
            assert_eq!(y_of(found[within(p.z) * SIZE + within(p.x)]), y);
        }
    }
}
