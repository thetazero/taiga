//! Lava turns into obsidian as soon as water, ice or snow is beside it, and what's dropped into it burns. The smoke over
//! volcanoes shows from so far off that clients are told where it rises.

use crate::generate::WATER_LEVEL;
use crate::land::{Afar, Land};
use crate::torus::{near, off};
use crate::{Block, Point, Sim, World, volcanoes};
use glam::IVec3;
use serde::{Deserialize, Serialize};
use taiga_matter::{SIDES, lava};

/// How far off a plume is seen, in blocks.
const PLUMES_SEEN: f32 = 1600.0;

/// How much warmer someone feels right by lava, in degrees, and how far from it there's nothing of that any more, in blocks.
const FEELS_WARMER: f32 = 40.0;
const FELT_FROM: i32 = 6;

/// How much warmer it feels so far from the closest lava.
fn feels_warmer(far: f32) -> f32 {
    FEELS_WARMER * (1.0 - far / FELT_FROM as f32).max(0.0)
}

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

impl World {
    /// A block was put somewhere: if it's lava by something wet, or the other way around, the lava cools.
    pub(crate) fn quench(&mut self, p: IVec3, block: Block) {
        if block.is_lava() {
            if self.cools_lava(p) {
                self.set(p, Block::Obsidian);
            }
        } else if block.quenches() {
            self.cool_beside(p);
        }
    }

    /// Whether something wet is beside a cell, so that lava there would cool.
    pub(crate) fn cools_lava(&self, p: IVec3) -> bool {
        let cools = |p: IVec3| self.at(p).is_some_and(|b| b.quenches() || self.is_soaked_with(p, b));
        SIDES.iter().any(|&side| cools(p + side))
    }

    /// How hot the lava in a cell is.
    pub(crate) fn lava_temperature(&self, p: IVec3) -> f32 {
        let away = self.hearts_of(true).into_iter().map(|heart| off(p, heart).as_vec3().length());
        lava::temperature(away.fold(f32::INFINITY, f32::min))
    }

    /// The same, if there's lava in it.
    pub(crate) fn temperature_in_lava(&self, p: IVec3) -> Option<f32> {
        self.at(p).is_some_and(Block::is_lava).then(|| self.lava_temperature(p))
    }

    /// How much warmer a body feels for the lava around it, in degrees.
    pub(crate) fn warmth_of_lava(&self, body: Point) -> f32 {
        // It's only by hearts, and that's quick to tell.
        if self.hearts_of(true).is_empty() {
            return 0.0;
        }
        let around = move || -FELT_FROM..=FELT_FROM;
        let all = around().flat_map(|x| around().flat_map(move |y| around().map(move |z| IVec3::new(x, y, z))));
        let cell = body.floor().as_ivec3();
        let lava = all.map(|by| cell + by).filter(|&p| self.at(p) == Some(Block::Lava));
        feels_warmer(lava.map(|p| body.distance(p.as_vec3() + 0.5)).fold(f32::INFINITY, f32::min))
    }

    /// Have the lava beside a cell cool, as there's something wet in that, maybe around a block.
    pub(crate) fn cool_beside(&mut self, p: IVec3) {
        for beside in SIDES.map(|side| p + side) {
            if self.at(beside).is_some_and(Block::is_lava) {
                self.set(beside, Block::Obsidian);
            }
        }
    }
}

impl Sim {
    /// The casts with something in them that lava is right beside.
    pub(crate) fn heated_by_lava(&self) -> Vec<IVec3> {
        let is_by = |p: &IVec3| SIDES.iter().any(|&side| self.world.at(*p + side) == Some(Block::Lava));
        let is_heated = |p: &IVec3| self.world.at(*p).is_some_and(Block::heats_through);
        self.crates.keys().copied().filter(|p| is_heated(p) && is_by(p)).collect()
    }

