//! Chests hold many kinds of things, in slots like the inventory's, but little in all.

use crate::fires::Fire;
use crate::food::{CHEST_HOLDS, temperature};
use crate::hands::REACH;
use crate::{Block, Inventory, Item, Point, Sim};
use glam::{IVec3, Vec3};
use serde::{Deserialize, Serialize};

/// How many slots one has.
pub const CHEST_SLOTS: usize = 30;
/// How far from an open one the player can get before it's closed, in blocks.
const CLOSES: f32 = REACH + 1.5;

/// Where a chest is that's open.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum OpenChest {
    At(IVec3),
    /// On which sled, and which of what's on that.
    On(usize, usize),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Chest {
    pub items: Inventory,
    /// As in `Stored`.
    pub(crate) room: Option<f32>,
}

impl Default for Chest {
    fn default() -> Self {
        Self { items: Inventory::of_chest(), room: None }
    }
}

impl Chest {
    pub(crate) fn is_empty(&self) -> bool {
        self.items.slots().iter().all(Option::is_none)
    }

    /// Some food that's in it.
    pub(crate) fn food(&self) -> Option<Item> {
        self.items.slots().iter().flatten().map(|s| s.0).find(|item| item.keeps().is_some())
    }

    /// Remove a piece of that.
    pub(crate) fn lose_food(&mut self) {
        if let Some(item) = self.food() {
            self.items.take(item, 1);
        }
    }
}

impl Sim {
    /// Do something with the inventory, and with what's in the open chest, if one is.
    pub fn with_chest<T>(&mut self, act: impl FnOnce(&mut Sim) -> T) -> T {
        let Some(open) = self.open_chest else { return act(self) };
        let Chest { mut items, room } = match open {
            OpenChest::At(p) => self.chests.remove(&p),
            OpenChest::On(..) => self.chest_on(open).map(std::mem::take),
        }
        .unwrap_or_default();
        items.holds = self.holds(open);
        self.inventory.chest = Some(Box::new(items));
        let result = act(self);
        if let Some(items) = self.inventory.chest.take() {
            let chest = Chest { items: *items, room };
            match open {
                OpenChest::At(p) => self.put_chest(p, chest),
                OpenChest::On(..) => {
                    if let Some(place) = self.chest_on(open) {
                        *place = chest;
                    }
                }
            }
        }
        result
    }

    /// A copy of the inventory, with what's in the open chest.
    pub fn inventory_and_chest(&self) -> Inventory {
        let mut inventory = self.inventory.clone();
        inventory.chest = self.open_chest.map(|open| {
            let chest = self.look_in(open);
            let mut items = chest.map_or_else(Inventory::of_chest, |chest| chest.items.clone());
            items.holds = self.holds(open);
            Box::new(items)
        });
        inventory
    }

    /// How warm it is in the open chest, for someone who was told. It may be up to the ground, which only the server knows.
    pub fn chest_temperature(&self) -> Option<f32> {
        self.open_chest.and(self.world.told_chest)
    }

    /// The same, as the server works it out.
    pub(crate) fn warmth_in_chest(&self) -> Option<f32> {
        let open = self.open_chest?;
        let p = match open {
            OpenChest::At(p) => p,
            OpenChest::On(i, _) => self.sleds.get(i)?.cell(),
        };
        // What was last seen of its room, and fires, only matter where nothing is loaded, and it's within reach.
        Some(temperature(&mut None, p, None, &self.world, &self.heat, &[], &self.weather()))
    }

    /// The weight of what fits in it.
    fn holds(&self, open: OpenChest) -> f32 {
        match open {
            OpenChest::At(p) => self.world.at(p).map_or(CHEST_HOLDS, Block::capacity),
            // Those are of wood.
            OpenChest::On(..) => CHEST_HOLDS,
        }
    }

    /// A chest that isn't empty, or is on a sled.
    pub(crate) fn look_in(&self, open: OpenChest) -> Option<&Chest> {
        match open {
            OpenChest::At(p) => self.chests.get(&p),
            OpenChest::On(i, n) => self.sleds.get(i)?.crates.get(n)?.as_ref()?.chest.as_deref(),
        }
    }

    /// The same, if it's on a sled.
    pub(crate) fn chest_on(&mut self, open: OpenChest) -> Option<&mut Chest> {
        let OpenChest::On(i, n) = open else { return None };
        self.sleds.get_mut(i)?.crates.get_mut(n)?.as_mut()?.chest.as_deref_mut()
    }

    /// Unless it's empty.
    fn put_chest(&mut self, p: IVec3, chest: Chest) {
        if !chest.is_empty() {
            self.chests.insert(p, chest);
        }
    }

    /// Close the open chest, if it's gone or out of reach.
    pub(crate) fn tick_chest(&mut self) {
        let at = match self.open_chest {
            None => return,
            Some(OpenChest::At(p)) => {
                self.world.at(p).is_some_and(|b| b.is_chest()).then(|| Point::from(p.as_vec3() + 0.5))
            }
            Some(open @ OpenChest::On(i, n)) => {
                self.look_in(open).map(|_| self.sleds[i].crate_place(n) + Vec3::Y * 0.5)
            }
        };
        let is_near = at.is_some_and(|at| self.player.eye(1.0).distance(at) < CLOSES);
        if !is_near || self.death.is_some() || self.won {
            self.open_chest = None;
        }
    }

    pub(crate) fn spoil_chests(&mut self, dt: f32) {
        let weather = self.weather();
        let fires: Vec<_> = self.all_fires().filter(Fire::is_big).collect();
        let (world, heat) = (&self.world, &self.heat);
        let mut spilled = Vec::new();
        self.chests.retain(|&p, chest| {
            let block = world.at(p);
            chest.items.spoil(temperature(&mut chest.room, p, None, world, heat, &fires, &weather), dt);
            // There may be no slot for what has gone bad.
            spilled.extend(chest.items.take_spilled().into_iter().map(|s| (p, s)));
            block.is_none_or(|b| b.is_chest()) && !chest.is_empty()
        });
        for (p, (item, batch)) in spilled {
            self.drop_item(item, batch, p.as_vec3() + Vec3::new(0.5, 1.0, 0.5));
        }
    }

    /// Some food in a chest that rats can get at.
    pub(crate) fn chest_feeds_rats(&self, p: IVec3) -> Option<Item> {
        let food = self.chests.get(&p)?.food()?;
        (!self.world.at(p).is_some_and(Block::is_stone_store)).then_some(food)
    }

    /// Remove a piece of food from a chest.
    pub(crate) fn lose_from_chest(&mut self, p: IVec3) {
        let Some(mut chest) = self.chests.remove(&p) else { return };
        chest.lose_food();
        self.put_chest(p, chest);
    }

    /// Have all that's in a chest fall out of it.
    pub(crate) fn spill_chest(&mut self, p: IVec3) {
        let Some(mut chest) = self.chests.remove(&p) else { return };
        for (item, batch) in chest.items.take_all_bait() {
            self.drop_item(item, batch, p.as_vec3() + 0.5);
        }
        for slot in 0..CHEST_SLOTS {
            let Some((item, batches, worn)) = chest.items.take_from(slot, u32::MAX) else { continue };
            for batch in batches {
                self.drop_worn(item, batch, worn, p.as_vec3() + 0.5);
            }
        }
    }
}
