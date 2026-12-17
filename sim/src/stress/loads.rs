//! What rests on things weighs on them: players with what they carry, sleds, carts and boats. It's the same weight to ice
//! and to what's built, and no more while they jump or land.

use crate::body::Body;
use crate::chunk::ChunkPos;
use crate::hash::HashSet;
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
    /// Whether it's a car of a train. Only ice feels those, and only off their rails.
    pub is_car: bool,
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
        match self.on_rails(sled.pos).filter(|_| sled.kind.has_wheels()) {
            Some(_) if sled.kind.couples() => Vec::new(),
            // Rails aren't solid.
            Some(spot) => self.bears(spot.cell).map(|p| (p, sled.weight())).into_iter().collect(),
            None => self.shared(&[sled.body()], sled.weight()),
        }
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
            Resting { moved: moved(p.player.previous_pos, p.player.pos), is_car: false, on }
        });
        let sleds = self.sleds.iter();
        let sleds = sleds.map(|s| {
            let moved = moved(s.previous_pos, s.pos);
            Resting { moved, is_car: s.kind.couples(), on: world.under_sled(s) }
        });
        let boats = self.boats.iter().filter(|boat| boat.on_ground).map(|boat| {
            let bodies: Vec<_> = boat.bodies().into_iter().map(|b| b.1).collect();
            let on = world.shared(&bodies, boat.weight());
            Resting { moved: moved(boat.previous_pos, boat.pos), is_car: false, on }
        });
        players.chain(sleds).chain(boats).collect()
    }

    /// What's put in crates and chests, and on racks, tables and shelves, weighs on what holds them.
    pub(super) fn weigh_stored(&mut self) {
        let stored = self.crates.iter().map(|(&p, s)| (p, s.weight()));
        let chests = self.chests.iter().map(|(&p, c)| (p, c.items.weight()));
        let tables = self.tables.iter().map(|(&p, laid)| (p, laid.weight()));
        let stored: Places<_, _> = stored.chain(chests).chain(tables).collect();
        self.world.disturbed.extend(changed(&self.world.stored, &stored));
        self.world.stored = stored;
    }

    /// So do players, sleds, carts and boats on what they're on.
    pub(super) fn weigh_resting(&mut self) {
        let resting = add_up(self.resting().iter().filter(|r| !r.is_car));
        self.world.disturbed.extend(changed(&self.world.resting, &resting));
        self.world.resting = resting;
    }
}

/// The chunks where weights aren't what they were.
fn changed(before: &Places<IVec3, f32>, after: &Places<IVec3, f32>) -> HashSet<ChunkPos> {
    let changed = before.keys().chain(after.keys()).filter(|p| before.get(p) != after.get(p));
    changed.map(|p| ChunkPos::of_block(p.x, p.z)).collect()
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
        under.map(|(p, weight)| ((p - BASE).to_array(), weight / sled.weight())).collect()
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
    fn players_weigh_what_they_carry_too() {
        let mut inventory = Inventory::default();
        assert_eq!(inventory.weight_with_body(), BODY);
        inventory.add(Item::Block(Block::Stone), 2);
        assert_eq!(inventory.weight_with_body(), BODY + 2.0 * Item::Block(Block::Stone).weight());
    }

    #[test]
    fn what_is_on_the_same_block_adds_up() {
        let p = IVec3::new(3, 60, 3);
        let resting = |weight| Resting { moved: false, is_car: false, on: vec![(p, weight)] };
        assert_eq!(add_up(&[resting(8.0), resting(30.0)]).get(&p), Some(&38.0));
    }
}
