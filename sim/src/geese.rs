//! Geese: they live on open water, fly off south in flocks in autumn, and come back in spring. When and
//! where to is up to their herd: see `regions::herds`. Those that are real go after it.

use crate::animals::{Animal, Animals, Kind};
use crate::chunk::SIZE;
use crate::climate::{self, day_of_year};
use crate::hash::{HashMap, HashSet};
use crate::herding;
use crate::jobs::Job;
use crate::nests;
use crate::noise::{Random, hash01, place_hash};
use crate::paths::{self, Aim};
use crate::ranks::Sorts;
use crate::regions::real::Head;
use crate::senses::{Creature, Who};
use crate::tally::Why;
use crate::young::Life;
use crate::{ChunkPos, DAY, Flat, Point, Sim, Sound, TICK, TICK_RATE, Turn, World, heading};
use glam::{IVec3, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use std::f32::consts::{PI, TAU};

/// From which day of the year to which those that live elsewhere fly by to the south, and to the north.
const PASS_SOUTH: (f64, f64) = (6.3, 8.8);
const PASS_NORTH: (f64, f64) = (20.2, 22.5);
/// How near the nearest goose with a herd is that one without joins, in blocks.
const TOGETHER: f32 = 128.0;
/// About how many seconds it is from one that flies by to the next, and how many geese those have.
const PASSES: f32 = 130.0;
const PASSING: (f32, f32) = (7.0, 15.0);
/// How far to a side of the player they do, in blocks.
const ASIDE: f32 = 70.0;

/// How far from the middle of their herd's spot flocks land, in blocks each way, and how many places they look at.
const APART: f32 = 32.0;
const LOOKS: usize = 12;
/// How far from the player flocks fly, in blocks; how high over the ground; and how fast, and how fast they climb.
pub(crate) const SEEN: f32 = 260.0;
const HIGH: f32 = 42.0;
const SPEED: f32 = 14.0;
const CLIMB: f32 = 5.0;
/// How fast they are when they take off, and get faster each second.
const START: f32 = 5.0;
const FASTER: f32 = 1.2;
/// How far behind and beside the one in front each flies, in blocks.
const BEHIND: f32 = 2.0;
const BESIDE: f32 = 1.8;
/// How far apart the places are that a flock remembers of the way it came, in blocks: those behind fly along that.
const STEPS: f32 = 0.5;
/// How fast a flock that's going to land turns, at most, in radians per second, and how much faster or slower it gets.
const TURNS: f32 = 0.9;
const SLOWS: f32 = 2.5;
/// The circle that it makes over where it lands: how wide, in blocks from the middle, and how fast it flies there.
const CIRCLE: f32 = 21.0;
const CIRCLES: f32 = 9.5;
/// How high over the water it's when it starts on that, and when it's gone once around.
const COMES_IN: (f32, f32) = (15.0, 8.0);
/// How much it comes down for each block that it gets nearer, and how far it stays over trees.
const SLOPES: f32 = 0.35;
const OVER_TREES: f32 = 4.0;
/// How far ahead it looks for what's in its way, in blocks, and how far apart the places are that it looks at.
const AHEAD: f32 = 112.0;
const LOOKS_EVERY: f32 = 4.0;
/// Seconds from when one of a flock goes down to when the next does.
const LANDS_EVERY: f32 = 0.6;
/// How often it goes around, at most, when those that are down are scared, or there's no way down.
const MOST_ROUNDS: f32 = 3.0;
/// After so many, those that still see no way down are put there.
const LAST_ROUNDS: f32 = 6.0;

/// How long it's dusk before the sun sets, and dawn after it rises, in hours: when flocks go for a swim elsewhere.
const TWILIGHT: f32 = 1.5;
/// How often one that's home does, and how far that is, in blocks. It flies this high.
const GOES_OUT: f32 = 0.4;
const OUT: (f32, f32) = (70.0, 150.0);
const OUT_HIGH: f32 = 24.0;
/// How open the water is there, at least: this far each way, in blocks.
const OPEN: f32 = 5.0;
/// How much land there is between, at least, in blocks along the way: a shore that they rest on isn't enough.
const PARTS: f32 = 16.0;
/// Geese stay down in worse storms than this.
const CALM: f32 = 0.2;

/// For how many seconds one keeps watch until another takes over.
const RELIEVED: f32 = 40.0;
/// How many blocks closer that has to come before the flock leaves, and how many seconds after it was last noticed they
/// calm down.
const CLOSER: f32 = 3.0;
const CALMS: f32 = 6.0;
/// Seconds that they know where something was that they no longer notice.
const FORGETS: f32 = 60.0;
/// Seconds that one has its head down or up while it feeds, how often it's down, and how much of the way it gets in a second.
const DIPS: f32 = 4.0;
const DOWN: f32 = 0.7;
const BOWS: f32 = 3.0;
/// Seconds between the calls of a flock, and of a goose on the water.
const FLOCK_CALLS: (f32, f32) = (0.5, 1.8);
const CALLS: (f32, f32) = (15.0, 60.0);

/// How far one that's scared flies, in blocks.
const FLEES: (f32, f32) = (16.0, 45.0);
/// Seconds until it looks for a way to fly again, when there was none.
const TRIES_AGAIN: f32 = 3.0;
/// How many places it considers.
const PLACES: u32 = 50;
/// How near a flock that's down one has to be to join it, and how far off it's no longer of it, in blocks.
const JOINS: f32 = 30.0;
const STRAYS: f32 = 60.0;
/// Two flocks this close are one from then on. None has more than so many, unless it came like that.
const MEETS: f32 = 12.0;
const MOST: usize = 20;
/// How far from its middle a flock reaches: at least this, and so much more the more there are.
const ROOM: f32 = 2.0;
const ROOM_EACH: f32 = 1.2;
/// How far from its nest one goes along with its flock, in blocks.
const BY_NEST: f32 = 30.0;
/// How near its place in the flock one is there.
const THERE: f32 = 1.5;
/// Seconds that one keeps the same place in it, and that a flock stays somewhere, and how far it goes then.
const SHIFTS: f32 = 15.0;
const STAYS: (f32, f32) = (20.0, 60.0);
const MOVES: (f32, f32) = (8.0, 20.0);
/// How often it goes to water, rather than ashore.
const WET: f32 = 0.85;
/// Seconds that a flock is wary after any of it noticed something.
const WARY: f32 = 2.0;
const SWIMS: f32 = 1.0;
const SWIMS_OFF: f32 = 3.5;

/// Where a flock starts, from the player: as far as they're seen, on the way back from where it lands. Any further off, and
/// it would land at once.
fn starts(lands: Vec2, back: Vec2) -> Vec2 {
    let along = lands.dot(back);
    let left = along * along - lands.length_squared() + SEEN * SEEN;
    lands + back * (left.max(0.0).sqrt() - along).max(0.0)
}

/// Whether those from elsewhere fly by to the south, or to the north, if they do.
fn pass_south(time: f64) -> Option<bool> {
    let day = day_of_year(time);
    let within = |(from, to): (f64, f64)| (from..to).contains(&day);
    if within(PASS_SOUTH) { Some(true) } else { within(PASS_NORTH).then_some(false) }
}

/// Which dusk or dawn it is, counted from the start of the world, and how much of it is over, 0 to 1.
fn twilight(time: f64) -> Option<(i64, f32)> {
    let (sunrise, sunset) = climate::daylight(time);
    let hour = climate::hour(time);
    let day = 2 * (time / DAY).floor() as i64;
    let over = |from: f32| Some((hour - from) / TWILIGHT).filter(|over| (0.0..1.0).contains(over));
    over(sunrise).map(|over| (day, over)).or_else(|| Some((day + 1, over(sunset - TWILIGHT)?)))
}

/// Which way to fly to get onto the circle around where a flock lands, and around on that. `side` is 1 or -1.
fn way_around(to_middle: Vec2, side: f32) -> Vec2 {
    let far = to_middle.length() / CIRCLE;
    // Straight to where it touches the circle. From inside, slowly out to that.
    let aside = if far > 1.0 { (1.0 / far).asin() } else { PI / 2.0 + (1.0 - far) * 0.7 };
    Vec2::from_angle(aside * side).rotate(to_middle.normalize_or(Vec2::X))
}

/// Which way a flock flies after this many seconds of turning toward where it lands, and around that.
fn turned(at: Flat, heading: Vec2, goal: Point, seconds: f32) -> Vec2 {
    // Always the same, or it would turn back.
    let side = if goal.xz().luck(0x51DE) < 0.5 { 1.0 } else { -1.0 };
    let by = heading.angle_to(way_around(goal.xz() - at, side));
    Vec2::from_angle(by.clamp(-TURNS * seconds, TURNS * seconds)).rotate(heading).normalize()
}

/// Where a flock was when it went for a swim elsewhere, and in which `twilight` it last thought about that.
#[derive(Clone, Copy, PartialEq, Default)]
struct Outing {
    home: Option<Point>,
    thought: Option<i64>,
}

/// Geese that fly together, high up.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Flock {
    /// The first one leads.
    pub geese: Vec<Animal>,
    /// Where the one that leads should be.
    lead: Point,
    heading: Vec2,
    speed: f32,
    /// How high it flies.
    cruise: f32,
    /// Whether they're of those that live in the world, and not just passing by.
    #[serde(skip)]
    pub(crate) lives_here: bool,
    /// The water where it lands, if it does.
    pub(crate) goal: Option<Point>,
    until_call: f32,
    /// How high it flies over the ground.
    #[serde(skip)]
    high: f32,
    /// Where its first one was, and which way that flew, from the latest on.
    #[serde(skip)]
    trail: VecDeque<(Point, Vec2)>,
    /// How far around where it lands it's gone, in radians, and seconds until the next one goes down.
    #[serde(skip)]
    around: f32,
    /// How far around that it was when it started on this round, as it does again when it goes after those that fled.
    #[serde(skip)]
    starts: f32,
    #[serde(skip)]
    until_next: f32,
    /// How high it has to be to get over the trees below it.
    #[serde(skip)]
    clears: f32,
    /// The `id` of those of it that are down.
    #[serde(skip)]
    down: Option<u32>,
    #[serde(skip)]
    outing: Outing,
}

impl Flock {
    /// What a client elsewhere is told of one.
    pub(crate) fn seen(geese: Vec<Animal>) -> Self {
        Self {
            lives_here: false,
            geese,
            lead: Vec3::ZERO.into(),
            heading: Vec2::ZERO,
            speed: 0.0,
            cruise: 0.0,
            goal: None,
            until_call: 0.0,
            high: HIGH,
            trail: VecDeque::new(),
            around: 0.0,
            starts: 0.0,
            until_next: 0.0,
            clears: 0.0,
            down: None,
            outing: Outing::default(),
        }
    }

    fn new(mut geese: Vec<Animal>, lead: Point, heading: Vec2, speed: f32, goal: Option<Point>) -> Self {
        for (i, goose) in geese.iter_mut().enumerate() {
            (goose.asleep, goose.flight, goose.bows) = (false, None, 0.0);
            // They don't all beat their wings at once.
            goose.airborne = 1.0 + (i as f32 * 0.77).fract();
        }
        Self { lead, heading, speed, cruise: lead.y, goal, ..Self::seen(geese) }
    }

