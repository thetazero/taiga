//! What can be heard. The sim only says what made a sound and where; the game plays it.

use crate::{Block, Sim, TICK, World};
use glam::{IVec3, Vec3};

/// What something sounds like when it's walked on, dug or placed.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Material {
    Snow,
    Earth,
    Grass,
    Stone,
    Wood,
    Leaves,
    Water,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Sound {
    /// The player's.
    Step(Material),
    Land(Material),
    /// A wolf's step.
    Paw(Material),
    /// Still digging, or gnawing.
    Dig(Material),
    Break(Material),
    Place(Material),
    /// Rocks or sticks are taken off the ground.
    PickUp(Material),
    TreeFalls,
    /// Something is about to break under its load.
    Creak(Material),
    Door,
    /// A spear is thrown.
    Throw,
    /// The float of a fishing line falls into water, or comes out.
    Plop,
    /// A fish pulls it down.
    Dip,
    /// An animal is hit.
    Strike,
    /// The player is.
    Bite,
    Howl,
    Growl,
    Yelp,
    /// A bird takes off.
    Wings,
    JayCall,
    GrouseCall,
    /// A jay saw something dangerous.
    JayScream,
    /// An owl calls, and an eagle.
    Hoot,
    Scream,
    /// A songbird sings.
    Song,
    /// A goose does.
    Honk,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Noise {
    pub sound: Sound,
    pub at: Vec3,
}

/// How far the player gets with a step, in blocks, walking and running.
const STRIDE: f32 = 1.9;
const RUN_STRIDE: f32 = 2.4;
/// How fast a fall has to be to be heard.
const HEARD_FALL: f32 = 4.0;

impl Material {
    pub const ALL: [Material; 7] = [
        Material::Snow,
        Material::Earth,
        Material::Grass,
        Material::Stone,
        Material::Wood,
        Material::Leaves,
        Material::Water,
    ];

    pub fn of(block: Block) -> Option<Self> {
        Some(match block {
            Block::Air => return None,
            Block::Water => Material::Water,
            Block::ThinIce | Block::Ice | Block::ThickIce => Material::Stone,
            _ if block.lying_snow().is_some() => Material::Snow,
            Block::Stone | Block::RockSalt | Block::Gravel | Block::Pebbles => Material::Stone,
            _ if block.is_spring() => Material::Stone,
            Block::Planks | Block::Window | Block::Fence | Block::Sticks => Material::Wood,
            Block::Lodge | Block::Branches | Block::Stump => Material::Wood,
            Block::Gate | Block::OpenGate | Block::Crate | Block::Rack => Material::Wood,
            _ if block.is_door() || block.is_log() || block.is_campfire() || block.bed().is_some() => Material::Wood,
            _ if block.torch().is_some() || block.is_stairs() => Material::Wood,
            _ if block.is_leaves() || block.is_plant() => Material::Leaves,
            Block::Grass | Block::Needles | Block::Moss | Block::Lichen | Block::BogMoss => Material::Grass,
            _ => Material::Earth,
        })
    }

    /// What something that's here walks on.
    pub(crate) fn underfoot(world: &World, pos: Vec3) -> Option<Self> {
        let feet = pos.floor().as_ivec3();
        let on = (pos - Vec3::Y * 0.1).floor().as_ivec3();
        if world.at(feet).is_some_and(Block::is_water) {
            return Some(Material::Water);
        }
        if world.snow_at(feet).is_some() {
            return Some(Material::Snow);
        }
        // Fences are higher than their cell.
        let ground = [on, on - IVec3::Y]
            .into_iter()
            .find(|&p| world.at(p).is_some_and(Block::is_solid) || world.snow_at(p).is_some())?;
        Self::of(world.at(ground)?)
    }
}

impl Sim {
    pub(crate) fn make_noise(&mut self, sound: Sound, at: Vec3) {
        self.noises.push(Noise { sound, at });
    }

    pub(crate) fn block_noise(&mut self, sound: impl Fn(Material) -> Sound, block: Block, p: IVec3) {
        if let Some(material) = Material::of(block) {
            self.make_noise(sound(material), p.as_vec3() + 0.5);
        }
    }

    /// After the player has moved. `falling` is how fast they fell before, or 0 on the ground.
    pub(crate) fn hear_steps(&mut self, falling: f32, running: bool) {
        if self.player.seated {
            return;
        }
        let at = self.player.pos;
        let was_in_water = self.heat.in_water;
        let in_water = self.player.in_water(&self.world);
        if in_water && !was_in_water && falling > HEARD_FALL {
            self.make_noise(Sound::Break(Material::Water), at);
        }
        if !self.player.on_ground && !in_water {
            return;
        }
        let Some(material) = Material::underfoot(&self.world, at) else { return };
        if falling > HEARD_FALL && !in_water {
            self.stride = 0.0;
            return self.make_noise(Sound::Land(material), at);
        }
        let moved = (at - self.player.previous_pos).with_y(0.0).length();
        // Standing still, the next step starts anew, half of the way along.
        if moved < 0.3 * TICK {
            self.stride = 0.5 * STRIDE;
            return;
        }
        self.stride += moved;
        if self.stride >= if running { RUN_STRIDE } else { STRIDE } {
            self.stride = 0.0;
            self.make_noise(Sound::Step(material), at);
        }
    }
}
