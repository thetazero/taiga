//! Throwaway, for #1835: the same heat, worked out several times side by side from the same world, each with other animals
//! left out, and how long each takes.
use super::{Heat, Warm};
use crate::{Sim, Weather, World};
use glam::IVec3;
use std::time::Instant;

pub const NAMES: [&str; 5] = ["as it is", "the same again", "no burrowers in burrows", "no burrowers at all", "no animals"];

fn counts(which: usize, w: &Warm) -> bool {
    match which {
        2 => w.who != 1 || !w.in_burrow,
        3 => w.who != 1,
        4 => w.who == 0,
        _ => true,
    }
}

#[derive(Default)]
pub struct Trial {
    all: [Heat; 5],
    /// Milliseconds of each tick since this was last emptied: of those in which rooms are looked up, and of the others.
    pub ticks: [Vec<f64>; 5],
    pub between: [Vec<f64>; 5],
    turn: usize,
    /// Of animals in burrows now: extra degrees there, and how warm it is without that.
    pub burrows: Vec<[f32; 5]>,
    pub in_burrow: usize,
}

impl Trial {
    pub(crate) fn tick(&mut self, world: &World, heads: &[IVec3], grows: &[IVec3], warm: &[Warm], weather: &Weather, dt: f32) {
        self.turn += 1;
        for i in 0..5 {
            let i = (i + self.turn) % 5;
            let warm: Vec<_> = warm.iter().copied().filter(|w| counts(i, w)).collect();
            let start = Instant::now();
            self.all[i].tick(world, heads, grows.iter().copied(), &warm, weather, dt);
            self.ticks[i].push(start.elapsed().as_secs_f64() * 1000.0);
        }
        let inside = warm.iter().filter(|w| w.who == 1 && w.in_burrow);
        self.in_burrow = inside.clone().count();
        let at = |i: usize, p: IVec3| self.all[i].heated.room_temperature(p).unwrap_or_else(|| world.unheated(weather, p));
        self.burrows = inside.map(|w| {
            // Of the ground beside it, as warm as that is without burrows.
            let sides = [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z];
            let near = (1..=3).find_map(|far| {
                let all: Vec<_> = sides.iter().filter_map(|&s| world.chunks.ground_at(w.pos + s * far)).collect();
                (!all.is_empty()).then(|| all.iter().sum::<f32>() / all.len() as f32)
            });
            let ground: Option<f32> = near;
            [at(0, w.pos), at(2, w.pos), ground.unwrap_or(f32::NAN), weather.outdoors(w.pos.as_vec3()), w.stands]
        }).collect();
    }

    pub(crate) fn go_on(&mut self, world: &World, weather: &Weather) {
        self.turn += 1;
        for i in 0..5 {
            let i = (i + self.turn) % 5;
            let start = Instant::now();
            self.all[i].go_on(world, weather);
            self.between[i].push(start.elapsed().as_secs_f64() * 1000.0);
        }
    }

    /// How many rooms and cubes each has.
    pub fn sizes(&self) -> [(usize, usize); 5] {
        [0, 1, 2, 3, 4].map(|i| (self.all[i].heated.rooms.len(), self.all[i].blocks.sections.len()))
    }

    pub fn clear(&mut self) {
        self.ticks.iter_mut().chain(&mut self.between).for_each(Vec::clear);
    }
}

/// How many milliseconds each part of all ticks took so far.
pub fn parts() -> Vec<(&'static str, f64)> {
    use crate::metrics::*;
    let all = [("weather", &WEATHER), ("streaming", &STREAMING), ("water", &WATER), ("hands", &HANDS), ("animals", &ANIMALS), ("things", &THINGS), ("moving", &MOVING)];
    all.map(|(name, part)| (name, part.get() * 1000.0)).to_vec()
}

impl Sim {
    pub fn start_trial(&mut self) {
        self.goes_on = true;
        self.around.trial = Some(Box::default());
    }
}
