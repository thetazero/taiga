//! Food goes bad, faster the warmer it is, and not at all while it's frozen. Hung up it dries, and smoke preserves it. Also what
//! becomes of other things that lie somewhere: ore in a cast, wood in a pot, and grain in a mill.

use crate::charcoal::{CHARS_AT, RETORT_HOLDS};
use crate::pots::{BOILS, POT_HOLDS};
use crate::ranks::Sorts;
use crate::{Berry, Block, Cure, DAY, Item, Metal, Noodles, Vessel};
use serde::{Deserialize, Serialize};

/// At this temperature, food lasts as long as `Item::keeps`.
pub const WARM: f32 = 15.0;
/// The weight of what fits in a wooden crate: see `Block::capacity`. That of planks is 1.
pub const CRATE_HOLDS: f32 = 40.0;
/// The same of a chest.
pub const CHEST_HOLDS: f32 = 10.0;
/// How much more fits in a crate or a chest of stone, as a factor.
pub const STONE_HOLDS: f32 = 1.2;
/// The same, of an iron-bound one.
pub const IRON_BOUND_HOLDS: f32 = 1.5;
/// How much hangs on a rack.
pub const RACK_HOLDS: u32 = 10;
/// How much is taken from one at a time, and what part of it once the button is held, if that's more.
pub const HANDFUL: u32 = 5;
pub const ARMFUL: u32 = 8;
/// How much grain is put in a mill that an axle drives.
pub const MILL_HOLDS: u32 = 20;
/// How many ingots a cast makes at a time.
pub const CAST_HOLDS: u32 = 4;
/// How warm what's put in one is, in degrees.
const COLD: f32 = 0.0;
/// Seconds it takes to smoke food, in the thickest smoke.
const SMOKING: f32 = 160.0;
/// Seconds it takes to dry food. However warm it is: frozen food dries too.
const DRYING: f32 = DAY as f32 / 2.0;
/// Seconds in which the hardest rain ruins food.
const RUINING: f32 = 60.0;
/// Food that's this close to as bad, out of 1, counts as the same.
const ALIKE: f32 = 0.05;

/// How fast food goes bad at a temperature, compared to when it's `WARM`.
fn spoiling(temperature: f32) -> f32 {
    (temperature / WARM).max(0.0)
}

impl Item {
    /// How long it keeps where it's warm, in seconds, if it's food. Forever, if it never goes bad.
    pub fn keeps(self) -> Option<f32> {
        let days = match self {
            Item::Meat(_, Cure::Raw)
            | Item::Noodles(_, Noodles::Raw)
            | Item::Mushroom
            | Item::Dough
            | Item::Milk(_) => 1.0,
            // As sour as they are, they keep for long.
            Item::Berries(Berry::Lingonberry) => 6.0,
            Item::Turnip => 10.0,
            Item::Cabbage => 5.0,
            Item::RoastTurnip => 2.0,
            Item::Berries(_) | Item::RoastEgg(_) | Item::Meat(_, Cure::Roast) => 2.0,
            Item::Noodles(_, Noodles::Boiled) => 2.0,
            // A year.
            Item::Noodles(_, Noodles::Dried) => 24.0,
            Item::Egg(_) => 3.0,
            Item::Grain | Item::Flour => 6.0,
            Item::Meat(_, Cure::Smoked) | Item::SmokedMushroom => 12.0,
            Item::Meat(_, Cure::Dried) | Item::DriedMushroom | Item::DriedBerries(_) => 12.0,
            // Longer than a year.
            Item::DriedGrain | Item::Flatbread => 30.0,
            Item::Honey => f32::INFINITY,
            // Longer than a winter.
            Item::Meat(_, Cure::Salted) | Item::SaltedMushroom | Item::Sauerkraut | Item::Cheese | Item::Cone => 15.0,
            _ => return None,
        };
        Some(days * DAY as f32)
    }

    /// Whether it's food that goes bad.
    pub fn goes_bad(self) -> bool {
        self.keeps().is_some_and(f32::is_finite)
    }

    /// Whether it can be hung on a rack: food that isn't flour, dough, honey, milk or sauerkraut, and hides, which don't
    /// go bad. Crates hold anything.
    pub fn can_hang(self) -> bool {
        let is_food = self.keeps().is_some() && !self.is_loose();
        is_food || matches!(self, Item::Hide | Item::Rawhide | Item::Leather)
    }

