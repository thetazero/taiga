//! Heat that radiates from flames, to whatever they can see, and from the sun, straight down.

use super::Heat;
use super::blocks::sections_touching;
use super::rooms::THICKEST_ROOF;
use crate::chunk::SIZE;
use crate::hands::{Step, march};
use crate::hash::HashMap;
use crate::places::{Places, same};
use crate::snow::DEEPEST;
use crate::sun::{feels_like, stays_in};
use crate::{Block, ChunkPos, Point, Weather, World};
use glam::{IVec3, Vec3};
use taiga_chunks::chunk_manager::heated::section_of;
use taiga_chunks::lookup::Lookup;
pub(crate) use taiga_matter::FIRE_HEAT;
pub(super) use taiga_matter::embers::RADIATED;
use taiga_matter::passing::{AIR_RESISTANCE, Material, lets_air_by, material};
pub(crate) use taiga_matter::torches::TORCH_HEAT;

/// The heat that the player gives off, per second. Animals are in `Kind::heat`.
pub(crate) const PLAYER_HEAT: f32 = 20.0;
/// How far that gets, in blocks. From a fire, there's hardly any left by then.
const RADIATES: f32 = 16.0;
/// How much of it each ray carries, per second, at most, unless that takes more rays than a campfire has: those go everywhere
/// closely enough, however much they carry.
const RAY: f32 = 3.6;
const MOST_RAYS: f32 = RADIATED * FIRE_HEAT / RAY;
/// They go elsewhere in each sweep. What things get is the average of about this many, so that it's steady: snow melts by
/// whether it's warm enough right then. With 10 times as many rays, always the same, it'd be no closer.
const AVERAGED: f32 = 20.0;
/// Heat that's too little to keep track of, per second.
const NEGLIGIBLE: f32 = 0.001;
/// The closest that something can be to a flame, in blocks.
const CLOSEST: f32 = 0.5;

/// How much of the heat of something with a flame it radiates. What's cold, like frost walkers and the breath of dragons,
/// radiates all of it: that's how it's felt outdoors, where there's no air to cool.
pub(super) fn radiates(heat: f32) -> f32 {
    if heat < 0.0 { heat } else { RADIATED * heat }
}

/// Something that radiates.
#[derive(Clone, Copy)]
pub(super) struct Flame {
    pub(super) at: Point,
    /// How much heat, per second. Less than 0 is cold.
    pub(super) radiates: f32,
}

/// The heat that each cell catches, per second, by what it ran into and where it came from, and whether that's snow.
pub(super) type Hits = HashMap<(IVec3, IVec3, bool), f32>;

/// What radiation ran into.
struct Hit {
    pub pos: IVec3,
    /// Where it came from.
    pub front: IVec3,
    /// Nothing but snow that lies there.
    pub snow: bool,
}

/// What a ray runs into in a cell that it goes through, if there's anything: what keeps air in, water or ice around what
/// doesn't, or the snow on the ground.
fn hit_by(world: &World, step: &Step, block: Block, from: impl Into<Vec3>, direction: Vec3) -> Option<Hit> {
    let from = from.into();
    let snow = world.snow_at(step.pos).filter(|&(_, packed)| !packed);
    let hits_snow = snow.is_some_and(|(layers, _)| {
        let lowest = from.y + direction.y * if direction.y < 0.0 { step.leaves } else { step.enters };
        lowest - (step.pos.y as f32) < f32::from(layers) / 8.0
    });
    let hits = || !lets_air_by(block) || world.around(step.pos, block).is_some();
    (hits_snow || hits()).then_some(Hit { pos: step.pos, front: step.front, snow: hits_snow })
}

/// What radiation of flames from a point runs into first.
fn first_hit(world: &World, from: impl Into<Vec3>, direction: Vec3, reach: f32) -> Option<Hit> {
    let from = from.into();
    let blocks = Lookup::new(&world.chunks);
    for step in march(from, direction, reach) {
        let block = blocks.at(step.pos)?;
        if let Some(hit) = hit_by(world, &step, block, from, direction) {
            return Some(hit);
        }
    }
    None
}

