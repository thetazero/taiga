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
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        // Items first: the mushroom that's carried is the food, not the block.
        let mut items =
            [Item::Stick, Item::Rock, Item::Berries, Item::Mushroom, Item::Axe, Item::Pick, Item::Shovel].into_iter();
        items.find(|i| i.name() == name).or_else(|| Block::named(name).map(Item::Block))
    }

    /// How much hunger it stills, out of 100.
    pub fn food(self) -> Option<f32> {
        match self {
            Item::Berries => Some(6.0),
            Item::Mushroom => Some(9.0),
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

/// How many of each item there are, in the order they were first picked up. None are ever zero.
#[derive(Default, Clone, Debug)]
pub struct Inventory {
    stacks: Vec<(Item, u32)>,
    selected: usize,
}

impl Inventory {
    pub fn stacks(&self) -> &[(Item, u32)] {
        &self.stacks
    }

    pub fn count(&self, item: Item) -> u32 {
        self.stacks.iter().find(|s| s.0 == item).map_or(0, |s| s.1)
    }

    pub fn add(&mut self, item: Item, count: u32) {
        match self.stacks.iter_mut().find(|s| s.0 == item) {
            Some(stack) => stack.1 += count,
            None if count > 0 => self.stacks.push((item, count)),
            None => {}
        }
    }

    /// Returns whether there were enough; if not, nothing is taken.
    pub fn take(&mut self, item: Item, count: u32) -> bool {
        let Some(i) = self.stacks.iter().position(|s| s.0 == item && s.1 >= count) else { return false };
        self.stacks[i].1 -= count;
        if self.stacks[i].1 == 0 {
            self.stacks.remove(i);
            // What's in hand stays in hand.
            if i < self.selected || self.selected == self.stacks.len() {
                self.selected = self.selected.saturating_sub(1);
            }
        }
        true
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    pub fn held(&self) -> Option<Item> {
        self.stacks.get(self.selected).map(|s| s.0)
    }

    pub fn select(&mut self, i: usize) {
        if i < self.stacks.len() {
            self.selected = i;
        }
    }

    pub fn scroll(&mut self, by: i32) {
        if !self.stacks.is_empty() {
            self.selected = (self.selected as i32 + by).rem_euclid(self.stacks.len() as i32) as usize;
        }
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
];
