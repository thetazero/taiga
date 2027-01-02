//! How warm the ground is, and with that, any place that nothing heats. The ground is simulated in columns, like water
//! in `water.rs`, in layers that get thicker farther down. The top passes heat to and from the air, or to the water or
//! through the snow on it, and each layer to the next. So the deeper it is, the less and the later it follows the weather.
//! Columns also pass heat to those beside them, be they ground or water (`sideways.rs`).
//!
//! It isn't saved: where it isn't known, it follows from the weather of the last year.

use super::water::{Warms, Water};
use crate::chunk::{ChunkPos, SIZE};
use crate::climate::altitude_chill;
use crate::hash::HashMap;
use crate::places::PlaceSet;
use crate::snow::{MAX_COVER, Past, rate, settled};
use crate::soils::Soils;
use crate::{DAY, Setting, Sim, Weather, World, sun};
use glam::{IVec2, IVec3, Vec3};
use taiga_chunks::chunk_manager::ground::{Column, LAYERS, THICK};
use taiga_matter::passing::{EARTH, EARTH_MASS, TOUCHING, passes, under_snow};

/// How often the last year is gone through to find out how warm the ground is, as it takes years to get deep down.
const YEARS: usize = 4;
/// How deep the water is, in blocks, that the ground under any is taken to have been under.
const DEPTH: i32 = 4;
/// Seconds after which ground that isn't loaded, but has something on or in it, is brought up to date.
const FAR_TURN: f64 = 30.0;
/// Seconds after which what's beside a chunk has changed too much, so how warm its ground is follows from the weather again.
const FORGOTTEN: f64 = DAY;

/// The heat that passes between a layer and the one above it, per degree of difference.
pub(super) fn between(i: usize) -> f32 {
    passes(THICK[i - 1] * EARTH, THICK[i] * EARTH)
}

/// The same between the top layer and what's over it, through something that keeps in this much.
fn through(resistance: f32) -> f32 {
    passes(resistance, THICK[0] * EARTH)
}

/// How heat gets through the ground.
pub(super) trait Passes {
    /// Let heat through for a while, from air and the sun over it, through layers of snow.
    fn pass_air(&mut self, air: f32, sun: f32, snow: f32, seconds: f32);
    /// The same from what's on it, through something that keeps in this much.
    fn pass(&mut self, over: f32, resistance: f32, seconds: f32);
}

impl Passes for Column {
    fn pass_air(&mut self, air: f32, sun: f32, snow: f32, seconds: f32) {
        let over =
            air + sun::feels_like(sun * if snow > 0.0 { sun::SNOW_TAKES } else { sun::stays_in(self.layers[0]) });
        self.pass(over, under_snow(snow), seconds);
    }

    fn pass(&mut self, over: f32, resistance: f32, seconds: f32) {
        let t = self.layers;
        // What goes into each from above.
        let mut heat = [0.0; LAYERS + 1];
        heat[0] = (over - t[0]) * through(resistance);
        for i in 1..LAYERS {
            heat[i] = (t[i - 1] - t[i]) * between(i);
        }
        for i in 0..LAYERS {
            self.layers[i] += (heat[i] - heat[i + 1]) * seconds / (EARTH_MASS * THICK[i]);
        }
    }
}

/// How warm ground is at each depth, where it's dry, and where it's under water. And the layers of snow on it.
pub(crate) struct PastGround {
    dry: [f32; LAYERS],
    wet: [f32; LAYERS],
    snow: f32,
    /// The water over it, where it's under that.
    water: Water,
    /// What it was like after each step of the last year, where it's dry, and how many seconds those are.
    history: Vec<[f32; LAYERS]>,
    step: f32,
}

impl PastGround {
    /// How warm the topmost of it was, where it's dry.
    pub fn soils(&self, time: f64) -> Soils {
        Soils::from_past(self.history.iter().map(|layers| layers[0]), self.step, time)
    }

    /// How warm it was over a stretch of time, which began and ended so many seconds ago: degrees above freezing, times
    /// seconds, by how deep it is.
    pub fn thaw(&self, began: f64, ended: f64) -> impl Fn(f32) -> f32 + use<> {
        let mut layers = [0.0; LAYERS];
        for (i, then) in self.history.iter().rev().enumerate() {
            if (ended..began).contains(&((i as f64 + 0.5) * f64::from(self.step))) {
                (0..LAYERS).for_each(|l| layers[l] += then[l].max(0.0) * self.step);
            }
        }
        move |depth| Column { top: 0, layers }.at_depth(depth)
    }
}

