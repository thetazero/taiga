//! Traps for small animals: a flat stone that a stick holds up, over a piece of food. One is set for as long as there's
//! bait in it, which is in `Sim::crates`. What's small enough to get under the stone and eats that goes for it as it does
//! for its other food, and knocks the stick over. It's left there dead, and the bait is gone, so the trap has to be set
//! again.

use crate::animals::{Animal, Kind, SMELLS_FOOD};
use crate::food::Holder;
use crate::paths::{Aim, Through, center};
use crate::places::PlaceSet;
use crate::species::Food;
use crate::torus::near;
use crate::{Block, Item, Point, Sim, Sound};
use glam::{IVec3, Vec3};

/// The widest and the highest that fits under the stone, in blocks.
const FITS: (f32, f32) = (0.4, 0.6);
/// How far from the middle of a trap its bait is taken, in blocks.
const TAKES_FROM: f32 = 0.55;
/// How far above or below that it can be, in blocks.
const TAKES_WITHIN: f32 = 1.0;
/// How fast animals go to bait, in blocks per second.
const GOES: f32 = 1.5;
/// This many layers of snow keep the stone from falling, and hide the bait.
const SNOWED_IN: u8 = 5;

impl Food {
    /// Whether an item is some of it, that can lie under a trap.
    fn is_bait_of(self, item: Item) -> bool {
        match self {
            Food::Greens => matches!(item, Item::Fiber | Item::Mushroom | Item::DriedMushroom),
            Food::Berries => matches!(item, Item::Berries(_) | Item::DriedBerries(_)),
            Food::Crops => item.is_from_crop(),
            Food::Bark { .. } => item == Item::BirchBark,
            // Nothing that's in a pot, or runs.
            Food::Stores => item.keeps().is_some() && item.can_hang(),
            _ => false,
        }
    }
}

impl Kind {
    /// Whether it goes into a trap for an item.
    pub(crate) fn takes_bait(self, item: Item) -> bool {
        let (width, height) = self.size();
        let fits = width <= FITS.0 && height <= FITS.1;
        fits && self.species().eats.iter().any(|food| food.is_bait_of(item))
    }
}

impl Item {
    /// Whether anything goes into a trap for it.
    pub(crate) fn baits_traps(self) -> bool {
        Kind::ALL.into_iter().any(|kind| kind.takes_bait(self))
    }
}

impl Block {
    /// Whether it's a trap, set or not.
    pub fn is_trap(self) -> bool {
        matches!(self, Block::Trap | Block::SetTrap)
    }
}

impl Sim {
    /// Whether there's a trap that's set with something that a kind of animal eats.
    fn tempts(&self, p: IVec3, kind: Kind) -> bool {
        self.world.at(p) == Some(Block::SetTrap)
            && self.world.buried(p) < SNOWED_IN
            && self.crates.get(&p).is_some_and(|stored| kind.takes_bait(stored.item))
    }

    /// The traps around an animal that it would go into.
    pub(crate) fn traps_near(&self, kind: Kind, at: Point) -> PlaceSet<IVec3> {
        let here = at.floor().as_ivec3();
        let is_near = |p: &IVec3| at.distance(p.as_vec3() + 0.5) < SMELLS_FOOD;
        self.crates.keys().copied().filter(|p| is_near(p) && self.tempts(*p, kind)).map(|p| near(p, here)).collect()
    }

    /// Get to a trap, if there's a way to one that it would go into: how an animal moves.
    pub(crate) fn go_for_bait(&mut self, animal: &mut Animal) -> Option<Vec3> {
        let (kind, at) = (animal.kind, animal.pos);
        if self.finds_way(animal, Aim::Store, (Through::Nothing, false), || self.traps_near(kind, at)) != Some(true) {
            return None;
        }
        if self.is_trapped(animal) { Some(Vec3::ZERO) } else { Some(animal.walk(&self.world, GOES)) }
    }

    /// Have the trap that an animal was on its way to fall on it, if it's there. Returns whether it did.
    pub(crate) fn is_trapped(&mut self, animal: &mut Animal) -> bool {
        let Some(p) = animal.route.as_ref().filter(|r| r.aim == Aim::Store).and_then(|r| r.end()) else { return false };
        let to = center(p) - animal.pos;
        if to.with_y(0.0).length() > TAKES_FROM || to.y.abs() > TAKES_WITHIN || !self.tempts(p, animal.kind) {
            return false;
        }
        animal.turn_to(to.with_y(0.0));
        animal.health = 0.0;
        self.lose_stored(Holder::Block(p));
        self.block_noise(Sound::Place, Block::Trap, p);
        self.make_noise(Sound::Strike, animal.middle());
        true
    }