    /// Whether it's food that's only held together by what it's in.
    pub(crate) fn is_loose(self) -> bool {
        matches!(self, Item::Flour | Item::Dough | Item::Honey | Item::Milk(_) | Item::Sauerkraut)
    }

    /// What it becomes in smoke, if that changes it.
    pub fn smoked(self) -> Option<Self> {
        match self {
            Item::Meat(meat, Cure::Raw | Cure::Salted) => Some(Item::Meat(meat, Cure::Smoked)),
            Item::Mushroom => Some(Item::SmokedMushroom),
            Item::Rawhide => Some(Item::Leather),
            _ => None,
        }
    }

    /// What it becomes when it's hung up for long enough, if that changes it.
    pub fn dried(self) -> Option<Self> {
        match self {
            Item::Meat(meat, Cure::Raw | Cure::Salted) => Some(Item::Meat(meat, Cure::Dried)),
            Item::Mushroom => Some(Item::DriedMushroom),
            Item::Berries(berry) => Some(Item::DriedBerries(berry)),
            Item::Grain => Some(Item::DriedGrain),
            Item::Hide => Some(Item::Rawhide),
            Item::Noodles(of, Noodles::Raw) => Some(Item::Noodles(of, Noodles::Dried)),
            _ => None,
        }
    }

    /// What it becomes in a fire: dough, meat, eggs and turnips are cooked, milk curdles, pots are fired, clay, stone
    /// and gravel become what's to build with, and stone bricks crack.
    pub fn roasted(self) -> Option<Self> {
        match self {
            Item::Dough => Some(Item::Flatbread),
            Item::Egg(of) => Some(Item::RoastEgg(of)),
            Item::Turnip => Some(Item::RoastTurnip),
            Item::Milk(_) => Some(Item::Cheese),
            Item::UnfiredPot => Some(Vessel::Pot.empty()),
            Item::Block(Block::Clay) => Some(Item::Block(Block::ClayBricks)),
            Item::Block(stone) if stone.is_stone() => Some(Item::Block(Block::StoneBricks)),
            Item::Block(Block::StoneBricks) => Some(Item::Block(Block::CrackedStoneBricks)),
            Item::Block(Block::Gravel) => Some(Item::Block(Block::Glass)),
            // Drying or smoking it is final: it already feeds more than roast.
            Item::Meat(meat, Cure::Raw | Cure::Salted) => Some(Item::Meat(meat, Cure::Roast)),
            _ => None,
        }
    }

    /// How many of that one of it becomes: milk makes as much cheese as there are potfuls of it.
    pub fn roasts_into(self) -> u32 {
        if let Item::Milk(vessel) = self { vessel.potfuls() } else { 1 }
    }

    /// Whether it can be ground.
    pub fn is_grain(self) -> bool {
        matches!(self, Item::Grain | Item::DriedGrain)
    }

    /// What it becomes when it's salted, if it can be. It's crafted: see `RECIPES`.
    pub fn salted(self) -> Option<Self> {
        match self {
            Item::Meat(meat, Cure::Raw) => Some(Item::Meat(meat, Cure::Salted)),
            Item::Mushroom => Some(Item::SaltedMushroom),
            Item::Cabbage => Some(Item::Sauerkraut),
            _ => None,
        }
    }

    /// Whether it can be put in a block, or in a crate on a sled or in a boat, if that's none. `is_driven` is whether an axle
    /// drives that.
    pub fn goes_in(self, block: Option<Block>, is_driven: bool) -> bool {
        match block {
            Some(Block::Rack) => self.can_hang(),
            Some(Block::Cast) => self.melts_into().is_some() || self == Item::Charcoal,
            Some(Block::Retort) => self.chars_into().is_some(),
            Some(Block::Mill) => self.is_grain() && is_driven,
            Some(Block::PotOfWater) => self.is_boilable(),
            _ => true,
        }
    }
}

/// Some food that's about as old.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Batch {
    /// 0 is fresh, and 1 has gone bad.
    pub rot: f32,
    pub count: u32,
}

