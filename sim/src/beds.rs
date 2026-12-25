//! Beds of tame animals, which players make: small ones for geese, and large ones, two blocks long, for deer. A tame
//! animal claims the nearest free one that it gets to, and has it for as long as both are there. By day it goes where it
//! likes. When the sun is down, or when it's too cold outside for it, it comes home and lies down in it, unless it's too
//! hungry to sleep. Until it's late, it still gets up to eat, or for someone who holds out food.
//!
//! Only if there's another that's free near them do they have young, which have that then. Those that may have some look for
//! one ahead of the next step of `ecology`, one after the other, so that no tick takes long however many there are.
//!
//! A goose's bed is also its nest: it lays its eggs there and sits on them, as `nests` and `tame` have it. Without a bed, it
//! makes a nest on the ground.
//!
//! A large bed is known by its first half: the one whose other half is to the east or the south.

use crate::animals::{Animal, Kind, RESTLESS};
use crate::block::WAYS;
use crate::chunk::Chunk;
use crate::ecology::STEP;
use crate::hash::{HashMap, HashSet};
use crate::heading;
use crate::nests::{Egg, Nest};
use crate::paths::{self, Aim, Through};
use crate::places::PlaceSet;
use crate::senses::Creature;
use crate::young::Life;
use crate::{Block, ChunkPos, Point, Sim, TICK_RATE, World};
use glam::{IVec3, Vec3};

/// How far off an animal finds a bed, in blocks.
const FINDS: f32 = 48.0;
/// Ticks between looking for one.
const LOOKS: u32 = TICK_RATE as u32;
/// Ticks between one that may have young and the next looking for a bed for that. `LOOKS` is no multiple of it, or it'd be
/// the same ones that can't look for anything in that tick, as this has used that up.
const LOOKS_FOR_YOUNG: u32 = 7;
/// How fast it walks home, how close to the middle of its bed it lies down, and how close it stays lying, in blocks.
const WALKS: f32 = 2.0;
const LIES: f32 = 0.1;
const STAYS: f32 = 0.3;
/// Through how much snow over its bed it still gets to that, in blocks.
const SNOWED_IN: i32 = 2;

/// Free beds near tame animals that may have young now, each for one.
#[derive(Default)]
pub(crate) struct ForYoung {
    /// By the `tag` of the mother, and by where the nest is that eggs are in.
    mothers: HashMap<u32, IVec3>,
    nests: HashMap<IVec3, Vec<IVec3>>,
}

impl ForYoung {
    pub fn of_mother(&self, mother: &Animal) -> Option<IVec3> {
        self.mothers.get(&mother.tag).copied()
    }

    pub fn in_nest(&self, place: Option<IVec3>) -> impl Iterator<Item = IVec3> {
        place.and_then(|p| self.nests.get(&p)).into_iter().flatten().copied()
    }

    fn all(&self) -> impl Iterator<Item = IVec3> {
        self.mothers.values().chain(self.nests.values().flatten()).copied()
    }
}

/// Who looks for a bed for young.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Seeker {
    /// By its `tag`.
    Mother(u32),
    /// By where it is.
    Nest(IVec3),
}

/// The search for beds for young, which goes on between the steps of `ecology`.
#[derive(Default)]
pub(crate) struct Search {
    found: ForYoung,
    /// Who still looks, before anyone does again.
    queue: Vec<Seeker>,
}

#[cfg(test)]
impl ForYoung {
    pub const fn none() -> Self {
        Self {
            mothers: HashMap::with_hasher(std::hash::BuildHasherDefault::new()),
            nests: HashMap::with_hasher(std::hash::BuildHasherDefault::new()),
        }
    }

    pub fn of(mother: u32, bed: IVec3) -> Self {
        Self { mothers: [(mother, bed)].into_iter().collect(), ..Self::default() }
    }

    pub fn in_nests(nests: impl IntoIterator<Item = (IVec3, Vec<IVec3>)>) -> Self {
        Self { nests: nests.into_iter().collect(), ..Self::default() }
    }
}

