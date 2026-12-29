//! Ice dragons: rare animals of the far north, at the top of what eats what. One lies in its lair (`lairs`), which it
//! defends, and flies out to hunt large animals when it's hungry, in any weather, which it eats at home (`kills`). It lives for hundreds of years, and never
//! stops growing.
//!
//! Those that no player could see still live, hunt and fight each other: see `away`. How they keep away from each other is
//! in `territory`.
//!
//! It's made of ice, so it melts where it's warm, and keeps away from there.
//!
//! It fights with its claws and its tail, throws ice that freezes to what it lands on, and breathes cold, which is only
//! that: something that takes heat from whatever it can see, like a frost walker does. See `heat`.

mod away;
mod territory;

use crate::damage::{Harm, Victim};
use crate::places::same;
use crate::ranks::Sorts;
pub(crate) use away::{Colony, Ground};
use away::{Forecast, Wilds};
pub(crate) use territory::is_lair;

use crate::animals::{Animal, Animals, Biter, Kind, is_clear};
use crate::birds::stops_flight;
use crate::body::{Body, InSnow, cells_between, columns_between};
use crate::ecology::would_hunt;
use crate::hands::march;
use crate::heat::{FIRE_HEAT, Warm, lets_air_by};
use crate::kills::{Grip, Kill};
use crate::lairs::Lair;
use crate::metrics::FAR_DRAGONS;
use crate::nests::lair_of_young;
use crate::players::Crowd;
use crate::senses::{Creature, Foe, Who};
use crate::tally::Why;
use crate::torus::off;
use crate::world::Lookup;
use crate::young::Life;
use crate::{Block, ChunkPos, DAY, Point, Sim, Sound, TICK, TICK_RATE, World, eases};
use glam::{IVec3, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;
pub use taiga_chunks::lairs::size;
pub(crate) use taiga_chunks::lairs::{LIVES, RANGE};

pub const KILLED_BY_DRAGON: &str = "An ice dragon killed you.";

/// From how old on they lay eggs, in years.
pub(crate) const MATURE: f32 = 30.0;
/// How far off one goes for prey, in blocks.
const HUNTS: f32 = 60.0;
/// Who comes this close to its lair is attacked, and who comes this close is roared at, in blocks.
const GUARDS: f32 = 26.0;
const WARNS: f32 = 42.0;
/// How far from its lair it goes after those.
const LEASH: f32 = 110.0;
/// How many seconds it's angry for after they're gone.
const ANGRY: f32 = 8.0;
/// With how much less of its health it flees.
const WEAK: f32 = 0.15;

/// How near to a player, in blocks, it's simulated closely: it's seen from farther off than others.
const NEAR: f32 = 150.0;
/// How much farther it goes before it isn't any more.
const FARTHER: f32 = 15.0;
/// How near a player may be to its lair when it turns up there, in blocks, if they can't see that.
const UNNOTICED: f32 = 10.0;
/// How high over the ground it comes back to its lair, if a player is there.
const COMES_HIGH: f32 = 30.0;

/// Above how many degrees one melts. One as big as a bear is gone in a day where it's so many degrees warmer.
pub(crate) const WARMEST: f32 = 0.0;
const MELTS_BY: f32 = 7.5;
/// How many times as much what flames radiate melts it as it would warm others: it's all taken in by ice.
const FLAMES: f32 = 20.0;
/// How far off it keeps from others while it gives way to them, in blocks.
const YIELDS: f32 = 70.0;
/// How high over a nest it waits for who lives there, to drive them out.
const WAITS_HIGH: f32 = 12.0;
/// How far off it still flies as fast as it can to whom it fights.
const RUSHES: f32 = 50.0;
/// About how many seconds it looks around where it hunts before it thinks of somewhere else.
const SEARCHES: f32 = 60.0;
/// How far from a player one that comes by turns up at least, of how far off it's seen.
const PASSES: f32 = 0.5;

/// How fast it flies, how fast it does in a fight, and how fast it walks, in blocks per second.
pub(crate) const FLIES: f32 = 25.0;
const FIGHTS: f32 = 13.0;
const WALKS: f32 = 4.5;
/// How far ahead it looks out for what's in its way in the air, and how far over that it stays, in blocks.
const AHEAD: i32 = 26;
const OVER: f32 = 1.5;
/// How far off it finds the way out from under a roof, in blocks, in how many ways it looks, and for how many seconds it
/// follows one.
const FINDS_OUT: i32 = 40;
const WAYS_OUT: i32 = 16;
const FOLLOWS_OUT: f32 = 6.0;
/// How far over where it wants to be it's near enough, under a roof, in blocks.
const RAISED: i32 = 3;
/// In a cave, how far off it looks for a spot nearer to whom it fights, and how far up and down, in blocks.
const PROWLS: i32 = 8;
const PROWLS_UP: i32 = 2;
/// For how many seconds after it saw someone in a cave it takes them to be in the same one: until it's no longer angry.
const SAME_CAVE: f32 = ANGRY;
/// How high over the ground it flies when nothing else matters.
const CRUISES: f32 = 22.0;
/// Seconds that it fights from the air, or up close, before that may change.
const ROUND: (f32, f32) = (5.0, 10.0);
/// Seconds between roars while it's angry, and about how many between sounds while it just lies there.
const ROARS: (f32, f32) = (7.0, 14.0);
const BREATHES: f32 = 25.0;
/// How many times a second a grown bear's size would beat its wings. Bigger ones are slower.
const BEATS: f32 = 1.7;

/// The heat of a breath of cold, per second, for one as big as a bear: like so many fires, with a minus sign. It's spread
/// over so many places along the way.
const COLD: f32 = -6.0 * FIRE_HEAT;
const COLDS: u8 = 8;

/// How fast ice is thrown and falls, in blocks per second, and per second squared, and after how many seconds it's gone.
const THROWN: f32 = 26.0;
/// How quickly its breath follows whom it's after: not as fast as they run.
const FOLLOWS: f32 = 1.5;
const FALLS: f32 = 7.0;
const GONE: f32 = 6.0;

/// How it attacks.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Strike {
    Claws,
    Tail,
    /// It throws ice.
    Ice,
    /// It breathes cold.
    Cold,
}

impl Strike {
    pub const ALL: [Strike; 4] = [Strike::Claws, Strike::Tail, Strike::Ice, Strike::Cold];

    pub fn named(name: &str) -> Option<Self> {
        Some(match name {
            "claws" => Strike::Claws,
            "tail" => Strike::Tail,
            "ice" => Strike::Ice,
            "cold" => Strike::Cold,
            _ => return None,
        })
    }

    /// How many seconds it takes, after how many it hits or starts to, and how many pass until the next one.
    pub fn times(self) -> (f32, f32, f32) {
        match self {
            Strike::Claws => (0.6, 0.25, 0.9),
            Strike::Tail => (0.9, 0.4, 1.0),
            Strike::Ice => (1.0, 0.55, 2.0),
            Strike::Cold => (3.0, 0.5, 2.5),
        }
    }
}

/// An attack that's going on.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Attack {
    pub strike: Strike,
    /// How long it has been, in seconds.
    pub time: f32,
    /// Where to.
    pub way: Vec3,
}

/// What can be thrown like that: ice by dragons, and webs by spiders.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Thrown {
    Ice,
    Web,
}

/// Ice that a dragon threw, or a web that a spider did.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Bolt {
    pub what: Thrown,
    pub pos: Point,
    /// Where it was a tick ago, for drawing in between.
    pub previous_pos: Point,
    pub velocity: Vec3,
    /// How big it is, in blocks. Of ice, that's how far from where it lands there's some then.
    pub size: f32,
    #[serde(skip)]
    age: f32,
    #[serde(skip)]
    by: Option<Biter>,
}

impl Bolt {
    pub(crate) fn new(what: Thrown, from: Point, velocity: Vec3, size: f32, by: Biter) -> Self {
        Self { what, pos: from, previous_pos: from, velocity, size, age: 0.0, by: Some(by) }
    }

    pub(crate) fn hold_still(&mut self) {
        self.previous_pos = self.pos;
    }
}

/// How much of all of its health one this big loses where it's this warm, in some seconds. Ice melts by its surface, and a
/// big one has less of that for what it weighs.
fn melts(temperature: f32, size: f32, seconds: f32) -> f32 {
    (temperature - WARMEST).max(0.0) / (MELTS_BY * size) * seconds / DAY as f32
}

/// Another dragon, as one sees it.
#[derive(Clone, Copy)]
pub(crate) struct Rival {
    seen: Creature,
    life: Life,
    gives_way: bool,
    /// Whose nest it's after.
    drives_out: Option<Lair>,
}

impl Rival {
    pub fn of(index: usize, dragon: &Animal) -> Self {
        Self {
            seen: Creature::animal(index, dragon),
            life: dragon.life,
            gives_way: dragon.gives_way > 0.0,
            drives_out: dragon.drives_out,
        }
    }
}

/// How many times as much health as a bear one this big has.
pub(crate) fn toughness(size: f32) -> f32 {
    size.powf(1.5)
}

/// How many of something the carcass of one this big gives, if one that has just hatched gives so many: what fills it goes
/// by its volume, in 3 dimensions, and its hide by its surface, in 2.
pub(crate) fn yields(hatched: u32, size: f32, dimensions: i32) -> u32 {
    (hatched as f32 * size.powi(dimensions)).round() as u32
}

/// How much health each attack takes.
fn damage(strike: Strike, size: f32) -> f32 {
    match strike {
        Strike::Claws => 20.0 * size.powf(0.75),
        Strike::Tail => 12.0 * size.powf(0.75),
        Strike::Ice => 14.0 * size.powf(0.5),
        // That's up to how cold it is.
        Strike::Cold => 0.0,
    }
}

