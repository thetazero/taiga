//! What rests on things weighs on them: players and animals with what they carry, sleds, carts, trains and boats. It's the
//! same weight to ice and to what's built, and no more while they jump or land.

use crate::animals::{Animal, Kind};
use crate::body::Body;
use crate::places::Places;
use crate::sleds::Sled;
use crate::{Inventory, Player, Point, Sim, World};
use glam::IVec3;

/// The weight of a player, without what they carry.
const BODY: f32 = 8.0;

/// Something that rests on blocks.
pub(crate) struct Resting {
    /// Whether it got to another cell in this tick.
    pub moved: bool,
    /// The blocks, and how much of its weight is on each.
    pub on: Vec<(IVec3, f32)>,
}

impl Inventory {
    /// The weight of a player who carries this.
    pub(crate) fn weight_with_body(&self) -> f32 {
        BODY + self.weight()
    }
}

impl World {
    /// The block that has to bear what's on a cell: snow, rails and rugs only lie on it.
    fn bears(&self, mut p: IVec3) -> Option<IVec3> {
        loop {
            match self.at(p)? {
                block if block.bearing().is_some() => return Some(p),
                block if block.is_solid() || block.is_snow() || block.is_plant() => p.y -= 1,
                block if block.rails().is_some() || block == crate::Block::Rug => p.y -= 1,
                _ => return None,
            }
        }
    }

    /// Share a weight between the blocks under what has these bodies, by how much of those is on each.
    fn shared(&self, bodies: &[Body], weight: f32) -> Vec<(IVec3, f32)> {
        let under: Vec<_> = bodies.iter().flat_map(|body| body.rests_on(self)).collect();
        let all: f32 = under.iter().map(|u| u.1).sum();
        under.into_iter().filter_map(|(p, part)| Some((self.bears(p)?, weight * part / all))).collect()
    }

    fn under_sled(&self, sled: &Sled) -> Vec<(IVec3, f32)> {
        if !sled.kind.has_wheels() || self.on_rails(sled.pos).is_none() {
            return self.shared(&[sled.body()], sled.weight());
        }
        // Rails aren't solid.
        sled.on_rails(self).into_iter().filter_map(|(rails, weight)| Some((self.bears(rails)?, weight))).collect()
    }

    /// The same of an animal that weighs this much with what it carries.
    fn under_animal(&self, animal: &Animal, weight: f32) -> Vec<(IVec3, f32)> {
        if animal.kind == Kind::CaveSpider && !animal.is_dead() {
            // It holds on to walls and ceilings as well.
            let held = (animal.middle() + -animal.crawl.up).floor().as_ivec3();
            return self.bears(held).map(|p| (p, weight)).into_iter().collect();
        }
        if animal.airborne > 0.0 { Vec::new() } else { self.shared(&[animal.body()], weight) }
    }
}

impl Sim {
    /// Everything that rests on blocks. What's in a boat weighs on that.
    pub(crate) fn resting(&self) -> Vec<Resting> {
        let world = &self.world;
        let moved = |from: Point, to: Point| from.floor() != to.floor();
        let is_carried = |p: &Player| p.chair.is_none() && (p.seated || p.aboard);
        let players = self.those_up().filter(|p| !is_carried(p.player)).map(|p| {
            let weight = p.inventory.weight_with_body();
            let on = match p.player.chair {
                Some(chair) => world.bears(chair).map(|p| (p, weight)).into_iter().collect(),
                None => world.shared(&[p.player.body()], weight),
            };
            Resting { moved: moved(p.player.previous_pos, p.player.pos), on }
        });
        let sleds = self.sleds.iter();
        let sleds = sleds.map(|s| {
            let moved = moved(s.previous_pos, s.pos);
            Resting { moved, on: world.under_sled(s) }
        });
        let boats = self.boats.iter().filter(|boat| boat.on_ground).map(|boat| {
            let bodies: Vec<_> = boat.bodies().into_iter().map(|b| b.1).collect();
            let on = world.shared(&bodies, boat.weight());
            Resting { moved: moved(boat.previous_pos, boat.pos), on }
        });
        players.chain(sleds).chain(boats).chain(self.resting_animals()).collect()
    }
    /// Those too, dead or alive. What a dragon has in its claws weighs on what that stands on.
    fn resting_animals(&self) -> impl Iterator<Item = Resting> {
        let all = &self.animals.all;
        let held: Vec<_> = all.iter().filter_map(Animal::holds).collect();
        let rests = move |a: &&Animal| !a.eaten && !(a.is_dead() && held.contains(&a.tag));
        all.iter().filter(rests).map(|a| {
            let prey = a.holds().and_then(|tag| all.iter().find(|prey| prey.tag == tag));
            let on = self.world.under_animal(a, a.weight() + prey.map_or(0.0, Animal::weight));
            Resting { moved: a.previous_pos.floor() != a.pos.floor(), on }
        })
    }
}

