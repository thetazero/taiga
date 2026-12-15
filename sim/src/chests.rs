//! Chests hold many kinds of things, in slots like the inventory's, but little in all.

use crate::Point;
use crate::food::temperature;
use crate::hands::REACH;
use crate::{Block, Inventory, Item, Sim};
use glam::{IVec3, Vec3};
use serde::{Deserialize, Serialize};

/// How many slots one has.
pub const CHEST_SLOTS: usize = 30;
/// The weight of what fits in one. That of planks is 1.
pub const CHEST_HOLDS: f32 = 10.0;
/// How far from an open one the player can get before it's closed, in blocks.
const CLOSES: f32 = REACH + 1.5;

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
    fn is_empty(&self) -> bool {
        self.items.slots().iter().all(Option::is_none)
    }

    /// Some food that's in it.
    pub(crate) fn food(&self) -> Option<Item> {
        self.items.slots().iter().flatten().map(|s| s.0).find(|item| item.keeps().is_some())
    }
}

impl Sim {
    /// Do something with the inventory, and with what's in the open chest, if one is.
    pub fn with_chest<T>(&mut self, act: impl FnOnce(&mut Sim) -> T) -> T {
        let Some(p) = self.open_chest else { return act(self) };
        let Chest { items, room } = self.chests.remove(&p).unwrap_or_default();
        self.inventory.chest = Some(Box::new(items));
        let result = act(self);
        if let Some(items) = self.inventory.chest.take() {
            self.put_chest(p, Chest { items: *items, room });
        }
        result
    }

    /// A copy of the inventory, with what's in the open chest.
    pub fn inventory_and_chest(&self) -> Inventory {
        let mut inventory = self.inventory.clone();
        inventory.chest = self
            .open_chest
            .map(|p| Box::new(self.chests.get(&p).map_or_else(Inventory::of_chest, |chest| chest.items.clone())));
        inventory
    }

    /// Unless it's empty.
    fn put_chest(&mut self, p: IVec3, chest: Chest) {
        if !chest.is_empty() {
            self.chests.insert(p, chest);
        }
    }

    /// Close the open chest, if it's gone or out of reach.
    pub(crate) fn tick_chest(&mut self) {
        let Some(p) = self.open_chest else { return };
        let is_near = self.player.eye(1.0).distance(p.as_vec3() + 0.5) < CLOSES;
        if !is_near || self.death.is_some() || self.won || self.world.at(p) != Some(Block::Chest) {
            self.open_chest = None;
        }
    }

    pub(crate) fn spoil_chests(&mut self, dt: f32) {
        let weather = self.weather();
        let (world, heat, fires) = (&self.world, &self.heat, &self.fires);
        let mut spilled = Vec::new();
        self.chests.retain(|&p, chest| {
            let block = world.at(p);
            chest.items.spoil(temperature(&mut chest.room, p, world, heat, fires, &weather), dt);
            // There may be no slot for what has gone bad.
            spilled.extend(chest.items.take_spilled().into_iter().map(|s| (p, s)));
            block.is_none_or(|b| b == Block::Chest) && !chest.is_empty()
        });
        for (p, (item, batch)) in spilled {
            self.drop_item(item, batch, p.as_vec3() + Vec3::new(0.5, 1.0, 0.5));
        }
    }

    /// Remove a piece of food from a chest.
    pub(crate) fn lose_from_chest(&mut self, p: IVec3) {
        let Some(mut chest) = self.chests.remove(&p) else { return };
        if let Some(item) = chest.food() {
            chest.items.take(item, 1);
        }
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