/// How far each attack reaches, in blocks: from its body, or its mouth.
pub fn reach(strike: Strike, size: f32) -> f32 {
    match strike {
        Strike::Claws => 0.6 + 0.45 * size,
        Strike::Tail => 1.2 + 0.9 * size,
        Strike::Ice => 24.0 + 7.0 * size,
        Strike::Cold => 6.0 + 3.0 * size,
    }
}

/// How many times a second one this big beats its wings.
pub fn beats(size: f32) -> f32 {
    BEATS / size.sqrt()
}

/// What to attack with, given how far it is from its body, whether that's behind it, and whether it can see that. `luck`
/// is from 0 to 1. Cold is no use against `fur`.
fn choose(size: f32, far: f32, behind: bool, sees: bool, fur: bool, luck: f32) -> Option<Strike> {
    let near = |strike| far < reach(strike, size);
    match () {
        _ if !sees => None,
        _ if behind && near(Strike::Tail) => Some(Strike::Tail),
        _ if near(Strike::Claws) => Some(Strike::Claws),
        _ if near(Strike::Cold) && !fur && luck < 0.6 => Some(Strike::Cold),
        _ => near(Strike::Ice).then_some(Strike::Ice),
    }
}

/// Whom it's after.
#[derive(Clone, Copy)]
struct Target {
    who: Who,
    /// Which of all animals it is, if it's one.
    index: Option<usize>,
    at: Point,
    /// Where it isn't any more, as far as it knows.
    lost: bool,
    /// Whether it's another dragon, and how far its neck sticks out from its middle then, in blocks.
    rival: Option<f32>,
}

impl Target {
    fn of(c: &Creature) -> Self {
        Self { who: c.who, index: c.index, at: c.seen_at, lost: false, rival: None }
    }

    fn victim(&self) -> Victim {
        match self.who {
            Who::Player(id) => Victim::Player(id),
            Who::Animal(_) => Victim::Animal(self.index.expect("it's an animal")),
        }
    }

    /// How far it is from a dragon's body.
    fn away_from(&self, dragon: &Animal) -> f32 {
        (dragon.away_from(self.at) - self.rival.unwrap_or(0.0)).max(0.0)
    }
}

fn flat(v: Vec3) -> Vec3 {
    v.with_y(0.0)
}

impl Animal {
    fn facing(&self) -> Vec3 {
        Vec3::new(self.yaw.sin(), 0.0, -self.yaw.cos())
    }

    /// Where its breath comes from.
    pub fn mouth(&self) -> Point {
        let size = self.life.size(self.kind);
        self.pos + (self.facing() * 2.1 + Vec3::Y * 1.3) * size
    }

    /// All that can be hit of it. A dragon's neck and tail stick out far.
    pub(crate) fn bodies(&self) -> impl Iterator<Item = Body> {
        let main = self.upright();
        let size = self.life.size(self.kind);
        let part = |ahead: f32, up: f32, width: f32, height: f32| Body {
            pos: self.pos + (self.facing() * ahead + Vec3::Y * up) * size,
            width: width * size,
            height: height * size,
            in_snow: InSnow::Wades(0),
            fits_flaps: false,
        };
        let parts = [part(1.25, 0.9, 0.7, 0.9), part(-1.3, 0.4, 0.7, 0.6)];
        let parts = parts.into_iter().filter(|_| self.kind == Kind::IceDragon);
        std::iter::once(main).chain(parts)
    }

    /// How far along a ray any of it is hit, if it is.
    pub(crate) fn hit(&self, from: Point, direction: Vec3) -> Option<f32> {
        self.bodies().filter_map(|b| b.hit(from, direction)).min_by(f32::total_cmp)
    }

    /// How far a point is from its body.
    pub(crate) fn away_from(&self, to: Point) -> f32 {
        self.body().nearest(to).distance(to)
    }

    /// Whether it's where it lies at home, or right over that.
    pub(crate) fn is_at(&self, home: Point) -> bool {
        flat(home - self.pos).length() <= 1.0 && self.pos.y - home.y <= 4.0
    }

    /// How far its breath gets, the way it goes, before something stops it.
    pub fn breath(&self, world: &World) -> Option<(Point, Vec3, f32)> {
        let attack = self.attack.filter(|a| a.strike == Strike::Cold && a.time >= a.strike.times().1)?;
        let (from, most) = (self.mouth(), reach(Strike::Cold, self.life.size(self.kind)));
        let stops = march(from, attack.way, most).find(|s| !world.at(s.pos).is_some_and(lets_air_by));
        Some((from, attack.way, stops.map_or(most, |s| s.enters.max(0.0))))
    }

    /// The cold that a dragon breathes.
    pub(crate) fn breathes_cold(&self, world: &World) -> impl Iterator<Item = Warm> {
        let breath = self.breath(world);
        let heat = COLD * self.life.size(self.kind) / f32::from(COLDS);
        (0..COLDS).filter_map(move |i| {
            let (from, way, far) = breath?;
            let share = (f32::from(i) + 0.5) / f32::from(COLDS);
            let at = from + way * far * share;
            let pos = at.floor().as_ivec3();
            Some(Warm { pos, heat, flame: Some(at), smoke: 0.0, in_burrow: false, waits: false })
        })
    }
}

impl World {
    /// The y over all that's in a column, if it's loaded.
    fn skyline(&self, at: Point) -> Option<f32> {
        let p = at.floor().as_ivec3();
        Some(self.top(p.x, p.z)? as f32 + 1.0)
    }

    /// A lair on top of the ground that's there, once that's loaded. Until then, nobody knows of boulders there.
    pub(crate) fn raised(&self, mut lair: Lair) -> Lair {
        let (x, z) = (lair.at.x, lair.at.z);
        if self.land.has(ChunkPos::of_block(x, z)) {
            lair.at.y = lair.at.y.max(self.land.bare_ground(x, z) + 1);
        }
        lair
    }

    /// Fly towards a point for a tick, over whatever is in the way.
    pub(crate) fn soar(&self, dragon: &mut Animal, to: Point, speed: f32) {
        let left = to - dragon.pos;
        let (way, far) = (flat(left).normalize_or_zero(), flat(left).length());
        let side = Vec3::new(-way.z, 0.0, way.x) * dragon.size().0 / 2.0;
        let ahead = (0..=AHEAD).step_by(2).map(|d| d as f32).filter(|d| *d < far);
        let ahead = ahead.flat_map(|d| [-1.0, 0.0, 1.0].map(|s| dragon.pos + way * d + side * s));
        let highest = ahead.filter_map(|p| self.skyline(p)).fold(f32::MIN, f32::max);
        // It comes down where it wants to be.
        let over = if far > 2.0 { highest + OVER } else { f32::MIN };
        let height = to.y.max(over);
        // It can't get up there from under a roof.
        if !self.is_roofed(dragon, height) {
            dragon.way_out = WayOut::default();
        } else if let Some(out) = self.gets_out(dragon, to) {
            return self.beat(dragon, out.clamp_length_max(1.0) * speed.min(FIGHTS));
        }
        let up = height - dragon.pos.y;
        // First up, and then on.
        let on = if over > dragon.pos.y { (1.0 - (over - dragon.pos.y) / 3.0).clamp(0.0, 1.0) } else { 1.0 };
        let on = way * (far * 1.5).min(speed) * on;
        self.beat(dragon, on + Vec3::Y * (up * 2.0).clamp(-0.7 * speed, 0.6 * speed));
    }

    /// Whether something is over a dragon that it can't fly through, on the way up to a height.
    fn is_roofed(&self, dragon: &Animal, height: f32) -> bool {
        let (lo, hi) = dragon.body().cells();
        let up = height.ceil() as i32 - dragon.pos.y.floor() as i32;
        let over = IVec3::new(lo.x, hi.y + 1, lo.z)..=IVec3::new(hi.x, hi.y + up, hi.z);
        up > 0 && cells_between(*over.start(), *over.end()).any(|p| self.stops_birds(p))
    }

    /// How a dragon under a roof gets on: straight to where it wants to be, or else to open sky.
    fn gets_out(&self, dragon: &mut Animal, to: Point) -> Option<Vec3> {
        let (pos, air) = (dragon.pos, Air::around(self, dragon));
        // What's on the ground is lower than where a dragon fits, and it may have to get over a bump.
        let there = (0..=RAISED).map(|up| to + Vec3::Y * up as f32 - pos);
        if let Some(left) = there.into_iter().find(|by| air.is_clear(*by)) {
            dragon.way_out = WayOut::default();
            return Some(left);
        }
        let WayOut { to: out, level, time, .. } = &mut dragon.way_out;
        *time -= TICK;
        *out = out.filter(|out| *time > 0.0 && out.distance(pos) > 0.5);
        if out.is_none() {
            // One height in each tick, as that takes long: first its own and a bit higher, and then down to the ground.
            let up = if *level <= RAISED { *level } else { RAISED - *level };
            *level += 1;
            let by = Vec3::Y * up as f32;
            if up == 0 || air.is_clear(by) {
                *out = air.way_out(by).map(|by| pos + by);
                *time = FOLLOWS_OUT;
            } else if up < 0 {
                *level = 0;
            }
        }
        out.map(|out| height_first(out - pos))
    }