impl Batch {
    /// Whether it's about as old as another. Bad food stays bad, and good food good.
    pub fn is_like(self, other: Batch) -> bool {
        (self.rot - other.rot).abs() < ALIKE && (self.rot < 1.0) == (other.rot < 1.0)
    }

    pub fn merge(&mut self, other: Batch) {
        let count = self.count + other.count;
        self.rot = (self.rot * self.count as f32 + other.rot * other.count as f32) / count as f32;
        self.count = count;
    }

    /// Let it lie for a while.
    pub fn spoil(&mut self, item: Item, temperature: f32, dt: f32) {
        if let Some(keeps) = item.keeps() {
            // In older worlds, honey went bad.
            let rot = if item.goes_bad() { self.rot } else { 0.0 };
            self.rot = (rot + spoiling(temperature) * dt / keeps).min(1.0);
        }
    }
}

/// All of a kind of food in one place, the oldest first.
#[derive(Clone, PartialEq, Default, Debug, Serialize, Deserialize)]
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

    pub fn add(&mut self, new: Batch) {
        if new.count == 0 {
            return;
        }
        if let Some(old) = self.0.iter_mut().find(|b| b.is_like(new)) {
            old.merge(new);
        } else {
            self.0.push(new);
        }
        self.0.sort_by_rank(|a| std::cmp::Reverse(a.rot));
    }

    /// Take as many as that, or all there are, the oldest first.
    pub fn take(&mut self, mut count: u32) -> Vec<Batch> {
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
    pub fn make_old(&mut self, old: Batch) -> bool {
        let fresh = self.0.iter_mut().find(|b| b.rot == 0.0 && b.count >= old.count);
        let Some(fresh) = fresh else { return false };
        fresh.count -= old.count;
        self.0.push(old);
        self.0.retain(|b| b.count > 0);
        self.0.sort_by_rank(|a| std::cmp::Reverse(a.rot));
        true
    }

    /// Let it lie for a while.
    pub fn spoil(&mut self, item: Item, temperature: f32, dt: f32) {
        for batch in &mut self.0 {
            batch.spoil(item, temperature, dt);
        }
    }

    /// Let it be rained on for a while, this hard.
    fn rain_on(&mut self, rain: f32, dt: f32) {
        for batch in &mut self.0 {
            batch.rot = (batch.rot + rain * dt / RUINING).min(1.0);
        }
    }
}

/// What's in a crate, a cast, a pot or a mill, or on a rack: one kind of thing, but for charcoal.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Stored {
    pub item: Item,
    pub pile: Pile,
    /// How warm the room it's in was when last seen, if it was one with the player or a fire in it.
    pub room: Option<f32>,
    /// How far along smoking it is, 0 to 1.
    pub smoked: f32,
    /// How far along drying it is, 0 to 1.
    pub dried: f32,
    /// How far along grinding it is, 0 to 1, if it's in a mill.
    pub ground: f32,
    /// How it hung when last seen, if it's on a rack.
    pub hung: Option<Hung>,
    /// How warm it is itself, if it's in a cast, a retort or a pot.
    pub temperature: f32,
    /// Whether it's molten from ore and hasn't cooled since. It has to before it can be melted again, into something else.
    pub from_ore: bool,
    /// How many of the ingots in a cast became that in it, rather than being put there.
    pub smelted: u32,
    /// How much charcoal is in a cast with it.
    pub charcoal: u32,
    /// How often those that have been used were, the most used first, if they're tools. Of torches, only one has been.
    pub worn: Vec<u32>,
}

/// How high in its cell what hangs on a rack gets, and what's in a pot, a cast, a crate or a chest lies.
pub const HANGS: f32 = 0.5;
pub const LIES: f32 = 0.25;

/// How high water in the cell of what holds things has to be to get to those. On tables and shelves it's by the slot.
pub fn floods_from(holder: Block) -> f32 {
    if holder.in_spruce() == Block::Rack { HANGS } else { LIES }
}

