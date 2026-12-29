//! What's made in the world rather than by hand: what goes in, where, and what comes out, for the recipe book. It all
//! follows from the rules by which that happens, so there's nothing to keep up to date here.

use crate::hands::FLOUR_PER_DOUGH;
use crate::item::{BURNT, Kinds};
use crate::wool::PIECES;
use crate::{Block, Cure, Group, Item, Metal, Need};
use std::sync::LazyLock;

/// Where or how something is made.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Way {
    Mill,
    Water,
    Fire,
    /// Nowhere in particular: it's the salt in hand that's used, on food that's carried.
    Salt,
    /// On a rack.
    Drying,
    /// On a rack over a fire.
    Smoke,
    /// In a retort or a cast, in the wall of a closed forge with bellows.
    Retort,
    Cast,
    /// From a tame deer with young.
    Deer,
    /// From a tame sheep, and the shears are left.
    Sheep,
}

impl Way {
    pub const ALL: [Self; 10] = [
        Way::Mill,
        Way::Water,
        Way::Fire,
        Way::Salt,
        Way::Drying,
        Way::Smoke,
        Way::Retort,
        Way::Cast,
        Way::Deer,
        Way::Sheep,
    ];

    /// What becomes of an item there, if anything: what it takes besides that, how many of the item, and what comes out.
    fn makes(self, item: Item) -> Option<Made> {
        let one = |gives| Made { count: 1, with: None, gives: vec![(gives, 1)] };
        match self {
            Way::Mill => item.is_grain().then(|| one(Item::Flour)),
            Way::Water => (item == Item::Flour).then(|| Made { count: FLOUR_PER_DOUGH, ..one(Item::Dough) }),
            Way::Fire if let Some((kind, false)) = item.torch() => Some(one(kind.item(true))),
            Way::Fire if item == Item::Flour => {
                let snow = Some((Item::Block(Block::Snow1), 1));
                Some(Made { count: FLOUR_PER_DOUGH, with: snow, ..one(Item::Dough) })
            }
            // What's preserved can be roasted too, but nobody would look for that.
            Way::Fire if matches!(item, Item::Meat(_, cure) if cure != Cure::Raw) => None,
            Way::Fire => {
                let roast = (item.roasted()?, item.roasts_into());
                Some(Made { gives: [roast].into_iter().chain(item.emptied().map(|e| (e, 1))).collect(), ..one(item) })
            }
            Way::Salt => item.salted().map(|salted| Made { with: Some((Item::Salt, 1)), ..one(salted) }),
            Way::Drying => item.dried().map(one),
            Way::Smoke => item.smoked().map(one),
            Way::Retort => item.chars_into().map(|n| Made { gives: vec![(Item::Charcoal, n)], ..one(item) }),
            Way::Cast => item.melts_into().map(|metal: Metal| {
                let charcoal = metal.needs_charcoal().then_some((Item::Charcoal, 1));
                Made { with: charcoal, ..one(Item::Ingot(metal)) }
            }),
            Way::Deer => item.vessel().map(|vessel| one(Item::Milk(vessel))),
            Way::Sheep => (item == Item::Shears)
                .then(|| Made { gives: vec![(Item::Wool, PIECES), (Item::Shears, 1)], ..one(item) }),
        }
    }
}

#[derive(PartialEq)]
struct Made {
    count: u32,
    with: Option<(Item, u32)>,
    gives: Vec<(Item, u32)>,
}

/// Something that's made in the world.
#[derive(Clone, PartialEq, Debug)]
pub struct Method {
    pub group: Group,
    pub way: Way,
    pub needs: Vec<(Need, u32)>,
    /// What it's for comes first, and then what's left over.
    pub gives: Vec<(Item, u32)>,
}

impl Method {
    /// What it's for.
    pub fn makes(&self) -> (Item, u32) {
        self.gives[0]
    }
}

/// All there are.
pub static METHODS: LazyLock<Vec<Method>> = LazyLock::new(|| Way::ALL.into_iter().flat_map(methods).collect());

fn methods(way: Way) -> Vec<Method> {
    // Things of which the same is made are alternatives.
    let mut all: Vec<(Vec<Item>, Made)> = Vec::new();
    for item in Item::all().filter(|&i| is_carried(i)) {
        let Some(made) = way.makes(item) else { continue };
        match all.iter_mut().find(|(_, other)| *other == made) {
            Some((items, _)) => items.push(item),
            None => all.push((vec![item], made)),
        }
    }
    let method = |(items, made): (Vec<Item>, Made)| Method {
        group: group(made.gives[0].0),
        way,
        needs: [(any(items), made.count)].into_iter().chain(made.with.map(|(i, n)| (Need::One(i), n))).collect(),
        gives: made.gives,
    };
    all.into_iter().map(method).collect()
}

