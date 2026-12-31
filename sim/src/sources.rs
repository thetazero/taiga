//! Where things come from that are in the world by themselves, and what's done with them besides making things, for the recipe
//! viewer. What gives something follows from the rules by which blocks break and animals are cut up. Only where to look for it is
//! written down here.

use crate::animals::{Animal, Kind};
use crate::hands::{dig_time, drops};
use crate::hash::HashMap;
use crate::item::ICE;
use crate::methods::METHODS;
use crate::wood::Wood;
use crate::young::Life;
use crate::{Berry, Block, Cure, EggOf, Item, Meat, Metal, RECIPES};
use glam::{IVec3, Vec3};
use std::sync::LazyLock;

/// How often each block is broken to find out what it may give, as some of that is by chance.
const TRIES: i32 = 64;
/// How old young animals are, in years, that are cut up to find out what only they give.
const YOUNG: [f32; 4] = [0.6, 0.3, 0.1, 0.0];

/// What gives something.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Source {
    Block(Block),
    Animal(Kind),
}

impl Source {
    pub fn name(self) -> &'static str {
        match self {
            Source::Block(block) => block.name(),
            Source::Animal(kind) => kind.name(),
        }
    }

    /// The tool of stone that helps to get this from it, if any does.
    pub fn tool(self, item: Item) -> Option<Item> {
        match self {
            // It's peeled off.
            Source::Block(_) if item == Item::BirchBark => None,
            Source::Block(block) => dig_time(block).1.and_then(|(tool, _)| tool.of_stone()),
            Source::Animal(_) => Some(Item::Knife),
        }
    }
}

/// Whether someone can make it, by hand or in the world.
pub fn is_made(item: Item) -> bool {
    RECIPES.iter().any(|r| r.makes.0 == item) || METHODS.iter().any(|m| m.makes().0 == item)
}

/// All that's in the world by itself and that nobody can make, in the order of items.
pub fn found_items() -> impl Iterator<Item = Item> {
    static FOUND: LazyLock<Vec<Item>> =
        LazyLock::new(|| Item::all().filter(|&item| !is_made(item) && !sources(item).is_empty()).collect());
    FOUND.iter().copied()
}

/// All that gives something without anyone having made it: first what gives the most of it.
pub fn sources(item: Item) -> &'static [Source] {
    static ALL: LazyLock<HashMap<Item, Vec<Source>>> = LazyLock::new(find_all);
    ALL.get(&item).map_or(&[], Vec::as_slice)
}

/// What a block gives each time that it's broken, without what there's none of.
fn tries(block: Block) -> impl Iterator<Item = Vec<(Item, u32)>> {
    let given = move |i: i32| drops(block, IVec3::new(i, i * 7, i * 13), i as u32 * 31);
    (0..TRIES).map(move |i| given(i).into_iter().filter(|g| g.1 > 0).collect())
}

fn find_all() -> HashMap<Item, Vec<Source>> {
    let mut all: HashMap<Item, Vec<(Source, u32)>> = HashMap::default();
    let mut add = |item: Item, source: Source, count: u32| {
        let of_it = all.entry(item).or_default();
        match of_it.iter_mut().find(|s| s.0 == source) {
            Some((_, most)) => *most = count.max(*most),
            None => of_it.push((source, count)),
        }
    };
    for &block in Block::ALL.iter().filter(|&&b| is_found(b)) {
        tries(block).flatten().for_each(|(item, count)| add(item, Source::Block(block), count));
    }
    // These are got in other ways than by breaking a block, or only `gather` knows how many it gives.
    for bark in [Block::BirchLog, Block::ThinBirchLog] {
        add(Item::BirchBark, Source::Block(bark), 1);
    }
    for ice in [Block::Ice, Block::ThickIce] {
        add(ICE, Source::Block(ice), 1);
    }
    // Nests of all birds look the same.
    for nest in Block::ALL.iter().filter(|b| b.is_nest() && !b.is_dragon_nest() && b.eggs() == Some(1)) {
        let of_birds = EggOf::ALL.into_iter().filter(|of| *of != EggOf::Dragon);
        of_birds.for_each(|of| add(Item::Egg(of), Source::Block(*nest), 1));
    }
    let given = |kind, years: Option<f32>| {
        let mut animal = Animal::at(kind, Vec3::ZERO);
        animal.life = years.map_or_else(Life::default, Life::aged);
        animal.gives().into_iter().filter(|g| g.1 > 0)
    };
    for kind in Kind::ALL {
        given(kind, None).for_each(|(item, count)| add(item, Source::Animal(kind), count));
    }
    let young = Kind::ALL.into_iter().flat_map(|kind| YOUNG.map(|years| (kind, years)));
    let young: Vec<_> = young.flat_map(|(kind, years)| given(kind, Some(years)).map(move |g| (g, kind))).collect();
    let from_grown: Vec<Item> = all.keys().copied().collect();
    for ((item, count), kind) in young.into_iter().filter(|((item, _), _)| !from_grown.contains(item)) {
        let of_it: &mut Vec<_> = all.entry(item).or_default();
        if of_it.iter().all(|s| s.0 != Source::Animal(kind)) {
            of_it.push((Source::Animal(kind), count));
        }
    }
    let sorted = |mut of_it: Vec<(Source, u32)>| {
        of_it.sort_by_key(|s| std::cmp::Reverse(s.1));
        of_it.into_iter().map(|s| s.0).collect()
    };
    all.into_iter().map(|(item, of_it)| (item, sorted(of_it))).collect()
}