    /// Fly closer to where a dragon wants to be by someone in the same cave, as near as it gets from here under the roof, for
    /// a tick.
    fn prowl(&self, dragon: &mut Animal, to: Point, speed: f32) {
        let (left, air) = (to - dragon.pos, Air::around(self, dragon));
        // A block inside, as it doesn't stop at once.
        let is_in = |by: &Vec3| {
            let at = dragon.middle() + *by;
            [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z]
                .iter()
                .all(|side| self.is_under((at + *side).floor().as_ivec3(), stops_flight))
        };
        let nearest = || {
            let levels = (-PROWLS_UP..=PROWLS_UP).map(|up| Vec3::Y * up as f32);
            let levels = levels.filter(|by| *by == Vec3::ZERO || air.is_clear(*by));
            let ways = levels.flat_map(|by| ways_around().map(move |way| (by, way)));
            let spots = ways.flat_map(|(by, way)| {
                (0..=PROWLS).map(move |far| by + way * far as f32).take_while(|by| air.fits(*by))
            });
            let far = |by: &Vec3| by.distance(left);
            let mut spots: Vec<_> = spots.collect();
            spots.sort_by(|a, b| far(a).total_cmp(&far(b)));
            spots.into_iter().find(is_in).unwrap_or(Vec3::ZERO)
        };
        let by = if is_in(&left) && air.is_clear(left) { left } else { height_first(nearest()) };
        self.beat(dragon, by.clamp_length_max(1.0) * speed);
    }

    /// Move through the air for a tick, with the velocity it wants.
    fn beat(&self, dragon: &mut Animal, wanted: Vec3) {
        let yaw = dragon.yaw;
        dragon.glide(self, wanted);
        // It only turns as fast as something this big can.
        let pi = std::f32::consts::PI;
        let turn = (dragon.yaw - yaw + pi).rem_euclid(2.0 * pi) - pi;
        dragon.yaw = yaw + turn / dragon.life.size(dragon.kind).sqrt();
    }
}

/// All ways that a dragon looks in for a way out.
fn ways_around() -> impl Iterator<Item = Vec3> {
    (0..WAYS_OUT).map(|i| crate::heading::ahead(i as f32 * TAU / WAYS_OUT as f32))
}

/// The way to where it only knows that it gets by going up or down first, and sideways from there.
fn height_first(left: Vec3) -> Vec3 {
    if left.y.abs() > 0.2 { Vec3::Y * left.y } else { flat(left).clamp_length_max(1.0) + Vec3::Y * left.y }
}

/// How a dragon gets out from under a roof.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub(crate) struct WayOut {
    /// The open sky that it's on its way to, and for how many more seconds.
    to: Option<Point>,
    time: f32,
    /// At which of all heights it looks for one next.
    level: i32,
    /// For how many more seconds whom it fights counts as in the same cave, so that it doesn't leave.
    stays: f32,
}

/// The air around a dragon, by how far it is from where it is.
struct Air<'a> {
    world: &'a World,
    blocks: Lookup<'a>,
    body: Body,
}

impl<'a> Air<'a> {
    fn around(world: &'a World, dragon: &Animal) -> Self {
        Self { world, blocks: Lookup::new(world), body: dragon.body() }
    }

    fn cells(&self, by: Vec3) -> (IVec3, IVec3) {
        Body { pos: self.body.pos + by, ..self.body }.cells()
    }

    /// Whether it has room there.
    fn fits(&self, by: Vec3) -> bool {
        let (lo, hi) = self.cells(by);
        // It gets out of what it's partly in, like a slab that it stands on.
        let (low, high) = self.body.cells();
        let is_in = |p: IVec3| off(p, low).cmpge(IVec3::ZERO).all() && off(p, high).cmple(IVec3::ZERO).all();
        cells_between(lo, hi).all(|p| !self.blocks.at(p).is_none_or(stops_flight) || is_in(p))
    }

    /// Whether it gets there straight.
    fn is_clear(&self, by: Vec3) -> bool {
        let count = by.length().ceil();
        self.fits(by) && (1..count as i32).all(|i| self.fits(by * (i as f32 / count)))
    }

    /// The nearest open sky that it gets to straight from a height, if there's any.
    fn way_out(&self, from: Vec3) -> Option<Vec3> {
        let mut ways: Vec<_> = ways_around().collect();
        let is_out = |by: Vec3| {
            let (lo, hi) = self.cells(by);
            columns_between(lo, hi).all(|(x, z)| !self.world.is_under(IVec3::new(x, hi.y, z), stops_flight))
        };
        (1..=FINDS_OUT).find_map(|far| {
            ways.retain(|way| self.fits(from + *way * far as f32));
            ways.iter().map(|way| from + *way * far as f32).find(|by| is_out(*by))
        })
    }
}

impl Sim {
    /// Where a dragon lives. One that came from somewhere without lairs lives where it is.
    fn lair_of(&self, dragon: &mut Animal) -> Lair {
        if dragon.lair.is_none() {
            let here = Lair { at: dragon.pos.floor().as_ivec3(), age: 0.0 };
            dragon.lair = Some(self.home_of(&dragon.life, dragon.pos.xz()).unwrap_or(here));
        }
        let lair = self.world.raised(dragon.lair.expect("it was just put there"));
        dragon.lair = Some(lair);
        lair
    }

    /// What it does in a tick. Returns whom it hit, and what that does to them.
    pub(crate) fn tick_dragon(
        &mut self,
        dragon: &mut Animal,
        others: &[Creature],
        prey: &[Creature],
        rivals: &[Rival],
    ) -> Vec<(Victim, Harm)> {
        let lair = self.lair_of(dragon);
        let home = lair.middle();
        let size = dragon.life.size(dragon.kind);
        dragon.until_attack -= TICK;
        self.flap(dragon, size);
        self.melt(dragon);
        dragon.gives_way -= TICK;
        let (me, life) = (Who::Animal(dragon.tag), dragon.life);
        let is_other = |r: &&Rival| r.seen.who != me && !territory::is_family(&r.life, &life);
        if dragon.gives_way > 0.0 {
            let near = |r: &&Rival| r.seen.pos.distance(dragon.pos) < YIELDS;
            let near = rivals.iter().filter(is_other).find(near).filter(|_| dragon.pos.distance(home) > GUARDS);
            if let Some(near) = near {
                (dragon.attack, dragon.foe, dragon.asleep) = (None, None, false);
                let away = flat(dragon.pos - near.seen.pos).normalize_or(Vec3::X) * 40.0;
                self.world.soar(dragon, dragon.pos + away + Vec3::Y * 5.0, FLIES);
                return Vec::new();
            }
        }
        let is_family = |c: &Creature| rivals.iter().any(|r| r.seen.who == c.who && !is_other(&r));
        let minds = |c: &Creature, far: f32| {
            let is_near = c.pos.distance(home) < far && c.pos.distance(dragon.pos) < far + HUNTS;
            is_near && !is_family(c) && dragon.notices(c)
        };
        let intruder = dragon.nearest(others, |c| minds(c, GUARDS));
        let comer = if dragon.asleep { None } else { dragon.nearest(others, |c| minds(c, WARNS)) };
        // One that it fights for its nest comes first.
        let fights = dragon.foe.is_some_and(|f| rivals.iter().any(|r| r.seen.who == f.who && !r.gives_way));
        if let Some(intruder) = intruder.filter(|_| !fights) {
            dragon.anger_at(intruder.who, intruder.seen_at, ANGRY);
        }
        let rival = dragon.foe.and_then(|f| rivals.iter().find(|r| r.seen.who == f.who));
        let foe = self.watch_foe(dragon, others).or(rival.map(|r| r.seen));
        // They see each other from far off, and it's over once one gives way.
        if rival.is_some_and(|r| r.gives_way || dragon.gives_way > 0.0) {
            dragon.foe = None;
        } else if let (Some(foe), Some(rival)) = (&mut dragon.foe, rival) {
            foe.at = rival.seen.pos;
        }
        // Its mother feeds it in its first year.
        let hungry = !dragon.is_young()
            && !dragon.too_warm
            && dragon.gives_way <= 0.0
            && would_hunt(dragon.kind, dragon.food, self.time);
        if !hungry {
            dragon.hunts_at = None;
        }
        let too_far = |f: &Foe| !hungry && rival.is_none() && f.at.distance(home) > LEASH;
        if dragon.foe.as_ref().is_some_and(too_far) {
            dragon.foe = None;
        }
        dragon.asleep &= dragon.foe.is_none();
        if dragon.health < WEAK * dragon.life.health(dragon.kind)
            && let Some(from) = dragon.foe.map(|f| f.at)
        {
            dragon.attack = None;
            dragon.let_go();
            if let Some(rival) = rival {
                dragon.give_way(rival.drives_out);
            }
            self.world.soar(
                dragon,
                dragon.pos + flat(dragon.pos - from).normalize_or(Vec3::X) * 40.0 + Vec3::Y * 10.0,
                FLIES,
            );
            return Vec::new();
        }
        // However angry it is, it gets out of the heat.
        if dragon.too_warm && dragon.pos.distance(home) > GUARDS {
            (dragon.attack, dragon.foe, dragon.drives_out) = (None, None, None);
            self.world.soar(dragon, home, FLIES);
            return Vec::new();
        }
        let angry_at = dragon.foe.map(|f| match foe {
            Some(foe) => Target { rival: rival.map(|r| r.life.size(Kind::IceDragon)), ..Target::of(&foe) },
            None => Target { who: f.who, index: None, at: f.at, lost: true, rival: None },
        });
        let target = angry_at
            .or_else(|| if hungry && dragon.kill.is_none() { self.game_of(dragon, others, prey) } else { None });
        if let Some(target) = target {
            dragon.asleep = false;
            dragon.let_go();
            return self.attack(dragon, target, others);
        }
        dragon.attack = None;
        if let Some(kill) = dragon.kill {
            self.bring_home(dragon, &lair, kill);
            return Vec::new();
        }
        if hungry {
            dragon.drives_out = None;
            self.search(dragon, home);
            return Vec::new();
        }
        if let Some(nest) = dragon.drives_out {
            dragon.asleep = false;
            self.world.soar(dragon, nest.middle() + Vec3::Y * WAITS_HIGH, FLIES);
            return Vec::new();
        }
        if !dragon.is_at(home) {
            // It may have lost its nest in its sleep.
            dragon.asleep = false;
            self.world.soar(dragon, home, FLIES);
            return Vec::new();
        }
        dragon.step(&self.world, Vec3::ZERO, false);
        if let Some(comer) = comer {
            dragon.asleep = false;
            dragon.turn_to(flat(comer.pos - dragon.pos));
            self.roar(dragon, size);
            return Vec::new();
        }
        let sleeps = dragon.kind.sleeps(self.hour(), dragon.habit);
        dragon.asleep = sleeps;
        if !sleeps {
            self.speak_idly(dragon, Sound::Huff, BREATHES);
        }
        Vec::new()
    }

