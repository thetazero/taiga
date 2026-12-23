//! Torches: they light up the dark for a while, held, on the ground or on a wall, until they've burned down or get wet.
//! Candles are the same, but dimmer, and last far longer. What else is said here of torches goes for both. Only tallow candles smoke.

use crate::block::Torch;
use crate::chunk::HEIGHT;
use crate::climate::Local;
use crate::food::Batch;
use crate::heat::TORCH_HEAT;
use crate::item::{CANDLE, LIT_CANDLE, LIT_TALLOW_CANDLE, LIT_TORCH, OFF_HAND, TALLOW_CANDLE, TORCH};
use crate::{Block, DAY, Inventory, Item, Sim, Sound, TICK, TICK_RATE, Target, World};
use glam::{IVec3, Vec3};
use serde::{Deserialize, Serialize};

/// How much rain or snow it takes to put a torch out.
const WET: f32 = 0.05;
/// Ticks between looks at the weather.
const WEATHER_TICKS: u32 = 15;
/// How long before it's gone a torch starts to fade, in seconds.
pub(crate) const FADES: f32 = 20.0;
/// How much bark comes off a birch.
pub(crate) const BARK: u32 = 3;

/// What burns like a torch.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum TorchKind {
    Torch,
    /// Of wax.
    Candle,
    /// A candle of fat.
    Tallow,
}

impl TorchKind {
    pub const ALL: [Self; 3] = [TorchKind::Torch, TorchKind::Candle, TorchKind::Tallow];

    pub fn item(self, lit: bool) -> Item {
        match self {
            TorchKind::Torch => [TORCH, LIT_TORCH][usize::from(lit)],
            TorchKind::Candle => [CANDLE, LIT_CANDLE][usize::from(lit)],
            TorchKind::Tallow => [TALLOW_CANDLE, LIT_TALLOW_CANDLE][usize::from(lit)],
        }
    }

    pub(crate) fn name(self) -> &'static str {
        self.item(false).name()
    }

    pub(crate) fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }

    /// How long one burns, in seconds.
    pub fn lasts(self) -> u32 {
        match self {
            TorchKind::Torch => 240,
            TorchKind::Candle => 2 * DAY as u32,
            TorchKind::Tallow => DAY as u32,
        }
    }

    /// How bright one is, next to a torch.
    pub fn brightness(self) -> f32 {
        match self {
            TorchKind::Torch => 1.0,
            TorchKind::Candle | TorchKind::Tallow => 0.5,
        }
    }

    /// The heat one gives off, per second.
    pub(crate) fn heat(self) -> f32 {
        match self {
            TorchKind::Torch => TORCH_HEAT,
            TorchKind::Candle | TorchKind::Tallow => TORCH_HEAT / 10.0,
        }
    }

    /// How much smoke one makes, next to a campfire. In a closed room with a high ceiling, one can burn all the way down before
    /// that gets to anyone's head. Several can't, nor can one in a low cabin.
    pub fn smoke(self) -> f32 {
        match self {
            TorchKind::Torch | TorchKind::Candle => 0.0,
            TorchKind::Tallow => 0.05,
        }
    }

    /// How many layers of snow around one put it out.
    pub(crate) fn buried(self) -> u8 {
        match self {
            TorchKind::Torch => 6,
            TorchKind::Candle | TorchKind::Tallow => 3,
        }
    }
}

impl Item {
    /// Which it is, if it's one, and whether it burns.
    pub fn torch(self) -> Option<(TorchKind, bool)> {
        let Item::Block(block) = self else { return None };
        block.torch().map(|torch| (torch.kind, torch.lit))
    }

