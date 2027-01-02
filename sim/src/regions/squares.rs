//! The regions of a world, as they're saved: by the square that they're in, so that a save only writes those that changed.
//! With the numbers, which are in `kept`, that's all there is to know about them. So opening a world reads its regions, and
//! doesn't work out again which there are.
//!
//! Of caves, only the holes that they are is saved here: which are joined is quickly found.
//!
//! How much of each food there can be in a chunk that nobody was in isn't saved with them. It's in the file of the `Survey`.
//! Neither is what can be told from the rest at once, like where birds get to.

use super::changes::chunks_of;
use super::kept::known;
use super::kinds::{FOOD, FOODS, KINDS, Layer};
use super::lie::{self, Fits, Survey};
use super::reading::seen_in;
use super::real::all_likes;
use super::{ALL, CHUNKS, LEFT_OVER, NONE, Region, Regions, SQUARES, chunk, first_of};
use crate::Land;
use crate::hash::HashMap;
use crate::overview::{Progress, share};
use crate::save::{SavedFits, SavedNumbers, SavedPiece, SavedSquare, Squares, from_bytes, to_bytes};
use crate::ways::{MOST, Waters, Ways};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// Whether a save has the same kinds as there are now, in any order.
fn has_all(kinds: &[Option<usize>]) -> bool {
    kinds.len() == KINDS.len() && (0..KINDS.len()).all(|kind| kinds.contains(&Some(kind)))
}

impl Regions {
    /// Those that a save has. It's `None` if it has none, as older ones, or if something about them is wrong, or if it was
    /// cancelled.
    pub(crate) fn opened(
        land: &Land,
        file: &Path,
        progress: &Progress,
        numbers: &SavedNumbers,
        squares: &Squares,
    ) -> Option<Self> {
        // One from before there were caves among them has none.
        if !numbers.mapped || squares.len() != SQUARES || !numbers.regions.iter().any(|region| region.cave) {
            return None;
        }
        let fits = lie::fits(Survey::kept(land, file, progress, |_| ())?).1;
        let mut regions = Self::of_squares(fits, numbers, squares)?;
        regions.set_seed(land.seed());
        regions.pack();
        Some(regions)
    }

    /// The same, where so much of each food fits in chunks that nobody was in. What's in them is as in a new world, but
    /// without animals: that's for `restore`.
    fn of_squares(fits: Fits, numbers: &SavedNumbers, squares: &Squares) -> Option<Self> {
        let all: Vec<_> = squares.iter().collect();
        let read = share(all.len(), &AtomicBool::new(false), |i| from_bytes::<SavedSquare>(all[i].1).ok());
        let read: Option<Vec<_>> = read.expect("nobody cancels it").into_iter().collect();
        let mut world = Self::empty(Ways::all_land(), fits);
        world.all = numbers.regions.iter().map(|_| Region::none(Layer::Land)).collect();
        world.firsts = vec![NONE; world.all.len()];
        world.of_chunk = [(); 2].map(|()| vec![NONE; (CHUNKS * CHUNKS) as usize]);
        let foods = known(&numbers.foods, &*FOODS, |f| f.0);
        let kinds = known(&numbers.kinds, &KINDS, |k| k.saved_as);
        for (&(&square, _), saved) in all.iter().zip(read?) {
            world.add_square(square as usize, &saved, &foods, &kinds)?;
        }
        world.free = (0..).zip(&world.all).filter(|(_, region)| region.size == 0).map(|(id, _)| id).collect();
        // All that they name are there.
        let is_there = |r: &u32| world.all.get(*r as usize).is_some_and(|region| region.size > 0);
        let are_right = world.all.iter().all(|r| r.beside.iter().map(|b| &b.0).chain(&r.waters).all(is_there));
        if !are_right {
            return None;
        }
        (0..SQUARES).for_each(|square| world.find_around_of(square));
        let is_same = |known: &[Option<usize>], count: usize| known.iter().copied().eq((0..count).map(Some));
        if is_same(&foods, FOOD) && has_all(&kinds) && numbers.rules == world.fits.rules {
            if !is_same(&kinds, KINDS.len()) {
                // In another order. Squares go by the one that's saved with the numbers, which is the new one from now on.
                world.unsaved.extend(0..SQUARES as u32);
            }
            for (region, saved) in world.all.iter_mut().zip(&numbers.regions).filter(|(_, saved)| !saved.cave) {
                for (food, full) in region.full.iter_mut().enumerate() {
                    let part = |full: &[f32]| full.get(food).copied().unwrap_or(0.0);
                    *full = part(&saved.full) + part(&saved.loaded_full);
                }
            }
        } else {
            // It was saved by a game that had others, or in which more or less grew. What was learned of chunks was for that,
            // until they're loaded again.
            world.fits.forget();
            world.count_real();
            world.measure_all();
            world.unsaved.extend(0..SQUARES as u32);
        }
        world.add_caves();
        for region in &mut world.all {
            (0..FOOD).for_each(|food| region.has[food] = region.full[food] * LEFT_OVER);
        }
        Some(world)
    }

