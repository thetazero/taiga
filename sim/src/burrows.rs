//! Burrows: holes that animals dig to sleep in. They cave in now and then, and whoever lives there digs a new
//! one, or a new entrance if someone is still asleep inside.

use crate::animals::{Animal, Kind, Random};
use crate::chunk::ChunkPos;
use crate::digging::Dug;
use crate::ecology::KNOWS_CAVE;
use crate::hash::HashMap;
use crate::paths::{Aim, Through, center};
use crate::places::{Places, same};
use crate::torus::{near, off};
use crate::{Block, DAY, FLAT_SIDES, Point, Sim, Sound, TICK, World, heading};
use glam::{IVec3, Vec3, Vec3Swizzles};
use std::ops::Deref;

/// How far off animals look for a burrow of their kind, in blocks, and how many share one.
const FINDS: f32 = 40.0;
const FAMILY: usize = 5;
/// How far off they dig a new one, how many places they consider, and how long it gets, in blocks.
const NEARBY: f32 = 9.0;
const PLACES: u32 = 24;
const LONGEST: i32 = 7;
/// How much of it has ground above.
const COVERED: i32 = 3;
/// Seconds between looking for a burrow.
const LOOKS: f32 = 60.0;
/// How far up in the snow over its burrow an animal can be, in blocks.
const UP: i32 = 4;
/// How far beside the way through a cave it can be, in blocks.
const BESIDE: f32 = 2.5;
/// How many blocks the heap by the entrance is, besides the dirt around it.
const HEAPS: usize = 2;
/// Ticks between chances that burrows cave in.
const CAVE_IN_TICKS: u32 = 60;
/// How often they do, in a day: those that are lived in, and others; and how much more often in heavy rain.
const CAVES_IN: f32 = 0.12;
const ABANDONED: f32 = 0.5;
const RAIN: f32 = 12.0;
/// How far from the rest of a tunnel it can go on, in blocks: each caves in by itself.
const GOES_ON: i32 = 4;
/// But not with the player this close, in blocks.
const SPARES: f32 = 3.0;

impl Kind {
    /// Those that fit within a block.
    pub(crate) fn burrows(self) -> bool {
        matches!(self, Kind::Hare | Kind::Rat | Kind::Chipmunk)
    }

    /// Whether there are holes that it digs to sleep in.
    pub(crate) fn digs_holes(self) -> bool {
        self.burrows() || self == Kind::Bear
    }

    /// Bears only dig a den for the winter.
    pub(crate) fn sleeps_in_burrow(self, hibernating: bool) -> bool {
        self.burrows() || (self == Kind::Bear && hibernating)
    }

    /// How many blocks high its burrow is.
    fn headroom(self) -> i32 {
        if self == Kind::Bear { 2 } else { 1 }
    }

    /// How many share a burrow.
    fn family(self) -> usize {
        if self == Kind::Bear { 1 } else { FAMILY }
    }
}

impl Block {
    /// Whether it's ground that burrows are dug in. Fields aren't.
    pub(crate) fn is_diggable(self) -> bool {
        use Block::*;
        (self.earth().is_some() && !self.is_tilled()) || matches!(self, BogMoss | Peat | Mud | Clay | Gravel)
    }
}

/// Whether what's dug here goes on from what was dug before, rather than being a tunnel of its own.
fn is_near_dug(dug: &[(IVec3, Block)], p: IVec3) -> bool {
    dug.iter().any(|d| off(d.0, p).abs().max_element() <= GOES_ON)
}

pub struct Burrow {
    pub kind: Kind,
    /// The cells from just outside to where they sleep. Empty if it's only a tunnel.
    pub way: Vec<IVec3>,
    /// What was changed, and what was there: air, for the mound.
    pub dug: Vec<(IVec3, Block)>,
    /// Whether it's a cave, which was there already.
    cave: bool,
    /// How many live in it.
    residents: usize,
}

impl Burrow {
    pub(crate) fn new(kind: Kind, way: Vec<IVec3>) -> Self {
        Self { kind, way, dug: Vec::new(), cave: false, residents: 0 }
    }

    fn note_dug(&mut self, p: IVec3, was: Block) {
        if was.is_diggable() && self.dug.iter().all(|d| !same(d.0, p)) {
            self.dug.push((p, was));
        }
    }

    /// How far along the way something is, if it's in there.
    fn index(&self, world: &World, pos: Point) -> Option<usize> {
        if self.cave {
            // It's wider than the way.
            let to = |w: &IVec3| center(*w) - pos;
            let far = |w: &IVec3| to(w).xz().length();
            let near = self.way.iter().enumerate().filter(|(_, w)| far(w) < BESIDE && to(w).y.abs() < BESIDE);
            return near.min_by(|a, b| far(a.1).total_cmp(&far(b.1))).map(|n| n.0);
        }
        let p = cell(pos);
        self.way.iter().position(|w| same(w.xz(), p.xz()) && over(world, *w).any(|w| w.y == p.y))
    }

