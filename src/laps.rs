//! How long the parts of a frame take, for `bench` with and without a window.

use glam::Vec2;
use std::time::{Duration, Instant};
use taiga_sim::Input;

/// How fast the player turns while walking, in radians per second, so that new land keeps coming into view.
const TURN: f32 = 0.1;

/// What a frame goes to.
#[derive(Clone, Copy, PartialEq)]
pub enum Part {
    /// Taking in what the server says, and taking steps.
    Client,
    /// Sound, and all that's small.
    Rest,
    /// Catching up with the world.
    Update,
    /// Until there's a picture to draw into. With vsync, this is where a frame waits for the screen.
    Acquire,
    /// Finding out what there is to see, like animals.
    Camera,
    /// Telling the graphics card what to draw.
    Draw,
    /// Handing the picture to the screen.
    Present,
}

const NAMES: [&str; 7] = ["client", "rest", "update", "acquire", "camera", "draw", "present"];

/// How long the parts of the frame that's being made took so far.
pub struct Laps {
    last: Instant,
    pub took: [Duration; NAMES.len()],
}

impl Laps {
    pub fn start() -> Self {
        Self { last: Instant::now(), took: Default::default() }
    }

    /// Say that what was done since the last time was this.
    pub fn done(&mut self, part: Part) {
        let before = self.last;
        self.skip();
        self.took[part as usize] += self.last - before;
    }

    /// Or that it wasn't part of the frame.
    pub fn skip(&mut self) {
        self.last = Instant::now();
    }
}

#[derive(Clone, Copy)]
pub struct Frame {
    pub took: [Duration; NAMES.len()],
    pub whole: Duration,
}

impl Frame {
    /// How long the processor worked on it.
    fn busy(&self) -> Duration {
        let waits = self.took[Part::Acquire as usize] + self.took[Part::Present as usize];
        self.took.iter().sum::<Duration>() - waits
    }
}

/// What the player does, if they walk by themselves, or else stand still.
pub fn input(walks: bool) -> Input {
    let walk = if walks { Vec2::Y } else { Vec2::ZERO };
    Input { walk, jump: walks, run: walks, ..Default::default() }
}

/// And how far they turn meanwhile.
pub fn turn(walks: bool, seconds: f32) -> f32 {
    if walks { seconds * TURN } else { 0.0 }
}

pub fn ms(time: Duration) -> f32 {
    time.as_secs_f32() * 1000.0
}

/// Print how long each part took, and those of the frames that took the longest.
pub fn report(frames: &[Frame]) {
    println!("{:>8} {:>7} {:>7} {:>7} {:>7}  ms", "", "median", "95%", "99%", "most");
    for (i, name) in NAMES.iter().enumerate() {
        println!("{name:>8} {}", spread(frames.iter().map(|f| ms(f.took[i])).collect()));
    }
    println!("{:>8} {}", "busy", spread(frames.iter().map(|f| ms(f.busy())).collect()));
    println!("{:>8} {}", "whole", spread(frames.iter().map(|f| ms(f.whole)).collect()));
    let mut worst: Vec<_> = frames.iter().collect();
    worst.sort_by_key(|f| std::cmp::Reverse(f.whole));
    for f in worst.iter().take(8) {
        let parts = NAMES.iter().zip(f.took).map(|(name, took)| format!("{name} {:.1}", ms(took)));
        println!("{:.1} ms: {}", ms(f.whole), parts.collect::<Vec<_>>().join(", "));
    }
}

/// The median of some times, 95% of them, 99%, and the most.
pub fn spread(mut times: Vec<f32>) -> String {
    times.sort_by(f32::total_cmp);
    let at = |share: f32| times[((times.len() - 1) as f32 * share) as usize];
    format!("{:>7.1} {:>7.1} {:>7.1} {:>7.1}", at(0.5), at(0.95), at(0.99), at(1.0))
}