/// How much is on each block.
pub(crate) fn add_up<'a>(resting: impl IntoIterator<Item = &'a Resting>) -> Places<IVec3, f32> {
    let mut weights = Places::default();
    for &(p, weight) in resting.into_iter().flat_map(|r| &r.on) {
        *weights.entry(p).or_insert(0.0) += weight;
    }
    weights
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kills::{Grip, Kill};
    use crate::sleds::SledKind;
    use crate::spiders::put_at;
    use crate::young::Life;
    use crate::{Block, Item, made};
    use glam::Vec3;

    const BASE: IVec3 = IVec3::new(0, 120, 0);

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

    /// What part of a sled's weight is on each of the blocks.
    fn parts(world: &World, sled: &Sled) -> Vec<([i32; 3], f32)> {
        let under = world.under_sled(sled).into_iter();
        under.map(|(p, weight)| (crate::torus::off(p, BASE).to_array(), weight / sled.weight())).collect()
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
        let world = world_with(&[([0, 0, 0], Block::Planks), ([0, 1, 0], Block::of_snow(4, true))]);
        assert_eq!(parts(&world, &sled([0.5, 1.5, 0.5], false)), [([0, 0, 0], 1.0)]);
        let world = world_with(&[([0, 0, 0], Block::Planks), ([0, 1, 0], Block::Rails)]);
        assert_eq!(parts(&world, &sled([0.5, 1.0 + crate::rails::RAIL, 0.5], true)), [([0, 0, 0], 1.0)]);
    }

    #[test]
    fn cars_weigh_on_the_rails_under_their_axles() {
        let along = |z: i32| [([0, 0, z], Block::Planks), ([0, 1, z], Block::Rails)];
        let world = world_with(&(-2..=2).flat_map(along).collect::<Vec<_>>());
        let mut car = sled([0.5, 1.0 + crate::rails::RAIL, 0.5], true);
        car.kind = SledKind::TrainCar;
        let mut on = parts(&world, &car);
        on.sort_by_key(|on| on.0);
        assert_eq!(on, [([0, 0, -1], 0.5), ([0, 0, 1], 0.5)]);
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
            let spider = put_at(&world, BASE + IVec3::from(cell), up);
            assert_eq!(world.under_animal(&spider, 6.0), [(BASE, 6.0)], "{up}");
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
        let weighs = |sim: &Sim| add_up(&sim.resting_animals().collect::<Vec<_>>()).get(&BASE).copied();
        for grip in [Grip::Lies, Grip::Held] {
            dragon.kill = Some(Kill { grip, ..Kill::of(&deer) });
            sim.animals.all = vec![deer.clone(), dragon.clone()];
            assert!((weighs(&sim).unwrap() - both).abs() < 0.01);
        }
        sim.animals.all[1].airborne = 1.0;
        assert_eq!(weighs(&sim), None, "it flies off with it");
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
        let p = IVec3::new(3, 60, 3);
        let resting = |weight| Resting { moved: false, on: vec![(p, weight)] };
        assert_eq!(add_up(&[resting(8.0), resting(30.0)]).get(&p), Some(&38.0));
    }
}
