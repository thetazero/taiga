//! Trains: engine cars and the cars they pull, which roll on `rails` as `sleds` with wheels do. They couple when they touch,
//! and then move as one, each as far along the rails as the others. A cart by itself moves as a train of one.
//!
//! An engine car has room for a medium steam engine, and goes nowhere by itself without one. That's the same as one that's
//! built into the world: it burns as fast, does as much work and gives off the rest as heat. What it has to do for that is
//! pull the weight of all that's in the train, over rails that resist it, and up slopes.
//!
//! Cars are wider than their rails. They need a gap that's three blocks wide, and as high for an engine car or who's in one,
//! and stop where there's none. Snow isn't in their way: they plow what's too deep for them.

use crate::block::EngineSize;
use crate::body::{Body, InSnow};
use crate::engines::beats;
use crate::falling::GRAVITY;
use crate::places::same;
use crate::rails::Rolled;
use crate::sleds::{ALONG, STARTS, STEERS, Sled, pushed_off, rolls_on, slows};
use crate::{Block, Item, Point, Sim, Sound, TICK, World};
use glam::{IVec3, Vec3};
use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;

/// The engine that fits.
pub const ENGINE: EngineSize = EngineSize::Medium;
/// How far a train goes while its engine turns by a radian, in blocks.
pub const GEAR: f32 = 4.0;
/// How far a unit of work, as in `engines`, moves a weight of 1 against all of its weight, in blocks.
const LIFTS: f32 = 60.0;
/// How much of its weight is felt as well when a train brakes: enough to stand on a slope.
const BRAKES: f32 = 0.55;
/// How far apart two ends can be for a click to couple them, in blocks, and how far two that are coupled get on bends.
const REACHES: f32 = 0.6;
const BENDS: f32 = 2.0;
/// How much coupled cars catch up on each other in a tick, in blocks, until they're as far apart as they should be.
const CATCHES_UP: f32 = 0.03;
/// Both ends of a car: where they are along it, and what they're called in `Sled::links`.
const ENDS: [f32; 2] = [1.0, -1.0];
/// Where along a car it's looked at what it hits, in blocks from its middle: no further apart than blocks are.
const ALONG_IT: [f32; 5] = [-1.6, -0.8, 0.0, 0.8, 1.6];
/// How far that is to its sides, how wide what's looked at is around there, and how low: what's lower goes under its floor.
const BESIDE: f32 = 0.8;
const AROUND: f32 = 0.3;
const UNDER: f32 = 0.8;
/// How high it is to what it hits, and the same of an engine car, or with someone in it: less than three blocks from the ground.
const HIGH: f32 = 1.5;
pub const HIGHEST: f32 = 2.8;
/// Where the top of an engine car's chimney is.
pub const CHIMNEY: Vec3 = Vec3::new(0.0, 2.52, -1.38);
/// How many layers of snow there's room for under its floor.
const UNDER_FLOOR: u8 = 3;
const FRONT: usize = 0;
const BACK: usize = 1;

/// How an end of a car is.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Link {
    /// It couples with what it touches.
    #[default]
    Open,
    Coupled,
    /// It was uncoupled, and only couples again after it was apart from others.
    Loose,
}

/// The steam engine in an engine car.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Motor {
    /// As in `Engine`.
    pub fuel: f32,
    /// How far around it was a tick ago, and is now, in radians.
    turned: [f32; 2],
}

impl Sled {
    /// Where the smoke of its engine comes out, `t` (0 to 1) of the way from the last tick to this one.
    pub fn chimney(&self, t: f32) -> Point {
        self.drawn(t).0 + self.turned(t) * CHIMNEY
    }
}

impl Motor {
    pub fn new(fuel: f32) -> Self {
        Self { fuel, turned: [0.0; 2] }
    }

    pub fn burns(&self) -> bool {
        self.fuel > 0.0
    }

    /// How far around it is, `t` (0 to 1) of the way from the last tick to this one.
    pub fn turned(&self, t: f32) -> f32 {
        self.turned[0] + (self.turned[1] - self.turned[0]) * t
    }

    /// How fast it turns, in radians per second.
    fn speed(&self) -> f32 {
        (self.turned[1] - self.turned[0]) / TICK
    }

    /// The heat that it gives off, per second.
    pub(crate) fn heat(&self) -> f32 {
        if self.burns() { ENGINE.heat(self.speed()) } else { 0.0 }
    }

    /// Turn as a train that goes so far turns it, and burn. Returns whether it lets out steam.
    fn tick(&mut self, went: f32) -> bool {
        let from = self.turned[1].rem_euclid(TAU);
        self.turned = [from, from + went / GEAR];
        let lets_out = self.burns() && beats(from, self.turned[1]);
        self.fuel = (self.fuel - TICK * ENGINE.burns()).max(0.0);
        lets_out
    }
}

