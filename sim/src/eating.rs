//! How animals get food, each way a single step: what's eaten is taken from where it is, and only that feeds whoever eats
//! it. Where there's nothing, there's `Mouthful::NOTHING`. No other module can make any other `Mouthful`, so nothing is fed by
//! what isn't there.
//!
//! What a small animal eats is often left as it was, as it eats so little of it: see `Kind::uses_up`.

use crate::animals::{Animal, Kind};
use crate::bank::BRANCHES_FEED;
use crate::chunk::ChunkPos;
use crate::ecology::finds;
use crate::feeding::TREE;
use crate::fishing::Line;
use crate::food::Holder;
use crate::forage::eaten_at_once;
use crate::lodges::{GNAWED, Lodge};
use crate::noise::Random;
use crate::populations::Populations;
use crate::regions::real::eats_most;
use crate::{Block, Flat, Inventory, Item, Sim, World};
use glam::IVec3;

/// How many kcal something ate.
#[must_use = "whoever ate it is to be fed"]
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub(crate) struct Mouthful(f32);

impl Mouthful {
    pub const NOTHING: Self = Self(0.0);

    pub fn kcal(self) -> f32 {
        self.0
    }

    pub fn and(self, more: Self) -> Self {
        Self(self.0 + more.0)
    }

    /// Out of nowhere.
    #[cfg(test)]
    pub fn of(kcal: f32) -> Self {
        Self(kcal)
    }
}

/// Where a piece of food is that rats steal, or that's there for tame animals.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Larder {
    /// Which of `Sim::drops`.
    Lying(usize),
    /// Also a chest on a sled.
    Stored(Holder),
    Chest(IVec3),
    Table(IVec3),
}

impl Animal {
    pub(crate) fn eats(&mut self, eaten: Mouthful) {
        self.food = (self.food + self.kind.filled_by(eaten.0)).min(1.0);
    }

    /// The same for a piece of food that it was given: see `Kind::filled_by_piece`.
    pub(crate) fn eats_piece(&mut self, eaten: Mouthful) {
        self.food = (self.food + self.kind.filled_by_piece(eaten.0)).min(1.0);
    }

    /// Eat the cones that it carries.
    pub(crate) fn eat_carried(&mut self) -> Mouthful {
        Mouthful(self.carries.take().filter(|b| b.cones().is_some()).map_or(0.0, Block::worth))
    }

    /// A beaver banks what's more than it wants of what it cut. Returns the rest, which it eats.
    pub(crate) fn bank_rest(&mut self, cut: Mouthful, wants: f32) -> Mouthful {
        let eaten = cut.0.min(wants);
        self.banked += self.kind.counted(cut.0 - eaten);
        Mouthful(eaten)
    }

    /// It eats up to so many kcal of what it banked that isn't on a pile.
    pub(crate) fn eat_banked(&mut self, wanted: f32) -> Mouthful {
        let eaten = self.banked.min(self.kind.counted(wanted));
        self.banked -= eaten;
        Mouthful(eaten / self.kind.counted(1.0))
    }
}

/// All of an animal that was caught is eaten.
pub(crate) fn eat_prey(prey: &mut Animal) -> Mouthful {
    if std::mem::replace(&mut prey.eaten, true) { Mouthful::NOTHING } else { Mouthful(prey.kind.worth(&prey.life)) }
}

/// An animal is given one of these.
pub(crate) fn eat_from_hand(inventory: &mut Inventory, item: Item) -> Mouthful {
    if inventory.take(item, 1) { Mouthful(item.feeds()) } else { Mouthful::NOTHING }
}

/// One that wants so many kcal finds some of what its kind eats that isn't really there: the less is left, the less.
pub(crate) fn eat_unseen(populations: &mut Populations, kind: Kind, at: Flat, wanted: f32) -> Mouthful {
    let found = wanted * finds(populations.left(at, kind));
    Mouthful(populations.take_food(kind, at, found))
}

/// The same for what is there, where nothing walks to it: see `alone`. It gets as much as if it had looked for it all around.
/// What's gone of that is gone here.
pub(crate) fn eat_alone(
    world: &mut World,
    populations: &mut Populations,
    (kind, at): (Kind, Flat),
    wanted: f32,
    random: &mut Random,
) -> Mouthful {
    let Some(food) = eats_most(kind).filter(|food| food.is_seen()) else {
        return eat_unseen(populations, kind, at, wanted);
    };
    let found = wanted * finds(populations.left(at, kind));
    let pos = ChunkPos::of_block(at.x.floor() as i32, at.z.floor() as i32);
    world.graze(pos, food, kind.uses_up() * found, || random.next());
    Mouthful(found)
}