    /// Those that a save has, in a world with the same land everywhere, as `GOOD_LAND`.
    #[cfg(test)]
    pub(crate) fn on_good_land(numbers: &SavedNumbers, squares: &Squares) -> Option<Self> {
        Self::of_squares(Fits::by(|_| [1.0; FOOD]), numbers, squares)
    }

    /// `None` if it makes no sense.
    fn add_square(
        &mut self,
        square: usize,
        saved: &SavedSquare,
        foods: &[Option<usize>],
        kinds: &[Option<usize>],
    ) -> Option<()> {
        let chunks: Vec<_> = chunks_of(square).take_while(|_| square < SQUARES).collect();
        let chunk_at = |place: u16| chunks.get(usize::from(place)).copied();
        if [saved.ways.len(), saved.land.len(), saved.water.len()] != [chunks.len(); 3] {
            return None;
        }
        chunks.iter().zip(&saved.ways).for_each(|(&i, &bits)| self.ways.set_bits(i, bits));
        for waters in &saved.waters {
            self.ways.set_waters(chunk_at(waters.place)?, Waters::of_saved(waters)?);
        }
        for piece in &saved.regions {
            let region = self.all.get_mut(piece.id as usize).filter(|region| region.size == 0 && piece.size > 0)?;
            *region = Region {
                square,
                size: piece.size,
                beside: piece.beside.clone(),
                waters: piece.waters.clone(),
                ..Region::none(if piece.swims { Layer::Water } else { Layer::Land })
            };
            for (kind, room) in kinds.iter().zip(&piece.room) {
                kind.iter().for_each(|kind| region.room[*kind] = *room);
            }
            self.in_square[square].push(piece.id);
        }
        self.in_square[square].sort_unstable();
        // In which region each spot is, if in any.
        let id = |layer: Layer, region: u16| {
            let Some(at) = region.checked_sub(1) else { return Some(NONE) };
            saved
                .regions
                .get(usize::from(at))
                .filter(|piece| piece.swims == (layer == Layer::Water))
                .map(|piece| piece.id)
        };
        for (n, &i) in chunks.iter().enumerate() {
            for (layer, regions) in [(Layer::Land, &saved.land), (Layer::Water, &saved.water)] {
                let region = id(layer, regions[n])?;
                let is_there =
                    if layer == Layer::Water { self.ways.can_swim(chunk(i)) } else { self.ways.can_walk(chunk(i)) };
                if is_there != (region != NONE) {
                    return None;
                }
                self.put_in(layer, (i, 0), region);
            }
        }
        for &(place, water, region) in &saved.more_waters {
            let (i, region) = (chunk_at(place)?, id(Layer::Water, region)?);
            if region == NONE || water == 0 || water >= self.ways.waters(chunk(i)) {
                return None;
            }
            self.put_in(Layer::Water, (i, water), region);
        }
        // Each water that there is has one.
        for &i in &chunks {
            if (1..self.ways.waters(chunk(i))).any(|water| !self.more_waters.contains_key(&(i, water))) {
                return None;
            }
        }
        for (place, holes) in &saved.holes {
            self.holes.set(chunk(chunk_at(*place)?), holes);
        }
        for saved in &saved.fits {
            let mut fits = [0.0; FOOD];
            let its = saved.foods.iter().filter_map(|&(food, fits)| Some(((*foods.get(usize::from(food))?)?, fits)));
            its.for_each(|(food, fit)| fits[food] = fit);
            self.fits.learn(chunk_at(saved.place)?, fits);
        }
        Some(())
    }

