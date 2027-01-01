//! Where things come from that aren't made, for the recipe book: what's dropped by animals, felled, grown, picked or found.
//! Like `methods`, each is of one of a few kinds, and the book has one picture for each kind.

use crate::animals::{Animal, Kind};
use crate::crops::{Bush, Sown};
use crate::young::{GROWN, Life};
use crate::{Block, EggOf, Item, Metal};
use glam::Vec3;
use std::sync::LazyLock;

/// A way to come by something.
#[derive(Clone, PartialEq, Debug)]
pub enum Source {
    /// Each of these gives it: once it's dead, or, if it's an egg, from its nest.
    Animals(Vec<Kind>),
    /// It's part of a tree, and that grows from any of these.
    Trees(&'static [Item]),
    /// It's harvested from what's sown.
    Sown(Sown),
    /// It's in this, which is picked or dug.
    In(Block),
    /// It lies there, or is dug up there.
    Found(Place),
}

/// What to do to get something from where it is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Deed {
    Hunt,
    Fell,
    Sow,
    /// All others are done by hand.
    Harvest,
    Pick,
    Peel,
    /// Off a tree, along with its leaves.
    Break,
    /// Out of a nest.
    Take,
}

impl Deed {
    pub fn name(self) -> &'static str {
        match self {
            Deed::Hunt => "hunt",
            Deed::Fell => "fell",
            Deed::Sow => "sow",
            Deed::Harvest => "harvest",
            Deed::Pick => "pick",
            Deed::Peel => "peel",
            Deed::Break => "break leaves",
            Deed::Take => "take from the nest",
        }
    }

    /// What it's done with, if not by hand.
    pub fn tool(self) -> Option<Item> {
        match self {
            Deed::Hunt => Some(Item::Spear),
            Deed::Fell => Some(Item::Hatchet),
            Deed::Sow => Some(Item::Hoe),
            Deed::Harvest | Deed::Pick | Deed::Peel | Deed::Break | Deed::Take => None,
        }
    }
}

impl Source {
    /// What to do in the end to get this item. Nothing but look, if it just lies there.
    pub fn deed(&self, item: Item) -> Option<Deed> {
        Some(match self {
            Source::Animals(_) if matches!(item, Item::Egg(_)) => Deed::Take,
            Source::Animals(_) => Deed::Hunt,
            Source::Trees(_) if item == Item::BirchBark => Deed::Peel,
            Source::Trees(_) if item == Item::Stick => Deed::Break,
            Source::Trees(_) => Deed::Fell,
            Source::Sown(_) => Deed::Harvest,
            Source::In(block) if block.is_hive() => Deed::Take,
            Source::In(_) => Deed::Pick,
            Source::Found(_) => return None,
        })
    }
}

/// Where to look for something.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Place {
    FarNorth,
    Underground,
    /// Of lakes and rivers.
    Shores,
    DryGround,
    Gravel,
    Woods,
    Snow,
}

impl Place {
    /// As in "Found in the far north."
    pub fn name(self) -> &'static str {
        match self {
            Place::FarNorth => "in the far north",
            Place::Underground => "underground",
            Place::Shores => "by lakes and rivers",
            Place::DryGround => "on dry ground",
            Place::Gravel => "on gravel",
            Place::Woods => "in woods",
            Place::Snow => "in winter",
        }
    }
}

const SPRUCE: Item = Item::Block(Block::SpruceSapling);
const PINE: Item = Item::Block(Block::PineSapling);
const LARCH: Item = Item::Block(Block::LarchSapling);
const BIRCH: Item = Item::Block(Block::BirchSapling);

/// All there are, with what comes of each.
pub static SOURCES: LazyLock<Vec<(Item, Source)>> =
    LazyLock::new(|| Item::all().flat_map(|item| of(item).into_iter().map(move |source| (item, source))).collect());

fn of(item: Item) -> Vec<Source> {
    let animals = Some(animals(item)).filter(|kinds| !kinds.is_empty()).map(Source::Animals);
    let sown = Sown::FIELD.into_iter().find(|&sown| is_grown(item, sown)).map(Source::Sown);
    let trees = trees(item).map(Source::Trees);
    let within = within(item).map(Source::In);
    [animals, trees, sown, within, place(item).map(Source::Found)].into_iter().flatten().collect()
}

/// Which animals it comes from: grown ones, if they give any, or else the oldest that do.
fn animals(item: Item) -> Vec<Kind> {
    if let Item::Egg(of) = item {
        return layers(of);
    }
    let gives = |kind, age| {
        let life = Life { age, ..Life::default() };
        let mut animal = Animal::at(kind, Vec3::ZERO);
        (animal.food, animal.life) = (1.0, life);
        animal.gives().iter().any(|g| g.0 == item && g.1 > 0)
    };
    let all = |age| {
        // Nobody hunts spiders for their thread, and no miners appear in any world by themselves.
        let counts = |kind| !matches!(kind, Kind::CaveSpider | Kind::Skeleton);
        Kind::ALL.into_iter().filter(move |&kind| counts(kind) && gives(kind, age)).collect::<Vec<_>>()
    };
    let ages = [1.0, 0.5, 0.25, 0.1, 0.05, 0.02].map(|share| share * GROWN);
    let mut kinds = ages.into_iter().map(all).find(|kinds| !kinds.is_empty()).unwrap_or_default();
    // Few ever get the better of a dragon: it's only there if nothing else gives it.
    if kinds.iter().any(|&kind| kind != Kind::IceDragon) {
        kinds.retain(|&kind| kind != Kind::IceDragon);
    }
    kinds
}