impl Line {
    /// A fish eats what's on the hook.
    pub(crate) fn eat_bait(&mut self) -> Mouthful {
        Mouthful(self.on.take_if(|_| !self.caught).map_or(0.0, |(bait, _)| bait.feeds()))
    }
}

impl World {
    /// Eat a plant that was found, which is then gone if it's `used_up`, or one cone.
    pub(crate) fn eat_plant(&mut self, p: IVec3, used_up: bool) -> Mouthful {
        if !self.has_plant(p, f32::INFINITY) {
            return Mouthful::NOTHING;
        }
        let eaten = Mouthful(eaten_at_once(self.at(p).unwrap_or_default()));
        if used_up {
            self.lose_growth(p, false);
        }
        eaten
    }

    /// Eat the bark of a tree.
    pub(crate) fn eat_bark(&mut self, p: IVec3, used_up: bool) -> Mouthful {
        if !self.has_bark_left(p) {
            return Mouthful::NOTHING;
        }
        if used_up {
            self.lose_growth(p, true);
        }
        Mouthful(TREE)
    }

    /// Eat a block of the branches by a lodge.
    pub(crate) fn eat_branches(&mut self, lodge: &Lodge) -> Mouthful {
        if self.take_branches(lodge) { Mouthful(BRANCHES_FEED) } else { Mouthful::NOTHING }
    }

    /// Eat a cone off a tree or out of a hoard.
    pub(crate) fn eat_cone(&mut self, p: IVec3, used_up: bool) -> Mouthful {
        if self.at(p).and_then(Block::cone_count).is_none() {
            return Mouthful::NOTHING;
        }
        if used_up {
            self.take_cones(p, 1);
        }
        Mouthful(Item::Cone.feeds())
    }
}

impl Sim {
    /// Eat a whole crop.
    pub(crate) fn eat_crop(&mut self, p: IVec3) -> Mouthful {
        let Some(crop) = self.world.at(p).filter(|b| b.is_edible_crop()) else { return Mouthful::NOTHING };
        let left = self.world.left_without(p);
        self.world.set(p, left);
        Mouthful(crop.worth())
    }

    /// Eat a comb out of a nest of bees or a beehive.
    pub(crate) fn eat_comb(&mut self, p: IVec3) -> Mouthful {
        Mouthful(self.take_comb(p) as f32 * Item::Honey.feeds())
    }

    /// Eat from a piece of food, which is then gone if it's `used_up`.
    pub(crate) fn eat_piece(&mut self, larder: Larder, used_up: bool) -> Mouthful {
        let Some(item) = self.piece_in(larder) else { return Mouthful::NOTHING };
        if used_up {
            match larder {
                Larder::Lying(i) => self.lose_drop(i),
                Larder::Stored(holder) => self.lose_stored(holder),
                Larder::Chest(p) => self.lose_from_chest(p),
                Larder::Table(p) => self.lose_from_table(p),
            }
        }
        Mouthful(item.feeds())
    }

    /// What `eat_piece` eats.
    pub(crate) fn piece_in(&self, larder: Larder) -> Option<Item> {
        match larder {
            Larder::Lying(i) => self.drops.get(i).map(|d| d.item),
            Larder::Stored(holder) => self.held_in(holder),
            Larder::Chest(p) => self.chests.get(&p)?.food(),
            Larder::Table(p) => self.tables.get(&p)?.food(),
        }
    }

