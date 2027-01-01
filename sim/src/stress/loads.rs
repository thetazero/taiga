//! What presses on ice and rails: players, sleds, boats and big animals, each by its own weight, whatever else is there. It's
//! no more while something jumps or lands. Nothing else feels weight.

use crate::animals::{Animal, Kind};
use crate::boats::Boat;
use crate::body::{Body, columns_between};
use crate::ice::UNNOTICED;
use crate::item::Item;
use crate::places::same;
use crate::players::Someone;
use crate::sleds::Sled;
use crate::walker;
use crate::{Block, Inventory, Point, Sim, World};
use glam::IVec3;

/// The weight of a player, without what they carry.
const BODY: f32 = 8.0;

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
            return Footing::Under(self.bodies().collect());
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
        if self.eaten || self.airborne > 0.0 { Footing::Nothing } else { Footing::Under(vec![self.body()]) }
    }

    fn went(&self) -> [Point; 2] {
        [self.previous_pos, self.pos]
    }
}

/// An animal, and how heavy the player on it is.
struct Ridden<'a>(&'a Animal, f32);

impl Heavy for Ridden<'_> {
    fn heaviness(&self) -> f32 {
        self.0.heaviness() + self.1
    }

    fn footing(&self, world: &World) -> Footing {
        self.0.footing(world)
    }

    fn went(&self) -> [Point; 2] {
        self.0.went()
    }
}

/// What one thing presses on, in this tick.
pub(crate) struct Load {
    /// How much of it is on each block.
    pub blocks: Vec<(IVec3, f32)>,
    /// And on rails, if it's on wheels. The block under them bears that too.
    pub rails: Vec<(IVec3, f32)>,
    /// Whether it got to another cell.
    pub steps: bool,
}

impl Load {
    /// None if it's on nothing.
    fn of(world: &World, thing: &dyn Heavy, footing: Footing) -> Option<Self> {
        let weight = thing.heaviness();
        // On a block that sticks out of the ice around it, that doesn't bear anything.
        let is_over_ice = |p: IVec3, body: &Body| world.is_over_ice(p, body.pos.y);
        let on: Vec<(IVec3, f32, bool)> = match footing {
            Footing::Under(bodies) => {
                let mut on = Vec::new();
                for body in &bodies {
                    on.extend(
                        body.rests_on(&world.chunks).into_iter().map(|(p, part)| (p, part, is_over_ice(p, body))),
                    );
                }
                on
            }
            Footing::In(cells) => cells.into_iter().map(|p| (p, 1.0, false)).collect(),
            Footing::Nothing => return None,
        };
        let all: f32 = on.iter().map(|on| on.1).sum();
        let [from, to] = thing.went();
        let mut load = Self { blocks: Vec::new(), rails: Vec::new(), steps: from.floor() != to.floor() };
        for (p, part, is_over_ice) in on {
            let weight = weight * part / all;
            if world.at(p).is_some_and(|b| b.rails().is_some()) {
                press(&mut load.rails, p, weight);
            }
            if let Some(p) = world.bears(p).filter(|&under| !is_over_ice && !world.is_on_post(p, under)) {
                press(&mut load.blocks, p, weight);
            }
        }
        Some(load)
    }
}

