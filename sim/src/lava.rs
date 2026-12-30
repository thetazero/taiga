//! Lava turns into obsidian as soon as water, ice or snow is beside it, and what's dropped into it burns. The smoke over
//! volcanoes shows from so far off that clients are told where it rises.

use crate::chunk::{Chunk, ChunkPos};
use crate::generate::WATER_LEVEL;
use crate::heat::Warm;
use crate::land::{Afar, Land};
use crate::torches::TORCH_HEAT;
use crate::torus::near;
use crate::{Block, Item, Point, Sim, World, volcanoes};
use glam::IVec3;
use serde::{Deserialize, Serialize};

/// How much heat an ember lantern gives off, per second, for as long as it's there: a lot less than a campfire, but it needs no
/// wood.
const EMBER_HEAT: f32 = 3.0 * TORCH_HEAT;

/// How far off a plume is seen, in blocks.
const PLUMES_SEEN: f32 = 1600.0;

/// Smoke that rises from the pit of a volcano.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Plume {
    /// The middle of its lava, and how far that reaches from there.
    pub at: IVec3,
    pub wide: f32,
}

/// Whether a volcano is there, by what's known of its middle. Where the ocean is from before there were volcanoes, it isn't.
fn is_there(middle: Option<Afar>) -> bool {
    middle.is_none_or(|top| top.y > WATER_LEVEL)
}

/// Those that someone sees from a place.
pub(crate) fn plumes(land: &Land, from: Point) -> Vec<Plume> {
    let volcanoes = volcanoes::all(land.seed());
    let all = volcanoes.iter().map(|v| {
        let at = IVec3::new(v.middle.x, WATER_LEVEL + volcanoes::LAVA, v.middle.y);
        Plume { at, wide: v.pit }
    });
    let cell = from.floor().as_ivec3();
    all.filter(|plume| from.distance(near(plume.at, cell).as_vec3()) < PLUMES_SEEN)
        .filter(|plume| is_there(land.seen(plume.at.x, plume.at.z)))
        .collect()
}

pub(crate) const SIDES: [IVec3; 6] = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z];

impl World {
    /// A block was put somewhere: if it's lava by something wet, or the other way around, the lava cools.
    pub(crate) fn quench(&mut self, p: IVec3, block: Block) {
        let is = |world: &Self, p: IVec3, what: fn(Block) -> bool| world.at(p).is_some_and(what);
        if block.is_lava() {
            if SIDES.iter().any(|&side| is(self, p + side, Block::quenches)) {
                self.set(p, Block::Obsidian);
            }
        } else if block.quenches() {
            for beside in SIDES.map(|side| p + side) {
                if is(self, beside, Block::is_lava) {
                    self.set(beside, Block::Obsidian);
                }
            }
        }
    }
}

impl World {
    pub(crate) fn change_ember(&mut self, p: IVec3, before: Block, after: Block) {
        if after == Block::EmberLantern {
            self.embers.insert(p);
        } else if before == Block::EmberLantern {
            self.embers.remove(&p);
        }
    }

    pub(crate) fn find_embers(&mut self, pos: ChunkPos, chunk: &Chunk) {
        let embers = chunk.filled().filter(|(_, block)| *block == Block::EmberLantern);
        self.embers.extend(embers.map(|(i, _)| Chunk::cell(pos, i)));
    }
}

impl Sim {
    /// Ember lanterns, placed or in someone's hand. They don't smoke.
    pub(crate) fn embers(&self) -> impl Iterator<Item = Warm> {
        let warm = |pos: IVec3, at: Point| Warm {
            pos,
            heat: EMBER_HEAT,
            flame: Some(at),
            smoke: 0.0,
            in_burrow: false,
            waits: false,
        };
        let placed = self.world.embers.iter().map(move |&p| warm(p, Point::from(p.as_vec3() + 0.5)));
        let held = self.those_up().filter(|who| who.inventory.holds(Item::Block(Block::EmberLantern)));
        placed.chain(held.map(move |who| warm(who.player.head(), who.player.pos + glam::Vec3::Y * 1.2)))
    }

