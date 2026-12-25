//! Which rock is where. The ground is made of stone first, and then each block of that becomes what lies there: layers of
//! stone, slate and limestone, which were folded and tilted, with masses of granite that came up through them. All are as
//! hard, as strong and as good to make things of.

use crate::Block;
use crate::chunk::{Chunk, ChunkPos, SIZE, all_columns};
use crate::noise::{floor, hash01, mix, noise_over, smoothstep};

/// How high layers are folded, and about how wide the folds are, in blocks: from whole regions down to a hillside.
const FOLDS: [(f32, f32); 3] = [(110.0, 600.0), (22.0, 110.0), (2.5, 24.0)];
/// How thick the thinnest layers are. Those of the same rock over each other are one.
const THIN: f32 = 3.0;
/// How many thin layers are likely of the same rock.
const BED: i32 = 4;
/// About how far granite is apart, how much of the land has it at the bottom, and how far it narrows upward for each block.
const MASSES: f32 = 420.0;
const GRANITE: f32 = 0.12;
const NARROWS: f32 = 0.0012;

impl Block {
    /// Any of the rocks that the ground is made of. What's true of stone is true of all.
    pub fn is_stone(self) -> bool {
        matches!(self, Block::Stone | Block::Granite | Block::Slate | Block::Limestone)
    }
}

/// The layers in a column.
pub struct Column {
    seed: u32,
    /// How much higher they are here.
    fold: f32,
    /// Up to which y there's granite.
    granite: f32,
}

impl Column {
    pub(crate) fn new(seed: u32, x: i32, z: i32) -> Self {
        let (fx, fz) = (x as f32, z as f32);
        let noise = |salt: u32, across: f32| noise_over(seed ^ 0x60C0 ^ salt, fx, fz, across);
        let fold = (0..).zip(FOLDS).map(|(i, (high, across))| high * noise(i, across)).sum();
        let mass = noise(8, MASSES) + 0.12 * noise(9, 30.0);
        Self { seed, fold, granite: (mass - GRANITE) / NARROWS }
    }

    pub fn at(&self, y: i32) -> Block {
        self.of(self.layer(y))
    }

    /// The thin layer at a y, counted from the bottom, or none in granite.
    fn layer(&self, y: i32) -> Option<i32> {
        (y as f32 >= self.granite).then(|| floor((y as f32 - self.fold) / THIN))
    }

    /// What such a layer is made of.
    fn of(&self, layer: Option<i32>) -> Block {
        let Some(thin) = layer else { return Block::Granite };
        let random = |salt: u32, i: i32| hash01(self.seed ^ 0x60D0 ^ salt, i, 0);
        // Here and there, one is unlike those around it.
        let of = if random(0, thin) < 0.2 { random(1, thin) } else { random(2, thin.div_euclid(BED)) };
        match of {
            r if r < 0.5 => Block::Stone,
            r if r < 0.76 => Block::Slate,
            _ => Block::Limestone,
        }
    }
}

/// How hard the layer at a y is, from -1 to 1. Caves are wider where it's soft, and hard ones stick out of their walls.
pub(crate) fn hardness(column: &Column, y: i32) -> f32 {
    let at = (y as f32 - column.fold) / THIN;
    let of = |i: i32| 2.0 * hash01(column.seed ^ 0x60E0, i, 0) - 1.0;
    let (i, along) = (at.floor() as i32, at - at.floor());
    // It changes quickly between them.
    mix([of(i), of(i + 1)], smoothstep(0.7, 1.0, along))
}

/// What a block of the ground is made of, if that's stone.
pub(crate) fn instead(seed: u32, (x, y, z): (i32, i32, i32), block: Block) -> Block {
    if block == Block::Stone { Column::new(seed, x, z).at(y) } else { block }
}

/// Make all stone in a chunk what it is.
pub(crate) fn lay(seed: u32, chunk: &mut Chunk, pos: ChunkPos) {
    for (x, z) in all_columns() {
        let column = Column::new(seed, pos.x * SIZE + x, pos.z * SIZE + z);
        // Most of what's over each other is in the same layer.
        let mut last = (None, Block::Granite);
        for (y, block) in (0..).zip(chunk.column_mut(x, z)).filter(|(_, block)| **block == Block::Stone) {
            let layer = column.layer(y);
            if layer != last.0 {
                last = (layer, column.of(layer));
            }
            *block = last.1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Block; 4] = [Block::Stone, Block::Granite, Block::Slate, Block::Limestone];

    #[test]
    fn there_is_some_of_each_and_most_is_stone() {
        let columns = (0..4000).map(|i| Column::new(1, i * 37 % 16_000, i * 91 % 16_000));
        let all: Vec<_> = columns.flat_map(|c| (0..12).map(move |i| c.at(i * 13))).collect();
        let share = ALL.map(|block| all.iter().filter(|&&b| b == block).count() as f32 / all.len() as f32);
        assert!(share.iter().all(|s| (0.1..0.6).contains(s)), "{share:?}");
        assert!(share[1..].iter().all(|&s| s < share[0]), "{share:?}");
    }

    #[test]
    fn layers_go_on_to_the_side_but_tilt() {
        let at = |x: i32, y: i32| Column::new(1, x, 40).at(y);
        let places = || (0..300).flat_map(|x| (20..120).map(move |y| (x, y)));
        let like = |dx: i32, dy: i32| places().filter(|&(x, y)| at(x, y) == at(x + dx, y + dy)).count();
        assert!(like(1, 0) > like(0, 1), "they're flat rather than upright");
        assert!(like(1, 0) < places().count() - 100, "they aren't quite flat");
    }

    #[test]
    fn some_layers_are_harder_than_others() {
        let all: Vec<_> = (0..200).map(|y| hardness(&Column::new(1, 40, 40), y)).collect();
        assert!(all.iter().all(|h| (-1.0..=1.0).contains(h)));
        assert!(all.iter().any(|&h| h < -0.5) && all.iter().any(|&h| h > 0.5));
    }
}