impl Flame {
    /// Add what each cell catches in a sweep to the average.
    fn shine(&self, world: &World, sweep: u32, hits: &mut Hits) {
        // Spread evenly over all directions, so that what something catches is as much as it looks big from there. Each
        // sweep's are in the gaps between the last ones': these two numbers leave the fewest.
        let along = (f64::from(sweep) * 0.754_877_666).fract() as f32;
        let turn = (f64::from(sweep) * 0.569_840_291).fract() as f32 * std::f32::consts::TAU;
        let golden = std::f32::consts::PI * (3.0 - 5f32.sqrt());
        let rays = (self.radiates.abs() / RAY).min(MOST_RAYS).ceil();
        for i in 0..rays as u32 {
            let y = 1.0 - 2.0 * (i as f32 + along) / rays;
            let (sin, cos) = (i as f32 * golden + turn).sin_cos();
            let direction = Vec3::new(cos, 0.0, sin) * (1.0 - y * y).sqrt() + Vec3::Y * y;
            if let Some(hit) = first_hit(world, self.at, direction, RADIATES) {
                *hits.entry((hit.pos, hit.front, hit.snow)).or_default() += self.radiates / rays / AVERAGED;
            }
        }
    }
}

/// Make what was hit before count for less, as another sweep's rays are added to the average. See `AVERAGED`.
fn fade(hits: &mut Hits) {
    hits.retain(|_, heat| {
        *heat *= 1.0 - 1.0 / AVERAGED;
        heat.abs() > NEGLIGIBLE
    });
}

/// How much of the heat that a block's face gets goes into it. The rest goes to the air in front.
fn goes_into(world: &World, p: IVec3, snow: bool) -> f32 {
    // It goes in at their mouth, and doesn't get out again.
    if world.at(p).is_some_and(Block::heats_through) {
        return 1.0;
    }
    let there = world.at(p).map(|block| world.around(p, block).unwrap_or(block));
    goes_into_of(there.and_then(material).filter(|_| !snow))
}

fn goes_into_of(material: Option<Material>) -> f32 {
    AIR_RESISTANCE / (AIR_RESISTANCE + material.map_or(0.0, Material::resistance))
}

impl Heat {
    /// How much warmer a body feels there for what radiates heat to it, in degrees.
    pub(crate) fn feels_warmer(&self, world: &World, weather: &Weather, body: impl Into<Point>) -> f32 {
        let body = body.into();
        self.radiation_at(world, body) + world.sun_on_body(weather, body)
    }

    /// How much warmer a body feels there because of flames it's in sight of, in degrees: the air would have to be that
    /// much warmer to pass it as much heat.
    pub fn radiation_at(&self, world: &World, body: impl Into<Point>) -> f32 {
        let body = body.into();
        self.radiation_of(world, body, |_| true)
    }

    /// The same for something that radiates cold. It would mostly feel its own, so it only feels what's warm.
    pub(crate) fn warm_radiation_at(&self, world: &World, body: impl Into<Point>) -> f32 {
        let body = body.into();
        self.radiation_of(world, body, |flame| flame.radiates > 0.0)
    }

    fn radiation_of(&self, world: &World, body: Point, counts: impl Fn(&&Flame) -> bool) -> f32 {
        let felt = |flame: &Flame| {
            let (to, distance) = (flame.at - body, flame.at.distance(body));
            let fire = flame.at.floor().as_ivec3();
            let blocked = || first_hit(world, body, to / distance, distance).is_some_and(|hit| !same(hit.pos, fire));
            if distance > RADIATES || (distance > CLOSEST && blocked()) {
                return 0.0;
            }
            // What passes through each block of a ball around it. A body only faces it with a quarter of its surface, as
            // balls do.
            let passes = flame.radiates / (4.0 * std::f32::consts::PI * distance.max(CLOSEST).powi(2));
            0.25 * feels_like(passes)
        };
        self.flames.iter().filter(counts).map(felt).sum()
    }

    /// The heat that something gets from flames, per second. If that's snow, all of it melts snow.
    pub(crate) fn caught(&self, p: IVec3) -> f32 {
        self.caught.get(&p).copied().unwrap_or(0.0)
    }

    /// How much warmer the air would have to be to melt snow as fast as flames do, by the top of it. However deep, what
    /// its sides catch melts it too.
    pub(crate) fn radiation_on_snow(&self, world: &World, top: IVec3) -> f32 {
        if self.caught.is_empty() {
            return 0.0;
        }
        let cells = (0..DEEPEST).map(|y| top - IVec3::Y * y).take_while(|&p| world.snow_at(p).is_some());
        feels_like(cells.map(|p| self.caught(p)).sum())
    }

