//! Torches: they light up the dark for a while, held, on the ground or on a wall, until they've burned down or get wet.
//! Candles are the same, but dimmer, and last far longer. What else is said here of torches goes for both. Only tallow candles smoke.

use crate::block::Torch;
use crate::chunk::HEIGHT;
use crate::climate::Local;
use crate::jobs::Job;
use crate::{Block, Inventory, Item, OFF_HAND, Sim, Sound, Stack, TICK, Target, Turn, World};
use glam::{IVec3, Vec3};
use serde::{Deserialize, Serialize};
pub use taiga_matter::torches::*;

/// How much rain or snow it takes to put a torch out.
const WET: f32 = 0.05;
/// How long before it's gone a torch starts to fade, in seconds.
pub(crate) const FADES: f32 = 20.0;

/// A torch on the ground or on a wall.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Placed {
    pub kind: TorchKind,
    /// How long it can still burn, in seconds.
    pub left: f32,
    pub lit: bool,
}

impl Placed {
    /// How often it has been used, as a tool.
    fn uses(self) -> u32 {
        (self.kind.lasts() - 1).min((self.kind.lasts() as f32 - self.left).max(0.0) as u32)
    }

    /// As it's carried, once it's out.
    pub(crate) fn stack(self) -> Stack {
        Stack::new(self.kind.item(false), 1).used(self.uses())
    }

    /// How high its flame is, 0 to 1.
    pub fn flame(self) -> f32 {
        if self.lit { flame(self.left) } else { 0.0 }
    }
}

fn flame(left: f32) -> f32 {
    (left / FADES).clamp(0.3, 1.0)
}

pub(crate) fn is_wet(weather: &Local) -> bool {
    weather.rain.max(weather.snowfall) > WET
}

impl World {
    /// Whether a torch can be on what's on a side of it.
    fn holds_torch(&self, p: IVec3, on: IVec3) -> bool {
        on.y <= 0 && self.at(p + on).is_some_and(|b| b.holds_torch(on.y < 0))
    }
}

impl Inventory {
    /// How high the flame of one that's in hand is, 0 to 1.
    pub fn flame(&self, kind: TorchKind) -> f32 {
        let lit = kind.item(true);
        if self.holds(lit) { flame((kind.lasts() - self.uses(lit)) as f32) } else { 0.0 }
    }

    /// How bright the brightest that's in hand is, 0 to 1.
    pub fn torchlight(&self) -> f32 {
        TorchKind::ALL.into_iter().map(|kind| kind.brightness() * self.flame(kind)).fold(self.ember_light(), f32::max)
    }

    /// The same of an ember lantern, which is as bright as ever.
    pub fn ember_light(&self) -> f32 {
        if self.holds(Item::Block(Block::EmberLantern)) { in_hand(Block::EmberLantern) } else { 0.0 }
    }

    /// How bright the pale light in hand or on the head is, next to a new torch in hand, 0 to 1.
    pub fn pale_light(&self) -> f32 {
        let has = self.holds(Item::Block(Block::PaleLantern)) || self.wears(Item::MinersHelmet);
        if has { in_hand(Block::PaleLantern) } else { 0.0 }
    }
}

/// How bright a lantern is next to a new torch: as much dimmer in hand as it is once both are placed.
fn in_hand(lantern: Block) -> f32 {
    let torch = Torch { kind: TorchKind::Torch, lit: true, on: IVec3::NEG_Y }.block().map_or(1.0, Block::glow);
    lantern.glow() / torch
}

impl Sim {
    /// How bright the flame is of the torch in the player's hand, 0 to 1.
    pub fn held_flame(&self) -> f32 {
        self.entities.me.inventory.torchlight()
    }

    /// Put a torch on what's looked at. Returns what it is there, and where.
    pub(crate) fn put_torch(&mut self, item: Item, target: Target) -> Option<(IVec3, Block)> {
        let (kind, lit) = item.torch()?;
        let target = self.place_at(target);
        if self.is_in_the_way(target.pos) {
            return None;
        }
        let replaces = self.world.at(target.pos).is_some_and(Block::is_junk);
        let pos = if replaces { target.pos } else { target.front };
        if !(0..HEIGHT).contains(&pos.y) || !self.world.at(pos).is_some_and(Block::has_room) {
            return None;
        }
        // On the ground, if not on what's looked at.
        let block = [target.pos - pos, IVec3::NEG_Y]
            .into_iter()
            .filter(|&on| on != IVec3::ZERO && self.world.holds_torch(pos, on))
            .find_map(|on| Torch { kind, lit, on }.block())?;
        let uses = self.entities.me.inventory.take_used(item)?.worn();
        self.world.set(pos, block);
        self.torches.insert(pos, Placed { kind, left: (kind.lasts() - uses) as f32, lit });
        Some((pos, block))
    }

    /// Light a torch somewhere, or put it out.
    pub(crate) fn set_lit(&mut self, pos: IVec3, lit: bool) -> bool {
        let Some(torch) = self.world.at(pos).and_then(Block::torch) else { return false };
        let Some(block) = (Torch { lit, ..torch }).block() else { return false };
        self.world.set(pos, block);
        self.torches.entry(pos).or_insert(Placed { kind: torch.kind, left: torch.kind.lasts() as f32, lit }).lit = lit;
        true
    }
}

