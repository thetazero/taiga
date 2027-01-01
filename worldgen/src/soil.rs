//! What trees live off: how deep the soil is, how wet, and how much food is in it. Where land is generated, that comes
//! from the same blocks that are there afterwards, so both go by the same rule: see `fit`.

use crate::generate::Species;

/// How far down roots reach, in blocks.
pub const ROOTS: i32 = 6;
/// Under this fit, trees don't grow at all.
pub const BARELY: f32 = 0.2;
/// How much water what's right over a lake or river gets besides, and up to how many blocks over it there's some.
const BY_WATER: f32 = 0.3;
pub const OVER_WATER: f32 = 4.0;
/// How far out of what a tree stands it can be too wet or too dry before it doesn't grow.
const STANDS: f32 = 0.3;

/// What the roots of a tree find.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Soil {
    /// In blocks.
    pub depth: f32,
    /// 0 to 1.
    pub water: f32,
    /// 0 to 1, or less if other trees take some.
    pub food: f32,
}

struct Needs {
    depth: f32,
    water: [f32; 2],
    food: f32,
    /// How far its roots reach sideways, in blocks.
    reach: i32,
}

/// How much wetter it is this many blocks over water.
pub fn by_water(over: f32) -> f32 {
    BY_WATER * (1.0 - over.max(0.0) / OVER_WATER).max(0.0)
}

impl Species {
    fn needs(self) -> Needs {
        match self {
            Species::Spruce | Species::YoungSpruce | Species::BogSpruce | Species::Dead => {
                Needs { depth: 4.0, water: [0.4, 0.8], food: 0.3, reach: 2 }
            }
            Species::Pine | Species::YoungPine => Needs { depth: 2.0, water: [0.1, 0.5], food: 0.2, reach: 4 },
            Species::Larch | Species::YoungLarch => Needs { depth: 2.0, water: [0.5, 0.9], food: 0.1, reach: 2 },
            // As wet as the usual ones, but deep and rich: neither sand nor bog, nor a thin layer over rock.
            Species::GiantPine => Needs { depth: 5.0, water: [0.1, 0.5], food: 0.5, reach: 6 },
            Species::GiantLarch => Needs { depth: 5.0, water: [0.5, 0.9], food: 0.5, reach: 6 },
            Species::Birch | Species::YoungBirch => Needs { depth: 2.0, water: [0.3, 0.7], food: 0.6, reach: 2 },
        }
    }

    /// How far its roots reach sideways, in blocks.
    pub fn roots(self) -> i32 {
        self.needs().reach
    }

    /// How much of its height it gets to on some soil, 0 to 1: it's held back by what there's least of.
    pub fn fit(self, soil: Soil) -> f32 {
        let needs = self.needs();
        let off = (needs.water[0] - soil.water).max(soil.water - needs.water[1]).max(0.0);
        (soil.depth / needs.depth).min(soil.food / needs.food).min(1.0 - off / STANDS).clamp(0.0, 1.0)
    }

    /// How many of them a block of ground this rich feeds.
    pub(crate) fn fed_by(self, food: f32) -> f32 {
        let needs = self.needs();
        food / needs.food / (2 * needs.reach + 1).pow(2) as f32
    }
}

/// How far the widest roots of any tree reach.
pub const WIDEST: i32 = 6;

#[cfg(test)]
mod tests {
    use super::*;
    use taiga_matter::Block;

    /// A soil that's all of one block.
    fn of(block: Block, depth: f32) -> Soil {
        let (water, food) = block.feeds().unwrap();
        Soil { depth, water, food }
    }

    #[test]
    fn each_tree_has_its_soil() {
        let best = |soil| {
            let all = [Species::Spruce, Species::Pine, Species::Larch, Species::Birch];
            all.into_iter().max_by(|a, b| a.fit(soil).total_cmp(&b.fit(soil))).unwrap()
        };
        assert_eq!(best(of(Block::Sand, 6.0)), Species::Pine);
        assert_eq!(best(of(Block::Dirt, 1.0)).fit(of(Block::Dirt, 1.0)), 0.5);
        assert_eq!(best(of(Block::Peat, 6.0)), Species::Larch);
        assert_eq!(Species::Pine.fit(of(Block::Peat, 6.0)), 0.0);
        assert_eq!(Species::Spruce.fit(of(Block::DarkEarth, 5.0)), 1.0);
        assert!((0.3..0.4).contains(&Species::Spruce.fit(of(Block::Sand, 6.0))));
    }

    #[test]
    fn saplings_say_what_soil_they_like() {
        let grounds =
            [(Block::Sand, "sand"), (Block::Dirt, "dirt"), (Block::DarkEarth, "dark earth"), (Block::Peat, "peat")];
        for species in [Species::Spruce, Species::Birch, Species::Pine, Species::Larch] {
            let says = species.sapling().and_then(Block::likes).unwrap();
            let fit = |block| species.fit(of(block, 6.0));
            for (block, name) in grounds {
                // It does well on all that's named.
                assert!(!says.contains(name) || fit(block) > 0.6, "{species:?} on {name}");
            }
            // What it does best on is named.
            let best = grounds.map(|(block, _)| fit(block)).into_iter().fold(0.0, f32::max);
            assert!(grounds.iter().any(|(b, name)| says.contains(name) && fit(*b) == best), "{species:?}");
        }
        // What's said of how deep and how wet it is.
        let by_lake = |block| {
            let soil = of(block, 6.0);
            Soil { water: soil.water + by_water(0.0), ..soil }
        };
        assert!(Species::Spruce.fit(of(Block::Dirt, 2.0)) < Species::Pine.fit(of(Block::Dirt, 2.0)));
        assert!(Species::Pine.fit(by_lake(Block::Dirt)) < BARELY);
        assert!([Block::Dirt, Block::DarkEarth].into_iter().all(|block| Species::Larch.fit(by_lake(block)) > 0.99));
    }

    #[test]
    fn no_roots_reach_farther_than_is_searched() {
        use Species::*;
        let all = [
            Spruce,
            Pine,
            Larch,
            Birch,
            BogSpruce,
            YoungSpruce,
            YoungPine,
            YoungLarch,
            YoungBirch,
            GiantPine,
            GiantLarch,
        ];
        assert_eq!(all.into_iter().map(|s| s.needs().reach).max(), Some(WIDEST));
    }
}
