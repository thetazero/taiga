//! How hard blocks are to dig, which tool helps, and what they give.

use crate::bees::out_of_combs;
use crate::item::ICE;
use crate::mowing::stroke_time;
use crate::noise::place_hash;
use crate::{Block, Bush, EggOf, Item, Metal, Tool};
use glam::IVec3;

/// How hard it is to get through something, the softest first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Tier {
    /// Snow, leaves, thin ice and earth.
    Soft,
    /// All that's softer than stone.
    Firm,
    Stone,
}

impl Block {
    pub fn tier(self) -> Tier {
        use Block::*;
        let is_stone = self.is_stone()
            || matches!(
                self.whole(),
                StoneBricks | CrackedStoneBricks | BasaltBricks | StoneWall | StoneChest | StoneCrate | Mill
            )
            || self.is_iron_bound()
            || self.is_ore()
            || self.is_spring()
            || self.in_engine();
        let is_earth = self.earth().is_some()
            || self.is_dug_out()
            || matches!(self, BogMoss | Peat | Mud | Clay | Gravel | BlackSand);
        let is_thin_ice = self == ThinIce || self.is_low_ice();
        match self {
            _ if is_stone => Tier::Stone,
            _ if is_earth || is_thin_ice || self.is_leaves() || self.lying_snow().is_some() => Tier::Soft,
            _ => Tier::Firm,
        }
    }

    /// Whether it has to be dug away for something to get through.
    pub fn is_in_the_way(self) -> bool {
        self.is_solid() || self.lying_snow().is_some()
    }
}

/// Seconds to dig a block, by hand, which may be forever, and the tool that helps and how long it takes with one of stone.
pub fn dig_time(block: Block) -> (f32, Option<(Tool, f32)>) {
    let block = block.in_spruce();
    let wooden = (1.0, Some((Tool::Axe, 0.35)));
    match block {
        // Meant to be hopeless by hand.
        _ if block.is_stone() || block.is_ore() => (30.0, Some((Tool::Pick, 5.0))),
        // Softer than stone.
        Block::CoalSeam => (15.0, Some((Tool::Pick, 2.5))),
        Block::Ice => (3.0, Some((Tool::Pick, 0.8))),
        Block::ThickIce => (8.0, Some((Tool::Pick, 2.0))),
        _ if let Some(layers) = block.ice_layers() => (f32::from(layers), Some((Tool::Pick, 0.25 * f32::from(layers)))),
        _ if block == Block::RockSalt || block.is_sturdy_store() || block.is_bricks() => (6.0, Some((Tool::Pick, 1.5))),
        _ if block.is_bone_heap() => (0.6, None),
        Block::Glass | Block::PaleLantern | Block::EmberLantern => (0.6, None),
        _ if block.ingots().is_some() => (0.6, None),
        Block::Mill => (1.5, Some((Tool::Pick, 0.5))),
        _ if block.is_spring() || block.is_heart() || block.is_lava() => (f32::INFINITY, None),
        _ if block.is_log() => (f32::INFINITY, Some((Tool::Axe, 0.7))),
        _ if block.is_thatch() => (0.5, None),
        _ if block.bed().is_some() || block.is_chair() || block.is_cut() || block.has_slots() => wooden,
        _ if block.is_planks() || block.is_shingles() || block.is_beehive() || block.turner().is_some() => wooden,
        // Like all of clay.
        _ if block.forge_door().is_some() => dig_time(Block::Cast),
        _ if block.in_fence() || block.toggled().is_some() => wooden,
        Block::Window | Block::Crate | Block::Rack | Block::Chest | Block::Bellows => wooden,
        _ if block.in_engine() => (3.0, Some((Tool::Pick, 1.0))),
        // A layer at a time.
        // As long as all of its layers would take.
        Block::PackedSnow => (2.0, Some((Tool::Shovel, 0.56))),
        _ if block.is_snow() => (0.25, Some((Tool::Shovel, 0.07))),
        _ if block.has_cones() => (0.05, None),
        _ if block.is_leaves() => (0.25, None),
        _ if block.is_campfire() || (block.regrows() && !block.is_ripe_again()) => (0.6, None),
        Block::Lodge => (2.0, Some((Tool::Axe, 0.8))),
        Block::Branches => (0.8, Some((Tool::Axe, 0.4))),
        _ if block == Block::Stump || block.is_roots() => (1.5, Some((Tool::Axe, 0.4))),
        _ if block.is_dug_out() => (0.4, Some((Tool::Shovel, 0.15))),
        Block::Web => (1.2, Some((Tool::Knife, 0.35))),
        Block::SpiderEggs => (0.6, Some((Tool::Knife, 0.3))),
        _ if block.is_hive() => (1.0, Some((Tool::Axe, 0.5))),
        _ if block.rails().is_some() || block.is_ladder() || block == Block::Rug || block.is_animal_bed() => {
            (0.4, None)
        }
        _ if block.is_sign() || block.is_trophy() => (0.4, None),
        _ if block.is_plant() || block.torch().is_some() => (0.05, None),
        _ => (0.8, Some((Tool::Shovel, 0.25))),
    }
}

