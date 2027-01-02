//! Splintercats, of American loggers' tall tales. At night, one climbs a tree, and leaps from there head first at another,
//! which bursts where it hits. It hopes for honey in there. It doesn't look first which tree has some, so it mostly just gets
//! a headache, and leaps at whoever comes near it, too.
//!
//! It can't turn once it's in the air, and what it hits is whatever is in its way then. So who steps aside in front of a tree
//! has that one felled for them. After that, it's out cold for a moment. Honey that lies around calms it until the next
//! night.

use crate::animals::{Animal, Kind};
use crate::body::Body;
use crate::climate::is_night;
use crate::damage::{Actor, Harm};
use crate::generate::Tree;
use crate::heading;
use crate::paths::{Aim, Through, beside, center};
use crate::places::PlaceSet;
use crate::senses::{Creature, Who};
use crate::squirrels::Climb;
use crate::{Block, DAY, Item, Point, Setting, Sound, TICK, Turn, World};
use glam::{IVec3, Vec3};

/// Blocks per second, in a leap, up a trunk, and on the way to one.
const LEAPS: f32 = 16.0;
const CLIMBS: f32 = 3.5;
const TROTS: f32 = 3.2;
/// How far it gets in a leap past what it leaps at, and past a trunk that it broke, in blocks: from under the crown, which
/// comes down.
const PAST: f32 = 6.0;
const PAST_TRUNK: f32 = 5.0;
/// For how many seconds it crouches before a leap, and how long before that it no longer follows whom it leaps at.
const CROUCHES: f32 = 1.0;
const COMMITS: f32 = 0.3;
/// How far off it leaps at someone, in blocks.
const REACH: f32 = 12.0;
/// How many seconds it's out cold after it hit something hard, and rests after a leap in which it didn't.
const DAZED: f32 = 4.0;
const RESTS: f32 = 1.5;
/// How many seconds pass until it goes for another tree, and until it looks again if there was none.
const BETWEEN_TREES: (f32, f32) = (15.0, 35.0);
const LOOKS_AGAIN: f32 = 8.0;
/// How far off it looks for a tree to climb, and how far from that the one is that it leaps at, in blocks.
const FINDS: i32 = 14;
const APART: (f32, f32) = (3.5, 9.0);
/// How high it climbs at most, and how high over the lowest log it hits a tree: the lowest that it gets at, in blocks.
const UP: f32 = 8.0;
const HITS: [f32; 3] = [1.5, 3.5, 5.5];
/// How hard it throws those that it hits: along, and up, in blocks per second.
const THROWS: (f32, f32) = (7.0, 4.0);
/// How far off it smells honey, and from how near it eats it, in blocks.
const SMELLS: f32 = 14.0;
const EATS: f32 = 1.3;
/// Over how much food in it it's calm. That's more than they usually have. It takes `CALM_FOR` seconds to get from full to that.
const CALM: f32 = 0.9;
const CALM_FOR: f32 = 0.5 * DAY as f32;

/// What it leaps at.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Mark {
    /// The foot of a tree.
    Tree(IVec3),
    Someone(Who),
}

/// What one is up to, if it's more than walking around.
#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Stunt {
    /// Up a trunk, to leap at the tree that has its foot here.
    Climbs(IVec3),
    /// It's about to leap to a place, in so many seconds.
    Crouches {
        at: Mark,
        to: Point,
        left: f32,
    },
    Leaps(Leap),
    /// It's out cold for so many seconds.
    Dazed(f32),
}

/// A leap goes straight ahead.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Leap {
    way: Vec3,
    /// How many blocks it still goes.
    left: f32,
    /// Whether it hit its head.
    hit: bool,
    /// Whom it has met on the way.
    met: Vec<Who>,
}

impl Leap {
    fn new(from: Point, to: Point) -> Self {
        let way = to - from;
        Self { way: way.normalize_or(Vec3::NEG_Y), left: way.length() + PAST, hit: false, met: Vec::new() }
    }

