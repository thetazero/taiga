//! Cave spiders: they live deep down, most of them in nests (see `depths`), and are blind. One is either chilling or locked
//! on to someone: see `State`. They feel the rock shake when someone mines, fights or shoots nearby, and lock on to whoever that is:
//! a player, or an animal. From then on they know where that one is, and come for them, until they get away, it's quiet for a
//! while, or the sun shines on the spider. Nobody who only
//! walks by disturbs them. Hungry ones also lock on to beetles and salamanders that come close, and to bats that flew into a
//! web: see `species`.
//!
//! They hold on to anything, so walls and ceilings are as good as floors to them, and dig through all that's softer than
//! stone. What they shoot turns into webs around whom it hits, which hold anyone but them.

use crate::animals::{Animal, Biter, Kind, is_clear};
use crate::body::{Body, cells_between};
use crate::digging::Dug;
use crate::dragons::{Bolt, Thrown, throw};
use crate::hash::HashMap;
use crate::heat::SIDES;
use crate::noise::Random;
use crate::paths::{Aim, MOST};
use crate::places::PlaceSet;
use crate::senses::{Creature, Who};
use crate::sound::Material;
use crate::torus::near;
use crate::young::Life;
use crate::{Block, Point, Setting, Sim, Sound, TICK, TICK_RATE, Turn, World};
use glam::{IVec3, Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// How much health a bite takes, and how many seconds pass until the next one.
pub(crate) const BITE: f32 = 22.0;
const BITES: f32 = 1.2;
/// From how near and how far they shoot webs, in blocks, how fast, in blocks per second, and how many seconds pass until
/// the next one.
const SHOOTS: std::ops::Range<f32> = 2.5..14.0;
const WEBS: (f32, f32) = (5.0, 8.0);
/// How far off they know where someone is whom they're locked on to, and the farthest that they feel any sound, in blocks.
const TRACKS: f32 = 20.0;
/// After how many seconds without action they calm down: see `Crawl::since_action`.
const CALMS: f32 = 20.0;
/// How near hungry ones feel what they hunt, if it moves, and if it doesn't, in blocks.
const FEELS_STEPS: f32 = 12.0;
const FEELS_STILL: f32 = 2.5;
/// How near the hungry ones feel what struggles in a web, in blocks: its threads lead there.
const FEELS_WEBS: f32 = 20.0;
/// Blocks per second, when they come for someone, and when they just crawl about. The player walks at 4.5, and runs at 7.
pub(crate) const RUNS: f32 = 5.8;
const CRAWLS: f32 = 0.9;
/// How far from home they crawl about, in blocks, and seconds between that.
const STRAYS: f32 = 9.0;
const RESTS: (f32, f32) = (4.0, 16.0);
/// How many seconds pass until they look for a way again.
const LOOKS: (f32, f32) = (0.6, 1.1);
/// The same if there was no way all the way there, as they won't find one soon.
const LOOKS_IN_VAIN: (f32, f32) = (2.0, 4.0);
/// For how many ticks they leave animals alone once they found no way to any, or calmed down.
const LEAVES_ALONE: u32 = 3 * TICK_RATE as u32;
/// How much worse than an empty cell one with another spider in it is, in steps.
const CROWDED: u32 = 4;
/// How fast someone gets on in webs, of how fast they would, and how fast they sink in them, in blocks per second.
pub(crate) const HELD: f32 = 0.04;
pub(crate) const SAGS: f32 = 0.4;
/// How near to a player one may turn up, in blocks, and how much nearer if it can't be seen.
const TURNS_UP: f32 = 24.0;
const UNSEEN: f32 = 10.0;

/// What one is up to.
#[derive(Clone, Copy, PartialEq, Default, Debug, Serialize, Deserialize)]
pub(crate) enum State {
    /// It crawls about near its home.
    #[default]
    Chilling,
    /// It comes for this one, until either is dead, that one is out of reach of what it feels, nothing has happened for a
    /// while, or it gets into the sun.
    LockedOn(Who),
}

/// How it gets about.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Crawl {
    /// Away from what it holds on to.
    pub up: Vec3,
    /// Where it lives.
    home: Option<IVec3>,
    #[serde(default)]
    state: State,
    /// For how many seconds it hasn't bitten, shot a web, dug on or been hit, and whom it's locked on to wasn't loud.
    #[serde(default)]
    since_action: f32,
    /// The cells that it goes through next.
    way: Vec<IVec3>,
    until_look: f32,
    until_web: f32,
}