    /// The way, as it is from where something is.
    fn way_from(&self, pos: Point) -> Vec<IVec3> {
        let here = cell(pos);
        self.way.iter().map(|&p| near(p, here)).collect()
    }

    /// Where its way starts, which animals know it by.
    fn home(&self) -> Option<IVec3> {
        self.way.first().copied()
    }

    fn is_near(&self, pos: Point, distance: f32) -> bool {
        self.way.first().is_some_and(|w| pos.distance(w.as_vec3()) < distance)
    }
}

/// All burrows, and which of them are where: each animal that digs them asks in every tick.
#[derive(Default)]
pub struct Burrows {
    all: Vec<Burrow>,
    /// Those whose way an animal in a chunk may be in, in the order of `all`.
    by_chunk: HashMap<ChunkPos, Vec<usize>>,
}

impl Deref for Burrows {
    type Target = [Burrow];

    fn deref(&self) -> &[Burrow] {
        &self.all
    }
}

impl Burrows {
    pub(crate) fn push(&mut self, burrow: Burrow) {
        self.note(self.all.len(), &burrow.way);
        self.all.push(burrow);
    }

    fn note(&mut self, i: usize, way: &[IVec3]) {
        // As far beside it as `Burrow::index` looks.
        let beside = BESIDE.ceil() as i32;
        for w in way {
            for (x, z) in [(-beside, -beside), (-beside, beside), (beside, -beside), (beside, beside)] {
                let here = self.by_chunk.entry(ChunkPos::of_block(w.x + x, w.z + z)).or_default();
                if here.last() != Some(&i) {
                    here.push(i);
                }
            }
        }
    }

    /// Those that something here may be in, and which they are.
    fn around(&self, pos: Point) -> impl Iterator<Item = (usize, &Burrow)> {
        let here = self.by_chunk.get(&ChunkPos::containing(pos));
        here.into_iter().flatten().map(|&i| (i, &self.all[i]))
    }

    /// The one whose way starts here.
    fn at(&self, start: IVec3) -> Option<usize> {
        let here = self.by_chunk.get(&ChunkPos::of_block(start.x, start.z))?;
        here.iter().copied().find(|&i| same_home(self.all[i].home(), Some(start)))
    }

    /// What was dug in one.
    pub(crate) fn dug_mut(&mut self, i: usize) -> &mut Vec<(IVec3, Block)> {
        &mut self.all[i].dug
    }

    /// Nobody goes in there anymore. It's still noted where it was, which does no harm: nothing is in an empty way.
    fn give_up(&mut self, i: usize) {
        self.all[i].way.clear();
    }

    fn retain(&mut self, keep: impl FnMut(&Burrow) -> bool) {
        let before = self.all.len();
        self.all.retain(keep);
        if self.all.len() < before {
            self.by_chunk.clear();
            let all = std::mem::take(&mut self.all);
            all.into_iter().for_each(|b| self.push(b));
        }
    }
}

/// What has to be clear to get from one cell of a way to the next, from the top.
fn passage(kind: Kind, from: IVec3, to: IVec3) -> Vec<IVec3> {
    let (high, low) = if from.y > to.y { (from, to) } else { (to, from) };
    // The lower one, up to where the head is in the higher one, and that.
    let column = |p: IVec3, bottom: i32| (bottom..high.y + kind.headroom()).rev().map(move |y| p.with_y(y));
    if to.y > from.y {
        column(low, low.y + 1).chain(column(high, high.y)).collect()
    } else {
        column(to, to.y).collect()
    }
}

/// How many cells of a den's way there are up to where a cub sleeps, in front of its mother.
fn cub_sleeps(length: usize) -> usize {
    length.saturating_sub(2).max(1)
}

fn same_home(a: Option<IVec3>, b: Option<IVec3>) -> bool {
    a.zip(b).is_some_and(|(a, b)| same(a, b))
}

fn cell(pos: Point) -> IVec3 {
    (pos + Vec3::Y * 0.1).floor().as_ivec3()
}

/// The cells of a column where an animal is in a cell of a way, or about to sink into it: that, the one over it, and
/// those up to on top of the snow that lies there. None if the cell is filled in: what stands on that isn't in the way.
fn over(world: &World, w: IVec3) -> impl Iterator<Item = IVec3> {
    // Land that isn't loaded may well be open.
    let is_open = world.at(w).is_none_or(|b| !b.is_solid() || b.is_snow());
    let snow = (1..UP).take_while(|&y| world.snow_at(w + IVec3::Y * y).is_some()).count() as i32;
    let cells = if is_open { 0..snow + 2 } else { 0..0 };
    cells.map(move |y| w + IVec3::Y * y)
}

/// The way an animal has to go to a cell, on level ground.
pub(crate) fn toward(animal: &Animal, p: IVec3) -> Vec3 {
    (center(p) - animal.pos).with_y(0.0)
}

