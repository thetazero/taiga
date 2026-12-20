//! How animals break blocks. They all do it here, and as the player does: it takes as long as with tools of stone, but for
//! how strong they are, and what's dug drops its item. Which block that is, and why, is up to each: it's in the way, it's
//! a log for a beaver's pile, or it's where a den goes.

use crate::animals::{Animal, Kind};
use crate::body::columns_between;
use crate::hands::stone_tool_time;
use crate::heading::ahead;
use crate::paths::{ARRIVES, Route, center};
use crate::sound::Material;
use crate::{Block, Sim, Sound, TICK, World};
use glam::{IVec3, Vec3};

/// Ticks between the sounds of digging.
const SOUNDS: u32 = 21;
/// How far up from its feet an animal clears snow, in blocks.
const UP: i32 = 6;
/// How much room it needs over its head, in blocks.
const ROOM: f32 = 0.05;

/// How hard it is to get through something, the softest first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(crate) enum Tier {
    /// Snow, leaves, thin ice and earth.
    Soft,
    /// All that's softer than stone.
    Firm,
    Stone,
}

/// How an animal digs.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Claws {
    /// How fast it is, of someone with tools of stone.
    pub strength: f32,
    /// The hardest that it gets through.
    pub tier: Tier,
    /// Whether it also gnaws through logs, and through the ice on water.
    pub gnaws: bool,
}

/// What came of digging at something for a tick.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Dug {
    /// Nothing is in the way there now.
    Through,
    NotYet,
    /// It can't.
    Never,
}

impl Block {
    pub(crate) fn tier(self) -> Tier {
        use Block::*;
        let is_stone = self.is_stone()
            || matches!(self.whole(), StoneBricks | StoneWall | StoneChest | StoneCrate | Mill)
            || self.is_ore()
            || self.is_spring()
            || self.in_engine();
        let is_earth =
            self.earth().is_some() || self.is_dug_out() || matches!(self, BogMoss | Peat | Mud | Clay | Gravel);
        let is_thin_ice = self == ThinIce || self.is_low_ice();
        match self {
            _ if is_stone => Tier::Stone,
            _ if is_earth || is_thin_ice || self.is_leaves() || self.lying_snow().is_some() => Tier::Soft,
            _ => Tier::Firm,
        }
    }

    /// Whether it has to be dug away for something to get through.
    fn is_in_the_way(self) -> bool {
        self.is_solid() || self.lying_snow().is_some()
    }
}

impl Claws {
    /// Seconds to dig a block, or a layer of snow, if it can.
    pub(crate) fn time(&self, block: Block) -> Option<f32> {
        let can =
            block.is_in_the_way() && (block.tier() <= self.tier || (self.gnaws && (block.is_log() || block.is_ice())));
        can.then(|| stone_tool_time(block) / self.strength)
    }
}

impl Kind {
    pub(crate) fn claws(self) -> Claws {
        self.species().claws
    }
}

impl World {
    /// What has to be dug first in a cell: the snow that buries what's there, or else that.
    pub(crate) fn outermost(&self, p: IVec3) -> Option<Block> {
        if self.buried(p) > 0 { Some(Block::Snow1) } else { self.at(p) }
    }

    /// Seconds to get all that's in a cell out of the way, if these claws can.
    pub(crate) fn clearing_time(&self, p: IVec3, claws: &Claws) -> Option<f32> {
        let (block, snow) = (self.at(p)?, self.snow_at(p));
        let snow = snow.map(|(layers, _)| Some(f32::from(layers) * claws.time(Block::Snow1)?));
        match snow {
            Some(time) if block.lying_snow().is_some() || !block.is_solid() => time,
            Some(time) => Some(time? + claws.time(block)?),
            None => claws.time(block),
        }
    }

    /// Whether there's nothing but loose snow in a cell that would be in the way.
    pub(crate) fn is_loose_snow(&self, p: IVec3) -> bool {
        let is_buried_wall = || self.buried(p) > 0 && self.at(p).is_some_and(Block::is_solid);
        self.snow_at(p).is_some_and(|s| !s.1) && !is_buried_wall()
    }
}