    fn put_in(&mut self, layer: Layer, (i, water): super::Spot, region: u32) {
        if water == 0 {
            self.of_chunk[layer as usize][i] = region;
        } else {
            self.more_waters.insert((i, water), region);
        }
        if let Some(first) = self.firsts.get_mut(region as usize) {
            *first = (*first).min(first_of(i, water));
        }
    }

    /// How much of each food there can be in each region, if none of it is loaded.
    fn measure_all(&mut self) {
        for i in 0..(CHUNKS * CHUNKS) as usize {
            for region in self.all_in(i) {
                let grows = self.grows_in(region, i);
                self.all[region].full.iter_mut().zip(grows).for_each(|(full, more)| *full += more);
            }
        }
    }

    fn saved_square(&self, square: usize) -> SavedSquare {
        let ids = &self.in_square[square];
        let names: HashMap<u32, u16> = ids.iter().copied().zip(1..).collect();
        let name = |region: u32| names.get(&region).copied().unwrap_or(0);
        let mut rooms: HashMap<u32, [f32; KINDS.len()]> = HashMap::default();
        let mut saved = SavedSquare::default();
        for (place, i) in (0..).zip(chunks_of(square)) {
            saved.ways.push(self.ways.bits(i));
            saved.waters.extend(self.ways.known_waters(i).map(|waters| waters.saved(place)));
            saved.land.push(name(self.of_chunk[0][i]));
            saved.water.push(name(self.of_chunk[1][i]));
            let more =
                (1..MOST as u8).map_while(|water| Some((place, water, name(*self.more_waters.get(&(i, water))?))));
            saved.more_waters.extend(more);
            if !self.holes.of(i).is_empty() {
                saved.holes.push((place, self.holes.of(i).to_vec()));
            }
            if let Some(fits) = self.fits.known(i) {
                saved.fits.push(SavedFits {
                    place,
                    foods: seen_in(Layer::Land).map(|food| (food as u8, fits[food])).collect(),
                });
            }
            // As if it were unloaded.
            if self.real.contains(&i) {
                let likes = all_likes(&self.fits_at(i));
                for region in self.all_in(i).into_iter().filter(|r| self.all[*r].layer != Layer::Caves) {
                    let room = rooms.entry(region as u32).or_insert([0.0; KINDS.len()]);
                    room.iter_mut().zip(likes).for_each(|(room, likes)| *room += likes);
                }
            }
        }
        saved.regions.extend(ids.iter().map(|&id| {
            let region = &self.all[id as usize];
            let real = rooms.get(&id).copied().unwrap_or([0.0; KINDS.len()]);
            let room = (0..KINDS.len()).map(|k| if region.suits(k) { region.room[k] + real[k] } else { 0.0 });
            SavedPiece {
                id,
                swims: region.layer == Layer::Water,
                size: region.size,
                beside: region.beside.clone(),
                waters: region.waters.clone(),
                room: room.collect(),
            }
        }));
        saved
    }

    fn packed_square(&self, square: u32) -> (u32, Arc<[u8]>) {
        let bytes = to_bytes(&self.saved_square(square as usize)).expect("it has nothing that can't be written");
        (square, bytes.into())
    }

    /// Write out those that changed, for the next save: after all of them were set up that takes a while.
    pub(super) fn pack(&mut self) {
        let changed: Vec<_> = self.unsaved.drain().collect();
        let packed = share(changed.len(), &AtomicBool::new(false), |i| self.packed_square(changed[i]));
        self.packed.extend(packed.expect("nobody cancels it"));
    }

    /// The squares that changed since they were last taken.
    pub(crate) fn changed_squares(&self) -> Squares {
        let mut all = self.packed.clone();
        all.extend(self.unsaved.iter().map(|&square| self.packed_square(square)));
        all
    }

    /// The same, once they're about to be saved.
    pub(crate) fn take_changed(&mut self) -> Squares {
        let all = self.changed_squares();
        self.unsaved.clear();
        self.packed.clear();
        all
    }
}