impl Kind {
    /// Whether it sleeps in such a bed.
    fn fits_in(self, bed: Block) -> bool {
        match self {
            Kind::Goose => bed.is_small_bed(),
            Kind::Deer => bed.large_bed().is_some(),
            _ => false,
        }
    }

    /// The bed that a tame one needs.
    pub fn needs_bed(self) -> Option<Block> {
        [Block::SmallBed, Block::LargeBed].into_iter().find(|bed| self.fits_in(*bed))
    }
}

impl Block {
    /// Where the other half of a large bed for animals is from this one.
    pub fn large_bed(self) -> Option<IVec3> {
        self.nth(Block::LargeBed, Block::LargeBedWest).map(|i| WAYS[usize::from(i)])
    }

    /// Half of one, whose other half is that way.
    pub fn of_large_bed(to_other: IVec3) -> Self {
        let i = WAYS.iter().position(|&w| w == to_other).expect("it's one of the four ways");
        Block::LargeBed.plus(i as u8)
    }

    /// Whatever is in it.
    pub fn is_small_bed(self) -> bool {
        self.nth(Block::SmallBed, Block::SmallBed4).is_some()
    }

    pub fn is_animal_bed(self) -> bool {
        self.is_small_bed() || self.large_bed().is_some()
    }

    /// Where the other half is of what's half a bed, of players or of animals.
    pub fn to_other_half(self) -> Option<IVec3> {
        self.bed().map(|bed| bed.to_other).or(self.large_bed())
    }

    /// Whether a bed for animals is known by where this is.
    fn is_first_half(self) -> bool {
        self.is_small_bed() || self.large_bed().is_some_and(|to| to.element_sum() > 0)
    }
}

impl Animal {
    /// Whether it's tame and has no bed.
    pub fn wants_bed(&self) -> bool {
        self.life.tame && self.bed.is_none() && !self.is_dead() && self.kind.needs_bed().is_some()
    }

    /// Whether it would have a tame young now, not as an egg, if there's a bed for it. It needs one itself first. Those that
    /// just loaded can't be told apart yet.
    fn may_bear_tame(&self) -> bool {
        self.tag > 0 && self.life.tame && self.bed.is_some() && self.kind.nests().is_none() && self.may_have_young()
    }
}

impl World {
    pub(crate) fn change_animal_bed(&mut self, p: IVec3, before: Block, after: Block) {
        if after.is_first_half() {
            self.animal_beds.insert(p);
        } else if before.is_first_half() {
            self.animal_beds.remove(&p);
        }
    }

    pub(crate) fn find_animal_beds(&mut self, pos: ChunkPos, chunk: &Chunk) {
        let beds = chunk.filled().filter(|(_, block)| block.is_first_half());
        self.animal_beds.extend(beds.map(|(i, _)| Chunk::cell(pos, i)));
    }

    /// Whether there's a bed for such an animal, as far as anyone knows: it may not be loaded.
    fn has_bed_for(&self, kind: Kind, p: IVec3) -> bool {
        let chunk = self.known_chunk(ChunkPos::of_block(p.x, p.z));
        chunk.is_none_or(|c| c.at(p).is_first_half() && kind.fits_in(c.at(p)))
    }

    /// The cells of a bed, and the middle of its floor.
    fn animal_bed(&self, p: IVec3) -> (PlaceSet<IVec3>, Point) {
        let to_other = self.at(p).and_then(Block::large_bed).unwrap_or(IVec3::ZERO);
        let cells = paths::columns([p, p + to_other], 0, SNOWED_IN);
        (cells, paths::center(p) + to_other.as_vec3() / 2.0)
    }
}

impl Sim {
    /// A large bed here, with its other half away from the player, if there's room.
    pub(crate) fn placed_large_bed(&self, p: IVec3) -> Vec<(IVec3, Block)> {
        let way = self.player.way();
        let fits = |p: &IVec3| {
            self.world.at(*p).is_some_and(Block::has_room) && self.world.at(p - IVec3::Y).is_some_and(Block::is_level)
        };
        let halves = [(p, Block::of_large_bed(way)), (p + way, Block::of_large_bed(-way))];
        if halves.iter().all(|(p, _)| fits(p)) { halves.into() } else { Vec::new() }
    }