    /// The closest that it would eat, of what it notices, and gets at from the air. It doesn't wait over a roof.
    fn game_of(&self, dragon: &mut Animal, others: &[Creature], prey: &[Creature]) -> Option<Target> {
        let from = dragon.middle();
        let players = others.iter().filter(|c| c.as_player().is_some());
        let nearest = dragon.picks(players.chain(prey), HUNTS, |c| is_clear(&self.world, from, c.seen_at));
        nearest.map(Target::of)
    }

    /// Fly about to find something to eat.
    fn search(&mut self, dragon: &mut Animal, home: Point) {
        dragon.asleep = false;
        // It gets to where it hunts first.
        let (middle, far) = dragon.hunts_at.map_or((home, RANGE), |at| (at.with_y(dragon.pos.y), away::LOOKS));
        let away = flat(dragon.pos - middle);
        let random = &mut self.animals.random;
        dragon.until_turn -= TICK;
        if dragon.until_turn <= 0.0 {
            dragon.until_turn = random.between(8.0, 20.0);
            dragon.heading += random.between(-1.0, 1.0);
        }
        if away.length() > far {
            dragon.heading = (-away.x).atan2(away.z);
        }
        let ahead = dragon.pos + Vec3::new(dragon.heading.sin(), 0.0, -dragon.heading.cos()) * 30.0;
        let ground = self.world.skyline(dragon.pos).unwrap_or(dragon.pos.y);
        self.world.soar(dragon, ahead.with_y(ground + CRUISES), FLIES);
    }

    /// Fight someone, or hunt them. Returns whom it hit, and what that does to them.
    fn attack(&mut self, dragon: &mut Animal, target: Target, others: &[Creature]) -> Vec<(Victim, Harm)> {
        let size = dragon.life.size(dragon.kind);
        let (from, to) = (dragon.mouth(), target.at - dragon.middle());
        // It's quiet while it hunts animals.
        if dragon.foe.is_some() || target.index.is_none() {
            self.roar(dragon, size);
        }
        dragon.until_turn -= TICK;
        if dragon.until_turn <= 0.0 {
            let random = &mut self.animals.random;
            (dragon.until_turn, dragon.closes_in) = (random.between(ROUND.0, ROUND.1), random.next() < 0.5);
        }
        let mut hit = Vec::new();
        if let Some(mut attack) = dragon.attack.take() {
            let (lasts, starts, rests) = attack.strike.times();
            let before = attack.time;
            attack.time += TICK;
            let follows = if before < starts { 1.0 } else { eases(FOLLOWS) };
            let way = (target.at - from).normalize_or(attack.way);
            attack.way = attack.way.lerp(way, follows).normalize_or(way);
            if (before..attack.time).contains(&starts) {
                hit = self.strike_with(dragon, attack, target, others);
            }
            if attack.time < lasts {
                dragon.attack = Some(attack);
            } else {
                dragon.until_attack = rests;
            }
        } else if dragon.until_attack <= 0.0 {
            let behind = flat(to).normalize_or_zero().dot(dragon.facing()) < -0.3;
            let sees = !target.lost && is_clear(&self.world, dragon.middle(), target.at);
            let luck = self.animals.random.next();
            let strike = choose(size, target.away_from(dragon), behind, sees, target.index.is_some(), luck);
            dragon.attack = strike.map(|strike| Attack { strike, time: 0.0, way: to.normalize_or(Vec3::NEG_Y) });
        }
        self.close_in(dragon, target, size);
        // It looks at them, unless it hits them with its tail.
        if dragon.attack.is_none_or(|a| a.strike != Strike::Tail) && flat(to).length() > 0.5 {
            dragon.turn_to(flat(to));
        }
        hit
    }

    /// Move in a fight.
    fn close_in(&mut self, dragon: &mut Animal, target: Target, size: f32) {
        let to = target.at - dragon.pos;
        // It looks for them that way, if they get out of sight.
        dragon.heading = to.x.atan2(-to.z);
        let far = flat(to).length();
        let away = target.away_from(dragon);
        let is_still = dragon.attack.is_some();
        let way = flat(to).normalize_or_zero();
        if far > RUSHES && target.rival.is_some() {
            return self.world.soar(dragon, target.at, FLIES);
        }
        // It can't wear down game, only catch it. And two dragons that each kept over the other would rise forever.
        if (dragon.closes_in || target.index.is_some()) && !target.lost {
            // Two dragons stay as far from each other as their claws reach, not inside of each other.
            let gap = target.rival.map_or(0.0, |_| 0.7 * reach(Strike::Claws, size));
            // On foot, once it's down there.
            if dragon.on_ground && away < 8.0 && to.y.abs() < 2.0 + size * 1.5 {
                let speed = match () {
                    _ if away < 0.4 * gap => -WALKS,
                    _ if is_still || away < gap.max(0.5) => 0.0,
                    _ => WALKS + 1.5,
                };
                return dragon.step(&self.world, way * speed, true);
            }
            let wide = target.rival.unwrap_or(0.0);
            if far < size * 0.5 + 1.5 + wide {
                return dragon.step(&self.world, Vec3::ZERO, false);
            }
            let beside = target.at + way * -(size * 0.5 + wide + gap) + Vec3::NEG_Y * 1.5;
            return self.fly_at(dragon, target.at, beside, FIGHTS);
        }
        // In the air, as far off as its breath gets, or around where they went.
        let off = 0.55 * reach(Strike::Cold, size);
        let around = Vec3::new(-way.z, 0.0, way.x) * if dragon.habit < 0.5 { 4.0 } else { -4.0 };
        let hover = target.at + way * -off + around + Vec3::Y * (2.5 + size);
        self.fly_at(dragon, target.at, hover, if is_still { 0.3 * FIGHTS } else { FIGHTS });
    }

    /// Fly to a spot by someone for a tick. If both are in a cave, it doesn't leave that.
    fn fly_at(&self, dragon: &mut Animal, who: Point, to: Point, speed: f32) {
        let is_in_cave = |at: Point| self.world.is_under(at.floor().as_ivec3(), stops_flight);
        let are_in_caves = is_in_cave(dragon.middle()) && is_in_cave(who);
        let sees = are_in_caves && is_clear(&self.world, dragon.middle(), who);
        let stays = if sees { SAME_CAVE } else { dragon.way_out.stays - TICK };
        if are_in_caves && stays > 0.0 {
            dragon.way_out = WayOut { stays, ..WayOut::default() };
            self.world.prowl(dragon, to, speed);
        } else {
            self.world.soar(dragon, to, speed);
        }
    }

    /// What an attack does as it hits.
    fn strike_with(
        &mut self,
        dragon: &Animal,
        attack: Attack,
        target: Target,
        others: &[Creature],
    ) -> Vec<(Victim, Harm)> {
        let size = dragon.life.size(dragon.kind);
        let hurts = damage(attack.strike, size);
        match attack.strike {
            Strike::Claws | Strike::Tail => {
                let is_tail = attack.strike == Strike::Tail;
                let in_reach = |t: &Target| {
                    let to = flat(t.at - dragon.pos).normalize_or_zero().dot(dragon.facing());
                    t.away_from(dragon) < reach(attack.strike, size) && if is_tail { to < 0.3 } else { to > -0.3 }
                };
                let is_target = |c: &Creature| c.who == target.who || (c.index.is_some() && c.index == target.index);
                let more = others.iter().filter(|c| !is_target(c) && c.kind != Some(dragon.kind)).map(Target::of);
                let hit = std::iter::once(target).chain(more).filter(|t| !t.lost && in_reach(t));
                let hit: Vec<_> = hit.filter(|t| is_clear(&self.world, dragon.middle(), t.at)).collect();
                self.make_noise(Sound::Throw, dragon.middle());
                let push = |t: &Target| {
                    let away = flat(t.at - dragon.pos).normalize_or_zero();
                    away * if is_tail { 11.0 } else { 5.0 } + Vec3::Y * 3.0
                };
                hit.iter().map(|t| (t.victim(), Harm::bite(Biter::of(dragon, hurts), push(t)))).collect()
            }
            Strike::Ice => {
                let (from, size) = (dragon.mouth(), 0.8 + 0.3 * size);
                let velocity = throw(target.at - from);
                self.bolts.push(Bolt::new(Thrown::Ice, from, velocity, size, Biter::of(dragon, hurts)));
                self.make_noise(Sound::Throw, from);
                Vec::new()
            }
            Strike::Cold => {
                self.make_noise_as_loud(Sound::ColdBreath, dragon.mouth(), size.sqrt());
                Vec::new()
            }
        }
    }

