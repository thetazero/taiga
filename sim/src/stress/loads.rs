//! What presses on ice and rails: whatever moves around. It's no more while something jumps or lands. Nothing else feels
//! weight.

use crate::animals::{Animal, Kind};
use crate::boats::Boat;
use crate::body::{Body, columns_between};
use crate::hash::HashMap;
use crate::item::Item;
use crate::kills::Grip;
use crate::places::Places;
use crate::players::Someone;
use crate::sleds::Sled;
use crate::walker;
use crate::{Block, Inventory, Point, Sim, World};
use glam::IVec3;

/// The weight of a player, without what they carry.
const BODY: f32 = 8.0;
/// What's lighter than this, like a songbird, weighs on nothing. A stick weighs as much.
const LIGHTEST: f32 = 0.05;

/// What something touches with its weight.
pub(crate) enum Footing {
    /// Whatever is under these, by how much of them is over each.
    Under(Vec<Body>),
    /// These cells, or what's under them if they only lie there. Each bears as much.
    In(Vec<IVec3>),
    /// It's in the air, or something else carries it, and weighs more for that.
    Nothing,
}

/// Something that moves around. To have it weigh on ice and rails, implement this and add it to
/// `Sim::each_heavy`.
pub(crate) trait Heavy {
    /// With all that it carries.
    fn heaviness(&self) -> f32;
    fn footing(&self, world: &World) -> Footing;
    /// Where it was a tick ago, and is now.
    fn went(&self) -> [Point; 2];
}

impl Heavy for Someone<'_> {
    fn heaviness(&self) -> f32 {
        self.inventory.weight_with_body()
    }

    fn footing(&self, _: &World) -> Footing {
        match self.player.chair {
            Some(chair) => Footing::In(vec![chair]),
            None if self.player.seated || self.player.aboard => Footing::Nothing,
            None => Footing::Under(vec![self.player.body()]),
        }
    }

    fn went(&self) -> [Point; 2] {
        [self.player.previous_pos, self.player.pos]
    }
}

impl Heavy for Sled {
    fn heaviness(&self) -> f32 {
        self.weight()
    }

    fn footing(&self, world: &World) -> Footing {
        if !self.kind.has_wheels() || world.on_rails(self.pos).is_none() {
            return Footing::Under(vec![self.body()]);
        }
        // Long ones are on two of them.
        let on = if self.kind.couples() { self.wheels(world).to_vec() } else { vec![self.pos] };
        Footing::In(on.into_iter().filter_map(|wheels| Some(world.on_rails(wheels)?.cell)).collect())
    }

    fn went(&self) -> [Point; 2] {
        [self.previous_pos, self.pos]
    }
}

impl Heavy for Boat {
    fn heaviness(&self) -> f32 {
        self.weight()
    }

    fn footing(&self, _: &World) -> Footing {
        if self.on_ground { Footing::Under(self.bodies().into_iter().map(|b| b.1).collect()) } else { Footing::Nothing }
    }

    fn went(&self) -> [Point; 2] {
        [self.previous_pos, self.pos]
    }
}

impl Heavy for Animal {
    fn heaviness(&self) -> f32 {
        self.weight()
    }

    fn footing(&self, _: &World) -> Footing {
        if self.eaten || self.airborne > 0.0 {
            Footing::Nothing
        } else if self.kind == Kind::CaveSpider && !self.is_dead() {
            // It holds on to walls and ceilings as well.
            Footing::In(vec![(self.middle() + -self.crawl.up).floor().as_ivec3()])
        } else {
            Footing::Under(vec![self.body()])
        }
    }

    fn went(&self) -> [Point; 2] {
        [self.previous_pos, self.pos]
    }
}

/// What all that moves around presses on, in this tick.
#[derive(Default)]
pub(crate) struct Loads {
    /// How much is on each block.
    pub blocks: Places<IVec3, f32>,
    /// And on rails, by what's on wheels. The block under them bears that too.
    pub rails: Places<IVec3, f32>,
    /// For each thing that got to another cell, the blocks under it.
    pub stepped_on: Vec<Vec<IVec3>>,
}