impl Turn<'_> {
    /// The torch that was here falls down, and goes out.
    pub(crate) fn drop_torch(&mut self, pos: IVec3) {
        if let Some(torch) = self.torches.remove(&pos) {
            self.drop_stack(torch.stack(), pos.as_vec3() + 0.5);
        }
    }
}

impl Sim {
    /// Those that the player carries burn down, and water and rain put them out. `look_at_weather` is whether rain may do that now.
    fn tick_carried_torches(&mut self, look_at_weather: bool) {
        if self.entities.me.inventory.has_lit() {
            let rained_on =
                look_at_weather && is_wet(&self.weather().at(self.entities.me.player.pos)) && !self.is_under_roof();
            if rained_on || self.world.has_water(self.entities.me.player.head()) {
                self.entities.me.inventory.douse_torches();
            } else if self.is_due(Job::BurnTorches) {
                self.entities.me.inventory.burn_torches(1);
            }
        }
    }

    /// Torches burn down, and rain and snow put them out.
    pub(crate) fn tick_torches(&mut self) {
        let look_at_weather = self.is_due(Job::Douse);
        self.each_up(|sim| sim.tick_carried_torches(look_at_weather));
        self.tick_tables(look_at_weather);
        for torch in self.torches.values_mut().filter(|t| t.lit) {
            torch.left -= TICK;
        }
        let weather = self.weather();
        for (p, torch) in self.torches.iter().map(|(p, t)| (*p, *t)).collect::<Vec<_>>() {
            if torch.left <= 0.0 {
                self.torches.remove(&p);
                self.around.world.set(p, self.around.world.left_without(p));
                continue;
            }
            // Where it isn't loaded, it just burns.
            let Some(block) = self.world.at(p) else { continue };
            let Some(Torch { on, .. }) = block.torch() else {
                // Something else is there now, such as water.
                self.turn().drop_torch(p);
                continue;
            };
            if !self.world.holds_torch(p, on) {
                self.around.world.set(p, self.around.world.left_without(p));
                self.turn().drop_torch(p);
            } else if torch.lit && look_at_weather {
                let rained_on = is_wet(&weather.at(p.as_vec3())) && !self.is_covered(p);
                if rained_on || self.world.buried(p) >= torch.kind.buried() {
                    self.set_lit(p, false);
                }
            }
        }
    }

    /// Peel the bark off a birch, if there's any.
    pub(crate) fn peel(&mut self, p: IVec3) {
        let Some(block) = self.world.at(p).filter(|_| self.world.peel(p)) else { return };
        self.block_noise(Sound::Break, block, p);
        if self.entities.me.inventory.has_room_for(Item::BirchBark) {
            self.entities.me.inventory.add(Item::BirchBark, BARK);
        } else {
            let at = self.entities.me.player.pos + Vec3::Y * 0.5;
            self.turn().drop_item(Item::BirchBark, BARK, at);
        }
    }

    /// The slots of what's in the player's hands.
    pub(crate) fn hand_slots(&self) -> [usize; 2] {
        [self.entities.me.inventory.selected(), OFF_HAND]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Weather;

    #[test]
    fn a_pale_lantern_shines_in_either_hand_but_less_than_a_torch() {
        let lantern = Item::Block(Block::PaleLantern);
        let mut inventory = Inventory::default();
        inventory.add(lantern, 1);
        let shines = inventory.pale_light();
        assert!((0.2..0.8).contains(&shines) && inventory.torchlight() == 0.0, "{shines}");
        inventory.swap(0, OFF_HAND);
        assert_eq!((inventory.held(), inventory.pale_light()), (None, shines));
        inventory.swap(5, OFF_HAND);
        assert_eq!(inventory.pale_light(), 0.0, "it's put away");
        inventory.add(Item::MinersHelmet, 1);
        assert_eq!(inventory.pale_light(), 0.0, "it isn't worn");
        inventory.put_on(Item::MinersHelmet);
        assert_eq!(inventory.pale_light(), shines);
    }

    #[test]
    fn rain_and_snow_put_them_out_but_not_clouds() {
        let dry = Local { rain: 0.0, snowfall: 0.0, clouds: 1.0, ..Weather::new(1, 0.0).at(Vec3::ZERO) };
        let wet = [dry, Local { rain: 0.5, ..dry }, Local { snowfall: 0.5, ..dry }].map(|here| is_wet(&here));
        assert_eq!(wet, [false, true, true]);
    }

    #[test]
    fn each_that_is_lit_burns_down_by_itself() {
        let mut inventory = Inventory::default();
        inventory.add(crate::LIT_TORCH, 2);
        inventory.add(crate::TORCH, 3);
        inventory.swap(1, OFF_HAND);
        inventory.burn_torches(7);
        assert_eq!([0, OFF_HAND, 2].map(|slot| inventory.uses_in(slot)), [7, 7, 0]);
    }

    #[test]
    fn each_is_lit_and_put_out_as_itself() {
        for kind in TorchKind::ALL {
            let mut inventory = Inventory::default();
            inventory.add(kind.item(false), 1);
            assert!(inventory.light_torch(0) && inventory.flame(kind) > 0.9);
            inventory.douse_torches();
            assert_eq!(inventory.slots()[0], Some((kind.item(false), 1)));
            assert_eq!(TorchKind::named(kind.name()), Some(kind));
        }
    }
}
