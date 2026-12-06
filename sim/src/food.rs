//! Food goes bad, faster the warmer it is, and not at all while it's frozen. Crates are for leaving it
//! somewhere cold, and racks for hanging it in smoke, which preserves it.

use crate::{Block, DAY, Heat, Item, Sim};
use glam::IVec3;
use std::collections::HashMap;

/// At this temperature, food lasts as long as `Item::keeps`.
const WARM: f32 = 15.0;
/// How much food fits in a crate.
pub const CRATE_HOLDS: u32 = 50;
/// How much hangs on a rack.
pub const RACK_HOLDS: u32 = 10;
/// How much is taken from one at a time.
pub const HANDFUL: u32 = 5;
/// Seconds it takes to smoke food, in the thickest smoke.
const SMOKING: f32 = 160.0;
/// Food that's this close to as bad, out of 1, counts as the same.
const ALIKE: f32 = 0.05;
/// A fire this near may be in the same room, in blocks.
const SAME_ROOM: f32 = 16.0;

/// How fast food goes bad at a temperature, compared to when it's `WARM`.
fn spoiling(temperature: f32) -> f32 {
    (temperature / WARM).max(0.0)
}

impl Item {
    /// How long it keeps where it's warm, in seconds, if it's food.
    pub fn keeps(self) -> Option<f32> {
        let days = match self {
            Item::RawMeat | Item::Mushroom => 1.0,
            Item::Berries | Item::RoastMeat => 2.0,
            Item::Flatbread => 3.0,
            Item::Grain => 6.0,
            Item::SmokedMeat | Item::SmokedMushroom => 8.0,
            // Longer than a winter.
            Item::SaltedMeat | Item::SaltedMushroom => 10.0,
            _ => return None,
        };
        Some(days * DAY as f32)
    }

    /// What it becomes in smoke, if that preserves it.
    pub fn smoked(self) -> Option<Self> {
        match self {
            Item::RawMeat => Some(Item::SmokedMeat),
            Item::Mushroom => Some(Item::SmokedMushroom),
            _ => None,
        }
    }

    /// What it becomes when it's salted, if it can be.
    fn salted(self) -> Option<Self> {
        match self {
            Item::RawMeat => Some(Item::SaltedMeat),
            Item::Mushroom => Some(Item::SaltedMushroom),
            _ => None,
        }
    }
}

/// Some food that's about as old.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Batch {
    /// 0 is fresh, and 1 has gone bad.
    pub rot: f32,
    pub count: u32,
}

impl Batch {
    /// Whether it's about as old as another. Bad food stays bad, and good food good.
    pub(crate) fn is_like(self, other: Batch) -> bool {
        (self.rot - other.rot).abs() < ALIKE && (self.rot < 1.0) == (other.rot < 1.0)
    }

    pub(crate) fn merge(&mut self, other: Batch) {
        let count = self.count + other.count;
        self.rot = (self.rot * self.count as f32 + other.rot * other.count as f32) / count as f32;
        self.count = count;
    }

    /// Let it lie for a while.
    pub(crate) fn spoil(&mut self, item: Item, temperature: f32, dt: f32) {
        if let Some(keeps) = item.keeps() {
            self.rot = (self.rot + spoiling(temperature) * dt / keeps).min(1.0);
        }
    }
}

/// All of a kind of food in one place, the oldest first.
#[derive(Clone, PartialEq, Default, Debug)]
pub struct Pile(Vec<Batch>);

impl Pile {
    pub fn batches(&self) -> &[Batch] {
        &self.0
    }

    pub fn count(&self) -> u32 {
        self.0.iter().map(|b| b.count).sum()
    }

    /// How much of it has gone bad.
    pub fn rotten(&self) -> u32 {
        self.0.iter().filter(|b| b.rot >= 1.0).map(|b| b.count).sum()
    }

    /// How bad the oldest of it is, 0 to 1.
    pub fn rot(&self) -> f32 {
        self.0.first().map_or(0.0, |b| b.rot)
    }

    pub(crate) fn add(&mut self, new: Batch) {
        if new.count == 0 {
            return;
        }
        if let Some(old) = self.0.iter_mut().find(|b| b.is_like(new)) {
            old.merge(new);
        } else {
            self.0.push(new);
        }
        self.0.sort_by(|a, b| b.rot.total_cmp(&a.rot));
    }

    /// Take as many as that, or all there are, the oldest first.
    pub(crate) fn take(&mut self, mut count: u32) -> Vec<Batch> {
        let mut taken = Vec::new();
        for batch in &mut self.0 {
            let n = batch.count.min(count);
            batch.count -= n;
            count -= n;
            if n > 0 {
                taken.push(Batch { count: n, ..*batch });
            }
        }
        self.0.retain(|b| b.count > 0);
        taken
    }