impl World {
    /// Where the ground is in a column, if nothing is on or over it and it can be dug.
    fn open_ground(&self, p: IVec3) -> Option<i32> {
        let y = self.ground(p.x, p.z)?;
        let top = p.with_y(y);
        let on = self.at(top + IVec3::Y)?;
        let roof = |b: Block| b.is_solid() && !b.is_leaves() && !b.is_snow();
        let under_sky = (1..8).all(|dy| !self.at(top + IVec3::Y * dy).is_some_and(roof));
        let open = (!on.is_solid() || on.is_snow()) && !on.is_water() && !on.needs_floor();
        (y > self.level(p.x, p.z) && under_sky && open && self.at(top)?.is_diggable()).then_some(y)
    }

    /// The way that a burrow dug from a column could go.
    fn plan_burrow(&self, kind: Kind, start: IVec3, direction: IVec3) -> Option<Vec<IVec3>> {
        let mut y = self.open_ground(start)? + 1;
        let mut way = vec![start.with_y(y)];
        let mut covered = 0;
        for i in 1..=LONGEST {
            let p = start + direction * i;
            let ground = self.open_ground(p)?;
            if ground >= y + kind.headroom() {
                covered += 1;
            } else {
                y -= 1;
            }
            let p = p.with_y(y);
            let solid = ground >= y && y > self.level(p.x, p.z) && self.at(p - IVec3::Y)?.is_solid();
            let soft = |y: i32| y > ground || self.at(p.with_y(y)).is_some_and(Block::is_diggable);
            // Also over where it goes down.
            if !solid || !(y..=y + kind.headroom()).all(soft) {
                return None;
            }
            way.push(p);
            if covered == COVERED {
                return Some(way);
            }
        }
        None
    }

    /// The shortest of some ways near a point, which tends to go into a slope.
    fn place_for_burrow(&self, kind: Kind, near: Point, random: &mut Random) -> Option<Vec<IVec3>> {
        let ways = (0..PLACES).filter_map(|_| {
            let offset = Vec3::new(random.between(-NEARBY, NEARBY), 0.0, random.between(-NEARBY, NEARBY));
            let direction = FLAT_SIDES[(random.next() * 4.0) as usize % 4];
            self.plan_burrow(kind, (near + offset).floor().as_ivec3(), direction)
        });
        ways.min_by_key(Vec::len)
    }

    /// What goes where around the entrance of a burrow: a mound, and loose dirt around it.
    fn mound(&self, way: &[IVec3]) -> Vec<(IVec3, Block)> {
        let [outside, first, ..] = way[..] else { return Vec::new() };
        let direction = (first - outside).with_y(0);
        let side = IVec3::new(-direction.z, 0, direction.x);
        let free = |p: IVec3, block: Block| {
            self.at(p).is_some_and(|b| match block {
                Block::Mound => b == Block::Air || b.is_snow() || b.is_plant() || b.is_dug_out(),
                // It doesn't lie on snow.
                _ => b == Block::Air || b.is_tall_grass() || b == block,
            })
        };
        let (heap, loose) = (Block::Mound, Block::LooseDirt);
        let around = [side, side - direction, side * 2, -direction, side - direction * 2, side * 2 - direction];
        let mut mound = Vec::new();
        for p in around.map(|to| outside + to) {
            let Some(ground) = self.ground(p.x, p.z) else { continue };
            let p = p.with_y(ground + 1);
            // The heap is level with the entrance, and not in front of it.
            let heaps = mound.iter().filter(|m: &&(IVec3, Block)| m.1 == heap).count();
            let is_heap = heaps < HEAPS && p.y == outside.y && p.xz() != (outside - direction).xz();
            let block = if is_heap { heap } else { loose };
            let level = (outside.y - 1..=outside.y).contains(&p.y);
            if level && free(p, block) && self.at(p - IVec3::Y).is_some_and(Block::is_opaque) {
                mound.push((p, block));
            }
        }
        mound
    }

    /// Remove a block, and what lies or grows on it.
    fn hollow_out(&mut self, p: IVec3) {
        self.set(p, Block::Air);
        self.clear_off(p + IVec3::Y);
        self.loosen(p + IVec3::Y);
    }

    /// Remove the snow, small things and dirt from burrows from here up.
    pub(crate) fn clear_off(&mut self, mut p: IVec3) {
        while let Some(block) = self.at(p).filter(|b| b.is_plant() || b.is_snow() || b.is_dug_out()) {
            self.break_up(p, block);
            self.bury(p, 0);
            self.set(p, Block::Air);
            p.y += 1;
        }
    }

    /// Undo what an animal dug.
    fn fill_in(&mut self, p: IVec3, was: Block) {
        let here = self.at(p).unwrap_or_default();
        if was == Block::Air {
            // Unless it's been taken. Snow around it stays.
            if here.is_dug_out() {
                self.set(p, self.left_without(p));
            }
            return;
        } else if here.can_be_crushed() || here.is_water() || here.is_snow() {
            self.bury(p, 0);
            self.set(p, was);
        } else {
            return;
        }
    }