/// What it's like where something is stored.
#[derive(Clone, Copy, Debug)]
pub struct Around {
    /// What it's in or on, if that's loaded.
    pub block: Option<Block>,
    pub temperature: f32,
    /// How thick the smoke is there, and how hard it rains outdoors.
    pub smoke: f32,
    pub rain: f32,
    /// Whether nothing is over it.
    pub open: bool,
    /// Whether it's under water.
    pub flooded: bool,
    /// How warm the water is, if it's in a pot of that.
    pub water: Option<f32>,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Hung {
    UnderRoof,
    InTheOpen,
}

impl Stored {
    pub fn new(item: Item) -> Self {
        Self {
            item,
            pile: Pile::default(),
            room: None,
            smoked: 0.0,
            dried: 0.0,
            ground: 0.0,
            hung: None,
            temperature: COLD,
            from_ore: false,
            smelted: 0,
            charcoal: 0,
            worn: Vec::new(),
        }
    }

    /// What's added hasn't been drying, ground, in the smoke or in the heat yet.
    pub fn add(&mut self, batch: Batch) {
        let before = self.pile.count() as f32;
        let share = before / (before + batch.count as f32);
        self.smoked *= share;
        self.dried *= share;
        self.ground *= share;
        self.temperature = COLD + (self.temperature - COLD) * share;
        self.pile.add(batch);
    }

    pub fn weight(&self) -> f32 {
        self.pile.count() as f32 * self.item.weight() + self.charcoal as f32 * Item::Charcoal.weight()
    }

    /// Add the wear of a tool, or of torches, that were just added. As when torches are carried, if theirs adds up to a
    /// whole one, that's one less.
    pub fn add_wear(&mut self, uses: u32) {
        let Some(durability) = self.item.durability() else { return };
        let mut worn = uses;
        if !self.item.is_single() {
            worn += self.take_wear();
            if worn >= durability {
                worn -= durability;
                self.pile.take(1);
            }
        }
        if worn > 0 {
            self.worn.push(worn);
            self.worn.sort_by(|a, b| b.cmp(a));
        }
    }

    /// Forget how often the most used one has been, because it's taken out. Returns it.
    pub fn take_wear(&mut self) -> u32 {
        if self.worn.is_empty() { 0 } else { self.worn.remove(0) }
    }

    /// How worn they are, as if that were going bad, if any are.
    pub fn wear(&self) -> Pile {
        let mut pile = Pile::default();
        let Some(durability) = self.item.durability().filter(|_| !self.worn.is_empty()) else { return pile };
        for &uses in &self.worn {
            pile.add(Batch { rot: uses as f32 / durability as f32, count: 1 });
        }
        if self.item.is_single() {
            pile.add(Batch { rot: 0.0, count: self.pile.count().saturating_sub(self.worn.len() as u32) });
        }
        pile
    }

    /// How many more fit in a block, or in a crate on a sled or in a boat, if that's none.
    pub fn room(&self, block: Option<Block>) -> u32 {
        let most = match block {
            Some(Block::Rack) => RACK_HOLDS,
            Some(Block::Cast) => CAST_HOLDS,
            Some(Block::Retort) => RETORT_HOLDS,
            Some(Block::Mill) => MILL_HOLDS,
            Some(Block::PotOfWater) => POT_HOLDS,
            _ => {
                let holds = block.map_or(CRATE_HOLDS, Block::capacity);
                // Not one less for rounding.
                return (((holds - self.weight()) / self.item.weight() + 0.01).max(0.0)) as u32;
            }
        };
        most.saturating_sub(self.pile.count())
    }

    /// Leave it in smoke this thick for a while. It's no fresher for it.
    fn smoke(&mut self, thickness: f32, dt: f32) {
        let Some(smoked) = self.item.smoked() else { return };
        self.smoked += thickness * dt / SMOKING;
        if self.smoked >= 1.0 {
            (self.item, self.smoked, self.dried) = (smoked, 0.0, 0.0);
        }
    }

    /// Leave it hanging for a while. It's no fresher for it.
    fn dry(&mut self, dt: f32) {
        let Some(dried) = self.item.dried() else { return };
        self.dried += dt / DRYING;
        if self.dried >= 1.0 {
            (self.item, self.smoked, self.dried) = (dried, 0.0, 0.0);
        }
    }