    /// The same, but not burning, as where it's put away.
    pub fn put_out(self) -> Self {
        self.torch().map_or(self, |(kind, _)| kind.item(false))
    }
}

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
    pub(crate) fn uses(self) -> u32 {
        (self.kind.lasts() - 1).min((self.kind.lasts() as f32 - self.left).max(0.0) as u32)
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

impl Block {
    /// Whether a torch can be on it: on top, or else on a side.
    fn holds_torch(self, on_top: bool) -> bool {
        if on_top { self.is_level() } else { self.is_wall() || self.is_leaves() }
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
        TorchKind::ALL.into_iter().map(|kind| kind.brightness() * self.flame(kind)).fold(0.0, f32::max)
    }
}

impl Sim {
    /// How bright the flame is of the torch in the player's hand, 0 to 1.
    pub fn held_flame(&self) -> f32 {
        self.inventory.torchlight()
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
        let uses = self.inventory.take_used(item)?;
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

    /// The torch that was here falls down, and goes out.
    pub(crate) fn drop_torch(&mut self, pos: IVec3) {
        if let Some(torch) = self.torches.remove(&pos) {
            self.drop_worn(torch.kind.item(false), Batch { rot: 0.0, count: 1 }, torch.uses(), pos.as_vec3() + 0.5);
        }
    }

    /// Those that the player carries burn down, and water and rain put them out. `look_at_weather` is whether rain may do that now.
    fn tick_carried_torches(&mut self, look_at_weather: bool) {
        let burning =
            TorchKind::ALL.map(|kind| kind.item(true)).into_iter().filter(|&lit| self.inventory.count(lit) > 0);
        let burning: Vec<_> = burning.collect();
        if !burning.is_empty() {
            let rained_on = look_at_weather && is_wet(&self.weather().at(self.player.pos)) && !self.is_under_roof();
            if rained_on || self.world.at(self.player.head()).is_some_and(Block::is_water) {
                self.inventory.douse_torches();
            } else if self.ticks.is_multiple_of(TICK_RATE as u32) {
                burning.into_iter().for_each(|lit| self.inventory.wear(lit, 1));
            }
        }
    }

    /// Torches burn down, and rain and snow put them out.
    pub(crate) fn tick_torches(&mut self) {
        let look_at_weather = self.ticks.is_multiple_of(WEATHER_TICKS);
        self.each_up(|sim| sim.tick_carried_torches(look_at_weather));
        self.tick_tables(look_at_weather);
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
        if self.inventory.has_room_for(Item::BirchBark) {
            self.inventory.add(Item::BirchBark, BARK);
        } else {
            self.drop_item(Item::BirchBark, Batch { rot: 0.0, count: BARK }, self.player.pos + Vec3::Y * 0.5);
        }
    }

    /// The slots of what's in the player's hands.
    pub(crate) fn hand_slots(&self) -> [usize; 2] {
        [self.inventory.selected(), OFF_HAND]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Weather;

    #[test]
    fn candles_are_dimmer_and_last_longer() {
        let [torch, candle, tallow] = TorchKind::ALL;
        assert!((torch.lasts()..candle.lasts()).contains(&tallow.lasts()) && tallow.lasts() > torch.lasts());
        assert!(f64::from(candle.lasts()) > DAY && candle.lasts() > 5 * torch.lasts());
        assert!(candle.brightness() < torch.brightness() && candle.heat() < torch.heat());
        assert!(Block::LitCandle.glow() > 0.0 && Block::LitCandle.glow() < Block::LitTorch.glow());
    }

    #[test]
    fn rain_and_snow_put_them_out_but_not_clouds() {
        let dry = Local { rain: 0.0, snowfall: 0.0, clouds: 1.0, ..Weather::new(1, 0.0).at(Vec3::ZERO) };
        let wet = [dry, Local { rain: 0.5, ..dry }, Local { snowfall: 0.5, ..dry }].map(|here| is_wet(&here));
        assert_eq!(wet, [false, true, true]);
    }

    #[test]
    fn torches_and_fires_do_not_float_over_what_is_low() {
        assert!(Block::Campfire.needs_floor(), "which has to be level");
        for (under, holds) in
            [(Block::IceLayer1, false), (Block::Mill, false), (Block::IceBlock, true), (Block::Planks, true)]
        {
            assert_eq!((under.holds_torch(true), under.is_level()), (holds, holds), "{under:?}");
        }
    }

    #[test]
    fn each_goes_on_the_ground_and_on_walls() {
        assert!(Block::Glass.holds_torch(false), "also of glass");
        for (kind, lit) in TorchKind::ALL.into_iter().flat_map(|kind| [(kind, false), (kind, true)]) {
            for on in [IVec3::NEG_Y, IVec3::NEG_Z, IVec3::X, IVec3::Z, IVec3::NEG_X] {
                let torch = Torch { kind, lit, on };
                let block = torch.block().expect("it goes there");
                assert_eq!((block.torch(), Block::named(block.name())), (Some(torch), Some(block)));
                assert_eq!(Item::Block(block.as_carried()), kind.item(false));
            }
            assert_eq!(Torch { kind, lit, on: IVec3::Y }.block(), None, "not on ceilings");
        }
        assert_eq!(Block::LitCandleWest.name(), "lit candle on a wall to the west");
        assert_eq!(Block::LitTallowCandleSouth.glow(), Block::LitTallowCandle.glow());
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
