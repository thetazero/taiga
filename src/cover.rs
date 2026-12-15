//! How much snow lies in the far view, and how thick the ice is. It takes a while to work out, so that's done in the background.

use crate::far;
use crate::workers::Workers;
use glam::{IVec2, Vec2, Vec3, Vec4};
use std::sync::Arc;
use taiga_sim::generate::WATER_LEVEL;
use taiga_sim::heat::Water;
use taiga_sim::snow::{MAX_COVER, Past};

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
        let all = || (0..SIZE).flat_map(|z| (0..SIZE).map(move |x| IVec2::new(x as i32, z as i32)));
        let at = |p: IVec2| (corner + p).as_vec2() * SPACING;
        let places = all().map(|p| snow_at(&past, at(p))).chain(all().map(|p| ice_at(&past, at(p)))).collect();
        Self { time, corner, places }
    }

    /// One that's everywhere as it is in one place, which is much quicker to make.
    #[cfg(test)]
    pub fn all_like(seed: u32, time: f64, p: Vec2) -> Self {
        let past = Past::new(seed, time);
        let places = [snow_at(&past, p), ice_at(&past, p)].map(|place| vec![place; SIZE * SIZE]).concat();
        Self { time, corner: IVec2::ZERO, places }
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

/// What `Map::places` has for the snow in a place.
fn snow_at(past: &Past, p: Vec2) -> [u8; 4] {
    std::array::from_fn(|i| {
        let p = Vec3::new(p.x, LOWEST + i as f32 * HEIGHTS, p.y);
        (past.cover(p) / MAX_COVER * 255.0).round() as u8
    })
}

/// And for the ice.
fn ice_at(past: &Past, p: Vec2) -> [u8; 4] {
    let air = past.over_water(Vec3::new(p.x, WATER_LEVEL as f32, p.y));
    let [a, b, c] = far::DEPTHS.map(|depth| air.over(Water::default(), depth, 0.0, 1.0));
    let [i, j, k] = [a, b, c].map(|water| (water.0.ice * 255.0).round() as u8);
    [i, j, k, (b.1 / MAX_COVER * 255.0).round() as u8]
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