impl Loads {
    fn add(&mut self, world: &World, thing: &dyn Heavy, footing: Footing) {
        let weight = thing.heaviness();
        let on: Vec<(IVec3, f32)> = match footing {
            Footing::Under(bodies) => bodies.iter().flat_map(|body| body.rests_on(world)).collect(),
            Footing::In(cells) => cells.into_iter().map(|p| (p, 1.0)).collect(),
            Footing::Nothing => return,
        };
        let all: f32 = on.iter().map(|on| on.1).sum();
        let [from, to] = thing.went();
        let mut under = Vec::new();
        for (p, part) in on {
            let weight = weight * part / all;
            if world.at(p).is_some_and(|b| b.rails().is_some()) {
                *self.rails.entry(p).or_default() += weight;
            }
            let Some(p) = world.bears(p) else { continue };
            *self.blocks.entry(p).or_default() += weight;
            under.push(p);
        }
        if from.floor() != to.floor() {
            self.stepped_on.push(under);
        }
    }
}

impl Inventory {
    /// The weight of a player who carries this.
    pub(crate) fn weight_with_body(&self) -> f32 {
        BODY + self.weight()
    }
}

impl Kind {
    /// The weight of a grown one, and of a dragon that has just hatched: about a tenth of what they weigh in kg, as a
    /// player does.
    fn weight(self) -> f32 {
        match self {
            Kind::GreatTit | Kind::Warbler | Kind::Chaffinch | Kind::Robin => 0.002,
            Kind::Bat => 0.002,
            Kind::Jay => 0.01,
            Kind::Rat | Kind::Chipmunk | Kind::Squirrel => 0.03,
            Kind::Perch => 0.05,
            Kind::Grouse | Kind::Owl => 0.1,
            Kind::Hare | Kind::Goose | Kind::Salamander => 0.4,
            Kind::Eagle => 0.5,
            Kind::Salmon => 0.7,
            Kind::Pike | Kind::Beetle => 0.8,
            Kind::Beaver | Kind::CaveSpider => 2.0,
            // Light for how big it is, as it flies.
            Kind::IceDragon => 4.0,
            Kind::Wolf => 4.5,
            Kind::Deer => 10.0,
            Kind::Bear => 25.0,
            Kind::FrostWalker => walker::weight(),
        }
    }
}

impl Animal {
    /// Its weight, by how big it is, with the log in its mouth.
    fn weight(&self) -> f32 {
        let log = self.carries.map_or(0.0, |log| Item::Block(log).weight());
        self.kind.weight() * self.life.size(self.kind).powi(3) * self.formed() + log
    }
}

/// Whether what's on a block presses on the one under it: on snow, rails, rugs and beds of animals.
fn only_lies(block: Block) -> bool {
    let is_loose = block.is_solid() || block.is_snow() || block.is_plant();
    !block.holds() && (is_loose || block.rails().is_some() || block == Block::Rug || block.is_animal_bed())
}

impl World {
    /// The block that has to bear what's on a cell.
    fn bears(&self, mut p: IVec3) -> Option<IVec3> {
        loop {
            match self.at(p)? {
                block if block.holds() => return Some(p),
                block if only_lies(block) => p.y -= 1,
                _ => return None,
            }
        }
    }

    /// Whether there's ice or rails that may break under a body, maybe with snow or plants on them. It's a lot faster to tell
    /// than what the body rests on.
    fn may_give_way(&self, body: &Body) -> bool {
        let (lo, hi) = body.cells();
        let gives_way = |mut p: IVec3| loop {
            match self.at(p) {
                Some(block) if block == Block::Ice || block.rails().is_some() => return true,
                Some(block) if block.is_snow() || only_lies(block) => p.y -= 1,
                _ => return false,
            }
        };
        // Its feet may be in that cell, or on top of the next.
        columns_between(lo, hi).any(|(x, z)| [lo.y, lo.y - 1].into_iter().any(|y| gives_way(IVec3::new(x, y, z))))
    }
}