impl Default for Crawl {
    fn default() -> Self {
        Self {
            up: Vec3::Y,
            home: None,
            state: State::Chilling,
            since_action: 0.0,
            way: Vec::new(),
            until_look: 0.0,
            until_web: 0.0,
        }
    }
}

impl Crawl {
    pub(crate) fn held(up: Vec3) -> Self {
        Self { up, ..Self::default() }
    }
}

/// From how far off they feel what made a sound, in blocks: mining, fighting and bows. The harder what's mined, the farther.
fn shakes(sound: Sound) -> f32 {
    match sound {
        Sound::Dig(Material::Stone) | Sound::Break(Material::Stone) => TRACKS,
        Sound::Dig(Material::Earth | Material::Grass | Material::Wood)
        | Sound::Break(Material::Earth | Material::Grass | Material::Wood) => 18.0,
        Sound::Dig(Material::Snow | Material::Leaves) | Sound::Break(Material::Snow | Material::Leaves) => 10.0,
        Sound::Strike | Sound::Bite | Sound::Shoot => TRACKS,
        _ => 0.0,
    }
}

/// Whether a hungry one feels what it hunts this far off.
fn feels(distance: f32, moves: bool) -> bool {
    distance < if moves { FEELS_STEPS } else { FEELS_STILL }
}

/// The same if that may be in a web.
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

    /// Whether spiders can get hold of an animal: of what flies, only once it's in a web.
    fn spiders_hold(&self, animal: &Animal) -> bool {
        !animal.kind.flies() || self.is_webbed(&animal.body())
    }

    /// The same for what they hunt.
    pub(crate) fn spiders_get(&self, animal: &Animal) -> bool {
        animal.kind.is_hunted_by(Kind::CaveSpider) && self.spiders_hold(animal)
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

    /// The cells on the way from one to the nearest of others, along what it can hold on to and down from there, or as near as it gets. Also returns how
    /// many cells it looked at.
    fn crawlway(&self, from: IVec3, to: &[IVec3], digs: bool, crowd: &PlaceSet<IVec3>) -> (Vec<IVec3>, usize) {
        let left = |p: IVec3| to.iter().map(|&to| steps(p, to) as u32).min().unwrap_or(0);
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
        (way, came.len())
    }
}

