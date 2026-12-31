//! Chests hold many kinds of things, in slots like the inventory's, but little in all.

use crate::fires::Fire;
use crate::food::{CHEST_HOLDS, temperature};
use crate::hands::REACH;
use crate::noise::{Random, place_hash};
use crate::{Block, Inventory, Item, Point, Setting, Sim, Turn};
use glam::{IVec3, Vec3};
use serde::{Deserialize, Serialize};

/// How many slots one has.
pub const CHEST_SLOTS: usize = 30;
/// How far from an open one the player can get before it's closed, in blocks.
const CLOSES: f32 = REACH + 1.5;
/// Sets apart what's random in old chests from the rest.
const LOOT: u32 = 0x1007;

/// Where a chest is that's open.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum OpenChest {
    At(IVec3),
    /// The `id` of the sled that it's on, and which of what's on that.
    On(u32, usize),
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
        let Some(open) = self.entities.me.open_chest else { return act(self) };
        let Chest { mut items, room } = match open {
            OpenChest::At(p) => self.chests.remove(&p),
            OpenChest::On(..) => self.chest_on(open).map(std::mem::take),
        }
        .unwrap_or_default();
        items.holds = self.holds(open);
        self.entities.me.inventory.chest = Some(Box::new(items));
        let result = act(self);
        if let Some(items) = self.entities.me.inventory.chest.take() {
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
        let mut inventory = self.entities.me.inventory.clone();
        inventory.chest = self.entities.me.open_chest.map(|open| {
            let chest = self.look_in(open);
            let mut items = chest.map_or_else(Inventory::of_chest, |chest| chest.items.clone());
            items.holds = self.holds(open);
            Box::new(items)
        });
        inventory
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
            OpenChest::On(id, n) => self.entities.sleds.by_id(id)?.crates.get(n)?.as_ref()?.chest.as_deref(),
        }
    }

    /// Which kind of chest is open.
    pub fn open_chest_block(&self) -> Option<Block> {
        match self.entities.me.open_chest? {
            OpenChest::At(p) => self.world.at(p),
            OpenChest::On(id, n) => Some(self.entities.sleds.by_id(id)?.crates.get(n)?.as_ref()?.block()),
        }
    }

    /// The same, if it's on a sled.
    pub(crate) fn chest_on(&mut self, open: OpenChest) -> Option<&mut Chest> {
        let OpenChest::On(id, n) = open else { return None };
        self.entities.sleds.by_id_mut(id)?.crates.get_mut(n)?.as_mut()?.chest.as_deref_mut()
    }
}

impl Setting {
    /// Put what's in a chest that nobody has opened yet into it, if this is one. From then on, it's an iron-bound chest like any
    /// other. It's the same whoever does it, and whenever.
    pub(crate) fn unseal(&mut self, p: IVec3) {
        let Some(table) = self.world.at(p).and_then(Block::loot) else { return };
        let start = place_hash(self.world.seed() ^ LOOT ^ (p.y as u32) << 16, p.x, p.z);
        let mut chest = Chest::default();
        for (item, count) in table.roll(&mut Random(start)) {
            chest.items.add(item, count);
        }
        self.world.set(p, Block::DeadIronBoundChest);
        self.put_chest(p, chest);
    }

    /// Unless it's empty.
    fn put_chest(&mut self, p: IVec3, chest: Chest) {
        if !chest.is_empty() {
            self.chests.insert(p, chest);
        }
    }
}

impl Sim {
    /// Close the open chest, if it's gone or out of reach.
    pub(crate) fn tick_chest(&mut self) {
        let at = match self.entities.me.open_chest {
            None => return,
            Some(OpenChest::At(p)) => {
                self.world.at(p).is_some_and(|b| b.is_chest()).then(|| Point::from(p.as_vec3() + 0.5))
            }
            Some(open @ OpenChest::On(id, n)) => {
                let sled = self.entities.sleds.by_id(id).filter(|_| self.look_in(open).is_some());
                sled.map(|sled| sled.crate_place(n) + Vec3::Y * 0.5)
            }
        };
        let is_near = at.is_some_and(|at| self.entities.me.player.eye(1.0).distance(at) < CLOSES);
        if !is_near || self.entities.me.death.is_some() || self.entities.me.won {
            self.entities.me.open_chest = None;
        }
    }