/// What there is to ground that isn't loaded, besides how warm it is.
#[derive(Clone, Copy)]
pub(crate) struct Far {
    snow: f32,
    until: f64,
}

impl Past {
    /// What has become of ground with its top at `p`. Under water, only if there's any.
    pub(crate) fn ground(&self, p: Vec3, any_wet: bool) -> PastGround {
        let here: Vec<_> = self.weather.iter().map(|w| w.at(p)).collect();
        let (mut snow, mut water) = (0.0, Water::default());
        let mut steps = Vec::new();
        // Twice, as it isn't known what there was at first.
        for _ in 0..2 {
            steps.clear();
            for here in &here {
                snow = (snow * self.keep() + rate(here) * self.step).clamp(0.0, MAX_COVER);
                if any_wet {
                    water.pass(
                        here.temperature,
                        here.sun,
                        true,
                        DEPTH,
                        1.0,
                        if water.ice > 0.0 { snow } else { 0.0 },
                        self.step,
                    );
                }
                steps.push((here.temperature, here.sun, snow, water.bottom));
            }
        }
        let mean = |of: fn(&(f32, f32, f32, f32)) -> f32| steps.iter().map(of).sum::<f32>() / steps.len().max(1) as f32;
        let start = |t| Column { top: 0, layers: [t; LAYERS] };
        let (mut dry, mut wet) = (start(mean(|s| s.0)), start(mean(|s| s.3)));
        let mut history = Vec::with_capacity(steps.len());
        for _ in 0..YEARS {
            history.clear();
            for &(air, sun, snow, water) in &steps {
                dry.pass_air(air, sun, snow, self.step);
                if any_wet {
                    wet.pass(water, TOUCHING, self.step);
                }
                history.push(dry.layers);
            }
        }
        PastGround { dry: dry.layers, wet: wet.layers, snow, water, history, step: self.step }
    }
}

impl World {
    /// Whether it's known how warm the ground is in a column. Until then, it counts as warm as the air.
    pub(crate) fn knows_ground(&self, p: IVec3) -> bool {
        self.chunks.knows_ground(p)
    }

    /// Where there's air underground, how warm that is, unless something heats it.
    pub(super) fn air_underground(&self, p: IVec3) -> Option<f32> {
        self.chunks.air_underground(p)
    }

    /// How deep in the ground a place is, if it's as warm as that is when nothing heats it.
    pub(crate) fn depth(&self, p: IVec3) -> Option<f32> {
        self.chunks.depth(p)
    }

    /// How warm it is in a place that nothing heats. `temperature` is the same for any place.
    pub(super) fn unheated(&self, weather: &Weather, p: IVec3) -> f32 {
        self.unheated_by(|| weather.outdoors(p.as_vec3()), p)
    }

    /// The same, by how warm it is outdoors there.
    pub(super) fn unheated_by(&self, outdoors: impl Fn() -> f32, p: IVec3) -> f32 {
        // Hearts make lava hot, and `chunks` doesn't know those.
        self.temperature_in_lava(p).unwrap_or_else(|| self.chunks.unheated_by(outdoors, p))
    }

    /// The ground in a loaded chunk gets as warm as it should be. `past` is all that matters.
    pub(super) fn catch_up_ground(&mut self, pos: ChunkPos, past: &Past) {
        if self.chunks.grounds.contains_key(&pos) {
            return self.change_ground(pos);
        }
        let height = self.ground_height(pos);
        let is_wet = |p: IVec3| self.is_wet_at(p + IVec3::Y);
        // That there's water next to it counts too.
        let found = past.ground(height, true);
        let columns = self.settle_ground(pos, found.water, |p| {
            // What's over water is what counts there.
            if is_wet(p) {
                return (
                    Column { top: p.y, layers: found.wet.map(|t| t + self.warm_at(p + IVec3::Y)) },
                    through(TOUCHING),
                );
            }
            let colder = altitude_chill(p.y as f32) - altitude_chill(height.y);
            (Column { top: p.y, layers: found.dry.map(|t| t - colder) }, through(under_snow(found.snow)))
        });
        self.chunks.grounds.insert(pos, columns);
        self.ground_until.insert(pos, self.time);
        self.soils.entry(pos).or_insert_with(|| found.soils(self.time));
    }

    /// The middle of a chunk, as high as the ground is there.
    pub(crate) fn ground_height(&self, pos: ChunkPos) -> Vec3 {
        let (x, z) = (pos.x * SIZE + SIZE / 2, pos.z * SIZE + SIZE / 2);
        IVec3::new(x, self.ground(x, z).unwrap_or(0), z).as_vec3()
    }

