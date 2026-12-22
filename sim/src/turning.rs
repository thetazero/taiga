//! Axles, and the water wheels, windmills and steam engines that turn them.
//!
//! All that's on one axis without a gap is a shaft, which turns as one. Water that flows past the paddles of a wheel pushes
//! each along, and wind pushes on sails. What's pushed goes faster until it keeps up, and every part of a shaft rubs, so a
//! longer one takes more to turn. A shaft is stuck while there's something solid where a wheel on it turns, like ice.

use crate::block::{EngineSize, Turner};
use crate::chunk::{Chunk, ChunkPos};
use crate::chunk_manager::{ChunkEvent, ChunkListener};
use crate::engines::Engine;
use crate::heat::is_indoors;
use crate::places::{PlaceSet, Places};
use crate::{Block, Sim, TICK, Weather, World};
use glam::{IVec3, Vec3};
use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;

/// Ticks between looking at what pushes shafts.
const LOOK_TICKS: u32 = 10;
/// How far paddles and sails reach from the axis, in blocks.
pub const PADDLES: f32 = 1.45;
pub const SAILS: f32 = 3.4;
/// How hard a cell full of water pushes for each block per second that it's faster than the paddle in it. That of wind on
/// sails is for how far they are behind it, in radians per second.
const WATER_PUSH: f32 = 1.6;
const WIND_PUSH: f32 = 10.0;
/// How fast wind of 1 that blows along the axis turns sails that nothing holds back, in radians per second.
const SAIL_SPEED: f32 = 1.2;

impl Turner {
    /// How hard it is to get to turn, and to stop.
    fn inertia(self) -> f32 {
        match self {
            Turner::Axle => 0.2,
            Turner::WaterWheel => 5.0,
            Turner::Windmill => 15.0,
            Turner::Engine(EngineSize::Small) => 4.0,
            Turner::Engine(EngineSize::Medium) => 10.0,
            Turner::Engine(EngineSize::Large) => 25.0,
        }
    }

    /// How much it holds back what turns it.
    fn rubs(self) -> f32 {
        match self {
            Turner::Axle => 0.05,
            Turner::WaterWheel | Turner::Windmill | Turner::Engine(_) => 0.1,
        }
    }

    /// How far from the axis it reaches, if that's out of its cell.
    fn reach(self) -> Option<f32> {
        match self {
            Turner::Axle | Turner::Engine(_) => None,
            Turner::WaterWheel => Some(PADDLES),
            Turner::Windmill => Some(SAILS),
        }
    }

    /// The other cells that it turns through, from its own.
    fn sweeps(self, axis: IVec3) -> impl Iterator<Item = IVec3> {
        let reach = self.reach().unwrap_or(0.0);
        let cells = reach.ceil() as i32;
        let across = IVec3::Y.cross(axis);
        let all = (-cells..=cells).flat_map(move |a| (-cells..=cells).map(move |up| across * a + IVec3::Y * up));
        // By the corner that's the nearest.
        all.filter(move |d| *d != IVec3::ZERO && (d.as_vec3().abs() - 0.5).max(Vec3::ZERO).length() < reach)
    }
}

/// Where there's something that turns, in loaded chunks.
#[derive(Default)]
pub(crate) struct Turners {
    all: PlaceSet<IVec3>,
    /// Whether that's different from when shafts were last put together.
    changed: bool,
}

/// Whether a block is part of a shaft.
fn turns(block: Block) -> bool {
    block.turner().is_some() || block.engine().is_some()
}

impl Turners {
    pub(crate) fn change(&mut self, p: IVec3, before: Block, after: Block) {
        if before == after || !(turns(before) || turns(after)) {
            return;
        }
        if turns(after) {
            self.all.insert(p);
        } else {
            self.all.remove(&p);
        }
        self.changed = true;
    }

    #[cfg(test)]
    pub(crate) fn places(&self) -> impl Iterator<Item = &IVec3> {
        self.all.iter()
    }

    pub(crate) fn find_in(&mut self, pos: ChunkPos, chunk: &Chunk) {
        for (i, _) in chunk.filled().filter(|(_, block)| turns(*block)) {
            self.all.insert(Chunk::cell(pos, i));
            self.changed = true;
        }
    }
}

impl ChunkListener for Turners {
    fn hear(&mut self, events: &[ChunkEvent]) {
        let before = self.all.len();
        self.all.hear(events);
        self.changed |= self.all.len() != before;
    }
}

/// What turns a shaft.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
struct Power {
    push: f32,
    /// How much that gets less for each radian per second that it turns.
    drag: f32,
    rubs: f32,
    inertia: f32,
    is_stuck: bool,
}