    /// Cover ground that was filled in with as much snow as there is around it.
    fn snow_over(&mut self, p: IVec3, all: &[(IVec3, Block)]) {
        let Some(ground) = self.ground(p.x, p.z) else { return };
        let top = p.with_y(ground);
        let around =
            FLAT_SIDES.map(|side| p + side).into_iter().filter(|q| all.iter().all(|d| !same(d.0.xz(), q.xz())));
        let around = around.filter_map(|q| Some(self.snow_on(q.with_y(self.ground(q.x, q.z)?))));
        let missing = around.max().unwrap_or(0) - self.snow_on(top);
        if missing > 0 && self.at(top).is_some_and(Block::is_solid) {
            let on_top = (1..8).take_while(|&y| self.snow_at(top + IVec3::Y * y).is_some()).count() as i32;
            self.pile(top + IVec3::Y * on_top, missing);
            self.log_change(top, false);
        }
    }
}

impl Sim {
    /// Take what was dug for a burrow away. What small animals dig for the one they live in goes on the heap outside, and
    /// anything else drops its item.
    fn take_for(&mut self, burrow: usize, p: IVec3) {
        let Burrow { kind, way, .. } = &self.animals.burrows[burrow];
        let ground = self.world.outermost(p).filter(|b| b.is_diggable());
        if ground.is_some() && kind.burrows() && !way.is_empty() {
            return self.dig_for(burrow, p);
        }
        self.dig_out(p);
        if let Some(ground) = ground {
            // However deep the snow is.
            self.world.clear_off(p + IVec3::Y);
            self.animals.burrows.all[burrow].note_dug(p, ground);
        }
    }

    /// Remove a block for a burrow, and heap it up outside if that's what they do.
    fn dig_for(&mut self, burrow: usize, p: IVec3) {
        let Some(block) = self.world.at(p) else { return };
        self.world.hollow_out(p);
        let i = burrow;
        let burrow = &mut self.animals.burrows.all[i];
        burrow.note_dug(p, block);
        if !burrow.kind.burrows() {
            return;
        }
        let holes = burrow.dug.iter().filter(|d| d.1 != Block::Air).count();
        let way = burrow.way.clone();
        // The more was dug, the more lies there.
        for (p, block) in self.world.mound(&way).into_iter().take(holes) {
            let there = self.world.at(p) == Some(block);
            if !there && !(block.is_solid() && self.someone_overlaps(p)) {
                let burrow = &mut self.animals.burrows.all[i];
                // What lay there doesn't end up on top.
                self.world.clear_off(p);
                self.world.set(p, block);
                if burrow.dug.iter().all(|d| !same(d.0, p)) {
                    burrow.dug.push((p, Block::Air));
                }
            }
        }
    }

    /// Dig through a cell, if something is in it.
    fn burrow_through(&mut self, animal: &mut Animal, burrow: usize, p: IVec3) -> Dug {
        let dug = self.dig_and(animal, p, |sim, p| sim.take_for(burrow, p));
        if dug == Dug::NotYet {
            animal.turn_to(toward(animal, p));
        }
        dug
    }

    /// Go on a tunnel through this cell. Returns whether nothing is in the way now.
    pub(crate) fn tunnel(&mut self, animal: &mut Animal, p: IVec3) -> bool {
        let kind = animal.kind;
        let dug = self.dig_and(animal, p, |sim, p| {
            let all = &mut sim.animals.burrows;
            let goes_on = |b: &Burrow| b.way.is_empty() && b.kind == kind && is_near_dug(&b.dug, p);
            let i = all.iter().position(goes_on).unwrap_or_else(|| {
                all.push(Burrow::new(kind, Vec::new()));
                all.len() - 1
            });
            sim.take_for(i, p);
        });
        if dug == Dug::NotYet {
            animal.turn_to(toward(animal, p));
        }
        dug == Dug::Through
    }

    /// A cave for a bear to hibernate in, near a point. Returns where it is.
    fn find_cave(&mut self, pos: Point) -> Option<IVec3> {
        let kind = Kind::Bear;
        let free = |p: IVec3| self.world.at(p).is_some_and(|b| (!b.is_solid() || b.is_snow()) && !b.is_water());
        let way = self.world.land.dens_near(pos.xz(), KNOWS_CAVE).into_iter().find(|way| {
            let taken =
                self.animals.burrows.iter().any(|b| same_home(b.home(), way.first().copied()) && b.residents > 0);
            // Not if the player closed it.
            !taken && way.windows(2).all(|w| passage(kind, w[0], w[1]).into_iter().all(free))
        })?;
        let start = way[0];
        // It may be known from before.
        self.animals.burrows.retain(|b| !same_home(b.home(), Some(start)));
        self.animals.burrows.push(Burrow { cave: true, residents: 1, ..Burrow::new(kind, way) });
        Some(start)
    }

