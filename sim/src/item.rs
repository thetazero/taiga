//! What the player carries, and what they can make of it.

use crate::Block;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Item {
    Block(Block),
    Stick,
    Rock,
    Berries,
    Mushroom,
    Axe,
    Pick,
    Shovel,
    Spear,
    RawMeat,
    RoastMeat,
    /// To sow, or to bake.
    Grain,
    Flatbread,
}

impl Item {
    pub fn name(self) -> &'static str {
        match self {
            Item::Block(block) => block.name(),
            Item::Stick => "stick",
            Item::Rock => "rock",
            Item::Berries => "berries",
            Item::Mushroom => "mushroom",
            Item::Axe => "stone axe",
            Item::Pick => "stone pick",
            Item::Shovel => "stone shovel",
            Item::Spear => "spear",
            Item::RawMeat => "raw meat",
            Item::RoastMeat => "roast meat",
            Item::Grain => "barley grain",
            Item::Flatbread => "flatbread",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        // Items first: the mushroom that's carried is the food, not the block.
        let items = [
            Item::Stick,
            Item::Rock,
            Item::Berries,
            Item::Mushroom,
            Item::Axe,
            Item::Pick,
            Item::Shovel,
            Item::Spear,
            Item::RawMeat,
            Item::RoastMeat,
            Item::Grain,
            Item::Flatbread,
        ];
        items.into_iter().find(|i| i.name() == name).or_else(|| Block::named(name).map(Item::Block))
    }

    /// How much hunger it stills, out of 100.
    pub fn food(self) -> Option<f32> {
        match self {
            Item::Berries => Some(6.0),
            Item::Mushroom => Some(9.0),
            Item::RawMeat => Some(8.0),
            Item::RoastMeat => Some(25.0),
            Item::Flatbread => Some(15.0),
            _ => None,
        }
    }

    /// How long it burns, in seconds. Four logs last a night.
    pub fn fuel(self) -> Option<f32> {
        match self {
            Item::Block(block) if block.is_log() => Some(160.0),
            Item::Block(Block::Planks) => Some(40.0),
            Item::Stick => Some(20.0),
            _ => None,
        }
    }
}

/// How many slots are at hand, on the keys 1 to 0.
pub const HOTBAR: usize = 10;
/// How many slots there are, starting with the hotbar.
pub const SLOTS: usize = 40;

/// Slots that stay as they are until the player moves things. All of an item is in one slot, however many,
/// and none are ever zero.
#[derive(Clone, Debug)]
pub struct Inventory {
    slots: [Option<(Item, u32)>; SLOTS],
    /// Which slot of the hotbar is in hand.
    selected: usize,
}

impl Default for Inventory {
    fn default() -> Self {
        Self { slots: [None; SLOTS], selected: 0 }
    }
}

impl Inventory {
    pub fn slots(&self) -> &[Option<(Item, u32)>; SLOTS] {
        &self.slots
    }

    fn find(&self, item: Item) -> Option<usize> {
        self.slots.iter().position(|s| s.is_some_and(|s| s.0 == item))
    }

    pub fn count(&self, item: Item) -> u32 {
        self.slots.iter().flatten().find(|s| s.0 == item).map_or(0, |s| s.1)
    }

    /// To where there is some already, or else to the first empty slot. With more slots than kinds of
    /// things to carry, there is one; otherwise it'd be left behind.
    pub fn add(&mut self, item: Item, count: u32) {
        if count == 0 {
            return;
        }
        let empty = || self.slots.iter().position(Option::is_none);
        if let Some(i) = self.find(item).or_else(empty) {
            self.slots[i].get_or_insert((item, 0)).1 += count;
        }
    }

    /// Put an item in an empty slot. Returns whether that was possible.
    pub(crate) fn put(&mut self, slot: usize, item: Item, count: u32) -> bool {
        let possible = count > 0 && self.find(item).is_none() && self.slots.get(slot) == Some(&None);
        if possible {
            self.slots[slot] = Some((item, count));
        }
        possible
    }

    /// How much a hit hurts, and how far it reaches, with the best there is to hit with.
    pub fn weapon(&self) -> (f32, f32) {
        match () {
            _ if self.count(Item::Spear) > 0 => (20.0, 4.0),
            _ if self.count(Item::Axe) > 0 => (14.0, 3.0),
            _ => (5.0, 3.0),
        }
    }

    /// Returns whether there were enough; if not, nothing is taken.
    pub fn take(&mut self, item: Item, count: u32) -> bool {
        let Some(i) = self.find(item) else { return count == 0 };
        let Some(left) = self.count(item).checked_sub(count) else { return false };
        self.slots[i] = (left > 0).then_some((item, left));
        true
    }

    /// Exchange what's in two slots.
    pub fn swap(&mut self, a: usize, b: usize) {
        self.slots.swap(a, b);
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    pub fn held(&self) -> Option<Item> {
        self.slots[self.selected].map(|s| s.0)
    }

    pub fn select(&mut self, i: usize) {
        if i < HOTBAR {
            self.selected = i;
        }
    }

    pub fn scroll(&mut self, by: i32) {
        self.selected = (self.selected as i32 + by).rem_euclid(HOTBAR as i32) as usize;
    }

    pub fn can_craft(&self, recipe: &Recipe) -> bool {
        recipe.needs.iter().all(|&(item, count)| self.count(item) >= count)
    }

    pub fn craft(&mut self, recipe: &Recipe) -> bool {
        if !self.can_craft(recipe) {
            return false;
        }
        for &(item, count) in recipe.needs {
            self.take(item, count);
        }
        self.add(recipe.makes.0, recipe.makes.1);
        true
    }
}

pub struct Recipe {
    pub makes: (Item, u32),
    pub needs: &'static [(Item, u32)],
}

const PLANKS: Item = Item::Block(Block::Planks);

pub const RECIPES: &[Recipe] = &[
    Recipe { makes: (PLANKS, 4), needs: &[(Item::Block(Block::SpruceLog), 1)] },
    Recipe { makes: (PLANKS, 4), needs: &[(Item::Block(Block::BirchLog), 1)] },
    Recipe { makes: (Item::Stick, 2), needs: &[(PLANKS, 1)] },
    Recipe { makes: (Item::Axe, 1), needs: &[(Item::Stick, 2), (Item::Rock, 3)] },
    Recipe { makes: (Item::Shovel, 1), needs: &[(Item::Stick, 2), (Item::Rock, 2)] },
    Recipe { makes: (Item::Pick, 1), needs: &[(Item::Stick, 2), (Item::Rock, 4)] },
    Recipe { makes: (Item::Block(Block::Campfire), 1), needs: &[(Item::Rock, 4), (Item::Stick, 3)] },
    Recipe { makes: (Item::Block(Block::PackedSnow), 1), needs: &[(Item::Block(Block::Snow1), 8)] },
    Recipe { makes: (Item::Block(Block::Door), 1), needs: &[(PLANKS, 3)] },
    Recipe { makes: (Item::Spear, 1), needs: &[(Item::Stick, 3), (Item::Rock, 1)] },
    Recipe { makes: (Item::Block(Block::Fence), 2), needs: &[(PLANKS, 1), (Item::Stick, 2)] },
    Recipe { makes: (Item::Block(Block::Gate), 1), needs: &[(PLANKS, 2), (Item::Stick, 2)] },
];
