//! What can be heard. The sim only says what made a sound and where; the game plays it.

use crate::FLAT_SIDES;
use crate::animals::Kind;
use crate::body::Body;
use crate::generate::WATER_LEVEL;
use crate::players::PlayerId;
use crate::senses::Who;
use crate::songs::Song;
use crate::{Block, Item, Point, Setting, Sim, TICK, Turn, World};
use glam::{IVec3, Vec3};
use serde::{Deserialize, Serialize};

/// What something sounds like when it's walked on, dug or placed.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Material {
    Snow,
    Earth,
    Grass,
    Stone,
    Wood,
    Leaves,
    Water,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Sound {
    /// The player's.
    Step(Material),
    Land(Material),
    /// A step of a wolf, a bear, a dragon, a frost walker or a moose that's ridden, or a spider that digs.
    Paw(Material),
    /// Still digging, or gnawing.
    Dig(Material),
    Break(Material),
    Place(Material),
    /// Rocks or sticks are taken off the ground.
    PickUp(Material),
    /// Something is about to break under its load.
    Creak(Material),
    Door,
    /// The wind knocks one against its frame.
    Knock,
    /// A tree bends in the wind.
    Groan,
    /// Bellows blow.
    Pump,
    /// A steam engine lets out steam.
    Chuff,
    /// Something the player wears is worn out.
    Tear,
    /// A spear is thrown.
    Throw,
    /// An arrow is shot.
    Shoot,
    /// The float of a fishing line falls into water, or comes out.
    Plop,
    /// An animal goes into the water, or a salmon leaps out of it. Fish don't mind.
    Leap,
    /// A fish pulls it down.
    Dip,
    /// An animal is hit.
    Strike,
    /// The player is.
    Bite,
    /// A carcass is cut up.
    Cut,
    /// The player eats.
    Eat,
    /// A tool, weapon or armor is worn out.
    Snap,
    Howl,
    Growl,
    Yelp,
    /// A bear's, before it goes for the player and while it does.
    BearGrowl,
    /// A bear breathes out hard, while it goes about its day.
    Huff,
    /// A deer is scared.
    Bark,
    /// A deer's or a moose's.
    Grunt,
    /// They call in autumn.
    Bellow,
    /// A sheep does.
    Bleat,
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
    Song(Song),
    /// One of this kind scolds someone, and whether that's serious.
    Scold(Kind, bool),
    /// One saw a bird of prey fly.
    Seet,
    /// A goose does.
    Honk,
    /// Bees.
    Buzz,
    /// A dragon's, that can be heard from far away.
    Roar,
    /// Its wings beat once.
    WingBeat,
    /// It breathes cold.
    ColdBreath,
    /// A cave spider felt someone.
    Hiss,
    /// A squirrel scolds someone from its tree.
    Chatter,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Noise {
    pub sound: Sound,
    pub at: Point,
    /// Next to how loud it usually is.
    pub loud: f32,
    /// Who made it, if it was anyone. Only animals are told.
    #[serde(skip)]
    pub(crate) by: Option<Who>,
    /// Whose client makes it by itself, so that it's not to be told.
    #[serde(skip)]
    pub(crate) foretold: Option<PlayerId>,
}

impl Noise {
    pub fn new(sound: Sound, at: impl Into<Point>, loud: f32) -> Self {
        Self { sound, at: at.into(), loud, by: None, foretold: None }
    }

    /// How far off it's noticed, in blocks, by what notices such a sound from so far off usually.
    pub(crate) fn carries(&self, usually: f32) -> f32 {
        usually * self.loud
    }
}

/// How far the player gets with a step, in blocks, walking and running.
const STRIDE: f32 = 1.9;
const RUN_STRIDE: f32 = 2.4;
/// How far apart swishes of skis are heard.
const SKI_STRIDE: f32 = 5.0;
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
        Some(match block.in_spruce() {
            Block::Air => return None,
            Block::Water => Material::Water,
            _ if block == Block::ThinIce || block.is_any_ice() => Material::Stone,
            _ if block.lying_snow().is_some() => Material::Snow,
            Block::LoneRock => Material::Stone,
            Block::Gravel | Block::Pebbles | Block::CopperNugget | Block::IronNugget | Block::Mill | Block::Cast => {
                Material::Stone
            }
            Block::Pot
            | Block::PotOfWater
            | Block::PaleLantern
            | Block::Retort
            | Block::StoneChest
            | Block::IronBoundChest
            | Block::OldChest
            | Block::StoneCrate
            | Block::IronBoundCrate => Material::Stone,
            _ if block.forge_door().is_some() => Material::Stone,
            // They ring, if not quite like that.
            _ if block.ingots().is_some() || block.in_engine() => Material::Stone,
            _ if block.is_spring() || block.is_rock() || block.is_bricks() || block == Block::Glass => Material::Stone,
            _ if block.is_thatch() => Material::Grass,
            _ if block.is_planks() || block.is_shingles() => Material::Wood,
            Block::Window | Block::Flap | Block::Fence | Block::Sticks | Block::LoneStick => Material::Wood,
            Block::Lodge | Block::Branches | Block::Stump | Block::PineRoots | Block::LarchRoots => Material::Wood,
            Block::Gate | Block::OpenGate | Block::Crate | Block::Rack | Block::Chest | Block::Bellows => {
                Material::Wood
            }
            _ if block.is_beehive()
                || block.has_slots()
                || block.is_door()
                || block.trapdoor().is_some()
                || block.is_log()
                || block.is_campfire()
                || block.bed().is_some() =>
            {
                Material::Wood
            }
            _ if block.torch().is_some() || block.rails().is_some() || block.is_ladder() || block.is_cut() => {
                Material::Wood
            }
            _ if block.turner().is_some() || block.is_chair() || block.is_sign() || block.is_trophy() => Material::Wood,
            _ if block.is_leaves() || block.is_plant() => Material::Leaves,
            Block::Grass | Block::Needles | Block::Moss | Block::Lichen | Block::BogMoss => Material::Grass,
            // As soft.
            Block::LushGrass | Block::SandyLichen | Block::Rug => Material::Grass,
            _ if block.is_animal_bed() => Material::Grass,
            _ => Material::Earth,
        })
    }

    /// What a body stands on: what's under its middle, or else a corner of it, at the edge of a block.
    fn under(world: &World, body: &Body) -> Option<Self> {
        let (pos, half) = (body.pos, body.width / 2.0);
        let corners = [-half, half].into_iter().flat_map(|x| [-half, half].map(|z| pos + Vec3::new(x, 0.0, z)));
        let is_held = |&pos: &Point| Body { pos, width: 0.0, ..*body }.free_distance(&world.chunks, 1, -0.1) > -0.1;
        // Nothing does in water.
        Self::underfoot(world, std::iter::once(pos).chain(corners).find(is_held).unwrap_or(pos))
    }

    /// What something that's here walks on.
    pub(crate) fn underfoot(world: &World, pos: Point) -> Option<Self> {
        let feet = pos.floor().as_ivec3();
        let on = (pos + Vec3::NEG_Y * 0.1).floor().as_ivec3();
        if world.reaches_water(feet, pos.y) {
            return Some(Material::Water);
        }
        if world.snow_at(feet).is_some() {
            return Some(Material::Snow);
        }
        if let Some(lies) = world.at(feet).filter(|b| *b == Block::Rug || b.is_animal_bed()) {
            return Self::of(lies);
        }
        // Fences are higher than their cell.
        let ground = [on, on - IVec3::Y].into_iter().find(|&p| world.is_firm(p) || world.snow_at(p).is_some())?;
        // On the ice around a block, and not on top of that.
        let ice = world.ice_shape(ground).filter(|_| !world.is_over_ice(ground, pos.y));
        if ice.is_some() { Self::of(Block::Ice) } else { Self::of(world.at(ground)?) }
    }
}