/// What grows if this is sown: what it looks like when it's ripe, and what that gives.
pub fn harvest(item: Item) -> Option<(Block, Vec<(Item, u32)>)> {
    let ripe = item.sows()?.stage(3);
    Some((ripe, ripe.harvest()?))
}

/// Whether it's there by itself, or grows from what's sown. Of those that only differ in how much there is of something, it's one.
fn is_found(block: Block) -> bool {
    let is_more = block.nth(Block::Snow2, Block::Snow7).is_some()
        || block.eggs().is_some_and(|eggs| eggs != 1)
        || block.combs().is_some_and(|combs| combs != 1)
        || block.cones().is_some_and(|cones| cones != 1);
    let is_part = block.is_grass_top() || block.snowy_grass().is_some() || block.upright() != block;
    // The same tree or bush at another time.
    let is_same = block.is_twigs() || matches!(block.bush(), Some((_, crate::Bush::Unhealthy | crate::Bush::Dead)));
    let is_unripe = block.is_crop() && !block.is_ripe_crop();
    let is_placed = block.lone().is_some()
        || block.ice_layers().is_some()
        || block.is_tilled()
        || block.in_engine()
        || block.is_trophy()
        || block.ingots().is_some()
        || is_made(Item::Block(block.as_carried()));
    // There's none in the ground yet.
    let is_missing = Metal::ALL.into_iter().any(|m| m.melts_at().is_none() && m.ore() == Some(block));
    // Nor are these anywhere yet.
    let is_missing = is_missing || block.loot().is_some() || block == Block::PaleLantern;
    !(is_more || is_part || is_same || is_unripe || is_placed || is_missing || block.is_spring())
}

/// What to look up for a block: what's carried of it, as an item. If it's never carried itself, like pebbles, that's what it gives:
/// the first of what it always does, or else of what it may.
pub fn item_of(block: Block) -> Item {
    let itself = Item::Block(block.upright().as_carried());
    // Only `gather` knows what that gives.
    if matches!(block, Block::ThinIce | Block::Ice | Block::ThickIce) {
        return ICE;
    }
    let tries: Vec<_> = tries(block).collect();
    let gives = |given: &Vec<(Item, u32)>, item| given.iter().any(|g| g.0 == item);
    if tries.iter().any(|given| gives(given, itself)) {
        return itself;
    }
    let ever = || tries.iter().flatten().map(|g| g.0);
    ever().find(|&item| tries.iter().all(|given| gives(given, item))).or_else(|| ever().next()).unwrap_or(itself)
}

