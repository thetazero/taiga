//! What things are made of, as far as heat goes, and how it passes between what touches: by how much warmer one is, and
//! by what both keep in. Everything that passes heat does so by `passes`.

use crate::Block;
use crate::block::Table;
use std::sync::LazyLock;

/// How much the air at a face of a block keeps in, and each layer of snow lying there.
pub const AIR_RESISTANCE: f32 = 2.5;
pub const SNOW_RESISTANCE: f32 = 0.6;
/// Heat it takes to warm a block of water by a degree, and what passes through one of ice, as in `Material`.
pub const WATER_MASS: f32 = 400.0;
pub const ICE_CONDUCTIVITY: f32 = 2.2;
/// What passes through a block of earth, and the heat it takes to warm one, as in `Material`. Most things are like that.
pub const EARTH_CONDUCTIVITY: f32 = 0.4;
pub const EARTH_MASS: f32 = 150.0;
/// What half a block of most things, or of water, keeps in.
pub const TOUCHING: f32 = 1.0;
/// What half a block of earth keeps in.
pub const EARTH: f32 = 0.5 / EARTH_CONDUCTIVITY;

#[derive(Clone, Copy)]
pub struct Material {
    /// Heat that passes through a block of it, from one face to the opposite, per degree of difference.
    pub conductivity: f32,
    /// Heat it takes to warm a block of it by a degree.
    pub mass: f32,
}

/// `None` is air, or lets it by.
#[inline]
pub fn material(block: Block) -> Option<Material> {
    // It's asked all the time.
    static MATERIALS: LazyLock<Table<Option<Material>>> = LazyLock::new(|| Block::table(find_material));
    MATERIALS[block as usize]
}

fn find_material(block: Block) -> Option<Material> {
    let block = block.in_spruce();
    let (conductivity, mass) = match block {
        _ if block.is_water() => (0.6, WATER_MASS),
        // It moves about in itself.
        _ if block.is_lava() => (5.0, 250.0),
        _ if block.is_any_ice() => (ICE_CONDUCTIVITY, 25.0 * f32::from(block.ice_layers().unwrap_or(8))),
        _ if !block.is_solid() || block.is_fence() || block.is_thin_log() => return None,
        // As clay, but thin, so that they heat up a lot faster than the walls of a forge.
        Block::Cast | Block::Retort => (0.15, 12.0),
        _ if block.bed().is_some() || block.holds_things() || block.is_dug_out() => return None,
        _ if block.turner().is_some() || block.in_engine() => return None,
        Block::Stump | Block::Branches | Block::PineRoots | Block::LarchRoots => return None,
        Block::Pot | Block::PaleLantern => return None,
        _ if block.ingots().is_some() => return None,
        _ if block.is_beehive() || block.is_chair() || block.has_slots() => return None,
        _ if block.is_log() => (0.22, 100.0),
        _ if block.is_stairs() => return find_material(block.whole()),
        // Half as thick as a whole block.
        _ if block.is_slab() => {
            let Material { conductivity, mass } = find_material(block.whole())?;
            (conductivity * 2.0, mass / 2.0)
        }
        _ if block.is_planks() || block.is_shingles() => (0.22, 100.0),
        Block::Door | Block::DoorTop | Block::Flap | Block::Bellows => (0.22, 100.0),
        _ if block.is_shut_trapdoor() => (0.22, 100.0),
        _ if block.forge_door().is_some() => return find_material(Block::Clay),
        // Nearly twice what planks let through, with the air at its faces.
        Block::Window | Block::Glass => (2.0, 20.0),
        // The best that roofs are built of. If it were better than clay, forges would be made of it.
        Block::Thatch => (0.16, 100.0),
        // The best there is.
        Block::Clay => (0.15, 150.0),
        // They hold as much heat as stone, but keep it in better.
        Block::ClayBricks => (0.4, 250.0),
        Block::StoneBricks | Block::CrackedStoneBricks => (0.8, 250.0),
        Block::Mud => (0.67, 120.0),
        Block::Snow | Block::PackedSnow => (0.2, 30.0),
        _ if block.is_leaves() => (1.1, 20.0),
        _ if block.is_spring() || block.is_heart() => (0.8, 250.0),
        _ if block.is_rock() => (0.8, 250.0),
        _ => (EARTH_CONDUCTIVITY, EARTH_MASS),
    };
    Some(Material { conductivity, mass })
}

/// Whether what passes heat to a block doesn't change how warm it is: water is up to `water.rs`, also around something, and a
/// hot spring is as warm as what comes out of it. More lava always comes from below.
pub fn stays_as_warm(block: Block, is_in_water: bool) -> bool {
    block.is_water() || is_in_water || block == Block::HotSpring || block.is_lava()
}

/// Whether air and smoke get through a block.
pub fn lets_air_by(block: Block) -> bool {
    material(block).is_none()
}

/// Whether air gets past a block over or under it.
pub fn is_half(block: Block) -> bool {
    block.is_slab() || block.is_shut_trapdoor()
}

/// Whether rooms are the same with one block as with another there.
pub fn is_same_wall(a: Block, b: Block) -> bool {
    lets_air_by(a) == lets_air_by(b) && is_half(a) == is_half(b) && a.is_open_door() == b.is_open_door()
}

/// The heat that passes between two things per degree of difference, from what each keeps in.
pub fn passes(a: f32, b: f32) -> f32 {
    1.0 / (a + b)
}

impl Material {
    /// What half a block of it keeps in.
    pub fn resistance(self) -> f32 {
        0.5 / self.conductivity
    }
}

/// What air keeps in over layers of snow, or over nothing but a face.
pub fn under_snow(snow: f32) -> f32 {
    AIR_RESISTANCE + SNOW_RESISTANCE * snow
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::WAYS;

    #[test]
    fn every_wood_keeps_heat_in_as_well() {
        let about = |block| material(block).map(|m| (m.conductivity, m.mass));
        assert!(Block::ALL.iter().all(|&b| about(b) == about(b.in_spruce())));
    }

    #[test]
    fn only_what_is_of_clay_keeps_heat_in_better_than_thatch() {
        let keeps = |block| material(block).map_or(0.0, Material::resistance);
        let better = Block::ALL.iter().copied().filter(|&b| keeps(b) > keeps(Block::Thatch));
        assert_eq!(
            better.collect::<Vec<_>>(),
            [&[Block::Clay, Block::Cast, Block::Retort][..], &WAYS.map(|way| Block::ForgeDoor.put_to(way))].concat()
        );
        for (thatch, planks) in [(Block::ThatchStairs, Block::Stairs), (Block::ThatchSlab, Block::Slab)] {
            assert!(keeps(thatch) > 1.3 * keeps(planks), "{thatch:?}");
        }
    }

    #[test]
    fn bricks_hold_more_heat_than_planks_and_keep_it_in_better_than_stone() {
        let [bricks, planks, stone] = [Block::ClayBricks, Block::Planks, Block::Stone].map(|b| material(b).unwrap());
        assert!(bricks.mass > 2.0 * planks.mass && bricks.mass >= stone.mass);
        assert!(bricks.resistance() > stone.resistance());
    }
}
