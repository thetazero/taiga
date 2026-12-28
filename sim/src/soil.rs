//! What trees live off: how deep the soil is, how wet, and how much food is in it. Where land is generated, that comes
//! from the same blocks that are there afterwards, so both go by the same rule: see `fit`.

use crate::generate::{Species, Tree};
use crate::torus::wrap;
use crate::{Block, World};
use glam::IVec3;

/// How far down roots reach, in blocks.
pub(crate) const ROOTS: i32 = 6;
/// Under this fit, trees don't grow at all.
pub(crate) const BARELY: f32 = 0.2;
/// How much water what's right over a lake or river gets besides, and up to how many blocks over it there's some.
const BY_WATER: f32 = 0.3;
const OVER_WATER: f32 = 4.0;
/// How far out of what a tree stands it can be too wet or too dry before it doesn't grow.
const STANDS: f32 = 0.3;

/// What the roots of a tree find.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Soil {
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

impl Block {
    /// How much water soil holds, and how much food is in it. Anything else is rock, or nothing.
    pub(crate) fn feeds(self) -> Option<(f32, f32)> {
        Some(match self.earth() {
            Some(Block::Sand) => (0.2, 0.2),
            Some(Block::DarkEarth) => (0.6, 1.0),
            Some(_) => (0.5, 0.5),
            None => match self {
                Block::Clay => (0.9, 0.4),
                Block::Mud => (0.8, 0.5),
                Block::Peat | Block::BogMoss => (1.0, 0.1),
                Block::Gravel => (0.2, 0.1),
                _ => return None,
            },
        })
    }
}

/// How much wetter it is this many blocks over water.
pub(crate) fn by_water(over: f32) -> f32 {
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

    /// How much of its height it gets to on some soil, 0 to 1: it's held back by what there's least of.
    pub(crate) fn fit(self, soil: Soil) -> f32 {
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
const WIDEST: i32 = 6;

impl World {
    /// What a tree of some kind gets, or would, if it grew this high on this ground. Others take their share of the food,
    /// the bigger ones more.
    pub(crate) fn soil_for(&self, species: Species, ground: IVec3, height: i32) -> Soil {
        let reach = species.needs().reach;
        let around = || (-reach..=reach).flat_map(move |x| (-reach..=reach).map(move |z| IVec3::new(x, 0, z)));
        // As far as the widest roots could meet these.
        let others: Vec<Tree> = self.trees_around(ground.x, ground.z, reach + WIDEST);
        let (mut depth, mut water, mut food, mut found) = (0, 0.0, 0.0, 0);
        for column in around().map(|by| ground + by) {
            let reaches = |t: &&Tree| {
                let reach = t.species.needs().reach;
                t.species != Species::Dead && wrap(t.x - column.x).abs().max(wrap(t.z - column.z).abs()) <= reach
            };
            let rest: i32 = others.iter().filter(reaches).map(|t| t.height).sum();
            let share = height as f32 / (height + rest) as f32;
            // On slopes, the ground is a bit higher or lower there.
            let block = |down: i32| self.at(column + IVec3::Y * (1 - down)).unwrap_or_default();
            let Some(top) = (0..3).find(|&down| block(down).feeds().is_some()) else { continue };
            for (holds, feeds) in (top..top + ROOTS).map_while(|down| block(down).feeds()) {
                depth += 1;
                water += holds;
                food += feeds * share;
                found += 1;
            }
        }
        let found = found.max(1) as f32;
        let columns = (2 * reach + 1).pow(2) as f32;
        let water = water / found + by_water(self.height_over_water(ground));
        Soil { depth: depth as f32 / columns, water, food: food / found }
    }

    /// How far the nearest water is under some ground, if there's any beside it.
    pub(crate) fn height_over_water(&self, ground: IVec3) -> f32 {
        let beside = || (-2..=2).flat_map(|x| (-2..=2).map(move |z| IVec3::new(x, 0, z) * 2));
        let is_water = |p: IVec3| self.is_wet_at(p);
        let down = (0..OVER_WATER as i32).find(|&down| beside().any(|by| is_water(ground + by - IVec3::Y * down)));
        down.map_or(f32::INFINITY, |down| down as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