/// Where to look for something that's in the world by itself, or how to get it.
pub fn found(item: Item) -> Option<&'static str> {
    Some(match item {
        Item::Stick => "Sticks fall from trees. Leaves, branches and stumps give some too.",
        Item::Rock => "Pebbles lie on open ground, most of them on gravel.",
        Item::Fiber => "Cut from grass, clover, flowers and shrubs, and from the webs of cave spiders.",
        Item::Reeds => "They stand in patches on soft ground at the water's edge.",
        Item::BirchBark => "Peel it off the foot of a birch with the right button. It grows back.",
        Item::Mushroom => "They grow on the forest floor, and on the ground of dark caves.",
        Item::Berries(Berry::Blueberry) => "They ripen on bushes that grow in moss.",
        Item::Berries(Berry::Lingonberry) => "They ripen on bushes that grow in lichen, on dry ground.",
        Item::Berries(Berry::Raspberry) => "They ripen on bushes that grow in grass.",
        Item::Grain => "Some of the grass that's going to seed is wild barley. Sow it to get more.",
        Item::Salt => "Rock salt sticks out of the ground here and there in the lowlands.",
        Item::Coal => "It's in flat seams in the rock, most of it under bogs, and more toward the south.",
        Item::Turnip | Item::Cabbage | Item::Flax => "Sow its seeds on tilled soil, and wait until it's ripe.",
        Item::TurnipSeeds | Item::CabbageSeeds | Item::FlaxSeeds => {
            "The wild plant grows in patches in the grass until winter. Ripe crops give more seeds."
        }
        Item::Hide | Item::Fur => "Cut up a dead animal to get it.",
        Item::Bone => "Cut up a dead animal to get some.",
        Item::Fat => "Cut up a dead animal that has some. Deer, sheep, moose and bears have more if they're well fed.",
        Item::Feather => "Cut up a dead bird to get some. There are some in the nests of geese too.",
        Item::Meat(Meat::Game(_), Cure::Raw) => "Cut up a dead animal to get it. Big animals give big pieces.",
        Item::Meat(Meat::Fish(_), Cure::Raw) => "Catch fish with a rod or a spear. Big fish give big pieces.",
        Item::Egg(EggOf::Goose) => "Geese lay them in nests, and tame ones in their beds.",
        Item::Egg(EggOf::Dragon) => "Ice dragons lay one at a time in their nests, high up in the far north.",
        Item::Egg(_) => "Birds lay them in nests.",
        Item::Honey | Item::Wax => "Bees nest on big trees near flowers, or in a hive. They're angry if it's taken.",
        Item::Cone => "They hang among the needles of big trees. Squirrels hoard some.",
        Item::Rotten => "Any food becomes this when it's kept for too long.",
        Item::Nugget(Metal::Copper) => "They lie on dry ground, in some regions more than in others.",
        Item::Nugget(Metal::Iron) => "They lie on the ground in the far north, and in craters.",
        Item::Block(block) => return where_found(block),
        _ => return None,
    })
}