    /// A beaver gnaws at a trunk, and eats of it once that's through and a stump.
    pub(crate) fn eat_trunk(&mut self, beaver: &mut Animal, p: IVec3) -> Mouthful {
        let was_log = self.world.at(p).is_some_and(Block::is_log);
        // What was on it comes down.
        self.dig_and(beaver, p, |sim, p| sim.world.set(p, Block::Stump));
        let is_through = was_log && self.world.at(p) == Some(Block::Stump);
        if is_through { Mouthful(GNAWED / beaver.kind.filled_by(1.0)) } else { Mouthful::NOTHING }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::food::{Batch, Stored};
    use crate::places::same;
    use crate::{Berry, made};
    use glam::Vec3;

    /// What someone gets who eats there twice, where there's only enough for one.
    fn twice(mut eat: impl FnMut() -> Mouthful) -> Mouthful {
        let first = eat();
        assert_eq!(eat(), Mouthful::NOTHING, "it was eaten");
        first
    }

    #[test]
    fn a_crop_is_eaten_once() {
        let mut sim = made::sim(1, 1);
        let p = sim.world.prepare(0, 0).floor().as_ivec3();
        assert_eq!(sim.eat_crop(p), Mouthful::NOTHING);
        sim.world.set(p - IVec3::Y, Block::Soil);
        sim.world.set(p, Block::Barley1);
        assert_eq!(twice(|| sim.eat_crop(p)), Mouthful(Block::Barley1.worth()));
    }

    #[test]
    fn a_comb_is_only_eaten_if_there_is_a_whole_one() {
        let mut sim = made::sim(1, 1);
        let p = sim.world.prepare(0, 0).floor().as_ivec3();
        sim.world.set(p, Block::Beehive3);
        sim.hives.retain(|h| !same(h.place, p));
        sim.hives.push(crate::bees::Hive { honey: 1.5, ..crate::bees::Hive::built(p) });
        assert_eq!(twice(|| sim.eat_comb(p)), Mouthful(Item::Honey.feeds()));
        // It looks as if there were more.
        sim.world.set(p, Block::Beehive3);
        assert_eq!(sim.eat_comb(p), Mouthful::NOTHING);
    }

    #[test]
    fn cones_are_eaten_one_by_one() {
        let mut sim = made::sim(1, 1);
        let p = sim.world.prepare(0, 0).floor().as_ivec3();
        sim.world.set(p, Block::Cones2);
        let cone = Mouthful(Item::Cone.feeds());
        assert_eq!([false, true].map(|used_up| sim.world.eat_cone(p, used_up)), [cone; 2]);
        assert_eq!(twice(|| sim.world.eat_cone(p, true)), cone);
        let mut squirrel = Animal::at(Kind::Squirrel, Vec3::ZERO);
        squirrel.carries = Some(Block::Cones1);
        assert_eq!(twice(|| squirrel.eat_carried()), cone);
    }

    #[test]
    fn a_piece_of_food_is_eaten_once_wherever_it_is() {
        let mut sim = made::sim(1, 1);
        let p = IVec3::new(0, 100, 0);
        let (item, batch) = (Item::Berries(Berry::Blueberry), Batch { rot: 0.0, count: 1 });
        let mut stored = Stored::new(item);
        stored.pile.add(batch);
        sim.crates.insert(p, stored);
        sim.drops.clear();
        sim.drop_item(item, batch, Vec3::ZERO);
        for larder in [Larder::Lying(0), Larder::Stored(Holder::Block(p))] {
            assert_eq!(sim.eat_piece(larder, false), Mouthful(item.feeds()), "a small one leaves it there");
            assert_eq!(twice(|| sim.eat_piece(larder, true)), Mouthful(item.feeds()), "{larder:?}");
        }
        assert_eq!([Larder::Chest(p), Larder::Table(p)].map(|l| sim.eat_piece(l, true)), [Mouthful::NOTHING; 2]);
        sim.inventory.add(item, 1);
        assert_eq!(twice(|| eat_from_hand(&mut sim.inventory, item)), Mouthful(item.feeds()));
    }

    #[test]
    fn what_a_beaver_banked_is_eaten_once_and_nothing_of_it_is_lost() {
        let mut beaver = Animal::at(Kind::Beaver, Vec3::ZERO);
        assert_eq!((beaver.bank_rest(Mouthful(300.0), 400.0), beaver.banked), (Mouthful(300.0), 0.0));
        let eaten = beaver.bank_rest(Mouthful(1000.0), 400.0);
        assert_eq!(eaten, Mouthful(400.0));
        let banked = twice(|| beaver.eat_banked(1e6));
        assert!((eaten.and(banked).kcal() - 1000.0).abs() < 0.01, "{banked:?}");
    }

    #[test]
    fn prey_is_eaten_once() {
        let mut hare = Animal::at(Kind::Hare, Vec3::ZERO);
        assert_eq!(twice(|| eat_prey(&mut hare)), Mouthful(Kind::Hare.worth(&hare.life)));
    }
}