    /// Now and then, as it's angry.
    fn roar(&mut self, dragon: &mut Animal, size: f32) {
        dragon.until_voice -= TICK;
        if dragon.until_voice <= 0.0 {
            dragon.until_voice = self.animals.voices.between(ROARS.0, ROARS.1);
            self.make_noise_as_loud(Sound::Roar, dragon.mouth(), size.sqrt());
        }
    }

    /// Its wings can be heard at each beat.
    fn flap(&mut self, dragon: &Animal, size: f32) {
        let beat = |time: f32| (time * beats(size)).floor();
        if dragon.airborne > 0.3 && beat(dragon.airborne) != beat(dragon.airborne - TICK) {
            self.make_noise_as_loud(Sound::WingBeat, dragon.pos, size.sqrt());
        }
    }

    /// Let ice fly that dragons threw.
    pub(crate) fn tick_bolts(&mut self) {
        let mut bolts = std::mem::take(&mut self.bolts);
        bolts.retain_mut(|bolt| self.fly_bolt(bolt));
        self.bolts = bolts;
    }

    /// Returns whether it still flies.
    fn fly_bolt(&mut self, bolt: &mut Bolt) -> bool {
        bolt.hold_still();
        bolt.age += TICK;
        bolt.velocity.y -= FALLS * TICK;
        let (from, to) = (bolt.pos, bolt.pos + bolt.velocity * TICK);
        let (direction, far) = ((to - from).normalize_or_zero(), from.distance(to));
        // Spiders get through webs, and a dragon's ice doesn't hurt those it lives with.
        let lives_with = |a: &Animal| bolt.by.as_ref().is_some_and(|by| territory::is_family(&by.life, &a.life));
        let passes = |a: &Animal| match bolt.what {
            Thrown::Web => a.kind == Kind::CaveSpider,
            Thrown::Ice => a.kind == Kind::IceDragon && lives_with(a),
        };
        let mine = |a: &Animal| passes(a) || bolt.by.as_ref().is_some_and(|by| by.who == Who::Animal(a.tag()));
        let who = self.hit_between(from, to, 0, |sim, who| who.as_animal().is_some_and(|i| mine(&sim.animals.all[i])));
        let stops = |p: IVec3| self.world.at(p).is_none_or(|b| b.is_solid() && !b.is_leaves() || b.is_water());
        let stops = |p: IVec3| stops(p) || self.world.snow_at(p).is_some_and(|s| s.0 >= 4);
        let ground = march(from, direction, far).find(|s| stops(s.pos)).map(|s| (s.enters, s.front));
        // On top of the ice around a block, what it makes goes over that.
        let on_ice = |(far, p): (f32, IVec3)| {
            let front = (from + direction * (far - 0.01)).floor().as_ivec3();
            (far, if same(front, p) { p + IVec3::Y } else { front })
        };
        let ice = self.world.ice_between(from, to).map(on_ice);
        let ground = ground.into_iter().chain(ice).min_by(|a, b| a.0.total_cmp(&b.0));
        let hit = who.filter(|w| ground.is_none_or(|g| w.1 <= g.0));
        let Some(at) = hit.map(|h| h.1).or(ground.map(|g| g.0)) else {
            bolt.pos = to;
            return bolt.age < GONE;
        };
        let at = from + direction * (at - 0.05).max(0.0);
        if bolt.what == Thrown::Web {
            let caught = hit.and_then(|(who, _)| match who {
                Victim::Player(id) => self.someone(id).map(|p| p.body()),
                Victim::Animal(i) => Some(self.animals.all[i].body()),
            });
            // From its feet to its head.
            let held = caught.map(|body| {
                let feet = (body.pos + Vec3::Y * 0.1).floor().as_ivec3();
                let high = (body.height - 0.1).floor() as i32;
                (0..=high.min(2)).map(move |y| feet + IVec3::Y * y)
            });
            let empty = ground.map(|g| g.1).filter(|_| hit.is_none());
            self.weave(held.into_iter().flatten().chain(empty));
            return false;
        }
        if let (Some((who, _)), Some(by)) = (hit, &bolt.by) {
            self.harm(who, Harm::bite(by.clone(), flat(direction) * 4.0));
        }
        // Around whoever it hit, so it's at their feet.
        let middle = match hit {
            Some(_) => self.world.cell_under(at),
            None => ground.map_or(at.floor().as_ivec3(), |g| g.1),
        };
        self.freeze_around(middle, bolt.size);
        false
    }

    /// Put ice around a cell, as far as there's room, and something that it freezes to.
    fn freeze_around(&mut self, middle: IVec3, size: f32) {
        let reach = size.ceil() as i32;
        let range = || -reach..=reach;
        let cells = range().flat_map(|x| range().flat_map(move |y| range().map(move |z| IVec3::new(x, y, z))));
        let mut cells: Vec<_> = cells.filter(|c| c.as_vec3().length() <= size).collect();
        cells.sort_by_rank(|c| (c.y, c.length_squared()));
        // Not its own egg, nor what bees or birds live in.
        let is_home = |b: Block| b.is_nest() || b.is_hive();
        let gives_way = |b: Block| (b.can_be_crushed() && !is_home(b)) || b == Block::Water;
        let takes = |world: &World, p: IVec3| world.at(p).is_some_and(gives_way);
        let sides = [IVec3::NEG_Y, IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z, IVec3::Y];
        let mut is_first = true;
        for p in cells.into_iter().map(|c| middle + c) {
            let holds = |side: &IVec3| self.world.at(p + side).is_some_and(|b| b.is_solid() && !b.is_leaves());
            if !takes(&self.world, p) || self.is_occupied(p, Block::IceBlock) {
                continue;
            }
            if self.world.at(p) == Some(Block::Water) {
                // Only what's on top freezes.
                if !self.world.at(p + IVec3::Y).is_some_and(Block::is_water) {
                    self.world.float_ice(p, 8);
                }
            } else if sides.iter().any(holds) {
                self.world.set(p, Block::IceBlock);
                self.chill(p);
            } else {
                continue;
            }
            if std::mem::take(&mut is_first) {
                self.block_noise(Sound::Break, Block::IceBlock, p);
            }
        }
    }

    /// How far from players dragons are simulated closely.
    pub(crate) fn sees_dragons(&self) -> f32 {
        // As far as the land is there, at most.
        NEAR.min((self.world.load_radius() * crate::chunk::SIZE) as f32 - 24.0).max(60.0)
    }

    /// How warm a place is to something made of ice. What counts is the air, and fires, but not the sun.
    fn warmth_for_ice(&self, at: Point) -> f32 {
        self.temperature(at.floor().as_ivec3()) + FLAMES * self.heat.warm_radiation_at(&self.world, at)
    }

    /// It melts where it's warm.
    fn melt(&mut self, dragon: &mut Animal) {
        if !self.ticks.wrapping_add(dragon.tag).is_multiple_of(TICK_RATE as u32) {
            return;
        }
        let at = dragon.middle();
        let warm = self.warmth_for_ice(at);
        dragon.too_warm = warm > WARMEST;
        let melts = melts(warm, dragon.life.size(dragon.kind), TICK_RATE as f32 * TICK);
        dragon.health -= dragon.life.health(dragon.kind) * melts;
    }

    /// All dragons live, wherever they are, and those are there that a player could see now. The others are in
    /// `Ecology::dragons`.
    pub(crate) fn tick_dragons(&mut self, players: &Crowd) {
        let mut away = std::mem::take(&mut self.animals.ecology.dragons);
        if !away.is_empty() {
            self.live_away(&mut away);
        }
        let Animals { all, random, .. } = &mut self.animals;
        territory::meet_real(all, random);
        territory::meet_across(&mut away, all, random);
        away.retain(|d| !d.is_dead());
        territory::drive_out(&mut away, all, &self.world.land, random);
        self.animals.ecology.dragons = away;
        self.move_eggs();
        let away = std::mem::take(&mut self.animals.ecology.dragons);
        for dragon in away {
            match self.dragon_comes(&dragon, players) {
                Some(mut new) => {
                    (new.food, new.health, new.life) = (dragon.food, dragon.health, dragon.life);
                    (new.hunts_at, new.drives_out, new.gives_way) =
                        (dragon.hunts_at, dragon.drives_out, dragon.gives_way);
                    new.gives_up_nest = dragon.gives_up_nest;
                    if let Some(mut prey) = dragon.carcass {
                        prey.pos = new.in_claws(&prey);
                        prey.previous_pos = prey.pos;
                        self.animals.all.push(*prey);
                        let last = self.animals.all.len() - 1;
                        new.kill = Some(Kill { grip: Grip::Held, ..Kill::of(self.animals.tagged(last)) });
                    }
                    self.animals.all.push(new);
                }
                None => self.animals.ecology.dragons.push(dragon),
            }
        }
        FAR_DRAGONS.set(self.animals.ecology.dragons.len() as u64);
    }

    /// Correct where dragons can nest by the ground of chunks that were just loaded.
    pub(crate) fn correct_lairs(&self, new: impl Iterator<Item = ChunkPos>) {
        let land = &self.world.land;
        if new.filter(|pos| land.correct_lairs(*pos)).count() > 0 {
            // Where one went, there may be room for one in what was loaded before.
            self.world.chunks.loaded().for_each(|pos| _ = land.correct_lairs(*pos));
        }
    }

    /// In a new world, some lairs in the far north have one. Picking those takes a moment.
    pub(crate) fn settle_dragons(&mut self) {
        // Older saves have none, and no tick should have to wait for them.
        self.world.land.lairs();
        // What was loaded before that.
        self.correct_lairs(self.world.chunks.loaded().copied());
        let lairs = self.world.land.lairs();
        if self.animals.ecology.has_dragons {
            return;
        }
        self.animals.ecology.has_dragons = true;
        let time = self.time;
        let Animals { ecology, random, .. } = &mut self.animals;
        let first = lairs.iter().filter(|lair| lair.is_first());
        ecology.dragons.extend(first.map(|lair| away::dragon_of(lair, random.between(0.6, 1.0), time)));
    }

