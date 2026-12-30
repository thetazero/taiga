//! What beavers banked for when they can't find enough: branches of what they cut beyond what they need. On land that isn't
//! loaded, that's one number for each region, `Region::bank`, in blocks. On loaded land, it's the blocks of the pile by their
//! lodge, and nothing else: see `lodges`. As a pile's land loads, its beavers' share of the number becomes whole blocks, and
//! as it unloads, all blocks that are there by then go back to it.

use super::kinds::{BEAVER, KINDS};
use super::{BAND, BANDS, Region, Regions, STEP};
use crate::Flat;
use crate::animals::Kind;
use crate::save::SavedNumbers;

/// How many kcal are in a block of branches.
pub(crate) const BRANCHES_FEED: f32 = 14600.0;
/// How many blocks beavers bank for each of them, at most: about what one needs in a winter.
pub(crate) const STORES: f32 = 2.3;

/// How many kcal those that are only numbers get out of a block: it feeds them for as many days as real ones.
fn worth() -> f32 {
    BRANCHES_FEED * Kind::Beaver.species().efficiency * KINDS[BEAVER].gets
}

/// What becomes of so much food that beavers found, if they need this much: how much of it they eat, or more if they eat from
/// the bank, and how much more is in the bank then, which has so much, and room for so much more.
fn split(found: f32, needed: f32, (has, room): (f32, f32)) -> (f32, f32) {
    let banked = if found > needed { (found - needed).min(room) } else { -(needed - found).min(has) };
    (found - banked, banked)
}

/// How many whole blocks of the bank go to the pile of so many beavers, if there are `others` that share it, and there's
/// this much room.
fn share_of(bank: f32, beavers: usize, others: f32, room: usize) -> usize {
    if beavers == 0 {
        return 0;
    }
    let share = bank * beavers as f32 / (beavers as f32 + others);
    // Sums aren't exact.
    ((share + 1e-3) as usize).min(room).min(bank as usize)
}

impl Region {
    /// How much more there can be in the bank, in kcal.
    fn bank_has_room(&self) -> f32 {
        (self.count(BEAVER) * STORES - self.bank).max(0.0) * worth()
    }

    /// How much beavers here need in a step, in kcal: with that, there are as many after it.
    fn beavers_need(&self) -> f32 {
        self.count(BEAVER) * self.dies(BEAVER) * KINDS[BEAVER].kcal / KINDS[BEAVER].keeps * STEP
    }

    /// How much of what beavers find they cut in a step, 0 to 1: what they can eat, and what there's room for in the bank.
    pub(super) fn beavers_cut(&self, winter: bool) -> f32 {
        let found = self.finds(BEAVER, winter) * self.count(BEAVER) * STEP;
        let eat = KINDS[BEAVER].eats_at_most(self.burns[BEAVER]) * self.count(BEAVER) * STEP;
        ((eat + self.bank_has_room()) / found.max(f32::MIN_POSITIVE)).min(1.0)
    }

    /// Beavers cut so much in a step, in kcal. What they don't need goes to the bank first, and if it's too little, they eat from
    /// that. Returns how much they eat.
    pub(super) fn bank(&mut self, cut: f32) -> f32 {
        let (eaten, banked) = split(cut, self.beavers_need(), (self.bank * worth(), self.bank_has_room()));
        self.bank = (self.bank + banked / worth()).max(0.0);
        eaten
    }

    /// Beavers have lived here for long.
    pub(super) fn fill_bank(&mut self) {
        self.bank = if self.suits(BEAVER) { self.count(BEAVER) * STORES } else { 0.0 };
    }
}

impl SavedNumbers {
    /// Whether beavers banked food already in the world that this is of.
    pub(crate) fn has_banks(&self) -> bool {
        self.regions.iter().any(|region| region.bank.is_some())
    }
}

impl Regions {
    /// The region whose bank beavers at a place have a share of.
    pub(crate) fn bank_at(&self, at: Flat) -> Option<usize> {
        self.region_near(BEAVER, at)
    }

    /// How many beavers there are in each band, how many blocks are in their banks, and how many there'd be if all were full.
    pub(super) fn banks(&self) -> [[f64; 3]; BANDS] {
        let mut banks = [[0.0; 3]; BANDS];
        for region in self.all.iter().filter(|r| r.has_any(BEAVER)) {
            let [beavers, blocks, full] = &mut banks[region.row() / BAND];
            *beavers += f64::from(region.count(BEAVER));
            *blocks += f64::from(region.bank);
            *full += f64::from(region.count(BEAVER) * STORES);
        }
        banks
    }

    /// How many blocks there are in a region's bank.
    #[cfg(test)]
    pub(crate) fn banked(&self, region: usize) -> f32 {
        self.all[region].bank
    }

    #[cfg(test)]
    pub(crate) fn empty_bank(&mut self, region: usize) {
        self.all[region].bank = 0.0;
    }

    /// All banks are full, as in a new world, also for beavers that are real and live here: an older save doesn't have any.
    pub(crate) fn fill_banks(&mut self, real: impl Iterator<Item = Flat>) {
        self.all.iter_mut().for_each(Region::fill_bank);
        for at in real {
            if let Some(region) = self.bank_at(at) {
                self.all[region].bank += STORES;
            }
        }
    }

    /// So many blocks go to a region's bank.
    pub(crate) fn add_to_bank(&mut self, region: usize, blocks: usize) {
        self.all[region].bank += blocks as f32;
    }

    /// Take a block out of a region's bank. Returns whether there was a whole one.
    pub(crate) fn take_block(&mut self, region: usize) -> bool {
        let bank = &mut self.all[region].bank;
        let has = *bank >= 1.0;
        *bank -= if has { 1.0 } else { 0.0 };
        has
    }