    /// A burrow for an animal here, which must get to it if it's known: one that's there already, or else a new one.
    /// Returns where it is.
    fn find_burrow(&mut self, kind: Kind, pos: Point, caves: bool, who: Option<&Animal>) -> Option<IVec3> {
        if kind == Kind::Bear
            && caves
            && let Some(cave) = self.find_cave(pos)
        {
            return Some(cave);
        }
        let gets_to =
            |start: IVec3| who.is_none_or(|a| a.could_reach(&self.world, &over(&self.world, start).collect()));
        let room = |b: &Burrow| b.kind == kind && !b.cave && b.residents < kind.family() && b.is_near(pos, FINDS);
        let distance = |i: &usize| pos.distance(self.animals.burrows[*i].way[0].as_vec3());
        let mut there: Vec<_> = (0..self.animals.burrows.len()).filter(|i| room(&self.animals.burrows[*i])).collect();
        there.sort_by(|a, b| distance(a).total_cmp(&distance(b)));
        if let Some(i) = there.into_iter().find(|i| gets_to(self.animals.burrows[*i].way[0])) {
            self.animals.burrows.all[i].residents += 1;
            return Some(self.animals.burrows[i].way[0]);
        }
        let animals = &mut self.animals;
        let way = self.world.place_for_burrow(kind, pos, &mut animals.random)?;
        let start = way[0];
        if !who.is_none_or(|a| a.could_reach(&self.world, &over(&self.world, start).collect())) {
            return None;
        }
        animals.burrows.push(Burrow { residents: 1, ..Burrow::new(kind, way) });
        Some(start)
    }

    fn burrow_at(&self, start: IVec3) -> Option<usize> {
        self.animals.burrows.at(start)
    }

    /// The burrow of its kind that an animal is in.
    fn burrow_around(&self, animal: &Animal) -> Option<IVec3> {
        let near = |b: &&Burrow| b.is_near(animal.pos, b.way.len().max(LONGEST as usize) as f32 + 3.0);
        let mut near =
            self.animals.burrows.around(animal.pos).map(|(_, b)| b).filter(near).filter(|b| b.kind == animal.kind);
        near.find(|b| b.index(&self.world, animal.pos).is_some_and(|at| at > 0))?.home()
    }

    /// Find or make a burrow near a point, dug out already. Returns where it is, and the middle of where they sleep.
    pub fn settle(&mut self, kind: Kind, pos: Point) -> Option<(IVec3, Point)> {
        let start = self.find_burrow(kind, pos, true, None)?;
        let i = self.burrow_at(start)?;
        let way = self.animals.burrows[i].way.clone();
        let bed = way.last()?.as_vec3() + Vec3::new(0.5, 0.0, 0.5);
        if self.animals.burrows[i].cave {
            return Some((start, bed.into()));
        }
        // Not if something was built in there.
        let free = |p: IVec3| self.world.at(p).is_some_and(|b| b.is_diggable() || b.is_snow() || b.is_floodable());
        let passages: Vec<_> = way.windows(2).flat_map(|w| passage(kind, w[0], w[1])).collect();
        if !passages.iter().all(|&p| free(p)) {
            return None;
        }
        for p in passages {
            if self.world.at(p) != Some(Block::Air) {
                self.dig_for(i, p);
            }
        }
        Some((start, bed.into()))
    }

    /// What an animal does that wants to sleep: how it moves.
    pub(crate) fn turn_in(&mut self, animal: &mut Animal) -> Vec3 {
        animal.until_home -= TICK;
        let burrows = animal.kind.sleeps_in_burrow(animal.hibernating);
        if !burrows {
            animal.home = None;
        }
        // A cub goes where its mother is.
        if burrows && animal.shares_den() && animal.mother_home.is_some() && !same_home(animal.home, animal.mother_home)
        {
            animal.home = animal.mother_home;
        }
        // It may have been loaded in there.
        if burrows && animal.home.is_none() && animal.asleep {
            animal.home = self.burrow_around(animal);
        }
        let looks = burrows && animal.home.is_none() && animal.until_home <= 0.0;
        if looks && (!animal.asleep || animal.hibernating) {
            animal.until_home = LOOKS;
            animal.home = self.find_burrow(animal.kind, animal.pos, !animal.shuns_caves, Some(animal));
            // That it couldn't get home was about the old one.
            animal.looked[Aim::Home as usize] = 0;
        }
        let Some(home) = animal.home else {
            // Where it is, once it's out of the water.
            if animal.airborne > 0.0 || self.world.at(cell(animal.pos)).is_some_and(Block::is_water) {
                return animal.wander(&self.world, self.ticks, 1.2, &mut self.animals.random);
            }
            animal.asleep = true;
            return Vec3::ZERO;
        };
        let Some(i) = self.burrow_at(home) else {
            // It caved in, and it looks for another right away.
            (animal.home, animal.until_home) = (None, 0.0);
            return Vec3::ZERO;
        };
        let mut way = self.animals.burrows[i].way_from(animal.pos);
        if animal.shares_den() && same_home(animal.home, animal.mother_home) {
            way.truncate(cub_sleeps(way.len()));
        }
        let Some(at) = self.animals.burrows[i].index(&self.world, animal.pos) else {
            animal.asleep = false;
            let goals = || over(&self.world, way[0]).collect();
            if self.finds_way(animal, Aim::Home, (Through::Nothing, true), goals) == Some(false) {
                // It can't get there.
                animal.shuns_caves |= self.animals.burrows[i].cave;
                animal.home = None;
                return Vec3::ZERO;
            }
            return animal.walk(&self.world, 2.0);
        };
        let at = at.min(way.len() - 1);
        let Some(&next) = way.get(at + 1) else {
            // Next to the others.
            let angle = animal.habit * 40.0;
            let apart = if animal.kind.family() > 1 { 0.2 } else { 0.0 };
            let to = toward(animal, way[at]) + Vec3::new(angle.cos(), 0.0, angle.sin()) * apart;
            animal.asleep = animal.asleep || to.length() < 0.1;
            if animal.asleep && animal.kind == Kind::Bear && at > 0 {
                // It's too long to lie any other way than with its head toward the entrance.
                animal.turn_to(toward(animal, way[at - 1]));
            }
            return if animal.asleep { Vec3::ZERO } else { to.clamp_length_max(0.25) * 4.0 };
        };
        animal.asleep = false;
        self.go_through(animal, i, way[at], next, 1.5)
    }

