//! Flowers: some of the grass in clearings blooms, from spring until autumn. They grow as grass does, see `grass`.
//! So do wild turnips, cabbage and flax, in patches here and there, which stand until winter.

use crate::climate::{Season, season, withers};
use crate::noise::{noise_over, place_hash01, smoothstep};
use crate::{Block, World};

/// How likely grass is to bloom in the middle of a patch of flowers, and between patches.
const RICH: f32 = 0.5;
const SPARSE: f32 = 0.02;

pub const FLOWERS: [Block; 3] = [Block::Fireweed, Block::Buttercup, Block::Harebell];

pub const WILD_CROPS: [Block; 3] = [Block::WildTurnip, Block::WildCabbage, Block::WildFlax];
/// How much of the grass in the middle of a patch of them they are.
const CROPS_RICH: f32 = 0.35;

impl Block {
    pub fn is_flower(self) -> bool {
        FLOWERS.contains(&self) || self.is_wild_crop()
    }

    pub fn is_wild_crop(self) -> bool {
        WILD_CROPS.contains(&self)
    }
}

/// The wild crop that the grass in a column is, if it's one.
fn wild_crop(seed: u32, x: i32, z: i32) -> Option<Block> {
    (0xF20..).zip(WILD_CROPS).find_map(|(salt, block)| {
        let patch = smoothstep(0.6, 0.7, noise_over(seed ^ salt, x as f32, z as f32, 30.0));
        (patch > 0.0 && place_hash01(seed ^ salt ^ 0x100, x, z) < CROPS_RICH * patch).then_some(block)
    })
}

/// The flower that the grass in a column is, if it's one that blooms.
pub(crate) fn flower(seed: u32, x: i32, z: i32) -> Option<Block> {
    if let Some(crop) = wild_crop(seed, x, z) {
        return Some(crop);
    }
    let noise = |salt: u32, across: f32| noise_over(seed ^ salt, x as f32, z as f32, across);
    let chance = SPARSE + (RICH - SPARSE) * smoothstep(0.0, 0.4, noise(0xF10, 16.0));
    // A patch is mostly of one kind.
    let kind = noise(0xF11, 40.0) + 0.5 * (place_hash01(seed ^ 0xF12, x, z) - 0.5);
    let kind = if kind < -0.15 { 0 } else { 1 + usize::from(kind > 0.15) };
    (place_hash01(seed ^ 0xF13, x, z) < chance).then_some(FLOWERS[kind])
}

/// Whether flowers bloom at a time and a z.
pub(crate) fn bloom(time: f64, z: f32) -> bool {
    !withers(z) || matches!(season(time), Season::Spring | Season::LateSummer)
}

impl World {
    /// What full-grown grass in a column looks like now, if it blooms.
    pub(crate) fn blooming(&self, x: i32, z: i32) -> Option<Block> {
        let blooms = bloom(self.time, z as f32);
        let stands = blooms || season(self.time) == Season::Autumn;
        flower(self.seed(), x, z).filter(|f| blooms || (stands && f.is_wild_crop()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{generate, grass};

    #[test]
    fn wild_crops_are_within_a_walk() {
        const FAR: i32 = 250;
        for seed in 0..8 {
            let columns = (-FAR..FAR).flat_map(|x| (-FAR..FAR).map(move |z| (x, z)));
            let mut near = [f32::MAX; WILD_CROPS.len()];
            let mut count = [0; WILD_CROPS.len()];
            for (x, z) in columns {
                let Some(crop) = wild_crop(seed, x, z).and_then(|b| WILD_CROPS.iter().position(|&w| w == b)) else {
                    continue;
                };
                if grass::grows(seed, x, z) && generate::top(seed, x, z).1 == Block::Grass {
                    near[crop] = near[crop].min((x as f32).hypot(z as f32));
                    count[crop] += 1;
                }
            }
            println!("{seed}: {near:?} {count:?}");
            assert!(near.iter().all(|&n| n < FAR as f32) && count.iter().all(|&n| n < 2500), "{near:?} {count:?}");
        }
    }
}