    /// Grind as much as this many pieces of it. Returns whether there was grain to grind.
    pub fn grind(&mut self, pieces: f32) -> bool {
        if !self.item.is_grain() {
            return false;
        }
        self.ground += pieces / self.pile.count() as f32;
        if self.ground >= 1.0 {
            (self.item, self.ground) = (Item::Flour, 0.0);
        }
        true
    }

    /// What it's becoming in a mill, and how far along that is, 0 to 1.
    pub fn grinding(&self) -> Option<(Item, f32)> {
        self.item.is_grain().then_some((Item::Flour, self.ground))
    }

    /// Leave it in a crate, a cast or a retort, or on a rack, for a while.
    pub fn leave(&mut self, around: Around, dt: f32) {
        self.pile.spoil(self.item, around.temperature, dt);
        if around.block == Some(Block::Rack) && !around.flooded {
            self.smoke(around.smoke, dt);
        }
        if let Some(water) = around.water {
            self.boil(water);
        }
        if let Some(block) = around.block {
            if block.heats_through() {
                self.heat(block, around.temperature);
            }
            // A fire keeps what hangs in its smoke as dry as a roof does.
            let hung = if around.open && around.smoke == 0.0 { Hung::InTheOpen } else { Hung::UnderRoof };
            self.hung = (block == Block::Rack && !around.flooded).then_some(hung);
        }
        match self.hung {
            Some(Hung::InTheOpen) if around.rain > 0.0 => {
                // Hides only stay wet.
                if self.item.keeps().is_some() {
                    self.pile.rain_on(around.rain, dt);
                }
            }
            Some(_) => self.dry(dt),
            None => {}
        }
    }

    /// Leave it in water that's this warm. It's no fresher for it.
    fn boil(&mut self, water: f32) {
        self.temperature = water;
        if let Some(boiled) = self.item.boiled().filter(|_| water >= BOILS) {
            self.item = boiled;
        }
    }

    /// Leave it in a cast or a retort that's this hot.
    fn heat(&mut self, block: Block, temperature: f32) {
        self.temperature = temperature;
        self.from_ore &= self.molten().is_some();
        let Some((becomes, _)) = self.heating(block).filter(|(_, along)| *along >= 1.0) else { return };
        if let Some(each) = self.item.chars_into() {
            let mut charcoal = Pile::default();
            charcoal.add(Batch { rot: 0.0, count: self.pile.count() * each });
            self.pile = charcoal;
        } else if self.needs_charcoal() {
            self.charcoal -= self.pile.count();
        }
        self.from_ore = !matches!(self.item, Item::Ingot(_));
        self.item = becomes;
        self.smelted = if matches!(becomes, Item::Ingot(_)) { self.pile.count() } else { 0 };
    }

    /// The metal that it is, if it's molten. Once that has cooled, it's ingots.
    pub fn molten(&self) -> Option<Metal> {
        let Item::Ingot(metal) = self.item else { return None };
        metal.melts_at().is_some_and(|t| self.temperature >= t).then_some(metal)
    }

    /// What it's becoming in a cast, a retort or a pot of water, and how close to hot enough it is, 0 to 1. It's nothing while there isn't
    /// enough charcoal with it, or until it has cooled from being ore.
    pub fn heating(&self, block: Block) -> Option<(Item, f32)> {
        let (becomes, at) = match block {
            Block::Cast if !self.from_ore && self.has_charcoal().is_none_or(|has| has >= 1.0) => {
                let metal = self.item.melts_into()?;
                (Item::Ingot(metal), metal.melts_at()?)
            }
            Block::PotOfWater => (self.item.boiled()?, BOILS),
            Block::Retort => (Item::Charcoal, self.item.chars_into().map(|_| CHARS_AT)?),
            _ => return None,
        };
        Some((becomes, (self.temperature / at).clamp(0.0, 1.0)))
    }

    pub fn needs_charcoal(&self) -> bool {
        self.item.melts_into().is_some_and(Metal::needs_charcoal)
    }

    /// How much of the charcoal that it needs to melt is there, 0 to 1, if it needs any.
    pub fn has_charcoal(&self) -> Option<f32> {
        self.needs_charcoal().then(|| (self.charcoal as f32 / self.pile.count() as f32).min(1.0))
    }