    /// Get out of a burrow, if it's in one: how it moves.
    pub(crate) fn turn_out(&mut self, animal: &mut Animal, speed: f32) -> Option<Vec3> {
        if !animal.kind.digs_holes() {
            return None;
        }
        let near = |b: &Burrow| b.is_near(animal.pos, b.way.len().max(LONGEST as usize) as f32 + 3.0);
        let (i, at) = {
            let mut inside = self.animals.burrows.around(animal.pos).filter(|(_, b)| near(b));
            inside.find_map(|(i, b)| Some((i, b.index(&self.world, animal.pos).filter(|&at| at > 0)?)))?
        };
        let way = self.animals.burrows[i].way_from(animal.pos);
        let (from, to) = (way[at], way[at - 1]);
        // And then on that way, instead of back in.
        let out = (to - from).as_vec3();
        (animal.heading, animal.until_turn) = (heading::yaw(out), 2.0);
        Some(self.go_through(animal, i, from, to, speed))
    }

    fn go_through(&mut self, animal: &mut Animal, burrow: usize, from: IVec3, to: IVec3, speed: f32) -> Vec3 {
        let cave = self.animals.burrows[burrow].cave;
        for p in passage(animal.kind, from, to) {
            // It goes through what snow blew in, and walks over it where it's packed.
            if self.world.is_loose_snow(p) || cave && self.world.snow_at(p).is_some() {
                continue;
            }
            match self.burrow_through(animal, burrow, p) {
                Dug::Through => {}
                Dug::NotYet => return Vec3::ZERO,
                Dug::Never => {
                    // It's given up.
                    self.animals.burrows.give_up(burrow);
                    animal.home = None;
                    return Vec3::ZERO;
                }
            }
        }
        if cave {
            // Around corners, not into them.
            let aside = toward(animal, from).reject_from((to - from).with_y(0).as_vec3());
            if aside.length() > 0.04 {
                return aside.clamp_length_max(0.25) * 6.0;
            }
        }
        // The way is known to be good.
        animal.hops = true;
        animal.level = Some(to.y as f32);
        toward(animal, to).normalize_or_zero() * speed
    }

    pub(crate) fn tick_burrows(&mut self) {
        if !self.ticks.is_multiple_of(CAVE_IN_TICKS) {
            return;
        }
        let animals = &mut self.animals;
        let mut residents: Places<IVec3, usize> = Places::default();
        for home in animals.all.iter().filter(|a| !a.is_dead()).filter_map(|a| a.home) {
            *residents.entry(home).or_default() += 1;
        }
        for burrow in &mut animals.burrows.all {
            burrow.residents = burrow.home().and_then(|home| residents.get(&home).copied()).unwrap_or(0);
        }
        let weather = self.weather();
        let days = f64::from(CAVE_IN_TICKS as f32 * TICK) / DAY;
        for i in 0..self.animals.burrows.len() {
            let burrow = &self.animals.burrows[i];
            let Some(&(p, _)) = burrow.dug.first() else { continue };
            let often = if burrow.residents > 0 { CAVES_IN } else { ABANDONED };
            let chance = often * (1.0 + RAIN * weather.at(p.as_vec3()).rain) * days as f32;
            if self.animals.random.next() < chance {
                self.cave_in(i);
            }
        }
        self.animals.burrows.retain(|b| b.residents > 0 || !b.dug.is_empty());
    }