    /// Let flames radiate. Returns what's left of that for the air, by cell: blocks that keep heat in better get hotter on
    /// their face, and so pass more of it on to the air in front.
    pub(super) fn shine(&mut self, world: &World) -> Places<IVec3, f32> {
        fade(&mut self.hits);
        // At first there's nothing to average, as after loading, so make up for the sweeps before: rooms would cool down.
        let sweeps = if self.sweeps == 0 { AVERAGED as u32 } else { 1 };
        for _ in 0..sweeps {
            self.sweeps = self.sweeps.wrapping_add(1);
            for flame in &self.flames {
                flame.shine(world, self.sweeps, &mut self.hits);
            }
        }
        self.caught.clear();
        let mut airs = Places::default();
        for (&(p, front, snow), &heat) in &self.hits {
            let into = goes_into(world, p, snow);
            *self.caught.entry(p).or_default() += heat * into;
            *airs.entry(front).or_default() += heat * (1.0 - into);
        }
        airs
    }

    /// Let the sun shine on what's simulated, and on rooms: on the first in each column that daylight doesn't get through, or water. Returns the
    /// heat that each block gets, per second, and that the air over it gets. What has snow on it gets none: that takes it.
    pub(super) fn shine_sun(&self, world: &World, weather: &Weather) -> [Places<IVec3, f32>; 2] {
        let [mut blocks, mut airs] = [Places::default(), Places::default()];
        let mut sections = sections_touching(self.in_rooms.iter().map(|(p, _)| p));
        // A thick roof may go up into the next.
        sections.extend(self.in_rooms.iter().map(|(&p, _)| section_of(p + IVec3::Y * THICKEST_ROOF)));
        sections.extend(self.blocks.sections.keys());
        for section in sections {
            // It's about as cloudy everywhere in one.
            let heat = weather.at((section * SIZE + SIZE / 2).as_vec3()).sun;
            let pos = ChunkPos::new(section.x, section.z);
            let Some(chunk) = world.chunk(pos).filter(|_| heat > 0.0) else { continue };
            for (x, z) in pos.columns() {
                let stops = |b: &Block| !b.lets_daylight_by() || b.is_water();
                let Some(y) = chunk.under_sky(x, z).iter().rposition(stops) else { continue };
                let p = IVec3::new(x, y as i32, z);
                let over = p + IVec3::Y;
                if section_of(p) != section || [p, over].iter().any(|&p| world.snow_at(p).is_some()) {
                    continue;
                }
                // The top of the ground dries, as in `ground.rs`. Roofs are dry, and what dries in a room stays in there, heat
                // and all.
                let dries = !self.in_rooms.contains_key(&over) && world.chunks.ground_at(p).is_some();
                let warm = self.heated.blocks.at(p).filter(|_| dries);
                let heat = heat * warm.map_or(1.0, stays_in);
                let into = goes_into(world, p, false);
                *blocks.entry(p).or_default() += heat * into;
                *airs.entry(over).or_default() += heat * (1.0 - into);
            }
        }
        [blocks, airs]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made;
    use taiga_chunks::chunk_manager::heated::cells;

    /// A world with nothing for a while around a cell in mid-air, and a flame there.
    fn lit() -> (World, IVec3, Heat) {
        let mut world = made::world(1, 2);
        let fire = world.prepare(0, 0).floor().as_ivec3() + IVec3::Y * 20;
        cells(-5, 6).for_each(|c| world.set(fire + c, Block::Air));
        let flames = vec![Flame { at: Point::from(fire.as_vec3() + 0.5), radiates: 100.0 }];
        (world, fire, Heat { flames, ..Heat::default() })
    }

    #[test]
    fn fires_radiate_most_of_their_heat_and_what_is_cold_all_of_it() {
        assert_eq!([100.0, 0.0, -100.0].map(radiates), [RADIATED * 100.0, 0.0, -100.0]);
    }

    #[test]
    fn cold_is_heat_with_a_minus_sign() {
        let (mut world, fire, mut heat) = lit();
        world.set(fire + IVec3::X * 3, Block::Planks);
        let at = fire.as_vec3() + 0.5 - Vec3::X * 2.0;
        let (airs, felt) = (heat.shine(&world), heat.radiation_at(&world, at));
        let caught = heat.caught;
        let flames = vec![Flame { radiates: -heat.flames[0].radiates, ..heat.flames[0] }];
        let mut heat = Heat { flames, ..Heat::default() };
        let colder = heat.shine(&world);
        assert!(felt > 0.0 && heat.radiation_at(&world, at) == -felt);
        assert!(!caught.is_empty() && caught.iter().all(|(p, h)| heat.caught(*p) == -h));
        assert!(!airs.is_empty() && airs.iter().all(|(p, h)| colder[p] == -h));
    }

    #[test]
    fn a_campfire_keeps_bodies_warm_in_the_cold_right_next_to_it_but_a_torch_does_not() {
        let (world, fire, mut heat) = lit();
        let mut feels = |burns: f32, away: f32| {
            heat.flames[0].radiates = RADIATED * burns;
            -15.0 + heat.radiation_at(&world, fire.as_vec3() + 0.5 + Vec3::X * away)
        };
        let [close, near, far] = [1.0, 2.0, 8.0].map(|away| feels(FIRE_HEAT, away));
        assert!(close > crate::vitals::COMFORTABLE && near < crate::vitals::COMFORTABLE, "{close} {near}");
        assert!(near > -10.0 && far < -13.0, "{near} {far}");
        assert!(feels(TORCH_HEAT, 1.0) < -10.0);
    }

    #[test]
    fn ice_around_a_post_catches_as_much_as_other_ice() {
        let caught = |block: Block| {
            let (mut world, fire, mut heat) = lit();
            let p = fire + IVec3::X * 3;
            world.set(p, Block::Water);
            world.set(p, block);
            world.freeze(p, Block::Ice);
            assert_eq!(world.ice_in(p), Some(Block::Ice));
            (0..50).for_each(|_| drop(heat.shine(&world)));
            heat.caught(p)
        };
        let (post, plain) = (caught(Block::Fence), caught(Block::Water));
        assert!(plain > 0.0 && (post / plain - 1.0).abs() < 0.01, "{post}, {plain}");
    }

    #[test]
    fn all_that_is_radiated_gets_somewhere_once() {
        for wall in [Block::Stone, Block::Clay, Block::Window] {
            let (mut world, fire, mut heat) = lit();
            for c in cells(-3, 4).filter(|c| c.abs().max_element() == 3) {
                world.set(fire + c, wall);
            }
            for _ in 0..200 {
                heat.shine(&world);
            }
            let airs = heat.shine(&world);
            let (walls, air) = (heat.caught.values().sum::<f32>(), airs.values().sum::<f32>());
            assert!((walls + air - 100.0).abs() < 1.0 && air > 0.0, "{wall:?}: {walls} {air}");
            let faces = [IVec3::X, IVec3::Y, IVec3::NEG_Z].map(|side| heat.caught(fire + side * 3));
            assert!(faces.iter().all(|f| *f > 2.0 * heat.caught(fire + IVec3::new(3, 2, 2))), "{faces:?}");
        }
    }

    #[test]
    fn what_is_caught_is_steady_and_the_same_on_all_sides() {
        let (mut world, fire, mut heat) = lit();
        heat.flames[0].radiates = RADIATED * FIRE_HEAT;
        for c in cells(-4, 5).filter(|c| c.abs().max_element() == 4) {
            world.set(fire + c, Block::Stone);
        }
        (0..200).for_each(|_| drop(heat.shine(&world)));
        let sides =
            [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z, IVec3::Y, IVec3::NEG_Y].map(|side| fire + side * 4);
        let mut all = Vec::new();
        for _ in 0..50 {
            heat.shine(&world);
            all.extend(sides.map(|p| heat.caught(p)));
        }
        let mean = all.iter().sum::<f32>() / all.len() as f32;
        assert!(all.iter().all(|h| (h / mean - 1.0).abs() < 0.25), "{mean} {all:?}");
        // It fades once the fire is out.
        heat.flames.clear();
        (0..200).for_each(|_| drop(heat.shine(&world)));
        assert!(heat.caught.is_empty());
    }

    /// Level ground, 9 blocks high in the air, with a roof of some block over it, and the heat that the sun gives each.
    fn sunlit(roof: Block, weather: &Weather) -> [f32; 2] {
        let mut world = made::world(1, 1);
        let p = world.prepare(8, 8).floor().as_ivec3();
        for (x, z) in (-4..=4).flat_map(|x| (-4..=4).map(move |z| (x, z))) {
            (0..60).for_each(|y| world.set(p + IVec3::new(x, y, z), Block::Air));
            world.set(p + IVec3::new(x, 9, z), Block::Dirt);
            world.set(p + IVec3::new(x, 12, z), roof);
        }
        let mut heat = Heat::default();
        heat.blocks.cover(&mut heat.heated.blocks, &world, &[], &[p + IVec3::Y * 10], &[], &[], weather);
        let [blocks, _] = heat.shine_sun(&world, weather);
        let mean = |y: i32| {
            let near = (-4..=4).flat_map(|x| (-4..=4).map(move |z| p + IVec3::new(x, y, z)));
            near.map(|p| blocks.get(&p).copied().unwrap_or(0.0)).sum::<f32>() / 81.0
        };
        [mean(9), mean(12)]
    }

    #[test]
    fn the_sun_shines_through_what_is_clear_and_not_at_night_or_through_clouds() {
        let at = |t: f64| (Weather::new(1, t), Weather::new(1, t).at(Vec3::Y * 80.0));
        let hours = || (0..24 * 24).map(|h| at(f64::from(h) / 24.0 * crate::DAY));
        let best =
            |a: &(Weather, crate::climate::Local), b: &(Weather, crate::climate::Local)| a.1.sun.total_cmp(&b.1.sun);
        let (sunny, here) = hours().max_by(best).expect("a year has hours");
        let (night, _) = hours().find(|w| w.0.sun().y < 0.0 && w.1.clouds == 0.0).expect("there are clear nights");
        let (cloudy, _) = hours().find(|w| w.0.sun().y > 0.5 && w.1.clouds == 1.0).expect("there are thick clouds");
        let into = |block: Block| goes_into_of(material(block)) * here.sun;
        let [ground, _] = sunlit(Block::Air, &sunny);
        assert!((ground / into(Block::Dirt) - 1.0).abs() < 0.1, "all of it, once: {ground} of {}", here.sun);
        for clear in [Block::Glass, Block::Window, Block::IceBlock, Block::SpruceLeaves] {
            assert_eq!(sunlit(clear, &sunny), [ground, 0.0], "{clear:?}");
        }
        let [under_planks, planks] = sunlit(Block::Planks, &sunny);
        assert!(under_planks == 0.0 && (planks / into(Block::Planks) - 1.0).abs() < 0.1, "{under_planks} {planks}");
        assert_eq!((sunlit(Block::Glass, &night), sunlit(Block::Glass, &cloudy)), ([0.0; 2], [0.0; 2]));
    }

    #[test]
    fn ground_near_fires_takes_in_less_of_the_sun_the_warmer_it_is_also_over_a_hole() {
        let mut world = made::world(1, 1);
        world.prepare(8, 8);
        let p = IVec3::new(8, world.ground(8, 8).expect("it's loaded"), 8);
        let weather = Weather::new(1, 1.5 * crate::DAY).forced(crate::climate::Forced::named("clear"));
        for is_hollow in [false, true] {
            if is_hollow {
                world.set(p - IVec3::Y, Block::Air);
                world.change_ground(ChunkPos::new(0, 0));
                assert!(world.chunks.column(p.x, p.z).is_some_and(|c| c.top < p.y));
            }
            let mut takes = |warm: f32| {
                let columns = &mut world.chunks.grounds.get_mut(&ChunkPos::new(0, 0)).expect("it's loaded");
                columns.iter_mut().for_each(|c| c.layers = [warm; _]);
                let mut heat = Heat::default();
                heat.blocks.cover(&mut heat.heated.blocks, &world, &[], &[p + IVec3::Y], &[], &[], &weather);
                heat.shine_sun(&world, &weather)[0].get(&p).copied().unwrap_or(0.0)
            };
            let (cold, warm) = (takes(0.0), takes(30.0));
            assert!(cold > 0.0 && (warm / cold / stays_in(30.0) - 1.0).abs() < 0.05, "{is_hollow}: {cold} {warm}");
        }
    }

    #[test]
    fn radiation_gets_weaker_with_distance_and_not_through_walls() {
        let (mut world, fire, heat) = lit();
        let at = |world: &World, x: f32| heat.radiation_at(world, fire.as_vec3() + 0.5 + Vec3::X * x);
        let (near, far) = (at(&world, 2.0), at(&world, 4.0));
        assert!(near > 0.0 && (near / far - 4.0).abs() < 0.01, "{near} {far}");
        for wall in [Block::Planks, Block::Bellows] {
            world.set(fire + IVec3::X * 3, wall);
            assert_eq!((at(&world, 2.0), at(&world, 4.0), at(&world, -4.0)), (near, 0.0, far), "{wall:?}");
        }
    }
}