    /// Tame animals without a bed look for one, and forget those that are gone.
    pub(crate) fn claim_beds(&mut self) {
        let due = |a: &Animal| self.ticks.wrapping_add(a.tag).is_multiple_of(LOOKS) && (a.life.tame || a.bed.is_some());
        let due: Vec<_> = (0..self.animals.all.len()).filter(|&i| due(&self.animals.all[i])).collect();
        for i in due {
            let animal = &self.animals.all[i];
            let bed = if animal.life.tame && !animal.is_dead() {
                let has = |p: &IVec3| self.world.has_bed_for(animal.kind, *p);
                animal.bed.filter(has).or_else(|| self.free_bed(animal, &ForYoung::default()))
            } else {
                None
            };
            self.animals.all[i].bed = bed;
        }
    }

    /// The beds that tame animals have.
    fn had_beds(&self) -> impl Iterator<Item = IVec3> {
        self.animals.living().filter(|a| a.life.tame).filter_map(|a| a.bed)
    }

    /// The nearest bed that fits an animal, that no other has or was `promised`, and that it gets to.
    fn free_bed(&self, animal: &Animal, promised: &ForYoung) -> Option<IVec3> {
        let near = |p: &IVec3| paths::center(*p).distance(animal.pos) < FINDS;
        let fits = |p: &IVec3| near(p) && self.world.has_bed_for(animal.kind, *p);
        let mut beds: Vec<_> = self.world.animal_beds.iter().copied().filter(fits).collect();
        if beds.is_empty() {
            return None;
        }
        let taken: PlaceSet<_> = self.had_beds().chain(promised.all()).collect();
        beds.retain(|p| !taken.contains(p));
        if beds.is_empty() {
            return None;
        }
        let beds: Vec<_> = beds.into_iter().map(|p| (p, self.world.animal_bed(p).0)).collect();
        let cells = beds.iter().flat_map(|(_, cells)| cells.iter().copied()).collect();
        let reached = self.nearest_reached(animal, &cells)?;
        beds.into_iter().find(|(_, cells)| cells.contains(&reached)).map(|(p, _)| p)
    }

    /// Now and then, the next tame animal that would have young in the next step of `ecology`, or the next nest with an egg
    /// that would hatch then, looks for a bed for it. It counts as looking, so this has to be the first in a tick that does.
    pub(crate) fn look_for_young(&mut self) {
        if !self.ticks.is_multiple_of(LOOKS_FOR_YOUNG) {
            return;
        }
        let mut search = std::mem::take(&mut self.animals.beds_for_young);
        if search.queue.is_empty() {
            search.queue = self.seekers(&search.found);
        }
        match search.queue.pop() {
            Some(Seeker::Mother(tag)) => {
                let mother = self.animals.living().find(|a| a.tag == tag && a.may_bear_tame());
                if let Some(bed) = mother.and_then(|a| self.free_bed(a, &search.found)) {
                    search.found.mothers.insert(tag, bed);
                }
            }
            Some(Seeker::Nest(p)) => {
                let mut chick = Animal::at(Kind::Goose, paths::center(p));
                chick.life = Life::born(0, true);
                if let Some(bed) = self.free_bed(&chick, &search.found) {
                    search.found.nests.entry(p).or_default().push(bed);
                }
            }
            None => {}
        }
        self.animals.beds_for_young = search;
    }

    /// Who would have young in the next step of `ecology`, and has no bed for it yet.
    fn seekers(&self, found: &ForYoung) -> Vec<Seeker> {
        let mothers = self.animals.living().filter(|a| a.may_bear_tame() && found.of_mother(a).is_none());
        let lacks_beds = |nest: &Nest| {
            let hatches = |egg: &&Egg| egg.tame && Egg { warmed: egg.warmed + STEP, ..**egg }.hatches(nest.kind);
            nest.eggs.iter().filter(hatches).count() > found.in_nest(nest.place).count()
        };
        let nests = self.animals.ecology.nests.iter().filter(|n| lacks_beds(n)).filter_map(|n| n.place);
        mothers.map(|a| Seeker::Mother(a.tag)).chain(nests.map(Seeker::Nest)).collect()
    }