/// How much weight an engine pulls straight up when the train goes this fast the way that it pushes.
fn pulls(speed: f32) -> f32 {
    let (push, drag) = ENGINE.push();
    ((push - drag * speed.max(0.0) / GEAR) * LIFTS / GEAR).max(0.0)
}

/// What a train feels where it is: how much slower the slopes that it's on make it in a tick, the way it's headed, and how
/// much of its weight the rails resist.
#[derive(Clone, Copy)]
struct Ground {
    slows: f32,
    resists: f32,
}

/// How fast a train goes after another tick in which so many engines push it.
fn driven(speed: f32, engines: f32, weight: f32, ground: Ground) -> f32 {
    let held = ground.slows.max(0.0) + GRAVITY * TICK * ground.resists;
    // Steam is let in slowly enough that the wheels don't slip.
    let faster = (engines * pulls(speed) / weight * GRAVITY * TICK).min(STARTS * TICK + held);
    rolls_on(speed + faster, ground.slows, ground.resists)
}

fn braked(speed: f32, ground: Ground) -> f32 {
    let speed = speed - ground.slows;
    let slower = GRAVITY * TICK * (ground.resists + BRAKES);
    speed.signum() * (speed.abs() - slower).max(0.0)
}

/// To the right of where something goes.
fn right(way: Vec3) -> Vec3 {
    way.cross(Vec3::Y)
}

/// A direction to roll to, with what's to the side counting for more at junctions.
fn towards(way: Vec3, to: Vec3) -> Vec3 {
    way + (to - way * to.dot(way)) * STEERS
}

/// How far it is along the rails to another car, if one that goes `way` gets there within so many blocks, and which way it
/// goes there.
fn along_rails(world: &World, from: &Sled, way: Vec3, to: Point, within: f32) -> Option<(f32, Vec3)> {
    let apart = (to - from.pos).with_y(0.0);
    if apart.length() > within {
        return None;
    }
    let way = towards(way, apart.normalize_or_zero());
    let mut far = apart.length();
    for _ in 0..8 {
        let rolled = world.roll(from.on_wheels(), way, far)?;
        let off = to - rolled.pos;
        let further = off.dot(rolled.way);
        if further.abs() < 0.005 {
            return (off.length() < 0.2).then_some((far, rolled.way));
        }
        far += further;
        if !(0.0..=within).contains(&far) {
            return None;
        }
    }
    None
}

/// Two that are close to each other on the same rails: how far apart they are, and which way it goes on from one to the
/// other, at each of them.
struct Contact {
    far: f32,
    ways: [Vec3; 2],
}

fn contact(world: &World, a: &Sled, b: &Sled, within: f32) -> Option<Contact> {
    let to = b.pos - a.pos;
    if to.length() > within {
        return None;
    }
    if !a.kind.couples() && !b.kind.couples() {
        return Some(Contact { far: to.length(), ways: [to.with_y(0.0).normalize_or(Vec3::X); 2] });
    }
    // Long ones may be on rails side by side, and are further apart around a bend than straight across it.
    ENDS.into_iter().find_map(|side| {
        let way = world.on_rails(a.pos)?.along(a.facing() * side).0;
        let (far, there) = along_rails(world, a, way, b.pos, within)?;
        Some(Contact { far, ways: [way, there] })
    })
}

/// How far apart two are when they touch, from middle to middle.
fn touch(a: &Sled, b: &Sled) -> f32 {
    a.half() + b.half()
}

/// Cars that are coupled, from its head on, and whether the front of each is towards that.
pub(crate) struct Train(Vec<(usize, bool)>);

/// How far a train got.
struct Moved {
    far: f32,
    goes_on: bool,
}

impl Train {
    pub fn cars(&self) -> impl Iterator<Item = usize> {
        self.0.iter().map(|car| car.0)
    }

    pub fn is_lone(&self) -> bool {
        self.0.len() == 1
    }

    /// Of all its cars, with what's on them.
    fn weight(&self, sleds: &[Sled]) -> f32 {
        self.cars().map(|i| sleds[i].weight()).sum()
    }

    /// Which way a car goes when the train goes on towards its head. One by itself has none, and goes either way.
    fn ahead(&self, sleds: &[Sled], car: usize) -> Vec3 {
        let is_forwards = self.0.iter().any(|&(i, forwards)| i == car && forwards);
        sleds[car].facing() * if is_forwards { 1.0 } else { -1.0 }
    }

