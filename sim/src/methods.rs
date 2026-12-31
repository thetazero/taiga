//! What's made in the world rather than by hand: what goes in, where, and what comes out, for the recipe book. All of
//! that follows from the rules by which it happens. Only `Method::how`, which tells players what to do, has to be kept up to
//! date with them.

use crate::charcoal::CHARS_AT;
use crate::hands::FLOUR_PER_DOUGH;
use crate::item::{BURNT, Kinds};
use crate::wool::PIECES;
use crate::{Block, Group, Item, Metal, Need};
use std::sync::LazyLock;

/// Where or how something is made.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Way {
    Mill,
    Water,
    Fire,
    /// In a pot of water over a fire.
    Boiling,
    /// Nowhere in particular: it's the salt in hand that's used, on food that's carried.
    Salt,
    /// On a rack.
    Drying,
    /// On a rack over a fire.
    Smoke,
    /// In a retort or a cast, in the wall of a closed forge with bellows: see `FORGE`.
    Retort,
    Cast,
    /// From a tame deer with young.
    Deer,
    /// From a tame sheep, and the shears are left.
    Sheep,
}

/// How to build one. Its edges matter: without them, all of its sides are out in the cold.
const FORGE: &str =
    "Build a cube of clay, 3 blocks wide, around a campfire. In the middle of its sides go bellows, a forge door and";

impl Way {
    pub const ALL: [Self; 11] = [
        Way::Mill,
        Way::Water,
        Way::Fire,
        Way::Boiling,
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
            Way::Water if item == Item::Block(Block::Pot) => Some(one(Item::Block(Block::PotOfWater))),
            Way::Water => (item == Item::Flour).then(|| Made { count: FLOUR_PER_DOUGH, ..one(Item::Dough) }),
            Way::Fire if let Some((kind, false)) = item.torch() => Some(one(kind.item(true))),
            Way::Fire if item == Item::Flour => {
                let snow = Some((Item::Block(Block::Snow1), 1));
                Some(Made { count: FLOUR_PER_DOUGH, with: snow, ..one(Item::Dough) })
            }
            Way::Fire => {
                let roast = (item.roasted()?, item.roasts_into());
                Some(Made { gives: [roast].into_iter().chain(item.emptied().map(|e| (e, 1))).collect(), ..one(item) })
            }
            Way::Boiling => item.boiled().map(one),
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

    /// All that make the same in the same way, this one too: of thin logs, say, and not only of thick ones.
    pub fn alike(&self) -> impl Iterator<Item = &'static Method> {
        METHODS.iter().filter(|other| (other.way, other.makes().0) == (self.way, self.makes().0))
    }

    /// What to do, for players.
    pub fn how(&self) -> String {
        let made = self.makes().0;
        match self.way {
            Way::Mill => "Right-click a hand mill with grain. If an axle turns the mill, leave the grain in it.".into(),
            Way::Water if made == Item::Block(Block::PotOfWater) => {
                "Right-click water with a pot in hand. Or put the pot down, and right-click it with snow in hand.".into()
            }
            Way::Water => "Right-click water with flour in hand.".into(),
            Way::Fire if made.torch().is_some() => {
                "Right-click a burning campfire with it, or a torch or candle that's lit.".into()
            }
            Way::Fire if made == Item::Dough => {
                "Right-click a burning campfire with flour in hand. It melts the snow that you carry.".into()
            }
            Way::Fire => "Right-click a burning campfire with it.".into(),
            Way::Boiling => {
                "Put a pot of water on a burning campfire, and right-click it with the food. It's done once the water boils."
                    .into()
            }
            Way::Salt => "Right-click with salt in hand. Each time, it salts one piece of food that you carry.".into(),
            Way::Drying => "Hang it on a rack for half a day. Under a roof, it also dries while it rains.".into(),
            Way::Smoke => {
                "Hang it on a rack over a burning campfire. The thicker the smoke, the sooner it's done.".into()
            }
            Way::Retort => format!(
                "{FORGE} a retort. Put logs in the retort, light the fire, shut the door, and pump the bellows until it's \
                 {CHARS_AT}°C."
            ),
            Way::Cast => {
                let melts_at = match made {
                    Item::Ingot(metal) => metal.melts_at().unwrap_or_default(),
                    _ => 0.0,
                };
                // It's too hot for one who pumps by hand.
                let blow = match made {
                    Item::Ingot(Metal::Steel) => "let a fast axle drive the bellows",
                    _ => "pump the bellows",
                };
                format!(
                    "{FORGE} a cast. Fill the cast, light the fire, shut the door, and {blow} until it's {melts_at}°C."
                )
            }
            Way::Deer => "Right-click a tame deer with it. She gives milk while she's fed and has young.".into(),
            Way::Sheep => "Right-click a tame, grown sheep with shears. Its wool grows back while it's fed.".into(),
        }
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

/// One or the other, with the words that all of them end in only once.
fn either(names: &[&str]) -> String {
    let words: Vec<Vec<&str>> = names.iter().map(|name| name.split(' ').collect()).collect();
    let shortest = words.iter().map(Vec::len).min().unwrap_or(0);
    let ends_alike = |n: &usize| words.iter().all(|w| w[w.len() - n..] == words[0][words[0].len() - n..]);
    // Something is left of each.
    let same = (1..shortest).take_while(ends_alike).last().unwrap_or(0);
    let starts: Vec<_> = words.iter().map(|w| w[..w.len() - same].join(" ")).collect();
    let end = words.first().map_or(&[][..], |w| &w[w.len() - same..]);
    [starts.join(" or ")].iter().map(String::as_str).chain(end.iter().copied()).collect::<Vec<_>>().join(" ")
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
    let name = either(&items.iter().map(|i| i.name()).collect::<Vec<_>>()).leak();
    Need::Any(Box::leak(Box::new(Kinds { name, items: items.leak() })))
}

/// Where to look for something.
fn group(item: Item) -> Group {
    match item {
        _ if item.torch().is_some() => Group::Tools,
        Item::Block(Block::Pot | Block::PotOfWater) => Group::Home,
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
    fn what_names_end_in_is_said_once() {
        assert_eq!(either(&["raw jay egg noodles", "dried jay egg noodles"]), "raw or dried jay egg noodles");
        assert_eq!(either(&["grain", "dried grain"]), "grain or dried grain");
        assert_eq!(either(&["pot", "bucket"]), "pot or bucket");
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
    fn what_is_made_the_same_way_of_something_else_is_alike() {
        let alike = |item| of(item)[0].alike().map(|m| m.needs[0].0.name()).collect::<Vec<_>>();
        assert_eq!(alike(Item::Charcoal), ["any thick log", "any thin log"]);
        // At water, and in a fire.
        assert_eq!((of(Item::Dough).len(), alike(Item::Dough).len()), (2, 1));
    }

    #[test]
    fn what_to_do_says_how_hot_it_has_to_get() {
        let how = |item| of(item)[0].how();
        assert!(how(Item::Charcoal).ends_with("pump the bellows until it's 400°C."));
        assert!(how(Item::Ingot(Metal::Copper)).ends_with("pump the bellows until it's 1085°C."));
        assert!(how(Item::Ingot(Metal::Steel)).ends_with("let a fast axle drive the bellows until it's 1600°C."));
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
