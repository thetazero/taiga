//! Cave spiders: they live deep down, most of them in nests (see `depths`), and are blind. They feel the rock shake when
//! someone mines or fights, and come to where that was, for whoever they find there: a player, or what they hunt, if they're
//! hungry. What they fight gives itself away like that, too. Nobody who only walks by disturbs them. When they're hungry,
//! they go for the beetles and salamanders that come close, and for bats that flew into a web: see `species`.
//!
//! They hold on to anything, so walls and ceilings are as good as floors to them, and dig through all that's softer than
//! stone. What they shoot turns into webs around whom it hits, which hold anyone but them.

use crate::animals::{Animal, Biter, Kind, is_clear};
use crate::body::{Body, cells_between};
use crate::damage::{Actor, Harm};
use crate::digging::Dug;
use crate::dragons::{Bolt, Thrown, throw};
use crate::hash::HashMap;
use crate::heat::SIDES;
use crate::noise::Random;
use crate::places::PlaceSet;
use crate::senses::{Creature, Foe, Who};
use crate::sound::Material;
use crate::torus::near;
use crate::young::Life;
use crate::{Block, Point, Setting, Sim, Sound, TICK, Turn, World};
use glam::{IVec3, Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// How much health a bite takes, how far it reaches, in blocks, and how many seconds pass until the next one.
pub(crate) const BITE: f32 = 22.0;
const REACH: f32 = 1.4;
const BITES: f32 = 1.2;
/// From how near and how far they shoot webs, in blocks, how fast, in blocks per second, and how many seconds pass until
/// the next one.
const SHOOTS: std::ops::Range<f32> = 2.5..14.0;
const WEBS: (f32, f32) = (5.0, 8.0);
/// How many seconds they stay roused for after they felt something.
const ROUSED: f32 = 20.0;
/// While they're roused, how near they feel someone who moves, and someone who doesn't, in blocks.
const FEELS_STEPS: f32 = 12.0;
const FEELS_STILL: f32 = 2.5;
/// How near the hungry ones feel what struggles in a web, in blocks: its threads lead there.
const FEELS_WEBS: f32 = 20.0;
/// How near they get to what they hunt before they know that they can reach it, in steps.
const CLOSES_IN: i32 = 3;
/// Blocks per second, when they come for someone, and when they just crawl about. The player walks at 4.5, and runs at 7.
pub(crate) const RUNS: f32 = 5.8;
const CRAWLS: f32 = 0.9;
/// How far from home they crawl about, in blocks, and seconds between that.
const STRAYS: f32 = 9.0;
const RESTS: (f32, f32) = (4.0, 16.0);
/// How many cells they look at for a way, at most, and seconds until they look again.
const MOST: usize = 3000;
const LOOKS: (f32, f32) = (0.6, 1.1);
/// How much worse than an empty cell one with another spider in it is, in steps.
const CROWDED: u32 = 4;
/// How fast someone gets on in webs, of how fast they would, and how fast they sink in them, in blocks per second.
pub(crate) const HELD: f32 = 0.04;
pub(crate) const SAGS: f32 = 0.4;
/// How near to a player one may turn up, in blocks, and how much nearer if it can't be seen.
const TURNS_UP: f32 = 24.0;
const UNSEEN: f32 = 10.0;

/// How it gets about.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Crawl {
    /// Away from what it holds on to.
    pub up: Vec3,
    /// Where it lives.
    home: Option<IVec3>,
    /// Where it last felt someone, and for how many more seconds it looks for them.
    felt: Option<(Point, f32)>,
    /// The cells that it goes through next.
    way: Vec<IVec3>,
    until_look: f32,
    until_web: f32,
}

impl Default for Crawl {
    fn default() -> Self {
        Self { up: Vec3::Y, home: None, felt: None, way: Vec::new(), until_look: 0.0, until_web: 0.0 }
    }
}

impl Crawl {
    pub(crate) fn held(up: Vec3) -> Self {
        Self { up, ..Self::default() }
    }
}

/// From how far off they feel what made a sound, in blocks: mining and fighting. The harder what's mined, the farther.
fn shakes(sound: Sound) -> f32 {
    match sound {
        Sound::Dig(Material::Stone) | Sound::Break(Material::Stone) => 32.0,
        Sound::Dig(Material::Earth | Material::Grass | Material::Wood)
        | Sound::Break(Material::Earth | Material::Grass | Material::Wood) => 18.0,
        Sound::Dig(Material::Snow | Material::Leaves) | Sound::Break(Material::Snow | Material::Leaves) => 10.0,
        Sound::Strike | Sound::Bite => 24.0,
        _ => 0.0,
    }
}

