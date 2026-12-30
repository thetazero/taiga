//! The soil that trees find in the world as it is now: see `taiga_chunks::soil`.

use crate::World;
use crate::generate::{Species, Tree};
use crate::torus::wrap;
use glam::IVec3;
pub(crate) use taiga_chunks::soil::*;
use taiga_matter::grid::grid;

impl World {
    /// What a tree of some kind gets, or would, if it grew this high on this ground. Others take their share of the food,
    /// the bigger ones more.
    pub(crate) fn soil_for(&self, species: Species, ground: IVec3, height: i32) -> Soil {
        let reach = species.roots();
        let around = || grid(-reach..=reach, -reach..=reach).map(move |(x, z)| IVec3::new(x, 0, z));
        // As far as the widest roots could meet these.
        let others: Vec<Tree> = self.trees_around(ground.x, ground.z, reach + WIDEST);
        let (mut depth, mut water, mut food, mut found) = (0, 0.0, 0.0, 0);
        for column in around().map(|by| ground + by) {
            let reaches = |t: &&Tree| {
                let reach = t.species.roots();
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
        let beside = || grid(-2..=2, -2..=2).map(|(x, z)| IVec3::new(x, 0, z) * 2);
        let is_water = |p: IVec3| self.is_wet_at(p);
        let down = (0..OVER_WATER as i32).find(|&down| beside().any(|by| is_water(ground + by - IVec3::Y * down)));
        down.map_or(f32::INFINITY, |down| down as f32)
    }
}