    /// The ground in a loaded chunk gets warmer or colder by the weather since its last turn.
    pub(super) fn change_ground(&mut self, pos: ChunkPos) {
        let Some(mut ground) = self.chunks.grounds.remove(&pos) else { return };
        let until = self.ground_until.get(&pos).copied().unwrap_or(f64::NEG_INFINITY);
        if (self.time - until).abs() > FORGOTTEN {
            return self.catch_up_ground(pos, &self.past());
        }
        let past = self.past_since(until);
        let height = self.ground_height(pos);
        let air: Vec<_> = past.weather.iter().map(|w| w.at(height)).map(|here| (here.temperature, here.sun)).collect();
        let over: Vec<_> = (0..)
            .zip(&mut ground)
            .map(|(i, column)| {
                let (x, z) = (pos.x * SIZE + i / SIZE, pos.z * SIZE + i % SIZE);
                let top = IVec3::new(x, self.ground(x, z).unwrap_or(0), z);
                column.move_top(top.y);
                let wet =
                    self.is_wet_at(top + IVec3::Y).then(|| self.water_in(top).bottom + self.warm_at(top + IVec3::Y));
                (wet, self.snow_on(top) as f32, altitude_chill(top.y as f32) - altitude_chill(height.y))
            })
            .collect();
        self.pass_sideways(pos, &mut ground, air.len(), past.step, |ground, step| {
            let (air, sun) = air[step];
            for (column, &(wet, snow, colder)) in ground.iter_mut().zip(&over) {
                match wet {
                    Some(water) => column.pass(water, TOUCHING, past.step),
                    None => column.pass_air(air - colder, sun, snow, past.step),
                }
            }
        });
        self.chunks.grounds.insert(pos, ground);
        self.ground_until.insert(pos, self.time);
        self.note_soil(pos);
    }

    /// Keep track of how warm the ground is in some columns, where it isn't loaded.
    fn know_far_ground(&mut self, columns: &PlaceSet<IVec2>) {
        let far = |&IVec2 { x, y: z }: &IVec2| !self.chunks.grounds.contains_key(&ChunkPos::of_block(x, z));
        let columns: Vec<_> = columns.iter().copied().filter(far).collect();
        let mut before = std::mem::take(&mut self.far_grounds);
        let mut columns_before = std::mem::take(&mut self.chunks.far_grounds);
        let mut all_past = None;
        let mut pasts: HashMap<u64, Past> = HashMap::default();
        for at in columns {
            let (x, z) = (at.x, at.y);
            let known = before.remove(&at).zip(columns_before.remove(&at));
            if let Some((far, column)) = known.filter(|(far, _)| (self.time - far.until).abs() < FAR_TURN) {
                self.far_grounds.insert(at, far);
                self.chunks.far_grounds.insert(at, column);
                continue;
            }
            let (top, wet) = (self.land.ground(x, z), self.land.is_wet(x, z));
            let p = IVec3::new(x, top, z).as_vec3();
            let (far, column) = if let Some((mut far, mut column)) = known {
                let since = || self.past_since(far.until);
                let past = pasts.entry(far.until.to_bits()).or_insert_with(since);
                column.move_top(top);
                for here in past.weather.iter().map(|w| w.at(p)).filter(|_| !wet) {
                    far.snow = settled(far.snow, &here, past.step);
                    column.pass_air(here.temperature, here.sun, far.snow, past.step);
                }
                (Far { until: self.time, ..far }, column)
            } else {
                let past = all_past.get_or_insert_with(|| self.past());
                let PastGround { dry, wet: under_water, snow, .. } = past.ground(p, wet);
                let column = Column { top, layers: if wet { under_water } else { dry } };
                (Far { snow, until: self.time }, column)
            };
            self.far_grounds.insert(at, far);
            self.chunks.far_grounds.insert(at, column);
        }
    }
}

impl Setting {
    /// How warm a place is.
    pub fn temperature(&self, p: IVec3) -> f32 {
        self.world.temperature(&self.weather(), p)
    }
}