/// How a hunt goes on.
enum Hunt {
    /// It bites this animal now.
    Bites(u32),
    GoesOn,
    /// There's no way there.
    CannotGet,
}

/// Whether one that's roused feels someone this far off.
fn feels(distance: f32, moves: bool) -> bool {
    distance < if moves { FEELS_STEPS } else { FEELS_STILL }
}

/// The same of a hungry one, and what it hunts.
fn feels_prey(distance: f32, moves: bool, webbed: bool) -> bool {
    feels(distance, moves) || webbed && distance < FEELS_WEBS
}

/// How many steps it is from one cell to another, if nothing is in the way.
fn steps(from: IVec3, to: IVec3) -> i32 {
    (from - to).abs().element_sum()
}

impl World {
    /// Whether webs hold something that's here.
    pub(crate) fn is_webbed(&self, body: &Body) -> bool {
        let (low, high) = body.cells();
        cells_between(low, high).any(|p| self.at(p) == Some(Block::Web))
    }

    /// Whether spiders can get hold of an animal that they hunt: of what flies, only once it's in a web.
    pub(crate) fn spiders_get(&self, animal: &Animal) -> bool {
        animal.kind.is_hunted_by(Kind::CaveSpider) && (!animal.kind.flies() || self.is_webbed(&animal.body()))
    }

    fn is_rough(&self, p: IVec3) -> bool {
        self.at(p).is_some_and(Block::is_solid)
    }

    /// Whether one could hold on somewhere in a cell: to a side of it, or around an edge.
    fn clings(&self, p: IVec3) -> bool {
        let edges = || cells_between(p - 1, p + 1).filter(|&q| (q - p).length_squared() == 2);
        SIDES.iter().any(|&side| self.is_rough(p + side)) || edges().any(|q| self.is_rough(q))
    }

    /// Away from what it holds on to in a cell: the same as before if it can.
    fn foothold(&self, p: IVec3, before: Vec3) -> Vec3 {
        let holds = SIDES.into_iter().filter(|&side| self.is_rough(p + side)).map(|side| -side.as_vec3());
        // Otherwise the floor is best.
        holds.max_by(|a, b| (a.dot(before) + 0.1 * a.y).total_cmp(&(b.dot(before) + 0.1 * b.y))).unwrap_or(before)
    }

    /// How many tenths of steps it takes to get into a cell, if it can: through what's in it, if it digs.
    fn toll(&self, p: IVec3, digs: bool) -> Option<u32> {
        let block = self.at(p)?;
        match block.is_solid() {
            _ if p.y <= 0 || block.is_water() => None,
            false => Some(10),
            true if !digs => None,
            true => {
                let time = self.clearing_time(p, &Kind::CaveSpider.claws());
                time.map(|time| 10 + (time * RUNS * 10.0) as u32)
            }
        }
    }

    /// The cells on the way from one to another, along what it can hold on to and down from there, or as near as it gets.
    fn crawlway(&self, from: IVec3, to: IVec3, digs: bool, crowd: &PlaceSet<IVec3>) -> Vec<IVec3> {
        let left = |p: IVec3| {
            let off = (p - to).abs();
            (off.x + off.y + off.z) as u32
        };
        let mut came = HashMap::from_iter([(from, (from, 0))]);
        let mut next = BinaryHeap::from([Reverse((left(from) * 10, 0, from.to_array()))]);
        let mut best = (left(from), from);
        while let Some(Reverse((_, far, p))) = next.pop() {
            let p = IVec3::from_array(p);
            if came[&p].1 < far {
                continue;
            }
            if left(p) < best.0 {
                best = (left(p), p);
            }
            if best.0 <= 1 || came.len() > MOST {
                break;
            }
            let holds = p == from || self.clings(p);
            for q in SIDES.map(|side| p + side) {
                // From where it can't hold on, it only gets down, on a thread.
                let is_down = q.y < p.y;
                if !is_down && !holds {
                    continue;
                }
                let Some(toll) = self.toll(q, digs) else { continue };
                if !is_down && !self.is_rough(q) && !self.clings(q) {
                    continue;
                }
                let far = far + toll + if crowd.contains(&q) { 10 * CROWDED } else { 0 };
                if came.get(&q).is_none_or(|c| far < c.1) {
                    came.insert(q, (p, far));
                    next.push(Reverse((far + left(q) * 10, far, q.to_array())));
                }
            }
        }
        let back = std::iter::successors(Some(best.1), |p| Some(came[p].0).filter(|q| q != p));
        let mut way: Vec<_> = back.take_while(|&p| p != from).collect();
        way.reverse();
        way
    }
}

