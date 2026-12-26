//! What comes back from the walls around whoever listens.

use crate::sounds::{Filter, RATE};

/// How far sound gets in a second, in blocks.
const SPEED: f32 = 340.0;
/// What comes back this soon, in seconds, is heard as one with the sound itself, and only what's later as an echo.
const EARLY: f32 = 0.08;
/// How long the ways are that sounds go around in, in samples. They have no common divisor, so that they don't add up to a tone.
const DELAYS: [usize; 8] = [1427, 1663, 1933, 2179, 2437, 2707, 2999, 3259];
/// These scatter it first, for each ear.
const SCATTER: [[usize; 2]; 2] = [[225, 556], [241, 579]];
/// What's low and what's high, as far as walls go.
pub const HIGH: f32 = 900.0;

/// Keeps what it gets for a while.
struct Line {
    kept: Vec<f32>,
    at: usize,
}

impl Line {
    fn new(rate: f32, delay: usize) -> Self {
        Self { kept: vec![0.0; (delay as f32 * rate / RATE) as usize], at: 0 }
    }

    /// What it got a while ago.
    fn late(&self) -> f32 {
        self.kept[self.at]
    }

    fn put(&mut self, x: f32) {
        // It would take long to add up numbers that are nearly nothing.
        self.kept[self.at] = if x.abs() < 1e-15 { 0.0 } else { x };
        self.at = (self.at + 1) % self.kept.len();
    }
}

/// How much of a sound comes back late, 0 to 1, as energy, if it goes on for so many blocks: see `Hearing::echo`.
fn late(blocks: f32) -> f32 {
    (-EARLY * SPEED / blocks.max(0.1)).exp()
}

pub struct Echo {
    rate: f32,
    lines: [Line; 8],
    scatter: [[Line; 2]; 2],
    split: [Filter; 8],
    /// How long sounds go on, low and high ones, in blocks. It follows what it's told.
    blocks: [f32; 2],
}

impl Echo {
    pub fn new(rate: f32) -> Self {
        Self {
            rate,
            lines: DELAYS.map(|n| Line::new(rate, n)),
            scatter: SCATTER.map(|both| both.map(|n| Line::new(rate, n))),
            split: [Filter::new(rate, HIGH, 0.7); 8],
            blocks: [0.0; 2],
        }
    }

    /// Add to a block of frames what comes back of it, and of those before.
    pub fn mix(&mut self, blocks: [f32; 2], out: &mut [[f32; 2]]) {
        let towards = 1.0 - (-(out.len() as f32) / self.rate / 0.3).exp();
        self.blocks.iter_mut().zip(blocks).for_each(|(now, to)| *now += (to - *now) * towards);
        // What's left after each way around.
        let left =
            self.blocks.map(|blocks| DELAYS.map(|n| (-(n as f32) / RATE * SPEED / (2.0 * blocks.max(0.1))).exp()));
        // As loud in all, however long it goes on.
        let around = left[0].iter().map(|x| x * x).sum::<f32>() / 8.0;
        let loud = (late(self.blocks[0]) * (1.0 - around)).sqrt();
        for frame in out {
            let mut x = *frame;
            for (x, lines) in x.iter_mut().zip(&mut self.scatter) {
                for line in lines {
                    let late = line.late();
                    let into = *x + 0.6 * late;
                    line.put(into);
                    *x = late - 0.6 * into;
                }
            }
            let heard: [f32; 8] = std::array::from_fn(|k| {
                let late = self.lines[k].late();
                let low = self.split[k].split(late)[0];
                low * left[0][k] + (late - low) * left[1][k]
            });
            // Each gets all of the others back, without getting louder.
            let sum = heard.iter().sum::<f32>() / 4.0;
            for (k, line) in self.lines.iter_mut().enumerate() {
                line.put(x[k % 2] / 2.0 + heard[k] - sum);
            }
            for (k, x) in heard.iter().enumerate() {
                frame[k % 2] += if k % 4 < 2 { *x } else { -x } * loud;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How much comes back of a click, in each tenth of a second.
    fn after_click(blocks: f32) -> Vec<f32> {
        let mut echo = Echo::new(RATE);
        echo.blocks = [blocks; 2];
        let mut frames = vec![[0.0; 2]; RATE as usize * 3];
        frames[0] = [1.0; 2];
        frames.chunks_mut(64).for_each(|block| echo.mix([blocks; 2], block));
        frames[0] = [0.0; 2];
        frames.chunks(RATE as usize / 10).map(|part| part.iter().flatten().map(|x| x * x).sum()).collect()
    }

    #[test]
    fn it_goes_on_in_big_caves_and_not_in_small_houses() {
        let [cave, house, open] = [150.0, 6.0, 0.5].map(after_click);
        let sum = |all: &[f32]| all.iter().sum::<f32>();
        assert!((0.3..2.0).contains(&sum(&cave)), "{cave:?}");
        assert!(sum(&house) < 0.03 * sum(&cave) && sum(&open) < 1e-6, "{house:?} {open:?}");
        // It gets quieter all along, and is gone in the end.
        assert!(cave[10] > 0.01 * cave[1] && cave[10] < 0.5 * cave[1], "{cave:?}");
        assert!(cave[29] < 3e-3 * cave[1], "{cave:?}");
    }
}
