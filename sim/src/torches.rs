//! Torches: they light up the dark for a while, held or on a wall, until they've burned down or get wet.

use crate::Point;
use crate::block::Torch;
use crate::chunk::HEIGHT;
use crate::climate::Local;
use crate::food::Batch;
use crate::item::{LIT_TORCH, OFF_HAND, TORCH, TORCH_LASTS};
use crate::{Block, Inventory, Item, Sim, Sound, TICK, TICK_RATE, Target, World};
use glam::{IVec3, Vec3};
use serde::{Deserialize, Serialize};

/// How much rain or snow it takes to put a torch out.
const WET: f32 = 0.05;
/// How many layers of snow around one do.
const BURIED: u8 = 6;
/// Ticks between looks at the weather.
const WEATHER_TICKS: u32 = 15;
/// How long before it's gone a torch starts to fade, in seconds.
pub(crate) const FADES: f32 = 20.0;
/// How much bark comes off a birch.
const BARK: u32 = 3;

/// A torch on the ground or on a wall.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Placed {
    /// How long it can still burn, in seconds.
    pub left: f32,
    pub lit: bool,
}

impl Placed {
    /// How often it has been used, as a tool.
    fn uses(self) -> u32 {
        (TORCH_LASTS - 1).min((TORCH_LASTS as f32 - self.left).max(0.0) as u32)
    }

    /// How high its flame is, 0 to 1.
    pub fn flame(self) -> f32 {
        if self.lit { flame(self.left) } else { 0.0 }
    }
}

fn flame(left: f32) -> f32 {
    (left / FADES).clamp(0.3, 1.0)
}

fn is_wet(weather: &Local) -> bool {
    weather.rain.max(weather.snowfall) > WET
}

impl World {
    /// Whether a torch can be on what's on a side of it.
    fn holds_torch(&self, p: IVec3, on: IVec3) -> bool {
        let fits = |b: Block| if on.y < 0 { b.is_level() } else { b.is_wall() || b.is_leaves() };
        on.y <= 0 && self.at(p + on).is_some_and(fits)
    }
}

impl Inventory {
    /// How high the flame of a torch that's in hand is, 0 to 1.
    pub fn flame(&self) -> f32 {
        if self.holds(LIT_TORCH) { flame((TORCH_LASTS - self.uses(LIT_TORCH)) as f32) } else { 0.0 }
    }
}

impl Sim {
    /// How bright the flame is of the torch in the player's hand, 0 to 1.
    pub fn held_flame(&self) -> f32 {
        self.inventory.flame()
    }

    /// Put a torch on what's looked at. Returns what it is there, and where.
    pub(crate) fn put_torch(&mut self, item: Item, target: Target) -> Option<(IVec3, Block)> {
        let target = self.place_at(target);
        let replaces = self.world.at(target.pos).is_some_and(|b| b.is_plant() || b.is_thin_snow());
        let pos = if replaces { target.pos } else { target.front };
        let room = |b: Block| b == Block::Air || b.is_plant() || b.is_thin_snow();
        if !(0..HEIGHT).contains(&pos.y) || !self.world.at(pos).is_some_and(room) {
            return None;
        }
        // On the ground, if not on what's looked at.
        let on = [target.pos - pos, IVec3::NEG_Y]
            .into_iter()
            .find(|&on| on != IVec3::ZERO && self.world.holds_torch(pos, on));
        let lit = item == LIT_TORCH;
        let block = on.and_then(|on| Torch { lit, on }.block())?;
        let uses = self.inventory.take_used(item)?;
        self.world.set(pos, block);
        self.torches.insert(pos, Placed { left: (TORCH_LASTS - uses) as f32, lit });
        Some((pos, block))
    }

    /// Light the torch in a slot at a block, or the block with it. Returns whether they go together.
    pub(crate) fn use_torch(&mut self, slot: usize, pos: IVec3, block: Block, pressed: bool) -> bool {
        let item = self.inventory.slots()[slot].map(|s| s.0);
        let torch = block.torch();
        let done = match item {
            Some(TORCH) if block.fire() > 0.0 || torch.is_some_and(|t| t.lit) => {
                pressed && self.inventory.light_torch(slot)
            }
            Some(LIT_TORCH) if torch.is_some_and(|t| !t.lit) => pressed && self.set_lit(pos, true),
            _ => return false,
        };
        if done {
            self.block_noise(Sound::Place, Block::Torch, pos);
        }
        true
    }