impl Animal {
    /// How far its middle is from what it holds on to, for each way that can be, so that its feet reach that.
    pub fn off_wall(&self) -> Vec3 {
        let (width, height) = self.size();
        Vec3::new(width, height + 0.02, width) / 2.0
    }

    /// Where its middle is in a cell, where it holds on to a side of that.
    fn middle_in(&self, cell: IVec3, up: Vec3) -> Vec3 {
        cell.as_vec3() + 0.5 - up * (0.5 - self.off_wall())
    }

    /// How it's turned, if it's a spider, or a squirrel on a trunk: its back is up, and it faces along -z.
    pub fn clings_as(&self) -> Quat {
        Quat::from_rotation_arc(Vec3::Y, self.crawl.up.normalize_or(Vec3::Y)) * Quat::from_rotation_y(-self.yaw)
    }

    /// Whether it's after someone.
    pub fn is_roused(&self) -> bool {
        self.crawl.felt.is_some()
    }

    /// Hold on to a side of a cell at once.
    fn cling_in(&mut self, world: &World, cell: IVec3, up: Vec3) {
        self.crawl.up = world.foothold(cell, up);
        let by = Point::from(self.middle_in(cell, self.crawl.up)) - self.middle();
        self.pos += by;
        self.hold_still();
    }

    fn cell(&self) -> IVec3 {
        self.middle().floor().as_ivec3()
    }

    /// Turn a way, as far as it can without letting go.
    pub(crate) fn face(&mut self, way: Vec3) {
        let along = (Quat::from_rotation_arc(Vec3::Y, self.crawl.up).inverse() * way).with_y(0.0);
        if along.length() > 0.3 * way.length() {
            self.turn_to(along);
        }
    }

    /// Stay where it is, and face something.
    fn stop_at(&mut self, at: Point) {
        self.crawl.way.clear();
        self.velocity = Vec3::ZERO;
        self.face(at - self.middle());
    }

    /// Get on along its way for a tick. Returns what it has to dig through first, if that's in the way.
    fn crawl(&mut self, world: &World, speed: f32) -> Option<IVec3> {
        let here = self.cell();
        if !world.is_rough(here) && !world.clings(here) && self.crawl.way.first() != Some(&(here - IVec3::Y)) {
            // What it held on to is gone.
            self.crawl.way = if world.toll(here - IVec3::Y, false).is_some() { vec![here - IVec3::Y] } else { vec![] };
        }
        let next = self.crawl.way.first().copied();
        if let Some(next) = next.filter(|&p| world.is_rough(p)) {
            self.velocity = Vec3::ZERO;
            return Some(next);
        }
        let cell = near(next.unwrap_or(here), here);
        let up = world.foothold(cell, self.crawl.up);
        let turned = self.crawl.up.lerp(up, (12.0 * TICK).min(1.0));
        // When it lets go of a ceiling, it turns over to one side.
        let aside = self.clings_as() * Vec3::X * 0.1;
        self.crawl.up = if turned.length() < 0.2 { (turned + aside).normalize() } else { turned.normalize() };
        let left = Point::from(self.middle_in(cell, up)) - self.middle();
        let step = left.clamp_length_max(speed * TICK);
        self.velocity = step / TICK;
        self.pos += step;
        self.walked += step.length();
        if step.length() > 0.2 * speed * TICK {
            self.face(step);
        }
        if left.length() < 0.05 && next.is_some() {
            self.crawl.way.remove(0);
        }
        None
    }
}