impl Sim {
    /// All that moves around and has a weight.
    fn each_heavy(&self, mut each: impl FnMut(&dyn Heavy, Footing)) {
        let world = &self.world;
        let mut add = |thing: &dyn Heavy, on: &dyn Heavy| {
            if thing.heaviness() >= LIGHTEST {
                each(thing, on.footing(world));
            }
        };
        self.those_up().for_each(|p| add(&p, &p));
        self.sleds.iter().for_each(|s| add(s, s));
        self.boats.iter().for_each(|b| add(b, b));
        // What a dragon has in its claws weighs on what that stands on.
        let animals = &self.animals.all;
        let held = |a: &Animal| a.kill.filter(|k| k.grip == Grip::Held).map(|k| k.tag);
        let holders: HashMap<u32, &Animal> = animals.iter().filter_map(|a| Some((held(a)?, a))).collect();
        for a in animals {
            let holder = holders.get(&a.tag).filter(|_| a.is_dead() && !a.eaten);
            add(a, holder.copied().unwrap_or(a));
        }
    }

    /// What it all presses on.
    #[cfg(test)]
    pub(crate) fn loads(&self) -> Loads {
        let mut loads = Loads::default();
        self.each_heavy(|thing, footing| loads.add(&self.world, thing, footing));
        loads
    }