/// Seconds to dig a block with this in hand, and whether that's the tool that helps.
pub fn time_with(block: Block, held: Option<Item>) -> (f32, bool) {
    if let Some(time) = held.and_then(|held| stroke_time(block, held)) {
        return (time, true);
    }
    let (by_hand, tool) = dig_time(block);
    let helps = tool.zip(held).filter(|((tool, _), held)| held.tool() == Some(*tool));
    helps.map_or((by_hand, false), |((_, time), held)| (time / held.speed(), true))
}

/// Seconds to dig a block with the tool of stone that helps, if any does.
pub fn stone_tool_time(block: Block) -> f32 {
    let (by_hand, tool) = dig_time(block);
    tool.map_or(by_hand, |t| t.1)
}

/// How an animal digs.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Claws {
    /// How fast it is, of someone with tools of stone.
    pub strength: f32,
    /// The hardest that it gets through.
    pub tier: Tier,
    /// Whether it also gnaws through logs, and through the ice on water.
    pub gnaws: bool,
}

impl Claws {
    /// Seconds to dig a block, or a layer of snow, if it can.
    pub fn time(&self, block: Block) -> Option<f32> {
        let can =
            block.is_in_the_way() && (block.tier() <= self.tier || (self.gnaws && (block.is_log() || block.is_ice())));
        // Nobody ever gets through a spring.
        can.then(|| stone_tool_time(block) / self.strength).filter(|time| time.is_finite())
    }
}

/// Whether digging it wears the tool that helps. Snow is too soft to.
pub fn wears_tools(block: Block) -> bool {
    !block.is_snow()
}