impl Sim {
    /// Food keeps and crops grow by how warm the ground is, also where they aren't loaded.
    pub(crate) fn know_far_ground(&mut self) {
        let places = self.crates.keys().chain(self.chests.keys()).chain(self.tables.keys()).chain(self.crops.keys());
        let columns = places.map(|p| IVec2::new(p.x, p.z)).collect();
        self.world.know_far_ground(&columns);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Block;
    use crate::climate::YEAR;
    use taiga_chunks::chunk_manager::ground::MIDDLES;
    use taiga_matter::latitude::SOUTH_RING;

    #[test]
    fn it_follows_the_seasons_less_and_later_the_deeper_it_is() {
        let year = Past::new(1, 2.0 * YEAR).ground(Vec3::new(0.0, 60.0, 0.0), false).history;
        // How much it changes, and when it's the coldest.
        let [top, middle, deep] = [0.5, 5.5, 20.5].map(|depth| {
            let all: Vec<_> = year.iter().map(|&layers| Column { top: 0, layers }.at_depth(depth)).collect();
            let coldest = (0..all.len()).min_by(|&a, &b| all[a].total_cmp(&all[b])).unwrap();
            let warmest = all.iter().copied().max_by(f32::total_cmp).unwrap();
            (warmest - all[coldest], coldest)
        });
        assert!(top.0 > 2.0 * middle.0 && middle.0 > 2.0 * deep.0 && top.0 > 15.0, "{top:?} {middle:?} {deep:?}");
        assert!(top.1 < middle.1, "{top:?} {middle:?}");
    }

    #[test]
    fn ground_beside_a_pit_is_as_deep_as_it_is_far_from_that_unless_there_is_water() {
        let mut world = crate::made::world(1, 1);
        world.prepare(8, 8);
        let top = world.chunks.column(8, 8).unwrap().top;
        // A pit with some water at the bottom.
        for y in top - 5..=top {
            world.set(IVec3::new(8, y, 8), if y < top - 3 { Block::Water } else { Block::Air });
        }
        world.change_ground(ChunkPos::new(0, 0));
        // How deep each place is, from the top down.
        let depths = |x: i32| {
            let mut ground = world.chunks.ground_in(x, 8).unwrap();
            [0, 1, 2, 3, 4, 5].map(|down| ground.depth(top - down).unwrap())
        };
        assert_eq!(depths(9), [0.5, 0.5, 0.5, 0.5, 4.5, 5.5]);
        assert_eq!(depths(10), [0.5, 1.5, 1.5, 1.5, 4.5, 5.5]);
        assert_eq!(depths(12), [0.5, 1.5, 2.5, 3.5, 4.5, 5.5]);
        assert!(world.chunks.ground_in(9, 8).unwrap().at(top + 1).is_none());
    }

    #[test]
    fn ground_over_a_burrow_is_as_warm_as_the_ground_beside_it() {
        let mut world = crate::made::world(1, 1);
        world.prepare(8, 8);
        let top = world.chunks.column(8, 8).unwrap().top;
        // A tunnel right under the topmost block, 3 wide, and what's built on the ground.
        for (x, z) in (6..=10).flat_map(|x| (7..=9).map(move |z| (x, z))) {
            world.set(IVec3::new(x, top - 1, z), Block::Air);
        }
        let wall = IVec3::new(3, top + 1, 8);
        world.set(wall, Block::Dirt);
        world.change_ground(ChunkPos::new(0, 0));
        assert_eq!(world.chunks.column(8, 8).unwrap().top, top - 2, "its floor is the ground");
        let beside = world.chunks.column(8, 6).unwrap().layers[0];
        for z in [7, 8] {
            let roof = world.chunks.ground_at(IVec3::new(8, top, z)).unwrap();
            assert!((roof - beside).abs() < 1.0, "{roof} beside {beside}");
        }
        assert!(world.chunks.ground_at(IVec3::new(8, top - 1, 8)).is_none(), "there's air in it");
        assert!(world.chunks.ground_at(wall).is_none(), "it isn't in the ground");
        // Nor are planks over a hole.
        world.set(IVec3::new(8, top, 8), Block::Planks);
        assert!(world.chunks.ground_at(IVec3::new(8, top, 8)).is_none());
    }

    /// The sun warms the ground, but in the south, most of its heat goes into drying it.
    #[test]
    fn it_is_little_warmer_than_the_air_in_the_far_south_at_any_depth() {
        let p = Vec3::new(0.0, 60.0, SOUTH_RING as f32);
        let past = Past::new(1, 2.0 * YEAR);
        let air: Vec<_> = past.weather.iter().map(|w| w.at(p).temperature).collect();
        let mean = |all: &[f32]| all.iter().sum::<f32>() / all.len() as f32;
        let year = past.ground(p, false).history;
        for (i, depth) in MIDDLES.into_iter().enumerate() {
            let layer: Vec<_> = year.iter().map(|layers| layers[i]).collect();
            let warmer = mean(&layer) - mean(&air);
            assert!((0.0..3.0).contains(&warmer), "{warmer} degrees warmer at {depth}");
        }
    }
}