    /// What lies in lava is gone.
    pub(crate) fn burn_drops(&mut self) {
        let world = &self.world;
        self.drops.retain(|drop| !world.at(drop.cell()).is_some_and(Block::is_lava));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::food::Batch;
    use crate::{Item, Player, made};

    /// A pool of lava, five wide, in the ground, and the middle of its surface.
    fn pool() -> (Sim, IVec3) {
        let mut sim = made::sim(1, 2);
        sim.world.prepare(0, 0);
        let middle = IVec3::Y * made::GROUND;
        for (x, z) in (-3..=3i32).flat_map(|x| (-3..=3i32).map(move |z| (x, z))) {
            let is_wall = x.abs().max(z.abs()) == 3;
            for y in -2..=3 {
                let block = if y > 0 {
                    Block::Air
                } else if is_wall || y == -2 {
                    Block::Basalt
                } else {
                    Block::Lava
                };
                sim.world.set(middle + IVec3::new(x, y, z), block);
            }
        }
        (sim, middle)
    }

    #[test]
    fn water_cools_only_what_it_touches() {
        let (mut sim, middle) = pool();
        sim.world.set(middle + IVec3::Y, Block::Water);
        assert_eq!(sim.world.at(middle), Some(Block::Obsidian));
        assert_eq!(sim.world.at(middle + IVec3::X), Some(Block::Lava));
        sim.world.set(middle, Block::Lava);
        assert_eq!(sim.world.at(middle), Some(Block::Obsidian), "nor does it stay beside water that's there");
    }

    #[test]
    fn no_smoke_rises_from_old_ocean() {
        let top = |y| Some(Afar { y, top: Block::Lava, level: WATER_LEVEL });
        assert!(is_there(None) && is_there(top(WATER_LEVEL + volcanoes::LAVA)));
        assert!(!is_there(top(WATER_LEVEL - 20)));
    }

    #[test]
    fn snow_that_falls_beside_it_cools_it_and_none_lies_on_it() {
        let (mut sim, middle) = pool();
        sim.world.pile(middle, 1);
        assert_eq!(sim.world.at(middle), Some(Block::Lava));
        let gap = middle + IVec3::X * 3;
        sim.world.set(gap, Block::Air);
        sim.world.pile(gap - IVec3::Y, 1);
        assert!(sim.world.at(gap).is_some_and(Block::is_snow));
        assert_eq!(sim.world.at(gap - IVec3::X), Some(Block::Obsidian));
        assert_eq!(sim.world.at(middle), Some(Block::Lava));
    }

    #[test]
    fn nothing_finds_a_place_to_stand_in_it() {
        let (sim, middle) = pool();
        assert_eq!(sim.world.place_to_stand(Point::from(middle.as_vec3() + 0.5)), None);
    }

    #[test]
    fn only_plumes_in_sight_are_told_of() {
        let first = volcanoes::all(1)[0].middle;
        let land = Land::new(1);
        let told = |z: i32| plumes(&land, Point::from(IVec3::new(first.x, 60, first.y + z).as_vec3())).len();
        assert_eq!((told(-1000), told(-3000)), (1, 0));
    }

    #[test]
    fn an_ember_lantern_warms_wherever_it_is_without_smoke() {
        let mut sim = made::sim(1, 1);
        let lantern = Item::Block(Block::EmberLantern);
        assert_eq!(sim.embers().count(), 0);
        sim.inventory.add(lantern, 1);
        assert!(sim.inventory.holds(lantern) && sim.embers().count() == 1);
        let p = sim.player.pos.floor().as_ivec3() + IVec3::X * 2;
        sim.world.set(p, Block::EmberLantern);
        assert!(sim.embers().any(|warm| warm.pos == p) && sim.embers().all(|w| w.smoke == 0.0 && w.heat > 0.0));
        sim.world.set(p, Block::Air);
        assert_eq!(sim.embers().count(), 1);
    }

    #[test]
    fn who_falls_in_burns_and_so_does_what_they_drop() {
        let (mut sim, middle) = pool();
        sim.player = Player::at(middle.as_vec3() + glam::Vec3::new(0.5, 0.0, 0.5));
        assert!(sim.world.burning_at(&sim.player.body()) > 10.0, "it's worse than a campfire");
        sim.drop_item(Item::Rock, Batch { rot: 0.0, count: 3 }, middle.as_vec3() + 0.5);
        let beside = middle.as_vec3() + glam::Vec3::new(3.5, 1.1, 0.5);
        sim.drop_item(Item::Stick, Batch { rot: 0.0, count: 1 }, beside);
        sim.burn_drops();
        assert!(sim.drops.iter().all(|drop| drop.item == Item::Stick) && sim.drops.len() == 1);
    }
}