/// Width of the squares that running water is heard from, in blocks, and how many of them away.
const SQUARE: i32 = 8;
const SQUARES: i32 = 3;
/// With this many places in a square where it goes down, it's as loud as it gets.
const LOUD_WATER: f32 = 8.0;
/// How fast water goes that's heard, in blocks per second.
const RUNS: f32 = 0.15;
/// How loud a block of a river that's level is, of one where it goes down.
const LEVEL_WATER: f32 = 0.06;

impl World {
    /// Where water can be heard running around a point: at springs and in rivers, unless they're frozen. With how loud
    /// it is, 0 to 1. Each is for all that's close to it. Clients don't know, and ask `Question::RunningWater`.
    pub fn running_water(&self, around: Point) -> Vec<(IVec3, f32)> {
        let (x, z) = (around.x.floor() as i32, around.z.floor() as i32);
        let squares = |at: i32| (at.div_euclid(SQUARE) - SQUARES)..=(at.div_euclid(SQUARE) + SQUARES);
        squares(x).flat_map(|x| squares(z).map(move |z| (x, z))).filter_map(|(x, z)| self.runs_in(x, z)).collect()
    }

    fn runs_in(&self, x: i32, z: i32) -> Option<(IVec3, f32)> {
        let start = IVec3::new(x, 0, z) * SQUARE;
        let top = |p: IVec3| p.with_y(self.water_top(p.x, p.z));
        let columns = (0..SQUARE * SQUARE).map(|i| top(start + IVec3::new(i / SQUARE, 0, i % SQUARE)));
        // Lakes lie still.
        // Nor is what's under the ice around a block heard, which `water_top` leaves out.
        let runs_open = |p: IVec3| self.has_water(p) && !self.is_under_ice(p);
        let is_wet = |p: &IVec3| p.y > WATER_LEVEL && (runs_open(*p) || self.at(*p).is_some_and(Block::is_spring));
        let wet: Vec<_> = columns.filter(is_wet).collect();
        let is_lower = |p: IVec3, way: IVec3| {
            let there = top(p + way);
            there.y < p.y && self.has_water(there)
        };
        let ways = FLAT_SIDES;
        let is_loud =
            |p: &IVec3| self.at(*p).is_some_and(Block::is_spring) || ways.into_iter().any(|way| is_lower(*p, way));
        let loud: Vec<_> = wet.iter().copied().filter(is_loud).collect();
        let runs = |p: &IVec3| self.flowing(*p).is_some_and(|f| f.velocity.length() > RUNS);
        let level: Vec<_> = wet.iter().copied().filter(runs).collect();
        let from_middle = |p: &IVec3| (*p - start - SQUARE / 2).with_y(0).length_squared();
        let nearest = |all: &[IVec3]| all.iter().copied().min_by_key(from_middle);
        let at = nearest(&loud).or(nearest(&level))?;
        let strength = (loud.len() as f32 + level.len() as f32 * LEVEL_WATER) / LOUD_WATER;
        Some((at, strength.sqrt().clamp(0.2, 1.0)))
    }
}