const _: () = assert!(ALL <= u8::MAX as usize && (super::SIDE * super::SIDE) as usize * MOST < u16::MAX as usize);

#[cfg(test)]
mod tests {
    use super::super::index;
    use super::super::kinds::{Food, HARE, PERCH};
    use super::super::most;
    use super::*;
    use crate::chunk::ChunkPos;
    use crate::ways::tests::{lake, river};
    use std::sync::LazyLock;

    fn pos(x: i32, z: i32) -> ChunkPos {
        ChunkPos { x, z }
    }

    fn fits() -> Fits {
        Fits::by(|_| [1.0; FOOD])
    }

    /// A river with two lakes, of which some is loaded, and what lives there.
    fn world() -> Regions {
        static WORLD: LazyLock<Regions> = LazyLock::new(make_world);
        WORLD.clone()
    }

    fn make_world() -> Regions {
        let mut ways = Ways::all_land();
        (2..30).for_each(|x| ways.see(pos(x, 5), &river(None)));
        (0..4).for_each(|z| ways.see(pos(2, z), &lake(0)));
        let mut world = Regions::of(ways, fits());
        world.at(pos(10, 5), true).unwrap().set_count(PERCH, 100.0);
        world.at(pos(10, 5), false).unwrap().set_count(HARE, 300.0);
        for x in 0..8 {
            world.load(pos(x, 5), |_| false);
            let foods = |share: f32| std::array::from_fn(|food| most(food) * share);
            world.read_chunk(pos(x, 5), foods(0.5), || foods(2.0));
        }
        world.sum_up();
        world
    }

    fn again(world: &Regions, squares: &Squares) -> Option<Regions> {
        let numbers = world.saved();
        let mut again = Regions::of_squares(fits(), &numbers, squares)?;
        again.restore(&numbers);
        Some(again)
    }

    #[test]
    fn what_was_learned_of_land_is_kept_if_the_kinds_are_in_another_order() {
        let mut world = world();
        let squares = world.take_changed();
        let mut numbers = world.saved();
        numbers.kinds.reverse();
        numbers.regions.iter_mut().for_each(|region| region.animals.reverse());
        let reversed = squares.iter().map(|(&square, bytes)| {
            let mut saved: SavedSquare = from_bytes(bytes).unwrap();
            saved.regions.iter_mut().for_each(|piece| piece.room.reverse());
            (square, to_bytes(&saved).unwrap().into())
        });
        let mut opened = Regions::of_squares(fits(), &numbers, &reversed.collect()).unwrap();
        opened.restore(&numbers);
        let mut same = again(&world, &squares).unwrap();
        assert!((0..8).any(|x| same.fits.known(index(x, 5)).is_some()));
        for x in 0..8 {
            let i = index(x, 5);
            assert_eq!(opened.fits.known(i), same.fits.known(i));
        }
        for (a, b) in opened.all.iter().zip(&same.all) {
            assert!(a.full == b.full && a.room == b.room && a.has == b.has);
        }
        assert_eq!(
            (opened.take_changed().len(), same.take_changed().len()),
            (SQUARES, 0),
            "all are in the new order then"
        );
    }

    #[test]
    fn a_dam_in_a_saved_world_only_writes_what_changed_and_nothing_is_made_up() {
        let mut world = world();
        let mut squares = world.take_changed();
        assert_eq!(squares.len(), SQUARES);
        // Someone builds a dam where it's loaded, and one where it isn't.
        [5, 15].iter().for_each(|&x| _ = world.see(pos(x, 5), &river(Some(7))));
        let changed = world.take_changed();
        assert!((1..5).contains(&changed.len()), "{}", changed.len());
        squares.extend(changed);

        let again = again(&world, &squares).unwrap();
        assert_eq!(again.of_chunk, world.of_chunk);
        assert_eq!(
            (&again.firsts, &again.in_square, &again.more_waters),
            (&world.firsts, &world.in_square, &world.more_waters)
        );
        assert!(again.ways.differ(&world.ways).next().is_none());
        for (n, (a, b)) in again.all.iter().zip(&world.all).enumerate() {
            assert_eq!((a.square, a.layer, a.size, a.real), (b.square, b.layer, b.size, b.real));
            assert_eq!((&a.beside, &a.around, &a.waters), (&b.beside, &b.around, &b.waters));
            let near = |a: f32, b: f32| (a - b).abs() <= b.abs().max(1.0) * 1e-3;
            let same = a.room.iter().zip(b.room).all(|(a, b)| near(*a, b));
            assert!(same && (0..KINDS.len()).all(|k| near(a.count(k), b.count(k))), "{n}");
            assert!(a.full.iter().zip(b.full).chain(a.has.iter().zip(b.has)).all(|(a, b)| near(*a, b)), "{n}");
        }
        assert!((again.count(PERCH) - 100.0).abs() < 0.01 && (again.count(HARE) - 300.0).abs() < 0.01);
        let waters: std::collections::BTreeSet<_> = [4, 6, 10, 18].map(|x| again.of_chunk[1][index(x, 5)]).into();
        assert_eq!(waters.len(), 3);
        // That only had to be read.
        assert!(again.changed_squares().is_empty());
    }