    /// Roll along the rails, so that one of its cars goes some way. The first of them goes so much to the side at junctions,
    /// and the others go after it.
    fn roll(&self, sleds: &mut [Sled], world: &World, (car, way): (usize, Vec3), far: f32, aside: f32) -> Moved {
        let forwards = self.is_lone() || self.ahead(sleds, car).dot(way) > 0.0;
        let turn = if forwards { 1.0 } else { -1.0 };
        let mut order: Vec<_> = self.cars().collect();
        if !forwards {
            order.reverse();
        }
        let ways: Vec<_> = order.iter().map(|&i| self.ahead(sleds, i) * turn).collect();
        let first = if self.is_lone() { way } else { ways[0] };
        let stays = Moved { far: 0.0, goes_on: false };
        let leader = &sleds[order[0]];
        let Some(led) = leader.rolled(world, first + right(first) * aside * STEERS, far) else { return stays };
        let went = if led.goes_on { far } else { (led.pos - leader.pos).with_y(0.0).length().min(far) };
        let goes_on = led.goes_on;
        let mut rolled = vec![led];
        for (n, pair) in order.windows(2).enumerate() {
            let (before, car) = (&sleds[pair[0]], &sleds[pair[1]]);
            let (way, want) = (ways[n + 1], touch(before, car));
            let apart = along_rails(world, car, way, before.pos, want + 1.5).map_or(want, |found| found.0);
            let step = (went + (apart - want).clamp(-CATCHES_UP, CATCHES_UP)).max(0.0);
            let to = (before.pos - car.pos).with_y(0.0).normalize_or_zero();
            match car.rolled(world, towards(way, to), step) {
                // Who's in it can't get through there.
                Some(rolled) if step > 0.0 && !rolled.goes_on && rolled.pos == car.pos => return stays,
                Some(to) => rolled.push(to),
                None => return stays,
            }
        }
        for ((i, was), Rolled { pos, way, .. }) in order.into_iter().zip([&[first], &ways[1..]].concat()).zip(rolled) {
            // It may have been moved back from where it's going.
            let speed = sleds[i].rolling.length() * sleds[i].rolling.dot(was).signum();
            (sleds[i].pos, sleds[i].rolling) = (pos, way * speed);
        }
        Moved { far: went, goes_on }
    }

    /// Go on this fast, where one of its cars goes some way.
    fn go_on(&self, sleds: &mut [Sled], world: &World, (car, way): (usize, Vec3), speed: f32) {
        let turn = if self.ahead(sleds, car).dot(way) > 0.0 { 1.0 } else { -1.0 };
        for i in self.cars() {
            let way = if self.is_lone() { way } else { self.ahead(sleds, i) * turn };
            let spot = world.on_rails_towards(sleds[i].pos, way);
            sleds[i].rolling = spot.map_or(Vec3::ZERO, |spot| spot.along(way).0 * speed);
        }
    }

    /// What it does by itself, or as who's in it wants. `weighs` is how much each car does with all that it pushes.
    fn tick(&self, sleds: &mut [Sled], world: &World, wanted: &[Vec3], weighs: &[f32]) {
        let head = self.0[0].0;
        let way_of = |sleds: &[Sled], i: usize| {
            let (rolling, wanted) = (sleds[i].rolling, wanted[i]);
            match self.is_lone() {
                true if rolling != Vec3::ZERO => rolling,
                true if wanted != Vec3::ZERO => wanted,
                _ => self.ahead(sleds, i),
            }
        };
        let (weight, mut moves) = (self.weight(sleds), 0.0);
        let mut ground = Ground { slows: 0.0, resists: 0.0 };
        let mut ways = Vec::new();
        for i in self.cars() {
            let way = way_of(sleds, i);
            let Some(spot) = world.on_rails_towards(sleds[i].pos, way) else { return };
            let (way, slope) = spot.along(way);
            let car = &mut sleds[i];
            (car.pos, car.velocity.y, car.on_ground) = (spot.pos(), 0.0, true);
            let weighs = car.weight();
            moves += weighs * car.rolling.dot(way);
            ground.slows += weighs * slows(slope);
            ground.resists += weighs * world.rails_resist(spot.cell);
            ways.push((i, way));
        }
        (ground.slows, ground.resists) = (ground.slows / weight, ground.resists / weight);
        let mut speed = moves / weight;
        let in_engine = ways.iter().copied().find(|&(i, _)| sleds[i].kind.is_engine() && sleds[i].rider.is_some());
        let has_engine = self.cars().any(|i| sleds[i].kind.is_engine());
        let mut aside = 0.0;
        if let Some((i, way)) = in_engine {
            let wants = wanted[i].dot(way);
            aside = wanted[i].dot(right(way));
            if wants.abs() > ALONG {
                let side = wants.signum();
                let there = Ground { slows: ground.slows * side, ..ground };
                let engines = self.cars().filter(|&i| sleds[i].motor.is_some_and(|motor| motor.burns())).count();
                speed = side
                    * if speed * side < -0.01 {
                        braked(speed * side, there)
                    } else {
                        driven(speed * side, engines as f32, weight, there)
                    };
            } else {
                speed = rolls_on(speed, ground.slows, ground.resists);
            }
        } else if has_engine {
            // Its brakes are on while nobody's there.
            speed = braked(speed, ground);
        } else {
            let (i, way) = ways[0];
            if self.is_lone() && sleds[i].kind.is_pushed_by_rider() && wanted[i].dot(way).abs() > ALONG {
                let side = wanted[i].dot(way).signum();
                aside = wanted[i].dot(right(way));
                let slows = ground.slows * side;
                let most = sleds[i].ridden_at_most(world, weighs[i], way * side);
                speed = side * pushed_off(speed * side, most, slows, ground.resists);
            }
            speed = rolls_on(speed, ground.slows, ground.resists);
        }
        let way = ways[0].1 * if speed < 0.0 { -1.0 } else { 1.0 };
        let aside = if speed < 0.0 { -aside } else { aside };
        for &(i, way) in &ways {
            sleds[i].rolling = way * speed;
        }
        if speed != 0.0 || !self.is_lone() {
            let moved = self.roll(sleds, world, (head, way), speed.abs() * TICK, aside);
            if !moved.goes_on {
                self.cars().for_each(|i| sleds[i].rolling = Vec3::ZERO);
            }
        }
    }
}

