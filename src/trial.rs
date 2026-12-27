//! Plays by itself in the game's own window, on a server, and tells how long everything in a frame took. It's what `bench`
//! can't tell without one: how it is with a screen, and with a world that's elsewhere. `tools/window-bench.py` sets that up.

use crate::bench::report_gpu;
use crate::gpu_times::PARTS;
use crate::laps::{self, Frame, Laps, ms};
use std::path::PathBuf;
use std::time::Instant;

pub struct Options {
    /// The server.
    pub address: String,
    pub password: Option<String>,
    /// The key of who plays there, if it isn't someone new.
    pub key: Option<PathBuf>,
    pub size: (u32, u32),
    pub walks: bool,
    pub warm_up: f32,
    pub seconds: f32,
}

pub struct Trial {
    pub options: Options,
    /// When the player got there.
    since: Option<Instant>,
    /// When the last frame began, and what it took.
    last: Option<(Instant, Frame)>,
    frames: Vec<Frame>,
    /// How big the window was, one after the other. It's up to the desktop.
    sizes: Vec<(u32, u32)>,
    gpu: Vec<[f32; PARTS.len()]>,
}

impl Trial {
    pub fn new(options: Options) -> Self {
        Self { options, since: None, last: None, frames: Vec::new(), sizes: Vec::new(), gpu: Vec::new() }
    }

    /// Count a frame in the world, that began then.
    pub fn count(&mut self, began: Instant, laps: &Laps, gpu: Vec<[f32; PARTS.len()]>, size: (u32, u32)) {
        let since = *self.since.get_or_insert(began);
        let before = self.last.replace((began, Frame { took: laps.took, whole: Default::default() }));
        if (began - since).as_secs_f32() < self.options.warm_up {
            return;
        }
        self.gpu.extend(gpu);
        if self.sizes.last() != Some(&size) {
            self.sizes.push(size);
        }
        if let Some((before, frame)) = before {
            // From its start to that of the next.
            self.frames.push(Frame { whole: began - before, ..frame });
        }
    }

    pub fn is_done(&self) -> bool {
        self.since.is_some_and(|since| since.elapsed().as_secs_f32() > self.options.warm_up + self.options.seconds)
    }

    pub fn report(&self) {
        let wholes: Vec<f32> = self.frames.iter().map(|f| ms(f.whole)).collect();
        if wholes.is_empty() {
            return println!("there were no frames");
        }
        println!(
            "{} frames, {:.1} per second",
            wholes.len(),
            1000.0 * wholes.len() as f32 / wholes.iter().sum::<f32>()
        );
        let sizes: Vec<_> = self.sizes.iter().map(|(width, height)| format!("{width}x{height}")).collect();
        println!("drawn at {}", sizes.join(", then "));
        if self.sizes != [self.options.size] {
            println!("that isn't the {}x{} asked for", self.options.size.0, self.options.size.1);
        }
        let rates: Vec<String> = each_second(&wholes).iter().map(ToString::to_string).collect();
        println!("in each second: {}", rates.join(" "));
        laps::report(&self.frames);
        report_gpu(&self.gpu);
    }
}

/// How many frames began in each whole second, by how many milliseconds each took.
fn each_second(wholes: &[f32]) -> Vec<usize> {
    let mut at = 0.0;
    let mut counts = Vec::new();
    for whole in wholes {
        at += whole;
        let second = (at / 1000.0) as usize;
        counts.resize(counts.len().max(second + 1), 0);
        counts[second] += 1;
    }
    // The last isn't over.
    counts.pop();
    counts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slow_frame_is_told_with_what_it_took_itself() {
        let ms = std::time::Duration::from_millis;
        let mut trial = Trial::new(Options {
            address: String::new(),
            password: None,
            key: None,
            size: (1, 1),
            walks: false,
            warm_up: 0.0,
            seconds: 1.0,
        });
        let start = Instant::now();
        // The second stalls.
        for (began, took) in [(0, 1), (10, 90), (110, 2), (120, 3)] {
            let mut laps = Laps::start();
            laps.took[0] = ms(took);
            trial.count(start + ms(began), &laps, Vec::new(), (1, 1));
        }
        let frames: Vec<_> = trial.frames.iter().map(|f| (f.took[0], f.whole)).collect();
        assert_eq!(frames, [(ms(1), ms(10)), (ms(90), ms(100)), (ms(2), ms(10))]);
    }

    #[test]
    fn frames_are_counted_by_the_second_they_are_in() {
        // Half a second at 20 per second, then a stall over the next whole one, then a bit more.
        let mut wholes = vec![50.0; 10];
        wholes.push(1600.0);
        wholes.extend([100.0; 10]);
        assert_eq!(each_second(&wholes), [10, 0, 9]);
    }
}