    /// Some of what's fresh isn't. Returns whether there was enough of it.
    pub(crate) fn make_old(&mut self, old: Batch) -> bool {
        let fresh = self.0.iter_mut().find(|b| b.rot == 0.0 && b.count >= old.count);
        let Some(fresh) = fresh else { return false };
        fresh.count -= old.count;
        self.0.push(old);
        self.0.retain(|b| b.count > 0);
        self.0.sort_by(|a, b| b.rot.total_cmp(&a.rot));
        true
    }

    /// Let it lie for a while.
    pub(crate) fn spoil(&mut self, item: Item, temperature: f32, dt: f32) {
        for batch in &mut self.0 {
            batch.spoil(item, temperature, dt);
        }
    }
}

/// What's in a crate or on a rack: one kind of food.
#[derive(Clone, PartialEq, Debug)]
pub struct Stored {
    pub item: Item,
    pub pile: Pile,
    /// How warm the room it's in was when last seen, if it was one with the player or a fire in it.
    pub room: Option<f32>,
    /// How far along smoking it is, 0 to 1.
    pub smoked: f32,
}

impl Stored {
    pub(crate) fn new(item: Item) -> Self {
        Self { item, pile: Pile::default(), room: None, smoked: 0.0 }
    }

    /// What's added hasn't been in the smoke yet.
    fn add(&mut self, batch: Batch) {
        let before = self.pile.count() as f32;
        self.smoked *= before / (before + batch.count as f32);
        self.pile.add(batch);
    }

    /// Leave it in smoke this thick for a while. It's no fresher for it.
    fn smoke(&mut self, thickness: f32, dt: f32) {
        let Some(smoked) = self.item.smoked() else { return };
        self.smoked += thickness * dt / SMOKING;
        if self.smoked >= 1.0 {
            (self.item, self.smoked) = (smoked, 0.0);
        }
    }

    fn temperature(&mut self, p: IVec3, loaded: bool, heat: &Heat, fires: &HashMap<IVec3, f32>, outdoors: f32) -> f32 {
        if loaded {
            self.room = heat.room_temperature(p);
        } else if !fires.keys().any(|f| f.as_vec3().distance(p.as_vec3()) < SAME_ROOM) {
            // Whatever kept it warm has burned down.
            self.room = None;
        }
        self.room.unwrap_or(outdoors)
    }
}

impl Sim {
    pub(crate) fn spoil_food(&mut self, dt: f32) {
        self.inventory.spoil(self.heat.air(), dt);
        let weather = self.weather();
        let (world, heat, fires) = (&self.world, &self.heat, &self.fires);
        self.crates.retain(|&p, stored| {
            let block = world.at(p);
            let temperature = stored.temperature(p, block.is_some(), heat, fires, weather.outdoors(p.y as f32));
            stored.pile.spoil(stored.item, temperature, dt);
            if block == Some(Block::Rack) {
                stored.smoke(heat.smoke_passing(world, p), dt);
            }
            block.is_none_or(Block::holds_food)
        });
        for drop in &mut self.drops {
            let room = heat.room_temperature(drop.pos.floor().as_ivec3());
            drop.spoil(room.unwrap_or(weather.outdoors(drop.pos.y)), dt);
        }
    }

    /// Salt a piece of the food that's carried: the first kind that can be, and the oldest of it.
    /// What has already gone bad of it stays. Returns whether there was any.
    pub(crate) fn salt_food(&mut self) -> bool {
        let mut carried = self.inventory.slots().iter().flatten();
        let Some((item, salted)) = carried.find_map(|&(item, _)| Some((item, item.salted()?))) else { return false };
        if !self.inventory.has_room_for(salted) || !self.inventory.take(Item::Salt, 1) {
            return false;
        }
        for batch in self.inventory.take_food(item, 1) {
            self.inventory.add_food(salted, batch);
        }
        true
    }

    /// Put the food in hand in a crate or on a rack. Returns whether that's what it's for, even if it's full.
    pub(crate) fn store_food(&mut self, p: IVec3) -> bool {
        let there = self.crates.get(&p);
        let fits = |item: &Item| item.keeps().is_some() && there.is_none_or(|s| s.item == *item);
        let Some(item) = self.inventory.held().filter(fits) else { return false };
        let most = if self.world.at(p) == Some(Block::Rack) { RACK_HOLDS } else { CRATE_HOLDS };
        let room = most.saturating_sub(there.map_or(0, |s| s.pile.count()));
        let moved = self.inventory.take_food(item, room);
        let stored = self.crates.entry(p).or_insert_with(|| Stored::new(item));
        for batch in moved {
            stored.add(batch);
        }
        true
    }

    /// Take this much food out of a crate or off a rack, and all that's gone bad. Returns whether there was any.
    pub(crate) fn take_stored(&mut self, p: IVec3, count: u32) -> bool {
        let Some(stored) = self.crates.get_mut(&p) else { return false };
        // The bad food is the oldest, so it comes out first.
        let taken = stored.pile.take(stored.pile.rotten().saturating_add(count));
        let item = stored.item;
        if stored.pile.count() == 0 {
            self.crates.remove(&p);
        }
        for batch in taken {
            self.inventory.add_food(item, batch);
        }
        true
    }
}