    pub(crate) fn spoil_chests(&mut self, dt: f32) {
        let weather = self.weather();
        let fires: Vec<_> = self.all_fires().filter(Fire::is_big).collect();
        let world = &self.around.world;
        let mut spilled = Vec::new();
        self.around.chests.retain(|&p, chest| {
            let block = world.at(p);
            chest.items.spoil(temperature(&mut chest.room, p, None, world, &fires, &weather), dt);
            // There may be no slot for what has gone bad.
            spilled.extend(chest.items.take_spilled().into_iter().map(|s| (p, s)));
            block.is_none_or(|b| b.is_chest()) && !chest.is_empty()
        });
        for (p, (item, batch)) in spilled {
            self.turn().drop_item(item, batch, p.as_vec3() + Vec3::new(0.5, 1.0, 0.5));
        }
    }
}

impl Setting {
    /// Some food in a chest that rats can get at.
    pub(crate) fn chest_feeds_rats(&self, p: IVec3) -> Option<Item> {
        let food = self.chests.get(&p)?.food()?;
        (!self.world.at(p).is_some_and(Block::is_sturdy_store)).then_some(food)
    }

    /// Remove a piece of food from a chest.
    pub(crate) fn lose_from_chest(&mut self, p: IVec3) {
        let Some(mut chest) = self.chests.remove(&p) else { return };
        chest.lose_food();
        self.put_chest(p, chest);
    }
}

impl Turn<'_> {
    /// Have all that's in a chest fall out of it.
    pub(crate) fn spill_chest(&mut self, p: IVec3) {
        self.unseal(p);
        if let Some(chest) = self.chests.remove(&p) {
            self.spill_items(chest, Point::from(p.as_vec3() + 0.5));
        }
    }

    /// The same, for what was in one.
    pub(crate) fn spill_items(&mut self, mut chest: Chest, from: Point) {
        for (item, batch) in chest.items.take_all_bait() {
            self.drop_item(item, batch, from);
        }
        for slot in 0..CHEST_SLOTS {
            let Some((item, batches, worn)) = chest.items.take_from(slot, u32::MAX) else { continue };
            for batch in batches {
                self.drop_worn(item, batch, worn, from);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made;

    const AT: IVec3 = IVec3::new(4, made::GROUND + 1, 4);

    fn with_an_old_chest() -> Sim {
        let mut sim = made::sim(1, 1);
        sim.world.set(AT, Block::OldChest);
        sim
    }

    fn holds(sim: &Sim, p: IVec3) -> Vec<(Item, u32)> {
        sim.chests.get(&p).map_or(vec![], |chest| chest.items.slots().iter().flatten().copied().collect())
    }

    #[test]
    fn an_old_chest_has_the_same_in_it_for_whoever_opens_it_but_only_once() {
        let [mut sim, mut other] = [with_an_old_chest(), with_an_old_chest()];
        [&mut sim, &mut other].into_iter().for_each(|sim| sim.unseal(AT));
        let found = holds(&sim, AT);
        assert!(found.iter().any(|s| s.0 == Item::WeakPotion) && found.len() > 1, "{found:?}");
        assert_eq!((sim.world.at(AT), &holds(&other, AT)), (Some(Block::DeadIronBoundChest), &found));
        sim.chests.remove(&AT);
        sim.unseal(AT);
        assert!(holds(&sim, AT).is_empty());
    }

    #[test]
    fn what_is_in_an_old_chest_falls_out_of_it_if_it_breaks() {
        let mut sim = with_an_old_chest();
        sim.turn().spill(AT);
        assert!(sim.entities.drops.iter().any(|drop| drop.item == Item::WeakPotion));
    }
}