    /// So many beavers have a pile from now on, with room for so many blocks. In their region, `others` are real and have
    /// none. Returns how many blocks of its bank go there. What's less than a block stays.
    pub(crate) fn take_from_bank(&mut self, region: usize, beavers: usize, others: usize, room: usize) -> usize {
        let region = &mut self.all[region];
        let blocks = share_of(region.bank, beavers, others as f32 + region.count(BEAVER), room);
        region.bank -= blocks as f32;
        blocks
    }
}

#[cfg(test)]
mod tests {
    use super::super::kinds::Food;
    use super::super::{FOOD, Tally};
    use super::*;
    use crate::chunk::ChunkPos;
    use crate::regions::{GOOD_LAND, SIDE};

    #[test]
    fn what_is_cut_beyond_the_need_is_banked_and_eaten_when_too_little_is_found() {
        assert_eq!(split(10.0, 6.0, (0.0, 100.0)), (6.0, 4.0));
        assert_eq!(split(10.0, 6.0, (0.0, 1.0)), (9.0, 1.0), "once it's full, they have more young");
        assert_eq!(split(2.0, 6.0, (100.0, 0.0)), (6.0, -4.0));
        assert_eq!(split(2.0, 6.0, (3.0, 0.0)), (5.0, -3.0), "there's no more than that");
    }

    #[test]
    fn only_whole_blocks_go_to_a_pile_and_each_beaver_has_the_same_share() {
        assert_eq!(share_of(10.0, 3, 7.0, 14), 3);
        assert_eq!(share_of(10.9, 3, 0.0, 14), 10);
        assert_eq!((share_of(10.0, 3, 0.0, 4), share_of(10.0, 0, 0.0, 14)), (4, 0));
    }

    /// A region with some beavers, where this much is left of all food, and so many blocks in the bank.
    fn region(left: f32, bank: f32) -> Region {
        let mut region = GOOD_LAND.all[0].clone();
        region.has[..FOOD].iter_mut().zip(region.full).for_each(|(has, full)| *has = full * left);
        region.set_count(BEAVER, 10.0);
        region.bank = bank;
        region
    }

    #[test]
    fn beavers_live_on_the_bank_until_its_empty() {
        let after = |bank: f32| {
            let mut region = region(0.0, bank);
            region.pass(0.0, true, &mut Tally::none());
            (region.count(BEAVER), region.bank)
        };
        let (count, bank) = after(20.0);
        assert!((count - 10.0).abs() < 1e-3 && bank < 20.0, "{count} {bank}");
        // As many blocks as real ones eat in as long.
        let eats = 10.0 * STEP * Kind::Beaver.must_eat() / BRANCHES_FEED;
        assert!((20.0 - bank - eats).abs() < 1e-3, "{bank} {eats}");
        assert!(after(0.0).0 < 10.0);
    }

    #[test]
    fn trees_are_cut_for_the_bank_until_its_full() {
        let trees = Food::Trees as usize;
        let cut = |bank: f32| {
            let mut region = region(1.0, bank);
            let before = region.has[trees];
            region.pass(0.0, false, &mut Tally::none());
            (before - region.has[trees], region.bank)
        };
        let (empty, full) = (cut(0.0), cut(10.0 * STORES));
        assert!(empty.0 > full.0 && empty.1 > 0.0, "{empty:?} {full:?}");
        assert!((full.1 - 10.0 * STORES).abs() < 1e-3);
    }

    #[test]
    fn a_bank_is_as_big_after_saving_and_once_its_region_is_cut_in_two() {
        let mut world = GOOD_LAND.clone();
        world.all[0].set_count(BEAVER, 2.0);
        world.all[0].bank = 7.5;
        let mut again = GOOD_LAND.clone();
        again.restore(&world.saved());
        assert_eq!((again.banked(0), again.banked(1)), (7.5, 0.0));
        let mut ways = world.ways.clone();
        (0..SIDE).for_each(|x| ways.set(ChunkPos { x, z: 7 }, false, true));
        let before = world.all.iter().filter(|r| r.bank > 0.0).count();
        world.change(ways);
        let banks: Vec<_> = world.all.iter().map(|r| r.bank).filter(|bank| *bank > 0.0).collect();
        assert_eq!(banks.len(), before + 1);
        assert!((banks.iter().sum::<f32>() - 7.5).abs() < 1e-3, "{banks:?}");
    }

    #[test]
    fn banks_of_an_older_save_are_full_also_for_beavers_that_are_real() {
        let mut world = GOOD_LAND.clone();
        world.all[0].set_count(BEAVER, 2.0);
        let mut saved = world.saved();
        assert!(saved.has_banks());
        saved.regions.iter_mut().for_each(|region| region.bank = None);
        assert!(!saved.has_banks());
        world.empty_bank(0);
        let here = Flat::from(glam::Vec2::splat(8.0));
        world.fill_banks([here].into_iter());
        assert_eq!(world.bank_at(here), Some(0));
        assert!((world.banked(0) - 3.0 * STORES).abs() < 1e-4);
    }

    #[test]
    fn blocks_that_go_to_a_pile_and_back_are_neither_lost_nor_made() {
        let mut world = GOOD_LAND.clone();
        world.all[0].set_count(BEAVER, 2.0);
        world.all[0].bank = 7.6;
        let blocks = world.take_from_bank(0, 2, 0, 14);
        assert_eq!(blocks, 3);
        assert!((world.banked(0) - 4.6).abs() < 1e-5);
        world.add_to_bank(0, blocks);
        assert!((world.banked(0) - 7.6).abs() < 1e-5);
    }
}