/// How fast something still is that rubs by this much. So nothing moves until it's pushed harder than it rubs.
pub(crate) fn rubbed(speed: f32, by: f32) -> f32 {
    speed.signum() * (speed.abs() - by).max(0.0)
}

impl Power {
    /// How fast what turns this fast does a tick later, in radians per second.
    fn turn(&self, speed: f32) -> f32 {
        if self.is_stuck || self.inertia == 0.0 {
            return 0.0;
        }
        let part = TICK / self.inertia;
        let speed = (speed + self.push * part) / (1.0 + self.drag * part);
        rubbed(speed, self.rubs * part)
    }

    /// Add what water does that flows like this, in a cell that's so full of it, to a paddle that's that far from the axis.
    fn add_water(&mut self, axis: IVec3, paddle: IVec3, velocity: Vec3, full: f32) {
        self.push += WATER_PUSH * full * velocity.dot(axis.cross(paddle).as_vec3());
        self.drag += WATER_PUSH * full * paddle.length_squared() as f32;
    }

    /// Add what wind does that blows this way and hard on sails, of which that share is out in it.
    fn add_wind(&mut self, axis: IVec3, blows: Vec3, share: f32) {
        self.push += WIND_PUSH * share * SAIL_SPEED * blows.dot(axis.as_vec3());
        // Air holds them back all the same when it's still.
        self.drag += WIND_PUSH;
    }

    /// Add what a burning engine does to a shaft that turns this fast: it goes along, whichever way that is.
    fn add_engine(&mut self, size: EngineSize, speed: f32) {
        let (push, drag) = size.push();
        self.push += if speed < 0.0 { -push } else { push };
        self.drag += drag;
    }
}

/// Axles and wheels that turn together.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Shaft {
    /// The end of it that's the least far along its axis, and how many blocks long it is.
    pub from: IVec3,
    pub long: i32,
    along_x: bool,
    /// How far around it is, in radians, and how many of those it goes in a second: to the right, looking along the axis.
    angle: f32,
    previous_angle: f32,
    pub speed: f32,
    #[serde(skip)]
    power: Power,
}

impl Shaft {
    pub fn axis(&self) -> IVec3 {
        if self.along_x { IVec3::X } else { IVec3::Z }
    }

    pub fn cells(&self) -> impl Iterator<Item = IVec3> {
        let (from, axis) = (self.from, self.axis());
        (0..self.long).map(move |i| from + axis * i)
    }

    /// How far around it is, `t` (0 to 1) of the way from the last tick to this one.
    pub fn turned(&self, t: f32) -> f32 {
        self.previous_angle + (self.angle - self.previous_angle) * t
    }

    pub(crate) fn hold_still(&mut self) {
        self.previous_angle = self.angle;
    }

    fn tick(&mut self) {
        self.speed = self.power.turn(self.speed);
        self.previous_angle = self.angle;
        self.angle += self.speed * TICK;
        if self.angle.abs() > TAU {
            let around = TAU * self.angle.signum();
            (self.angle, self.previous_angle) = (self.angle - around, self.previous_angle - around);
        }
    }
}

type Engines = Places<IVec3, Engine>;

impl World {
    /// What turns in a cell, and around which axis.
    pub fn turner_at(&self, p: IVec3, engines: &Engines) -> Option<(Turner, IVec3)> {
        let block = self.at(p)?;
        match block.engine() {
            Some(size) => Some((Turner::Engine(size), engines.get(&p)?.way.abs())),
            None => Some((block.turner()?, block.axis())),
        }
    }

    fn turner_along(&self, p: IVec3, axis: IVec3, engines: &Engines) -> Option<Turner> {
        self.turner_at(p, engines).filter(|t| t.1 == axis).map(|t| t.0)
    }

    /// Whether nothing solid is in the way of a block that turns, if it's put there.
    pub(crate) fn lets_turn(&self, p: IVec3, block: Block) -> bool {
        let Some(turner) = block.turner() else { return true };
        !turner.sweeps(block.axis()).any(|d| self.at(p + d).is_some_and(Block::is_solid))
    }