impl Turn<'_> {
    /// What it does in a tick. `prey` is what it could hunt, and `crowd` is where the others are. Returns which animal it
    /// bit, if it did.
    pub(crate) fn tick_spider(
        &mut self,
        spider: &mut Animal,
        players: &[Creature],
        prey: &[Creature],
        crowd: &PlaceSet<IVec3>,
    ) -> Option<u32> {
        spider.hold_still();
        let was_hit = spider.since_hit == 0.0;
        spider.since_hit += TICK;
        let here = spider.cell();
        self.world.at(here)?;
        // Wherever it was first.
        let home = *spider.crawl.home.get_or_insert(here);
        let home = near(home, here);
        let crawl = &mut spider.crawl;
        for left in [&mut spider.until_attack, &mut spider.until_turn, &mut crawl.until_look, &mut crawl.until_web] {
            *left -= TICK;
        }
        // The young stay at home, and are fed there.
        if spider.is_young() {
            self.laze(spider, home);
            return None;
        }
        spider.foe = spider.foe.map(|f| Foe { left: f.left - TICK, ..f }).filter(|f| f.left > 0.0);
        let quarry = self.felt_quarry(spider, prey);
        // What it hunts may fight back, but that's no reason to look for someone.
        let hit_by = spider.foe.filter(|f| was_hit && !prey.iter().any(|c| c.who == f.who)).map(|f| f.at);
        let someone = self.feel(spider, players, quarry.map(|q| q.who), hit_by);
        if let Some(someone) = &someone
            && self.attack_from(spider, someone)
        {
            spider.stop_at(someone.seen_at);
            return None;
        }
        if let Some(quarry) = quarry.filter(|_| someone.is_none()) {
            match self.hunt(spider, &quarry, crowd) {
                Hunt::Bites(id) => return Some(id),
                Hunt::GoesOn => return None,
                Hunt::CannotGet => {}
            }
        }
        let Some((at, _)) = spider.crawl.felt else {
            self.laze(spider, home);
            return None;
        };
        if spider.crawl.until_look <= 0.0 {
            spider.crawl.until_look = self.animals.random.between(LOOKS.0, LOOKS.1);
            // Not while it's on its way through something, or it would never get there.
            if !spider.is_digging(self.ticks) {
                let to = near(at.floor().as_ivec3(), here);
                spider.crawl.way = self.world.crawlway(here, to, true, crowd);
            }
        }
        self.crawl_on(spider, RUNS);
        None
    }

    /// What it feels that it would bite: what it fights, or anything that it hunts, if it's hungry.
    fn felt_quarry(&self, spider: &Animal, prey: &[Creature]) -> Option<Creature> {
        let hungry = spider.would_hunt(self.time);
        spider.nearest(prey, |c| {
            let far = spider.middle().distance(c.seen_at);
            let webbed = self.world.at(c.seen_at.floor().as_ivec3()) == Some(Block::Web);
            (hungry || spider.foe.is_some_and(|f| f.who == c.who)) && feels_prey(far, c.moves, webbed)
        })
    }

    /// Go and bite its quarry.
    fn hunt(&mut self, spider: &mut Animal, quarry: &Creature, crowd: &PlaceSet<IVec3>) -> Hunt {
        let (here, from) = (spider.cell(), spider.middle());
        if from.distance(quarry.seen_at) < REACH && is_clear(&self.world, from, quarry.seen_at) {
            spider.stop_at(quarry.seen_at);
            let Some(id) = quarry.who.as_animal().filter(|_| spider.until_attack <= 0.0) else { return Hunt::GoesOn };
            spider.until_attack = BITES;
            return Hunt::Bites(id);
        }
        let to = near(quarry.seen_at.floor().as_ivec3(), here);
        if spider.crawl.until_look <= 0.0 {
            let way = self.world.crawlway(here, to, false, crowd);
            if way.last().is_some_and(|&p| steps(p, to) <= 1) {
                spider.crawl.until_look = self.animals.random.between(LOOKS.0, LOOKS.1);
                spider.crawl.way = way;
            } else if !spider.is_roused() {
                // It won't find one soon. One that's roused goes to look where it felt something, at once.
                spider.crawl.until_look = self.animals.random.between(RESTS.0, RESTS.1);
            }
        }
        if spider.crawl.way.last().is_none_or(|&p| steps(p, to) > CLOSES_IN) {
            return Hunt::CannotGet;
        }
        self.crawl_on(spider, RUNS);
        Hunt::GoesOn
    }
}

