//! How water flows, for the shader, and the flow view.

use std::time::{Duration, Instant};
use taiga_sim::Sim;

/// How many blocks of water around the player are seen to flow, along x and z. The shader knows this too.
pub const SIZE: usize = 256;
/// Speeds up to this are told apart, in blocks per second. The shader knows this too.
const FASTEST: f32 = 4.0;
/// How often it's looked at again.
const EVERY: Duration = Duration::from_millis(100);
/// How far away what's looked at is told, in blocks.
const TOLD: f32 = 48.0;

#[derive(Default)]
pub struct Flow {
    /// Whether the flow view is on.
    pub on: bool,
    updated: Option<Instant>,
}

impl Flow {
    /// Look at it again the next time, however soon that is.
    pub fn renew(&mut self) {
        self.updated = None;
    }

    /// For each column, which repeat: how fast water goes along x and z, how white it is, and the y of the topmost block
    /// of it. None if that was only just found.
    pub fn update(&mut self, sim: &Sim) -> Option<Vec<[u8; 4]>> {
        if self.updated.is_some_and(|at| at.elapsed() < EVERY) {
            return None;
        }
        self.updated = Some(Instant::now());
        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        let speed = |v: f32| (v / FASTEST * 127.0).round().clamp(-127.0, 127.0) as i32 + 128;
        let mut columns = vec![[128, 128, 0, 0]; SIZE * SIZE];
        for s in sim.world.surfaces() {
            let within = |v: i32| v.rem_euclid(SIZE as i32) as usize;
            let column = &mut columns[within(s.z) * SIZE + within(s.x)];
            // The one that's seen from above.
            if s.y >= i32::from(column[3]) {
                *column = [speed(s.velocity.x) as u8, speed(s.velocity.y) as u8, byte(s.white), s.y as u8];
            }
        }
        Some(columns)
    }
}

/// How fast the water that's looked at goes, and how much of it.
pub fn looked_at(sim: &Sim) -> Option<String> {
    let p = sim.looked_at(TOLD)?;
    // Snow may lie on the ice.
    let flowing = (0..3).find_map(|down| sim.world.flowing(p - glam::IVec3::Y * down))?;
    Some(format!("{:.1} blocks/s  {:.1} blocks³/s", flowing.velocity.length(), flowing.amount))
}