    /// Where each flies, in a V, and which way. Those behind come along the way that the first one went, so that it turns in
    /// a curve.
    fn places(&self) -> Vec<(Point, Vec2)> {
        let rows = self.geese.len() / 2;
        let mut middles = vec![(self.lead, self.heading)];
        let mut last = (self.lead, self.heading);
        // How far behind that the next row is.
        let mut left = BEHIND;
        for &(at, heading) in &self.trail {
            let far = last.0.xz().distance(at.xz());
            while middles.len() <= rows && left <= far {
                let share = left / far.max(1e-3);
                middles.push((last.0.lerp(at, share), last.1.lerp(heading, share).normalize_or(heading)));
                left += BEHIND;
            }
            left -= far;
            last = (at, heading);
        }
        while middles.len() <= rows {
            middles.push((last.0 + Vec3::new(last.1.x, 0.0, last.1.y) * -left, last.1));
            left += BEHIND;
        }
        let place = |i: usize| {
            let row = i.div_ceil(2);
            let (middle, heading) = middles[row];
            let side = if i.is_multiple_of(2) { row as f32 } else { -(row as f32) };
            let aside = heading.perp() * side * BESIDE;
            (middle + Vec3::new(aside.x, 0.0, aside.y), heading)
        };
        (0..self.geese.len()).map(place).collect()
    }

    /// Remember where the first one is, as far back as the last one needs it.
    fn leave_trail(&mut self) {
        if self.trail.front().is_none_or(|last| last.0.xz().distance(self.lead.xz()) >= STEPS) {
            self.trail.push_front((self.lead, self.heading));
            self.trail.truncate(((self.geese.len() / 2 + 1) as f32 * BEHIND / STEPS) as usize);
        }
    }

    /// Turn toward where it lands, and around that. Returns how high it should be, and how fast.
    fn come_in(&mut self, goal: Point) -> (f32, f32) {
        let far = goal.xz().distance(self.lead.xz());
        self.heading = turned(self.lead.xz(), self.heading, goal, TICK);
        if far < 1.4 * CIRCLE {
            self.around += self.speed / far.max(CIRCLE / 2.0) * TICK;
        }
        let round = ((self.around - self.starts) / TAU).min(1.0);
        let high = COMES_IN.0 + (COMES_IN.1 - COMES_IN.0) * round + (far - CIRCLE).max(0.0) * SLOPES;
        ((goal.y + high).min(self.cruise).max(self.clears), if far < 2.0 * CIRCLE { CIRCLES } else { SPEED })
    }

    /// How high it has to be now to get over all that's on its way to where it lands, as wide as it is, if it climbs from here
    /// on. `top` is how high what's in a column is.
    fn clears(&self, goal: Point, top: impl Fn(Flat) -> Option<i32>) -> f32 {
        let wide = (self.geese.len() / 2) as f32 * BESIDE;
        let sides = (wide / LOOKS_EVERY).ceil() as i32;
        let (mut at, mut heading) = (self.lead.xz(), self.heading);
        let mut clears = 0.0f32;
        for step in 0..=(AHEAD / LOOKS_EVERY) as i32 {
            let climbs = step as f32 * LOOKS_EVERY * CLIMB / SPEED;
            let aside = |i: i32| at + heading.perp() * (i as f32 / sides.max(1) as f32 * wide);
            let highest = (-sides..=sides).filter_map(|i| top(aside(i))).max();
            clears = highest.map_or(clears, |top| clears.max(top as f32 + OVER_TREES - climbs));
            heading = turned(at, heading, goal, LOOKS_EVERY / SPEED);
            at += heading * LOOKS_EVERY;
        }
        clears
    }

    /// Whether the next one goes down in this tick. `scared` is whether those that are down are.
    fn sends_one_down(&mut self, scared: bool) -> bool {
        self.until_next -= TICK;
        let lands = self.around - self.starts >= TAU && self.until_next <= 0.0 && (!scared || self.gives_up());
        if lands {
            self.until_next = LANDS_EVERY;
        }
        lands
    }

    /// Whether it's gone around for long enough, and lands however it can.
    fn gives_up(&self) -> bool {
        self.around >= MOST_ROUNDS * TAU
    }

    fn tick(&mut self) {
        let (to, fast) = self.goal.map_or((self.cruise, SPEED), |goal| self.come_in(goal));
        self.speed = if self.speed > fast {
            (self.speed - SLOWS * TICK).max(fast)
        } else {
            (self.speed + FASTER * TICK).min(fast)
        };
        // It climbs faster, and doesn't ease into it, if it would fly into something, as when it takes off next to trees.
        let hurries = self.lead.y < self.clears;
        let fastest = if hurries || to < self.lead.y { 2.0 * CLIMB } else { CLIMB };
        let up = ((to - self.lead.y) * if hurries { 4.0 } else { 1.0 }).clamp(-fastest, fastest);
        self.leave_trail();
        self.lead += Vec3::new(self.heading.x * self.speed, up, self.heading.y * self.speed) * TICK;
        let places = self.places();
        for (goose, (place, heading)) in self.geese.iter_mut().zip(places) {
            let velocity = Vec3::new(heading.x * self.speed, up, heading.y * self.speed);
            goose.hold_still();
            goose.velocity = velocity + ((place - goose.pos) * 0.8).clamp_length_max(5.0);
            goose.entity.pos += goose.entity.velocity * TICK;
            goose.airborne += TICK;
            goose.since_hit += TICK;
            goose.turn_to(goose.velocity);
        }
    }

    pub(crate) fn hold_still(&mut self) {
        self.geese.iter_mut().for_each(|g| g.hold_still());
    }
}

impl World {
    /// The y of the highest solid block at a place, if it's loaded.
    fn top_at(&self, at: Flat) -> Option<i32> {
        let at = at.floor();
        self.top(at.x as i32, at.y as i32)
    }

    /// Open water for a goose to fly to, away from something.
    fn water_to_land_on(&self, pos: Point, from: Point, mut random: impl FnMut() -> f32) -> Option<Point> {
        let away = pos.angle_from(from);
        (0..PLACES).find_map(|i| {
            // At worst, past it.
            let aside = if i < PLACES / 2 { 0.9 } else { PI };
            let angle = away + (random() * 2.0 - 1.0) * aside;
            let far = FLEES.0 + (FLEES.1 - FLEES.0) * random();
            self.place_to_float(pos.xz() + Vec2::from_angle(angle) * far)
        })
    }

    /// Where a goose floats, if there's nothing over it, so that a flock gets there and away again.
    fn water_under_sky(&self, at: Flat) -> Option<Point> {
        self.place_to_float(at).filter(|to| self.top_at(at).is_some_and(|top| (top as f32) < to.y))
    }

    /// The nearest water around a place, as the middle of a flock may be ashore, or its water frozen just there.
    fn water_near(&self, at: Flat) -> Option<Point> {
        let around =
            |far: i32| (0..LOOKS).map(move |i| at + Vec2::from_angle(i as f32 / LOOKS as f32 * TAU) * (far * 2) as f32);
        let mut places = std::iter::once(at).chain((1..=(MOVES.1 / 2.0) as i32).flat_map(around));
        places.find_map(|at| self.water_under_sky(at))
    }

    /// Other water that geese from here go to for a swim, if there's any: with land between. All flocks around prefer the same,
    /// so that who watches them learns where to wait.
    fn other_water(&self, from: Point, suits: impl Fn(Point) -> bool) -> Option<Point> {
        let here = ChunkPos::containing(from.floor());
        let middle = |pos: &ChunkPos| {
            let half = SIZE as f32 / 2.0;
            from.xz() + (Flat::new((pos.x * SIZE) as f32 + half, (pos.z * SIZE) as f32 + half) - from.xz())
        };
        let mut all = here.within((OUT.1 / SIZE as f32) as i32 + 1);
        all.retain(|pos| (OUT.0..OUT.1).contains(&middle(pos).distance(from.xz())));
        all.sort_by_rank(|pos| place_hash(self.seed() ^ 0x6EE5E, pos.x * SIZE, pos.z * SIZE));
        all.iter().find_map(|pos| {
            let at = middle(pos);
            let to = self.water_under_sky(at)?;
            let open = [Vec2::X, Vec2::Y, Vec2::NEG_X, Vec2::NEG_Y];
            let is_open = open.iter().all(|way| self.water_under_sky(at + *way * OPEN).is_some());
            let far = at.distance(from.xz());
            let between = (1..far as i32).map(|i| from.xz().lerp(at, i as f32 / far));
            let land = || between.filter(|p| self.place_to_float(*p).is_none()).count() as f32;
            (is_open && land() > PARTS && suits(to)).then_some(to)
        })
    }
}

/// Geese that are down together, on water or ashore. It decides what they do, and each of them goes along. It takes off as a
/// `Flock` to go far, and that's one of these again where it lands.
pub(crate) struct Raft {
    id: u32,
    /// The `id`s of those in it.
    geese: Vec<u32>,
    /// Where the middle of them is, and where it's going, or stays.
    middle: Point,
    at: Point,
    /// The tick when it goes elsewhere, and from when it can try to fly from something.
    moves_on: u32,
    flies_again: u32,
    /// For how many more seconds it's afraid, and of what's where.
    fear: f32,
    flees_from: Point,
    /// Where it bursts up to in this tick.
    flies_to: Option<Point>,
    asleep: bool,
    /// The `id` of the one that keeps watch, and the tick when another takes over.
    sentry: Option<u32>,
    relieved: u32,
    /// What that one noticed, and where the nearest of that is while they all have their heads up.
    noticed: Vec<Noticed>,
    alert: Option<Point>,
    /// Whether it calls out in this tick.
    warns: bool,
    /// The last tick in which more of it were still in the air, to land here.
    more_land: Option<u32>,
    outing: Outing,
}

/// Something that isn't close enough to flee from.
#[derive(Clone, Copy)]
struct Noticed {
    who: Who,
    at: Point,
    /// How far off it was when they were warned of it, in blocks, and the tick when they calm down.
    far: f32,
    until: u32,
    /// The last tick in which it was noticed.
    last: u32,
}

/// What a flock is like in a tick, all of it together.
struct Mood {
    middle: Point,
    /// Whether any of it are in the air.
    flies: bool,
    /// For how long any of it is afraid, and of what's where.
    scared: Option<(f32, Point)>,
    /// What the one that keeps watch notices, where, and how far off.
    seen: Vec<(Who, Point, f32)>,
    tired: bool,
}

/// What a goose has to know of what its flock does.
#[derive(Clone, Copy)]
pub(crate) struct Plan {
    at: Point,
    room: f32,
    flees_from: Option<Point>,
    flies_to: Option<Point>,
    asleep: bool,
    /// Which one has its head up, and what they all look at.
    sentry: Option<u32>,
    looks_at: Option<Point>,
}

impl Raft {
    fn new(id: u32, geese: Vec<u32>, at: Point, ticks: u32) -> Self {
        Self {
            id,
            geese,
            middle: at,
            at,
            moves_on: ticks + in_ticks(STAYS.0),
            flies_again: ticks,
            fear: 0.0,
            flees_from: at,
            flies_to: None,
            asleep: false,
            sentry: None,
            relieved: ticks,
            noticed: Vec::new(),
            alert: None,
            warns: false,
            more_land: None,
            outing: Outing::default(),
        }
    }

    /// Have one of them keep watch, and another after a while. One alone feeds like the others do.
    fn post(&mut self, geese: &HashMap<u32, &Animal>, ticks: u32) {
        let lost = self.sentry.is_some_and(|id| !self.geese.contains(&id));
        if !lost && (ticks < self.relieved || self.alert.is_some()) {
            return;
        }
        let can = |id: &&u32| geese.get(id).is_some_and(|g| !g.is_chick() && g.nest.is_none());
        let luck = |id: &u32| hash01(0x5E47, *id as i32, ticks as i32);
        let all = self.geese.iter().filter(|_| self.geese.len() > 1).filter(can);
        self.sentry = all.min_by(|a, b| luck(a).total_cmp(&luck(b))).copied();
        // If none can, one may soon, as when more of them land.
        self.relieved = ticks + if self.sentry.is_some() { in_ticks(RELIEVED) } else { TICK_RATE as u32 };
    }