/// What a block gives. `now` is the tick it breaks in: with leaves it's by chance each time, not by where they are.
pub fn drops(block: Block, p: IVec3, now: u32) -> Vec<(Item, u32)> {
    let half = |salt| u32::from(place_hash(salt, p.x, p.z).is_multiple_of(2));
    let third = || u32::from(place_hash(p.y as u32, p.x, p.z).is_multiple_of(3));
    let twig = || u32::from(place_hash(now ^ (p.y as u32) << 20, p.x, p.z).is_multiple_of(3));
    match block {
        // The top of reeds is cut along with what's under it.
        Block::Air | Block::ReedsTop => vec![],
        // The miner rises, and has its bones with it.
        _ if block.is_bone_heap() => vec![],
        // How thick ice on water is, `gather` knows, and `drop_torch` how much of a torch is left.
        _ if block.is_wet() || block.is_lava() || block.torch().is_some() => vec![],
        _ if let Some(layers) = block.ice_layers() => vec![(ICE, layers.into())],
        // Wild barley is some of the grass that's going to seed.
        Block::TallGrass5 | Block::TallGrassTop5 => vec![(Item::Grain, half(0xBA)), (Item::Fiber, 2)],
        Block::TallGrass4 | Block::TallGrassTop4 | Block::SpiderEggs => vec![(Item::Fiber, 2)],
        // That of shrubs and sedge is of their bark.
        Block::TallGrass3 | Block::Web | Block::Shrub | Block::Sedge => vec![(Item::Fiber, 1)],
        Block::WildTurnip => vec![(Item::TurnipSeeds, 1)],
        Block::WildCabbage => vec![(Item::CabbageSeeds, 1)],
        Block::WildFlax => vec![(Item::FlaxSeeds, 1), (Item::Fiber, 2)],
        _ if block.is_flower() => vec![(Item::Fiber, 1)],
        _ if block == Block::TallGrass2 || block.snowy_grass().is_some() => vec![(Item::Fiber, half(0xF1B))],
        _ if block.is_tall_grass() => vec![],
        _ if let Some(harvest) = block.harvest() => harvest,
        _ if let Some((ground, _)) = block.dug_out() => vec![(Item::Block(ground), 1)],
        Block::Lodge => vec![(Item::Stick, 1), (Item::Block(Block::Mud), third())],
        Block::Branches | Block::Sticks => vec![(Item::Stick, 2)],
        _ if block == Block::Stump || block.is_roots() => vec![(Item::Stick, 1)],
        _ if block.is_snow() && block != Block::PackedSnow => vec![(Item::Block(Block::Snow1), 1)],
        _ if let Some(earth) = block.earth() => vec![(Item::Block(earth), 1)],
        Block::RockSalt => vec![(Item::Salt, 2)],
        Block::CoalSeam => vec![(Item::Coal, 2)],
        Block::BogMoss | Block::Peat => vec![(Item::Block(Block::Mud), 1)],
        _ if block.has_cones() => vec![(Item::Cone, 1)],
        // They'd be no use to build with: they let snow through.
        _ if block.is_shed() => vec![(Item::Stick, twig())],
        Block::Reeds => vec![(Item::Reeds, 3)],
        // Never both, or putting them back and breaking them again would give sticks without end.
        _ if block.is_leaves() => vec![(Item::Block(block), 1 - twig()), (Item::Stick, twig())],
        _ if block.is_small_bed() => {
            vec![(Item::Block(Block::SmallBed), 1), (Item::Egg(EggOf::Goose), block.eggs().unwrap_or(0).into())]
        }
        _ if block.is_nest() => {
            let twigs = (!block.is_dragon_nest()).then_some((Item::Stick, 1));
            twigs.into_iter().chain(block.laid().map(|egg| (egg, block.eggs().unwrap_or(0).into()))).collect()
        }
        _ if let Some(combs) = block.combs() => {
            let built = (Item::Block(Block::Beehive), u32::from(block.is_beehive()));
            std::iter::once(built).chain(out_of_combs(combs.into())).collect()
        }
        // The water is poured out.
        Block::PotOfWater => vec![(Item::Block(Block::Pot), 1)],
        Block::Mushroom | Block::CaveFungus => vec![(Item::Mushroom, 1)],
        _ if let Some(count) = block.cones() => vec![(Item::Cone, count.into())],
        Block::Pebbles => vec![(Item::Rock, 2)],
        Block::CopperNugget => vec![(Item::Nugget(Metal::Copper), 1)],
        Block::IronNugget => vec![(Item::Nugget(Metal::Iron), 1)],
        _ if let Some(item) = block.lone() => vec![(item, 1)],
        _ if let Some((metal, count)) = block.ingots() => vec![(Item::Ingot(metal), count.into())],
        _ => vec![(Item::Block(block.as_carried().upright()), 1)],
    }
}

/// The same for all of it: also what stays when it's picked.
pub fn all_drops(block: Block, p: IVec3, now: u32) -> Vec<(Item, u32)> {
    drops(block, p, now)
        .into_iter()
        .chain(block.once_picked().into_iter().flat_map(|left| drops(left, p, now)))
        .collect()
}

impl Block {
    /// What it's counted as when it's dug or placed: the same whichever way it is, whatever is in or on it, and whether it burns. Only
    /// crops are counted by how far they got.
    pub fn counted_as(self) -> Item {
        let plain = match self {
            _ if self.ice_layers().is_some() || matches!(self, Block::ThinIce | Block::Ice | Block::ThickIce) => {
                return ICE;
            }
            _ if let Some(item) = self.lone() => return item,
            _ if let Some((metal, _)) = self.ingots() => return Item::Ingot(metal),
            Block::ReedsTop => Block::Reeds,
            _ if self.is_tall_grass() || self.snowy_grass().is_some() => Block::TallGrass3,
            _ if self.is_snow() && self != Block::PackedSnow => Block::Snow1,
            _ if let Some((berry, _)) = self.bush() => berry.bush(Bush::Bare),
            _ if self.is_clover() => Block::SmallClover,
            _ if self.is_nest() => self.emptied(),
            _ if self.is_hive() => self.with_combs(0),
            _ if self.cones().is_some() => Block::of_cones(1),
            _ => self.without_cones(),
        };
        Item::Block(plain.as_carried().upright())
    }