/// A stretch of loose snow in a column, in blocks above an animal's feet: its bottom and its top, and what's over it.
struct Drift {
    bottom: f32,
    top: f32,
    ceiling: f32,
}

impl Drift {
    /// Whether an animal this tall that jumps so high doesn't get over it, but would if there was less.
    fn stops(&self, tall: f32, leaps: f32) -> bool {
        let gets_over = |y: f32| y <= leaps && self.ceiling - y.max(0.0) >= tall + ROOM;
        !gets_over(self.top) && gets_over(self.bottom)
    }
}

impl Animal {
    /// The tops of the loose snow right in front of it that it can't get over, but could if there was less.
    fn deep_snow_ahead(&self, world: &World) -> Vec<IVec3> {
        let (body, facing) = (self.body(), ahead(self.yaw));
        let (tall, leaps) = (self.size().1, self.kind.leaps());
        // It only gets up as far as there's room over it, too. Where it is, it fits.
        let up = body.free_distance(world, 1, leaps);
        let above = if up < leaps { up + tall + ROOM } else { f32::INFINITY };
        let mut deep = Vec::new();
        for axis in [0, 2].into_iter().filter(|&axis| facing[axis].abs() > 0.4) {
            let reach = 0.1 * facing[axis].signum();
            if body.free_distance(world, axis, reach) == reach {
                continue;
            }
            // Only what's just ahead.
            let (mut low, mut high) = (Vec3::ZERO, Vec3::ZERO);
            (low[axis], high[axis]) =
                if reach > 0.0 { (body.width + reach, reach) } else { (reach, reach - body.width) };
            let (lo, hi) = body.cells_within(low, high);
            deep.extend(columns_between(lo, hi).filter_map(|(x, z)| {
                let height = |y: i32| world.standing_height(x, y, z);
                let is_loose = |y: i32| world.is_loose_snow(IVec3::new(x, y, z));
                let rise = |y: i32| y as f32 - self.pos.y;
                let first = (lo.y..lo.y + UP).take_while(|&y| height(y) > 0.0).find(|&y| is_loose(y))?;
                let top = (first..lo.y + UP).take_while(|&y| is_loose(y)).last()?;
                let over = (top + 1..top + 1 + UP).find(|&y| height(y) > 0.0);
                let drift = Drift {
                    bottom: rise(first - 1) + height(first - 1),
                    top: rise(top) + height(top),
                    ceiling: over.map_or(f32::INFINITY, rise).min(above),
                };
                drift.stops(tall, leaps).then_some(IVec3::new(x, top, z))
            }));
        }
        deep
    }

    /// The loose snow that it stands on, if where it goes next is right under that.
    pub(crate) fn snow_over_next(&self, world: &World) -> Vec<IVec3> {
        let next = self.route.as_ref().and_then(Route::next).filter(|_| self.on_ground);
        let is_under = |p: &IVec3| {
            let to = center(*p) - self.pos;
            to.with_y(0.0).length() <= ARRIVES && to.y <= -1.0
        };
        let Some(next) = next.filter(is_under) else { return Vec::new() };
        let under = self.body().rests_on(world).into_iter().map(|(p, _)| p);
        under.filter(|p| p.y >= next.y && world.is_loose_snow(*p)).collect()
    }

    /// Whether it has dug in this tick or the last.
    pub(crate) fn is_digging(&self, ticks: u32) -> bool {
        self.dug_at.is_some_and(|at| ticks.saturating_sub(at) <= 1)
    }
}

impl Sim {
    /// An animal digs at what's in a cell for a tick, and what it digs drops its item.
    pub(crate) fn dig_through(&mut self, animal: &mut Animal, p: IVec3) -> Dug {
        self.dig_and(animal, p, Self::dig_out)
    }

