//! How much snow lies in the far view, and how thick the ice is. It takes a while to work out, so that's done in the background.

use crate::far;
use crate::workers::Workers;
use glam::{IVec2, Vec2, Vec3, Vec4};
use std::sync::Arc;
use taiga_sim::generate::WATER_LEVEL;
use taiga_sim::ice::Water;
use taiga_sim::snow::{MAX_COVER, Past};
use taiga_sim::torus::closest;

/// The shader gets it at this many blocks apart along x and z, for as far as you can ever see, and at four heights.
/// It knows these too.
pub const SPACING: f32 = 256.0;
pub const SIZE: usize = 2 * REACH as usize + 2;
const REACH: i32 = (far::MAX_DISTANCE / SPACING) as i32 + 1;
const LOWEST: f32 = WATER_LEVEL as f32 + 20.0;
const HEIGHTS: f32 = 40.0;
/// After how many seconds it's worked out anew.
const INTERVAL: f64 = 10.0;

pub struct Map {
    time: f64,
    corner: IVec2,
    /// Snow everywhere, then ice everywhere. Snow is from 0 up to 255 for `MAX_COVER`, from the lowest height up. Ice
    /// is how thick it is on water of each of `far::DEPTHS`, up to 255 for a block, then the snow on it.
    pub places: Vec<[u8; 4]>,
}

impl Map {
    pub fn new(seed: u32, time: f64, corner: IVec2) -> Self {
        let past = Past::new(seed, time);
        let at = |x: usize, z: usize| {
            std::array::from_fn(|i| {
                let (x, z) = (corner.x + x as i32, corner.y + z as i32);
                let p = Vec3::new(x as f32 * SPACING, LOWEST + i as f32 * HEIGHTS, z as f32 * SPACING);
                (past.cover(p) / MAX_COVER * 255.0).round() as u8
            })
        };
        let ice = |x: usize, z: usize| {
            let (x, z) = (corner.x + x as i32, corner.y + z as i32);
            let air = past.over_water(Vec3::new(x as f32 * SPACING, WATER_LEVEL as f32, z as f32 * SPACING));
            let [a, b, c] = far::DEPTHS.map(|depth| air.over(Water::default(), depth, 0.0, 1.0));
            let [i, j, k] = [a, b, c].map(|water| (water.0.ice * 255.0).round() as u8);
            [i, j, k, (b.1 / MAX_COVER * 255.0).round() as u8]
        };
        let all = || (0..SIZE).flat_map(|z| (0..SIZE).map(move |x| (x, z)));
        let places = all().map(|(x, z)| at(x, z)).chain(all().map(|(x, z)| ice(x, z))).collect();
        Self { time, corner, places }
    }

    /// Between the four places around one, as the shader does it. `from` is 0 for snow, or `SIZE` for ice.
    fn mixed(&self, p: Vec2, from: usize) -> Vec4 {
        let p = (p / SPACING - self.corner.as_vec2()).clamp(Vec2::ZERO, Vec2::splat(SIZE as f32 - 1.001));
        let (x, z, part) = (p.x as usize, p.y as usize, p.fract());
        let at = |x: usize, z: usize| Vec4::from(self.places[(from + z) * SIZE + x].map(f32::from)) / 255.0;
        let row = |z: usize| at(x, z).lerp(at(x + 1, z), part.x);
        row(z).lerp(row(z + 1), part.y)
    }

    /// Layers of snow on open ground.
    pub fn snow(&self, p: Vec3) -> f32 {
        let heights = self.mixed(Vec2::new(p.x, p.z), 0);
        let up = ((p.y - LOWEST) / HEIGHTS).clamp(0.0, 3.0);
        let low = up.min(2.0) as usize;
        MAX_COVER * (heights[low] + (heights[low + 1] - heights[low]) * (up - low as f32))
    }

    /// How thick the ice is on water like each of `far::DEPTHS`, in blocks, and the layers of snow on it.
    pub fn ice(&self, p: Vec2) -> Vec4 {
        self.mixed(p, SIZE) * Vec4::new(1.0, 1.0, 1.0, MAX_COVER)
    }

    /// In blocks, along x and z.
    pub fn corner(&self) -> Vec2 {
        self.corner.as_vec2() * SPACING
    }
}

/// The corner of a map as it's seen from `eye`, who may have crossed the seam of the world since it was made.
pub fn corner_from(corner: Vec2, eye: Vec3) -> Vec2 {
    let middle = REACH as f32 * SPACING;
    let from = |corner: f32, eye: f32| closest(corner + middle, eye) - middle;
    Vec2::new(from(corner.x, eye.x), from(corner.y, eye.z))
}

pub struct Cover {
    maps: Workers<(f64, IVec2), Map>,
    pending: bool,
    /// What the newest is of.
    newest: Option<(f64, IVec2)>,
    settled: bool,
}

impl Cover {
    pub fn new(seed: u32) -> Self {
        let maps = Workers::new("snow cover", 1, move |&(time, corner)| Map::new(seed, time, corner));
        Self { maps, pending: false, newest: None, settled: false }
    }

    /// Catch up with where the player is, and the time. Doesn't block. Returns the map, if there's a new one.
    pub fn update(&mut self, time: f64, pos: Vec3) -> Option<Arc<Map>> {
        let map = self.maps.made().map(|(_, map)| map);
        if let Some(map) = &map {
            self.pending = false;
            self.newest = Some((map.time, map.corner));
        }
        let corner = (glam::Vec2::new(pos.x, pos.z) / SPACING).floor().as_ivec2() - REACH;
        self.settled = self.newest.is_some_and(|(t, c)| c == corner && (t - time).abs() < INTERVAL);
        if !self.settled && !self.pending {
            self.pending = true;
            self.maps.ask((time, corner));
        }
        map
    }

    pub fn is_settled(&self) -> bool {
        self.settled
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use taiga_sim::torus::AROUND;

    #[test]
    fn it_is_still_around_those_who_cross_the_seam() {
        let around = AROUND as f32;
        let eye = Vec3::new(around / 2.0 - 1.0, 80.0, 5.0);
        let corner = Vec2::new(eye.x, eye.z) - REACH as f32 * SPACING;
        assert_eq!(corner_from(corner, eye), corner);
        let across = eye + Vec3::X * (2.0 - around);
        assert_eq!(corner_from(corner, across), corner - Vec2::X * around);
    }
}