/// Whether it's ever carried as it is, unlike a candle on a wall.
fn is_carried(item: Item) -> bool {
    !matches!(item, Item::Block(block) if block.as_carried() != block)
}

/// Any of these.
fn any(items: Vec<Item>) -> Need {
    if let [item] = items[..] {
        return Need::One(item);
    }
    let is_same = |kinds: &&&Kinds| kinds.items.len() == items.len() && items.iter().all(|i| kinds.items.contains(i));
    if let Some(kinds) = BURNT.iter().find(is_same) {
        return Need::Any(kinds);
    }
    // They're only made once.
    let name = items.iter().map(|i| i.name()).collect::<Vec<_>>().join(" or ").leak();
    Need::Any(Box::leak(Box::new(Kinds { name, items: items.leak() })))
}

/// Where to look for something.
fn group(item: Item) -> Group {
    match item {
        _ if item.torch().is_some() => Group::Tools,
        Item::Block(Block::Pot) => Group::Home,
        Item::Block(_) => Group::Building,
        Item::Rawhide | Item::Leather | Item::Wool => Group::Clothes,
        _ if item.keeps().is_some() => Group::Food,
        _ => Group::Tools,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::torches::TorchKind;

    fn of(item: Item) -> Vec<&'static Method> {
        METHODS.iter().filter(|m| m.makes().0 == item).collect()
    }

    #[test]
    fn iron_takes_charcoal_and_copper_does_not() {
        let [iron] = of(Item::Ingot(Metal::Iron))[..] else { panic!("one way") };
        assert_eq!((iron.way, iron.needs[1]), (Way::Cast, (Need::One(Item::Charcoal), 1)));
        assert_eq!(iron.needs[0].0.items(), [Item::Nugget(Metal::Iron), Item::Block(Block::IronOre)]);
        assert_eq!(of(Item::Ingot(Metal::Copper))[0].needs.len(), 1);
        assert!(of(Item::Ingot(Metal::Titanium)).is_empty());
    }

    #[test]
    fn steel_takes_only_iron_ingots() {
        let [steel] = of(Item::Ingot(Metal::Steel))[..] else { panic!("one way") };
        assert_eq!((steel.way, &steel.needs[..]), (Way::Cast, &[(Need::One(Item::Ingot(Metal::Iron)), 1)][..]));
    }

    #[test]
    fn any_log_makes_charcoal() {
        let makes: Vec<_> = of(Item::Charcoal).iter().map(|m| (m.needs[0].0.name(), m.makes().1)).collect();
        assert_eq!(makes, [("any thick log", 2), ("any thin log", 1)]);
    }

    #[test]
    fn hides_become_leather_in_two_steps() {
        let steps = [Item::Rawhide, Item::Leather].map(|item| (of(item)[0].way, of(item)[0].needs[0].0));
        assert_eq!(steps, [(Way::Drying, Need::One(Item::Hide)), (Way::Smoke, Need::One(Item::Rawhide))]);
    }

    #[test]
    fn cheese_leaves_what_the_milk_was_in() {
        let gives: Vec<_> = of(Item::Cheese).iter().map(|m| m.gives.clone()).collect();
        let pot = Item::Block(Block::Pot);
        assert_eq!(gives, [vec![(Item::Cheese, 1), (pot, 1)], vec![(Item::Cheese, 2), (Item::Bucket, 1)]]);
    }

    #[test]
    fn torches_and_candles_are_lit_from_the_one_that_is_carried() {
        for kind in TorchKind::ALL {
            let [lit] = of(kind.item(true))[..] else { panic!("one way") };
            assert_eq!((lit.way, &lit.needs[..]), (Way::Fire, &[(Need::One(kind.item(false)), 1)][..]));
        }
    }

    #[test]
    fn nothing_takes_what_is_never_carried() {
        for method in METHODS.iter() {
            assert!(method.needs.iter().flat_map(|n| n.0.items()).all(|&i| is_carried(i)), "{method:?}");
        }
    }

    #[test]
    fn every_way_makes_something() {
        for way in Way::ALL {
            assert!(METHODS.iter().any(|m| m.way == way), "{way:?}");
        }
    }
}