    /// It broke a trunk.
    fn breaks_through(&mut self) {
        if !self.hit {
            (self.hit, self.left) = (true, self.left.min(PAST_TRUNK));
        }
    }

    /// Something harder than its head stops it.
    fn crashes(&mut self) {
        (self.hit, self.left) = (true, 0.0);
    }
}

/// How much food is in it after a tick: what honey filled it with goes down until it's no longer calm.
fn digests(food: f32) -> f32 {
    if food > CALM { food - (1.0 - CALM) / CALM_FOR * TICK } else { food }
}

/// Whether its head goes through a block.
fn gives_way(block: Block) -> bool {
    block.is_log() || block.is_leaves()
}

impl World {
    /// Whether nothing is in the way of a leap that its head doesn't go through.
    fn is_clear_to_leap(&self, from: Point, to: Point) -> bool {
        let way = to - from;
        let steps = (way.length() * 3.0).ceil().max(1.0);
        let is_free = |i: i32| {
            let p = (from + way * (i as f32 / steps)).floor().as_ivec3();
            self.at(p).is_some_and(|b| !b.is_solid() || gives_way(b))
        };
        (0..=steps as i32).all(is_free)
    }

    /// The trees that it can leap at from one that it climbs.
    fn marks_from(&self, perch: &Tree) -> Vec<IVec3> {
        let foot = perch.foot();
        let far = |t: &Tree| (center(t.foot()) - center(foot)).with_y(0.0).length();
        let mut all = self.trees_around(foot.x, foot.z, APART.1 as i32);
        all.retain(|t| !t.species.is_giant() && (APART.0..APART.1).contains(&far(t)) && self.stands(t));
        all.iter().map(Tree::foot).collect()
    }

    /// Where it hits a tree that it leaps at from here, if it can.
    fn place_to_hit(&self, from: Point, foot: IVec3) -> Option<Point> {
        let places = HITS.map(|up| center(foot) + Vec3::Y * up);
        places
            .into_iter()
            .find(|&to| self.at(to.floor().as_ivec3()).is_some_and(Block::is_log) && self.is_clear_to_leap(from, to))
    }
}

impl Animal {
    fn is_calm(&self) -> bool {
        self.food > CALM
    }

    /// It's up to something, and not idle or asleep.
    fn rouse(&mut self) {
        (self.asleep, self.doing, self.is_idle, self.skipped) = (false, None, false, 0);
    }
}

impl Setting {
    /// The trees around it that it would climb, with another that it can leap at.
    fn perches(&self, cat: &Animal, reach: i32) -> Vec<Tree> {
        let mut all = self.world.climbable(cat.pos, reach);
        all.retain(|t| !self.world.marks_from(t).is_empty());
        all
    }
}