impl Sled {
    /// What's in the way of a car if it's somewhere on rails, at its sides, over it or where it is.
    pub(crate) fn hits(&self, world: &World, pos: Point, is_high: bool) -> Vec<IVec3> {
        let height = if is_high { HIGHEST } else { HIGH } - UNDER;
        let along = ALONG_IT.into_iter().filter_map(|by| self.along(world, pos, by));
        let places =
            along.flat_map(|Rolled { pos, way, .. }| [-1.0, 0.0, 1.0].map(|side| pos + right(way) * side * BESIDE));
        let touched = places.flat_map(|p| {
            let body =
                Body { pos: p + Vec3::Y * UNDER, width: AROUND, height, in_snow: InSnow::Solid, fits_flaps: false };
            body.touched(&world.chunks)
        });
        touched.filter(|&p| world.at(p).is_some_and(|block| block.is_solid() && !block.is_snow())).collect()
    }

    /// Whether a car would hit something there. What was put where it already is doesn't hold it.
    pub(crate) fn runs_into(&self, world: &World, pos: Point) -> bool {
        let hits = self.hits(world, pos, self.is_high());
        if hits.is_empty() {
            return false;
        }
        let already = self.hits(world, self.pos, self.is_high());
        hits.iter().any(|p| !already.iter().any(|q| same(*p, *q)))
    }

    pub(crate) fn has_room_for_rider(&self, world: &World) -> bool {
        self.hits(world, self.pos, true).is_empty()
    }

    /// Whether something is behind the end of the rails, where a car's end would be if it's there.
    pub(crate) fn is_stopped(&self, world: &World, pos: Point, way: Vec3) -> bool {
        let body = self.on_wheels();
        let end = world.roll(Body { pos, ..body }, way, self.frame().1.z - body.width / 2.0);
        end.is_some_and(|end| end.is_stopped)
    }

    /// Where one of its ends is.
    fn end(&self, end: usize) -> Point {
        self.middle() + self.turned(1.0) * (Vec3::NEG_Z * ENDS[end] * self.half())
    }

    /// Which of its ends is towards there.
    fn end_to(&self, way: Vec3) -> usize {
        if self.facing().dot(way) > 0.0 { FRONT } else { BACK }
    }
}

/// The end of another car that's closest to this one's, if one is within so many blocks.
fn next_to(sleds: &[Sled], (car, end): (usize, usize), within: f32, coupled: bool) -> Option<(usize, usize)> {
    let at = sleds[car].end(end);
    let others = sleds.iter().enumerate().filter(|&(i, sled)| i != car && sled.kind.couples());
    let near = others.filter(|(_, sled)| sled.pos.distance(at) < 4.0);
    let ends = near.flat_map(|(i, sled)| [FRONT, BACK].map(|end| (i, end, sled)));
    let ends = ends.filter(|&(_, end, sled)| !coupled || sled.links[end] == Link::Coupled);
    let far = ends.map(|(i, end, sled)| (i, end, sled.end(end).distance(at))).filter(|found| found.2 < within);
    far.min_by(|a, b| a.2.total_cmp(&b.2)).map(|(i, end, _)| (i, end))
}