impl Setting {
    /// Notice who mines, fights, or is near, or who hit it from somewhere. Returns which player it knows to be where they are.
    /// It knows already where its `quarry` is.
    fn feel(
        &mut self,
        spider: &mut Animal,
        players: &[Creature],
        quarry: Option<Who>,
        hit_by: Option<Point>,
    ) -> Option<Creature> {
        let from = spider.middle();
        let foe = spider.foe.map(|f| f.who);
        let felt = self.heard_by(spider.who()).filter(|n| n.by.is_none() || n.by != quarry);
        let felt = felt.map(|n| (n.by.is_none() || n.by != foe, n.at.distance(from), shakes(n.sound) * n.loud, n.at));
        let felt = felt.filter(|(_, far, most, _)| far < most);
        // What it fights comes first, and then what's nearest.
        let felt = felt.min_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))).map(|f| f.3);
        // It knows where that came from, too.
        let felt = hit_by.or(felt);
        if let Some(at) = felt {
            if !spider.is_roused() {
                (spider.crawl.way, spider.crawl.until_look) = (Vec::new(), 0.0);
                self.make_noise(Some(spider.who()), Sound::Hiss, from);
            }
            spider.crawl.felt = Some((at, ROUSED));
        }
        let (_, left) = spider.crawl.felt.as_mut()?;
        *left -= TICK;
        if *left <= 0.0 {
            spider.crawl.felt = None;
            return None;
        }
        let prey = spider.nearest(players, |c| feels(spider.body().nearest(c.pos).distance(c.pos), c.moves));
        if let Some(prey) = &prey {
            spider.crawl.felt = Some((prey.pos, ROUSED));
        }
        prey
    }
}

impl Turn<'_> {
    /// Bite someone, if they're in reach, or shoot a web at them. Returns whether it stays where it is for that.
    fn attack_from(&mut self, spider: &mut Animal, prey: &Creature) -> bool {
        let Some(id) = prey.as_player() else { return false };
        let from = spider.middle();
        let Some(body) = self.entities.me.someone(id).map(|p| p.body()) else { return false };
        let Some(nearest) = self.entities.me.someone(id).map(|p| p.nearest(from)) else { return false };
        if from.distance(nearest) < REACH && is_clear(&self.world, from, nearest) {
            if spider.until_attack <= 0.0 {
                spider.until_attack = BITES;
                self.hurt(Actor::Animal(spider), Who::Player(id), Harm::bite(BITE, Vec3::ZERO));
            }
            return true;
        }
        let middle = body.pos + Vec3::Y * 0.5 * body.height;
        let shoots = spider.crawl.until_web <= 0.0 && SHOOTS.contains(&from.distance(middle));
        if shoots && !self.world.is_webbed(&body) && is_clear(&self.world, from, middle) {
            spider.crawl.until_web = self.animals.random.between(WEBS.0, WEBS.1);
            let by = Biter::of(spider);
            self.entities.bolts.push(Bolt::new(Thrown::Web, from, throw(middle - from), 0.3, (by, 0.0)));
            self.make_noise(Some(spider.who()), Sound::Throw, from);
        }
        false
    }

    /// Crawl about near its home, or just sit there, unless it has to get into the dark, or goes to another cave.
    fn laze(&mut self, spider: &mut Animal, home: IVec3) {
        let looks = (spider.bound.is_some() || self.is_sunny()) && spider.crawl.until_look <= 0.0;
        if looks {
            spider.crawl.until_look = self.animals.random.between(LOOKS.0, LOOKS.1);
        }
        let tries = if looks { self.crawls_in_or_out(spider) } else { Vec::new() };
        let here = spider.cell();
        let mut ways = tries.into_iter().map(|to| {
            let to = near(to, here);
            (self.world.crawlway(here, to, false, &PlaceSet::default()), to)
        });
        let gets_there = |(way, to): &(Vec<IVec3>, IVec3)| steps(way.last().copied().unwrap_or(here), *to) <= 1;
        // If it gets to none, it goes towards the nearest.
        let first = ways.next();
        let found = if first.as_ref().is_some_and(gets_there) { None } else { ways.find(gets_there) };
        if let Some((way, to)) = found.or(first) {
            spider.crawl.way = way;
            // All the way, and not only up to it.
            if steps(spider.crawl.way.last().copied().unwrap_or(here), to) == 1 {
                spider.crawl.way.push(to);
            }
            // It stays there.
            (spider.crawl.home, spider.until_turn) = (Some(to), RESTS.0);
        }
        if spider.crawl.way.is_empty() && spider.until_turn <= 0.0 {
            let here = spider.cell();
            let is_away = spider.middle().distance(home.as_vec3() + 0.5) > STRAYS;
            let random = &mut self.around.animals.random;
            spider.until_turn = random.between(RESTS.0, RESTS.1);
            spider.crawl.way = if is_away {
                self.world.crawlway(here, home, false, &PlaceSet::default())
            } else {
                let steps = random.between(2.0, 7.0) as usize;
                let way = self.around.world.stray(here, steps, random);
                way.into_iter().take_while(|p| (p - home).as_vec3().length() < STRAYS).collect()
            };
        }
        let hurries = self.is_sunny() && !self.world.is_in_a_hole(spider.cell());
        self.crawl_on(spider, if hurries { RUNS } else { CRAWLS });
    }

    /// Get on along its way, through what's in that.
    fn crawl_on(&mut self, spider: &mut Animal, speed: f32) {
        let Some(blocked) = spider.crawl(&self.world, speed) else { return };
        if !spider.is_roused() || self.dig_through(spider, blocked) == Dug::Never {
            spider.crawl.way.clear();
        }
    }
}