    /// Light a torch somewhere, or put it out.
    fn set_lit(&mut self, pos: IVec3, lit: bool) -> bool {
        let Some(torch) = self.world.at(pos).and_then(Block::torch) else { return false };
        let Some(block) = (Torch { lit, ..torch }).block() else { return false };
        self.world.set(pos, block);
        self.torches.entry(pos).or_insert(Placed { left: TORCH_LASTS as f32, lit }).lit = lit;
        true
    }

    /// The torch that was here falls down, and goes out.
    pub(crate) fn drop_torch(&mut self, pos: IVec3) {
        if let Some(torch) = self.torches.remove(&pos) {
            self.drop_worn(TORCH, Batch { rot: 0.0, count: 1 }, torch.uses(), pos.as_vec3() + 0.5);
        }
    }

    /// Those that the player carries burn down, and water and rain put them out. `look_at_weather` is whether rain may do that now.
    fn tick_carried_torches(&mut self, look_at_weather: bool) {
        if self.inventory.count(LIT_TORCH) > 0 {
            let rained_on = look_at_weather && is_wet(&self.weather().at(self.player.pos)) && !self.is_under_roof();
            if rained_on || self.world.at(self.player.head()).is_some_and(Block::is_water) {
                self.inventory.douse_torches();
            } else if self.ticks.is_multiple_of(TICK_RATE as u32) {
                self.inventory.wear(LIT_TORCH, 1);
            }
        }
    }

    /// Torches burn down, and rain and snow put them out.
    pub(crate) fn tick_torches(&mut self) {
        let look_at_weather = self.ticks.is_multiple_of(WEATHER_TICKS);
        self.each_up(|sim| sim.tick_carried_torches(look_at_weather));
        for torch in self.torches.values_mut().filter(|t| t.lit) {
            torch.left -= TICK;
        }
        let weather = self.weather();
        for (p, torch) in self.torches.iter().map(|(p, t)| (*p, *t)).collect::<Vec<_>>() {
            if torch.left <= 0.0 {
                self.torches.remove(&p);
                self.world.set(p, self.world.left_without(p));
                continue;
            }
            // Where it isn't loaded, it just burns.
            let Some(block) = self.world.at(p) else { continue };
            let Some(Torch { on, .. }) = block.torch() else {
                // Something else is there now, such as water.
                self.drop_torch(p);
                continue;
            };
            if !self.world.holds_torch(p, on) {
                self.world.set(p, self.world.left_without(p));
                self.drop_torch(p);
            } else if torch.lit && look_at_weather {
                let rained_on = is_wet(&weather.at(p.as_vec3())) && !self.is_covered(p);
                if rained_on || self.world.buried(p) >= BURIED {
                    self.set_lit(p, false);
                }
            }
        }
    }

    /// Where torches scare wolves.
    pub(crate) fn lit_torches(&self) -> impl Iterator<Item = Point> {
        let placed =
            self.torches.iter().filter(|t| t.1.lit).map(|(p, _)| Point::from(p.as_vec3() + Vec3::new(0.5, 0.0, 0.5)));
        placed.chain(self.those_up().filter(|p| p.inventory.holds(LIT_TORCH)).map(|p| p.player.pos))
    }

    /// Peel the bark off a birch. Returns whether there was any.
    pub(crate) fn peel(&mut self, p: IVec3) -> bool {
        let Some(block) = self.world.at(p).filter(|_| self.world.peel(p)) else { return false };
        self.block_noise(Sound::Break, block, p);
        if self.inventory.has_room_for(Item::BirchBark) {
            self.inventory.add(Item::BirchBark, BARK);
        } else {
            self.drop_item(Item::BirchBark, Batch { rot: 0.0, count: BARK }, self.player.pos + Vec3::Y * 0.5);
        }
        true
    }

    /// The slots of what's in the player's hands.
    pub(crate) fn hand_slots(&self) -> [usize; 2] {
        [self.inventory.selected(), OFF_HAND]
    }
}