impl World {
    /// Make room in the snow for a car, so that it isn't higher than its floor.
    pub(crate) fn plow(&mut self, car: &Sled) {
        for by in ALONG_IT {
            let Some(Rolled { pos, way, .. }) = car.along(self, car.pos, by) else { continue };
            for side in [-1.0, 0.0, 1.0] {
                let base = (pos + right(way) * side * BESIDE).floor().as_ivec3();
                for (y, stays) in [(2, 0), (1, 0), (0, UNDER_FLOOR)] {
                    let cell = base + IVec3::Y * y;
                    while let Some((layers, false)) = self.layers_at(cell).filter(|snow| snow.0 > stays) {
                        self.press_snow(cell);
                        if self.layers_at(cell).is_some_and(|snow| snow.0 >= layers) {
                            break;
                        }
                    }
                }
            }
        }
    }
}

impl Sim {
    /// The end that one is coupled to.
    fn coupled_to(&self, at: (usize, usize)) -> Option<(usize, usize)> {
        let is_coupled = self.entities.sleds[at.0].links[at.1] == Link::Coupled;
        next_to(&self.entities.sleds, at, BENDS, true).filter(|_| is_coupled)
    }

    /// Whether another car is close enough to an end to couple it to that, or uncouple it.
    pub(crate) fn can_link(&self, car: usize, end: usize) -> bool {
        self.entities.sleds[car].kind.couples()
            && (self.coupled_to((car, end)).is_some()
                || next_to(&self.entities.sleds, (car, end), REACHES, false).is_some())
    }

    /// Uncouple what's coupled at an end, or couple it to what's close.
    pub(crate) fn click_link(&mut self, car: usize, end: usize) {
        let at = (car, end);
        let (other, link) = if let Some(other) = self.coupled_to(at) {
            (other, Link::Loose)
        } else if let Some(other) = next_to(&self.entities.sleds, at, REACHES, false) {
            (other, Link::Coupled)
        } else {
            return;
        };
        self.link([at, other], link);
    }

    fn link(&mut self, ends: [(usize, usize); 2], link: Link) {
        ends.into_iter().for_each(|(i, end)| self.entities.sleds[i].links[end] = link);
        self.around.block_noise(Sound::Place, ENGINE.block(), self.entities.sleds[ends[0].0].cell());
    }

    /// Forget about what ends were coupled to that's gone, or not on rails anymore, and about what they were uncoupled from
    /// once that's away.
    pub(crate) fn tend_links(&mut self) {
        for i in 0..self.entities.sleds.len() {
            if !self.entities.sleds[i].kind.couples() {
                continue;
            }
            // Where it isn't loaded, it waits.
            let is_loaded = self.world.at(self.entities.sleds[i].cell()).is_some();
            let derailed = is_loaded && self.world.on_rails(self.entities.sleds[i].pos).is_none();
            for end in [FRONT, BACK] {
                let stays = match self.entities.sleds[i].links[end] {
                    Link::Open => true,
                    Link::Coupled => !derailed && self.coupled_to((i, end)).is_some(),
                    Link::Loose => next_to(&self.entities.sleds, (i, end), REACHES, false).is_some(),
                };
                if !stays {
                    self.entities.sleds[i].links[end] = Link::Open;
                }
            }
        }
    }

    /// All of them, with those that aren't coupled each by themselves.
    pub(crate) fn trains(&self) -> Vec<Train> {
        let mut is_in = vec![false; self.entities.sleds.len()];
        let next = |i: usize| [FRONT, BACK].map(|end| self.coupled_to((i, end)));
        let mut trains = Vec::new();
        // Those at an end first. What's left after that goes around in circles.
        for at_end in [true, false] {
            for first in 0..self.entities.sleds.len() {
                if is_in[first] || (at_end && next(first).iter().all(Option::is_some)) {
                    continue;
                }
                let mut train = Vec::new();
                // The end that's towards its head.
                let mut at = Some((first, if next(first)[FRONT].is_some() { BACK } else { FRONT }));
                while let Some((i, ahead)) = at.filter(|at| !is_in[at.0]) {
                    is_in[i] = true;
                    train.push((i, ahead == FRONT));
                    at = next(i)[1 - ahead];
                }
                trains.push(Train(train));
            }
        }
        trains
    }

    /// Whether one that's put on rails doesn't touch another.
    pub(crate) fn leaves_room(&self, new: &Sled, other: &Sled) -> bool {
        contact(&self.world, new, other, touch(new, other)).is_none()
    }