    /// Keep an eye on what the one on watch notices. Returns where the nearest of that is that came closer, so that they
    /// leave. They get used to what stays where it is.
    fn look_out(&mut self, seen: &[(Who, Point, f32)], ticks: u32) -> Option<Point> {
        self.warns = false;
        let until = ticks + in_ticks(CALMS);
        let mut closer: Option<(Point, f32)> = None;
        for &(who, at, far) in seen {
            let mut known = self.noticed.iter_mut().find(|n| n.who == who);
            known.iter_mut().for_each(|n| n.last = ticks);
            let stirs = known.as_ref().is_none_or(|n| n.at != at);
            let was = known.as_ref().filter(|n| ticks < n.until).map(|n| n.far);
            if stirs {
                self.warns |= was.is_none();
                let now = Noticed { who, at, far: was.unwrap_or(far), until, last: ticks };
                match known {
                    Some(known) => *known = now,
                    None => self.noticed.push(now),
                }
            }
            if was.is_some_and(|was| far <= was - CLOSER) && closer.is_none_or(|c| far < c.1) {
                closer = Some((at, far));
            }
        }
        self.noticed.retain(|n| ticks < n.last + in_ticks(FORGETS));
        let far = |n: &&Noticed| n.at.distance(self.middle);
        let near = self.noticed.iter().filter(|n| ticks < n.until).min_by(|a, b| far(a).total_cmp(&far(b)));
        self.alert = near.map(|n| n.at);
        closer.map(|c| c.0)
    }

    /// Whether it goes for a swim elsewhere now, or back from there, in this `twilight`.
    fn goes_out(&self, (which, over): (i64, f32)) -> bool {
        let calm = self.fear <= 0.0 && self.alert.is_none() && !self.asleep && self.flies_to.is_none();
        let luck = |salt: u32| hash01(0x0D45 + salt, self.id as i32, which as i32);
        // It always goes back, and not all go at once.
        let wants = self.outing.home.is_some() || luck(0) < GOES_OUT;
        let lonely = self.geese.len() < 2 && self.outing.home.is_none();
        calm && wants && !lonely && self.outing.thought != Some(which) && over > luck(1) * 0.7
    }

    /// If it just burst up, those that couldn't, like goslings, or that sit on eggs, are a flock of their own from then on.
    /// Otherwise what scares them would scare the rest again, wherever that is by now.
    fn leave_behind(&mut self, geese: &HashMap<u32, &Animal>, ids: &mut u32, ticks: u32) -> Option<Self> {
        self.flies_to.take()?;
        let flies = |id: &u32| geese.get(id).is_some_and(|g| g.flight.is_some());
        let (up, left): (Vec<_>, Vec<_>) = self.geese.iter().partition(|id| flies(id));
        if up.is_empty() || left.is_empty() {
            return None;
        }
        let middle = Point::middle_of(left.iter().filter_map(|id| geese.get(id)).map(|g| g.pos))?;
        self.geese = up;
        *ids += 1;
        let left = Self::new(*ids, left, middle, ticks);
        Some(Self {
            fear: self.fear,
            flees_from: self.flees_from,
            flies_again: self.flies_again,
            outing: self.outing,
            ..left
        })
    }

    /// Of those of it that there are.
    fn mood(&self, geese: &HashMap<u32, &Animal>, threats: &[Creature], hour: f32) -> Option<Mood> {
        let its: Vec<&Animal> = self.geese.iter().filter_map(|id| geese.get(id).copied()).collect();
        let middle = Point::middle_of(its.iter().map(|g| g.pos))?;
        let down = || its.iter().filter(|g| g.flight.is_none());
        // One that notices something is enough. What's nearest is worse than what any of them only remembers.
        let heard = down().filter_map(|g| {
            let threat = g.hears_any(threats)?;
            Some((threat.pos.distance(g.pos), (WARY.max(g.fear), threat.pos)))
        });
        let heard = heard.min_by(|a, b| a.0.total_cmp(&b.0)).map(|h| h.1);
        let fears = || down().filter(|g| g.fear > 0.0).map(|g| (g.fear, g.warned_of.unwrap_or(g.flees_from)));
        Some(Mood {
            middle,
            flies: its.iter().any(|g| g.flight.is_some()),
            scared: heard.or_else(|| fears().max_by(|a, b| a.0.total_cmp(&b.0))),
            seen: match self.sentry.and_then(|id| geese.get(&id)).filter(|g| g.flight.is_none()) {
                Some(sentry) => {
                    let all = sentry.notices_all(threats);
                    all.map(|c| (c.who, c.pos, c.pos.distance(sentry.pos))).collect()
                }
                None => Vec::new(),
            },
            tired: 2 * its.iter().filter(|g| g.is_tired(hour)).count() > its.len(),
        })
    }

    fn decide(&mut self, mood: &Mood, world: &World, ticks: u32, random: &mut Random) {
        (self.middle, self.flies_to) = (mood.middle, None);
        self.fear -= TICK;
        if let Some((fear, from)) = mood.scared {
            (self.fear, self.flees_from) = (self.fear.max(fear), from);
        }
        let seen: &[_] = if self.fear <= 0.0 { &mood.seen } else { &[] };
        let closer = self.look_out(seen, ticks).map(|at| (WARY, at));
        if let Some((fear, from)) = closer {
            (self.fear, self.flees_from) = (fear, from);
        }
        if self.fear > 0.0 {
            self.alert = None;
            self.noticed.iter_mut().for_each(|n| n.until = n.until.min(ticks));
        }
        self.asleep = mood.tired && self.fear <= 0.0 && self.alert.is_none();
        if self.fear > 0.0 {
            if mood.scared.or(closer).is_some() && ticks >= self.flies_again {
                self.flies_again = ticks + in_ticks(TRIES_AGAIN);
                let water = world.water_to_land_on(self.middle, self.flees_from, || random.next());
                let land = || world.landing(Kind::Goose, self.middle, Some(self.flees_from), false, random);
                self.flies_to = water.or_else(land);
                self.at = self.flies_to.unwrap_or(self.middle);
            }
            self.moves_on = ticks + in_ticks(STAYS.0);
        } else if self.alert.is_some() {
            self.moves_on = self.moves_on.max(ticks + in_ticks(CALMS));
        } else if !mood.flies && self.at.xz().distance(self.middle.xz()) > JOINS {
            // It swam off, or couldn't get there.
            self.at = self.middle;
        } else if ticks >= self.moves_on && !self.asleep && !mood.flies {
            self.moves_on = ticks + in_ticks(random.between(STAYS.0, STAYS.1));
            self.at = world.next_for_geese(self.middle, random).unwrap_or(self.at);
        }
    }

    fn plan(&self) -> Plan {
        Plan {
            at: self.at,
            room: herding::room_for(self.geese.len(), (ROOM, ROOM_EACH)),
            flees_from: (self.fear > 0.0).then_some(self.flees_from),
            flies_to: self.flies_to,
            asleep: self.asleep,
            sentry: self.sentry,
            looks_at: self.alert,
        }
    }
}

impl Plan {
    /// Whether one feeds right now, with its head down.
    fn dips(&self, goose: &Animal, ticks: u32) -> bool {
        let shift = (ticks as f32 / in_ticks(DIPS) as f32 + goose.habit) as i32;
        let feeds = self.looks_at.is_none() && self.flees_from.is_none() && self.sentry != Some(goose.id);
        feeds && hash01(0xD195, goose.id as i32, shift) < DOWN
    }

    /// The place of one in its flock, which is another now and then.
    fn place(&self, goose: &Animal, ticks: u32) -> Flat {
        let shift = (ticks as f32 / in_ticks(SHIFTS) as f32 + goose.habit) as i32;
        let [angle, far] = [0, 1].map(|salt| hash01(0x6EE5 + salt, goose.id as i32, shift));
        self.at.xz() + Vec2::from_angle(angle * TAU) * far.sqrt() * self.room
    }
}

fn in_ticks(seconds: f32) -> u32 {
    (seconds * TICK_RATE as f32) as u32
}

/// Let each be in a flock with those around it. They stay in that, unless they lose it.
/// Those `aside` stay in theirs until they're back.
fn gather(rafts: &mut Vec<Raft>, geese: &[&Animal], aside: &[Animal], ids: &mut u32, ticks: u32) {
    let by_id: HashMap<u32, &Animal> = geese.iter().map(|g| (g.id, *g)).collect();
    let left: Vec<_> = rafts.iter_mut().filter_map(|raft| raft.leave_behind(&by_id, ids, ticks)).collect();
    rafts.extend(left);
    for raft in rafts.iter_mut() {
        let middle = raft.middle.xz();
        let is_near = |g: &&Animal| g.flight.is_some() || g.pos.xz().distance(middle) < STRAYS;
        let is_aside = |id: &u32| aside.iter().any(|g| g.id == *id);
        raft.geese.retain(|id| by_id.get(id).map_or_else(|| is_aside(id), is_near));
    }
    rafts.retain(|raft| !raft.geese.is_empty());
    let known: HashSet<u32> = rafts.iter().flat_map(|raft| raft.geese.iter().copied()).collect();
    // Those in the air may only be passing over others.
    let is_up = |raft: &Raft| raft.geese.iter().any(|id| by_id.get(id).is_some_and(|g| g.flight.is_some()));
    for goose in geese.iter().filter(|g| !known.contains(&g.id)) {
        let far = |raft: &Raft| raft.middle.xz().distance(goose.pos.xz());
        match rafts
            .iter_mut()
            .filter(|r| r.outing.home.is_none())
            .filter(|r| r.fear <= 0.0 && r.geese.len() < MOST && !is_up(r) && far(r) < JOINS)
            .min_by(|a, b| far(a).total_cmp(&far(b)))
        {
            Some(raft) => raft.geese.push(goose.id),
            None => {
                *ids += 1;
                rafts.push(Raft::new(*ids, vec![goose.id], goose.pos, ticks));
            }
        }
    }
    if Job::Rafts.is_due(ticks) {
        let mut i = 0;
        while i < rafts.len() {
            let raft = &rafts[i];
            // Those that go home again only join others from there. None join those that more come down to.
            let waits = |raft: &Raft| raft.more_land == Some(ticks);
            let meets = |other: &Raft| {
                raft.fear.max(other.fear) <= 0.0
                    && raft.outing.home == other.outing.home
                    && !waits(raft)
                    && !waits(other)
                    && !is_up(raft)
                    && !is_up(other)
                    && raft.geese.len() + other.geese.len() <= MOST
                    && raft.middle.xz().distance(other.middle.xz()) < MEETS
            };
            match rafts[..i].iter().position(meets) {
                Some(into) => {
                    let geese = rafts.remove(i).geese;
                    rafts[into].geese.extend(geese);
                }
                None => i += 1,
            }
        }
    }
}

impl World {
    /// The first of these places that's on water, and the first ashore.
    fn water_or_land(&self, places: &[Flat]) -> (Option<Point>, impl Fn() -> Option<Point>) {
        let stand = || places.iter().find_map(|at| self.place_to_stand(at.with_y(0.0)));
        (places.iter().find_map(|at| self.place_to_float(*at)), stand)
    }

    /// Where a flock that's here goes next: mostly on water.
    fn next_for_geese(&self, from: Point, random: &mut Random) -> Option<Point> {
        let mut near = || {
            let way = Vec2::from_angle(random.between(0.0, TAU));
            from.xz() + way * random.between(MOVES.0, MOVES.1)
        };
        let places: Vec<Flat> = (0..LOOKS).map(|_| near()).collect();
        let (float, stand) = self.water_or_land(&places);
        float.filter(|_| random.next() < WET).or_else(stand)
    }
}