impl Setting {
    /// The same, unless all animals have looked at so much in this tick that it has to wait for the next.
    fn finds_crawlway(&self, from: IVec3, to: &[IVec3], digs: bool, crowd: &PlaceSet<IVec3>) -> Option<Vec<IVec3>> {
        if self.have_looked_enough() {
            return None;
        }
        let (way, looked) = self.world.crawlway(from, to, digs, crowd);
        self.animals.looks.set(self.animals.looks.get() + looked);
        Some(way)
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
    pub fn is_locked_on(&self) -> bool {
        self.crawl.state != State::Chilling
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
    /// What it does in a tick. `prey` is what it could hunt, and `crowd` is where the others are.
    pub(crate) fn tick_spider(
        &mut self,
        spider: &mut Animal,
        players: &[Creature],
        prey: &[Creature],
        crowd: &PlaceSet<IVec3>,
    ) {
        spider.hold_still();
        spider.since_hit += TICK;
        let here = spider.cell();
        if self.world.at(here).is_none() {
            return;
        }
        // Wherever it was first.
        let home = *spider.crawl.home.get_or_insert(here);
        let home = near(home, here);
        let crawl = &mut spider.crawl;
        for left in [&mut spider.until_attack, &mut spider.until_turn, &mut crawl.until_look, &mut crawl.until_web] {
            *left -= TICK;
        }
        crawl.since_action += TICK;
        let hit_by = spider.foe.take().map(|foe| foe.who);
        if hit_by.is_some() {
            crawl.since_action = 0.0;
        }
        // The young stay at home, and are fed there.
        let target = if spider.is_young() { None } else { self.track(spider, hit_by, players, prey, crowd) };
        self.change(spider, target.map_or(State::Chilling, |target| State::LockedOn(target.who)));
        let Some(target) = target else { return self.laze(spider, home) };
        if self.attack_from(spider, &target) {
            spider.stop_at(target.seen_at);
        } else {
            self.come_for(spider, &target, crowd);
        }
    }

    /// Go over to a state, if it isn't in that one.
    fn change(&mut self, spider: &mut Animal, state: State) {
        if state != spider.crawl.state {
            (spider.crawl.state, spider.crawl.way, spider.crawl.until_look) = (state, Vec::new(), 0.0);
            spider.crawl.since_action = 0.0;
            if spider.is_locked_on() {
                self.make_noise(Some(spider.who()), Sound::Hiss, spider.middle());
            }
        }
    }

    /// Whom it's after from now on, if anyone.
    fn track(
        &self,
        spider: &mut Animal,
        hit_by: Option<Who>,
        players: &[Creature],
        prey: &[Creature],
        crowd: &PlaceSet<IVec3>,
    ) -> Option<Creature> {
        let hit_by = hit_by.and_then(|who| self.feels_where(spider, who, players));
        // Whoever hits it comes before whom it's after, and nothing else does.
        if hit_by.is_none()
            && let State::LockedOn(after) = spider.crawl.state
            && let Some(after) = self.feels_where(spider, after, players)
        {
            if !self.calms_down(spider, after.who) {
                return Some(after);
            }
            spider.looked[Aim::Prey as usize] = self.ticks + LEAVES_ALONE;
            return None;
        }
        let loud = self.loudest(spider, players);
        let known = hit_by.or(loud.filter(|who| who.as_player().is_some()));
        // It doesn't wait for animals that it can't get at.
        let near: Vec<_> = self.felt_food(spider, prey).chain(&loud).collect();
        if known.is_none() && near.is_empty() || self.is_in_the_sun(spider) {
            return None;
        }
        known.or_else(|| {
            self.first_in_reach(spider, &near, |c| c.pos, |spider, goals| self.crawls_to(spider, &goals, crowd))
        })
    }

    /// Whether it lets go of whom it's locked on to, though they're still there.
    fn calms_down(&self, spider: &mut Animal, after: Who) -> bool {
        if self.shaking(spider).any(|(_, by)| by == after) {
            spider.crawl.since_action = 0.0;
        }
        spider.crawl.since_action >= CALMS || self.is_in_the_sun(spider)
    }

    /// Whether the sun harms it here, so that it has to get into the dark.
    fn is_in_the_sun(&self, spider: &Animal) -> bool {
        self.is_sunny() && self.scorch(spider) > 0.0
    }

    /// Where it gets to the first of some animals that it can get at, if it can.
    fn crawls_to(&self, spider: &mut Animal, animals: &[Point], crowd: &PlaceSet<IVec3>) -> Option<IVec3> {
        if animals.is_empty() {
            return None;
        }
        let here = spider.cell();
        let to: Vec<_> = animals.iter().map(|at| near(at.floor().as_ivec3(), here)).collect();
        let end = self.finds_crawlway(here, &to, true, crowd)?.last().copied().unwrap_or(here);
        let gets_there = to.iter().any(|&to| steps(end, to) <= 1);
        if !gets_there {
            spider.looked[Aim::Prey as usize] = self.ticks + LEAVES_ALONE;
        }
        gets_there.then_some(end)
    }

    /// Where someone is whom it could be after, if they're near enough: not another spider, nor what flies, unless that's in a
    /// web.
    fn feels_where(&self, spider: &Animal, who: Who, players: &[Creature]) -> Option<Creature> {
        let gets = |a: &Animal| a.kind != Kind::CaveSpider && !a.is_dead() && self.world.spiders_hold(a);
        let someone = match who {
            Who::Player(_) => players.iter().find(|c| c.who == who).copied(),
            Who::Animal(id) => {
                self.entities.animals.iter().find(|a| a.id == id).filter(|a| gets(a)).map(|a| Creature::animal(a))
            }
        };
        someone.filter(|c| c.seen_at.distance(spider.middle()) < TRACKS)
    }

    /// Who made the sounds that shake the rock where it is, and how far off.
    fn shaking(&self, spider: &Animal) -> impl Iterator<Item = (f32, Who)> {
        let from = spider.middle();
        let noises = self.heard_by(spider.who()).map(move |noise| (noise.at.distance(from), noise));
        noises
            .filter(|(far, noise)| *far < noise.carries(shakes(noise.sound)))
            .filter_map(|(far, n)| Some((far, n.by?)))
    }

    /// Who made the nearest of them.
    fn loudest(&self, spider: &Animal, players: &[Creature]) -> Option<Creature> {
        let known = self.shaking(spider).filter_map(|(far, by)| Some((far, self.feels_where(spider, by, players)?)));
        known.min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, who)| who)
    }