    /// Have all that are on rails roll on them.
    pub(crate) fn roll_trains(&mut self, trains: &[Train], wanted: &[Vec3], weights: &[f32]) {
        for train in trains {
            if train.cars().all(|i| {
                self.entities.sleds[i].kind.has_wheels() && self.world.on_rails(self.entities.sleds[i].pos).is_some()
            }) {
                train.tick(&mut self.entities.sleds, &self.around.world, wanted, weights);
            }
        }
    }

    /// How much each weighs with all that move along with it: those that are coupled, and that touch on rails.
    pub(crate) fn weights(&self, trains: &[Train]) -> Vec<f32> {
        let mut weights: Vec<_> = self.entities.sleds.iter().map(Sled::weight).collect();
        let rolls = self.rolling_carts();
        let mut left: Vec<&Train> = trains.iter().collect();
        while let Some(first) = left.pop() {
            let mut row: Vec<_> = first.cars().collect();
            let mut i = 0;
            while i < row.len() {
                let a = row[i];
                let touches = |&b: &usize| {
                    let [one, other] = [&self.entities.sleds[a], &self.entities.sleds[b]];
                    let within = touch(one, other) + 0.05;
                    rolls.contains(&b) && contact(&self.world, one, other, within).is_some()
                };
                if rolls.contains(&a) {
                    let joins = left.extract_if(.., |train| train.cars().any(|b| touches(&b)));
                    row.extend(joins.flat_map(|train| train.cars().collect::<Vec<_>>()));
                }
                i += 1;
            }
            let all = row.iter().map(|&i| weights[i]).sum();
            row.into_iter().for_each(|i| weights[i] = all);
        }
        weights
    }

    /// After one was moved from somewhere, as by who pushes it, have those that are coupled to it move along.
    pub(crate) fn take_along(&mut self, trains: &[Train], car: usize, from: Point) {
        let moved = (self.entities.sleds[car].pos - from).with_y(0.0);
        let Some(train) = trains.iter().find(|train| !train.is_lone() && train.cars().any(|i| i == car)) else {
            return;
        };
        if moved == Vec3::ZERO || train.cars().any(|i| self.world.on_rails(self.entities.sleds[i].pos).is_none()) {
            return;
        }
        let speed = self.entities.sleds[car].rolling.length();
        self.entities.sleds[car].pos = from;
        train.roll(&mut self.entities.sleds, &self.around.world, (car, moved), moved.length(), 0.0);
        train.go_on(&mut self.entities.sleds, &self.around.world, (car, moved), speed);
    }

    /// Those that run into each other push each other, and couple if they can.
    pub(crate) fn bump_trains(&mut self, trains: &[Train]) {
        let carts = self.rolling_carts();
        let train_of = |car: usize| trains.iter().position(|train| train.cars().any(|i| i == car));
        let carts: Vec<_> = carts.into_iter().filter_map(|i| Some((i, train_of(i)?))).collect();
        let mut touched = Vec::new();
        // As often as it takes to get from one end of a row to the other, and back if it can't go on.
        for pass in 0..2 * carts.len() {
            let mut bumped = false;
            for (n, &(i, a)) in carts.iter().enumerate() {
                for &(j, b) in carts[n + 1..].iter().filter(|other| other.1 != a) {
                    let pair = [(i, &trains[a]), (j, &trains[b])];
                    if let Some(ends) = bump(&mut self.entities.sleds, &self.around.world, pair, pass < carts.len()) {
                        bumped = true;
                        touched.push(ends);
                    }
                }
            }
            if !bumped {
                break;
            }
        }
        for ends in touched {
            if ends.iter().all(|&(i, end)| {
                self.entities.sleds[i].kind.couples() && self.entities.sleds[i].links[end] == Link::Open
            }) {
                self.link(ends, Link::Coupled);
            }
        }
    }

    /// Turn the engines in trains as these went, and burn what's in them.
    pub(crate) fn tick_motors(&mut self) {
        let mut heard = Vec::new();
        let world = &self.around.world;
        // Where it isn't loaded, they wait, like engines that are built somewhere.
        for sled in self.entities.sleds.iter_mut().filter(|sled| world.at(sled.cell()).is_some()) {
            // Put out by water.
            if sled.is_wet(world)
                && let Some(motor) = &mut sled.motor
            {
                motor.fuel = 0.0;
            }
            let went = sled.moved().with_y(0.0);
            let went = went.length() * sled.facing().dot(went).signum();
            if sled.motor.as_mut().is_some_and(|motor| motor.tick(went)) {
                heard.push(sled.pos + Vec3::Y);
            }
        }
        heard.into_iter().for_each(|at| self.make_noise(Sound::Chuff, at));
    }