impl Animal {
    /// Where it goes instead of its place in its flock, if that's too far from its nest: its eggs would get cold.
    fn by_its_nest(&self, place: Flat) -> Flat {
        let nest = self.nest.filter(|_| !self.is_chick()).map(|p| nests::middle(p).xz());
        nest.filter(|nest| nest.distance(place) > BY_NEST).unwrap_or(place)
    }

    /// To its place in its flock, as far as it sees a way from where it is. It needn't get there.
    fn swim_to_place(&mut self, world: &World, ticks: u32, place: Flat) -> Vec3 {
        if self.pos.xz().distance(place) < THERE {
            return Vec3::ZERO;
        }
        let is_on_it = self.is_under_way(Aim::Flock) && self.route.as_ref().is_some_and(|r| ticks < r.until);
        // Something may be in its way by now.
        let goes_on = is_on_it && !self.blocked;
        if !goes_on && ticks >= self.looked[Aim::Flock as usize] && !self.is_in_the_air() {
            let gait = self.gait();
            let far = |p: IVec3| paths::center(p).xz().distance(place);
            // To the end, as looking takes long, and its place is seldom another by then.
            self.pick(world, &gait, Aim::Flock, ticks + in_ticks(SHIFTS), |p, way| -far(p) - 0.3 * way);
            let waits = if self.is_under_way(Aim::Flock) { paths::LOOKS } else { paths::LOOKS_FOR_OTHERS };
            // Not all at once.
            self.looked[Aim::Flock as usize] = ticks + waits + (self.habit * waits as f32) as u32;
        }
        // It may still have the way on which it fled.
        if self.is_under_way(Aim::Flock) { self.walk(world, SWIMS) } else { Vec3::ZERO }
    }
}

impl Sim {
    /// Let flocks that are down decide what they do. `threats` is what geese may be afraid of.
    pub(crate) fn tick_rafts(&mut self, threats: &[Creature]) {
        let hour = self.hour();
        let (all, Animals { rafts, raft_ids, random, plans, .. }) =
            (&mut self.entities.animals, &mut self.around.animals);
        let is_wild = |a: &&Animal| a.kind == Kind::Goose && !a.life.tame && !a.is_dead();
        let geese: Vec<&Animal> = all.iter().filter(is_wild).collect();
        gather(rafts, &geese, &self.entities.aside, raft_ids, self.around.ticks);
        let by_id: HashMap<u32, &Animal> = geese.iter().map(|g| (g.id, *g)).collect();
        plans.clear();
        let mut warn = Vec::new();
        for raft in rafts {
            raft.post(&by_id, self.around.ticks);
            if let Some(mood) = raft.mood(&by_id, threats, hour) {
                raft.decide(&mood, &self.around.world, self.around.ticks, random);
            }
            if raft.warns {
                warn.extend(raft.sentry.and_then(|id| by_id.get(&id)).map(|g| g.pos));
            }
            let plan = raft.plan();
            plans.extend(raft.geese.iter().map(|id| (*id, plan)));
        }
        warn.into_iter().for_each(|at| self.make_noise(Sound::Honk, at));
    }
}

impl Turn<'_> {
    pub(crate) fn tick_goose(&mut self, goose: &mut Animal, threats: &[Creature]) {
        if goose.flight.is_some() {
            goose.bows = 0.0;
            return goose.fly(&self.world);
        }
        if goose.life.tame {
            goose.bows = 0.0;
            return self.tick_tame_goose(goose, threats);
        }
        // It may have been tame, and idle.
        goose.skipped = 0;
        goose.fear -= goose.since_it_decided();
        if goose.fear <= 0.0 {
            goose.warned_of = None;
        }
        let Some(&plan) = self.animals.plans.get(&goose.id) else {
            return goose.step(&self.world, Vec3::ZERO, false);
        };
        let place = plan.place(goose, self.ticks);
        // One on its eggs only leaves them for what it's afraid of itself.
        let sits = goose.nest.is_some_and(|p| goose.pos.distance(nests::middle(p)) < nests::IN);
        let bows = f32::from(u8::from(!sits && plan.dips(goose, self.ticks))) - goose.bows;
        goose.bows += bows.clamp(-BOWS * TICK, BOWS * TICK);
        let stays = sits && goose.fear <= 0.0 && goose.hears_any(threats).is_none();
        if let Some(from) = plan.flees_from.filter(|_| !stays) {
            goose.asleep = false;
            if let Some(to) = plan.flies_to.filter(|_| !goose.is_chick()) {
                let its = self.world.place_to_float(place).or_else(|| self.world.place_to_stand(place.with_y(0.0)));
                if its.is_some_and(|to| self.fly_to(goose, to, 0.0, true)) || self.fly_to(goose, to, 0.0, true) {
                    return self.make_noise(Sound::Honk, goose.pos);
                }
            }
            let away = goose.pos - from;
            let wanted = goose.flee_to_water(&self.around.world, away, SWIMS_OFF, &mut self.around.animals.random);
            return goose.step(&self.world, wanted, goose.hops);
        }
        // The one that keeps watch does so at night too.
        let asleep = plan.asleep && plan.sentry != Some(goose.id);
        if self.tick_nesting(goose, asleep) {
            return;
        }
        goose.until_flight = goose.until_flight.min(0.0);
        goose.asleep = asleep;
        if goose.asleep {
            return goose.step(&self.world, Vec3::ZERO, false);
        }
        if let Some(at) = plan.looks_at {
            goose.step(&self.world, Vec3::ZERO, false);
            return goose.turn_to((at - goose.pos).with_y(0.0));
        }
        if plan.asleep {
            // It keeps watch, and is quiet unless it warns the others.
            return goose.step(&self.world, Vec3::ZERO, false);
        }
        goose.until_voice -= goose.since_it_decided();
        let calls = goose.until_voice <= 0.0;
        let wanted = match self.follow(goose) {
            Some(wanted) => wanted,
            None => goose.swim_to_place(&self.world, self.ticks, goose.by_its_nest(place)),
        };
        goose.step(&self.world, wanted, goose.hops);
        if calls {
            goose.until_voice = self.animals.voices.between(CALLS.0, CALLS.1);
            if !self.is_hushed(goose) {
                self.make_noise(Sound::Honk, goose.pos);
            }
        }
    }
}

impl Sim {
    pub(crate) fn tick_flocks(&mut self) {
        if self.animals.spawning && self.is_due(Job::Geese) {
            self.send_off();
            self.pass_geese();
        }
        if self.is_due(Job::FlyOut) {
            self.fly_out();
        }
        let players = self.entities.me.whereabouts();
        let mut flocks = std::mem::take(&mut self.animals.flocks);
        for flock in &mut flocks {
            if self.is_due(Job::FlockHeight) {
                flock.cruise = self.flock_height(flock.lead.xz()) - HIGH + flock.high;
            }
            if let Some(goal) = flock.goal {
                flock.clears = flock.clears(goal, |at| self.world.top_at(at));
            }
            flock.tick();
            flock.until_call -= TICK;
            if flock.until_call <= 0.0 && !flock.geese.is_empty() {
                let voices = &mut self.animals.voices;
                flock.until_call = voices.between(FLOCK_CALLS.0, FLOCK_CALLS.1);
                let i = (voices.next() * flock.geese.len() as f32) as usize;
                let at = flock.geese.get(i).map_or(flock.lead, |g| g.pos);
                self.make_noise(Sound::Honk, at);
            }
        }
        // All of one may have been shot.
        flocks.retain(|flock| !flock.geese.is_empty());
        for mut flock in std::mem::take(&mut flocks) {
            let off = players.distance(flock.lead.xz()) > SEEN * 1.2;
            match flock.goal {
                Some(_) if off => self.land_flock(flock),
                Some(_) => {
                    self.send_one_down(&mut flock);
                    if !flock.geese.is_empty() {
                        flocks.push(flock);
                    }
                }
                None if off && flock.lives_here => {
                    for goose in &flock.geese {
                        self.animals.ecology.tally.note(goose.kind, Why::Left);
                        self.populations.leave(goose);
                    }
                }
                None if off => {}
                _ => flocks.push(flock),
            }
        }
        self.animals.flocks = flocks;
    }

    /// The next of a flock that's gone around flies the rest of the way. If those that are down flew off, the others go after
    /// them.
    fn send_one_down(&mut self, flock: &mut Flock) {
        let Some(goal) = flock.goal else { return };
        let ticks = self.ticks;
        let down = flock.down.and_then(|id| self.around.animals.rafts.iter_mut().find(|raft| raft.id == id));
        let down = down.map(|raft| {
            raft.more_land = Some(ticks);
            &*raft
        });
        let scared = down.is_some_and(|raft| raft.fear > 0.0 || raft.flies_to.is_some());
        let left = |raft: &&Raft| raft.flies_to.is_some() || raft.at.distance(goal) > JOINS;
        if let Some(raft) = down.filter(left).filter(|_| !flock.gives_up()) {
            flock.goal = Some(raft.at);
            flock.starts = flock.starts.max(flock.around - TAU / 2.0);
            return;
        }
        if !flock.sends_one_down(scared) {
            return;
        }
        // From the back, so that all others keep their places.
        let Some(mut goose) = flock.geese.pop() else { return };
        goose.flight = (0..8).find_map(|_| {
            let spot = self.landing_spot(goal)?;
            goose.plan_arc(&self.around.world, spot)
        });
        if goose.flight.is_none() && flock.gives_up() {
            goose.flight = self.landing_spot(goal).and_then(|spot| goose.plan_flight(&self.around.world, spot));
        }
        if goose.flight.is_none() && flock.around < LAST_ROUNDS * TAU {
            // It tries again from elsewhere: someone may see it, so it can't just be there.
            return flock.geese.push(goose);
        }
        self.put_down(goose, goal, flock);
    }

    /// All that are still in the air are there right away, which isn't seen from afar.
    fn land_flock(&mut self, mut flock: Flock) {
        let Some(goal) = flock.goal else { return };
        for goose in std::mem::take(&mut flock.geese) {
            self.put_down(goose, goal, &mut flock);
        }
    }

    /// Where one of a flock lands, on water or ashore, if there's room.
    fn landing_spot(&mut self, goal: Point) -> Option<Point> {
        let random = &mut self.around.animals.random;
        let aside = Vec2::from_angle(random.between(0.0, TAU)) * random.between(0.0, 7.0);
        let at = goal + Vec3::new(aside.x, 0.0, aside.y);
        // It may have frozen again.
        self.around.world.place_to_float(at.xz()).or_else(|| self.around.world.place_to_stand(at))
    }

    /// One of a flock is with those that are down from now on: on its way there, or there already if there's none.
    fn put_down(&mut self, mut goose: Animal, goal: Point, flock: &mut Flock) {
        if goose.flight.is_none() {
            goose.pos = (0..8).find_map(|_| self.landing_spot(goal)).unwrap_or(goal);
        }
        self.entities.animals.push(goose);
        let Some(id) = self.entities.animals.last().map(|goose| goose.id) else { return };
        let Animals { rafts, raft_ids, .. } = &mut self.around.animals;
        if let Some(raft) = rafts.iter_mut().find(|raft| Some(raft.id) == flock.down) {
            return raft.geese.push(id);
        }
        *raft_ids += 1;
        flock.down = Some(*raft_ids);
        rafts.push(Raft { outing: flock.outing, ..Raft::new(*raft_ids, vec![id], goal, self.around.ticks) });
    }