    /// What it feels that it would eat, if it's hungry.
    fn felt_food<'a>(&self, spider: &Animal, prey: &'a [Creature]) -> impl Iterator<Item = &'a Creature> {
        let (from, hungry) = (spider.middle(), spider.would_hunt(self.time));
        let feels = move |c: &&Creature| {
            let webbed = self.world.at(c.seen_at.floor().as_ivec3()) == Some(Block::Web);
            feels_prey(from.distance(c.seen_at), c.moves, webbed)
        };
        prey.iter().filter(move |_| hungry).filter(feels)
    }

    /// Get on towards whom it's after, through what's in the way.
    fn come_for(&mut self, spider: &mut Animal, target: &Creature, crowd: &PlaceSet<IVec3>) {
        if spider.crawl.until_look <= 0.0 && !self.have_looked_enough() {
            let mut gets_there = true;
            // Not while it's on its way through something, or it would never get there.
            if !spider.is_digging(self.ticks) {
                let here = spider.cell();
                let to = near(target.pos.floor().as_ivec3(), here);
                spider.crawl.way = self.finds_crawlway(here, &[to], true, crowd).unwrap_or_default();
                gets_there = steps(spider.crawl.way.last().copied().unwrap_or(here), to) <= 1;
            }
            let (least, most) = if gets_there { LOOKS } else { LOOKS_IN_VAIN };
            spider.crawl.until_look = self.animals.random.between(least, most);
        }
        self.crawl_on(spider, RUNS);
    }
}