    /// Let a burrow cave in, but not on anyone. If nobody is in there, that's the end of it.
    pub fn cave_in(&mut self, burrow: usize) {
        let dug = std::mem::take(self.animals.burrows.dug_mut(burrow));
        let middle = |p: IVec3| p.as_vec3() + 0.5;
        let spared = dug.iter().any(|d| self.far_from_players(middle(d.0).into()) < SPARES);
        if spared || dug.iter().any(|d| self.world.at(d.0).is_none()) {
            *self.animals.burrows.dug_mut(burrow) = dug;
            return;
        }
        // Whoever is asleep in it is still there.
        let (kept, filled): (Vec<_>, Vec<_>) = dug.into_iter().partition(|d| self.animals.overlap(d.0));
        for &(p, was) in &filled {
            self.world.fill_in(p, was);
        }
        for &(p, _) in &filled {
            self.world.snow_over(p, &filled);
        }
        if let Some(&(p, _)) = filled.first() {
            self.block_noise(Sound::Break, Block::Dirt, p);
        }
        // In a cave, where they sleep was never dug.
        let is_inside = |a: &Animal| {
            !a.is_dead() && self.animals.burrows[burrow].index(&self.world, a.pos).is_some_and(|at| at > 0)
        };
        if kept.is_empty() && !self.animals.all.iter().any(is_inside) {
            self.animals.burrows.give_up(burrow);
        }
        *self.animals.burrows.dug_mut(burrow) = kept;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::torus::AROUND;

    #[test]
    fn what_was_put_in_a_burrow_is_not_buried() {
        let mut world = crate::made::world(1, 1);
        world.prepare(0, 0);
        let p = IVec3::Y * (crate::made::GROUND + 5);
        let after =
            [Block::Rails, Block::Campfire, Block::OpenGate, Block::Air, Block::Shrub, Block::LooseDirt].map(|block| {
                world.set(p, block);
                world.fill_in(p, Block::Dirt);
                world.at(p).unwrap()
            });
        assert_eq!(after[..3], [Block::Rails, Block::Campfire, Block::OpenGate]);
        assert_eq!(after[3..], [Block::Dirt; 3]);
    }

    /// A gentle slope of dirt, and a hare with a burrow in it.
    fn hare_at_home() -> (Sim, Vec<IVec3>) {
        let mut sim = crate::made::sim(1, 2);
        sim.world.prepare(0, 0);
        let middle = IVec3::Y * (crate::made::GROUND + 1);
        for (x, z) in (-12..=12).flat_map(|x| (-12..=12).map(move |z| (x, z))) {
            for y in -5..12 {
                sim.world.set(middle + IVec3::new(x, y, z), if y < x.max(0) / 2 { Block::Dirt } else { Block::Air });
            }
        }
        // Not so close to the player that it's spared.
        sim.player.pos = (middle + IVec3::new(-12, 0, -12)).as_vec3().into();
        let way = sim.world.plan_burrow(Kind::Hare, middle, IVec3::X).unwrap();
        sim.animals.burrows.push(Burrow { residents: 1, ..Burrow::new(Kind::Hare, way.clone()) });
        for p in way.windows(2).flat_map(|w| passage(Kind::Hare, w[0], w[1])) {
            sim.dig_for(0, p);
        }
        let mut hare = Animal::at(Kind::Hare, center(way[0]));
        hare.home = Some(way[0]);
        sim.animals.all.push(hare);
        (sim, way)
    }

    #[test]
    fn what_stands_on_a_filled_in_burrow_is_not_in_it() {
        let (mut sim, way) = hare_at_home();
        let on_top = center(way[1] + IVec3::Y);
        assert!(sim.world.at(way[1] + IVec3::Y).is_some_and(|b| !b.is_solid()));
        assert_eq!(sim.animals.burrows[0].index(&sim.world, on_top), Some(1), "about to sink in");
        sim.world.set(way[1], Block::Dirt);
        assert_eq!(sim.animals.burrows[0].index(&sim.world, on_top), None);
        assert_eq!(sim.animals.burrows[0].index(&sim.world, center(way[2])), Some(2), "still inside");
    }

    #[test]
    fn what_hops_off_a_ledge_over_the_entrance_is_not_in_it_but_what_is_up_in_the_snow_is() {
        let (mut sim, way) = hare_at_home();
        let up = center(way[0] + IVec3::Y * 2);
        assert_eq!(sim.animals.burrows[0].index(&sim.world, up), None);
        (0..2).for_each(|y| _ = sim.world.set(way[0] + IVec3::Y * y, Block::Snow4));
        assert_eq!(sim.animals.burrows[0].index(&sim.world, up), Some(0));
    }

    #[test]
    fn a_burrow_that_caves_in_is_given_up_unless_someone_is_inside() {
        let (mut sim, way) = hare_at_home();
        let bed = *way.last().unwrap();
        sim.animals.all[0].pos = center(bed);
        sim.cave_in(0);
        assert_eq!(sim.burrow_at(way[0]), Some(0));
        assert!(sim.world.at(way[1]).unwrap().is_solid() && !sim.world.at(bed).unwrap().is_solid());

        let (mut sim, way) = hare_at_home();
        sim.animals.all[0].pos = center(way[0] - IVec3::X * 6);
        sim.cave_in(0);
        assert_eq!(sim.burrow_at(way[0]), None);
        let mut hare = sim.animals.all.remove(0);
        // It had only just found the old one.
        hare.until_home = LOOKS;
        // It forgets the old one, and then looks for a place for another.
        (0..2).for_each(|_| _ = sim.turn_in(&mut hare));
        assert!(hare.home.is_some_and(|home| sim.burrow_at(home).is_some()), "it digs a new one");
    }

    #[test]
    fn a_cave_whose_way_in_caves_in_is_still_the_den_of_who_sleeps_there() {
        let (mut sim, way) = hare_at_home();
        let bed = *way.last().unwrap();
        let den = &mut sim.animals.burrows.all[0];
        den.cave = true;
        den.dug.retain(|d| same(d.0, way[1]));
        sim.animals.all[0].pos = center(bed);
        sim.cave_in(0);
        assert!(sim.world.at(way[1]).unwrap().is_solid());
        assert_eq!(sim.burrow_at(way[0]), Some(0));
    }

    #[test]
    fn a_burrow_with_its_entrance_blocked_is_not_chosen_and_one_out_of_sight_is_not_blocked() {
        let (mut sim, way) = hare_at_home();
        let mut hare = sim.animals.all.remove(0);
        hare.pos = center(way[0] - IVec3::X * 6);
        sim.animals.burrows.all[0].residents = 0;
        assert_eq!(sim.find_burrow(Kind::Hare, hare.pos, false, Some(&hare)), Some(way[0]));
        sim.world.set(way[0], Block::Planks);
        assert_ne!(sim.find_burrow(Kind::Hare, hare.pos, false, Some(&hare)), Some(way[0]));
        // Also when it's the one it was going to.
        hare.home = Some(way[0]);
        for _ in 0..10 {
            sim.turn_in(&mut hare);
            sim.ticks += 1;
        }
        assert!(!hare.asleep && hare.home.is_some_and(|home| !same(home, way[0])), "it goes to another");
        let far = way[0] + IVec3::X * 1000;
        assert!(sim.world.at(far).is_none() && over(&sim.world, far).count() > 0);
    }

    #[test]
    fn an_animal_on_its_filled_in_burrow_gets_back_in() {
        let (mut sim, way) = hare_at_home();
        // As in worlds from before burrows were given up.
        for d in std::mem::take(sim.animals.burrows.dug_mut(0)) {
            sim.world.fill_in(d.0, d.1);
        }
        sim.animals.spawning = false;
        sim.time = 23.5 / 24.0 * DAY;
        sim.animals.all[0].pos = center(way[1] + IVec3::Y);
        let slept = (0..60 * 60).any(|_| {
            sim.tick(&crate::Input::default());
            sim.animals.all[0].asleep
        });
        assert!(slept && same(cell(sim.animals.all[0].pos), *way.last().unwrap()), "{}", sim.animals.all[0].pos);
    }

    #[test]
    fn a_burrow_is_found_from_all_along_its_way_and_from_around_the_world() {
        let way = |x: i32| (0..4).map(|i| IVec3::new(x + i, 60, 5)).collect::<Vec<_>>();
        let mut burrows = Burrows::default();
        // The second one goes on in the next chunk.
        for x in [100, 14, 40] {
            burrows.push(Burrow { residents: 1, ..Burrow::new(Kind::Hare, way(x)) });
        }
        let around = |b: &Burrows, p: IVec3| b.around(center(p)).map(|(i, _)| i).collect::<Vec<_>>();
        for p in way(14).into_iter().chain(way(14 + AROUND)) {
            assert_eq!(around(&burrows, p), [1]);
        }
        assert!(around(&burrows, IVec3::new(70, 60, 5)).is_empty());
        assert_eq!((burrows.at(way(14 + AROUND)[0]), burrows.at(way(14)[1])), (Some(1), None));

        burrows.all[0].residents = 0;
        burrows.retain(|b| b.residents > 0);
        assert_eq!((burrows.at(way(100)[0]), burrows.at(way(14)[0]), burrows.at(way(40)[0])), (None, Some(0), Some(1)));
        burrows.give_up(0);
        assert_eq!(burrows.at(way(14)[0]), None);
    }

    #[test]
    fn tunnels_far_from_each_other_are_not_the_same_one() {
        let dug = [IVec3::new(5, 60, 5), IVec3::new(6, 60, 5)].map(|p| (p, Block::Dirt));
        assert!(is_near_dug(&dug, IVec3::new(7, 60, 5)) && is_near_dug(&dug, IVec3::new(7 + AROUND, 61, 5)));
        assert!(!is_near_dug(&dug, IVec3::new(60, 60, 5)) && !is_near_dug(&[], IVec3::ZERO));
    }
}