fn where_found(block: Block) -> Option<&'static str> {
    let grows = |wood| match wood {
        Wood::Spruce => "They grow in deep soil that's neither dry nor soaked.",
        Wood::Pine => "They grow in dry, sandy or thin soil.",
        Wood::Larch => "They grow in wet, poor soil, as in bogs.",
        Wood::Birch => "They grow in rich soil with a lot of light.",
        Wood::Dead => "Dead trees stand here and there among the others.",
    };
    Some(match block {
        Block::Water => "It's in rivers, lakes and the ocean.",
        Block::IceLayer1 => "Cut it from water that froze.",
        Block::Snow1 => "It falls when it's cold.",
        Block::Stone | Block::Slate | Block::Limestone => "The rock under the soil is in layers of these.",
        Block::Granite => "It came up through other rock here and there. Boulders are made of it.",
        Block::Gravel => "It's on banks, under cliffs and high up in the mountains.",
        Block::Dirt => "It's nearly everywhere, under grass, moss and needles.",
        Block::DarkEarth => "Rich soil, under lush grass. There's more of it near rivers.",
        Block::Sand => "It's where the ground is dry and poor.",
        Block::Mud => "It's on banks, at the bottom of water, and in bogs.",
        Block::Clay => "It's on banks, at the bottom of water, and deep under wet soil.",
        Block::Antlers => "Cut up a dead, grown moose to get them.",
        Block::DragonTooth => "Cut up a dead ice dragon to get them.",
        Block::CopperOre => "It's in veins in the rock. Look for them where nuggets lie on the ground.",
        Block::IronOre => "It's in thick veins in the rock of the far north, and in craters.",
        Block::SpruceLog | Block::ThinSpruceLog | Block::SpruceLeaves => grows(Wood::Spruce),
        Block::PineLog | Block::ThinPineLog | Block::PineLeaves => grows(Wood::Pine),
        Block::LarchLog | Block::ThinLarchLog => grows(Wood::Larch),
        Block::BirchLog | Block::ThinBirchLog => grows(Wood::Birch),
        Block::DeadLog => grows(Wood::Dead),
        _ if block.is_sapling() => "They sprout near full-grown trees of their kind.",
        Block::SmallClover => {
            "It grows in patches in the grass. Once it's cut, dig up what's left to plant it elsewhere."
        }
        _ if block.bush().is_some() => "Dig up a bush to plant it elsewhere.",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whatever_is_found_says_where() {
        let all = Item::all().filter(|&item| !sources(item).is_empty());
        let silent: Vec<_> = all.filter(|&item| found(item).is_none()).collect();
        assert!(silent.is_empty(), "{silent:?}");
    }

    #[test]
    fn everything_but_blocks_is_made_or_found() {
        // Nobody can melt the last metals yet, and what miners left is nowhere yet.
        let is_missing = |item: Item| match item {
            Item::Nugget(metal) | Item::Ingot(metal) => metal.melts_at().is_none(),
            _ => matches!(item, Item::MinersHelmet | Item::WeakPotion),
        };
        let lost: Vec<_> = Item::all()
            .filter(|&item| !matches!(item, Item::Block(_)) && !is_missing(item))
            .filter(|&item| !is_made(item) && found(item).is_none())
            .collect();
        assert!(lost.is_empty(), "{lost:?}");
        let nowhere = |metal| sources(Item::Block(metal)).is_empty();
        assert!(nowhere(Block::TitaniumOre) && !nowhere(Block::IronOre));
    }

    #[test]
    fn what_gives_something_is_not_made() {
        assert_eq!(sources(Item::Salt), [Source::Block(Block::RockSalt)]);
        assert_eq!(sources(Item::Egg(EggOf::Dragon)), [Source::Block(Block::DragonNest1)]);
        assert!(sources(Item::Fur).contains(&Source::Animal(Kind::Bear)));
        assert_eq!(sources(Item::Block(Block::Antlers)), [Source::Animal(Kind::Moose)]);
        assert_eq!(sources(Item::Block(Block::DragonTooth)), [Source::Animal(Kind::IceDragon)]);
        assert!(sources(Item::Block(Block::Planks)).is_empty());
        assert!(!sources(Item::Egg(EggOf::Goose)).iter().any(|s| matches!(s, Source::Block(b) if b.is_small_bed())));
    }

    #[test]
    fn a_block_that_is_never_carried_is_looked_up_as_what_it_gives() {
        for (block, item) in [
            (Block::CopperNugget, Item::Nugget(Metal::Copper)),
            (Block::Pebbles, Item::Rock),
            (Block::Sticks, Item::Stick),
            (Block::CoalSeam, Item::Coal),
            (Block::RockSalt, Item::Salt),
            (Block::Mushroom, Item::Mushroom),
            (Block::Reeds, Item::Reeds),
            (Block::Ice, ICE),
            // It only gives grain at times.
            (Block::TallGrass5, Item::Fiber),
            (Block::RipeTurnip, Item::Turnip),
            // Those are carried, though leaves may give a stick instead.
            (Block::SpruceLeaves, Item::Block(Block::SpruceLeaves)),
            (Block::LitCampfire, Item::Block(Block::Campfire)),
            (Block::Water, Item::Block(Block::Water)),
        ] {
            assert_eq!(item_of(block), item, "{block:?}");
        }
    }

    #[test]
    fn whatever_gives_something_can_be_looked_up() {
        let blocks = Item::all().flat_map(sources).filter_map(|source| match source {
            Source::Block(block) => Some(*block),
            Source::Animal(_) => None,
        });
        let lost: Vec<_> = blocks.filter(|&b| found(item_of(b)).is_none() && !is_made(item_of(b))).collect();
        assert!(lost.is_empty(), "{lost:?}");
    }

    #[test]
    fn a_pick_helps_with_salt_and_a_knife_with_animals() {
        let of = |item: Item| sources(item)[0].tool(item);
        assert_eq!([Item::Salt, Item::Hide, Item::BirchBark].map(of), [Some(Item::Pick), Some(Item::Knife), None]);
    }

    #[test]
    fn seeds_give_a_harvest() {
        let (ripe, gives) = harvest(Item::TurnipSeeds).expect("they're sown");
        assert!(ripe == Block::RipeTurnip && gives[0].0 == Item::Turnip);
        assert!(harvest(Item::Turnip).is_none());
    }
}
