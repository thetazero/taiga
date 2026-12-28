//! Beds of tame animals, which players make: small ones for geese and hares, and large ones, two blocks long, for
//! deer and sheep. A tame animal claims the nearest free one that it gets to, and has it for as long as both are
//! there. By day it goes where it likes. When the sun is down, or when it's too cold outside for it, it comes home
//! and lies down in it, unless it's too hungry to sleep. A hare whose bed is too cold for it sleeps in a burrow, as
//! wild ones do, if it can dig one: see `cold`. Until it's late, it still gets up to eat, or for someone who holds
//! out food.
//!
//! Tame animals only have young if there's another free bed that fits, close to the mother or to the nest: the young has that
//! from then on. `ecology` tells who expects some, and they look for one here, one after the other, so that no tick takes long
//! however many there are.
//!
//! A goose's bed is also its nest: it lays its eggs there and sits on them, as `nests` and `tame` have it. Without a bed, it
//! makes a nest on the ground.
//!
//! A large bed is known by its first half: the one whose other half is to the east or the south.

use crate::animals::{Animal, Animals, Kind, RESTLESS};
use crate::block::WAYS;
use crate::chunk::Chunk;
use crate::ecology::Expected;
use crate::heading;
use crate::paths::{self, Aim, Through};
use crate::places::{PlaceSet, same};
use crate::senses::Creature;
use crate::{Block, ChunkPos, Point, Sim, TICK_RATE, World};
use glam::{IVec3, Vec3};

/// How far off an animal finds a bed, in blocks.
const FINDS: f32 = 48.0;
/// Ticks between looking for one.
const LOOKS: u32 = TICK_RATE as u32;
/// Ticks between one that expects young and the next looking for a bed for it. `LOOKS` is no multiple of it, or it'd always be
/// the same ones that can't look for their own in that tick, as this may use up all the looking there is.
const LOOKS_FOR_YOUNG: u32 = 7;
/// How fast it walks home, how close to the middle of its bed it lies down, and how close it stays lying, in blocks.
const WALKS: f32 = 2.0;
const LIES: f32 = 0.1;
const STAYS: f32 = 0.3;
/// Through how much snow over its bed it still gets to that, in blocks.
const SNOWED_IN: i32 = 2;