    /// Put the engine that's in hand in the slot for it.
    pub(crate) fn fit_motor(&mut self, car: usize) -> bool {
        let engine = Item::Block(ENGINE.block());
        let sled = &self.entities.sleds[car];
        if !sled.kind.is_engine() || sled.motor.is_some() || self.entities.me.inventory.held() != Some(engine) {
            return false;
        }
        if self.entities.me.inventory.take(engine, 1) {
            self.entities.sleds[car].motor = Some(Motor::default());
            self.around.block_noise(Sound::Place, ENGINE.block(), self.entities.sleds[car].cell());
        }
        true
    }

    /// Put fuel in the engine of an engine car from either hand. Returns whether there was any, even if it's full.
    pub(crate) fn stoke_motor(&mut self, car: usize) -> bool {
        let Some(motor) = self.entities.sleds[car].motor else { return false };
        let in_hand = |slot: usize| {
            let (item, _) = self.entities.me.inventory.slots()[slot]?;
            Some((item, item.engine_fuel()?))
        };
        let Some((item, fuel)) = self.hand_slots().into_iter().find_map(in_hand) else { return false };
        if motor.fuel + fuel <= ENGINE.holds() && self.entities.me.inventory.take(item, 1) {
            self.entities.sleds[car].motor = Some(Motor { fuel: motor.fuel + fuel, ..motor });
            self.around.block_noise(Sound::Place, Block::Campfire, self.entities.sleds[car].cell());
        }
        true
    }
}

/// Keep two from being in the same place, if they are: the one that came pushes the other, if `pushes` and that can make
/// way, or else stays back. Returns their ends that touched.
fn bump(sleds: &mut [Sled], world: &World, pair: [(usize, &Train); 2], pushes: bool) -> Option<[(usize, usize); 2]> {
    let [(i, _), (j, _)] = pair;
    let touch = touch(&sleds[i], &sleds[j]);
    let Contact { far, ways } = contact(world, &sleds[i], &sleds[j], touch)?;
    let over = touch - far;
    // As exactly as it's known how far apart they are.
    if over <= if sleds[i].kind.couples() || sleds[j].kind.couples() { 0.01 } else { crate::body::GAP } {
        return None;
    }
    let ends = [(i, sleds[i].end_to(ways[0])), (j, sleds[j].end_to(-ways[1]))];
    let came: f32 =
        [(i, ways[0]), (j, ways[1])].map(|(i, way)| (sleds[i].pos - sleds[i].previous_pos).dot(way)).iter().sum();
    let (mut by, mut on) = ((pair[0], ways[0]), (pair[1], ways[1]));
    if came < 0.0 {
        (by, on) = ((pair[1], -ways[1]), (pair[0], -ways[0]));
    }
    let (((i, train), way), ((j, other), other_way)) = (by, on);
    let made_way = if pushes { other.roll(sleds, world, (j, other_way), over, 0.0).far } else { 0.0 };
    // What can't make way has the other stay back.
    if over > made_way {
        train.roll(sleds, world, (i, -way), over - made_way, 0.0);
    }
    let [a, b] = [(train, i, way), (other, j, other_way)]
        .map(|(train, i, way)| (train.weight(sleds), sleds[i].rolling.dot(way)));
    if a.1 > b.1 {
        let speed = if made_way < over - 0.01 { 0.0 } else { together(a, b) };
        train.go_on(sleds, world, (i, way), speed);
        other.go_on(sleds, world, (j, other_way), speed);
    }
    Some(ends)
}