    /// The same, but `take` is what takes the block away once it's dug. Snow that buries it comes off first.
    pub(crate) fn dig_and(&mut self, animal: &mut Animal, p: IVec3, take: impl FnOnce(&mut Self, IVec3)) -> Dug {
        let Some(block) = self.world.outermost(p) else { return Dug::NotYet };
        if block.is_water() {
            return Dug::Never;
        }
        if !block.is_in_the_way() {
            return Dug::Through;
        }
        let Some(time) = animal.kind.claws().time(block) else { return Dug::Never };
        // One that's big digs at several at once, which is only heard once.
        let is_heard = animal.dug_at != Some(self.ticks);
        animal.dug_at = Some(self.ticks);
        let (what, progress) = self.animals.dug.entry(p).or_insert((block, 0.0));
        if *what != block {
            (*what, *progress) = (block, 0.0);
        }
        *progress += TICK / time;
        let is_done = *progress >= 1.0;
        // Spiders don't mind this from each other, so it isn't `Sound::Dig`.
        let sounds: [fn(Material) -> Sound; 2] = match animal.kind {
            Kind::CaveSpider => [Sound::Paw, Sound::Land],
            _ => [Sound::Dig, Sound::Break],
        };
        if !is_done {
            if is_heard && self.ticks.is_multiple_of(SOUNDS) {
                self.block_noise(sounds[0], block, p);
            }
            return Dug::NotYet;
        }
        self.animals.dug.remove(&p);
        if self.world.buried(p) > 0 {
            // Only a layer of the snow around it was dug.
            self.dig_out(p);
        } else {
            take(self, p);
        }
        if self.world.outermost(p).is_some_and(Block::is_in_the_way) {
            // There's more of the snow, which would rattle.
            if is_heard && self.ticks.is_multiple_of(SOUNDS) {
                self.block_noise(sounds[0], block, p);
            }
            return Dug::NotYet;
        }
        if is_heard {
            self.block_noise(sounds[1], block, p);
        }
        Dug::Through
    }

    /// Where a block has changed, what's there now is whole.
    pub(crate) fn forget_dug(&mut self) {
        let world = &self.world;
        self.animals.dug.retain(|p, (block, _)| world.outermost(*p) == Some(*block));
    }