/// More of the same thing may be on the same block.
fn press(on: &mut Vec<(IVec3, f32)>, p: IVec3, weight: f32) {
    match on.iter_mut().find(|(at, _)| same(*at, p)) {
        Some((_, all)) => *all += weight,
        None => on.push((p, weight)),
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
            Kind::GreatTit | Kind::Warbler | Kind::Chaffinch | Kind::Robin => 0.02,
            Kind::Bat => 0.002,
            Kind::Jay => 0.01,
            Kind::Chipmunk => 0.03,
            Kind::Rat => 0.07,
            Kind::Owl => 0.1,
            Kind::Squirrel | Kind::Perch => 0.12,
            Kind::Grouse => 0.2,
            Kind::Hare => 0.5,
            Kind::Goose | Kind::Salamander => 0.4,
            Kind::Eagle => 0.5,
            Kind::Salmon => 0.7,
            Kind::Pike | Kind::Beetle => 0.8,
            Kind::Beaver | Kind::CaveSpider => 2.0,
            // Light for how big it is, as it flies.
            Kind::IceDragon => 4.0,
            Kind::Wolf => 4.5,
            Kind::Deer => 10.0,
            Kind::Sheep => 6.0,
            Kind::Bear => 25.0,
            Kind::Moose => 40.0,
            Kind::FrostWalker => walker::weight(),
            // Bones and a pickaxe.
            Kind::Skeleton => 1.0,
        }
    }

    /// Whether any of them weigh so much that ice may break. Only dragons get bigger than when they're grown.
    fn may_be_heavy(self) -> bool {
        self == Kind::IceDragon || self.weight() > UNNOTICED
    }
}

impl Animal {
    /// Its weight, by how big it is, with the log in its mouth.
    pub(crate) fn weight(&self) -> f32 {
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
    /// Whether what's on a cell weighs on a post under it, by rails or a rug on that, and not on the ice around it.
    fn is_on_post(&self, p: IVec3, under: IVec3) -> bool {
        let mut between = (under.y + 1..=p.y).filter_map(|y| self.at(p.with_y(y)));
        let is_post = |block: Block| block.is_level() && self.is_iced_with(under, block);
        between.any(|block| !block.is_snow()) && self.at(under).is_some_and(is_post)
    }

    /// The block that has to bear what's on a cell.
    fn bears(&self, mut p: IVec3) -> Option<IVec3> {
        loop {
            match self.at(p)? {
                block if block.holds() || self.is_iced_with(p, block) => return Some(p),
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
                Some(block) if self.around(p, block) == Some(Block::Ice) => return true,
                Some(block) if block.is_snow() || only_lies(block) => p.y -= 1,
                _ => return false,
            }
        };
        // Its feet may be in that cell, or on top of the next.
        columns_between(lo, hi).any(|(x, z)| [lo.y, lo.y - 1].into_iter().any(|y| gives_way(IVec3::new(x, y, z))))
    }
}

impl Sim {
    /// All that's so heavy that ice or rails may break under it. There are thousands of animals, and hardly any are.
    fn each_heavy(&self, mut each: impl FnMut(&dyn Heavy)) {
        self.those_up().for_each(|p| each(&p));
        self.entities.sleds.iter().for_each(|s| each(s));
        self.entities.boats.iter().for_each(|b| each(b));
        let animals = self.entities.animals.iter().filter(|a| a.kind.may_be_heavy() && a.weight() > UNNOTICED);
        let riders: Vec<_> = self.those_up().filter_map(|p| Some((p.player.rides?, p.heaviness()))).collect();
        animals.for_each(|a| match riders.iter().find(|r| r.0 == a.life.id) {
            Some(&(_, weight)) => each(&Ridden(a, weight)),
            None => each(a),
        });
    }