    /// Let time pass for those that no player could see, and let others think about where to hunt.
    fn live_away(&mut self, away: &mut Vec<Animal>) {
        let last = self.animals.ecology.flew.replace(self.time).unwrap_or(self.time);
        let seconds = (self.time - last).clamp(0.0, DAY);
        let (land, players) = (self.world.land.clone(), self.whereabouts().0);
        let forecast = Forecast::new(&self.weather(), self.time);
        let Animals { all, random, .. } = &mut self.animals;
        let regions = self.populations.regions_mut();
        let mut wilds = Wilds {
            regions,
            real: all,
            players: &players,
            forecast: &forecast,
            time: self.time,
            random,
            may_choose: true,
            caught: Vec::new(),
        };
        for i in 0..away.len() {
            if away[i].lair.is_none() {
                // It hasn't found one yet.
                let at = away[i].pos.xz();
                away[i].lair = Some(
                    land.lair_near(at, 2.0 * RANGE)
                        .unwrap_or_else(|| territory::place_to_stay(&land, &land.lairs(), at, wilds.random)),
                );
            }
        }
        away::live_all(away, seconds, &mut wilds, &land);
        for mut animal in wilds.caught {
            self.note_death(&animal, Why::Killed);
            self.shed_saddle(&mut animal);
        }
    }

    /// Those that are there think about where to hunt, too.
    pub(crate) fn plan_hunts(&mut self, seconds: f32) {
        let is_out = |a: &Animal| {
            a.kind == Kind::IceDragon
                && !a.is_dead()
                && !a.is_young()
                && !a.too_warm
                && would_hunt(a.kind, a.food, self.time)
        };
        let mut hunt: Vec<usize> = (0..self.animals.all.len()).filter(|&i| is_out(&self.animals.all[i])).collect();
        hunt.retain(|&i| {
            let dragon = &mut self.animals.all[i];
            dragon.until_meal -= seconds;
            let there = dragon.hunts_at.is_some_and(|at| at.distance(dragon.pos.xz()) < away::LOOKS);
            if there && self.animals.random.next() < seconds / SEARCHES {
                dragon.hunts_at = None;
            }
            dragon.hunts_at.is_none() && dragon.until_meal <= 0.0
        });
        if hunt.is_empty() {
            return;
        }
        let players = self.whereabouts().0;
        let forecast = Forecast::new(&self.weather(), self.time);
        let Animals { all, random, .. } = &mut self.animals;
        let regions = self.populations.regions_mut();
        let wilds = Wilds {
            regions,
            real: all,
            players: &players,
            forecast: &forecast,
            time: self.time,
            random,
            may_choose: true,
            caught: Vec::new(),
        };
        for i in hunt {
            let at = wilds.choose(wilds.real[i].pos.xz());
            (wilds.real[i].hunts_at, wilds.real[i].until_meal) = (at, SEARCHES);
        }
    }

    /// Now and then: the young leave, and those without a lair look for one.
    pub(crate) fn contend_for_lairs(&mut self, days: f32) {
        let land = self.world.land.clone();
        if !self.animals.ecology.has_dragons {
            return;
        }
        let Animals { all, ecology, random, .. } = &mut self.animals;
        territory::contend(&mut ecology.dragons, all, (&land, &land.lairs()), random, days);
        ecology.dragons.retain(|d| !d.is_dead());
        self.move_eggs();
    }

    /// The eggs go where their mother moved to, before the young would go back to them.
    fn move_eggs(&mut self) {
        let Animals { all, ecology, .. } = &mut self.animals;
        let left = territory::take_eggs_along(&mut ecology.nests, all.iter().chain(&ecology.dragons));
        ecology.old_nests.extend(left);
    }

    /// One goes where no player sees it, and takes along what it has in its claws.
    pub(crate) fn dragon_leaves(&mut self, all: &mut Vec<Animal>, mut dragon: Animal) {
        let kill = dragon.kill.take().filter(|k| k.grip != Grip::Lies);
        let prey = kill.and_then(|k| all.iter().position(|a| a.tag == k.tag && a.is_dead()));
        dragon.carcass = prey.map(|i| Box::new(all.remove(i)));
        (dragon.foe, dragon.attack) = (None, None);
        self.animals.ecology.dragons.push(dragon);
    }

    /// One that comes near the players, if there's room: in its lair, unless a player would see it turn up there. Then it
    /// comes flying.
    fn dragon_comes(&mut self, from: &Animal, players: &Crowd) -> Option<Animal> {
        let (at, near) = (from.pos.xz(), self.sees_dragons() - FARTHER);
        if players.distance(at) > near {
            return None;
        }
        let lair = from.lair.map(|l| self.world.raised(lair_of_young(&self.animals.ecology.nests, &from.life, l)));
        // It may lie beside its mother.
        let home = lair.filter(|l| l.middle().xz().distance(at) < 2.0 + l.beside()).map(|l| l.middle());
        let seen = |h: &Point| self.those_up().any(|p| is_clear(&self.world, p.player.eye(1.0), *h + Vec3::Y));
        let is_unseen = |h: &Point| {
            let far = players.distance(h.xz());
            far > WARNS || (far > UNNOTICED && !seen(h))
        };
        if let Some(home) = home.filter(is_unseen) {
            self.world.skyline(home)?;
            let mut dragon = Animal::at(Kind::IceDragon, home);
            dragon.lair = lair;
            return Some(dragon);
        }
        let random = &mut self.animals.random;
        // Where it is, if that's far enough off.
        let comes_by = (players.distance(at) > PASSES * near).then_some(at);
        let to = (0..8).find_map(|i| {
            let way = Vec2::from_angle(random.between(0.0, std::f32::consts::TAU));
            let around = players.nearest(at)? + way * (near - 5.0);
            let to = comes_by.filter(|_| i == 0).unwrap_or(around);
            let ground = self.world.skyline(to.with_y(0.0))?;
            (players.distance(to) > PASSES * near).then_some(to.with_y(ground + COMES_HIGH))
        })?;
        let mut dragon = Animal::at(Kind::IceDragon, to);
        (dragon.lair, dragon.airborne) = (lair, TICK);
        Some(dragon)
    }
}