impl Sim {
    /// Put webs where someone was hit by one, or in an empty cell.
    pub(crate) fn weave(&mut self, cells: impl IntoIterator<Item = IVec3>) {
        for p in cells {
            if self.world.at(p) == Some(Block::Air) {
                self.world.set(p, Block::Web);
            }
        }
    }

    /// The same as `cave_comes` for a spider.
    pub(crate) fn spider_comes(&mut self, new: &Animal, floor: IVec3) -> Option<Animal> {
        let random = &mut self.around.animals.random;
        let steps = random.between(0.0, 14.0) as usize;
        let open = Some(floor).filter(|&p| self.around.world.toll(p, false).is_some())?;
        let at = self.around.world.stray(open, steps, random).pop().unwrap_or(open);
        let middle = Point::from(at.as_vec3() + 0.5);
        if self.would_see(middle) {
            return None;
        }
        let mut spider = put_at(&self.world, at, Vec3::Y, new.life);
        spider.crawl.home = Some(floor);
        spider.yaw = self.animals.random.between(0.0, std::f32::consts::TAU);
        Some(spider)
    }

    /// Whether a player would notice what turns up here, in a cave.
    pub(crate) fn would_see(&self, at: Point) -> bool {
        self.those_up().any(|p| {
            let (eye, far) = (p.player.eye(1.0), p.player.pos.distance(at));
            far < UNSEEN || far < TURNS_UP && is_clear(&self.world, eye, at)
        })
    }
}

impl World {
    /// The cells of so many steps from one, mostly straight on, along what it can hold on to.
    fn stray(&self, from: IVec3, steps: usize, random: &mut Random) -> Vec<IVec3> {
        let mut way: Vec<IVec3> = Vec::new();
        let mut before = IVec3::ZERO;
        for _ in 0..steps {
            let here = *way.last().unwrap_or(&from);
            let fits = |side: &IVec3| {
                let p = here + side;
                *side != -before && !way.contains(&p) && self.toll(p, false).is_some() && self.clings(p)
            };
            let sides: Vec<_> = SIDES.into_iter().filter(fits).collect();
            if sides.is_empty() {
                break;
            }
            if !sides.contains(&before) || random.next() < 0.35 {
                before = sides[(random.next() * sides.len() as f32) as usize];
            }
            way.push(here + before);
        }
        way
    }
}

