//! Flowers: some of the grass in clearings blooms, from spring until autumn. They come up like grass does, see `wild`.
//! So do wild turnips, cabbage and flax, in patches here and there, which stand until winter.

use crate::Block;
use crate::climate::{Season, season, withers};
use crate::noise::{noise_over, place_hash01, smoothstep};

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

/// How much of the grass in a column's surroundings is each of `WILD_CROPS`.
fn crop_shares(seed: u32, x: i32, z: i32) -> [f32; WILD_CROPS.len()] {
    std::array::from_fn(|i| {
        CROPS_RICH * smoothstep(0.6, 0.7, noise_over(seed ^ (0xF20 + i as u32), x as f32, z as f32, 30.0))
    })
}

/// The same for the other flowers, of what's left.
fn flower_share(seed: u32, x: i32, z: i32) -> f32 {
    SPARSE + (RICH - SPARSE) * smoothstep(0.0, 0.4, noise_over(seed ^ 0xF10, x as f32, z as f32, 16.0))
}

/// How much of the grass in a column's surroundings blooms.
pub(crate) fn share(seed: u32, x: i32, z: i32) -> f32 {
    let others = 1.0 - flower_share(seed, x, z);
    1.0 - crop_shares(seed, x, z).into_iter().fold(others, |left, share| left * (1.0 - share))
}

/// The flower that comes up in a column instead of grass, if one does. `turn` is what's random about when.
pub(crate) fn flower(seed: u32, turn: u32, x: i32, z: i32) -> Option<Block> {
    let chance = |salt: u32| place_hash01(seed ^ salt ^ turn, x, z);
    let crops = (0xF20..).zip(WILD_CROPS).zip(crop_shares(seed, x, z));
    if let Some(((_, crop), _)) = crops.into_iter().find(|((salt, _), share)| chance(salt ^ 0x100) < *share) {
        return Some(crop);
    }
    // A patch is mostly of one kind.
    let kind = noise_over(seed ^ 0xF11, x as f32, z as f32, 40.0) + 0.5 * (chance(0xF12) - 0.5);
    let kind = if kind < -0.15 { 0 } else { 1 + usize::from(kind > 0.15) };
    (chance(0xF13) < flower_share(seed, x, z)).then_some(FLOWERS[kind])
}

/// Whether flowers bloom at a time and a z.
pub(crate) fn bloom(time: f64, z: f32) -> bool {
    !withers(z) || matches!(season(time), Season::Spring | Season::LateSummer)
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
                let crop = flower(seed, 0, x, z).and_then(|b| WILD_CROPS.iter().position(|&w| w == b));
                let Some(crop) = crop.filter(|_| place_hash01(seed, x, z) < grass::density(seed, x, z)) else {
                    continue;
                };
                if generate::top(seed, x, z).1 == Block::Grass {
                    near[crop] = near[crop].min((x as f32).hypot(z as f32));
                    count[crop] += 1;
                }
            }
            assert!(near.iter().all(|&n| n < FAR as f32) && count.iter().all(|&n| n < 2500), "{near:?} {count:?}");
        }
    }
}