impl Turn<'_> {
    /// Bite someone, if they're in reach, or shoot a web at them if they're a player. Returns whether it stays where it is to
    /// bite.
    fn attack_from(&mut self, spider: &mut Animal, target: &Creature) -> bool {
        if self.is_in_reach(spider, target.who) {
            if spider.until_attack <= 0.0 {
                (spider.until_attack, spider.crawl.since_action) = (BITES, 0.0);
                self.bite(spider, target.who);
            }
            return true;
        }
        let from = spider.middle();
        let body = target.as_player().and_then(|id| self.entities.me.someone(id)).map(|p| p.body());
        let Some(body) = body else { return false };
        let middle = body.pos + Vec3::Y * 0.5 * body.height;
        let shoots = spider.crawl.until_web <= 0.0 && SHOOTS.contains(&from.distance(middle));
        if shoots && !self.world.is_webbed(&body) && is_clear(&self.world, from, middle) {
            (spider.crawl.until_web, spider.crawl.since_action) = (self.animals.random.between(WEBS.0, WEBS.1), 0.0);
            let by = Biter::of(spider);
            self.entities.bolts.push(Bolt::new(Thrown::Web, from, throw(middle - from), 0.3, (by, 0.0)));
            self.make_noise(Some(spider.who()), Sound::Throw, from);
        }
        false
    }

    /// Crawl about near its home, or just sit there, unless it has to get into the dark, or goes to another cave.
    fn laze(&mut self, spider: &mut Animal, home: IVec3) {
        let may_look = !self.have_looked_enough();
        let looks = (spider.bound.is_some() || self.is_sunny()) && spider.crawl.until_look <= 0.0 && may_look;
        if looks {
            spider.crawl.until_look = self.animals.random.between(LOOKS.0, LOOKS.1);
        }
        let tries = if looks { self.crawls_in_or_out(spider) } else { Vec::new() };
        let here = spider.cell();
        let tries: Vec<_> = tries.into_iter().map(|to| near(to, here)).collect();
        let way = if tries.is_empty() { None } else { self.finds_crawlway(here, &tries, false, &PlaceSet::default()) };
        if let Some(way) = way {
            let end = way.last().copied().unwrap_or(here);
            let to = tries.into_iter().min_by_key(|&to| steps(end, to)).unwrap_or(here);
            spider.crawl.way = way;
            // All the way, and not only up to it.
            if steps(end, to) == 1 {
                spider.crawl.way.push(to);
            }
            // It stays there.
            (spider.crawl.home, spider.until_turn) = (Some(to), RESTS.0);
        }
        if spider.crawl.way.is_empty() && spider.until_turn <= 0.0 && !self.have_looked_enough() {
            let here = spider.cell();
            let is_away = spider.middle().distance(home.as_vec3() + 0.5) > STRAYS;
            let random = &mut self.around.animals.random;
            spider.until_turn = random.between(RESTS.0, RESTS.1);
            spider.crawl.way = if is_away {
                self.finds_crawlway(here, &[home], false, &PlaceSet::default()).unwrap_or_default()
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
        if !spider.is_locked_on() || self.dig_through(spider, blocked) == Dug::Never {
            spider.crawl.way.clear();
        } else {
            spider.crawl.since_action = 0.0;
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
        for loud in
            [Sound::Dig(Material::Stone), Sound::Break(Material::Earth), Sound::Strike, Sound::Bite, Sound::Shoot]
        {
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
            sim.entities.animals[0].food > food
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

    /// A spider at the end of a long tunnel, and animals with ids 1 and up in there, so many blocks from it.
    fn among(far: &[(Kind, f32)]) -> (Sim, Animal) {
        let (mut sim, end) = hollow(1);
        for p in cells_between(end - 1, end + IVec3::new(29, 2, 1)) {
            let is_open = p.x >= end.x && p.z == end.z && (0..2).contains(&(p.y - end.y));
            sim.world.set(p, if is_open { Block::Air } else { Block::Stone });
        }
        let mut spider = put_at(&sim.world, end, Vec3::Y, Life::default());
        (spider.id, spider.food) = (1000, 0.95);
        let mut all = Vec::new();
        for (&(kind, far), id) in far.iter().zip(1..) {
            let mut animal = Animal::at(kind, end.as_vec3() + Vec3::new(0.5 + far, 0.01, 0.5));
            animal.id = id;
            all.push(animal);
        }
        sim.entities.animals = all.into();
        (sim, spider)
    }

    /// A player who's where an animal is.
    fn player_at(animal: &Animal) -> Creature {
        Creature { who: Who::Player(crate::players::PlayerId(99)), kind: None, ..Creature::animal(animal) }
    }

    /// Whom it's after from now on, if it could hunt this.
    fn goes_for(sim: &mut Sim, spider: &mut Animal, prey: &[Creature]) -> Option<u32> {
        sim.animals.looks.set(0);
        let mut turn = sim.turn();
        let hit_by = spider.foe.take().map(|foe| foe.who);
        let target = turn.track(spider, hit_by, &[], prey, &PlaceSet::default());
        turn.change(spider, target.map_or(State::Chilling, |target| State::LockedOn(target.who)));
        target.and_then(|target| target.who.as_animal())
    }

    /// Whom it's after once these bit someone in the last tick.
    fn after(sim: &mut Sim, spider: &mut Animal, loud: &[u32]) -> Option<u32> {
        let noise = |&id: &u32| {
            let by = sim.entities.animals.iter().find(|a| a.id == id).unwrap();
            Noise { by: Some(by.who()), ..Noise::new(Sound::Bite, by.middle(), 1.0) }
        };
        sim.around.heard = loud.iter().map(noise).collect();
        goes_for(sim, spider, &[])
    }

    #[test]
    fn one_locks_on_to_who_is_loud_until_they_get_away_or_die() {
        let (mut sim, mut spider) = among(&[(Kind::Wolf, 6.0), (Kind::Bear, 15.0), (Kind::Wolf, 21.0)]);
        assert_eq!(after(&mut sim, &mut spider, &[]), None);
        assert_eq!(after(&mut sim, &mut spider, &[3]), None, "it's too far off");
        assert!(!spider.is_locked_on());
        assert_eq!(after(&mut sim, &mut spider, &[2]), Some(2));
        assert!(spider.is_locked_on());
        assert_eq!(after(&mut sim, &mut spider, &[]), Some(2), "however quiet it is by then");
        assert_eq!(after(&mut sim, &mut spider, &[1]), Some(2), "whoever else is loud");
        sim.entities.animals[1].pos += Vec3::X * 6.0;
        assert_eq!(after(&mut sim, &mut spider, &[]), None, "it got away");
        assert!(!spider.is_locked_on());
        assert_eq!(after(&mut sim, &mut spider, &[1]), Some(1));
        sim.entities.animals[0].health = 0.0;
        assert_eq!(after(&mut sim, &mut spider, &[]), None, "it's dead");
        sim.entities.animals[0].health = 50.0;
        assert_eq!(after(&mut sim, &mut spider, &[1]), Some(1));
        (sim.entities.animals[0].health, sim.entities.animals[1].pos) = (0.0, sim.entities.animals[0].pos);
        assert_eq!(after(&mut sim, &mut spider, &[2]), Some(2), "it goes for who killed that one at once");
    }

    #[test]
    fn one_goes_for_whoever_hits_it() {
        let (mut sim, mut spider) = among(&[(Kind::Wolf, 6.0), (Kind::Bear, 15.0)]);
        assert_eq!(after(&mut sim, &mut spider, &[1]), Some(1));
        spider.anger_at(Who::Animal(2), spider.pos, 10.0);
        assert_eq!(after(&mut sim, &mut spider, &[1]), Some(2));
        assert_eq!(after(&mut sim, &mut spider, &[1]), Some(2), "and stays after it");
    }

    #[test]
    fn they_do_not_lock_on_to_each_other_or_to_what_flies() {
        let (mut sim, mut spider) = among(&[(Kind::CaveSpider, 3.0), (Kind::Bat, 4.0), (Kind::Wolf, 9.0)]);
        assert_eq!(after(&mut sim, &mut spider, &[1, 2]), None);
        assert_eq!(after(&mut sim, &mut spider, &[1, 2, 3]), Some(3));
    }

    #[test]
    fn they_only_go_for_animals_that_they_get_at() {
        let (mut sim, middle) = hollow(5);
        let (behind, open) = (middle + IVec3::X * 7, middle - IVec3::X * 4);
        sim.world.set(behind, Block::Air);
        let mut all = Vec::new();
        for (kind, id, at) in [(Kind::Beetle, 1, behind), (Kind::Beetle, 2, open)] {
            let mut animal = Animal::at(kind, at.as_vec3() + Vec3::new(0.5, 0.01, 0.5));
            animal.id = id;
            all.push(animal);
        }
        let prey = [0, 1].map(|i| Creature { moves: true, ..Creature::animal(&all[i]) });
        sim.entities.animals = all.into();
        let mut spider = put_at(&sim.world, middle, Vec3::Y, Life::default());
        (spider.id, spider.food) = (1000, 0.4);
        assert_eq!(goes_for(&mut sim, &mut spider, &prey[..1]), None, "it's behind stone");
        assert_eq!(goes_for(&mut sim, &mut spider, &prey), None, "it doesn't look again at once");
        sim.ticks += LEAVES_ALONE;
        assert_eq!(goes_for(&mut sim, &mut spider, &prey), Some(2));
    }

    #[test]
    fn they_calm_down_after_a_while_without_action() {
        let (mut sim, middle) = hollow(5);
        // Behind stone.
        let there = middle + IVec3::X * 7;
        sim.world.set(there, Block::Air);
        let player = player_at(&Animal::at(Kind::Wolf, there.as_vec3() + Vec3::new(0.5, 0.01, 0.5)));
        let mut spider = put_at(&sim.world, middle, Vec3::Y, Life::default());
        spider.id = 1000;
        // For how many seconds it stays locked on, if that one is loud for the first ones.
        let mut lasts = |loud: f32| {
            spider.crawl.state = State::Chilling;
            (0..(60.0 * TICK_RATE) as u32).position(|tick| {
                let seconds = tick as f32 * TICK;
                let noise = Noise::new(Sound::Dig(Material::Stone), player.pos, 1.0);
                let is_loud = seconds <= loud;
                sim.around.heard = is_loud.then_some(Noise { by: Some(player.who), ..noise }).into_iter().collect();
                sim.animals.looks.set(0);
                sim.turn().tick_spider(&mut spider, &[player], &[], &PlaceSet::default());
                !spider.is_locked_on()
            })
        };
        for loud in [0.0, 15.0, 30.0] {
            let seconds = lasts(loud).unwrap() as f32 * TICK;
            assert!((seconds - loud - CALMS).abs() < 0.5, "{seconds}");
        }
    }

    #[test]
    fn a_hungry_one_calms_down_too_before_it_goes_for_the_same_food() {
        let (mut sim, mut spider) = among(&[(Kind::Beetle, 6.0)]);
        spider.food = 0.4;
        let prey = [Creature { moves: true, ..Creature::animal(&sim.entities.animals[0]) }];
        assert_eq!(goes_for(&mut sim, &mut spider, &prey), Some(1));
        spider.crawl.since_action = CALMS;
        for _ in 0..2 {
            assert_eq!(goes_for(&mut sim, &mut spider, &prey), None);
            assert!(!spider.is_locked_on() && sim.animals.looks.get() == 0, "it doesn't look for a way");
        }
        sim.ticks += LEAVES_ALONE;
        assert_eq!(goes_for(&mut sim, &mut spider, &prey), Some(1));
        assert_eq!(goes_for(&mut sim, &mut spider, &prey), Some(1), "and for as long again");
    }

    #[test]
    fn a_nest_does_not_look_for_ways_all_at_once() {
        let (mut sim, middle) = hollow(5);
        for p in cells_between(middle - 12, middle + 12) {
            if sim.world.at(p) == Some(Block::Stone) {
                sim.world.set(p, Block::Dirt);
            }
        }
        // Behind stone.
        let there = middle + IVec3::X * 11;
        cells_between(there - 2, there + 2).for_each(|p| sim.world.set(p, Block::Stone));
        sim.world.set(there, Block::Air);
        let player = player_at(&Animal::at(Kind::Wolf, there.as_vec3() + Vec3::new(0.5, 0.01, 0.5)));
        let nest = (-2..=2).map(|z| {
            let mut spider = put_at(&sim.world, middle + IVec3::Z * z, Vec3::Y, Life::default());
            spider.crawl.state = State::LockedOn(player.who);
            spider
        });
        let mut nest: Vec<_> = nest.collect();
        let mut looked = Vec::new();
        for _ in 0..nest.len() {
            sim.animals.looks.set(0);
            nest.iter_mut().for_each(|spider| sim.turn().tick_spider(spider, &[player], &[], &PlaceSet::default()));
            looked.push(nest.iter().filter(|spider| spider.crawl.until_look > 0.0).count());
        }
        assert_eq!(looked, [1, 2, 3, 4, 5]);
    }

    #[test]
    fn they_let_go_of_whom_they_are_after_in_the_sun() {
        let mut sim = made::sim(1, 1);
        let at = sim.world.prepare(8, 8);
        let player = player_at(&Animal::at(Kind::Wolf, at + Vec3::X * 6.0));
        // On a day without clouds.
        let noon = (15..40).map(|day| (f64::from(day) + 0.5) * crate::DAY);
        let clear = noon.into_iter().find(|&noon| sim.world.weather_at(noon).at(at).sunshine > 0.9).unwrap();
        for (time, stays) in [(clear - 0.5 * crate::DAY, true), (clear, false)] {
            sim.time = time;
            let mut spider = put_at(&sim.world, at.floor().as_ivec3(), Vec3::Y, Life::default());
            spider.crawl.state = State::LockedOn(player.who);
            sim.turn().tick_spider(&mut spider, &[player], &[], &PlaceSet::default());
            assert_eq!(spider.is_locked_on(), stays, "the sun takes {}", sim.scorch(&spider));
        }
    }

    #[test]
    fn they_bite_big_ones_from_their_feet_but_not_through_stone() {
        let (mut sim, middle) = hollow(5);
        let mut moose = Animal::at(Kind::Moose, middle.as_vec3() + Vec3::new(0.5, 0.01, 0.5));
        (moose.id, moose.life) = (1, Life::aged(3.0));
        sim.entities.animals = vec![moose].into();
        let mut spider = put_at(&sim.world, middle + IVec3::X * 2, Vec3::Y, Life::default());
        spider.pos -= Vec3::X * 0.2;
        assert!(sim.turn().is_in_reach(&spider, Who::Animal(1)));
        sim.world.set(middle + IVec3::X, Block::Stone);
        assert!(!sim.turn().is_in_reach(&spider, Who::Animal(1)));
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
        let way = sim.world.crawlway(middle, &[top], false, &none).0;
        assert!(way.last().is_some_and(|p| (*p - top).abs().element_sum() <= 1), "{way:?}");
        assert!(way.iter().all(|&p| sim.world.clings(p)), "{way:?}");
        // All across.
        for p in cells_between(middle + IVec3::new(2, 0, -5), middle + IVec3::new(2, 4, 5)) {
            sim.world.set(p, Block::Planks);
        }
        assert!(sim.world.crawlway(middle, &[top], false, &none).0.iter().all(|p| p.x < middle.x + 2));
        let through = sim.world.crawlway(middle, &[top], true, &none).0;
        assert_eq!(through.iter().filter(|&&p| sim.world.at(p) == Some(Block::Planks)).count(), 1, "{through:?}");
        for p in cells_between(middle + IVec3::new(2, 0, -5), middle + IVec3::new(2, 4, 5)) {
            sim.world.set(p, Block::Stone);
        }
        assert!(sim.world.crawlway(middle, &[top], true, &none).0.iter().all(|p| p.x < middle.x + 2));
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