impl Setting {
    /// `by` is who makes it, if anyone does.
    pub(crate) fn make_noise(&mut self, by: Option<Who>, sound: Sound, at: impl Into<Point>) {
        let at = at.into();
        self.make_noise_as_loud(by, sound, at, 1.0);
    }

    pub(crate) fn make_noise_as_loud(&mut self, by: Option<Who>, sound: Sound, at: impl Into<Point>, loud: f32) {
        self.noises.push(Noise { by, ..Noise::new(sound, at, loud) });
    }

    /// What someone hears: all that others did in the last tick, whoever of them had their turn first.
    pub(crate) fn heard_by(&self, who: Who) -> impl Iterator<Item = &Noise> {
        self.heard.iter().filter(move |noise| noise.by != Some(who))
    }
}

impl Sim {
    /// The player whose turn it is makes a noise.
    pub(crate) fn my_noise(&mut self, sound: Sound, at: impl Into<Point>) {
        self.around.make_noise(Some(self.entities.me.who()), sound, at);
    }

    /// The same with a block.
    pub(crate) fn my_block_noise(&mut self, sound: impl Fn(Material) -> Sound, block: Block, p: IVec3) {
        self.around.block_noise(Some(self.entities.me.who()), sound, block, p);
    }

    pub(crate) fn wear_tool(&mut self, tool: Item, uses: u32) {
        self.turn().wear_tool(tool, uses);
    }
}