impl Kind {
    /// Whether it sleeps in such a bed.
    fn fits_in(self, bed: Block) -> bool {
        match self {
            Kind::Goose => bed.is_small_bed(),
            // Not on the eggs of a goose.
            Kind::Hare => bed == Block::SmallBed,
            Kind::Deer | Kind::Sheep | Kind::Moose => bed.large_bed().is_some(),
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
                animal.bed.filter(has).or_else(|| self.free_bed(animal))
            } else {
                None
            };
            self.animals.all[i].bed = bed;
        }
    }

    /// The nearest bed that fits an animal, that no other has, and that it gets to.
    fn free_bed(&self, animal: &Animal) -> Option<IVec3> {
        let taken = |p: IVec3| self.animals.living().any(|a| a.life.tame && a.bed.is_some_and(|bed| same(bed, p)));
        let near = |p: IVec3| paths::center(p).distance(animal.pos) < FINDS;
        let fits = |p: &IVec3| near(*p) && self.world.has_bed_for(animal.kind, *p) && !taken(*p);
        let beds = self.world.animal_beds.iter().copied().filter(fits);
        let beds: Vec<_> = beds.map(|p| (p, self.world.animal_bed(p).0)).collect();
        if beds.is_empty() {
            return None;
        }
        let cells = beds.iter().flat_map(|(_, cells)| cells.iter().copied()).collect();
        let reached = self.nearest_reached(animal, &cells)?;
        beds.into_iter().find(|(_, cells)| cells.contains(&reached)).map(|(p, _)| p)
    }

    /// Now and then, let the next tame young that's expected be born or hatch, if there's a free bed for it. If not, it's
    /// expected again some other time. It counts as looking, so it has to be the first in a tick that does.
    pub(crate) fn find_bed_for_young(&mut self) {
        // The mother may be one of those aside.
        if !self.ticks.is_multiple_of(LOOKS_FOR_YOUNG) || self.animals.are_aside() {
            return;
        }
        let Some(young) = self.animals.ecology.expected.pop_front() else { return };
        let bed = match young {
            Expected::Of(id) => {
                let mother = self.animals.living().find(|a| a.life.id == id && a.expects_tame());
                mother.and_then(|mother| self.free_bed(mother))
            }
            Expected::In(nest) => {
                let mut chick = Animal::at(Kind::Goose, paths::center(nest));
                chick.life.age = 0.0;
                self.free_bed(&chick)
            }
        };
        let Some(bed) = bed else { return };
        let Animals { all, ecology, .. } = &mut self.animals;
        if let Some(new) = ecology.deliver(all, young, bed) {
            self.bear(&new);
        }
    }

    /// Whether a tame animal that has a bed would be in it now.
    pub(crate) fn is_bedtime(&self, animal: &Animal) -> bool {
        // In harness, it stays with the sled.
        let has_bed = animal.life.tame && animal.bed.is_some() && !animal.shuns_bed;
        let may = has_bed && animal.pull.is_none() && animal.food > RESTLESS;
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
            // It gives up its burrow, and is as easy to find as any that sleeps above ground.
            animal.home = None;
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
    use crate::nests::{Egg, Nest};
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

    /// Let a tame young be expected, and everyone look for a bed for it. Returns the beds that those born since have.
    fn born(sim: &mut Sim, young: Expected) -> Vec<Option<IVec3>> {
        let before = sim.animals.all.len();
        sim.animals.ecology.expected.push_back(young);
        while !sim.animals.ecology.expected.is_empty() {
            sim.ticks += 1;
            sim.animals.looks.set(0);
            sim.find_bed_for_young();
        }
        sim.animals.all[before..].iter().map(|a| a.bed).collect()
    }

    #[test]
    fn a_tame_deer_has_a_young_only_if_there_is_another_bed_for_it() {
        let (mut sim, p) = bare(NOON);
        let (its, near) = (p - IVec3::X * 4, p + IVec3::X * 4);
        put_large(&mut sim, its);
        let mut deer = tame(Kind::Deer, p);
        deer.life.id = 1;
        sim.animals.all = vec![deer];
        assert_eq!(born(&mut sim, Expected::Of(1)), [], "she'll have that one herself");
        sim.animals.all[0].bed = Some(its);
        assert_eq!(born(&mut sim, Expected::Of(1)), []);
        sim.world.set(p + IVec3::Z * 3, Block::SmallBed);
        assert_eq!(born(&mut sim, Expected::Of(1)), [], "it doesn't fit");
        put_large(&mut sim, near);
        assert_eq!(born(&mut sim, Expected::Of(1)), [Some(near)]);
        assert!(sim.animals.all[1].life.tame && sim.animals.all[1].is_young());
        sim.animals.all[0].food = 0.9;
        assert_eq!(born(&mut sim, Expected::Of(1)), [], "the first one has it");
    }

    #[test]
    fn a_tame_hare_has_a_young_if_there_is_another_small_bed_without_eggs() {
        let (mut sim, p) = bare(NOON);
        let [its, near] = [2, 4].map(|x| p + IVec3::X * x);
        sim.world.set(its, Block::SmallBed);
        let mut hare = tame(Kind::Hare, p);
        hare.life.id = 1;
        sim.animals.all = vec![hare];
        assert_eq!(claimed(&mut sim), [Some(its)]);
        assert_eq!(born(&mut sim, Expected::Of(1)), []);
        sim.world.set(near, Block::SmallBed2);
        assert_eq!(born(&mut sim, Expected::Of(1)), [], "a goose laid there");
        sim.world.set(near, Block::SmallBed);
        assert_eq!(born(&mut sim, Expected::Of(1)), [Some(near)]);
    }

    #[test]
    fn a_hare_that_lies_down_in_its_bed_gives_up_its_burrow() {
        let (mut sim, p) = bare(NOON);
        sim.world.set(p, Block::SmallBed);
        let mut hare = tame(Kind::Hare, p);
        (hare.pos, hare.bed, hare.home, hare.keeps_in) = (sim.world.animal_bed(p).1.into(), Some(p), Some(p), true);
        sim.come_home(&mut hare, &[]);
        assert!(hare.asleep);
        assert_eq!(hare.home, None);
    }

    #[test]
    fn no_young_is_born_while_its_mother_may_be_aside() {
        let (mut sim, p) = bare(NOON);
        sim.animals.aside = vec![Animal::at(Kind::Deer, paths::center(p))];
        sim.animals.ecology.expected.push_back(Expected::Of(1));
        sim.ticks = 0;
        sim.find_bed_for_young();
        assert_eq!(sim.animals.ecology.expected.len(), 1);
        sim.animals.aside.clear();
        sim.find_bed_for_young();
        assert!(sim.animals.ecology.expected.is_empty());
    }

    #[test]
    fn a_goose_with_a_bed_or_that_is_wild_again_leaves_eggs_that_only_wait_for_a_bed() {
        let hatches = Kind::Goose.species().young.hatches;
        for (warmed, has_bed, tame, stays) in [
            (0.0, true, true, true),
            (hatches, true, true, false),
            (hatches, false, true, true),
            (hatches, false, false, false),
            (0.0, false, false, true),
        ] {
            let (mut sim, bed) = with_eggs();
            let elsewhere = bed + IVec3::X * 4;
            let nest = &mut sim.animals.ecology.nests[0];
            (nest.place, nest.pos, nest.shown) = (Some(elsewhere), paths::center(elsewhere).xz(), false);
            nest.eggs = vec![Egg { tame: true, ..Egg::warmed(warmed) }; 2];
            (sim.animals.all[0].bed, sim.animals.all[0].life.tame) = (has_bed.then_some(bed), tame);
            // Nor does she take them back.
            for _ in 0..2 {
                sim.ticks = 0;
                sim.tick_nests();
            }
            let nest = &sim.animals.ecology.nests[0];
            assert_eq!((nest.mother == 1, nest.eggs.len()), (stays, 2), "{warmed} {has_bed} {tame}");
            assert_eq!(sim.animals.all[0].nest.is_some(), stays, "{warmed} {has_bed} {tame}");
        }
    }

    #[test]
    fn as_many_eggs_of_a_tame_goose_hatch_as_there_are_beds_for() {
        let (mut sim, p) = with_eggs();
        let beds = [3, 5].map(|x| p + IVec3::X * x);
        beds.into_iter().for_each(|bed| sim.world.set(bed, Block::SmallBed));
        assert_eq!(born(&mut sim, Expected::In(p)), [], "they were just laid");
        let hatches = Kind::Goose.species().young.hatches;
        sim.animals.ecology.nests[0].eggs = vec![Egg { tame: true, ..Egg::warmed(hatches) }; 3];
        assert_eq!(born(&mut sim, Expected::In(p)), beds.map(Some));
        assert_eq!(born(&mut sim, Expected::In(p)), []);
        assert_eq!(sim.animals.ecology.nests[0].eggs.len(), 1, "the other waits");
    }

    #[test]
    fn only_one_looks_for_a_bed_for_its_young_at_a_time() {
        let (mut sim, _) = bare(NOON);
        sim.animals.ecology.expected = (1..=3).map(Expected::Of).collect();
        let left = (1..=3 * LOOKS_FOR_YOUNG).map(|tick| {
            sim.ticks = tick;
            sim.find_bed_for_young();
            sim.animals.ecology.expected.len() as u32
        });
        assert!(left.zip(1..).all(|(left, tick)| left == 3 - tick / LOOKS_FOR_YOUNG));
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