    /// Now and then at dusk and dawn, let flocks fly to other water, and back from there the next time. Only one looks for
    /// that at once, as it takes long.
    fn fly_out(&mut self) {
        let Some(now) = twilight(self.time) else { return };
        let going: Vec<u32> = self.animals.rafts.iter().filter(|raft| raft.goes_out(now)).map(|raft| raft.id).collect();
        if going.is_empty() {
            return;
        }
        let (busy, weather) = (self.busy_geese(), self.weather());
        for id in going {
            let Some(raft) = self.around.animals.rafts.iter_mut().find(|raft| raft.id == id) else { continue };
            let (ids, home) = (raft.geese.clone(), raft.outing.home);
            let is_of_it = |a: &Animal| !a.is_dead() && !a.life.tame && ids.contains(&a.id);
            let its: Vec<_> = self.entities.animals.iter().filter(|a| is_of_it(a)).collect();
            // Later, maybe, if there's a storm, or some aren't here, or are in the air, or under a roof or a tree.
            let is_calm = weather.at(raft.middle).storm <= CALM;
            let is_covered = |a: &Animal| self.around.world.top_at(a.pos.xz()).is_none_or(|top| top as f32 >= a.pos.y);
            if !is_calm || its.len() < ids.len() || its.iter().any(|a| a.flight.is_some() || is_covered(a)) {
                continue;
            }
            raft.outing.thought = Some(now.0);
            let stays = |a: &&Animal| a.is_chick() || a.nest.is_some() || busy.contains(&a.life.id);
            let Some(middle) = Point::middle_of(its.iter().map(|a| a.pos)).filter(|_| !its.iter().any(stays)) else {
                continue;
            };
            if home.is_some_and(|home| home.distance(middle) < OUT.0 / 2.0) {
                // It's there already.
                raft.outing.home = None;
                continue;
            }
            let herd = its.iter().find_map(|a| a.herd);
            // Or it would go after its herd at once.
            let suits = |to: Point| {
                let regions = self.around.populations.regions();
                regions.zip(herd).is_none_or(|(regions, herd)| regions.left_behind(herd, to.xz()).is_none())
            };
            if home.is_some_and(|home| !suits(home)) {
                // Its herd has moved on from there, so it lives here now.
                raft.outing.home = None;
                continue;
            }
            let goal = match home {
                Some(home) => self.around.world.water_near(home.xz()).filter(|home| suits(*home)),
                None => self.around.world.other_water(middle, suits),
            };
            let Some(goal) = goal else { return };
            let geese = self.entities.animals.extract_if(|a| is_of_it(a)).collect();
            let heading = (goal.xz() - middle.xz()).normalize_or(Vec2::Y);
            let outing = Outing { home: home.is_none().then_some(middle), thought: Some(now.0) };
            let flock = Flock::new(geese, middle, heading, START, Some(goal));
            self.animals.flocks.push(Flock { outing, high: OUT_HIGH, ..flock });
            self.make_noise(Sound::Wings, middle);
            return self.make_noise(Sound::Honk, middle);
        }
    }

    /// The `id`s of those that have eggs or chicks.
    fn busy_geese(&self) -> HashSet<u32> {
        let nests = self.animals.ecology.nests.iter().filter(|n| !n.eggs.is_empty()).map(|n| n.mother);
        let mut busy = self.entities.with_chicks();
        busy.extend(nests.filter(|id| *id > 0));
        busy
    }

    /// A flock that comes from somewhere and flies south, or north, or to land on some water.
    pub fn add_flock(&mut self, from: Point, count: usize, south: bool, goal: Option<Point>) {
        let heading = if south { Vec2::Y } else { Vec2::NEG_Y };
        let heading = goal.map_or(heading, |goal| (goal.xz() - from.xz()).normalize_or(heading));
        let mut flock = Flock::new(vec![Animal::at(Kind::Goose, from); count], from, heading, SPEED, goal);
        let places = flock.places();
        for (goose, (place, _)) in flock.geese.iter_mut().zip(places) {
            let airborne = goose.airborne;
            *goose = Animal::at(Kind::Goose, place);
            (goose.airborne, goose.food) = (airborne, 0.9);
            goose.life.rested = Life::rested_at(Kind::Goose, goose.pos.xz());
            goose.yaw = heading::yaw(Vec3::new(heading.x, 0.0, heading.y));
        }
        self.animals.flocks.push(flock);
    }

    /// How high a flock flies in a column.
    fn flock_height(&self, p: Flat) -> f32 {
        let IVec3 { x, z, .. } = p.with_y(0.0).floor().as_ivec3();
        self.world.land.ground(x, z).max(self.world.land.level(x, z)) as f32 + HIGH
    }

    /// Where a flock lands about a place: on water, or else on land. Each has its own, or a big herd would be in a heap.
    fn landing_place(&mut self, about: Flat) -> Point {
        let random = &mut self.animals.random;
        let mut near = || about + Vec2::new(random.between(-APART, APART), random.between(-APART, APART));
        let places: Vec<Flat> = (0..LOOKS).map(|_| near()).collect();
        let (float, stand) = self.world.water_or_land(&places);
        let above = || places[0].with_y(self.flock_height(places[0]) - HIGH + 1.0).into();
        float.or_else(stand).unwrap_or_else(above)
    }

    /// Let some of a herd fly in to where it is now.
    pub(crate) fn welcome_geese(&mut self, back: &[Head]) {
        let Some(first) = back.first() else { return };
        let herd = first.herd.zip(self.populations.regions());
        let at = herd.and_then(|(tag, regions)| regions.herd_spot(tag)).unwrap_or(first.at);
        let was = herd.and_then(|(tag, regions)| regions.herd_from(tag)).unwrap_or(at);
        let back_there = (was - at).normalize_or(Vec2::Y);
        let player = self.entities.me.whereabouts().nearest(at).unwrap_or(at);
        let aside = self.animals.random.between(-60.0, 60.0);
        let from = player + starts(at - player + back_there.perp() * aside, back_there);
        let goal = self.landing_place(at);
        self.add_flock(from.with_y(self.flock_height(from)), back.len(), false, Some(goal));
        let geese = self.animals.flocks.last_mut().into_iter().flat_map(|flock| &mut flock.geese);
        for (goose, head) in geese.zip(back) {
            goose.herd = head.herd;
            if let Some(body) = &head.body {
                (goose.life, goose.food, goose.hibernating) = (body.life, body.food, body.hibernating);
                goose.health = goose.life.health(goose.kind);
            }
        }
    }

    /// Those without a herd join that of the nearest goose that has.
    fn join_herds(&mut self) {
        let all = &self.entities.animals;
        let is_wild = |a: &&Animal| a.kind == Kind::Goose && !a.life.tame && !a.is_dead();
        let others: Vec<_> = all.iter().filter(is_wild).filter_map(|a| Some((a.pos, a.herd?))).collect();
        for goose in self.entities.animals.iter_mut().filter(|a| is_wild(&&**a) && a.herd.is_none()) {
            let near = others.iter().map(|(pos, herd)| (pos.distance(goose.pos), herd)).filter(|o| o.0 < TOGETHER);
            goose.herd = near.min_by(|a, b| a.0.total_cmp(&b.0)).map(|o| *o.1);
        }
    }

    /// Let those near players go after their herd, once that's in another region. Chicks can't fly yet, and those with eggs
    /// or chicks wait for them.
    fn send_off(&mut self) {
        if self.is_night() {
            return;
        }
        self.join_herds();
        let Some(regions) = self.around.populations.regions() else { return };
        let busy = self.busy_geese();
        let rafts = self.animals.rafts.iter().flat_map(|raft| raft.geese.iter().map(|id| (*id, raft.id)));
        let rafts: HashMap<u32, u32> = rafts.collect();
        let goes_to = |a: &Animal| {
            let is_goose = a.kind == Kind::Goose && !a.life.tame && !a.is_dead();
            let leaves = is_goose && !a.is_chick() && !busy.contains(&a.life.id);
            // Those that were just loaded are in a flock the next time.
            Some((regions.left_behind(a.herd.filter(|_| leaves)?, a.pos.xz())?, *rafts.get(&a.id)?))
        };
        let mut flocks: BTreeMap<_, (Flat, Vec<Animal>)> = BTreeMap::new();
        let mut stay = Vec::new();
        for animal in self.entities.animals.split_off(0) {
            match goes_to(&animal) {
                Some((to, raft)) => {
                    flocks.entry((animal.herd, raft)).or_insert((to, Vec::new())).1.push(animal);
                }
                None => stay.push(animal),
            }
        }
        self.entities.animals.extend(stay);
        for (to, geese) in flocks.into_values() {
            let Some(middle) = Point::middle_of(geese.iter().map(|g| g.pos)) else { continue };
            self.make_noise(Sound::Wings, middle);
            let heading = (to - middle.xz()).normalize_or(Vec2::Y);
            let flock = Flock::new(geese, middle, heading, START, None);
            // They climb from the start.
            let cruise = self.flock_height(middle.xz());
            self.animals.flocks.push(Flock { lives_here: true, cruise, ..flock });
        }
    }

