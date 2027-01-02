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

use crate::List;
use crate::damage::{Actor, Harm};
use crate::death::Hazard;
use crate::paths::{ARRIVES, Aim, center};
use crate::places::same;
use crate::ranks::Sorts;
pub(crate) use away::{Colony, Ground};
use away::{Forecast, Wilds};
pub(crate) use territory::is_lair;

use crate::animals::{Animal, Animals, Biter, Kind, is_clear};
use crate::body::{Body, InSnow, cells_between, columns_between};
use crate::ecology::HUNTS_FROM;
use crate::hands::march;
use crate::heat::{FIRE_HEAT, Warm, lets_air_by};
use crate::kills::{Grip, Kill};
use crate::lairs::Lair;
use crate::metrics::FAR_DRAGONS;
use crate::nests::lair_of_young;
use crate::players::Crowd;
use crate::senses::{Creature, Foe, Who};
use crate::tally::Why;
use crate::young::Life;
use crate::{Block, ChunkPos, DAY, Entity, Point, Setting, Sim, Sound, TICK, TICK_RATE, Turn, World, eases, is_entity};
use glam::{IVec3, Vec2, Vec3};
use serde::{Deserialize, Serialize};
pub use taiga_chunks::lairs::size;
pub(crate) use taiga_chunks::lairs::{LIVES, RANGE};
use taiga_paths::stops_flight;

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
    /// Only moose do: see `kicks`.
    Kick,
    /// Of a skeleton.
    Pick,
    /// Of a wolf, and of a bear.
    Leap,
    Swipe,
}

impl Strike {
    pub const ALL: [Strike; 8] = [
        Strike::Claws,
        Strike::Tail,
        Strike::Ice,
        Strike::Cold,
        Strike::Kick,
        Strike::Pick,
        Strike::Leap,
        Strike::Swipe,
    ];

    pub fn named(name: &str) -> Option<Self> {
        Some(match name {
            "claws" => Strike::Claws,
            "tail" => Strike::Tail,
            "ice" => Strike::Ice,
            "cold" => Strike::Cold,
            "pick" => Strike::Pick,
            "kick" => Strike::Kick,
            "leap" => Strike::Leap,
            "swipe" => Strike::Swipe,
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
            Strike::Pick => (1.25, 0.55, 0.0),
            Strike::Kick => (0.5, 0.0, 1.3),
            Strike::Leap => (1.45, 0.8, 0.0),
            Strike::Swipe => (1.6, 0.7, 0.0),
        }
    }

    /// Whether it has come down, this many seconds after it began. Ice and cold go on until the end.
    pub(crate) fn is_over(self, time: f32) -> bool {
        !matches!(self, Strike::Ice | Strike::Cold) && time >= self.times().1
    }
}

/// An attack that's going on.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Attack {
    pub strike: Strike,
    /// How long it has been, in seconds.
    pub time: f32,
    /// Where to. For a kick, that's as seen from the moose as it began.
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
    pub entity: Entity,
    pub what: Thrown,
    /// How big it is, in blocks. Of ice, that's how far from where it lands there's some then.
    pub size: f32,
    #[serde(skip)]
    age: f32,
    /// Who threw it, and how much health it takes.
    #[serde(skip)]
    by: Option<(Biter, f32)>,
}

is_entity!(Bolt);