    /// What it's becoming, and how far along that is, 0 to 1.
    pub fn becoming(&self) -> Option<(Item, f32)> {
        let smoked = self.item.smoked().map(|item| (item, self.smoked));
        let dried = self.item.dried().map(|item| (item, self.dried));
        smoked.into_iter().chain(dried).max_by(|a, b| a.1.total_cmp(&b.1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Meat, Piece};

    /// On a rack under a roof, where it freezes.
    const HUNG: Around = Around {
        block: Some(Block::Rack),
        temperature: -5.0,
        smoke: 0.0,
        rain: 0.0,
        open: false,
        flooded: false,
        water: None,
    };
    const CRATE: Around = Around { block: Some(Block::Crate), ..HUNG };
    const RAW: Item = Item::Meat(Meat::Game(Piece::Medium), Cure::Raw);

    #[test]
    fn grain_in_a_mill_is_flour_once_all_of_it_is_ground() {
        let mut stored = Stored::new(Item::Grain);
        assert!(stored.pile.count() == 0);
        stored.add(Batch { rot: 0.2, count: 4 });
        assert!(stored.grind(2.0));
        assert_eq!(stored.grinding(), Some((Item::Flour, 0.5)));
        // More of it takes longer.
        stored.add(Batch { rot: 0.2, count: 4 });
        assert_eq!(stored.grinding(), Some((Item::Flour, 0.25)));
        assert!(stored.grind(6.0));
        assert_eq!((stored.item, stored.pile.count(), stored.pile.rot()), (Item::Flour, 8, 0.2));
        assert!(!stored.grind(1.0));
        assert_eq!(stored.grinding(), None);
    }

    /// Five of something, left somewhere for this long, second by second.
    fn left(item: Item, around: Around, seconds: f32) -> Stored {
        let mut stored = Stored::new(item);
        stored.add(Batch { rot: 0.0, count: 5 });
        (0..seconds as u32).for_each(|_| stored.leave(around, 1.0));
        stored
    }

    /// All that dries when it's hung up, but only one kind of berries.
    fn hangs() -> impl Iterator<Item = Item> {
        let others = [Item::Mushroom, Item::Berries(Berry::Blueberry), Item::Grain, Item::Hide];
        Meat::ALL.map(|meat| Item::Meat(meat, Cure::Raw)).into_iter().chain(others)
    }

    #[test]
    fn what_hangs_under_a_roof_dries_in_any_weather() {
        for item in hangs() {
            let dried = item.dried().expect("it dries");
            for rain in [0.0, 1.0] {
                let around = Around { rain, ..HUNG };
                let half = left(item, around, DRYING * 0.5);
                assert!(half.item == item && (half.dried - 0.5).abs() < 0.01, "{half:?}");
                let done = left(item, around, DRYING + 2.0);
                assert_eq!((done.item, done.dried, done.pile.rotten()), (dried, 0.0, 0));
            }
            assert!(item.keeps().is_none() || dried.keeps() > item.keeps().map(|k| k * 1.9), "{item:?}");
        }
    }

    #[test]
    fn rain_ruins_food_in_the_open_and_keeps_hides_wet() {
        let rain = Around { rain: 1.0, open: true, ..HUNG };
        let grain = left(Item::Grain, rain, RUINING + 2.0);
        assert_eq!((grain.pile.rotten(), grain.dried), (5, 0.0));
        let dry = left(Item::Grain, Around { rain: 0.0, ..rain }, DRYING * 0.5);
        assert!(dry.pile.rotten() == 0 && dry.dried > 0.3, "{dry:?}");
        let hide = left(Item::Hide, rain, DRYING + 2.0);
        assert_eq!((hide.item, hide.dried, hide.pile.rotten()), (Item::Hide, 0.0, 0));
        assert_eq!(left(Item::Hide, Around { rain: 0.0, ..rain }, DRYING + 2.0).item, Item::Rawhide);
    }

    #[test]
    fn a_fire_keeps_what_hangs_in_its_smoke_dry_in_the_rain() {
        let around = Around { rain: 1.0, open: true, smoke: 0.5, ..HUNG };
        assert_eq!(left(Item::Hide, around, DRYING + 2.0).item, Item::Rawhide);
        let grain = left(Item::Grain, around, RUINING + 2.0);
        assert!(grain.pile.rotten() == 0 && grain.dried > 0.0);
        // Also once nobody's near.
        let mut away = grain;
        away.leave(Around { block: None, smoke: 0.0, ..around }, RUINING + 2.0);
        assert_eq!(away.pile.rotten(), 0);
    }

    #[test]
    fn smoke_preserves_what_is_on_a_rack() {
        let smoky = |around| Around { smoke: 1.0, ..around };
        for meat in Meat::ALL {
            let smoked = left(Item::Meat(meat, Cure::Raw), smoky(HUNG), SMOKING + 2.0);
            assert_eq!(smoked.item, Item::Meat(meat, Cure::Smoked));
        }
        assert_eq!(left(Item::Rawhide, smoky(HUNG), SMOKING + 2.0).item, Item::Leather);
        let thin = left(RAW, Around { smoke: 0.5, ..HUNG }, SMOKING);
        assert!(thin.item == RAW && (thin.smoked - 0.5).abs() < 0.01, "{thin:?}");
        let stored = left(RAW, smoky(CRATE), SMOKING * 2.0);
        assert_eq!((stored.item, stored.smoked, stored.dried), (RAW, 0.0, 0.0), "it's in a crate");
    }

    #[test]
    fn only_water_that_gets_to_it_makes_what_is_stored_as_cold() {
        assert!(floods_from(Block::Pot) > 0.1 && floods_from(Block::Rack) > floods_from(Block::Pot));
    }

    #[test]
    fn what_is_in_a_pot_cooks_once_the_water_boils() {
        let pot = |water| Around { block: Some(Block::PotOfWater), water: Some(water), ..HUNG };
        let warm = left(RAW, pot(BOILS / 2.0), 100.0);
        let roast = Item::Meat(Meat::Game(Piece::Medium), Cure::Roast);
        assert_eq!((warm.item, warm.heating(Block::PotOfWater)), (RAW, Some((roast, 0.5))));
        assert_eq!(left(RAW, pot(BOILS), 1.0).item, roast);
        let dried = Item::Meat(Meat::Game(Piece::Medium), Cure::Dried);
        assert_eq!(left(dried, pot(BOILS), 100.0).item, dried);
    }

    #[test]
    fn nothing_dries_or_smokes_under_water() {
        let under = Around { smoke: 1.0, flooded: true, ..HUNG };
        let stored = left(RAW, under, DRYING + 2.0);
        assert_eq!((stored.item, stored.smoked, stored.dried), (RAW, 0.0, 0.0));
    }

    #[test]
    fn more_of_it_sets_it_back() {
        let mut stored = left(RAW, Around { smoke: 1.0, ..HUNG }, SMOKING * 0.5);
        let (smoked, dried) = (stored.smoked, stored.dried);
        stored.add(Batch { rot: 0.0, count: 15 });
        assert!((stored.smoked - smoked / 4.0).abs() < 0.001 && (stored.dried - dried / 4.0).abs() < 0.001);
    }

    #[test]
    fn what_hung_when_last_seen_dries_on() {
        let mut stored = left(RAW, HUNG, 1.0);
        stored.leave(Around { block: None, ..HUNG }, DRYING);
        assert_eq!(stored.item, Item::Meat(Meat::Game(Piece::Medium), Cure::Dried));
    }

    /// Four pieces of something, heated at this temperature until they're as hot.
    fn heated(item: Item, charcoal: u32, block: Block, temperature: f32) -> Stored {
        let mut stored = Stored { charcoal, ..Stored::new(item) };
        stored.add(Batch { rot: 0.0, count: 4 });
        let around = Around { block: Some(block), temperature, ..HUNG };
        (0..200).for_each(|_| stored.leave(around, 1.0));
        stored
    }

    #[test]
    fn iron_melts_only_with_enough_charcoal_and_hotter_than_copper() {
        let iron = Item::Block(Block::IronOre);
        let made = |item, charcoal, temperature| {
            let stored = heated(item, charcoal, Block::Cast, temperature);
            (stored.item, stored.charcoal)
        };
        assert_eq!(made(iron, 4, 1200.0), (Item::Ingot(Metal::Iron), 0));
        assert_eq!(made(Item::Nugget(Metal::Iron), 5, 1200.0), (Item::Ingot(Metal::Iron), 1));
        assert_eq!(made(iron, 3, 1200.0), (iron, 3));
        assert_eq!(made(iron, 4, 1100.0), (iron, 4));
        assert_eq!(made(Item::Block(Block::CopperOre), 0, 1100.0), (Item::Ingot(Metal::Copper), 0));
    }

    #[test]
    fn iron_ingots_become_steel_once_they_cooled_and_melt_again() {
        let iron = Item::Ingot(Metal::Iron);
        let steel = Item::Ingot(Metal::Steel);
        assert_eq!(heated(iron, 0, Block::Cast, 1650.0).item, steel);
        let melted = heated(iron, 0, Block::Cast, 1550.0);
        assert_eq!((melted.item, melted.molten()), (iron, Some(Metal::Iron)));

        let mut stored = heated(Item::Block(Block::IronOre), 4, Block::Cast, 1650.0);
        let mut leave = |temperature| {
            let around = Around { block: Some(Block::Cast), temperature, ..HUNG };
            (0..200).for_each(|_| stored.leave(around, 1.0));
            stored.item
        };
        assert_eq!([leave(1650.0), leave(1000.0), leave(1650.0)], [iron, iron, steel]);
    }

    #[test]
    fn wood_chars_only_in_a_retort_that_is_hot() {
        let made = |block, holder, temperature| {
            let stored = heated(Item::Block(block), 0, holder, temperature);
            (stored.item, stored.pile.count())
        };
        assert_eq!(made(Block::BirchLog, Block::Retort, 500.0), (Item::Charcoal, 8));
        assert_eq!(made(Block::ThinPineLog, Block::Retort, 500.0), (Item::Charcoal, 4));
        let log = (Item::Block(Block::BirchLog), 4);
        assert_eq!(made(Block::BirchLog, Block::Retort, 300.0), log);
        assert_eq!(made(Block::BirchLog, Block::Crate, 500.0), log);
    }

    #[test]
    fn only_what_melts_goes_in_a_cast() {
        let goes_in = |item: Item| item.goes_in(Some(Block::Cast), false);
        let [ingot, nugget] = [Item::Ingot(Metal::Copper), Item::Nugget(Metal::Copper)];
        assert!(goes_in(nugget) && goes_in(Item::Charcoal), "it melts with charcoal");
        for item in [Item::Rock, ingot, Item::Nugget(Metal::Titanium), Item::Block(Block::SpruceLog)] {
            assert!(!goes_in(item), "{item:?}");
        }
    }

    #[test]
    fn salted_meat_is_made_into_the_same_as_raw_and_ages_less_meanwhile() {
        for meat in Meat::ALL {
            let [raw, salted] = [Cure::Raw, Cure::Salted].map(|cure| Item::Meat(meat, cure));
            assert_eq!([salted.roasted(), salted.dried(), salted.smoked()], [raw.roasted(), raw.dried(), raw.smoked()]);
        }
        let salted = RAW.salted().expect("it can be");
        let around = Around { temperature: WARM, ..HUNG };
        let [raw, salted] = [RAW, salted].map(|item| left(item, around, DRYING + 2.0));
        assert_eq!(raw.item, salted.item);
        assert!(raw.pile.rot() > 0.4 && salted.pile.rot() < 0.1, "{raw:?} {salted:?}");
    }

    #[test]
    fn any_meat_can_be_salted() {
        for meat in Meat::ALL {
            assert_eq!(Item::Meat(meat, Cure::Raw).salted(), Some(Item::Meat(meat, Cure::Salted)));
        }
    }

    #[test]
    fn food_keeps_in_the_cold_and_rots_where_its_warm() {
        let rotten = |temperature: f32| left(RAW, Around { temperature, ..CRATE }, DAY as f32 + 2.0).pile.rotten();
        assert_eq!((rotten(-5.0), rotten(WARM)), (0, 5));
    }

    #[test]
    fn honey_never_goes_bad() {
        // It had been going bad in older worlds.
        for rot in [0.0, 0.5, 1.0] {
            let mut honey = Batch { rot, count: 1 };
            honey.spoil(Item::Honey, 30.0, 1000.0 * DAY as f32);
            assert_eq!(honey.rot, 0.0);
        }
    }
}