    /// Set a trap that bait was put in, or let it down if there's none left.
    pub(crate) fn set_trap(&mut self, holder: Holder) {
        let Holder::Block(p) = holder else { return };
        let Some(is) = self.world.at(p).filter(|block| block.is_trap()) else { return };
        let becomes = if self.crates.contains_key(&p) { Block::SetTrap } else { Block::Trap };
        if is != becomes {
            self.world.set(p, becomes);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::food::{Batch, Stored};
    use crate::made;
    use crate::{Berry, Cure, Meat};

    /// A hungry animal, two blocks from a trap with this in it.
    fn by_trap(kind: Kind, bait: Item) -> (Sim, Animal, IVec3) {
        let mut sim = made::sim(1, 1);
        let mut animal = Animal::at(kind, sim.player.pos);
        animal.food = 0.1;
        let p = animal.pos.floor().as_ivec3() + IVec3::X * 2;
        sim.world.set(p, Block::Trap);
        let mut stored = Stored::new(bait);
        stored.pile.add(Batch { rot: 0.0, count: 1 });
        sim.crates.insert(p, stored);
        sim.set_trap(Holder::Block(p));
        (sim, animal, p)
    }

    /// Whether it's caught within ten seconds.
    fn is_caught(sim: &mut Sim, animal: &mut Animal) -> bool {
        (0..600).any(|_| {
            sim.ticks += 1;
            sim.animals.looks.set(0);
            sim.tick_prey(animal, &[]);
            animal.is_dead()
        })
    }

    #[test]
    fn food_from_crops_is_bait_for_what_eats_crops() {
        let baits: Vec<_> = Item::all().filter(|item| Food::Crops.is_bait_of(*item)).collect();
        assert_eq!(baits.len(), 4, "{baits:?}");
        for item in [Item::Grain, Item::DriedGrain, Item::Turnip, Item::Cabbage] {
            assert!(baits.contains(&item), "{item:?}");
        }
    }

    #[test]
    fn small_animals_go_for_what_they_eat() {
        let takers = |item: Item| Kind::ALL.into_iter().filter(|k| k.takes_bait(item)).collect::<Vec<_>>();
        use Kind::*;
        assert_eq!(takers(Item::Turnip), [Hare, Rat, Chipmunk, Grouse, Jay]);
        assert_eq!(takers(Item::Berries(Berry::Raspberry)), [Rat, Chipmunk, Grouse, Jay]);
        assert_eq!(takers(Item::BirchBark), [Hare]);
        assert_eq!(takers(Item::Meat(Meat::Game, Cure::Raw)), [Rat]);
        assert!([Item::Rock, Item::Hide, Item::Honey, Item::Rotten].into_iter().all(|item| !item.baits_traps()));
    }

    #[test]
    fn a_trap_catches_one_and_has_to_be_set_again() {
        for kind in [Kind::Rat, Kind::Hare, Kind::Chipmunk] {
            let (mut sim, mut animal, p) = by_trap(kind, Item::Turnip);
            assert_eq!(sim.world.at(p), Some(Block::SetTrap));
            assert!(is_caught(&mut sim, &mut animal), "{kind:?}");
            assert_eq!((sim.world.at(p), sim.crates.len()), (Some(Block::Trap), 0), "{kind:?}");
            let mut other = Animal::at(kind, sim.player.pos);
            other.food = 0.1;
            assert!(!is_caught(&mut sim, &mut other), "{kind:?}");
        }
    }

    #[test]
    fn a_trap_does_nothing_to_who_does_not_want_the_bait() {
        let (mut sim, mut hare, _) = by_trap(Kind::Hare, Item::Meat(Meat::Game, Cure::Raw));
        assert!(!is_caught(&mut sim, &mut hare), "hares don't eat meat");
        let (mut sim, mut deer, _) = by_trap(Kind::Deer, Item::Turnip);
        assert!(!is_caught(&mut sim, &mut deer), "it's too big");
        let (mut sim, mut rat, _) = by_trap(Kind::Rat, Item::Turnip);
        rat.food = 1.0;
        assert!(!is_caught(&mut sim, &mut rat), "it's fed");
    }

    #[test]
    fn bait_is_not_lost_with_the_trap() {
        let dug: fn(&mut Sim, IVec3) = |sim, p| drop(sim.gather(p - IVec3::Y, Block::Dirt));
        let washed_away: fn(&mut Sim, IVec3) = |sim, p| sim.world.set(p, Block::Water);
        let loosened: fn(&mut Sim, IVec3) = |sim, p| sim.world.loosen(p);
        for (how, goes) in [("dug", dug), ("washed away", washed_away), ("loosened", loosened)] {
            let (mut sim, _, p) = by_trap(Kind::Rat, Item::Turnip);
            goes(&mut sim, p);
            sim.spoil_food(1.0);
            sim.drop_broken();
            assert!(!sim.world.at(p).is_some_and(Block::is_trap), "{how}");
            for item in [Item::Turnip, Item::Block(Block::Trap)] {
                let count: u32 = sim.drops.iter().filter(|d| d.item == item).map(|d| d.batch.count).sum();
                assert_eq!(count, 1, "{item:?} {how}");
            }
        }
    }

    #[test]
    fn traps_are_not_put_on_loose_snow() {
        for (floor, holds) in
            [(Block::Dirt, true), (Block::PackedSnow, true), (Block::Snow, false), (Block::Snow3, false)]
        {
            assert_eq!(Block::Trap.lies_on(floor), holds, "{floor:?}");
        }
        assert!(Block::Rug.lies_on(Block::Snow));
    }

    #[test]
    fn deep_snow_keeps_a_trap_from_falling() {
        let (mut sim, _, p) = by_trap(Kind::Rat, Item::Turnip);
        for (layers, tempts) in [(0, true), (SNOWED_IN - 1, true), (SNOWED_IN, false)] {
            sim.world.bury(p, layers);
            assert_eq!(sim.tempts(p, Kind::Rat), tempts, "{layers}");
        }
    }
}
