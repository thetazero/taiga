//! How animals break blocks. They all do it here, and as the player does: it takes as long as with tools of stone, but for
//! how strong they are, and what's dug drops its item. Which block that is, and why, is up to each: it's in the way, it's
//! a log for a beaver's pile, or it's where a den goes.

use crate::animals::{Animal, Kind};
use crate::hands::stone_tool_time;
use crate::sound::Material;
use crate::{Block, Sim, Sound, World};
use glam::IVec3;

/// Ticks between the sounds of digging.
const SOUNDS: u32 = 21;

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

/// Whether digging is heard in this tick, or would have been in one of so many before it.
fn sounds_in(ticks: u32, before: u32) -> bool {
    ticks % SOUNDS <= before
}

impl Animal {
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
        self.dig_at(animal, p, World::outermost, take)
    }

    /// The same for the ice in a cell, and not the block that may be in that.
    pub(crate) fn dig_ice(&mut self, animal: &mut Animal, p: IVec3) -> Dug {
        self.dig_at(animal, p, World::ice_in, |sim, p| sim.world.break_ice(p))
    }

    /// `there` is what's still to be dug in a cell.
    fn dig_at(
        &mut self,
        animal: &mut Animal,
        p: IVec3,
        there: fn(&World, IVec3) -> Option<Block>,
        take: impl FnOnce(&mut Self, IVec3),
    ) -> Dug {
        let Some(block) = there(&self.world, p) else { return Dug::NotYet };
        if block.is_water() {
            return Dug::Never;
        }
        if !block.is_in_the_way() {
            return Dug::Through;
        }
        let Some(time) = animal.kind.claws().time(block) else { return Dug::Never };
        // One that's big digs at several at once, which is only heard once.
        let is_heard = animal.dug_at != Some(self.ticks);
        let is_time = sounds_in(self.ticks, animal.went_on());
        animal.dug_at = Some(self.ticks);
        let (what, progress) = self.animals.dug.entry(p).or_insert((block, 0.0));
        if *what != block {
            (*what, *progress) = (block, 0.0);
        }
        *progress += animal.since_it_decided() / time;
        let is_done = *progress >= 1.0;
        // Spiders don't mind this from each other, so it isn't `Sound::Dig`.
        let sounds: [fn(Material) -> Sound; 2] = match animal.kind {
            Kind::CaveSpider => [Sound::Paw, Sound::Land],
            _ => [Sound::Dig, Sound::Break],
        };
        if !is_done {
            if is_heard && is_time {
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
        if there(&self.world, p).is_some_and(Block::is_in_the_way) {
            // There's more of the snow, which would rattle.
            if is_heard && is_time {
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
        self.animals.dug.retain(|p, (block, _)| [world.outermost(*p), world.ice_in(*p)].contains(&Some(*block)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animals::DECIDES;
    use crate::paths::center;
    use crate::places::PlaceSet;
    use crate::{Item, TICK, made};
    use glam::Vec3;

    #[test]
    fn digging_sounds_as_often_however_often_an_animal_decides() {
        let ticks = 0..10 * SOUNDS;
        let each = ticks.clone().filter(|&t| sounds_in(t, 0)).count();
        for turn in 0..DECIDES {
            let decides = ticks.clone().filter(|t| t % DECIDES == turn);
            assert_eq!(decides.filter(|&t| sounds_in(t, DECIDES - 1)).count(), each);
        }
    }

    const WALKERS: [Kind; 11] = [
        Kind::Hare,
        Kind::Rat,
        Kind::Chipmunk,
        Kind::Squirrel,
        Kind::Deer,
        Kind::Sheep,
        Kind::Moose,
        Kind::Wolf,
        Kind::Bear,
        Kind::Beaver,
        Kind::Goose,
    ];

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
    fn ice_takes_as_long_to_dig_with_a_block_in_it() {
        let took = |block: Block| {
            let (mut sim, p) = bare();
            sim.world.set_soaked(p, block, Some(14));
            sim.world.freeze(p, Block::Ice);
            let beaver = &mut Animal::at(Kind::Beaver, center(p - IVec3::X));
            let ticks = (1..60 * 60).find(|_| {
                sim.forget_dug();
                sim.dig_ice(beaver, p) == Dug::Through
            });
            assert_eq!((sim.world.at(p), sim.world.ice_in(p)), (Some(block), None));
            ticks.expect("it gets through") as f32 * TICK
        };
        let expected = Kind::Beaver.claws().time(Block::Ice).unwrap();
        for block in [Block::Fence, Block::Ladder] {
            assert!((took(block) - expected).abs() < 0.2, "{block:?}: {} s, and not {expected} s", took(block));
        }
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
    fn loose_snow_slows_whoever_walks_but_stops_nobody() {
        let (mut sim, middle) = bare();
        for kind in WALKERS {
            // Across all of the way, over a lintel or not.
            for lintel in [false, true] {
                for p in (-7..=7).flat_map(|z| (0..4).map(move |y| middle + IVec3::new(0, y, z))) {
                    // A moose needs 3 blocks.
                    let is_lintel = lintel && p.y >= middle.y + (kind.size().1.ceil() as i32).max(2);
                    sim.world.set(p, if is_lintel { Block::Planks } else { Block::Snow });
                }
                let goal = middle + IVec3::X * 3;
                let mut animal = Animal::at(kind, center(middle - IVec3::X * 3));
                assert!(animal.could_reach(&sim.world, &PlaceSet::from_iter([goal])), "{kind:?}");
                let gets_there = (0..120 * 60).any(|_| {
                    sim.ticks += 1;
                    animal.step(&sim.world, Vec3::X * 1.5, true);
                    (center(goal) - animal.pos).x < 0.0
                });
                assert!(gets_there, "{kind:?}, {lintel}: {}", animal.pos);
            }
        }
    }
}