    /// Put shafts together from what's there. They go on like those that they were part of, on average.
    fn join_shafts(&self, old: &[Shaft], engines: &Engines) -> Vec<Shaft> {
        let was: Places<IVec3, &Shaft> = old.iter().flat_map(|s| s.cells().map(move |p| (p, s))).collect();
        let mut starts: Vec<(IVec3, IVec3)> = Vec::new();
        for &p in self.turners.all.iter() {
            let Some((_, axis)) = self.turner_at(p, engines) else { continue };
            if self.turner_along(p - axis, axis, engines).is_none() {
                starts.push((p, axis));
            }
        }
        starts.sort_unstable_by_key(|(p, _)| p.to_array());
        let join = |(from, axis): (IVec3, IVec3)| {
            let parts = (0..).map(|i| from + axis * i).map_while(|p| Some((p, self.turner_along(p, axis, engines)?)));
            let (mut long, mut inertia, mut momentum) = (0, 0.0, 0.0);
            let mut first: Option<&Shaft> = None;
            for (p, turner) in parts {
                long += 1;
                inertia += turner.inertia();
                if let Some(&old) = was.get(&p).filter(|old| old.axis() == axis) {
                    momentum += turner.inertia() * old.speed;
                    first = first.or(Some(old));
                }
            }
            let (angle, previous_angle, power) =
                first.map_or_else(Default::default, |old| (old.angle, old.previous_angle, old.power));
            let speed = momentum / inertia;
            Shaft { from, long, along_x: axis == IVec3::X, angle, previous_angle, speed, power }
        };
        starts.into_iter().map(join).collect()
    }

    /// How water goes in a cell, and how full of it that is. None where it isn't known, as that's too far from players.
    fn water_past(&self, p: IVec3) -> Option<(Vec3, f32)> {
        if !self.at(p).is_some_and(Block::is_water) {
            return Some((Vec3::ZERO, 0.0));
        }
        self.flow.pool_at(p)?;
        // Big lakes stand still.
        Some((self.flowing(p).map_or(Vec3::ZERO, |f| f.velocity), self.fill(p)))
    }

    /// None if it isn't known.
    fn power_of(&self, shaft: &Shaft, weather: &Weather, engines: &Engines) -> Option<Power> {
        let axis = shaft.axis();
        let mut power = Power::default();
        for (p, turner) in shaft.cells().filter_map(|p| Some((p, self.turner_along(p, axis, engines)?))) {
            power.rubs += turner.rubs();
            power.inertia += turner.inertia();
            power.is_stuck |= turner.sweeps(axis).any(|d| self.at(p + d).is_some_and(Block::is_solid));
            match turner {
                Turner::Axle => {}
                Turner::WaterWheel => {
                    for paddle in turner.sweeps(axis) {
                        let (velocity, full) = self.water_past(p + paddle)?;
                        power.add_water(axis, paddle, velocity, full);
                    }
                }
                Turner::Windmill => {
                    let across = IVec3::Y.cross(axis);
                    let tips = [across, -across, IVec3::Y, -IVec3::Y].map(|way| p + way * SAILS as i32);
                    let share = tips.iter().filter(|&&tip| !is_indoors(self, tip)).count() as f32 / tips.len() as f32;
                    power.add_wind(axis, weather.blows(p.as_vec3() + 0.5), share);
                }
                Turner::Engine(size) => {
                    if engines.get(&p).is_some_and(Engine::burns) {
                        power.add_engine(size, shaft.speed);
                    }
                }
            }
        }
        power.rubs += shaft.drives(self).filter_map(|driven| driven.block.drags()).sum::<f32>();
        Some(power)
    }
}