impl Turn<'_> {
    /// `feared` are all that prey fears, players too.
    pub(crate) fn tick_splintercat(&mut self, cat: &mut Animal, feared: &[Creature]) {
        cat.until_attack -= TICK;
        cat.until_fell -= TICK;
        cat.food = digests(cat.food);
        let foe = self.watch_foe(cat, feared);
        let is_out = is_night(self.time) && !cat.is_calm();
        let hunted = cat.hunts;
        let near =
            |c: &Creature| c.pos.distance(cat.pos) < REACH && self.world.is_clear_to_leap(cat.middle(), c.seen_at);
        let annoys = |c: &Creature| is_out && c.as_player().is_some() && cat.tracks(c, hunted);
        let target = foe.filter(near).or_else(|| cat.nearest(feared, |c| annoys(c) && near(c)));
        cat.hunts = target.map(|c| c.who);
        match cat.stunt.take() {
            Some(Stunt::Dazed(left)) => self.lie_dazed(cat, left - TICK),
            Some(Stunt::Leaps(leap)) => self.leap_on(cat, leap),
            Some(Stunt::Crouches { at, to, left }) => self.crouch(cat, (at, to, left - TICK), feared),
            Some(Stunt::Climbs(mark)) => self.climb_to_leap(cat, mark, target),
            None => {
                // It may have been on a trunk as the world was saved.
                (cat.climb, cat.crawl.up) = (None, Vec3::Y);
                if let Some(way) = self.go_to_honey(cat).or_else(|| self.minds(cat, target)) {
                    cat.rouse();
                    cat.step(&self.world, way, cat.hops);
                } else if is_out
                    && cat.until_fell <= 0.0
                    && let Some(way) = self.go_to_climb(cat)
                {
                    cat.rouse();
                    if cat.climb.is_none() {
                        cat.step(&self.world, way, cat.hops);
                    }
                } else {
                    self.tick_prey(cat, &[]);
                }
            }
        }
    }

    /// Get ready to leap at someone, if they're near: how it moves.
    fn minds(&mut self, cat: &mut Animal, target: Option<Creature>) -> Option<Vec3> {
        let target = target?;
        if cat.until_attack <= 0.0 && cat.on_ground {
            self.get_ready(cat, Mark::Someone(target.who), target.seen_at);
        }
        cat.turn_to(target.pos - cat.pos);
        Some(Vec3::ZERO)
    }

    fn get_ready(&mut self, cat: &mut Animal, at: Mark, to: Point) {
        cat.route = None;
        cat.stunt = Some(Stunt::Crouches { at, to, left: CROUCHES });
        self.make_noise(Sound::Growl, cat.middle());
    }

    /// Go to honey that lies around, and eat it: how it moves.
    fn go_to_honey(&mut self, cat: &mut Animal) -> Option<Vec3> {
        if cat.is_calm() || cat.asleep {
            return None;
        }
        let far = |at: Point| at.distance(cat.pos);
        let drops = self.entities.drops.iter().enumerate();
        let honey = drops.filter(|(_, d)| d.item() == Item::Honey && d.is_food() && far(d.pos) < SMELLS);
        let (i, at) = honey.map(|(i, d)| (i, d.pos)).min_by(|a, b| far(a.1).total_cmp(&far(b.1)))?;
        if far(at) < EATS {
            self.lose_drop(i);
            self.make_noise(Sound::Eat, cat.middle());
            (cat.food, cat.foe, cat.route) = (1.0, None, None);
            return Some(Vec3::ZERO);
        }
        let goals = || PlaceSet::from_iter([self.world.cell_under(at)]);
        let finds = self.finds_way(cat, Aim::Meal, (Through::Nothing, false), goals);
        (finds == Some(true)).then(|| cat.walk(&self.world, TROTS))
    }

    /// Go to a tree to leap from, and onto its trunk: how it moves.
    fn go_to_climb(&mut self, cat: &mut Animal) -> Option<Vec3> {
        if cat.on_ground
            && let Some(tree) = self.perches(cat, 1).first()
        {
            let marks = self.world.marks_from(tree);
            let random = &mut self.around.animals.random;
            let mark = marks[(random.next() * marks.len() as f32) as usize % marks.len()];
            let mut climb = Climb::on(&self.around.world, tree, cat.pos, random);
            climb.up = UP.min(climb.logs as f32 - 1.0);
            (cat.climb, cat.route, cat.stunt) = (Some(climb), None, Some(Stunt::Climbs(mark)));
            return Some(Vec3::ZERO);
        }
        let goals = || self.perches(cat, FINDS).iter().flat_map(|t| beside(t.foot())).collect();
        // `cat` can't be borrowed by both.
        let goals: Option<PlaceSet<IVec3>> = cat.looks_again(Aim::Tree, self.ticks).then(goals);
        if self.finds_way(cat, Aim::Tree, (Through::Nothing, false), || goals.unwrap_or_default()) != Some(true) {
            cat.until_fell = LOOKS_AGAIN;
            return None;
        }
        Some(cat.walk(&self.world, TROTS))
    }

    /// Hold on to the trunk, on the side of what it's to leap at. Returns whether it's as high as it gets, or None if it fell.
    fn hold_on(&self, cat: &mut Animal, to: Point, climbs: bool) -> Option<bool> {
        let mut climb = cat.climb.take()?;
        cat.rouse();
        let up = if climbs { climb.up } else { cat.middle().y - climb.foot.y as f32 };
        let side = heading::yaw(to - climb.middle(0.0));
        let is_there = cat.climb_to(&self.world, &mut climb, side, up, CLIMBS);
        if cat.crawl.up == Vec3::Y {
            return None;
        }
        cat.climb = Some(climb);
        Some(is_there)
    }

    fn climb_to_leap(&mut self, cat: &mut Animal, mark: IVec3, target: Option<Creature>) {
        let Some(is_there) = self.hold_on(cat, center(mark), true) else { return };
        if !is_there {
            cat.stunt = Some(Stunt::Climbs(mark));
            return;
        }
        if let Some(target) = target {
            self.get_ready(cat, Mark::Someone(target.who), target.seen_at);
        } else if let Some(to) = self.world.place_to_hit(cat.middle(), mark) {
            self.get_ready(cat, Mark::Tree(mark), to);
        } else {
            cat.jump_off();
            cat.until_fell = LOOKS_AGAIN;
        }
    }

    fn crouch(&mut self, cat: &mut Animal, (at, mut to, left): (Mark, Point, f32), feared: &[Creature]) {
        if let Mark::Someone(who) = at
            && left > COMMITS
            && let Some(seen) = feared.iter().find(|c| c.who == who)
        {
            to = seen.seen_at;
        }
        if cat.climb.is_some() {
            if self.hold_on(cat, to, false).is_none() {
                return;
            }
        } else {
            cat.rouse();
            cat.step(&self.world, Vec3::ZERO, false);
            cat.turn_to(to - cat.pos);
        }
        if left > 0.0 {
            cat.stunt = Some(Stunt::Crouches { at, to, left });
            return;
        }
        if cat.climb.is_some() {
            cat.jump_off();
        }
        self.make_noise(Sound::Yelp, cat.middle());
        cat.stunt = Some(Stunt::Leaps(Leap::new(cat.middle(), to)));
    }

    /// Fly on for a tick, through trunks and branches.
    fn leap_on(&mut self, cat: &mut Animal, mut leap: Leap) {
        cat.rouse();
        cat.hold_still();
        cat.since_hit += TICK;
        (cat.on_ground, cat.airborne) = (false, cat.airborne + TICK);
        cat.leap = Some(cat.leap.unwrap_or(0.0) + TICK);
        let by = leap.way * LEAPS * TICK;
        let ahead = Body { pos: cat.pos + by, ..cat.body() };
        for p in ahead.touched(&self.world.chunks) {
            let Some(block) = self.world.at(p).filter(|b| gives_way(*b)) else { continue };
            if block.is_log() {
                leap.breaks_through();
                self.make_noise(Sound::Strike, cat.middle());
                self.block_noise(Sound::Break, block, p);
            }
            self.break_block(p, block);
        }
        for axis in [1, 0, 2] {
            let free = cat.body().free_distance(&self.world.chunks, axis, by[axis]);
            cat.pos.go(axis, free);
            if free == by[axis] {
                continue;
            }
            if axis == 1 {
                // It slides over the ground.
                leap.way.y = 0.0;
            } else {
                leap.crashes();
                self.make_noise(Sound::Strike, cat.middle());
            }
        }
        cat.velocity = leap.way * LEAPS;
        cat.yaw = heading::yaw(leap.way);
        self.ram(cat, &mut leap);
        leap.left -= by.length();
        if leap.left > 0.0 {
            cat.stunt = Some(Stunt::Leaps(leap));
            return;
        }
        (cat.leap, cat.foe) = (None, cat.foe.filter(|_| !leap.hit));
        cat.velocity *= 0.3;
        cat.until_attack = RESTS;
        if leap.hit {
            let (least, most) = BETWEEN_TREES;
            cat.until_fell = DAZED + self.animals.random.between(least, most);
            (cat.stunt, cat.asleep) = (Some(Stunt::Dazed(DAZED)), true);
        }
    }

    /// Hit whoever it flies into, each once in a leap.
    fn ram(&mut self, cat: &mut Animal, leap: &mut Leap) {
        let body = cat.body();
        let meets = |other: &Body| {
            let (min, max) = other.reaches();
            body.touches(other.pos + min, max - min)
        };
        let animals = self.entities.animals.iter().filter(|a| !a.is_dead() && meets(&a.body()));
        let mut met: Vec<_> = animals.map(|a| Who::Animal(a.id)).collect();
        met.extend(self.entities.me.those_up().filter(|p| p.bodies().any(|b| meets(&b))).map(|p| Who::Player(p.id)));
        for who in met {
            if leap.met.contains(&who) {
                continue;
            }
            leap.met.push(who);
            let hurts = Kind::Splintercat.species().bite.map_or(0.0, |bite| bite.hurts);
            let push = leap.way.with_y(0.0) * THROWS.0 + Vec3::Y * THROWS.1;
            self.hurt(Actor::Animal(&mut *cat), who, Harm::bite(hurts, push));
        }
    }

    fn lie_dazed(&mut self, cat: &mut Animal, left: f32) {
        cat.rouse();
        cat.asleep = left > 0.0;
        cat.step(&self.world, Vec3::ZERO, false);
        if cat.asleep {
            cat.stunt = Some(Stunt::Dazed(left));
        } else {
            self.make_noise(Sound::Growl, cat.middle());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Sim, TICK_RATE, made};

    /// One at midnight on level ground, and the player this far off along x.
    fn beside(far: f32) -> (Sim, IVec3) {
        let mut sim = made::sim(1, 2);
        (sim.animals.spawning, sim.time) = (false, DAY);
        let top = sim.world.prepare(0, 0).floor().as_ivec3();
        for (x, z) in (-6..=18).flat_map(|x| (-6..=6).map(move |z| (x, z))) {
            sim.world.set(top + IVec3::new(x, -1, z), Block::Stone);
            (0..6).for_each(|y| sim.world.set(top + IVec3::new(x, y, z), Block::Air));
        }
        sim.entities.animals = vec![Animal::at(Kind::Splintercat, center(top))].into();
        sim.entities.me.player.pos = center(top) + Vec3::X * far;
        (sim, top)
    }

    fn ticks(sim: &mut Sim, seconds: f32, mut each: impl FnMut(&mut Sim) -> bool) -> bool {
        (0..(seconds * TICK_RATE) as u32).any(|_| {
            sim.ticks += 1;
            sim.entities.animals.iter_mut().for_each(|a| a.previous_pos = a.pos);
            sim.tick_animals();
            each(sim)
        })
    }

    fn is_hurt(sim: &Sim) -> bool {
        sim.entities.me.player.health < 100.0
    }

    fn leaps(sim: &Sim) -> bool {
        matches!(sim.entities.animals[0].stunt, Some(Stunt::Leaps(_)))
    }

    fn is_dazed(sim: &Sim) -> bool {
        matches!(sim.entities.animals[0].stunt, Some(Stunt::Dazed(_)))
    }

    #[test]
    fn honey_calms_it_for_half_a_day() {
        let ticks =
            std::iter::successors(Some(1.0), |food| Some(digests(*food))).take_while(|food| *food > CALM).count();
        assert!((ticks as f32 * TICK / CALM_FOR - 1.0).abs() < 0.1, "{ticks}");
        assert_eq!(digests(0.8), 0.8);
    }

    #[test]
    fn who_steps_aside_has_the_tree_behind_them_felled() {
        for steps_aside in [false, true] {
            let (mut sim, top) = beside(6.0);
            let trunk = top + IVec3::X * 9;
            (0..5).for_each(|y| _ = sim.world.set(trunk + IVec3::Y * y, Block::SpruceLog));
            assert!(ticks(&mut sim, 3.0, |sim| leaps(sim)));
            if steps_aside {
                sim.entities.me.player.pos += Vec3::Z * 2.0;
            }
            assert!(ticks(&mut sim, 2.0, |sim| is_dazed(sim)));
            assert_eq!(is_hurt(&sim), !steps_aside);
            let left = (0..5).filter(|y| sim.world.at(trunk + IVec3::Y * *y) == Some(Block::SpruceLog)).count();
            assert!((2..5).contains(&left), "{left}");
            assert!(sim.entities.animals[0].asleep && !sim.entities.drops.is_empty());
        }
    }

    #[test]
    fn its_head_goes_through_logs_but_not_through_stone() {
        for (wall, gets_through) in [(Block::SpruceLog, true), (Block::Stone, false)] {
            let (mut sim, top) = beside(5.0);
            for (y, z) in (0..4).flat_map(|y| (-6..=6).map(move |z| (y, z))) {
                sim.world.set(top + IVec3::new(2, y, z), wall);
            }
            assert_eq!(ticks(&mut sim, 3.0, |sim| is_dazed(sim)), gets_through, "{wall:?}");
            let stands = (0..4).all(|y| sim.world.at(top + IVec3::new(2, y, 0)) == Some(wall));
            assert_eq!((stands, is_hurt(&sim)), (!gets_through, gets_through), "{wall:?}");
        }
    }

    #[test]
    fn it_runs_its_head_into_a_wall_behind_someone() {
        let (mut sim, top) = beside(5.0);
        for (y, z) in (0..4).flat_map(|y| (-6..=6).map(move |z| (y, z))) {
            sim.world.set(top + IVec3::new(8, y, z), Block::Stone);
        }
        assert!(ticks(&mut sim, 4.0, |sim| is_dazed(sim)));
        assert!(sim.entities.animals[0].pos.distance(sim.entities.me.player.pos) < 4.0);
    }

    #[test]
    fn it_minds_nobody_by_day_or_once_it_had_honey() {
        assert!(ticks(&mut beside(5.0).0, 3.0, |sim| leaps(sim)));
        let (mut sim, _) = beside(5.0);
        sim.time += DAY / 2.0;
        assert!(!ticks(&mut sim, 3.0, |sim| leaps(sim)));
        let (mut sim, top) = beside(5.0);
        let mut honey = crate::Drop::at(crate::Stack::all(Item::Honey, 1).remove(0), center(top + IVec3::X * 3));
        (0..TICK_RATE as u32).for_each(|_| honey.step(&sim.around.world));
        sim.entities.drops.push(honey);
        assert!(!ticks(&mut sim, 6.0, |sim| leaps(sim)));
        assert!(sim.entities.drops.is_empty() && sim.entities.animals[0].is_calm());
    }

    #[test]
    fn it_climbs_a_tree_and_breaks_another() {
        let mut sim = made::sim(1, 3);
        (sim.animals.spawning, sim.time) = (false, DAY);
        made::settle(&mut sim);
        let trees = sim.world.climbable(sim.entities.me.player.pos, 40);
        let tree = trees.iter().find(|t| t.trunk().count() > 6 && !sim.world.marks_from(t).is_empty()).unwrap();
        let marks = sim.world.trees_around(tree.x, tree.z, 30);
        let beside = center(sim.world.cell_under(center(tree.foot() + IVec3::new(1, 2, 1))));
        sim.entities.animals = vec![Animal::at(Kind::Splintercat, beside)].into();
        sim.entities.me.player.pos = beside + Vec3::X * 60.0;
        let mut highest = 0.0f32;
        let breaks = |sim: &mut Sim| {
            highest = highest.max(sim.entities.animals[0].pos.y - beside.y);
            marks.iter().any(|t| !sim.world.stands(t))
        };
        assert!(ticks(&mut sim, 40.0, breaks), "{highest}");
        assert!(highest > 2.5, "{highest}");
        // The tree doesn't come down on it.
        let falls = |sim: &mut Sim| {
            sim.tick_structures();
            sim.entities.animals[0].health < Kind::Splintercat.health()
        };
        assert!(!ticks(&mut sim, 3.0, falls));
        assert!(sim.entities.drops.iter().any(|d| matches!(d.item(), Item::Block(b) if b.is_log())));
    }
}