impl Turn<'_> {
    /// Use a tool or weapon, which may be the last time.
    pub(crate) fn wear_tool(&mut self, tool: Item, uses: u32) {
        let before = self.entities.me.inventory.count(tool);
        self.entities.me.inventory.wear(tool, uses);
        if self.entities.me.inventory.count(tool) < before {
            let me = Some(self.entities.me.who());
            self.around.make_noise(me, Sound::Snap, self.entities.me.player.eye(1.0));
        }
    }
}

impl Setting {
    pub(crate) fn block_noise(&mut self, by: Option<Who>, sound: impl Fn(Material) -> Sound, block: Block, p: IVec3) {
        if let Some(material) = Material::of(block) {
            self.make_noise(by, sound(material), p.as_vec3() + 0.5);
        }
    }
}

impl Sim {
    /// After the player has moved.
    pub(crate) fn hear_steps(&mut self) {
        let (falling, running) = (self.entities.me.falling, self.entities.me.player.runs(&self.entities.me.doing));
        if self.entities.me.player.seated {
            return;
        }
        let at = self.entities.me.player.pos;
        let was_in_water = self.entities.me.here.in_water;
        let in_water = self.entities.me.player.in_water(&self.world);
        if in_water && !was_in_water && falling > HEARD_FALL {
            self.my_noise(Sound::Break(Material::Water), at);
        }
        // Its rungs are heard like steps, and so are picks.
        let climbing = self.entities.me.player.hangs(&self.world);
        if !self.entities.me.player.on_ground && !in_water && !climbing {
            return;
        }
        let face =
            self.entities.me.player.face(&self.world).filter(|_| climbing && self.entities.me.player.is_on_face());
        let rock =
            face.and_then(|on| Material::of(self.world.at(self.entities.me.player.held_face(&self.world, on)?)?));
        let aboard = rock.or_else(|| (self.entities.me.player.aboard || climbing).then_some(Material::Wood));
        let Some(material) = aboard.or_else(|| Material::under(&self.world, &self.entities.me.player.body())) else {
            return;
        };
        if falling > HEARD_FALL && !in_water && !climbing {
            self.entities.me.stride = 0.0;
            return self.my_noise(Sound::Land(material), at);
        }
        // Not how far a boat took them.
        let moved = match self.entities.me.player.aboard {
            true => self.entities.me.player.velocity * TICK,
            false => at - self.entities.me.player.previous_pos,
        };
        let moved = if rock.is_some() {
            moved.length()
        } else if climbing {
            moved.y.abs()
        } else {
            moved.with_y(0.0).length()
        };
        // Standing still, the next step starts anew, half of the way along.
        if moved < 0.3 * TICK {
            self.entities.me.stride = 0.5 * STRIDE;
            return;
        }
        self.entities.me.stride += moved;
        let stride = match running {
            // They swish.
            _ if self.entities.me.player.is_gliding(&self.world) => SKI_STRIDE,
            true => RUN_STRIDE,
            false => STRIDE,
        };
        if self.entities.me.stride >= stride {
            self.entities.me.stride = 0.0;
            self.my_noise(Sound::Step(material), at);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_ground_sounds_like_itself() {
        let grounds = [Block::Planks, Block::Stone, Block::PackedSnow].map(Material::of);
        assert_eq!(grounds, [Material::Wood, Material::Stone, Material::Snow].map(Some));
    }

    #[test]
    fn every_kind_of_wood_sounds_the_same() {
        for &block in Block::ALL {
            assert_eq!(Material::of(block), Material::of(block.in_spruce()), "{block:?}");
        }
    }
}