    #[test]
    fn where_more_or_less_grows_now_it_is_measured_again() {
        let mut world = world();
        let squares = world.take_changed();
        let mut numbers = world.saved();
        let again = |numbers: &SavedNumbers| Regions::of_squares(Fits::by(|_| [0.5; FOOD]), numbers, &squares).unwrap();
        let grass = Food::Grass as usize;
        let full = |new: &Regions| new.all[new.region_of(Layer::Land, (index(30, 30), 0)).unwrap()].full[grass];
        let before = full(&again(&numbers));
        numbers.rules = 1;
        let new = again(&numbers);
        assert!((full(&new) / before - 0.5).abs() < 1e-3);
        assert_eq!(new.unsaved.len(), SQUARES);
        // Nor does it go by what was learned where someone was.
        assert!((0..8).all(|x| new.fits_at(index(x, 5)) == [0.5; FOOD]));
    }

    #[test]
    fn water_that_does_not_get_to_the_next_square_still_does_not_after_reopening() {
        // It's guessed that a river goes on from one square into the next, but there it turns out not to.
        let mut ways = Ways::all_land();
        [18, 19, 20, 21].iter().for_each(|&x| ways.set(pos(x, 5), true, true));
        let mut world = Regions::on_good_land_with(ways, fits());
        let mut squares = world.take_changed();
        world.load(pos(20, 5), |_| false);
        world.see(pos(20, 5), &river(Some(0)));
        squares.extend(world.take_changed());
        world.unload(pos(20, 5), []);
        world.see(pos(20, 5), &river(Some(0)));
        squares.extend(world.take_changed());
        let again = again(&world, &squares).unwrap();
        assert!(again.ways.differ(&world.ways).next().is_none());
        assert_eq!(again.ways.swims_to(pos(19, 5), 0, 0), 0);
    }

    #[test]
    fn a_world_of_a_game_with_other_foods_is_measured_again() {
        let mut world = world();
        let squares = world.take_changed();
        let mut numbers = world.saved();
        let nuts = Food::Nuts as usize;
        numbers.foods[nuts] = "something else".into();
        let new = Regions::of_squares(fits(), &numbers, &squares).unwrap();
        let region = new.region_of(Layer::Land, (index(10, 8), 0)).unwrap();
        let expected = world.whole(region).full[nuts];
        assert!(expected > 0.0 && (new.all[region].full[nuts] / expected - 1.0).abs() < 1e-3);
        assert_eq!(new.unsaved.len(), SQUARES);
    }

    #[test]
    fn squares_that_make_no_sense_are_not_used() {
        let mut world = world();
        let mut squares = world.take_changed();
        assert!(again(&world, &squares).is_some());
        let saved: SavedSquare = from_bytes(&squares[&0]).unwrap();
        let mut is_wrong = |saved: &SavedSquare| {
            squares.insert(0, to_bytes(saved).unwrap().into());
            again(&world, &squares).is_none()
        };
        assert!(!is_wrong(&saved));
        assert!(is_wrong(&SavedSquare { land: Vec::new(), ..saved.clone() }));
        assert!(is_wrong(&SavedSquare { regions: Vec::new(), ..saved.clone() }));
        assert!(is_wrong(&SavedSquare { water: vec![0; saved.water.len()], ..saved }));
    }
}