/// One that holds on somewhere in a cell, best with its back this way up: for pictures and tests.
pub fn put_at(world: &World, cell: IVec3, up: Vec3, life: Life) -> Animal {
    let mut spider = Animal::at(Kind::CaveSpider, cell.as_vec3());
    spider.life = life;
    spider.cling_in(world, cell, up);
    spider
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animals::hits_to_kill;
    use crate::depths::UNFELT;
    use crate::hands::HIT_INTERVAL;
    use crate::metal::{Metal, Tool};
    use crate::sound::Noise;
    use crate::{Input, made};
    use crate::{Inventory, Item};

    #[test]
    fn mining_and_fighting_rouse_them_but_not_walking() {
        for loud in [Sound::Dig(Material::Stone), Sound::Break(Material::Earth), Sound::Strike, Sound::Bite] {
            assert!(shakes(loud) > 15.0, "{loud:?}");
        }
        for material in Material::ALL {
            for quiet in [Sound::Step, Sound::Land, Sound::Place, Sound::Paw].map(|sound| sound(material)) {
                assert_eq!(shakes(quiet), 0.0, "{quiet:?}");
            }
        }
        assert!(shakes(Sound::Dig(Material::Stone)) > shakes(Sound::Dig(Material::Earth)));
    }

    #[test]
    fn nobody_on_the_ground_rouses_them() {
        assert!(shakes(Sound::Dig(Material::Stone)) + STRAYS < UNFELT as f32);
    }

    #[test]
    fn who_stands_still_is_only_felt_up_close() {
        assert!(feels(8.0, true) && !feels(8.0, false) && feels(1.0, false) && !feels(20.0, true));
    }

    /// How much health someone has left after killing two that bite whenever they can, if every hit of theirs lands.
    fn left_after_two(metal: Metal) -> f32 {
        let mut inventory = Inventory::default();
        inventory.add(Item::Armor(metal), 1);
        inventory.send_across(0);
        let (bite, _) = inventory.take_hit(BITE);
        let seconds = hits_to_kill(Kind::CaveSpider, Item::Tool(Tool::Sword, metal)) as f32 * HIT_INTERVAL;
        // Both bite until the first is dead.
        100.0 - bite * (2.0 * seconds + seconds) / BITES
    }

    #[test]
    fn two_are_a_challenge_in_iron() {
        let left = left_after_two(Metal::Iron);
        assert!((5.0..45.0).contains(&left), "{left}");
        assert!(left_after_two(Metal::Copper) < left && left < left_after_two(Metal::Steel));
    }

    /// Empty space in stone, so wide to each side, and 5 high. Returns the middle of its floor.
    fn hollow(reach: i32) -> (Sim, IVec3) {
        let mut sim = made::sim(1, 3);
        sim.animals.spawning = false;
        (sim.collapses, sim.flows) = (false, false);
        made::settle(&mut sim);
        let middle = sim.entities.me.player.pos.floor().as_ivec3().with_y(20);
        for p in cells_between(middle - reach - 3, middle + reach + 3) {
            let off = p - middle;
            let is_open = off.x.abs() <= reach && off.z.abs() <= reach && (0..5).contains(&off.y);
            sim.world.set(p, if is_open { Block::Air } else { Block::Stone });
        }
        (sim, middle)
    }

    /// Whether a spider on the floor, this well fed, eats something that's 4 blocks away within some seconds.
    fn eats(kind: Kind, food: f32, web: bool) -> bool {
        let (mut sim, middle) = hollow(5);
        sim.entities.me.player.pos = Point::from(middle.as_vec3() + Vec3::Y * 30.0);
        let mut spider = put_at(&sim.world, middle, Vec3::Y, Life::default());
        spider.food = food;
        let at = middle + IVec3::X * 4;
        if web {
            sim.world.set(at, Block::Web);
        }
        let prey = Animal::at(kind, at.as_vec3() + Vec3::new(0.5, 0.01, 0.5));
        sim.entities.animals = vec![spider, prey].into();
        (0..15 * 60).any(|_| {
            (sim.entities.me.vitals.food, sim.entities.me.vitals.warmth) = (100.0, 100.0);
            sim.tick(&Input::default());
            let spider = &sim.entities.animals[0];
            assert!(!spider.is_roused(), "its own meal roused it");
            spider.food > food
        })
    }

    #[test]
    fn hungry_ones_eat_what_comes_close_and_bats_only_from_webs() {
        assert!(eats(Kind::Beetle, 0.4, false));
        assert!(eats(Kind::Salamander, 0.4, true));
        assert!(eats(Kind::Bat, 0.4, true));
        assert!(!eats(Kind::Bat, 0.4, false));
        assert!(!eats(Kind::Beetle, 0.95, false), "it isn't hungry");
    }

    /// Where a spider at a point goes to look after it heard these sounds, by whoever made them.
    fn looks(foe: Option<u32>, quarry: Option<u32>, sounds: &[(Option<Who>, Sound, f32)]) -> Option<f32> {
        let mut sim = made::sim(1, 1);
        let at = Point::from(Vec3::new(8.0, 20.0, 8.0));
        let mut spider = Animal::at(Kind::CaveSpider, at);
        spider.id = 1;
        spider.foe = foe.map(|id| Foe { who: Who::Animal(id), at, left: 10.0 });
        let middle = spider.middle();
        let noise = |&(by, sound, far)| Noise { by, ..Noise::new(sound, middle + Vec3::X * far, 1.0) };
        sim.around.heard = sounds.iter().map(noise).collect();
        assert!(sim.around.feel(&mut spider, &[], quarry.map(Who::Animal), None).is_none());
        spider.crawl.felt.map(|(at, _)| at.distance(middle).round())
    }

    #[test]
    fn they_look_where_others_fight_but_first_for_what_they_fight() {
        let [own, near, far] =
            [(1, 2.0), (2, 6.0), (3, 15.0)].map(|(id, off)| (Some(Who::Animal(id)), Sound::Bite, off));
        assert_eq!(looks(None, None, &[own]), None, "it did that itself");
        assert_eq!(looks(None, None, &[own, far, near]), Some(6.0));
        assert_eq!(looks(Some(3), None, &[near, far]), Some(15.0));
        assert_eq!(looks(Some(3), None, &[near]), Some(6.0), "what it fights is silent");
        assert_eq!(looks(Some(2), Some(2), &[near]), None, "it knows where that is");
        assert_eq!(looks(None, None, &[(None, Sound::Dig(Material::Stone), 9.0)]), Some(9.0), "nobody did that");
    }

    #[test]
    fn what_struggles_in_a_web_is_felt_from_farther() {
        assert!(feels_prey(15.0, false, true) && !feels_prey(15.0, true, false) && !feels_prey(30.0, true, true));
        assert!(feels_prey(8.0, true, false) && !feels_prey(8.0, false, false));
    }

    #[test]
    fn small_ones_hold_on_as_closely() {
        let mut spider = Animal::at(Kind::CaveSpider, Vec3::ZERO);
        for age in [0.0, 100.0] {
            spider.life.age = age;
            let bottom = spider.middle_in(IVec3::ZERO, Vec3::Y).y - spider.size().1 / 2.0;
            assert!((0.0..0.02).contains(&bottom), "{age} {bottom}");
        }
    }

    #[test]
    fn they_find_ways_up_walls_and_through_soft_blocks() {
        let (mut sim, middle) = hollow(5);
        let none = PlaceSet::default();
        let top = middle + IVec3::new(4, 4, 0);
        let way = sim.world.crawlway(middle, top, false, &none);
        assert!(way.last().is_some_and(|p| (*p - top).abs().element_sum() <= 1), "{way:?}");
        assert!(way.iter().all(|&p| sim.world.clings(p)), "{way:?}");
        // All across.
        for p in cells_between(middle + IVec3::new(2, 0, -5), middle + IVec3::new(2, 4, 5)) {
            sim.world.set(p, Block::Planks);
        }
        assert!(sim.world.crawlway(middle, top, false, &none).iter().all(|p| p.x < middle.x + 2));
        let through = sim.world.crawlway(middle, top, true, &none);
        assert_eq!(through.iter().filter(|&&p| sim.world.at(p) == Some(Block::Planks)).count(), 1, "{through:?}");
        for p in cells_between(middle + IVec3::new(2, 0, -5), middle + IVec3::new(2, 4, 5)) {
            sim.world.set(p, Block::Stone);
        }
        assert!(sim.world.crawlway(middle, top, true, &none).iter().all(|p| p.x < middle.x + 2));
    }

    #[test]
    fn webs_hold_whoever_walks_or_jumps() {
        let (mut sim, middle) = hollow(5);
        let goes = |sim: &mut Sim| {
            sim.entities.me.player.pos = Point::from(middle.as_vec3() + Vec3::new(0.5, 0.001, 0.5));
            sim.entities.me.player.velocity = Vec3::ZERO;
            let from = sim.entities.me.player.pos;
            let input = Input { walk: glam::Vec2::Y, jump: true, ..Default::default() };
            (0..30).for_each(|_| sim.entities.me.player.tick(&sim.around.world, &input));
            sim.entities.me.player.pos.distance(from)
        };
        assert!(goes(&mut sim) > 1.5);
        sim.weave([middle, middle + IVec3::Y]);
        assert!(goes(&mut sim) < 0.3);
    }
}