fn layers(of: EggOf) -> Vec<Kind> {
    match of {
        EggOf::Songbird => Kind::SONGBIRDS.to_vec(),
        EggOf::Jay => vec![Kind::Jay],
        EggOf::Grouse => vec![Kind::Grouse],
        EggOf::Goose => vec![Kind::Goose],
        EggOf::Owl => vec![Kind::Owl],
        EggOf::Eagle => vec![Kind::Eagle],
        EggOf::Dragon => vec![Kind::IceDragon],
    }
}

/// Whether sowing something else gives it.
fn is_grown(item: Item, sown: Sown) -> bool {
    let harvest = sown.stage(3).harvest().unwrap_or_default();
    item.sows().is_none() && harvest[0].0 == item
}

fn trees(item: Item) -> Option<&'static [Item]> {
    Some(match item {
        Item::Block(Block::SpruceLog | Block::ThinSpruceLog) => &[SPRUCE],
        Item::Block(Block::PineLog | Block::ThinPineLog) => &[PINE],
        Item::Block(Block::LarchLog | Block::ThinLarchLog) => &[LARCH],
        // They never get thick.
        Item::Block(Block::ThinBirchLog) | Item::BirchBark => &[BIRCH],
        Item::Stick => &[SPRUCE, PINE, LARCH, BIRCH],
        _ => return None,
    })
}

fn within(item: Item) -> Option<Block> {
    Some(match item {
        Item::Fiber => Block::TallGrass4,
        Item::Grain => Block::TallGrass5,
        Item::TurnipSeeds => Block::WildTurnip,
        Item::CabbageSeeds => Block::WildCabbage,
        Item::FlaxSeeds => Block::WildFlax,
        Item::Berries(berry) => berry.bush(Bush::Ripe),
        Item::Wax | Item::Honey => Block::Hive3,
        _ => return None,
    })
}

fn place(item: Item) -> Option<Place> {
    Some(match item {
        Item::Nugget(Metal::Iron) | Item::Block(Block::IronOre) => Place::FarNorth,
        Item::Nugget(Metal::Copper) | Item::Salt => Place::DryGround,
        Item::Coal => Place::Underground,
        Item::Block(Block::CopperOre | Block::Stone | Block::Granite | Block::Slate | Block::Limestone) => {
            Place::Underground
        }
        Item::Block(Block::Clay | Block::Gravel) | Item::Reeds => Place::Shores,
        Item::Rock => Place::Gravel,
        Item::Mushroom | Item::Block(Block::DeadLog) => Place::Woods,
        Item::Block(Block::Snow1) => Place::Snow,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meat::{Cure, Meat, Piece};
    use glam::IVec3;

    #[test]
    fn animals_are_those_that_give_it() {
        assert_eq!(of(Item::Fur), [Source::Animals(vec![Kind::Bear, Kind::Beaver])]);
        let hide = [Kind::Hare, Kind::Deer, Kind::Wolf, Kind::Sheep, Kind::Moose];
        assert_eq!(of(Item::Hide), [Source::Animals(hide.to_vec())]);
        // Only dragons have those.
        assert_eq!(of(Item::Block(Block::DragonTooth)), [Source::Animals(vec![Kind::IceDragon])]);
        // Miners leave bones too, but aren't what anyone hunts for them.
        let bones = animals(Item::Bone);
        assert!(bones.contains(&Kind::Deer) && !bones.contains(&Kind::Skeleton));
        // Only young fish are that small.
        let fish = |piece| animals(Item::Meat(Meat::Fish(piece), Cure::Raw));
        assert!([Piece::Tiny, Piece::Small].map(fish).iter().all(|kinds| !kinds.is_empty()));
    }

    #[test]
    fn what_is_in_a_block_comes_out_of_it() {
        for (item, source) in SOURCES.iter() {
            let Source::In(block) = source else { continue };
            // Some of it is by chance.
            let gives = |x| crate::digging::drops(*block, IVec3::X * x, 0).iter().any(|d| d.0 == *item && d.1 > 0);
            assert!((0..50).any(gives), "{item:?}");
        }
    }

    #[test]
    fn animals_are_hunted_but_not_for_their_eggs() {
        let deed = |item| of(item)[0].deed(item);
        assert_eq!([Item::Feather, Item::Egg(EggOf::Goose)].map(deed), [Some(Deed::Hunt), Some(Deed::Take)]);
    }

    #[test]
    fn crops_come_from_their_seeds_and_those_from_wild_ones() {
        assert_eq!(of(Item::Turnip), [Source::Sown(Sown::Turnip)]);
        assert_eq!(of(Item::TurnipSeeds), [Source::In(Block::WildTurnip)]);
    }
}