    /// The same, without what only rests on what never breaks, as nearly all does.
    pub(crate) fn loads_that_strain(&self) -> Loads {
        let mut loads = Loads::default();
        self.each_heavy(|thing, footing| {
            let strains = match &footing {
                Footing::Under(bodies) => bodies.iter().any(|body| self.world.may_give_way(body)),
                Footing::In(_) => true,
                Footing::Nothing => false,
            };
            if strains {
                loads.add(&self.world, thing, footing);
            }
        });
        loads
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kills::Kill;
    use crate::made;
    use crate::sleds::SledKind;
    use crate::spiders::put_at;
    use crate::young::Life;
    use glam::Vec3;

    const BASE: IVec3 = IVec3::new(0, 120, 0);

    #[test]
    fn no_animal_weighs_less_than_its_meat() {
        for kind in Kind::ALL {
            let life = Life::default();
            let (meat, count) = kind.meat(&life);
            let (meat, all) = (meat.weight() * count as f32, kind.weight() * life.size(kind).powi(3));
            assert!(meat < all * 1.01, "{kind:?} {meat} {all}");
        }
    }

    /// A world with these blocks high up in the air.
    fn world_with(blocks: &[([i32; 3], Block)]) -> World {
        let mut world = made::world(1, 2);
        world.prepare(0, 0);
        blocks.iter().for_each(|&(p, block)| world.set(BASE + IVec3::from(p), block));
        world
    }

    fn sled(at: [f32; 3], wheels: bool) -> Sled {
        let pos = BASE.as_vec3() + Vec3::from(at) + Vec3::Y * crate::body::GAP;
        if wheels { Sled::cart_at(pos, 0.0) } else { Sled::at(pos, 0.0) }
    }

    /// How much of a thing's weight is on each of the blocks.
    fn parts(world: &World, thing: &dyn Heavy) -> Vec<([i32; 3], f32)> {
        let mut loads = Loads::default();
        loads.add(world, thing, thing.footing(world));
        let part = |(p, weight): (&IVec3, &f32)| (crate::torus::off(*p, BASE).to_array(), weight / thing.heaviness());
        let mut parts: Vec<_> = loads.blocks.iter().map(part).collect();
        parts.sort_by_key(|part| part.0);
        parts
    }

    #[test]
    fn it_is_shared_by_how_much_is_on_each() {
        let world = world_with(&[([0, 0, 0], Block::Planks), ([1, 0, 0], Block::Planks)]);
        assert_eq!(parts(&world, &sled([0.5, 1.0, 0.5], false)), [([0, 0, 0], 1.0)]);
        let between = parts(&world, &sled([1.0, 1.0, 0.5], false));
        assert!(between.len() == 2 && between.iter().all(|b| (b.1 - 0.5).abs() < 0.01), "{between:?}");
        // All of it is on what there is.
        let edge = parts(&world, &sled([0.5, 1.0, 1.2], false));
        assert!(edge.len() == 1 && (edge[0].1 - 1.0).abs() < 0.01, "{edge:?}");
        assert!(parts(&world, &sled([0.5, 1.5, 0.5], false)).is_empty(), "it's in the air");
    }

    #[test]
    fn snow_and_rails_pass_it_on() {
        let world = world_with(&[([0, 0, 0], Block::Planks), ([0, 1, 0], Block::of_snow(4))]);
        assert_eq!(parts(&world, &sled([0.5, 1.25, 0.5], false)), [([0, 0, 0], 1.0)]);
        let world = world_with(&[([0, 0, 0], Block::Planks), ([0, 1, 0], Block::Rails)]);
        assert_eq!(parts(&world, &sled([0.5, 1.0 + crate::rails::RAIL, 0.5], true)), [([0, 0, 0], 1.0)]);
    }

    #[test]
    fn whoever_floats_in_snow_weighs_on_the_block_of_it_that_its_feet_are_in() {
        let snowy = |y| ([0, y, 0], Block::Snow);
        let world = world_with(&[([0, 0, 0], Block::Planks), snowy(1), snowy(2)]);
        let bear = Animal::at(Kind::Bear, BASE.as_vec3() + Vec3::new(0.5, 1.9, 0.5));
        let parts = parts(&world, &bear);
        assert!(parts.len() == 1 && parts[0].0 == [0, 1, 0] && (parts[0].1 - 1.0).abs() < 0.01, "{parts:?}");
    }

    #[test]
    fn players_weigh_what_they_carry_too() {
        let mut inventory = Inventory::default();
        assert_eq!(inventory.weight_with_body(), BODY);
        inventory.add(Item::Block(Block::Stone), 2);
        assert_eq!(inventory.weight_with_body(), BODY + 2.0 * Item::Block(Block::Stone).weight());
    }

    #[test]
    fn what_is_on_the_same_block_adds_up() {
        let world = world_with(&[([0, 0, 0], Block::Planks), ([0, 1, 0], Block::Rails)]);
        let cart = sled([0.5, 1.0 + crate::rails::RAIL, 0.5], true);
        let mut loads = Loads::default();
        (0..2).for_each(|_| loads.add(&world, &cart, cart.footing(&world)));
        assert_eq!(loads.blocks.get(&BASE), Some(&(2.0 * cart.weight())));
        assert_eq!(loads.rails.get(&(BASE + IVec3::Y)), Some(&(2.0 * cart.weight())));
    }

    #[test]
    fn cars_weigh_on_the_rails_under_their_axles() {
        let along = |z: i32| [([0, 0, z], Block::Planks), ([0, 1, z], Block::Rails)];
        let world = world_with(&(-2..=2).flat_map(along).collect::<Vec<_>>());
        let mut car = sled([0.5, 1.0 + crate::rails::RAIL, 0.5], true);
        car.kind = SledKind::TrainCar;
        assert_eq!(parts(&world, &car), [([0, 0, -1], 0.5), ([0, 0, 1], 0.5)]);
    }

    #[test]
    fn animals_weigh_by_how_big_they_are() {
        let aged = |kind, years| {
            let mut animal = Animal::at(kind, Vec3::ZERO);
            animal.life = Life::aged(years);
            animal.weight()
        };
        assert!(aged(Kind::Deer, 0.0) < 0.5 * aged(Kind::Deer, 3.0));
        assert!(aged(Kind::IceDragon, 100.0) > 3.0 * aged(Kind::Bear, 5.0));
        let mut beaver = Animal::at(Kind::Beaver, Vec3::ZERO);
        let alone = beaver.weight();
        beaver.carries = Some(Block::SpruceLog);
        assert_eq!(beaver.weight(), alone + Item::Block(Block::SpruceLog).weight());
    }

    #[test]
    fn spiders_weigh_on_the_wall_that_they_hold_on_to() {
        let world = world_with(&[([0, 0, 0], Block::Stone)]);
        for (cell, up) in [([1, 0, 0], Vec3::X), ([0, -1, 0], Vec3::NEG_Y), ([0, 1, 0], Vec3::Y)] {
            let spider = put_at(&world, BASE + IVec3::from(cell), up, Life::aged(5.0));
            assert_eq!(parts(&world, &spider), [([0, 0, 0], 1.0)], "{up}");
        }
    }

    #[test]
    fn what_a_dragon_holds_weighs_on_what_that_stands_on() {
        let mut sim = made::sim(1, 2);
        sim.world = world_with(&[([0, 0, 0], Block::Stone)]);
        let on = BASE.as_vec3() + Vec3::new(0.5, 1.0 + crate::body::GAP, 0.5);
        let mut deer = Animal::at(Kind::Deer, on);
        (deer.tag, deer.health) = (2, 0.0);
        let mut dragon = Animal::at(Kind::IceDragon, on);
        let both = dragon.weight() + deer.weight();
        let weighs = |sim: &Sim| sim.loads().blocks.get(&BASE).copied();
        for grip in [Grip::Lies, Grip::Held] {
            dragon.kill = Some(Kill { grip, ..Kill::of(&deer) });
            sim.animals.all = vec![deer.clone(), dragon.clone()];
            assert!((weighs(&sim).unwrap() - both).abs() < 0.01);
        }
        sim.animals.all[1].airborne = 1.0;
        assert_eq!(weighs(&sim), None, "it flies off with it");
    }

    #[test]
    fn songbirds_weigh_on_nothing() {
        let mut sim = made::sim(1, 2);
        sim.world = world_with(&[([0, 0, 0], Block::SpruceLeaves)]);
        let on = BASE.as_vec3() + Vec3::new(0.5, 1.0 + crate::body::GAP, 0.5);
        for (kind, weighs) in [(Kind::Robin, false), (Kind::Owl, true)] {
            let mut bird = Animal::at(kind, on);
            bird.life = Life::aged(5.0);
            sim.animals.all = vec![bird];
            assert_eq!(sim.loads().blocks.get(&BASE).is_some(), weighs, "{kind:?}");
        }
    }

    #[test]
    fn only_what_is_on_ice_or_rails_strains_anything() {
        let snowy = Block::of_snow(4);
        let cases: [(&[Block], f32, bool); 7] = [
            (&[Block::Planks], 1.0, false),
            (&[Block::Planks, snowy], 1.25, false),
            (&[Block::Ice], 1.0, true),
            (&[Block::Ice, snowy], 1.25, true),
            (&[Block::Ice, Block::Snow, snowy], 2.25, true),
            (&[Block::Planks, Block::Rails], 1.0 + crate::rails::RAIL, true),
            (&[Block::Ice, Block::Planks], 2.0, false),
        ];
        for (blocks, up, strains) in cases {
            let mut sim = made::sim(1, 2);
            let column: Vec<_> = blocks.iter().enumerate().map(|(y, &block)| ([0, y as i32, 0], block)).collect();
            sim.world = world_with(&column);
            sim.animals.all = vec![Animal::at(Kind::Deer, BASE.as_vec3() + Vec3::new(0.9, up, 0.5))];
            // Not what the player is on, elsewhere.
            let here = |on: &Places<IVec3, f32>| {
                let at = |(p, weight): (&IVec3, &f32)| (crate::torus::off(*p, BASE).to_array(), *weight);
                on.iter().map(at).filter(|([x, _, z], _)| (*x, *z) == (0, 0)).collect::<Vec<_>>()
            };
            let [all, some] = [sim.loads(), sim.loads_that_strain()].map(|on| [here(&on.blocks), here(&on.rails)]);
            assert_eq!(all[0].len(), 1, "it's on {blocks:?}");
            assert_eq!(some, if strains { all } else { [vec![], vec![]] }, "{blocks:?}");
        }
    }
}