    /// What stays of it when it's dug, if only what grew on it comes off: berries, cones or hay.
    pub fn once_picked(self) -> Option<Self> {
        match self.bush() {
            Some((berry, Bush::Ripe)) => Some(berry.bush(Bush::Bare)),
            _ if self == Block::Clover => Some(Block::SmallClover),
            _ => self.has_cones().then(|| self.without_cones()),
        }
    }

    /// Whether nothing comes of digging it but that it's gone: nothing is in it or known of it, and nobody minds. So
    /// a client can do that before the server has.
    pub fn is_dug_ahead(self) -> bool {
        let is_of_ground = self.earth().is_some() || self.is_rock() || self.is_dug_out() || self.is_snow();
        let is_built = self.is_planks()
            || self.is_shingles()
            || self.is_bricks()
            || self.is_thatch()
            || self.is_cut()
            || self.in_fence()
            || self.toggled().is_some();
        let grows = self.is_log() || self.is_leaves() || self.is_tall_grass() || self.is_flower();
        let others = matches!(
            self,
            Block::Gravel | Block::BlackSand | Block::Clay | Block::Mud | Block::Glass | Block::Window | Block::Stump
        );
        is_of_ground || is_built || grows || others || self.is_ladder() || self.is_roots()
    }

    /// Whether it's a plant that's picked by hand.
    pub fn is_picked(self) -> bool {
        let only_dug = (self.is_tall_grass() && !self.is_wild_crop())
            || self.snowy_grass().is_some()
            || (self.is_crop() && !self.is_ripe_crop())
            || (self.regrows() && !self.is_ripe_again());
        self.has_cones() || self.is_plant() && !self.is_nest() && !self.is_hive() && !self.is_spun() && !only_dug
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Berry;
    use crate::torches::TorchKind;

    #[test]
    fn every_wood_takes_as_long_to_break() {
        assert!(Block::ALL.iter().all(|&b| dig_time(b) == dig_time(b.in_spruce())));
    }

    #[test]
    fn metal_digs_faster_than_stone_but_only_what_it_is_for() {
        let time = |block, held| time_with(block, held).0;
        let copper = |tool| Some(Item::Tool(tool, Metal::Copper));
        let stone = time(Block::Stone, Some(Item::Pick));
        assert!(time(Block::Stone, copper(Tool::Pick)) < stone);
        // But those of stone do for everything.
        for ore in Metal::ALL.into_iter().filter_map(Metal::ore) {
            assert_eq!(time(ore, Some(Item::Pick)), stone, "{ore:?}");
        }
        assert!(time(Block::SpruceLog, copper(Tool::Axe)) < time(Block::SpruceLog, Some(Item::Hatchet)));
        assert_eq!(time(Block::Dirt, copper(Tool::Sword)), time(Block::Dirt, None));
    }

    #[test]
    fn blocks_count_as_the_same_whatever_they_are_like() {
        for &block in Block::ALL {
            let item = block.counted_as();
            if let Item::Block(plain) = item {
                assert_eq!(plain.counted_as(), item, "{block:?}");
            }
            // It's kept by that.
            assert_eq!(Item::named(item.name()).map(Item::name), Some(item.name()), "{block:?}");
        }
        for (one, other) in [
            (Block::OpenDoor, Block::Door),
            (Block::ThickIce, Block::IceLayer1),
            (Block::Snow5, Block::Snow1),
            (Block::SpruceCones, Block::SpruceLeaves),
            (Berry::Lingonberry.bush(Bush::Ripe), Berry::Lingonberry.bush(Bush::Young)),
        ] {
            assert_eq!(one.counted_as(), other.counted_as());
        }
        let all_torches = Block::ALL.iter().filter(|b| b.torch().is_some_and(|t| t.kind == TorchKind::Torch));
        assert!(all_torches.map(|b| b.counted_as()).all(|item| item == TorchKind::Torch.item(false)));
    }

    #[test]
    fn grown_clover_gives_hay_and_stays_and_small_clover_is_dug_up() {
        assert_eq!(drops(Block::Clover, IVec3::ZERO, 0), [(Item::Fiber, 18)]);
        assert_eq!(Block::Clover.once_picked(), Some(Block::SmallClover));
        assert_eq!(drops(Block::SmallClover, IVec3::ZERO, 0), [(Item::Block(Block::SmallClover), 1)]);
        assert_eq!(Block::SmallClover.once_picked(), None);
        assert_eq!([Block::Clover, Block::SmallClover].map(Block::is_browsed), [true, false]);
    }

    #[test]
    fn springs_cant_be_broken() {
        assert!(Block::ALL.iter().filter(|b| b.is_spring()).all(|&spring| dig_time(spring) == (f32::INFINITY, None)));
    }

    #[test]
    fn cave_fungi_give_something_to_eat() {
        let given = drops(Block::CaveFungus, IVec3::ZERO, 0);
        assert!(!given.is_empty() && given.iter().all(|(item, count)| item.kcal().is_some() && *count > 0));
    }

    #[test]
    fn earth_stays_what_it_is_when_tilled_and_dug_up() {
        for (ground, tilled, earth) in [
            (Block::Grass, Some(Block::Soil), Block::Dirt),
            (Block::LushGrass, Some(Block::DarkSoil), Block::DarkEarth),
            (Block::DarkEarth, Some(Block::DarkSoil), Block::DarkEarth),
            (Block::SandyLichen, None, Block::Sand),
            (Block::Sand, None, Block::Sand),
        ] {
            assert_eq!(ground.tilled(), tilled, "{ground:?}");
            assert!(tilled.is_none_or(Block::is_tilled), "it can be sown on");
            for dug in tilled.into_iter().chain([ground]) {
                assert_eq!(drops(dug, IVec3::ZERO, 0), [(Item::Block(earth), 1)], "{dug:?}");
            }
        }
    }

    /// What ten of a plant give, each in its own place.
    fn ten_give(block: Block, item: Item) -> u32 {
        let places = (1..=2).flat_map(|x| (-2..=2).map(move |z| IVec3::new(x, 0, z)));
        places.flat_map(|p| drops(block, p, 0)).filter(|d| d.0 == item).map(|d| d.1).sum()
    }

    #[test]
    fn many_plants_give_fiber() {
        for (block, least, most) in [
            (Block::TallGrass1, 0, 0),
            (Block::TallGrass2, 1, 9),
            (Block::TallGrass3, 10, 10),
            (Block::Fireweed, 10, 10),
            (Block::Sedge, 10, 10),
            (Block::Shrub, 10, 10),
            (Block::WildFlax, 20, 20),
            (Block::RipeBarley, 20, 20),
            (Block::Mushroom, 0, 0),
        ] {
            let fiber = ten_give(block, Item::Fiber);
            assert!((least..=most).contains(&fiber), "{block:?} {fiber}");
            assert!(dig_time(block).0 < 0.1, "{block:?} comes out at once");
        }
    }

    #[test]
    fn leaves_give_themselves_or_a_stick_by_chance() {
        for block in [Block::SpruceLeaves, Block::PineLeaves] {
            // In the same place each time, as when they're put back.
            let sticks = (0..300).filter(|&now| {
                let given: Vec<_> = drops(block, IVec3::new(3, 70, -5), now).into_iter().filter(|d| d.1 > 0).collect();
                assert!(given == [(Item::Block(block), 1)] || given == [(Item::Stick, 1)], "{block:?} {given:?}");
                given[0].0 == Item::Stick
            });
            assert!((70..130).contains(&sticks.count()), "{block:?}");
        }
    }

    #[test]
    fn wild_crops_give_their_seeds() {
        for (block, seeds) in [
            (Block::WildTurnip, Item::TurnipSeeds),
            (Block::WildCabbage, Item::CabbageSeeds),
            (Block::WildFlax, Item::FlaxSeeds),
        ] {
            assert_eq!(ten_give(block, seeds), 10, "{block:?}");
            assert!(dig_time(block).0 < 0.1, "{block:?} comes out at once");
        }
    }

    #[test]
    fn only_snow_spares_the_shovel() {
        for snow in (1..=8).map(Block::of_snow).chain([Block::PackedSnow]) {
            assert!(!wears_tools(snow), "{snow:?}");
        }
        for block in [Block::Dirt, Block::Gravel, Block::Mound, Block::LooseDirt, Block::Ice] {
            assert!(wears_tools(block), "{block:?}");
        }
    }
}