    /// Now and then, let a flock from elsewhere fly by.
    fn pass_geese(&mut self) {
        let Some(south) = pass_south(self.time) else { return };
        if self.is_night() || self.storm() > CALM {
            return;
        }
        let players = self.entities.me.whereabouts();
        let random = &mut self.animals.random;
        if random.next() > 1.0 / PASSES {
            return;
        }
        let count = random.between(PASSING.0, PASSING.1) as usize;
        let aside = random.between(-ASIDE, ASIDE);
        let seen_by = players.0[(random.next() * players.0.len() as f32) as usize % players.0.len()];
        let from = seen_by + Vec2::new(aside, if south { -SEEN } else { SEEN });
        self.add_flock(from.with_y(self.flock_height(from)), count, south, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunk::ChunkPos;
    use crate::climate::YEAR;
    use crate::nests::{Egg, Nest};
    use crate::regions::GOOD_LAND;
    use crate::{Block, DAY, Material};

    /// A scared goose that's inside of something, so many blocks high.
    fn scared_in(block: Block, high: i32) -> (Sim, Animal) {
        let mut sim = crate::made::sim(1, 1);
        sim.collapses = false;
        let p = sim.entities.me.player.pos.floor().as_ivec3();
        for off in (-1..=1).flat_map(|x| (-1..=1).flat_map(move |z| (0..high).map(move |y| IVec3::new(x, y, z)))) {
            sim.world.set(p + off, block);
        }
        let mut goose = Animal::at(Kind::Goose, p.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
        (goose.fear, goose.until_flight, goose.flees_from) = (2.0, 0.0, goose.pos + Vec3::X * 5.0);
        (sim, goose)
    }

    fn tick_alone(sim: &mut Sim, goose: &mut Animal) {
        goose.id = 1;
        sim.entities.animals = vec![goose.clone()].into();
        sim.tick_rafts(&[]);
        sim.entities.animals.clear();
        sim.turn().tick_goose(goose, &[]);
    }

    /// Let them all be in flocks.
    fn gathered(sim: &mut Sim) {
        sim.tick_rafts(&[]);
    }

    fn goose_at(id: u32, x: f32) -> Animal {
        let mut goose = Animal::at(Kind::Goose, Vec3::X * x);
        goose.id = id;
        goose
    }

    /// A tick in which flocks join each other.
    fn meets() -> u32 {
        (0..).find(|&tick| Job::Rafts.is_due(tick)).unwrap()
    }

    #[test]
    fn they_stay_in_their_flock_unless_they_lose_it() {
        let (mut rafts, mut ids) = (Vec::new(), 0);
        let mut gathered = |xs: &[(u32, f32)]| {
            let geese: Vec<_> = xs.iter().map(|(id, x)| goose_at(*id, *x)).collect();
            gather(&mut rafts, &geese.iter().collect::<Vec<_>>(), &[], &mut ids, 1);
            rafts.iter().map(|r| r.geese.clone()).collect::<Vec<_>>()
        };
        assert_eq!(gathered(&[(1, 0.0), (2, 10.0), (3, 100.0)]), [vec![1, 2], vec![3]]);
        assert_eq!(gathered(&[(1, 0.0), (2, JOINS + 10.0), (3, 100.0)]), [vec![1, 2], vec![3]], "near enough to stay");
        assert_eq!(gathered(&[(1, 0.0), (2, 90.0), (3, 100.0)]), [vec![1], vec![3, 2]]);
        assert_eq!(gathered(&[(3, 100.0)]), [vec![3]]);
    }

    #[test]
    fn those_that_stay_behind_no_longer_scare_the_rest() {
        let mut geese = [goose_at(1, 0.0), goose_at(2, 2.0), goose_at(3, 4.0)];
        for goose in &mut geese[..2] {
            goose.flight = Some(crate::birds::Flight::along(goose.pos, goose.pos, vec![goose.pos], false));
        }
        let mut rafts =
            vec![Raft { fear: 1.0, flies_to: Some(geese[0].pos), ..Raft::new(1, vec![1, 2, 3], geese[0].pos, 0) }];
        rafts[0].outing.home = Some(Vec3::X.into());
        for tick in [meets(), meets() + 1] {
            gather(&mut rafts, &geese.iter().collect::<Vec<_>>(), &[], &mut 1, tick);
            assert_eq!(rafts.iter().map(|r| r.geese.clone()).collect::<Vec<_>>(), [vec![1, 2], vec![3]]);
        }
        assert!(rafts.iter().all(|raft| raft.outing.home.is_some()), "they all know their home");
        // Once nothing scares them any more, they meet again: they have the same home.
        rafts.iter_mut().for_each(|raft| raft.fear = 0.0);
        gather(&mut rafts, &geese.iter().collect::<Vec<_>>(), &[], &mut 1, meets());
        assert_eq!(rafts.len(), 2, "not while they're in the air");
        geese.iter_mut().for_each(|goose| goose.flight = None);
        gather(&mut rafts, &geese.iter().collect::<Vec<_>>(), &[], &mut 1, meets());
        assert_eq!(rafts.len(), 1);
    }

    #[test]
    fn one_that_can_not_get_nearer_does_not_look_again_at_once() {
        let sim = crate::made::sim(1, 1);
        let mut goose = Animal::at(Kind::Goose, sim.entities.me.player.pos);
        let place = goose.pos.xz() + Vec2::X * 9.0;
        goose.swim_to_place(&sim.world, 100, place);
        let until = goose.looked[Aim::Flock as usize];
        assert!(until >= 100 + paths::LOOKS);
        goose.route = None;
        goose.swim_to_place(&sim.world, 101, place);
        assert!(goose.route.is_none() && goose.looked[Aim::Flock as usize] == until);
    }

    #[test]
    fn one_looks_again_if_something_is_in_its_way_but_not_in_the_air() {
        let sim = crate::made::sim(1, 1);
        let mut goose = Animal::at(Kind::Goose, sim.entities.me.player.pos);
        let place = goose.pos.xz() + Vec2::X * 9.0;
        let looks = |goose: &mut Animal, ticks| {
            let looked = goose.looked[Aim::Flock as usize];
            goose.swim_to_place(&sim.world, ticks, place);
            goose.looked[Aim::Flock as usize] != looked
        };
        goose.airborne = 0.1;
        assert!(!looks(&mut goose, 100));
        goose.airborne = 0.0;
        assert!(looks(&mut goose, 101));
        let later = goose.looked[Aim::Flock as usize];
        assert!(goose.is_under_way(Aim::Flock) && !looks(&mut goose, later));
        goose.blocked = true;
        assert!(looks(&mut goose, later));
    }

    #[test]
    fn one_that_waits_to_look_does_not_go_on_fleeing() {
        let sim = crate::made::sim(1, 1);
        let mut goose = Animal::at(Kind::Goose, sim.entities.me.player.pos);
        let place = goose.pos.xz() + Vec2::X * 9.0;
        goose.swim_to_place(&sim.world, 100, place);
        goose.route.as_mut().unwrap().aim = Aim::Away;
        assert_eq!(goose.swim_to_place(&sim.world, 101, place), Vec3::ZERO);
    }

    #[test]
    fn one_looks_for_a_way_to_its_place_once_and_gets_there() {
        let mut sim = crate::made::sim(1, 1);
        let at = sim.world.prepare(0, 0);
        let mut goose = Animal::at(Kind::Goose, at);
        let place = at.xz() + Vec2::X * 6.0;
        let (mut looks, mut ticks) = (0, 100);
        while goose.pos.xz().distance(place) >= THERE && ticks < 100 + in_ticks(SHIFTS) {
            let looked = goose.looked[Aim::Flock as usize];
            let wanted = goose.swim_to_place(&sim.world, ticks, place);
            goose.step(&sim.world, wanted, goose.hops);
            looks += u32::from(goose.looked[Aim::Flock as usize] != looked);
            ticks += 1;
        }
        assert!(goose.pos.xz().distance(place) < THERE, "{}", goose.pos.xz().distance(place));
        assert_eq!(looks, 1);
    }

    #[test]
    fn all_of_a_flock_flee_from_what_one_of_it_is_afraid_of() {
        let mut geese = [goose_at(1, 0.0), goose_at(2, 20.0)];
        let raft = Raft::new(1, vec![1, 2], geese[0].pos, 0);
        let scared = |geese: &[Animal]| {
            let by_id = geese.iter().map(|g| (g.id, g)).collect();
            raft.mood(&by_id, &[], 12.0).unwrap().scared.map(|s| s.0)
        };
        assert_eq!(scared(&geese), None);
        geese[1].fear = 3.0;
        assert_eq!(scared(&geese), Some(3.0));
    }

    #[test]
    fn what_a_flock_notices_is_worse_than_what_it_was_warned_of() {
        let mut geese = [goose_at(1, 0.0), goose_at(2, 5.0)];
        (geese[0].fear, geese[0].warned_of) = (5.0, Some(Point::from(Vec3::X * 40.0)));
        let wolf = Animal::at(Kind::Wolf, geese[1].pos + Vec3::Z * 2.0);
        let raft = Raft::new(1, vec![1, 2], geese[0].pos, 0);
        let by_id = geese.iter().map(|g| (g.id, g)).collect();
        let from = |threats: &[Creature]| raft.mood(&by_id, threats, 12.0).unwrap().scared.unwrap().1;
        assert!(from(&[]).distance(Point::from(Vec3::X * 40.0)) < 0.1);
        assert!(from(&[Creature::animal(&wolf)]).distance(wolf.pos) < 2.0);
    }

    #[test]
    fn one_with_a_nest_stays_near_that() {
        let mut goose = goose_at(1, 0.0);
        let (near, far) = (goose.pos.xz() + Vec2::X * 10.0, goose.pos.xz() + Vec2::X * 50.0);
        assert!(goose.by_its_nest(far).distance(far) < 0.1);
        goose.nest = Some(IVec3::ZERO);
        assert!(goose.by_its_nest(near).distance(near) < 0.1);
        assert!(goose.by_its_nest(far).distance(goose.pos.xz()) < 2.0);
    }

    #[test]
    fn geese_that_fly_in_do_not_all_lay_at_once() {
        let mut sim = crate::made::sim(1, 1);
        sim.add_flock(sim.entities.me.player.pos + Vec3::Y * 30.0, 20, false, None);
        let every = Kind::Goose.species().young.every;
        let soon = sim.animals.flocks[0].geese.iter().filter(|g| g.life.rested > every / 2.0).count();
        assert!((4..=16).contains(&soon), "{soon}");
    }

    #[test]
    fn they_burst_out_of_snow() {
        let (mut sim, mut goose) = scared_in(Block::Snow, 2);
        tick_alone(&mut sim, &mut goose);
        assert!(goose.flight.is_some());
        let heard: Vec<_> = sim.noises.iter().map(|n| n.sound).collect();
        assert_eq!(heard, [Sound::Break(Material::Snow), Sound::Wings, Sound::Honk]);
    }

    #[test]
    fn they_stay_where_they_are_if_they_can_not_fly() {
        let (mut sim, mut goose) = scared_in(Block::Stone, 5);
        let start = goose.pos;
        tick_alone(&mut sim, &mut goose);
        assert!(goose.flight.is_none() && sim.noises.is_empty());
        assert_eq!(goose.pos, start);
    }

    #[test]
    fn those_behind_fly_along_the_way_the_first_one_went() {
        let mut flock = Flock::new(vec![goose_at(1, 0.0); 9], Vec3::ZERO.into(), Vec2::X, SPEED, None);
        let row = |flock: &Flock, row: usize| flock.places()[2 * row - 1].0.lerp(flock.places()[2 * row].0, 0.5);
        assert!(row(&flock, 4).distance(Vec3::X * -8.0) < 0.01, "straight behind, at first");
        // 20 blocks along x, and then along z.
        let mut fly = |heading: Vec2, blocks: u32| {
            for _ in 0..2 * blocks {
                flock.leave_trail();
                flock.heading = heading;
                flock.lead += Vec3::new(heading.x, 0.0, heading.y) * 0.5;
            }
            row(&flock, 4)
        };
        fly(Vec2::X, 20);
        let at = fly(Vec2::Y, 4);
        assert!(at.distance(Vec3::X * 16.0) < 0.6, "not at the corner yet: {at}");
        let at = fly(Vec2::Y, 16);
        assert!(at.distance(Vec3::new(20.0, 0.0, 12.0)) < 0.6, "{at}");
    }

    #[test]
    fn a_flock_goes_around_before_the_first_one_lands_and_then_they_do_one_by_one() {
        let goal = Point::from(Vec3::ZERO);
        let mut flock =
            Flock::new(vec![goose_at(1, 0.0); 5], Vec3::new(120.0, 45.0, 0.0).into(), Vec2::NEG_X, SPEED, Some(goal));
        flock.cruise = 45.0;
        let (mut lands, mut turned) = (Vec::new(), 0.0);
        for tick in 0..60 * TICK_RATE as u32 {
            let was = flock.heading;
            flock.tick();
            let by = was.angle_to(flock.heading).abs();
            assert!(by <= TURNS * TICK + 1e-4, "in a curve");
            turned += by;
            if flock.sends_one_down(false) {
                assert!(turned > 0.8 * TAU, "{turned}");
                assert!((flock.lead.xz().distance(goal.xz()) - CIRCLE).abs() < 5.0, "{}", flock.lead);
                assert!(flock.lead.y < COMES_IN.0, "{}", flock.lead);
                lands.push(tick);
                flock.geese.pop();
            }
            if flock.geese.is_empty() {
                break;
            }
        }
        assert_eq!(lands.len(), 5);
        assert!(lands.windows(2).all(|w| w[1] - w[0] >= in_ticks(LANDS_EVERY) - 1), "{lands:?}");
    }

    #[test]
    fn none_lands_by_those_that_are_scared_unless_it_has_waited_for_long() {
        let mut flock = Flock::new(vec![goose_at(1, 0.0)], Vec3::ZERO.into(), Vec2::X, SPEED, Some(Vec3::ZERO.into()));
        flock.around = 1.5 * TAU;
        assert!(!flock.sends_one_down(true) && flock.sends_one_down(false));
        (flock.around, flock.until_next) = (MOST_ROUNDS * TAU, 0.0);
        assert!(flock.sends_one_down(true));
    }

    /// What the one on watch notices of someone who's this far off.
    fn seen(who: u32, far: f32) -> (Who, Point, f32) {
        (Who::Animal(who), (Vec3::X * far).into(), far)
    }

    #[test]
    fn they_only_leave_if_what_they_noticed_comes_closer() {
        let mut raft = Raft::new(1, vec![1, 2], Vec3::ZERO.into(), 0);
        assert!(raft.look_out(&[seen(1, 12.0)], 1).is_none() && raft.warns && raft.plan().looks_at.is_some());
        assert!(raft.look_out(&[seen(1, 12.1 - CLOSER)], 2).is_none() && !raft.warns, "it calls once");
        assert!(raft.look_out(&[seen(1, 12.0 - CLOSER)], 3).is_some());
        // They calm down a while after it's gone.
        assert!(raft.look_out(&[], 4).is_none() && raft.alert.is_some());
        assert!(raft.look_out(&[], 4 + in_ticks(CALMS)).is_none() && raft.alert.is_none());
        // Or while it stands there, until it moves again.
        let later = |times: u32| 1000 + times * in_ticks(CALMS);
        assert!(raft.look_out(&[seen(1, 8.0)], later(0)).is_none() && raft.warns);
        for times in 1..30 {
            assert!(raft.look_out(&[seen(1, 8.0)], later(times)).is_none() && !raft.warns && raft.alert.is_none());
        }
        assert!(raft.look_out(&[seen(1, 7.5)], later(30)).is_none() && raft.warns);
    }

    #[test]
    fn they_tell_apart_what_they_noticed() {
        let mut raft = Raft::new(1, vec![1, 2], Vec3::ZERO.into(), 0);
        // One stands near, and they're used to it.
        raft.look_out(&[seen(1, 6.0)], 1);
        let later = 1 + in_ticks(CALMS);
        raft.look_out(&[seen(1, 6.0)], later);
        assert!(raft.alert.is_none());
        // Another that comes up from farther off is noticed nevertheless.
        assert!(raft.look_out(&[seen(1, 6.0), seen(2, 12.0)], later + 1).is_none() && raft.warns);
        assert!(raft.look_out(&[seen(1, 6.0), seen(2, 9.0)], later + 2).is_some());
        // One that turns up nearer than that didn't come closer.
        let mut raft = Raft::new(1, vec![1, 2], Vec3::ZERO.into(), 0);
        raft.look_out(&[seen(1, 12.0)], 1);
        assert!(raft.look_out(&[seen(1, 12.0), seen(2, 8.0)], 2).is_none() && raft.warns);
    }

    #[test]
    fn only_the_one_that_keeps_watch_notices_what_is_far_off() {
        let geese = [goose_at(1, 0.0), goose_at(2, 1.0)];
        let by_id = geese.iter().map(|g| (g.id, g)).collect();
        let mut wolf = Animal::at(Kind::Wolf, Vec3::Z * 9.0);
        wolf.velocity = Vec3::X;
        let threats = [Creature::animal(&wolf)];
        let mut raft = Raft::new(1, vec![1, 2], geese[0].pos, 0);
        let mood = raft.mood(&by_id, &threats, 12.0).unwrap();
        assert!(mood.scared.is_none() && mood.seen.is_empty());
        raft.post(&by_id, 0);
        let sentry = raft.sentry.expect("one of two does");
        let mood = raft.mood(&by_id, &threats, 12.0).unwrap();
        assert!(mood.scared.is_none() && mood.seen.len() == 1);
        let plan = raft.plan();
        let dips = |id: u32| (0..40).any(|i| plan.dips(&geese[id as usize - 1], i * in_ticks(DIPS)));
        assert!(!dips(sentry) && dips(3 - sentry));
        // Another takes over if it's gone, and one alone keeps no watch.
        raft.geese.retain(|id| *id != sentry);
        raft.post(&by_id, 1);
        assert_eq!(raft.sentry, None);
    }

    #[test]
    fn the_one_on_watch_is_still_and_quiet_at_night() {
        let calls_or_moves = |asleep: bool| {
            let mut sim = crate::made::sim(1, 1);
            let mut goose = Animal::at(Kind::Goose, sim.entities.me.player.pos);
            goose.id = 1;
            let mut raft = Raft::new(1, vec![1, 2], goose.pos + Vec3::X * 9.0, 0);
            (raft.sentry, raft.asleep) = (Some(1), asleep);
            sim.around.animals.plans.insert(1, raft.plan());
            goose.until_voice = 0.0;
            sim.turn().tick_goose(&mut goose, &[]);
            assert!(!goose.asleep);
            // The wind may drown out its call, but then it still waits for the next.
            (goose.until_voice > 0.0, goose.route.is_some())
        };
        assert_eq!(calls_or_moves(false), (true, true));
        assert_eq!(calls_or_moves(true), (false, false));
    }

    #[test]
    fn one_keeps_watch_soon_after_the_second_lands() {
        let geese = [goose_at(1, 0.0), goose_at(2, 1.0)];
        let by_id = geese.iter().map(|g| (g.id, g)).collect();
        let mut raft = Raft::new(1, vec![1], geese[0].pos, 0);
        raft.post(&by_id, 0);
        raft.geese.push(2);
        raft.post(&by_id, TICK_RATE as u32);
        assert!(raft.sentry.is_some());
    }

    #[test]
    fn those_that_go_home_again_or_wait_for_more_do_not_become_one_with_others() {
        let geese = [goose_at(1, 0.0), goose_at(2, 2.0)];
        let geese: Vec<_> = geese.iter().collect();
        let left = |change: fn(&mut Raft)| {
            let mut rafts = vec![Raft::new(1, vec![1], geese[0].pos, 0), Raft::new(2, vec![2], geese[1].pos, 0)];
            change(&mut rafts[1]);
            gather(&mut rafts, &geese, &[], &mut 2, meets());
            rafts.len()
        };
        assert_eq!(left(|_| {}), 1);
        assert_eq!(left(|raft| raft.outing.home = Some(Vec3::X.into())), 2);
        assert_eq!(left(|raft| raft.more_land = Some(meets())), 2);
        assert_eq!(left(|raft| raft.more_land = Some(meets() - 1)), 1);
        // Nor does one without a flock join them.
        let joins = |home: Option<Point>| {
            let mut raft = Raft::new(1, vec![1], geese[0].pos, 0);
            raft.outing.home = home;
            let mut rafts = vec![raft];
            gather(&mut rafts, &geese, &[], &mut 1, 59);
            rafts.len() == 1
        };
        assert!(joins(None) && !joins(Some(Vec3::X.into())));
    }

    #[test]
    fn a_flock_knows_its_home_after_all_slept() {
        let mut rafts = vec![Raft::new(1, vec![1, 2], Vec3::ZERO.into(), 0)];
        rafts[0].outing.home = Some(Vec3::X.into());
        gather(&mut rafts, &[], &[goose_at(1, 0.0), goose_at(2, 2.0)], &mut 1, 1);
        assert!(rafts[0].geese == [1, 2] && rafts[0].outing.home.is_some());
        gather(&mut rafts, &[], &[], &mut 1, 2);
        assert!(rafts.is_empty());
    }

    #[test]
    fn a_flock_that_can_not_go_home_yet_does_not_forget_it_and_the_dead_stay() {
        let mut sim = crate::made::sim(1, 1);
        sim.time = YEAR + (1.0 + 19.9 / 24.0) * DAY;
        let home = Some(sim.entities.me.player.pos + Vec3::X * 90.0);
        sim.entities.animals = vec![Animal::at(Kind::Goose, sim.entities.me.player.pos); 3].into();
        gathered(&mut sim);
        sim.animals.rafts[0].outing.home = home;
        sim.entities.animals[0].health = 0.0;
        sim.fly_out();
        assert!(sim.animals.flocks.is_empty() && sim.animals.rafts[0].outing == Outing { home, thought: None });
        sim.tick_rafts(&[]);
        // There's no water there.
        sim.fly_out();
        let outing = sim.animals.rafts[0].outing;
        assert!(sim.animals.flocks.is_empty() && outing.home == home && outing.thought.is_some());
    }

    #[test]
    fn a_flock_whose_herd_moved_away_from_its_home_lives_where_it_is() {
        let mut sim = crate::made::sim(1, 1);
        sim.time = YEAR + (1.0 + 19.9 / 24.0) * DAY;
        let here = ChunkPos::containing(sim.entities.me.player.pos.floor());
        let mut regions = GOOD_LAND.clone();
        let tag = regions.add_real_herd(Kind::Goose, here, 3);
        sim.around.populations.set(regions, &sim.around.world.chunks);
        let mut goose = Animal::at(Kind::Goose, sim.entities.me.player.pos);
        goose.herd = Some(tag);
        sim.entities.animals = vec![goose; 3].into();
        gathered(&mut sim);
        sim.animals.rafts[0].outing.home = Some(sim.entities.me.player.pos + Vec3::Z * 1600.0);
        sim.fly_out();
        assert!(sim.animals.flocks.is_empty() && sim.animals.rafts[0].outing.home.is_none());
    }

    #[test]
    fn a_flock_climbs_in_time_over_a_cliff_on_its_way() {
        let start = Point::from(Vec3::Y);
        let goal = start + Vec3::X * 150.0;
        let along = |at: Flat| (at - start.xz()).x;
        let top = |at: Flat| Some(if (70.0..100.0).contains(&along(at)) { 40 } else { 0 });
        let mut flock = Flock::new(vec![goose_at(1, 0.0); 9], start, Vec2::X, START, Some(goal));
        flock.cruise = OUT_HIGH;
        while along(flock.lead.xz()) < 100.0 {
            flock.clears = flock.clears(goal, top);
            flock.tick();
            for goose in flock.geese.iter().filter(|g| along(g.pos.xz()) > 0.0) {
                assert!(goose.pos.y > top(goose.pos.xz()).unwrap() as f32, "{}", goose.pos - start);
            }
        }
        // The more there are, the wider it is.
        let beside = |at: Flat| Some(if (at - start.xz()).y.abs() > 5.0 && along(at) < 1.0 { 40 } else { 0 });
        let clears =
            |count| Flock::new(vec![goose_at(1, 0.0); count], start, Vec2::X, START, Some(goal)).clears(goal, beside);
        assert!(clears(9) > 40.0 && clears(1) < 10.0);
    }

    #[test]
    fn a_flock_under_a_roof_does_not_fly_out() {
        let mut sim = crate::made::sim(1, 1);
        sim.time = YEAR + (1.0 + 19.9 / 24.0) * DAY;
        sim.collapses = false;
        sim.entities.animals = vec![Animal::at(Kind::Goose, sim.entities.me.player.pos); 3].into();
        gathered(&mut sim);
        sim.animals.rafts[0].outing.home = Some(sim.entities.me.player.pos + Vec3::X * 90.0);
        let roof = sim.entities.me.player.pos.floor().as_ivec3() + IVec3::Y * 5;
        sim.world.set(roof, Block::Planks);
        sim.fly_out();
        assert!(sim.animals.rafts[0].outing.thought.is_none());
        sim.world.set(roof, Block::Air);
        sim.fly_out();
        assert!(sim.animals.rafts[0].outing.thought.is_some());
    }

    #[test]
    fn a_home_that_is_ashore_is_at_the_water_near_it() {
        let mut sim = crate::made::sim(1, 1);
        let home = sim.entities.me.player.pos;
        assert!(sim.world.water_near(home.xz()).is_none());
        let p = home.floor().as_ivec3() - IVec3::Y;
        for (x, z) in (4..=7).flat_map(|x| (-2..=2).map(move |z| (x, z))) {
            sim.world.set(p + IVec3::new(x, 0, z), Block::Water);
        }
        assert!(sim.world.place_to_float(home.xz()).is_none());
        let far = sim.world.water_near(home.xz()).unwrap().xz().distance(home.xz());
        assert!((3.0..9.0).contains(&far), "{far}");
        // They'd never get out from under a roof.
        for (x, z) in (4..=7).flat_map(|x| (-2..=2).map(move |z| (x, z))) {
            sim.world.set(p + IVec3::new(x, 5, z), Block::Planks);
        }
        assert!(sim.world.water_near(home.xz()).is_none());
    }

    #[test]
    fn the_rest_of_a_flock_follow_those_that_flee_however_near_that_is() {
        let mut sim = crate::made::sim(1, 1);
        let goal = sim.entities.me.player.pos;
        let to = goal + Vec3::X * (FLEES.0 + 1.0);
        let mut flock = Flock::new(vec![goose_at(1, 0.0)], goal, Vec2::X, SPEED, Some(goal));
        flock.down = Some(1);
        let raft = Raft::new(1, vec![2], goal, 0);
        sim.animals.rafts = vec![Raft { at: to, ..raft }];
        sim.send_one_down(&mut flock);
        assert!(flock.goal == Some(goal), "it only moves on a bit");
        sim.animals.rafts[0].flies_to = Some(to);
        sim.send_one_down(&mut flock);
        assert!(flock.goal == Some(to));
        // It goes around once more, but not forever, if those that are down can't get away.
        (flock.around, flock.goal) = (1.5 * TAU, Some(goal));
        sim.send_one_down(&mut flock);
        assert!(flock.goal == Some(to) && !flock.sends_one_down(false) && !flock.gives_up());
        (flock.around, flock.goal) = (MOST_ROUNDS * TAU, Some(goal));
        sim.send_one_down(&mut flock);
        assert!(flock.goal == Some(goal));
    }

    #[test]
    fn one_that_finds_no_way_down_stays_in_the_air_until_the_last_round() {
        let mut sim = crate::made::sim(1, 1);
        // In solid ground there's no way.
        let goal = sim.entities.me.player.pos;
        let mut goose = goose_at(1, 0.0);
        goose.pos = goal + Vec3::NEG_Y * 4.0;
        let mut flock = Flock::new(vec![goose], goal, Vec2::X, SPEED, Some(goal));
        flock.around = MOST_ROUNDS * TAU;
        sim.send_one_down(&mut flock);
        assert_eq!((flock.geese.len(), sim.entities.animals.len()), (1, 0));
        (flock.around, flock.until_next) = (LAST_ROUNDS * TAU, 0.0);
        sim.send_one_down(&mut flock);
        assert_eq!((flock.geese.len(), sim.entities.animals.len()), (0, 1));
    }

    #[test]
    fn only_one_flock_leaves_at_once_and_none_in_a_storm() {
        let mut sim = crate::made::sim(1, 1);
        sim.time = YEAR + (1.0 + 19.9 / 24.0) * DAY;
        sim.entities.animals = vec![Animal::at(Kind::Goose, sim.entities.me.player.pos); 6].into();
        gathered(&mut sim);
        let home = Some(sim.entities.me.player.pos + Vec3::X * 90.0);
        let at = sim.entities.me.player.pos;
        let geese = sim.animals.rafts[0].geese.split_off(3);
        sim.animals.rafts.push(Raft::new(9, geese, at, 0));
        sim.animals.rafts.iter_mut().for_each(|raft| raft.outing.home = home);
        let thought = |sim: &Sim| sim.animals.rafts.iter().filter(|raft| raft.outing.thought.is_some()).count();
        sim.forced_weather = crate::Forced::named("storm");
        assert!(sim.forced_weather.is_some());
        sim.fly_out();
        assert_eq!(thought(&sim), 0);
        sim.forced_weather = crate::Forced::named("clear");
        sim.fly_out();
        assert_eq!(thought(&sim), 1);
        sim.fly_out();
        assert_eq!(thought(&sim), 2);
    }

    #[test]
    fn it_is_twilight_before_the_sun_sets_and_after_it_rises() {
        // In summer, from 6 to 20.
        let at =
            |hour: f64| twilight(YEAR + (1.0 + hour / 24.0) * DAY).map(|t| t.0 - twilight(YEAR + 1.3 * DAY).unwrap().0);
        assert_eq!([5.5, 6.5, 12.0, 19.0, 20.5].map(at), [None, Some(0), None, Some(1), None]);
    }

    #[test]
    fn one_that_is_out_always_goes_back_and_thinks_about_it_once() {
        let mut raft = Raft::new(1, vec![1, 2], Vec3::ZERO.into(), 0);
        let goes = |raft: &Raft| (0..100).filter(|which| raft.goes_out((*which, 0.99))).count();
        assert!((20..60).contains(&goes(&raft)), "{}", goes(&raft));
        raft.outing.home = Some(Vec3::ZERO.into());
        assert_eq!(goes(&raft), 100);
        // Even the last one of them.
        raft.geese.pop();
        assert_eq!(goes(&raft), 100);
        raft.outing.thought = Some(7);
        assert!(!raft.goes_out((7, 0.99)) && raft.goes_out((8, 0.99)));
        raft.fear = 1.0;
        assert!(!raft.goes_out((8, 0.99)));
    }

    #[test]
    fn they_fly_by_only_when_the_seasons_change() {
        let day = |day: f64| pass_south(YEAR + day * DAY);
        assert_eq!([1.0, 7.5, 14.0, 21.0].map(day), [None, Some(true), None, Some(false)]);
    }

    /// Geese on water in winter, whose herd is this many chunks to the south. Returns how many take off, and how many stay.
    fn sent_off(south: i32) -> (usize, usize) {
        let mut sim = crate::made::sim(1, 2);
        sim.time = 9.5 * DAY;
        let mut regions = GOOD_LAND.clone();
        let here = ChunkPos::of_block(
            sim.entities.me.player.pos.x.floor() as i32,
            sim.entities.me.player.pos.z.floor() as i32,
        );
        let tag = regions.add_real_herd(Kind::Goose, ChunkPos::new(here.x, here.z + south), 3);
        sim.around.populations.set(regions, &sim.around.world.chunks);
        let mut of_herd = Animal::at(Kind::Goose, sim.entities.me.player.pos);
        of_herd.herd = Some(tag);
        let mut tame = of_herd.clone();
        tame.life.tame = true;
        sim.entities.animals =
            vec![of_herd.clone(), of_herd, tame, Animal::at(Kind::Robin, sim.entities.me.player.pos)].into();
        gathered(&mut sim);
        sim.send_off();
        assert!(sim.animals.flocks.iter().all(|f| f.lives_here && f.heading.y > 0.9));
        assert!(sim.animals.flocks.iter().all(|f| f.cruise > f.lead.y + HIGH / 2.0), "they climb at once");
        (sim.animals.flocks.iter().map(|f| f.geese.len()).sum(), sim.entities.animals.len())
    }

    #[test]
    fn they_go_after_their_herd_whatever_the_date() {
        assert_eq!(sent_off(100), (2, 2));
        assert_eq!(sent_off(1), (0, 4));
    }

    #[test]
    fn those_with_chicks_or_eggs_wait_and_those_without_a_herd_go_along() {
        let mut sim = crate::made::sim(1, 2);
        sim.time = 9.5 * DAY;
        let mut regions = GOOD_LAND.clone();
        let here = ChunkPos::of_block(
            sim.entities.me.player.pos.x.floor() as i32,
            sim.entities.me.player.pos.z.floor() as i32,
        );
        let tag = regions.add_real_herd(Kind::Goose, ChunkPos::new(here.x, here.z + 100), 5);
        sim.around.populations.set(regions, &sim.around.world.chunks);
        let goose = |id: u32, herd: Option<u32>| {
            let mut goose = Animal::at(Kind::Goose, sim.entities.me.player.pos);
            (goose.life.id, goose.herd) = (id, herd);
            goose
        };
        let mut chick = goose(0, Some(tag));
        (chick.life.age, chick.life.mother) = (0.0, 1);
        sim.entities.animals =
            vec![goose(1, Some(tag)), chick, goose(2, Some(tag)), goose(3, Some(tag)), goose(4, None)].into();
        let nest = Nest { eggs: vec![Egg::default()], ..Nest::new(Kind::Goose, 2, sim.entities.me.player.pos.xz()) };
        sim.animals.ecology.nests = vec![nest];
        gathered(&mut sim);
        sim.send_off();
        let gone: Vec<_> = sim.animals.flocks.iter().flat_map(|f| &f.geese).map(|g| (g.life.id, g.herd)).collect();
        assert_eq!(gone, [(3, Some(tag)), (4, Some(tag))]);
    }

    #[test]
    fn a_herd_flies_in_from_where_it_was_and_lands_above_ground() {
        for north in [-1] {
            let mut sim = crate::made::sim(1, 2);
            let here = ChunkPos::of_block(
                sim.entities.me.player.pos.x.floor() as i32,
                sim.entities.me.player.pos.z.floor() as i32,
            );
            let mut regions = GOOD_LAND.clone();
            let tag = regions.add_real_herd(Kind::Goose, here, 0);
            regions.herd_came_from(ChunkPos::new(here.x, here.z + 60 * north));
            sim.around.populations.set(regions, &sim.around.world.chunks);
            sim.welcome_geese(&[Head::number(Kind::Goose, sim.entities.me.player.pos.xz(), Some(tag), 1.0)]);
            let flock = &sim.animals.flocks[0];
            let goal = flock.goal.unwrap();
            assert!(flock.heading.y * (north as f32) < -0.7, "{north}: {}", flock.heading);
            assert!(goal.y > sim.world.land.ground(goal.x.floor() as i32, goal.z.floor() as i32) as f32);
        }
    }

    #[test]
    fn flocks_start_where_they_are_just_seen_wherever_they_land() {
        for lands in [Vec2::ZERO, Vec2::new(0.0, -120.0), Vec2::new(0.0, 120.0), Vec2::new(200.0, 60.0)] {
            let from = starts(lands, Vec2::NEG_Y);
            assert!((from.length() - SEEN).abs() < 0.1, "{lands}: {from}");
            assert!(from.y < lands.y && from.x == lands.x, "{lands}: {from}");
        }
        // It's already out of sight there.
        assert_eq!(starts(Vec2::new(0.0, -300.0), Vec2::NEG_Y), Vec2::new(0.0, -300.0));
    }

    #[test]
    fn flocks_of_a_big_herd_land_apart() {
        let mut sim = crate::made::sim(1, 2);
        let here = ChunkPos::of_block(
            sim.entities.me.player.pos.x.floor() as i32,
            sim.entities.me.player.pos.z.floor() as i32,
        );
        let mut regions = GOOD_LAND.clone();
        let tag = regions.add_real_herd(Kind::Goose, here, 0);
        sim.around.populations.set(regions, &sim.around.world.chunks);
        let head = Head::number(Kind::Goose, sim.entities.me.player.pos.xz(), Some(tag), 1.0);
        (0..8).for_each(|_| sim.welcome_geese(std::slice::from_ref(&head)));
        let goals: Vec<Point> = sim.animals.flocks.iter().filter_map(|f| f.goal).collect();
        let far = goals.iter().map(|g| g.distance(goals[0])).fold(0.0, f32::max);
        assert!(goals.len() == 8 && far > 14.0, "{far}");
    }

    #[test]
    fn a_flock_that_was_all_shot_is_gone() {
        let mut sim = crate::made::sim(1, 1);
        sim.add_flock(sim.entities.me.player.pos, 1, true, None);
        sim.animals.flocks[0].geese.clear();
        sim.tick_flocks();
        assert!(sim.animals.flocks.is_empty() && sim.noises.is_empty());
    }
}