    /// The beds that were found for young, for a step of `ecology`, but for those that are gone or that others have by now.
    pub(crate) fn take_beds_for_young(&mut self) -> ForYoung {
        let mut found = std::mem::take(&mut self.animals.beds_for_young.found);
        if found.all().next().is_none() {
            return found;
        }
        let had: PlaceSet<_> = self.had_beds().collect();
        let mothers: HashSet<_> = self.animals.living().filter(|a| a.may_bear_tame()).map(|a| a.tag).collect();
        let is_free = |kind: Kind, p: &IVec3| self.world.has_bed_for(kind, *p) && !had.contains(p);
        found.mothers.retain(|tag, bed| mothers.contains(tag) && is_free(Kind::Deer, bed));
        found.nests.values_mut().for_each(|beds| beds.retain(|bed| is_free(Kind::Goose, bed)));
        found
    }

    /// Whether a tame animal that has a bed would be in it now.
    pub(crate) fn is_bedtime(&self, animal: &Animal) -> bool {
        // In harness, it stays with the sled.
        let may = animal.life.tame && animal.bed.is_some() && animal.pull.is_none() && animal.food > RESTLESS;
        may && (self.is_night() || animal.keeps_in || animal.kind.sleeps(self.hour(), animal.habit))
    }

    /// Get to its bed and lie down, if it's time to, and it has one that it gets closer to: how it moves.
    pub(crate) fn come_home(&mut self, animal: &mut Animal, others: &[Creature]) -> Option<Vec3> {
        let bed = animal.bed.filter(|_| self.is_bedtime(animal))?;
        if !animal.kind.sleeps(self.hour(), animal.habit)
            && let Some(wanted) = self.follow_feeder(animal, others).or_else(|| self.eat_fodder(animal))
        {
            animal.asleep = false;
            return Some(wanted);
        }
        let (cells, middle) = self.world.animal_bed(bed);
        if cells.contains(&(animal.pos + Vec3::Y * 0.1).floor().as_ivec3()) {
            let to = (middle - animal.pos).with_y(0.0);
            animal.asleep = to.length() < if animal.asleep { STAYS } else { LIES };
            if !animal.asleep {
                return Some(to.clamp_length_max(0.25) * 4.0);
            }
            // That keeps its eggs warm: see `nests`.
            animal.in_nest = self.world.at(bed).and_then(Block::eggs).is_some_and(|eggs| eggs > 0);
            // Along it, whichever way around is nearer.
            if let Some(along) = self.world.at(bed).and_then(Block::large_bed) {
                let along = along.as_vec3();
                let ahead = heading::ahead(animal.yaw);
                animal.turn_to(if ahead.dot(along) < 0.0 { -along } else { along });
            }
            return Some(Vec3::ZERO);
        }
        match self.finds_way(animal, Aim::Home, (Through::Nothing, true), || cells) {
            Some(true) => {
                animal.asleep = false;
                Some(animal.walk(&self.world, WALKS))
            }
            // It can't tell yet.
            None => Some(Vec3::ZERO),
            Some(false) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DAY;
    use crate::places::same;
    use crate::{Item, made};

    const NOON: f64 = 1.5 * DAY;
    const NIGHT: f64 = 1.98 * DAY;

    /// A floor of stone with nothing on it, and the cell in its middle.
    fn bare(time: f64) -> (Sim, IVec3) {
        let mut sim = made::sim(1, 2);
        sim.world.prepare(0, 0);
        sim.time = time;
        let middle = IVec3::Y * (made::GROUND + 10);
        for (x, z) in (-9..=9).flat_map(|x| (-9..=9).map(move |z| (x, z))) {
            (-2..4).for_each(|y| {
                sim.world.set(middle + IVec3::new(x, y, z), if y < 0 { Block::Stone } else { Block::Air })
            });
        }
        sim.animals.all.clear();
        (sim, middle)
    }

    fn tame(kind: Kind, p: IVec3) -> Animal {
        let mut animal = Animal::at(kind, paths::center(p));
        (animal.life.tame, animal.food) = (true, 0.9);
        animal
    }

    fn put_large(sim: &mut Sim, p: IVec3) {
        sim.world.set(p, Block::LargeBedEast);
        sim.world.set(p + IVec3::X, Block::LargeBedWest);
    }

    /// Which beds they have, after everyone had time to look.
    fn claimed(sim: &mut Sim) -> Vec<Option<IVec3>> {
        for _ in 0..LOOKS {
            sim.ticks += 1;
            sim.animals.looks.set(0);
            sim.claim_beds();
        }
        sim.animals.all.iter().map(|a| a.bed).collect()
    }

    /// The beds for young in the next step, after everyone had time to look.
    fn found(sim: &mut Sim) -> ForYoung {
        for _ in 0..10 * LOOKS_FOR_YOUNG {
            sim.ticks += 1;
            sim.animals.looks.set(0);
            sim.look_for_young();
        }
        sim.take_beds_for_young()
    }

    #[test]
    fn each_claims_the_nearest_free_one_that_fits() {
        let (mut sim, p) = bare(NOON);
        let [near, far, large] = [2, 5, -4].map(|x| p + IVec3::X * x);
        sim.world.set(near, Block::SmallBed);
        put_large(&mut sim, large);
        sim.animals.all = vec![tame(Kind::Goose, p), tame(Kind::Goose, p), tame(Kind::Deer, p)];
        assert_eq!(claimed(&mut sim), [Some(near), None, Some(large)]);
        assert_eq!([0, 1, 2].map(|i| sim.animals.all[i].wants_bed()), [false, true, false]);
        sim.world.set(far, Block::SmallBed);
        assert_eq!(claimed(&mut sim), [Some(near), Some(far), Some(large)]);
        // Its bed is gone, and then there's another.
        sim.world.set(near, Block::Air);
        assert_eq!(claimed(&mut sim)[..2], [None, Some(far)]);
        sim.world.set(p, Block::SmallBed);
        assert_eq!(claimed(&mut sim)[..2], [Some(p), Some(far)]);
        // Nobody who's dead or wild keeps one.
        sim.animals.all[0].life.tame = false;
        sim.animals.all[2].health = 0.0;
        assert_eq!(claimed(&mut sim), [None, Some(far), None]);
    }

    #[test]
    fn wild_ones_claim_none() {
        let (mut sim, p) = bare(NOON);
        sim.world.set(p + IVec3::X, Block::SmallBed);
        sim.animals.all = vec![Animal::at(Kind::Goose, paths::center(p))];
        assert_eq!(claimed(&mut sim), [None]);
    }

    #[test]
    fn none_is_claimed_behind_walls() {
        let (mut sim, p) = bare(NOON);
        let bed = p + IVec3::X * 4;
        sim.world.set(bed, Block::SmallBed);
        for d in (-1..=1).flat_map(|x| (-1..=1).map(move |z| IVec3::new(x, 0, z))).filter(|d| *d != IVec3::ZERO) {
            (0..3).for_each(|y| sim.world.set(bed + d + IVec3::Y * y, Block::Planks));
        }
        sim.animals.all = vec![tame(Kind::Goose, p)];
        assert_eq!(claimed(&mut sim), [None]);
        (0..3).for_each(|y| sim.world.set(bed + IVec3::new(-1, y, 0), Block::Air));
        assert_eq!(claimed(&mut sim), [Some(bed)]);
    }

    #[test]
    fn it_is_bedtime_at_night_and_in_the_cold_but_not_for_the_starving() {
        for (time, cold, food, is_bedtime) in
            [(NOON, false, 0.9, false), (NOON, true, 0.9, true), (NIGHT, false, 0.9, true), (NIGHT, true, 0.1, false)]
        {
            let (sim, p) = bare(time);
            let mut goose = tame(Kind::Goose, p);
            (goose.keeps_in, goose.food, goose.bed) = (cold, food, Some(p));
            assert_eq!(sim.is_bedtime(&goose), is_bedtime, "{time} {cold} {food}");
            goose.pull = Some(1.0);
            assert!(!sim.is_bedtime(&goose), "it's in harness");
        }
    }

    /// A goose asleep in its bed at night, with two eggs under it.
    fn with_eggs() -> (Sim, IVec3) {
        let (mut sim, p) = bare(NIGHT);
        sim.world.set(p, Block::SmallBed);
        let mut goose = tame(Kind::Goose, p);
        (goose.bed, goose.life.id) = (Some(p), 1);
        let nest = Nest::new(Kind::Goose, 1, paths::center(p).xz());
        sim.animals.ecology.nests = vec![Nest { place: Some(p), built: true, eggs: vec![Egg::of(true); 2], ..nest }];
        sim.animals.all = vec![goose];
        sim.ticks = 0;
        sim.tick_nests();
        (sim, p)
    }

    #[test]
    fn a_goose_in_its_bed_keeps_the_eggs_there_warm() {
        let (mut sim, p) = with_eggs();
        assert_eq!(sim.world.at(p), Some(Block::SmallBed2));
        assert_eq!(claimed(&mut sim), [Some(p)], "it's still its bed");
        let mut goose = sim.animals.all[0].clone();
        sim.tick_tame_goose(&mut goose, &[]);
        assert!(goose.asleep && goose.in_nest);
        sim.animals.all = vec![goose];
        sim.ticks = 0;
        sim.tick_nests();
        assert!(sim.animals.ecology.nests[0].is_warm(sim.time));
        // They're taken, and the bed stays.
        assert_eq!(sim.take_eggs(p), (2, 2));
        assert_eq!((sim.world.at(p), claimed(&mut sim)), (Some(Block::SmallBed), vec![Some(p)]));
    }

    #[test]
    fn whoever_gets_a_bed_gets_the_eggs_in_it() {
        let (mut sim, p) = with_eggs();
        sim.animals.all[0].health = 0.0;
        sim.animals.all.push(tame(Kind::Goose, p + IVec3::X * 2));
        assert_eq!(claimed(&mut sim), [None, Some(p)]);
        sim.ticks = 0;
        sim.tick_nests();
        let new = &sim.animals.all[1];
        assert!(new.life.id > 0 && sim.animals.ecology.nests[0].mother == new.life.id);
        assert!(new.nest.is_some_and(|n| same(n, p)));
    }

    #[test]
    fn a_tame_deer_has_a_young_only_if_there_is_another_bed_for_it() {
        let (mut sim, p) = bare(NOON);
        let (its, near) = (p - IVec3::X * 4, p + IVec3::X * 4);
        put_large(&mut sim, its);
        let mut deer = tame(Kind::Deer, p);
        (deer.life.rested, deer.tag) = (100.0, 1);
        let mut other = deer.clone();
        other.tag = 2;
        let free = |sim: &mut Sim| {
            let beds = found(sim);
            sim.animals.all.iter().filter_map(|a| beds.of_mother(a)).collect::<Vec<_>>()
        };
        sim.animals.all = vec![deer];
        assert_eq!(free(&mut sim), [], "it'll have that one itself");
        sim.animals.all[0].bed = Some(its);
        assert_eq!(free(&mut sim), []);
        put_large(&mut sim, near);
        assert_eq!(free(&mut sim), [near]);
        sim.animals.all[0].tag = 0;
        assert_eq!(free(&mut sim), [], "it can't be told from others yet");
        sim.animals.all[0].tag = 1;
        // Not both of them.
        other.bed = Some(p + IVec3::X * 40);
        sim.animals.all.push(other);
        assert_eq!(free(&mut sim), [near]);
        sim.animals.all.iter_mut().for_each(|a| a.life.rested = 0.0);
        assert_eq!(free(&mut sim), [], "they just had some");
    }

    #[test]
    fn only_one_looks_at_a_time_and_each_in_turn() {
        let (mut sim, p) = bare(NOON);
        put_large(&mut sim, p);
        let mut deer = tame(Kind::Deer, p);
        (deer.life.rested, deer.bed) = (100.0, Some(p + IVec3::X * 40));
        sim.animals.all = vec![deer; 5];
        (1..).zip(&mut sim.animals.all).for_each(|(tag, a)| a.tag = tag);
        // One bed is free, but none gets to it.
        for d in (-2..=3).flat_map(|x| (-2..=2).map(move |z| IVec3::new(x, 0, z))) {
            let is_wall = d.x == -2 || d.x == 3 || d.z.abs() == 2;
            (0..4).filter(|_| is_wall).for_each(|y| sim.world.set(p + d + IVec3::Y * y, Block::Planks));
        }
        sim.animals.all.iter_mut().for_each(|a| a.pos = paths::center(p - IVec3::X * 5));
        let mut turns = Vec::new();
        for _ in 0..5 * LOOKS_FOR_YOUNG {
            sim.ticks += 1;
            sim.animals.looks.set(0);
            sim.look_for_young();
            if sim.animals.looks.get() > 0 {
                turns.push((sim.ticks, sim.animals.beds_for_young.queue.len()));
            }
        }
        assert_eq!(turns, [1, 2, 3, 4, 5].map(|i| (i * LOOKS_FOR_YOUNG, 5 - i as usize)));
    }

    #[test]
    fn a_bed_that_was_found_for_a_young_is_not_given_to_it_if_another_has_it_by_then() {
        let (mut sim, p) = bare(NOON);
        put_large(&mut sim, p);
        let mut deer = tame(Kind::Deer, p);
        deer.tag = 1;
        (deer.life.rested, deer.bed) = (100.0, Some(p + IVec3::X * 40));
        let mut other = deer.clone();
        (other.tag, other.bed) = (2, None);
        sim.animals.all = vec![deer, other];
        for other_has in [None, Some(p)] {
            sim.ticks = 0;
            sim.animals.looks.set(0);
            sim.look_for_young();
            assert_eq!(sim.animals.beds_for_young.found.all().collect::<Vec<_>>(), [p]);
            sim.animals.all[1].bed = other_has;
            assert_eq!(sim.take_beds_for_young().all().count(), usize::from(other_has.is_none()));
        }
    }

    #[test]
    fn as_many_eggs_of_a_tame_goose_hatch_as_there_are_beds_for() {
        let (mut sim, p) = with_eggs();
        let hatches = Kind::Goose.species().young.hatches;
        let free = |sim: &mut Sim| found(sim).in_nest(Some(p)).collect::<Vec<_>>();
        let bed = p + IVec3::X * 3;
        sim.world.set(bed, Block::SmallBed);
        assert_eq!(free(&mut sim), [], "they were just laid");
        sim.animals.ecology.nests[0].eggs = vec![Egg { tame: true, ..Egg::warmed(hatches) }; 2];
        assert_eq!(free(&mut sim), [bed]);
    }

    #[test]
    fn eggs_in_a_bed_that_breaks_lie_there_once() {
        let (mut sim, p) = with_eggs();
        sim.world.loosen(p);
        sim.drop_broken();
        let lying = |item| sim.drops.iter().filter(|d| d.item == item).map(|d| d.batch.count).sum::<u32>();
        assert_eq!([Item::Block(Block::SmallBed), Item::Egg].map(lying), [1, 2]);
        // Not in another that's put there at once.
        sim.world.set(p, Block::SmallBed);
        sim.tick_nests();
        assert_eq!(sim.world.at(p), Some(Block::SmallBed));
    }

    #[test]
    fn half_a_large_bed_is_no_bed() {
        let (mut sim, p) = bare(NOON);
        for half in [p, p + IVec3::X] {
            put_large(&mut sim, p);
            sim.world.set(half, Block::Air);
            assert_eq!([p, p + IVec3::X].map(|p| sim.world.at(p)), [Some(Block::Air); 2]);
            assert!(sim.world.animal_beds.is_empty());
        }
        // Nor does one half stay when the floor under the other is gone, and it's only one item.
        put_large(&mut sim, p);
        sim.world.loosen(p + IVec3::X);
        assert_eq!(sim.world.at(p), Some(Block::Air));
        assert_eq!(sim.world.broken.len(), 1);
    }

    #[test]
    fn a_large_bed_is_known_by_one_of_its_halves() {
        for to in WAYS {
            assert_eq!(Block::of_large_bed(to).large_bed(), Some(to));
            assert_eq!(Block::of_large_bed(to).as_carried(), Block::LargeBed);
            assert_ne!(Block::of_large_bed(to).is_first_half(), Block::of_large_bed(-to).is_first_half());
        }
    }
}