impl Sim {
    pub(crate) fn tick_shafts(&mut self) {
        let changed = std::mem::take(&mut self.world.turners.changed);
        if changed {
            self.shafts = self.world.join_shafts(&self.shafts, &self.engines);
        }
        if self.shafts.is_empty() {
            return;
        }
        if changed || self.ticks.is_multiple_of(LOOK_TICKS) {
            let weather = self.weather();
            for shaft in &mut self.shafts {
                shaft.power = self.world.power_of(shaft, &weather, &self.engines).unwrap_or(shaft.power);
            }
        }
        self.shafts.iter_mut().for_each(Shaft::tick);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How fast it turns in the end.
    fn settles(power: Power) -> f32 {
        (0..6000).fold(0.0, |speed, _| power.turn(speed))
    }

    /// Of a wheel around z whose lowest paddles are in water that flows along x, with so many axles.
    fn in_river(speed: f32, axles: f32) -> Power {
        let mut power = Power { rubs: 0.1 + 0.05 * axles, inertia: 5.0, ..Power::default() };
        for x in -1..=1 {
            power.add_water(IVec3::Z, IVec3::new(x, -1, 0), Vec3::X * speed, 1.0);
        }
        power
    }

    #[test]
    fn water_turns_a_wheel_the_way_it_flows() {
        let speed = settles(in_river(1.0, 3.0));
        // Its lowest paddle goes along x, no faster than the water.
        let paddle = IVec3::Z.as_vec3().cross(Vec3::NEG_Y) * speed;
        assert!(paddle.x > 0.3 && paddle.x < 1.0, "{paddle}");
        assert!((settles(in_river(-1.0, 3.0)) + speed).abs() < 1e-3);
        assert!(settles(in_river(1.0, 20.0)) < speed);
        assert_eq!(settles(in_river(0.2, 20.0)), 0.0, "it's too long for that");
        assert_eq!(settles(Power { is_stuck: true, ..in_river(1.0, 3.0) }), 0.0);
    }

    #[test]
    fn a_wheel_that_is_all_under_water_stands_still() {
        let mut power = Power { inertia: 5.0, ..Power::default() };
        Turner::WaterWheel.sweeps(IVec3::Z).for_each(|paddle| power.add_water(IVec3::Z, paddle, Vec3::X, 1.0));
        assert_eq!(settles(power), 0.0);
    }

    #[test]
    fn wind_turns_sails_that_face_it() {
        let of = |axis: IVec3, blowing: f32, share: f32| {
            let mut power = Power { rubs: 0.3, inertia: 15.0, ..Power::default() };
            power.add_wind(axis, Vec3::X * blowing, share);
            settles(power)
        };
        assert!(of(IVec3::X, 1.0, 1.0) > 1.0);
        assert!(of(IVec3::Z, 1.0, 1.0) < 0.3 * of(IVec3::X, 1.0, 1.0));
        assert!((of(IVec3::X, -1.0, 1.0) + of(IVec3::X, 1.0, 1.0)).abs() < 1e-3, "it turns the other way");
        assert_eq!((of(IVec3::X, 0.0, 1.0), of(IVec3::X, 1.0, 0.0)), (0.0, 0.0));
    }

    #[test]
    fn bigger_engines_turn_more_and_go_along_with_what_turns() {
        // With this much rubbing on a shaft.
        let of = |size: EngineSize, rubs: f32, from: f32| {
            let mut power = Power { rubs, inertia: 5.0, ..Power::default() };
            power.add_engine(size, from);
            settles(power)
        };
        let [small, medium, large] = EngineSize::ALL.map(|size| of(size, 4.0, 0.0));
        assert!(0.0 < small && small < medium && medium < large, "{small} {medium} {large}");
        assert_eq!(of(EngineSize::Small, 10.0, 0.0), 0.0);
        assert!(of(EngineSize::Medium, 10.0, 0.0) > 0.5);
        assert_eq!(of(EngineSize::Small, 1.0, -0.1), -of(EngineSize::Small, 1.0, 0.1));
    }

    #[test]
    fn wheels_turn_through_what_they_reach() {
        for axis in [IVec3::X, IVec3::Z] {
            let cells = |turner: Turner| turner.sweeps(axis).inspect(|d| assert_eq!(d.dot(axis), 0)).count();
            assert_eq!([Turner::Axle, Turner::WaterWheel, Turner::Windmill].map(cells), [0, 8, 44]);
        }
    }

    #[test]
    fn what_is_on_one_axis_turns_together() {
        let (mut world, none) = (crate::made::world(1, 1), Engines::default());
        world.prepare(0, 0);
        let at = |x: i32, z: i32| IVec3::new(x, 300, z);
        for (p, block) in [
            (at(0, 0), Block::AxleX),
            (at(1, 0), Block::WaterWheelX),
            (at(2, 0), Block::AxleX),
            // Past a gap, across it, and beside it.
            (at(4, 0), Block::AxleX),
            (at(5, 0), Block::Axle),
            (at(0, 1), Block::AxleX),
        ] {
            world.set(p, block);
        }
        let mut shafts = world.join_shafts(&[], &none);
        let of = |shafts: &[Shaft]| shafts.iter().map(|s| (s.from, s.long)).collect::<Vec<_>>();
        assert_eq!(of(&shafts), [(at(0, 0), 3), (at(0, 1), 1), (at(4, 0), 1), (at(5, 0), 1)]);
        shafts[0].speed = 1.0;
        // Closing the gap, the one that stood still slows the other down a bit.
        world.set(at(3, 0), Block::AxleX);
        let joined = world.join_shafts(&shafts, &none);
        assert_eq!(of(&joined)[0], (at(0, 0), 5));
        assert!(joined[0].speed > 0.9 && joined[0].speed < 1.0, "{}", joined[0].speed);
        world.set(at(1, 0), Block::Air);
        assert_eq!(world.join_shafts(&joined, &none).len(), 4);
    }
}