impl Bolt {
    pub(crate) fn new(what: Thrown, from: Point, velocity: Vec3, size: f32, by: (Biter, f32)) -> Self {
        Self { entity: Entity { velocity, ..Entity::at(from) }, what, size, age: 0.0, by: Some(by) }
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
    pub fn of(dragon: &Animal) -> Self {
        Self {
            seen: Creature::animal(dragon),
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
/// by its volume, in 3 dimensions, its hide by its surface, in 2, and its teeth by its length, in 1.
pub(crate) fn yields(hatched: u32, size: f32, dimensions: i32) -> u32 {
    (hatched as f32 * size.powi(dimensions)).round() as u32
}

/// How much health each attack takes.
pub(crate) fn damage(strike: Strike, size: f32) -> f32 {
    match strike {
        Strike::Claws => 20.0 * size.powf(0.75),
        Strike::Tail => 12.0 * size.powf(0.75),
        Strike::Ice => 14.0 * size.powf(0.5),
        // That's up to how cold it is.
        Strike::Cold => 0.0,
        // Dragons have none of these: see `Kind::bite`.
        Strike::Pick | Strike::Leap | Strike::Swipe => 0.0,
        // Two make a wolf give up.
        Strike::Kick => 20.0 * size,
    }
}

/// How far each attack reaches, in blocks: from its body, its mouth, or for a kick, its middle.
pub fn reach(strike: Strike, size: f32) -> f32 {
    match strike {
        Strike::Claws => 0.6 + 0.45 * size,
        Strike::Tail => 1.2 + 0.9 * size,
        Strike::Ice => 24.0 + 7.0 * size,
        Strike::Cold => 6.0 + 3.0 * size,
        // See `Kind::bite_reach`, and `lunges`.
        Strike::Pick | Strike::Leap | Strike::Swipe => 0.0,
        Strike::Kick => 2.0 * size,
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
    at: Point,
    /// Where it isn't any more, as far as it knows.
    lost: bool,
    /// Whether it's another dragon, and how far its neck sticks out from its middle then, in blocks.
    rival: Option<f32>,
}

impl Target {
    fn of(c: &Creature) -> Self {
        Self { who: c.who, at: c.seen_at, lost: false, rival: None }
    }

    /// Whether it's an animal that's known to be here.
    fn is_game(&self) -> bool {
        !self.lost && self.who.as_animal().is_some()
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
    pub(crate) fn facing(&self) -> Vec3 {
        Vec3::new(self.yaw.sin(), 0.0, -self.yaw.cos())
    }

    /// Where its breath comes from.
    pub fn mouth(&self) -> Point {
        let size = self.life.size(self.kind);
        self.pos + (self.facing() * 2.1 + Vec3::Y * 1.3) * size
    }

    /// All of it that's in the way of things. A dragon's neck and tail stick out far. What can be hit is in `hitboxes`.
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

    /// How far a point is from its body.
    pub(crate) fn away_from(&self, to: Point) -> f32 {
        self.body().nearest(to).distance(to)
    }

    /// Whether it's where it lies at home, or right over or under that.
    pub(crate) fn is_at(&self, home: Point) -> bool {
        flat(home - self.pos).length() <= 1.0 && (self.pos.y - home.y).abs() <= 4.0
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

    /// Whether there's something over any of these columns that a dragon can't fly through, higher than `lo` and `hi`.
    fn is_roofed(&self, lo: IVec3, hi: IVec3) -> bool {
        columns_between(lo, hi).any(|(x, z)| {
            let is_lower = self.top(x, z).is_some_and(|top| top <= hi.y);
            !is_lower && self.is_under(IVec3::new(x, hi.y, z), stops_flight)
        })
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

impl Setting {
    /// Fly towards a point for a tick, over whatever is in the way. From under rock, it walks out first.
    pub(crate) fn soar(&self, dragon: &mut Animal, to: Point, speed: f32) {
        let left = to - dragon.pos;
        let (way, far) = (flat(left).normalize_or_zero(), flat(left).length());
        let side = Vec3::new(-way.z, 0.0, way.x) * dragon.size().0 / 2.0;
        let ahead = (0..=AHEAD).step_by(2).map(|d| d as f32).filter(|d| *d < far);
        let ahead = ahead.flat_map(|d| [-1.0, 0.0, 1.0].map(|s| dragon.pos + way * d + side * s));
        let highest = ahead.filter_map(|p| self.world.skyline(p)).fold(f32::MIN, f32::max);
        // It comes down where it wants to be.
        let over = if far > 2.0 { highest + OVER } else { f32::MIN };
        let (lo, hi) = dragon.body().cells();
        // Also from right under where it wants to be, unless that's under the same roof.
        let below = to.y.ceil() as i32 - 1;
        let is_between = || cells_between(lo.with_y(hi.y + 1), hi.with_y(below)).any(|p| self.world.stops_birds(p));
        if over > dragon.pos.y && self.world.is_roofed(lo, hi) || below > hi.y && is_between() {
            return self.walk_out(dragon);
        }
        // The next roof has another way out.
        dragon.route = dragon.route.take().filter(|route| route.aim != Aim::Dark);
        let height = to.y.max(over);
        let up = height - dragon.pos.y;
        // First up, and then on.
        let on = if over > dragon.pos.y { (1.0 - (over - dragon.pos.y) / 3.0).clamp(0.0, 1.0) } else { 1.0 };
        let on = way * (far * 1.5).min(speed) * on;
        self.world.beat(dragon, on + Vec3::Y * (up * 2.0).clamp(-0.7 * speed, 0.6 * speed));
    }

    /// Walk to the nearest open sky for a tick. If it's in the air, it comes down first.
    fn walk_out(&self, dragon: &mut Animal) {
        let (width, tall) = dragon.size();
        // It doesn't stop right in the middle.
        let half = Vec3::new(1.0, 0.0, 1.0) * (width / 2.0 + ARRIVES);
        self.finds_room(dragon, Aim::Dark, |feet| {
            // Not wrapped around, or its sides could be at both ends of the world.
            let head = center(feet).raw() + Vec3::Y * tall;
            !self.world.is_roofed((head - half).floor().as_ivec3(), (head + half).floor().as_ivec3())
        });
        let wanted = if dragon.next_to(Aim::Dark).is_some() { dragon.walk(&self.world, WALKS) } else { Vec3::ZERO };
        dragon.step(&self.world, wanted, dragon.hops);
    }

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
}

impl Turn<'_> {
    /// What it does in a tick.
    pub(crate) fn tick_dragon(
        &mut self,
        dragon: &mut Animal,
        others: &[Creature],
        prey: &[Creature],
        rivals: &[Rival],
    ) {
        let lair = self.lair_of(dragon);
        let home = lair.middle();
        let size = dragon.life.size(dragon.kind);
        dragon.until_attack -= TICK;
        self.flap(dragon, size);
        self.melt(dragon);
        dragon.gives_way -= TICK;
        let (me, life) = (Who::Animal(dragon.id), dragon.life);
        let is_other = |r: &&Rival| r.seen.who != me && !territory::is_family(&r.life, &life);
        if dragon.gives_way > 0.0 {
            let near = |r: &&Rival| r.seen.pos.distance(dragon.pos) < YIELDS;
            let near = rivals.iter().filter(is_other).find(near).filter(|_| dragon.pos.distance(home) > GUARDS);
            if let Some(near) = near {
                (dragon.attack, dragon.foe, dragon.asleep) = (None, None, false);
                let away = flat(dragon.pos - near.seen.pos).normalize_or(Vec3::X) * 40.0;
                self.soar(dragon, dragon.pos + away + Vec3::Y * 5.0, FLIES);
                return;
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
        let hungry = !dragon.is_young() && !dragon.too_warm && dragon.gives_way <= 0.0 && dragon.would_hunt(self.time);
        // Once it ate, it chooses again by how hungry it still is.
        if !hungry || dragon.kill.is_some() {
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
            self.soar(
                dragon,
                dragon.pos + flat(dragon.pos - from).normalize_or(Vec3::X) * 40.0 + Vec3::Y * 10.0,
                FLIES,
            );
            return;
        }
        // However angry it is, it gets out of the heat.
        if dragon.too_warm && dragon.pos.distance(home) > GUARDS {
            (dragon.attack, dragon.foe, dragon.drives_out) = (None, None, None);
            self.soar(dragon, home, FLIES);
            return;
        }
        let angry_at = dragon.foe.map(|f| match foe {
            Some(foe) => Target { rival: rival.map(|r| r.life.size(Kind::IceDragon)), ..Target::of(&foe) },
            None => Target { who: f.who, at: f.at, lost: true, rival: None },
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
            return;
        }
        if hungry {
            dragon.drives_out = None;
            self.search(dragon, home);
            return;
        }
        if let Some(nest) = dragon.drives_out {
            dragon.asleep = false;
            self.soar(dragon, nest.middle() + Vec3::Y * WAITS_HIGH, FLIES);
            return;
        }
        if !dragon.is_at(home) {
            // It may have lost its nest in its sleep.
            dragon.asleep = false;
            self.soar(dragon, home, FLIES);
            return;
        }
        dragon.step(&self.world, Vec3::ZERO, false);
        if let Some(comer) = comer {
            dragon.asleep = false;
            dragon.turn_to(flat(comer.pos - dragon.pos));
            self.roar(dragon, size);
            return;
        }
        let sleeps = dragon.kind.sleeps(self.hour(), dragon.habit);
        dragon.asleep = sleeps;
        if !sleeps {
            self.speak_idly(dragon, Sound::Huff, BREATHES);
        }
    }
}

impl Setting {
    /// The closest that it would eat, of what it notices, and gets at from the air. It doesn't wait over a roof.
    fn game_of(&self, dragon: &mut Animal, others: &[Creature], prey: &[Creature]) -> Option<Target> {
        let from = dragon.middle();
        let hungry = dragon.food < HUNTS_FROM;
        let players = others.iter().filter(|c| hungry && c.as_player().is_some());
        let game: Vec<_> = players.chain(prey).filter(|c| dragon.has_room_for(c)).collect();
        let nearest = dragon.picks(game.into_iter(), HUNTS, |c| is_clear(&self.world, from, c.seen_at));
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
        self.soar(dragon, ahead.with_y(ground + CRUISES), FLIES);
    }
}

impl Turn<'_> {
    /// Fight someone, or hunt them.
    fn attack(&mut self, dragon: &mut Animal, target: Target, others: &[Creature]) {
        let size = dragon.life.size(dragon.kind);
        let (from, to) = (dragon.mouth(), target.at - dragon.middle());
        // It's quiet while it hunts animals.
        if dragon.foe.is_some() || !target.is_game() {
            self.roar(dragon, size);
        }
        dragon.until_turn -= TICK;
        if dragon.until_turn <= 0.0 {
            let random = &mut self.animals.random;
            (dragon.until_turn, dragon.closes_in) = (random.between(ROUND.0, ROUND.1), random.next() < 0.5);
        }
        if let Some(mut attack) = dragon.attack.take() {
            let (lasts, starts, rests) = attack.strike.times();
            let before = attack.time;
            attack.time += TICK;
            let follows = if before < starts { 1.0 } else { eases(FOLLOWS) };
            let way = (target.at - from).normalize_or(attack.way);
            attack.way = attack.way.lerp(way, follows).normalize_or(way);
            if (before..attack.time).contains(&starts) {
                self.strike_with(dragon, attack, target, others);
            }
            if attack.time < lasts {
                dragon.attack = Some(attack);
            } else {
                dragon.until_attack = rests;
            }
        } else if dragon.until_attack <= 0.0 && !dragon.staggers() {
            let behind = flat(to).normalize_or_zero().dot(dragon.facing()) < -0.3;
            let sees = !target.lost && is_clear(&self.world, dragon.middle(), target.at);
            let luck = self.animals.random.next();
            let strike = choose(size, target.away_from(dragon), behind, sees, target.is_game(), luck);
            dragon.attack = strike.map(|strike| Attack { strike, time: 0.0, way: to.normalize_or(Vec3::NEG_Y) });
        }
        self.close_in(dragon, target, size);
        // It looks at them, unless it hits them with its tail.
        if dragon.attack.is_none_or(|a| a.strike != Strike::Tail) && flat(to).length() > 0.5 {
            dragon.turn_to(flat(to));
        }
    }
}

impl Setting {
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
            return self.soar(dragon, target.at, FLIES);
        }
        // It can't wear down game, only catch it. And two dragons that each kept over the other would rise forever.
        if (dragon.closes_in || target.is_game()) && !target.lost {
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
            return self.soar(dragon, beside, FIGHTS);
        }
        // In the air, as far off as its breath gets, or around where they went.
        let off = 0.55 * reach(Strike::Cold, size);
        let around = Vec3::new(-way.z, 0.0, way.x) * if dragon.habit < 0.5 { 4.0 } else { -4.0 };
        let hover = target.at + way * -off + around + Vec3::Y * (2.5 + size);
        self.soar(dragon, hover, if is_still { 0.3 * FIGHTS } else { FIGHTS });
    }
}

impl Turn<'_> {
    /// What an attack does as it hits.
    fn strike_with(&mut self, dragon: &mut Animal, attack: Attack, target: Target, others: &[Creature]) {
        let size = dragon.life.size(dragon.kind);
        let hurts = damage(attack.strike, size);
        match attack.strike {
            // A miner's blow is `swing` in `skeletons.rs`, and the others are in `lunges.rs`.
            Strike::Pick | Strike::Leap | Strike::Swipe => {}
            Strike::Claws | Strike::Tail => {
                let is_tail = attack.strike == Strike::Tail;
                let in_reach = |t: &Target| {
                    let to = flat(t.at - dragon.pos).normalize_or_zero().dot(dragon.facing());
                    t.away_from(dragon) < reach(attack.strike, size) && if is_tail { to < 0.3 } else { to > -0.3 }
                };
                let is_target = |c: &Creature| c.who == target.who;
                let more = others.iter().filter(|c| !is_target(c) && c.kind != Some(dragon.kind)).map(Target::of);
                let hit = std::iter::once(target).chain(more).filter(|t| !t.lost && in_reach(t));
                let hit: Vec<_> = hit.filter(|t| is_clear(&self.world, dragon.middle(), t.at)).collect();
                self.make_noise(Sound::Throw, dragon.middle());
                let push = |t: &Target| {
                    let away = flat(t.at - dragon.pos).normalize_or_zero();
                    away * if is_tail { 11.0 } else { 5.0 } + Vec3::Y * 3.0
                };
                let hit: Vec<_> = hit.iter().map(|t| (t.who, Harm::bite(hurts, push(t)))).collect();
                hit.into_iter().for_each(|(victim, harm)| self.hurt(Actor::Animal(dragon), victim, harm));
            }
            Strike::Ice => {
                let (from, size) = (dragon.mouth(), 0.8 + 0.3 * size);
                let velocity = throw(target.at - from);
                self.entities.bolts.push(Bolt::new(Thrown::Ice, from, velocity, size, (Biter::of(dragon), hurts)));
                self.make_noise(Sound::Throw, from);
            }
            Strike::Kick => {}
            Strike::Cold => {
                self.make_noise_as_loud(Sound::ColdBreath, dragon.mouth(), size.sqrt());
            }
        }
    }
}

impl Setting {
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
}

impl Sim {
    /// Let ice fly that dragons threw.
    pub(crate) fn tick_bolts(&mut self) {
        let mut bolts = std::mem::take(&mut self.entities.bolts);
        bolts.retain_mut(|bolt| self.fly_bolt(bolt));
        self.entities.bolts = bolts;
    }

    /// Returns whether it still flies.
    fn fly_bolt(&mut self, bolt: &mut Bolt) -> bool {
        bolt.hold_still();
        bolt.age += TICK;
        bolt.velocity.y -= FALLS * TICK;
        let (from, to) = (bolt.pos, bolt.pos + bolt.velocity * TICK);
        let (direction, far) = ((to - from).normalize_or_zero(), from.distance(to));
        // Spiders get through webs, and a dragon's ice doesn't hurt those it lives with.
        let lives_with = |a: &Animal| bolt.by.as_ref().is_some_and(|(by, _)| territory::is_family(&by.life, &a.life));
        let passes = |a: &Animal| match bolt.what {
            Thrown::Web => a.kind == Kind::CaveSpider,
            Thrown::Ice => a.kind == Kind::IceDragon && lives_with(a),
        };
        let mine = |a: &Animal| passes(a) || bolt.by.as_ref().is_some_and(|(by, _)| by.who == Who::Animal(a.id));
        let who = self.hit_between(from, to, 0, |sim, who| {
            who.as_animal().and_then(|id| sim.entities.animals.by_id(id)).is_some_and(mine)
        });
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
                Who::Player(id) => self.someone(id).map(|p| p.body()),
                Who::Animal(id) => self.entities.animals.by_id(id).map(|a| a.body()),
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
        if let (Some((who, _)), Some((by, hurts))) = (hit, &bolt.by) {
            let harm = Harm::bite(*hurts, flat(direction) * 4.0).flying(direction);
            self.turn().hurt(Actor::Thrown(by.clone()), who, harm);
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
                    self.world.freeze_over(p);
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
}

impl Setting {
    /// How warm a place is to something made of ice. What counts is the air, and fires, but not the sun.
    fn warmth_for_ice(&self, at: Point) -> f32 {
        self.temperature(at.floor().as_ivec3()) + FLAMES * self.heat.warm_radiation_at(&self.world, at)
    }
}

impl Turn<'_> {
    /// It melts where it's warm.
    fn melt(&mut self, dragon: &mut Animal) {
        if !self.ticks.wrapping_add(dragon.id).is_multiple_of(TICK_RATE as u32) {
            return;
        }
        let at = dragon.middle();
        let warm = self.warmth_for_ice(at);
        dragon.too_warm = warm > WARMEST;
        let melts = melts(warm, dragon.life.size(dragon.kind), TICK_RATE as f32 * TICK);
        self.drain(Hazard::Melting, dragon, dragon.life.health(dragon.kind) * melts);
    }
}

impl Sim {
    /// All dragons live, wherever they are, and those are there that a player could see now. The others are in
    /// `Ecology::dragons`.
    pub(crate) fn tick_dragons(&mut self, players: &Crowd) {
        let mut away = std::mem::take(&mut self.animals.ecology.dragons);
        if !away.is_empty() {
            self.live_away(&mut away);
        }
        let (all, Animals { random, .. }) = (&mut self.entities.animals, &mut self.around.animals);
        territory::meet_real(all, random);
        territory::meet_across(&mut away, all, random);
        away.retain(|d| !d.is_dead());
        territory::drive_out(&mut away, all, &self.around.world.land, random);
        self.animals.ecology.dragons = away;
        self.move_eggs();
        let away = std::mem::take(&mut self.animals.ecology.dragons);
        for dragon in away {
            match self.dragon_comes(&dragon, players) {
                Some(mut new) => {
                    (new.food, new.health, new.life) = (dragon.food, dragon.health, dragon.life);
                    (new.hunts_at, new.drives_out, new.gives_way) =
                        (dragon.hunts_at, dragon.drives_out, dragon.gives_way);
                    new.unsated = dragon.unsated;
                    new.gives_up_nest = dragon.gives_up_nest;
                    if let Some(mut prey) = dragon.carcass {
                        prey.pos = new.in_claws(&prey);
                        prey.hold_still();
                        self.entities.animals.push(*prey);
                        let last = self.entities.animals.len() - 1;
                        new.kill = Some(Kill { grip: Grip::Held, ..Kill::of(&self.entities.animals[last]) });
                    }
                    self.entities.animals.push(new);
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
    pub fn settle_dragons(&mut self) {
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
        let last = self.around.animals.ecology.flew.replace(self.around.time).unwrap_or(self.time);
        let seconds = (self.time - last).clamp(0.0, DAY);
        let (land, players) = (self.world.land.clone(), self.entities.me.whereabouts().0);
        let forecast = Forecast::new(&self.weather(), self.time);
        let (all, Animals { random, .. }) = (&mut self.entities.animals, &mut self.around.animals);
        let regions = self.around.populations.regions_mut();
        let mut wilds = Wilds {
            regions,
            real: all,
            players: &players,
            forecast: &forecast,
            time: self.around.time,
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
            self.turn().shed_saddle(&mut animal);
        }
    }

    /// Those that are there think about where to hunt, too.
    pub(crate) fn plan_hunts(&mut self, seconds: f32) {
        let is_out = |a: &Animal| {
            let is_free = !a.is_dead() && !a.is_young() && !a.too_warm && a.kill.is_none();
            a.kind == Kind::IceDragon && is_free && a.would_hunt(self.time)
        };
        let mut hunt: Vec<usize> =
            (0..self.entities.animals.len()).filter(|&i| is_out(&self.entities.animals[i])).collect();
        hunt.retain(|&i| {
            let dragon = &mut self.entities.animals[i];
            dragon.until_meal -= seconds;
            let there = dragon.hunts_at.is_some_and(|at| at.distance(dragon.pos.xz()) < away::LOOKS);
            if there && self.around.animals.random.next() < seconds / SEARCHES {
                dragon.hunts_at = None;
            }
            dragon.hunts_at.is_none() && dragon.until_meal <= 0.0
        });
        if hunt.is_empty() {
            return;
        }
        let players = self.entities.me.whereabouts().0;
        let forecast = Forecast::new(&self.weather(), self.time);
        let (all, Animals { random, .. }) = (&mut self.entities.animals, &mut self.around.animals);
        let regions = self.around.populations.regions_mut();
        let wilds = Wilds {
            regions,
            real: all,
            players: &players,
            forecast: &forecast,
            time: self.around.time,
            random,
            may_choose: true,
            caught: Vec::new(),
        };
        for i in hunt {
            let at = wilds.choose(&wilds.real[i]);
            (wilds.real[i].hunts_at, wilds.real[i].until_meal) = (at, SEARCHES);
        }
    }

    /// Now and then: the young leave, and those without a lair look for one.
    pub(crate) fn contend_for_lairs(&mut self, days: f32) {
        let land = self.world.land.clone();
        if !self.animals.ecology.has_dragons {
            return;
        }
        let (all, Animals { ecology, random, .. }) = (&mut self.entities.animals, &mut self.around.animals);
        territory::contend(&mut ecology.dragons, all, (&land, &land.lairs()), random, days);
        ecology.dragons.retain(|d| !d.is_dead());
        self.move_eggs();
    }

    /// The eggs go where their mother moved to, before the young would go back to them.
    fn move_eggs(&mut self) {
        let (all, Animals { ecology, .. }) = (&mut self.entities.animals, &mut self.around.animals);
        let left = territory::take_eggs_along(&mut ecology.nests, all.iter().chain(&ecology.dragons));
        ecology.old_nests.extend(left);
    }
}

impl Setting {
    /// One goes where no player sees it, and takes along what it has in its claws.
    pub(crate) fn dragon_leaves(&mut self, all: &mut List<Animal>, mut dragon: Animal) {
        let kill = dragon.kill.take().filter(|k| k.grip != Grip::Lies);
        let prey = kill.and_then(|k| all.iter().position(|a| a.id == k.id && a.is_dead()));
        dragon.carcass = prey.map(|i| Box::new(all.remove(i)));
        (dragon.foe, dragon.attack) = (None, None);
        self.animals.ecology.dragons.push(dragon);
    }
}

impl Sim {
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
        let random = &mut self.around.animals.random;
        // Where it is, if that's far enough off.
        let comes_by = (players.distance(at) > PASSES * near).then_some(at);
        let to = (0..8).find_map(|i| {
            let way = Vec2::from_angle(random.between(0.0, std::f32::consts::TAU));
            let around = players.nearest(at)? + way * (near - 5.0);
            let to = comes_by.filter(|_| i == 0).unwrap_or(around);
            let ground = self.around.world.skyline(to.with_y(0.0))?;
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
        let mut dragon = Animal::at(Kind::IceDragon, sim.entities.me.player.pos + Vec3::X * 20.0);
        (dragon.food, dragon.life) = (1.0, Life::aged(LIVES / 2.0));
        // It stays at home, as it's fed.
        dragon.lair = Some(Lair { at: dragon.pos.floor().as_ivec3(), age: 0.0 });
        sim.animals.ecology.dragons = vec![dragon];
        let wait = |sim: &mut Sim| {
            (0..240).for_each(|_| sim.tick(&crate::Input::default()));
            let here = sim.entities.animals.iter().filter(|a| a.kind == Kind::IceDragon).count();
            (here, sim.animals.ecology.dragons.len())
        };
        assert_eq!(wait(&mut sim), (1, 0));
        let dragon = sim.entities.animals.iter_mut().find(|a| a.kind == Kind::IceDragon).unwrap();
        dragon.pos.x += 2000.0;
        sim.tick(&crate::Input::default());
        assert_eq!(sim.animals.ecology.dragons.len(), 1);
    }

    #[test]
    fn it_only_goes_for_players_when_it_is_quite_hungry() {
        let sim = crate::made::sim(1, 1);
        let players: Vec<_> = sim.everyone().map(Creature::player).collect();
        let hunts = |food: f32| {
            let mut dragon = Animal::at(Kind::IceDragon, sim.entities.me.player.pos + Vec3::Y * 6.0);
            (dragon.food, dragon.unsated, dragon.life) = (food, true, Life::aged(100.0));
            sim.game_of(&mut dragon, &players, &[]).is_some()
        };
        assert_eq!([0.4, 0.6].map(hunts), [true, false]);
    }

    #[test]
    fn it_forgets_where_it_was_off_to_once_it_caught_something() {
        let mut sim = crate::made::sim(1, 1);
        // Or it's too warm to hunt.
        sim.time = crate::climate::WINTER + 4.5 * DAY;
        let mut dragon = Animal::at(Kind::IceDragon, sim.entities.me.player.pos + Vec3::Y * 6.0);
        (dragon.food, dragon.life) = (0.4, Life::aged(100.0));
        let deer = Animal::at(Kind::Deer, dragon.pos + Vec3::X * 20.0);
        let mut stays = |kill| {
            (dragon.kill, dragon.hunts_at) = (kill, Some(sim.entities.me.player.pos.xz()));
            sim.turn().tick_dragon(&mut dragon, &[], &[], &[]);
            dragon.hunts_at.is_some()
        };
        assert_eq!([None, Some(Kill::of(&deer))].map(&mut stays), [true, false]);
    }

    #[test]
    fn one_that_is_driven_out_of_its_nest_fights_for_it_and_moves() {
        let mut sim = crate::made::sim(1, 4);
        sim.animals.spawning = true;
        sim.time = crate::climate::WINTER + 4.5 * DAY;
        // Or they'd kill the player.
        sim.rules.cheats = true;
        sim.act(&crate::Action::Spectate);
        let here = sim.entities.me.player.pos;
        let [nest, home, free] =
            [20.0, 1500.0, 6000.0].map(|x| Lair { at: (here + Vec3::X * x).floor().as_ivec3(), age: 0.0 });
        sim.world.land.have_lairs(vec![nest, home, free]);
        let mut dragon = |years: f32, off: f32, lair: Lair| {
            let mut dragon = Animal::at(Kind::IceDragon, here + Vec3::new(off, 0.0, 20.0));
            (dragon.food, dragon.life, dragon.lair) = (1.0, Life::aged(years), Some(lair));
            dragon.health = dragon.life.health(dragon.kind);
            sim.entities.animals.push(dragon);
        };
        dragon(100.0, 20.0, nest);
        dragon(160.0, -20.0, home);
        sim.entities.animals[1].drives_out = Some(nest);
        let mut hurt = [false; 2];
        let is_over = (0..(120.0 / TICK) as u32).any(|_| {
            sim.tick(&crate::Input::default());
            let (all, Animals { ecology, .. }) = (&sim.entities.animals, &sim.animals);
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
        let at = sim.entities.me.player.pos.floor().as_ivec3();
        let mut dragon = Animal::at(Kind::IceDragon, sim.entities.me.player.pos);
        (dragon.id, dragon.food, dragon.life) = (1, 1.0, Life::aged(100.0));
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
            (raider.id, raider.pos, raider.gives_way) = (2, dragon.pos + Vec3::X * 15.0, f32::from(gives_way));
            let mut wolf = Animal::at(Kind::Wolf, dragon.pos + Vec3::X * 5.0);
            wolf.id = 3;
            let [raider, wolf] = [Rival::of(&raider), Rival::of(&wolf)];
            dragon.anger_at(raider.seen.who, raider.seen.pos, ANGRY);
            sim.turn().tick_dragon(&mut dragon, &[wolf.seen, raider.seen], &[], &[raider]);
            let foe = if gives_way { wolf } else { raider };
            assert_eq!(dragon.foe.map(|f| f.who), Some(foe.seen.who), "gives way: {gives_way}");
        }
    }

    #[test]
    fn far_under_its_nest_it_is_not_at_home() {
        let dragon = Animal::at(Kind::IceDragon, Vec3::ZERO);
        assert_eq!([0.0, -3.0, 20.0].map(|up| dragon.is_at(dragon.pos + Vec3::Y * up)), [true, true, false]);
    }

    #[test]
    fn it_wakes_up_when_its_nest_is_elsewhere() {
        for (off, asleep) in [(0.0, true), (400.0, false)] {
            let mut sim = crate::made::sim(1, 1);
            // Late at night.
            sim.time = crate::climate::WINTER + 5.0 * DAY;
            let mut dragon = at_nest(&sim, off);
            dragon.asleep = true;
            sim.turn().tick_dragon(&mut dragon, &[], &[], &[]);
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
        sim.entities.me.player.pos = Point::from(Vec3::new(top.x as f32, 210.0, top.y as f32));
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

    /// A dragon this old on the floor of a hall of rock in the sky, so high, that's open to the east for so many blocks on
    /// each side of the middle. With a shaft, it's open to the sky over the dragon.
    fn in_hall(sim: &mut Sim, years: f32, (high, open): (i32, i32), has_shaft: bool) -> (Animal, IVec3) {
        let floor = IVec3::Y * (crate::made::GROUND + 30);
        sim.world.prepare(0, 0);
        for (x, z) in (-10..=18i32).flat_map(|x| (-10..=10i32).map(move |z| (x, z))) {
            let is_wall = x == -10 || x <= 10 && z.abs() == 10 || x == 10 && z.abs() > open;
            let is_shaft = has_shaft && x.abs() <= 5 && z.abs() <= 5;
            let is_rock = |up: i32| up == 0 || is_wall || up > high && x <= 10 && !is_shaft;
            for up in (0..=high + 3).filter(|up| is_rock(*up)) {
                sim.world.put(floor + IVec3::new(x, up, z), Block::Stone);
            }
        }
        let mut dragon = Animal::at(Kind::IceDragon, center(floor + IVec3::Y));
        (dragon.id, dragon.life) = (1, Life::aged(years));
        (dragon, floor)
    }

    /// Whether it gets over the hall in so many seconds, and how far aside it went before it was that high.
    fn flies_off(sim: &mut Sim, dragon: &mut Animal, seconds: f32, high: f32) -> (bool, f32) {
        let (from, mut aside) = (dragon.pos, 0.0f32);
        let to = from + Vec3::new(-60.0, high + 10.0, 0.0);
        let is_over = (0..(seconds / TICK) as u32).any(|_| {
            sim.ticks += 1;
            sim.animals.looks.set(0);
            sim.soar(dragon, to, FLIES);
            aside = aside.max(flat(dragon.pos - from).length());
            dragon.pos.y > from.y + high
        });
        (is_over, aside)
    }

    #[test]
    fn under_rock_it_walks_out_and_then_flies() {
        for years in [YOUNGEST, 100.0, OLDEST] {
            // Just wide enough, and just high enough.
            let mut sim = crate::made::sim(1, 3);
            let (width, tall) = {
                let mut d = Animal::at(Kind::IceDragon, Vec3::ZERO);
                d.life = Life::aged(years);
                d.size()
            };
            let hall = (tall.ceil() as i32, (width / 2.0).ceil() as i32);
            let (mut dragon, floor) = in_hall(&mut sim, years, hall, false);
            dragon.pos.z += 4.0;
            let (is_over, _) = flies_off(&mut sim, &mut dragon, 20.0, hall.0 as f32 + 4.0);
            assert!(is_over, "{years} years: at {}", dragon.pos - center(floor));
        }
    }

    #[test]
    fn it_gets_out_from_beside_a_wall_also_to_right_over_it_and_forgets_the_way() {
        let width = |years: f32| size(years) * Kind::IceDragon.size().0;
        // Its middle is farther from the wall than that of any cell where it fits.
        let years = (1..=OLDEST as i32).map(|y| y as f32).find(|y| width(*y) >= 3.9).unwrap();
        let mut sim = crate::made::sim(1, 3);
        let (mut dragon, floor) = in_hall(&mut sim, years, (8, 4), false);
        dragon.pos.z += 9.5 - width(years) / 2.0 - 0.01;
        let to = dragon.pos + Vec3::Y * 25.0;
        let is_over = (0..(20.0 / TICK) as u32).any(|_| {
            sim.ticks += 1;
            sim.animals.looks.set(0);
            sim.soar(&mut dragon, to, FLIES);
            dragon.pos.y > to.y - 12.0
        });
        assert!(is_over, "at {}", dragon.pos - center(floor));
        assert!(dragon.next_to(Aim::Dark).is_none());
    }

    #[test]
    fn it_comes_down_from_the_ceiling_to_walk_out() {
        let mut sim = crate::made::sim(1, 3);
        let (mut dragon, floor) = in_hall(&mut sim, 100.0, (12, 4), false);
        (dragon.pos.y, dragon.airborne) = (dragon.pos.y + 7.0, 1.0);
        let (is_over, _) = flies_off(&mut sim, &mut dragon, 20.0, 9.0);
        assert!(is_over, "at {}", dragon.pos - center(floor));
    }

    #[test]
    fn in_an_open_shaft_it_just_flies_up() {
        let mut sim = crate::made::sim(1, 3);
        let (mut dragon, _) = in_hall(&mut sim, 100.0, (8, 4), true);
        let (is_over, aside) = flies_off(&mut sim, &mut dragon, 5.0, 10.0);
        assert!(is_over && aside < 2.0, "{aside}");
    }

    #[test]
    fn it_stays_on_the_ground_where_it_does_not_fit_through() {
        let mut sim = crate::made::sim(1, 3);
        let (mut dragon, floor) = in_hall(&mut sim, OLDEST, (8, 1), false);
        let (is_over, _) = flies_off(&mut sim, &mut dragon, 5.0, 12.0);
        assert!(!is_over && dragon.on_ground, "at {}", dragon.pos - center(floor));
    }

    #[test]
    fn it_lies_on_top_of_the_ground_however_high_that_turns_out_to_be() {
        let sim = crate::made::sim(1, 1);
        let at = sim.entities.me.player.pos.floor().as_ivec3();
        let top = sim.world.land.bare_ground(at.x, at.z) + 1;
        let mut dragon = Animal::at(Kind::IceDragon, sim.entities.me.player.pos);
        for (y, is) in [(top - 9, top), (top + 9, top + 9)] {
            dragon.lair = Some(Lair { at: at.with_y(y), age: 0.0 });
            assert_eq!((sim.lair_of(&mut dragon).at.y, dragon.lair.unwrap().at.y), (is, is));
        }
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
        assert!(
            Strike::ALL
                .into_iter()
                .filter(|&s| reach(s, 1.0) > 0.0)
                .all(|strike| reach(strike, old) > 1.5 * reach(strike, young))
        );
    }

    #[test]
    fn bigger_ones_give_more_and_old_ones_an_absurd_amount_of_meat() {
        let gives = |years: f32| {
            let mut dragon = Animal::at(Kind::IceDragon, Vec3::ZERO);
            dragon.life = Life::aged(years);
            let [meat, _, bones, hide, _, _, teeth] = dragon.gives().map(|g| g.1);
            [meat, bones, hide, teeth]
        };
        let ages = [0.0, 10.0, MATURE, 100.0, OLDEST].map(gives);
        assert_eq!(ages[0], [8, 8, 4, 1]);
        for i in 0..3 {
            assert!(ages.is_sorted_by(|a, b| a[i] < b[i]), "{ages:?}");
        }
        assert_eq!(ages.map(|gives| gives[3]), [1, 1, 2, 3, 4]);
        let [meat, _, hide, _] = ages[4];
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