    /// What lies in lava is gone.
    pub(crate) fn burn_drops(&mut self) {
        let world = &self.around.world;
        self.entities.drops.retain(|drop| !world.at(drop.cell()).is_some_and(Block::is_lava));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::slides::{STICKS, Slopes};
    use crate::{Item, Player, Target, made};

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
    fn water_around_a_block_cools_it_too() {
        let (mut sim, middle) = pool();
        let over = middle + IVec3::Y;
        sim.world.set(over, Block::Slab);
        assert_eq!(sim.world.at(middle), Some(Block::Lava));
        sim.world.wet(over);
        assert_eq!([over, middle].map(|p| sim.world.at(p)), [Some(Block::Slab), Some(Block::Obsidian)]);
        sim.world.set(middle, Block::Lava);
        assert_eq!(sim.world.at(middle), Some(Block::Obsidian));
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
    fn blocks_fill_it_in_but_nothing_small_goes_into_it() {
        let (mut sim, middle) = pool();
        let target = Target { pos: middle, front: middle + IVec3::Y };
        sim.entities.me.player.pos = Point::from((middle + IVec3::X * 3).as_vec3() + 0.5) + glam::Vec3::Y * 0.5;
        for block in [Block::Torch, Block::Ladder, Block::Stone] {
            sim.entities.me.inventory.add(Item::Block(block), 1);
            sim.place(block, target);
            assert_eq!(sim.world.at(middle) == Some(block), block == Block::Stone, "{block:?}");
        }
        assert_eq!(sim.world.at(middle + IVec3::Y), Some(Block::Air));
    }

    #[test]
    fn no_ladder_goes_down_into_it() {
        let (mut sim, middle) = pool();
        let (edge, wall) = (middle + IVec3::X * 2, middle + IVec3::X * 3);
        sim.world.set(wall + IVec3::Y, Block::Stone);
        sim.world.set(edge + IVec3::Y, Block::Ladder.put_to(IVec3::X));
        sim.entities.me.player.pos = Point::from(middle.as_vec3() + 0.5) + glam::Vec3::Y * 0.5;
        let target = Target { pos: edge + IVec3::Y, front: edge + IVec3::Y - IVec3::X };
        let longer = |sim: &Sim| sim.placed_ladder(Block::Ladder, target, target.front).map(|(p, _)| p);
        assert_eq!(longer(&sim), None);
        sim.world.set(edge, Block::Air);
        assert_eq!(longer(&sim), Some(edge));
    }

    #[test]
    fn snow_that_slides_into_it_melts() {
        let (mut sim, middle) = pool();
        let world = &mut sim.world;
        let corner = middle + IVec3::X * 3;
        // It can't slide any other way.
        for (side, high) in [(IVec3::ZERO, 3), (IVec3::X, 7), (IVec3::Z, 7), (IVec3::NEG_Z, 7)] {
            (1..=high).for_each(|y| world.set(corner + side + IVec3::Y * y, Block::Basalt));
        }
        let top = corner + IVec3::Y * 3;
        let mut slopes = Slopes::default();
        slopes.fall(world, top, 40);
        world.put_slid(slopes);
        assert!(world.snow_on(top) <= STICKS, "it doesn't pile up");
        assert_eq!(world.at(middle + IVec3::X * 2), Some(Block::Lava));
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
    fn who_falls_in_burns_and_so_does_what_they_drop() {
        let (mut sim, middle) = pool();
        sim.entities.me.player = Player::at(middle.as_vec3() + glam::Vec3::new(0.5, 0.0, 0.5));
        assert!(sim.world.burning_at(&sim.entities.me.player.body()) > 10.0, "it's worse than a campfire");
        sim.turn().drop_item(Item::Rock, 3, middle.as_vec3() + 0.5);
        let beside = middle.as_vec3() + glam::Vec3::new(3.5, 1.1, 0.5);
        sim.turn().drop_item(Item::Stick, 1, beside);
        sim.burn_drops();
        assert!(sim.entities.drops.iter().all(|drop| drop.item() == Item::Stick) && sim.entities.drops.len() == 1);
    }

    /// How hot a cast in a block of clay bricks gets that has lava on so many of its sides, after some seconds. With a heart next
    /// to that, or not.
    fn cast_by_lava(sides: usize, is_by_heart: bool, seconds: f32) -> f32 {
        let mut sim = crate::made::sim(1, 1);
        (sim.animals.spawning, sim.collapses, sim.flows) = (false, false, false);
        let cast = sim.world.prepare(0, 0).floor().as_ivec3() + IVec3::Y * 4;
        for (x, y, z) in (-3..=3).flat_map(|x| (-1..=1).flat_map(move |y| (-3..=3).map(move |z| (x, y, z)))) {
            sim.world.put(cast + IVec3::new(x, y, z), Block::ClayBricks);
        }
        if is_by_heart {
            sim.world.set(cast + IVec3::X * 2, Block::LavaHeart);
        }
        sim.world.set(cast, Block::Cast);
        SIDES.iter().take(sides).for_each(|&side| sim.world.set(cast + side, Block::Lava));
        sim.crates.insert(cast, crate::food::Stored::of(crate::Stack::new(crate::Item::Block(Block::CopperOre), 1)));
        for _ in 0..(seconds / crate::TICK) as u32 {
            sim.tick(&crate::Input::default());
        }
        sim.temperature(cast)
    }

    #[test]
    fn a_cast_gets_hot_by_lava_alone() {
        use crate::Metal::{Copper, Iron, Steel};
        let [copper, iron, steel] = [Copper, Iron, Steel].map(|metal| metal.melts_at().unwrap());
        assert!(cast_by_lava(0, false, 10.0) < 100.0);
        let [one, two] = [1, 2].map(|sides| cast_by_lava(sides, false, 20.0));
        assert!(one > copper && two > iron && two < steel, "{one} {two}");
        let hottest = cast_by_lava(2, true, 20.0);
        assert!(hottest > steel, "{hottest}");
    }

    #[test]
    fn it_feels_warmer_the_closer_lava_is() {
        assert!(feels_warmer(1.0) > 2.0 * feels_warmer(4.0) && feels_warmer(4.0) > 5.0);
        assert_eq!(feels_warmer(f32::INFINITY), 0.0);
    }
}