/// How to throw something so that it gets so far.
pub(crate) fn throw(to: Vec3) -> Vec3 {
    let time = to.length() / THROWN;
    to.normalize_or(Vec3::NEG_Y) * THROWN + Vec3::Y * 0.5 * FALLS * time
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3Swizzles;
    use taiga_chunks::lairs::{OLDEST, YOUNGEST};

    #[test]
    fn one_is_there_only_while_a_player_could_see_it() {
        let mut sim = crate::made::sim(1, 3);
        sim.animals.spawning = true;
        let mut dragon = Animal::at(Kind::IceDragon, sim.player.pos + Vec3::X * 20.0);
        (dragon.food, dragon.life) = (1.0, Life::aged(LIVES / 2.0));
        // It stays at home, as it's fed.
        dragon.lair = Some(Lair { at: dragon.pos.floor().as_ivec3(), age: 0.0 });
        sim.animals.ecology.dragons = vec![dragon];
        let wait = |sim: &mut Sim| {
            (0..240).for_each(|_| sim.tick(&crate::Input::default()));
            let here = sim.animals.all.iter().filter(|a| a.kind == Kind::IceDragon).count();
            (here, sim.animals.ecology.dragons.len())
        };
        assert_eq!(wait(&mut sim), (1, 0));
        let dragon = sim.animals.all.iter_mut().find(|a| a.kind == Kind::IceDragon).unwrap();
        dragon.pos.x += 2000.0;
        sim.tick(&crate::Input::default());
        assert_eq!(sim.animals.ecology.dragons.len(), 1);
    }

    #[test]
    fn one_that_is_driven_out_of_its_nest_fights_for_it_and_moves() {
        let mut sim = crate::made::sim(1, 4);
        sim.animals.spawning = true;
        sim.time = crate::climate::WINTER + 4.5 * DAY;
        // Or they'd kill the player.
        sim.rules.cheats = true;
        sim.act(&crate::Action::Spectate);
        let here = sim.player.pos;
        let [nest, home, free] =
            [20.0, 1500.0, 6000.0].map(|x| Lair { at: (here + Vec3::X * x).floor().as_ivec3(), age: 0.0 });
        sim.world.land.have_lairs(vec![nest, home, free]);
        let mut dragon = |years: f32, off: f32, lair: Lair| {
            let mut dragon = Animal::at(Kind::IceDragon, here + Vec3::new(off, 0.0, 20.0));
            (dragon.food, dragon.life, dragon.lair) = (1.0, Life::aged(years), Some(lair));
            dragon.health = dragon.life.health(dragon.kind);
            sim.animals.all.push(dragon);
        };
        dragon(100.0, 20.0, nest);
        dragon(160.0, -20.0, home);
        sim.animals.all[1].drives_out = Some(nest);
        let mut hurt = [false; 2];
        let is_over = (0..(120.0 / TICK) as u32).any(|_| {
            sim.tick(&crate::Input::default());
            let Animals { all, ecology, .. } = &sim.animals;
            let mut dragons = all.iter().chain(&ecology.dragons).filter(|a| a.kind == Kind::IceDragon);
            let [Some(small), Some(big)] =
                [false, true].map(|big| dragons.clone().find(|d| (d.life.years() > 130.0) == big))
            else {
                panic!("{} are left", dragons.by_ref().count())
            };
            let is_hurt = |d: &Animal| d.health < 0.9 * d.life.health(d.kind);
            hurt = [hurt[0] || is_hurt(small), hurt[1] || is_hurt(big)];
            small.lair == Some(free) && big.lair == Some(home) && big.drives_out.is_none()
        });
        assert!(is_over && hurt == [true; 2], "{is_over} {hurt:?}");
    }

    /// A dragon that's awake at its nest, which is `off` blocks away from it.
    fn at_nest(sim: &Sim, off: f32) -> Animal {
        let at = sim.player.pos.floor().as_ivec3();
        let mut dragon = Animal::at(Kind::IceDragon, sim.player.pos);
        (dragon.tag, dragon.food, dragon.life) = (1, 1.0, Life::aged(100.0));
        dragon.health = dragon.life.health(dragon.kind);
        dragon.lair = Some(Lair { at: at + IVec3::X * off as i32, age: 0.0 });
        dragon
    }

    #[test]
    fn who_comes_near_does_not_distract_it_from_one_it_fights_for_its_nest() {
        for gives_way in [false, true] {
            let mut sim = crate::made::sim(1, 1);
            let mut dragon = at_nest(&sim, 0.0);
            let mut raider = at_nest(&sim, 0.0);
            (raider.tag, raider.pos, raider.gives_way) = (2, dragon.pos + Vec3::X * 15.0, f32::from(gives_way));
            let mut wolf = Animal::at(Kind::Wolf, dragon.pos + Vec3::X * 5.0);
            wolf.tag = 3;
            let [raider, wolf] = [Rival::of(1, &raider), Rival::of(2, &wolf)];
            dragon.anger_at(raider.seen.who, raider.seen.pos, ANGRY);
            sim.tick_dragon(&mut dragon, &[wolf.seen, raider.seen], &[], &[raider]);
            let foe = if gives_way { wolf } else { raider };
            assert_eq!(dragon.foe.map(|f| f.who), Some(foe.seen.who), "gives way: {gives_way}");
        }
    }

    #[test]
    fn it_wakes_up_when_its_nest_is_elsewhere() {
        for (off, asleep) in [(0.0, true), (400.0, false)] {
            let mut sim = crate::made::sim(1, 1);
            // Late at night.
            sim.time = crate::climate::WINTER + 5.0 * DAY;
            let mut dragon = at_nest(&sim, off);
            dragon.asleep = true;
            sim.tick_dragon(&mut dragon, &[], &[], &[]);
            assert_eq!(dragon.asleep, asleep, "{off} blocks away");
        }
    }

    #[test]
    fn sites_go_and_come_with_the_ground_that_loads_and_a_dragon_moves_to_a_free_one() {
        let mut sim = crate::made::sim(1, 3);
        // Halfway up the mountain it's too steep, but there's room on top.
        let top = crate::made::MOUNTAIN;
        let slope = Lair { at: IVec3::new(top.x + 40, 170, top.y + 8), age: 0.0 };
        sim.world.land.have_lairs(vec![slope]);
        let mut dragon = Animal::at(Kind::IceDragon, slope.middle());
        (dragon.life, dragon.lair) = (Life::aged(100.0), Some(slope));
        sim.animals.ecology.dragons = vec![dragon];
        sim.animals.ecology.has_dragons = true;
        sim.player.pos = Point::from(Vec3::new(top.x as f32, 210.0, top.y as f32));
        while sim.world.land.lairs()[..] == [slope] || !sim.world.is_settled() {
            sim.stream();
        }
        let [site] = sim.world.land.lairs()[..] else { panic!("there's room for one") };
        assert!(site.at.y > 160 && site.at.xz().as_vec2().distance(top.as_vec2()) < 40.0, "{site:?}");
        sim.contend_for_lairs(0.0);
        assert_eq!(sim.animals.ecology.dragons[0].lair, Some(site));
        // Not where a player built something.
        sim.world.set(site.at + IVec3::Y * 6, Block::Planks);
        sim.world.survey(usize::MAX);
        sim.correct_lairs(std::iter::once(ChunkPos::of_block(site.at.x, site.at.z)));
        assert!(!sim.world.land.lairs().contains(&site));
    }

    #[test]
    fn it_lies_on_top_of_the_ground_however_high_that_turns_out_to_be() {
        let sim = crate::made::sim(1, 1);
        let at = sim.player.pos.floor().as_ivec3();
        let top = sim.world.land.bare_ground(at.x, at.z) + 1;
        let mut dragon = Animal::at(Kind::IceDragon, sim.player.pos);
        for (y, is) in [(top - 9, top), (top + 9, top + 9)] {
            dragon.lair = Some(Lair { at: at.with_y(y), age: 0.0 });
            assert_eq!((sim.lair_of(&mut dragon).at.y, dragon.lair.unwrap().at.y), (is, is));
        }
    }

    #[test]
    fn it_gets_out_from_under_a_roof_and_straight_to_what_is_under_it_too() {
        let mut world = crate::made::world(1, 3);
        world.prepare(0, 0);
        let floor = IVec3::Y * (crate::made::GROUND + 30);
        for (x, z) in (-20..=20).flat_map(|x| (-20..=20).map(move |z| (x, z))) {
            world.put(floor + IVec3::new(x, 0, z), Block::Stone);
            // Shut in on all sides but one, with a lintel there.
            let is_wall = |up: i32| x == -8 || z.abs() == 8 && x <= 8 || x == 8 && up > 8;
            if x.abs() <= 8 && z.abs() <= 8 {
                (1..=12).filter(|up| *up == 12 || is_wall(*up)).for_each(|up| {
                    world.put(floor + IVec3::new(x, up, z), Block::Stone);
                });
            }
        }
        let from = crate::paths::center(floor + IVec3::Y * 6);
        let flies = |world: &World, to: Vec3| {
            let mut dragon = Animal::at(Kind::IceDragon, from);
            dragon.life = Life::aged(LIVES / 10.0);
            let to = from + to;
            (0..20 * TICK_RATE as u32).any(|_| {
                world.soar(&mut dragon, to, FLIES);
                dragon.pos.distance(to) < 3.0
            })
        };
        assert!(flies(&world, Vec3::new(-11.0, 10.0, 0.0)), "over the roof, away from the way out");
        // As `close_in` wants to be by what's on the floor.
        assert!(flies(&world, Vec3::new(-4.0, -6.0, 0.0)), "to someone in there");
        (-7..=7).for_each(|z| world.put(floor + IVec3::new(-1, 1, z), Block::Stone));
        assert!(flies(&world, Vec3::new(-4.0, -6.0, 0.0)), "over a bump");
        for (x, z) in (9..=20).flat_map(|x| (-20..=20).map(move |z| (x, z))) {
            world.put(floor + IVec3::new(x, 14, z), Block::SpruceLeaves);
        }
        assert!(flies(&world, Vec3::new(-11.0, 10.0, 0.0)), "through the trees outside");
    }

    /// A hall in the sky with a way out in the east that's so high, and the middle of its floor.
    fn hall(world: &mut World, high: i32, out: i32) -> IVec3 {
        world.prepare(0, 0);
        let floor = IVec3::Y * (crate::made::GROUND + 30);
        for (x, z) in (-11..=11i32).flat_map(|x| (-11..=11i32).map(move |z| (x, z))) {
            let is_wall = |up: i32| x == -11 || z.abs() == 11 || x == 11 && up > out;
            (0..=high + 1).filter(|up| *up == 0 || *up > high || is_wall(*up)).for_each(|up| {
                world.put(floor + IVec3::new(x, up, z), Block::Stone);
            });
        }
        floor
    }

    /// A dragon this old in a hall, so high over the middle of its floor.
    fn in_hall(floor: IVec3, up: i32, age: f32) -> Animal {
        let mut dragon = Animal::at(Kind::IceDragon, crate::paths::center(floor + IVec3::Y * up));
        dragon.life = Life::aged(age);
        dragon
    }

    #[test]
    fn it_gets_out_where_it_only_just_fits_also_from_the_ceiling_or_past_a_bump() {
        let age = LIVES / 10.0;
        let tall = in_hall(IVec3::ZERO, 0, age).size().1.ceil() as i32;
        for (high, up, bump) in [(10, 4, false), (16, 12, false), (16, 1, true)] {
            let mut world = crate::made::world(1, 3);
            let floor = hall(&mut world, high, if bump { tall + 2 } else { tall });
            if bump {
                let around = (-3..=3i32).flat_map(|x| (-3..=3i32).map(move |z| (x, z)));
                let ring = around.filter(|(x, z)| x.abs() == 3 || z.abs() == 3);
                ring.for_each(|(x, z)| world.put(floor + IVec3::new(x, 1, z), Block::Stone));
            }
            let mut dragon = in_hall(floor, up, age);
            let to = dragon.pos + Vec3::new(-8.0, 25.0, 0.0);
            let gets_out = (0..30 * TICK_RATE as u32).any(|_| {
                world.soar(&mut dragon, to, FLIES);
                dragon.pos.y > (floor.y + high + 2) as f32
            });
            assert!(gets_out, "{high} {up}: {}", dragon.pos - crate::paths::center(floor));
        }
    }

    #[test]
    fn it_fights_on_in_a_cave_and_does_not_leave() {
        // Low, and with a big one, with a pillar in between, and high with someone by a wall.
        for (high, age, pillar, z) in
            [(6, LIVES / 10.0, false, 0), (7, LIVES, false, 0), (7, 90.0, true, 0), (16, 90.0, false, 9)]
        {
            for closes_in in [true, false] {
                let mut sim = crate::made::sim(1, 3);
                let floor = hall(&mut sim.world, high, high);
                let mut dragon = in_hall(floor, 1, age);
                dragon.closes_in = closes_in;
                let size = dragon.life.size(Kind::IceDragon);
                let at = crate::paths::center(floor + IVec3::new(-7, 1, z)) + Vec3::Y;
                for tick in 0..8 * TICK_RATE as u32 {
                    // Once it has seen them.
                    if pillar && tick == TICK_RATE as u32 / 4 {
                        (1..=high).for_each(|up| sim.world.put(floor + IVec3::new(-5, up, 0), Block::Stone));
                    }
                    let target = Target { who: Who::Animal(1000), index: None, at, lost: false, rival: None };
                    sim.close_in(&mut dragon, target, size);
                    let by = dragon.pos - crate::paths::center(floor);
                    let is_in = by.x.abs() < 11.0 && by.z.abs() < 11.0 && (0.0..high as f32).contains(&by.y);
                    assert!(is_in, "{high} {age} {closes_in}: {by}");
                }
            }
        }
    }

    #[test]
    fn it_gets_out_below_a_ledge_over_the_way_out() {
        let age = LIVES / 10.0;
        let tall = in_hall(IVec3::ZERO, 0, age).size().1.ceil() as i32;
        let mut world = crate::made::world(1, 3);
        let floor = hall(&mut world, 16, tall);
        for (x, z) in (8..=10).flat_map(|x| (-10..=10).map(move |z| (x, z))) {
            world.put(floor + IVec3::new(x, tall + 1, z), Block::Stone);
        }
        let mut dragon = in_hall(floor, 12, age);
        let to = dragon.pos + Vec3::new(-8.0, 25.0, 0.0);
        let gets_out = (0..30 * TICK_RATE as u32).any(|_| {
            world.soar(&mut dragon, to, FLIES);
            dragon.pos.y > (floor.y + 18) as f32
        });
        assert!(gets_out, "{}", dragon.pos - crate::paths::center(floor));
    }

    #[test]
    fn it_does_not_back_out_of_a_cave_in_a_fight() {
        for age in [90.0, LIVES / 4.0, LIVES] {
            let mut sim = crate::made::sim(1, 3);
            let floor = hall(&mut sim.world, 8, 8);
            // Between them and the way out.
            let mut dragon = in_hall(floor, 1, age);
            dragon.pos.x += 9.0;
            dragon.closes_in = false;
            let size = dragon.life.size(Kind::IceDragon);
            let at = crate::paths::center(floor + IVec3::new(5, 1, 0)) + Vec3::Y;
            for tick in 0..8 * TICK_RATE as u32 {
                let target = Target { who: Who::Animal(1000), index: None, at, lost: false, rival: None };
                sim.close_in(&mut dragon, target, size);
                let is_in = sim.world.is_under(dragon.middle().floor().as_ivec3(), stops_flight);
                assert!(is_in, "{age} {tick}: {}", dragon.pos - crate::paths::center(floor));
            }
        }
    }

    #[test]
    fn it_only_stays_in_a_cave_with_whom_it_saw_there() {
        let mut sim = crate::made::sim(1, 3);
        let floor = hall(&mut sim.world, 7, 7);
        let mut dragon = in_hall(floor, 1, 90.0);
        dragon.pos += Vec3::new(8.0, 0.0, 8.0);
        let far = crate::paths::center(floor + IVec3::new(-9, 2, -9));
        let mut is_out = |sim: &Sim, who: Point, seconds: u32| {
            (0..seconds * TICK_RATE as u32).any(|_| {
                sim.fly_at(&mut dragon, who, who + Vec3::Y * 8.0, FIGHTS);
                !sim.world.is_under(dragon.middle().floor().as_ivec3(), stops_flight)
            })
        };
        assert!(!is_out(&sim, far, 10), "across the hall");
        // In a tunnel on the other side of the wall.
        let other = floor + IVec3::new(-13, 1, 0);
        sim.world.put(other + IVec3::Y * 3, Block::Stone);
        assert!(is_out(&sim, crate::paths::center(other), 20), "it stays by the wall");
    }

    #[test]
    fn it_gets_off_a_slab_under_a_low_ceiling() {
        let mut sim = crate::made::sim(1, 3);
        let tall = in_hall(IVec3::ZERO, 0, 90.0).size().1.ceil() as i32;
        let floor = hall(&mut sim.world, tall + 1, 3);
        sim.world.put(floor + IVec3::Y, Block::Slab);
        let mut dragon = in_hall(floor, 1, 90.0);
        dragon.pos.y += 0.5;
        let at = crate::paths::center(floor + IVec3::new(-9, 1, 0)) + Vec3::Y;
        // Where it can't be, in the ceiling.
        (0..5 * TICK_RATE as u32).for_each(|_| sim.fly_at(&mut dragon, at, at + Vec3::Y * 8.0, FIGHTS));
        assert!((dragon.pos - crate::paths::center(floor)).x < -3.0, "{}", dragon.pos - crate::paths::center(floor));
    }

    #[test]
    fn it_melts_above_freezing_and_the_bigger_the_slower() {
        let hour = DAY as f32 / 24.0;
        assert_eq!([melts(-20.0, 1.0, hour), melts(0.0, 1.0, hour)], [0.0; 2]);
        assert!((0.02..0.3).contains(&melts(10.0, 1.0, hour)), "a mild day takes hours");
        assert!(melts(10.0, 4.0, hour) < 0.3 * melts(10.0, 1.0, hour));
    }

    #[test]
    fn bigger_ones_are_tougher_hit_harder_and_breathe_farther() {
        let [young, old] = [YOUNGEST, OLDEST].map(size);
        assert!(toughness(old) > 5.0 * toughness(young));
        for strike in [Strike::Claws, Strike::Tail, Strike::Ice] {
            assert!(damage(strike, old) > 1.5 * damage(strike, young), "{strike:?}");
        }
        assert!(Strike::ALL.into_iter().all(|strike| reach(strike, old) > 1.5 * reach(strike, young)));
    }

    #[test]
    fn bigger_ones_give_more_and_old_ones_an_absurd_amount_of_meat() {
        let gives = |years: f32| {
            let mut dragon = Animal::at(Kind::IceDragon, Vec3::ZERO);
            dragon.life = Life::aged(years);
            let [meat, _, bones, hide, ..] = dragon.gives().map(|g| g.1);
            [meat, bones, hide]
        };
        let ages = [0.0, 10.0, MATURE, 100.0, OLDEST].map(gives);
        assert_eq!(ages[0], [8, 8, 4]);
        for i in 0..3 {
            assert!(ages.is_sorted_by(|a, b| a[i] < b[i]), "{ages:?}");
        }
        let [meat, _, hide] = ages[4];
        assert!(meat > 500 && hide < meat / 5, "{ages:?}");
    }

    #[test]
    fn it_fights_with_what_reaches() {
        let choose = |far, behind, luck| choose(2.0, far, behind, true, false, luck);
        assert_eq!(choose(1.0, false, 0.0), Some(Strike::Claws));
        assert_eq!(choose(2.0, true, 0.0), Some(Strike::Tail));
        assert_eq!([0.1, 0.9].map(|luck| choose(8.0, false, luck)), [Some(Strike::Cold), Some(Strike::Ice)]);
        assert_eq!(choose(30.0, false, 0.1), Some(Strike::Ice));
        assert_eq!(choose(60.0, false, 0.1), None);
        assert_eq!(super::choose(2.0, 1.0, false, false, false, 0.1), None, "through a wall");
        assert_eq!(super::choose(2.0, 8.0, false, true, true, 0.1), Some(Strike::Ice), "at a deer");
    }

    #[test]
    fn what_it_throws_gets_there() {
        for to in [Vec3::new(20.0, -6.0, 5.0), Vec3::new(-3.0, 4.0, 30.0)] {
            let (mut at, mut velocity, mut nearest) = (Vec3::ZERO, throw(to), f32::MAX);
            for _ in 0..180 {
                velocity.y -= FALLS * TICK;
                at += velocity * TICK;
                nearest = nearest.min(at.distance(to));
            }
            assert!(nearest < 1.0, "{to}: {nearest}");
        }
    }

    #[test]
    fn its_ice_spares_nests() {
        let mut sim = crate::made::sim(1, 1);
        sim.tick(&crate::Input::default());
        let p = IVec3::new(0, crate::made::GROUND + 1, 0);
        let nest = Kind::IceDragon.nest_with(1);
        sim.world.set(p - IVec3::Y, Block::Stone);
        sim.world.set(p, nest);
        sim.world.set(p + IVec3::X, Block::Air);
        sim.freeze_around(p, 1.5);
        assert_eq!([p, p + IVec3::X].map(|p| sim.world.at(p)), [Some(nest), Some(Block::IceBlock)]);
    }

    #[test]
    fn fires_keep_it_off_even_in_winter() {
        let mut sim = crate::made::sim(1, 1);
        sim.time = crate::climate::WINTER + 4.0 * DAY;
        sim.animals.spawning = false;
        let p = IVec3::new(0, crate::made::GROUND + 1, 0);
        for at in (0..3).map(|x| p + IVec3::X * x) {
            sim.world.set(at - IVec3::Y, Block::Stone);
            sim.world.set(at, Block::LitCampfire);
            sim.fires.insert(at, 500.0);
        }
        (0..60).for_each(|_| sim.tick(&crate::Input::default()));
        let feels = |far: f32| sim.warmth_for_ice(Point::from(p.as_vec3() + Vec3::new(0.5, 0.7, 0.5 + far)));
        assert!(feels(2.5) > 60.0 && feels(12.0) < WARMEST, "{} {}", feels(2.5), feels(12.0));
        assert!(melts(feels(2.5), size(YOUNGEST), 90.0) > 1.0, "a small one is gone soon");
    }
}