    /// Whoever walks digs down loose snow that it can't get over, unless it's digging at something else already.
    pub(crate) fn dig_out_of_snow(&mut self, animal: &mut Animal) {
        let swims = self.world.is_in_water(animal.pos + Vec3::Y * 0.3);
        let walks = animal.den.is_none() && (animal.on_ground || swims);
        if !walks || animal.dug_at == Some(self.ticks) {
            return;
        }
        for p in animal.snow_over_next(&self.world) {
            self.dig_through(animal, p);
        }
        if !animal.blocked {
            return;
        }
        let deep = animal.deep_snow_ahead(&self.world);
        // It doesn't jump at it.
        animal.blocked &= deep.is_empty();

        for p in deep {
            self.dig_through(animal, p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::body::cells_between;
    use crate::paths::{Aim, Through};
    use crate::places::PlaceSet;
    use crate::{Item, made};

    const WALKERS: [Kind; 8] =
        [Kind::Hare, Kind::Rat, Kind::Chipmunk, Kind::Deer, Kind::Wolf, Kind::Bear, Kind::Beaver, Kind::Goose];

    /// A floor of stone with nothing over it, around the cell that's returned.
    fn bare() -> (Sim, IVec3) {
        let mut sim = made::sim(1, 2);
        sim.world.prepare(0, 0);
        let middle = IVec3::Y * (made::GROUND + 1);
        for (x, z) in (-7..=7).flat_map(|x| (-7..=7).map(move |z| (x, z))) {
            (-3..12).for_each(|y| {
                sim.world.set(middle + IVec3::new(x, y, z), if y < 0 { Block::Stone } else { Block::Air })
            });
        }
        (sim, middle)
    }

    #[test]
    fn soft_things_stop_nobody_and_stone_stops_all() {
        use Block::*;
        let digs = |kind: Kind, block: Block| kind.claws().time(block).is_some();
        for block in [Dirt, Grass, Soil, Sand, Mud, Clay, Gravel, Peat, SpruceLeaves, Snow, PackedSnow, IceLayer2] {
            assert!(Kind::ALL.iter().all(|&kind| digs(kind, block)), "{block:?}");
        }
        for block in [
            Planks,
            Slab,
            IceBlock,
            ClayBricks,
            CoalSeam,
            Door,
            Flap,
            Window,
            Glass,
            Fence,
            Crate,
            Lodge,
            Chair,
            PineTrapdoor,
            Shingles,
            Thatch,
            Axle,
            WaterWheel,
            Bellows,
            Beehive,
        ] {
            assert!(Kind::ALL.iter().all(|&kind| digs(kind, block) == (kind == Kind::CaveSpider)), "{block:?}");
        }
        for block in [
            Stone,
            StoneBricks,
            StoneSlab,
            StoneWall,
            IronOre,
            Spring,
            SmallEngine,
            EnginePart,
            StoneChest,
            StoneCrate,
            Mill,
        ] {
            assert!(Kind::ALL.iter().all(|&kind| !digs(kind, block)), "{block:?}");
        }
        let gnawers = [Kind::Beaver, Kind::CaveSpider];
        for block in [SpruceLog, Ice, ThickIce] {
            assert!(Kind::ALL.iter().all(|kind| digs(*kind, block) == gnawers.contains(kind)), "{block:?}");
        }
        assert!(!digs(Kind::CaveSpider, Air), "there's nothing to dig");
    }

    #[test]
    fn what_is_dug_takes_as_long_as_with_tools_but_for_strength_and_drops_its_item() {
        let (mut sim, p) = bare();
        let p = p + IVec3::X * 2;
        for (kind, block) in [(Kind::Wolf, Block::Dirt), (Kind::Bear, Block::Clay), (Kind::CaveSpider, Block::Planks)] {
            sim.world.set(p, block);
            sim.drops.clear();
            let mut animal = Animal::at(kind, center(p - IVec3::X));
            let ticks = (1..).find(|_| sim.dig_through(&mut animal, p) == Dug::Through).unwrap();
            let seconds = stone_tool_time(block) / kind.claws().strength;
            assert!((ticks as f32 * TICK - seconds).abs() < 0.1, "{kind:?}: {ticks} ticks, and not {seconds} s");
            assert_eq!(sim.world.at(p), Some(Block::Air));
            assert!(sim.drops.iter().any(|d| d.item == Item::Block(block)), "{block:?}");
        }
        sim.world.set(p, Block::Planks);
        assert_eq!(sim.dig_through(&mut Animal::at(Kind::Bear, center(p)), p), Dug::Never);
    }

    #[test]
    fn what_is_in_a_crate_is_not_lost_once_something_dug_through_it() {
        let (mut sim, p) = bare();
        sim.world.set(p, Block::Crate);
        sim.world.set(p + IVec3::Y, Block::Rails);
        let mut stored = crate::food::Stored::new(Item::Rock);
        stored.pile.add(crate::food::Batch { rot: 0.0, count: 7 });
        sim.crates.insert(p, stored);
        let mut spider = Animal::at(Kind::CaveSpider, center(p - IVec3::X));
        (0..60 * 60).find(|_| sim.dig_through(&mut spider, p) == Dug::Through).expect("it gets through");
        let dropped = |item| sim.drops.iter().filter(|d| d.item == item).map(|d| d.batch.count).sum::<u32>();
        assert_eq!([Item::Rock, Item::Block(Block::Rails)].map(dropped), [7, 1]);
    }

    #[test]
    fn a_thin_tree_in_snow_is_gnawed_through_only_after_the_snow() {
        let (mut sim, p) = bare();
        let beaver = &mut Animal::at(Kind::Beaver, center(p - IVec3::X));
        let mut fells = |layers: u8| {
            sim.world.set(p, Block::ThinBirchLog);
            sim.world.bury(p, layers);
            let is_stump = |sim: &Sim| sim.world.at(p) == Some(Block::Stump);
            let ticks = (1..60 * 60).find(|_| {
                sim.dig_and(beaver, p, |sim, p| sim.world.set(p, Block::Stump));
                is_stump(&sim)
            });
            ticks.expect("it gets through") as f32 * TICK
        };
        let claws = Kind::Beaver.claws();
        let (log, layer) = (claws.time(Block::ThinBirchLog).unwrap(), claws.time(Block::Snow1).unwrap());
        for layers in [0, 1, 5] {
            let (seconds, expected) = (fells(layers), log + f32::from(layers) * layer);
            assert!((seconds - expected).abs() < 0.2, "{layers} layers: {seconds} s, and not {expected} s");
        }
    }

    #[test]
    fn snow_stops_those_that_do_not_get_over_it() {
        let open = |top: f32| Drift { bottom: 0.0, top, ceiling: f32::INFINITY };
        assert!(open(1.5).stops(0.9, 1.2) && !open(1.1).stops(0.9, 1.2));
        // In a doorway, its head has to get through too.
        assert!(Drift { ceiling: 2.0, ..open(1.1) }.stops(1.0, 1.2));
        // And digging doesn't help here.
        assert!(!Drift { ceiling: 0.5, ..open(0.4) }.stops(0.9, 1.2));
        assert!(!Drift { bottom: 1.5, ..open(2.0) }.stops(0.9, 1.2));
    }

    #[test]
    fn loose_snow_slows_whoever_walks_but_stops_nobody() {
        let (mut sim, middle) = bare();
        for kind in WALKERS {
            // Across all of the way, over a lintel or not.
            for lintel in [false, true] {
                for p in (-7..=7).flat_map(|z| (0..4).map(move |y| middle + IVec3::new(0, y, z))) {
                    let is_lintel = lintel && p.y >= middle.y + 2;
                    sim.world.set(p, if is_lintel { Block::Planks } else { Block::Snow });
                }
                let goal = middle + IVec3::X * 3;
                let mut animal = Animal::at(kind, center(middle - IVec3::X * 3));
                assert!(animal.could_reach(&sim.world, &PlaceSet::from_iter([goal])), "{kind:?}");
                let gets_there = (0..120 * 60).any(|_| {
                    sim.ticks += 1;
                    animal.step(&sim.world, Vec3::X * 1.5, true);
                    sim.dig_out_of_snow(&mut animal);
                    (center(goal) - animal.pos).x < 0.0
                });
                assert!(gets_there, "{kind:?}, {lintel}: {}", animal.pos);
            }
        }
    }

    #[test]
    fn it_digs_ahead_from_where_it_only_just_fits() {
        let (mut sim, middle) = bare();
        // Half a block of room under a branch, and snow in front that's higher than that.
        sim.world.set(middle, Block::Snow7);
        sim.world.set(middle + IVec3::Y, Block::SpruceLeaves);
        (0..2).for_each(|y| sim.world.set(middle + IVec3::new(1, y, 0), Block::Snow));
        let mut hare = Animal::at(Kind::Hare, center(middle) + Vec3::Y * 0.501);
        let gets_through = (0..60 * 60).any(|_| {
            sim.ticks += 1;
            hare.step(&sim.world, Vec3::X * 1.5, false);
            sim.dig_out_of_snow(&mut hare);
            hare.pos.x.raw() > 1.5
        });
        assert!(gets_through, "{:?}", hare.pos);
    }

    #[test]
    fn it_digs_down_to_what_is_under_a_branch() {
        for kind in [Kind::Hare, Kind::Rat] {
            let (mut sim, middle) = bare();
            for p in cells_between(IVec3::new(-3, 0, -3), IVec3::new(3, 5, 3)) {
                let is_wall = p.x.abs().max(p.z.abs()) == 3;
                let block = if is_wall { Block::Stone } else { Block::Snow };
                if is_wall || p.y < 2 {
                    sim.world.set(middle + p, block);
                }
            }
            // The snow lies on it, and not under it.
            sim.world.set(middle, Block::Air);
            sim.world.set(middle + IVec3::Y, Block::SpruceLeaves);
            let mut animal = Animal::at(kind, center(middle + IVec3::new(2, 2, 0)));
            let gets_there = (0..300 * 60).any(|_| {
                sim.ticks += 1;
                sim.animals.looks.set(0);
                let goal = || PlaceSet::from_iter([middle]);
                sim.finds_way(&mut animal, Aim::Meal, (Through::Snow, false), goal);
                let wanted = animal.walk(&sim.world, 1.2);
                let hops = animal.hops;
                animal.step(&sim.world, wanted, hops);
                sim.dig_out_of_snow(&mut animal);
                (center(middle) - animal.pos).length() < 0.5
            });
            assert!(gets_there, "{kind:?}: {:?}", animal.pos);
        }
    }
}