    /// What each of those presses on, without those that are only on what never breaks, as nearly all are.
    pub(crate) fn loads_that_strain(&self) -> Vec<Load> {
        let (world, mut loads) = (&self.world, Vec::new());
        self.each_heavy(|thing| {
            let footing = thing.footing(world);
            let strains = match &footing {
                Footing::Under(bodies) => bodies.iter().any(|body| world.may_give_way(body)),
                Footing::In(_) => true,
                Footing::Nothing => false,
            };
            if strains {
                loads.extend(Load::of(world, thing, footing));
            }
        });
        loads
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made;
    use crate::ranks::Sorts;
    use crate::sleds::SledKind;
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
        let load = Load::of(world, thing, thing.footing(world)).expect("it's not in the air");
        let part = |(p, weight): &(IVec3, f32)| (crate::torus::off(*p, BASE).to_array(), weight / thing.heaviness());
        let mut parts: Vec<_> = load.blocks.iter().map(part).collect();
        parts.sort_by_rank(|part| part.0);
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
    fn rails_bear_what_is_on_them_and_so_does_the_block_below() {
        let world = world_with(&[([0, 0, 0], Block::Planks), ([0, 1, 0], Block::Rails)]);
        let cart = sled([0.5, 1.0 + crate::rails::RAIL, 0.5], true);
        let load = Load::of(&world, &cart, cart.footing(&world)).unwrap();
        assert_eq!(load.blocks, [(BASE, cart.weight())]);
        assert_eq!(load.rails, [(BASE + IVec3::Y, cart.weight())]);
    }

    #[test]
    fn rails_break_once_under_two_that_are_too_heavy() {
        let mut sim = made::sim(1, 2);
        sim.world = world_with(&[([0, 0, 0], Block::Planks), ([0, 1, 0], Block::Rails)]);
        let rails = BASE + IVec3::Y;
        let load = || Load { blocks: Vec::new(), rails: vec![(rails, 1000.0)], steps: false };
        let before = sim.noises.len();
        sim.strain_rails(&[load(), load()]);
        assert_eq!(sim.world.at(rails), Some(Block::Air));
        assert_eq!(sim.noises.len() - before, 1);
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

    /// A sim where each of these is on a block of this.
    fn all_on(block: Block, animals: Vec<Animal>) -> Sim {
        let mut sim = made::sim(1, 2);
        sim.world = world_with(&[([0, 0, 0], block)]);
        sim.entities.animals = animals.into();
        sim
    }

    /// One that's grown, on top of that.
    fn grown(kind: Kind) -> Animal {
        let mut animal = Animal::at(kind, BASE.as_vec3() + Vec3::new(0.5, 1.0 + crate::body::GAP, 0.5));
        animal.life = Life::aged(5.0);
        animal
    }

    #[test]
    fn only_big_animals_strain_ice() {
        for kind in Kind::ALL {
            let animal = grown(kind);
            let is_heavy = animal.weight() > UNNOTICED;
            assert_eq!(all_on(Block::Ice, vec![animal]).loads_that_strain().len(), usize::from(is_heavy), "{kind:?}");
        }
        let weighs = |kind, years| {
            let mut animal = grown(kind);
            animal.life = Life::aged(years);
            all_on(Block::Ice, vec![animal]).loads_that_strain().len() == 1
        };
        assert!(weighs(Kind::Bear, 5.0) && !weighs(Kind::Bear, 0.0) && !weighs(Kind::Deer, 5.0));
        assert!(weighs(Kind::IceDragon, 100.0) && !weighs(Kind::IceDragon, 0.0));
    }

    #[test]
    fn each_strains_ice_by_its_own_weight() {
        let bear = || grown(Kind::Bear);
        let on = |bears| {
            let loads = all_on(Block::Ice, bears).loads_that_strain();
            loads.iter().map(|load| load.blocks.clone()).collect::<Vec<_>>()
        };
        let [one, two] = [on(vec![bear()]), on(vec![bear(), bear()])];
        assert_eq!(two, [one[0].clone(), one[0].clone()]);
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
            (&[Block::Planks, Block::Rails], 1.0, true),
            (&[Block::Ice, Block::Planks], 2.0, false),
        ];
        for (blocks, up, strains) in cases {
            let mut sim = made::sim(1, 2);
            let column: Vec<_> = blocks.iter().enumerate().map(|(y, &block)| ([0, y as i32, 0], block)).collect();
            sim.world = world_with(&column);
            let bear = Animal::at(Kind::Bear, BASE.as_vec3() + Vec3::new(0.9, up, 0.5));
            assert_eq!(parts(&sim.world, &bear).len(), 1, "it's on {blocks:?}");
            sim.entities.animals = vec![bear].into();
            // The player is down on the ground.
            assert_eq!(sim.loads_that_strain().len(), usize::from(strains), "{blocks:?}");
        }
    }
}