/// How fast two things go together after one ran into the other.
fn together(a: (f32, f32), b: (f32, f32)) -> f32 {
    let ((weight_a, speed_a), (weight_b, speed_b)) = (a, b);
    (weight_a * speed_a + weight_b * speed_b) / (weight_a + weight_b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::food::{Batch, CRATE_HOLDS, Stored};
    use crate::players::PlayerId;
    use crate::sleds::{Loaded, SledKind};

    const LEVEL: Ground = Ground { slows: 0.0, resists: 0.01 };

    fn engine_car(at: Vec3) -> Sled {
        Sled { kind: SledKind::EngineCar, motor: Some(Motor::new(100.0)), ..Sled::at(at, 0.0) }
    }

    /// How fast a train is that was driven for so long.
    fn after(seconds: f32, weight: f32, ground: Ground) -> f32 {
        (0..(seconds / TICK) as u32).fold(0.0, |speed, _| driven(speed, 1.0, weight, ground))
    }

    #[test]
    fn heavier_trains_are_slower_to_start_and_up_slopes() {
        assert!(after(2.0, 3000.0, LEVEL) < 0.7 * after(2.0, 300.0, LEVEL));
        assert!(after(120.0, 300.0, LEVEL) > 10.0 && after(120.0, 3000.0, LEVEL) > 8.0);
        let up = Ground { slows: slows(1.0), ..LEVEL };
        assert!(after(60.0, 150.0, up) > 1.5 * after(60.0, 300.0, up) && after(60.0, 300.0, up) > 0.5);
        // It's too much for one, but not for more.
        assert!(after(10.0, 1000.0, up) <= 0.0);
        assert!((0..600).fold(0.0, |speed, _| driven(speed, 3.0, 1000.0, up)) > 0.0);
        assert_eq!((0..60).fold(0.0, |speed, _| driven(speed, 0.0, 50.0, LEVEL)), 0.0);
    }

    #[test]
    fn loaded_trains_start_more_slowly() {
        // How far one with four cars gets in 3 seconds, with this many full crates on each.
        let went = |crates: usize| {
            let mut stored = Stored::new(Item::Rock);
            stored.pile.add(Batch { rot: 0.0, count: (CRATE_HOLDS / Item::Rock.weight()) as u32 });
            let mut car = Sled { kind: SledKind::TrainCar, ..Sled::at(Vec3::ZERO, 0.0) };
            car.crates[..crates].fill(Some(Loaded { stored: Some(stored), ..Default::default() }));
            let sleds = [vec![engine_car(Vec3::ZERO)], vec![car; 4]].concat();
            let weight = Train((0..5).map(|i| (i, true)).collect()).weight(&sleds);
            (0..180).map(|tick| after(tick as f32 * TICK, weight, LEVEL) * TICK).sum::<f32>()
        };
        let [empty, full] = [0, 8].map(went);
        assert!(empty > 1.05 * full && full > 4.0, "{empty} and {full}");
    }

    #[test]
    fn pulling_takes_all_the_work_of_the_engine() {
        for speed in [0.5, 3.0, 6.0, 11.0] {
            let turns = Motor { fuel: 1.0, turned: [0.0, speed / GEAR * TICK] };
            let work = (ENGINE.heat(0.0) - turns.heat()) / (ENGINE.heat(0.0) - ENGINE.heat(1.0));
            let (push, drag) = ENGINE.push();
            assert!((pulls(speed) * speed / LIFTS - work * (push - drag)).abs() < 0.01, "{speed}");
        }
        assert_eq!(pulls(100.0), 0.0);
    }

    #[test]
    fn brakes_stop_a_train_and_hold_it_on_a_slope() {
        let mut speed = 12.0;
        let mut far = 0.0;
        while speed > 0.0 {
            speed = braked(speed, LEVEL);
            far += speed * TICK;
        }
        assert!((2.0..10.0).contains(&far), "{far}");
        for slope in [-1.0, 1.0, 2.0] {
            assert_eq!(braked(0.0, Ground { slows: slows(slope), ..LEVEL }), 0.0, "{slope}");
        }
    }

    #[test]
    fn engine_cars_are_high_for_their_cab_and_others_for_who_is_in_them() {
        let car = |kind, rider| Sled { kind, rider, ..Sled::at(Vec3::ZERO, 0.0) };
        assert!(car(SledKind::EngineCar, None).is_high());
        assert!(!car(SledKind::TrainCar, None).is_high());
        assert!(car(SledKind::TrainCar, Some(PlayerId(1))).is_high());
    }

    #[test]
    fn heavy_carts_hardly_slow_for_light_ones() {
        assert!((together((100.0, 4.0), (10.0, 0.0)) - 3.64).abs() < 0.01);
        assert_eq!(together((10.0, 4.0), (10.0, -4.0)), 0.0);
    }

    #[test]
    fn engines_go_out_in_water_and_wait_where_it_is_not_loaded() {
        let mut sim = crate::made::sim(1, 1);
        sim.tick(&crate::Input::default());
        let p = sim.entities.me.player.pos.floor().as_ivec3() + IVec3::Y * 3;
        sim.world.set(p, Block::Water);
        sim.entities.sleds = [0.0, 4.0, 500.0].map(|x| engine_car(p.as_vec3() + Vec3::new(x + 0.5, 0.0, 0.5))).into();
        sim.tick_motors();
        let fuel = [0, 1, 2].map(|i| sim.entities.sleds[i].motor.unwrap().fuel);
        assert!(fuel[0] == 0.0 && (99.0..100.0).contains(&fuel[1]) && fuel[2] == 100.0, "{fuel:?}");
    }
}
