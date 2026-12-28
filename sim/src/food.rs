//! Food goes bad, faster the warmer it is, and not at all while it's frozen. Crates are for leaving it
//! somewhere cold, and racks for hanging it up to dry, or in smoke, which preserve it.
//! Hides hang there too.

use crate::boats::BoatPart;
use crate::charcoal::{CHARS_AT, POT_HOLDS};
use crate::fires::Fire;
use crate::milk::Vessel;
use crate::ranks::Sorts;
use crate::sleds::SledPart;
use crate::torus::off;
use crate::{Berry, Block, Cure, DAY, Heat, Inventory, Item, Metal, Point, Sim, Weather, World};
use glam::{IVec3, Vec3};
use serde::{Deserialize, Serialize};

/// At this temperature, food lasts as long as `Item::keeps`.
const WARM: f32 = 15.0;
/// The weight of what fits in a wooden crate: see `Block::capacity`. That of planks is 1.
pub const CRATE_HOLDS: f32 = 40.0;
/// How much more fits in a crate or a chest of stone, as a factor.
pub(crate) const STONE_HOLDS: f32 = 1.2;
/// How much hangs on a rack.
pub const RACK_HOLDS: u32 = 10;
/// How much is taken from one at a time, and what part of it once the button is held, if that's more.
pub const HANDFUL: u32 = 5;
pub(crate) const ARMFUL: u32 = 8;
/// How much grain is put in a mill that an axle drives.
pub const MILL_HOLDS: u32 = 20;
/// How many ingots a cast makes at a time.
pub const CAST_HOLDS: u32 = 4;
/// How warm what's put in one is, in degrees, and about how many seconds it takes to get as warm as the air.
const COLD: f32 = 0.0;
const WARMS: f32 = 10.0;
/// Seconds it takes to smoke food, in the thickest smoke.
const SMOKING: f32 = 160.0;
/// Seconds it takes to dry food. However warm it is: frozen food dries too.
const DRYING: f32 = DAY as f32 / 2.0;
/// Seconds in which the hardest rain ruins food.
const RUINING: f32 = 60.0;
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
            Item::Meat(_, Cure::Raw) | Item::Mushroom | Item::Dough | Item::Milk(_) => 1.0,
            // As sour as they are, they keep for long.
            Item::Berries(Berry::Lingonberry) => 6.0,
            Item::Turnip => 10.0,
            Item::Cabbage => 5.0,
            Item::RoastTurnip => 2.0,
            Item::Berries(_) | Item::RoastEgg | Item::RoastDragonEgg | Item::Meat(_, Cure::Roast) => 2.0,
            Item::Egg | Item::DragonEgg => 3.0,
            Item::Grain | Item::Flour => 6.0,
            Item::Meat(_, Cure::Smoked) | Item::SmokedMushroom => 12.0,
            Item::Meat(_, Cure::Dried) | Item::DriedMushroom | Item::DriedBerries(_) => 12.0,
            // Longer than a year.
            Item::DriedGrain | Item::Flatbread | Item::Honey => 30.0,
            // Longer than a winter.
            Item::Meat(_, Cure::Salted) | Item::SaltedMushroom | Item::Sauerkraut | Item::Cheese | Item::Cone => 15.0,
            _ => return None,
        };
        Some(days * DAY as f32)
    }

    /// Whether it can be hung on a rack: food that isn't flour, dough, honey, milk or sauerkraut, and hides, which don't
    /// go bad. Crates hold anything.
    pub fn can_hang(self) -> bool {
        let is_loose = matches!(self, Item::Flour | Item::Dough | Item::Honey | Item::Milk(_) | Item::Sauerkraut);
        let is_food = self.keeps().is_some() && !is_loose;
        is_food || matches!(self, Item::Hide | Item::Rawhide | Item::Leather)
    }

    /// What it becomes in smoke, if that changes it.
    pub fn smoked(self) -> Option<Self> {
        match self {
            Item::Meat(meat, Cure::Raw) => Some(Item::Meat(meat, Cure::Smoked)),
            Item::Mushroom => Some(Item::SmokedMushroom),
            Item::Rawhide => Some(Item::Leather),
            _ => None,
        }
    }

    /// What it becomes when it's hung up for long enough, if that changes it.
    pub fn dried(self) -> Option<Self> {
        match self {
            Item::Meat(meat, Cure::Raw) => Some(Item::Meat(meat, Cure::Dried)),
            Item::Mushroom => Some(Item::DriedMushroom),
            Item::Berries(berry) => Some(Item::DriedBerries(berry)),
            Item::Grain => Some(Item::DriedGrain),
            Item::Hide => Some(Item::Rawhide),
            _ => None,
        }
    }

    /// What it becomes in a fire: dough, meat, eggs and turnips are cooked, milk curdles, pots are fired, and clay, stone
    /// and gravel become what's to build with.
    pub(crate) fn roasted(self) -> Option<Self> {
        match self {
            Item::Dough => Some(Item::Flatbread),
            Item::Egg => Some(Item::RoastEgg),
            Item::DragonEgg => Some(Item::RoastDragonEgg),
            Item::Turnip => Some(Item::RoastTurnip),
            Item::Milk(_) => Some(Item::Cheese),
            Item::UnfiredPot => Some(Vessel::Pot.empty()),
            Item::Block(Block::Clay) => Some(Item::Block(Block::ClayBricks)),
            Item::Block(stone) if stone.is_stone() => Some(Item::Block(Block::StoneBricks)),
            Item::Block(Block::Gravel) => Some(Item::Block(Block::Glass)),
            Item::Meat(_, Cure::Roast) => None,
            Item::Meat(meat, _) => Some(Item::Meat(meat, Cure::Roast)),
            _ => None,
        }
    }

    /// How many of that one of it becomes: milk makes as much cheese as there are potfuls of it.
    pub(crate) fn roasts_into(self) -> u32 {
        if let Item::Milk(vessel) = self { vessel.potfuls() } else { 1 }
    }

    /// Whether it can be ground.
    pub fn is_grain(self) -> bool {
        matches!(self, Item::Grain | Item::DriedGrain)
    }

    /// What it becomes when it's salted, if it can be.
    pub(crate) fn salted(self) -> Option<Self> {
        match self {
            Item::Meat(meat, Cure::Raw) => Some(Item::Meat(meat, Cure::Salted)),
            Item::Mushroom => Some(Item::SaltedMushroom),
            Item::Cabbage => Some(Item::Sauerkraut),
            _ => None,
        }
    }

    /// Whether it can be put in a block, or in a crate on a sled or in a boat, if that's none. `is_driven` is whether an axle
    /// drives that.
    fn goes_in(self, block: Option<Block>, is_driven: bool) -> bool {
        match block {
            Some(Block::Rack) => self.can_hang(),
            Some(Block::Cast) => self.melts_into().is_some() || self == Item::Charcoal,
            Some(Block::Pot) => self.chars_into().is_some(),
            Some(Block::Mill) => self.is_grain() && is_driven,
            _ => true,
        }
    }
}

impl Inventory {
    /// Turn one of an item into what it becomes in a fire.
    pub(crate) fn roast(&mut self, item: Item, roast: Item) {
        if self.take(item, 1) {
            self.add(roast, item.roasts_into());
            if let Some(empty) = item.emptied() {
                self.add(empty, 1);
            }
        }
    }

    /// Salt a piece of the food that's carried: the first kind that can be, and the oldest of it.
    /// What has already gone bad of it stays. Returns whether there was any.
    pub(crate) fn salt_food(&mut self) -> bool {
        let mut carried = self.slots().iter().flatten();
        let Some((item, salted)) = carried.find_map(|&(item, _)| Some((item, item.salted()?))) else { return false };
        if !self.has_room_for(salted) || !self.take(Item::Salt, 1) {
            return false;
        }
        for batch in self.take_food(item, 1) {
            self.add_food(salted, batch);
        }
        true
    }

    /// Put what's in hand with what's `stored` in a block, or in a crate if that's none: of tools, only that one. Returns
    /// whether it's for that, even if it's full. In a cast, charcoal goes with ore that needs it, whichever is there first.
    fn store(&mut self, stored: &mut Option<Stored>, block: Option<Block>, is_driven: bool) -> bool {
        let Some(held) = self.held() else { return false };
        // It goes out.
        let item = held.put_out();
        let is_cast = block == Some(Block::Cast);
        if let Some(ore) = stored.as_mut().filter(|s| is_cast && item == Item::Charcoal && s.needs_charcoal()) {
            let count = self.count(item).min(CAST_HOLDS.saturating_sub(ore.charcoal));
            if self.take(item, count) {
                ore.charcoal += count;
            }
            return true;
        }
        let joins = |s: &Stored| {
            let on_charcoal = is_cast && s.item == Item::Charcoal;
            s.item == item || (on_charcoal && item.melts_into().is_some_and(Metal::needs_charcoal))
        };
        if !item.goes_in(block, is_driven) || !stored.as_ref().is_none_or(joins) {
            return false;
        }
        let mut all = match stored.take() {
            Some(stored) if stored.item == item => stored,
            Some(charcoal) => Stored { charcoal: charcoal.pile.count(), room: charcoal.room, ..Stored::new(item) },
            None => Stored::new(item),
        };
        if let Some((_, batches, worn)) = self.take_from(self.selected(), all.room(block)) {
            for batch in batches {
                all.add(batch);
            }
            all.add_wear(worn);
        }
        *stored = Some(all);
        true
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
        self.0.sort_by_rank(|a| std::cmp::Reverse(a.rot));
        true
    }

    /// Let it lie for a while.
    pub(crate) fn spoil(&mut self, item: Item, temperature: f32, dt: f32) {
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
    pub(crate) hung: Option<Hung>,
    /// How warm it is itself, if it's in a cast or a pot.
    pub(crate) temperature: f32,
    /// Whether it's molten from ore and hasn't cooled since. It has to before it can be melted again, into something else.
    pub(crate) from_ore: bool,
    /// How much charcoal is in a cast with it.
    pub charcoal: u32,
    /// How often those that have been used were, the most used first, if they're tools. Of torches, only one has been.
    pub worn: Vec<u32>,
}

/// What things are stored in.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub(crate) enum Holder {
    /// A crate, a rack, a cast, a pot or a mill.
    Block(IVec3),
    /// Which crate on which sled.
    Sled(usize, usize),
    /// Which boat, which section of it, and which crate there.
    Boat(usize, usize, usize),
}

/// How high in its cell what hangs on a rack gets, and what's in a pot, a cast, a crate or a chest lies.
const HANGS: f32 = 0.5;
const LIES: f32 = 0.25;

/// How high water in the cell of what holds things has to be to get to those. On tables and shelves it's by the slot.
fn floods_from(holder: Block) -> f32 {
    if holder.in_spruce() == Block::Rack { HANGS } else { LIES }
}

/// What it's like where something is stored.
#[derive(Clone, Copy, Debug)]
struct Around {
    /// What it's in or on, if that's loaded.
    block: Option<Block>,
    temperature: f32,
    /// How thick the smoke is there, and how hard it rains outdoors.
    smoke: f32,
    rain: f32,
    /// Whether nothing is over it.
    open: bool,
    /// Whether it's under water.
    flooded: bool,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub(crate) enum Hung {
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
            charcoal: 0,
            worn: Vec::new(),
        }
    }

    /// What's added hasn't been drying, ground, in the smoke or in the heat yet.
    fn add(&mut self, batch: Batch) {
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
    fn add_wear(&mut self, uses: u32) {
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
    fn take_wear(&mut self) -> u32 {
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
    fn room(&self, block: Option<Block>) -> u32 {
        let most = match block {
            Some(Block::Rack) => RACK_HOLDS,
            Some(Block::Cast) => CAST_HOLDS,
            Some(Block::Pot) => POT_HOLDS,
            Some(Block::Mill) => MILL_HOLDS,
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
    pub(crate) fn grind(&mut self, pieces: f32) -> bool {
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

    /// Leave it in a crate, a cast or a pot, or on a rack, for a while.
    fn leave(&mut self, around: Around, dt: f32) {
        self.pile.spoil(self.item, around.temperature, dt);
        if around.block == Some(Block::Rack) && !around.flooded {
            self.smoke(around.smoke, dt);
        }
        if let Some(block) = around.block {
            if matches!(block, Block::Cast | Block::Pot) {
                self.heat(block, around.temperature, dt);
            }
            let hung = if around.open { Hung::InTheOpen } else { Hung::UnderRoof };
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

    /// Leave it in a cast or a pot for a while, where the air is this warm.
    fn heat(&mut self, block: Block, air: f32, dt: f32) {
        self.temperature += (air - self.temperature) * (dt / WARMS).min(1.0);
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
    }

    /// The metal that it is, if it's molten. Once that has cooled, it's ingots.
    pub fn molten(&self) -> Option<Metal> {
        let Item::Ingot(metal) = self.item else { return None };
        metal.melts_at().is_some_and(|t| self.temperature >= t).then_some(metal)
    }

    /// What it's becoming in a cast or a pot, and how close to hot enough it is, 0 to 1. It's nothing while there isn't
    /// enough charcoal with it, or until it has cooled from being ore.
    pub fn heating(&self, block: Block) -> Option<(Item, f32)> {
        let (becomes, at) = match block {
            Block::Cast if !self.from_ore && self.has_charcoal().is_none_or(|has| has >= 1.0) => {
                let metal = self.item.melts_into()?;
                (Item::Ingot(metal), metal.melts_at()?)
            }
            Block::Pot => (Item::Charcoal, self.item.chars_into().map(|_| CHARS_AT)?),
            _ => return None,
        };
        Some((becomes, (self.temperature / at).clamp(0.0, 1.0)))
    }

    fn needs_charcoal(&self) -> bool {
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

    fn temperature(&mut self, p: IVec3, world: &World, heat: &Heat, fires: &[Fire], weather: &Weather) -> f32 {
        temperature(&mut self.room, p, None, world, heat, fires, weather)
    }
}

/// How warm it is in something, or on it, this high up in its cell. `room` is as in `Stored`.
pub(crate) fn temperature(
    room: &mut Option<f32>,
    p: IVec3,
    up: Option<f32>,
    world: &World,
    heat: &Heat,
    fires: &[Fire],
    weather: &Weather,
) -> f32 {
    if let Some(holder) = world.at(p) {
        // What's under water is as warm as that.
        *room = heat.room_temperature(p).filter(|_| !world.is_flooded(p, up.unwrap_or_else(|| floods_from(holder))));
    } else if !fires.iter().any(|f| off(f.pos, p).as_vec3().length() < SAME_ROOM) {
        // Whatever kept it warm has burned down.
        *room = None;
    }
    room.unwrap_or_else(|| heat.temperature(world, weather, p))
}

impl Sim {
    pub(crate) fn spoil_food(&mut self, dt: f32) {
        self.spoil_chests(dt);
        self.each(|sim| sim.inventory.spoil(sim.heat.air(), dt));
        let weather = self.weather();
        let fires: Vec<_> = self.all_fires().filter(Fire::is_big).collect();
        let (world, heat) = (&self.world, &self.heat);
        self.crates.retain(|&p, stored| {
            let block = world.at(p).map(Block::in_spruce);
            let around = Around {
                block,
                temperature: stored.temperature(p, world, heat, &fires, &weather),
                smoke: if block == Some(Block::Rack) { heat.smoke_passing(world, &fires, p) } else { 0.0 },
                rain: weather.at(p.as_vec3()).rain,
                open: block.is_some() && !world.is_covered(p),
                flooded: world.is_flooded(p, HANGS),
            };
            stored.leave(around, dt);
            block.is_none_or(Block::holds_things)
        });
        for (&p, laid) in &mut self.tables {
            let on = world.at(p);
            let things = laid.0.iter_mut().enumerate().filter_map(|(slot, thing)| Some((slot, thing.as_mut()?)));
            for (slot, Stored { item, pile, room, .. }) in things.map(|(slot, thing)| (slot, &mut thing.stored)) {
                let up = on.map(|on| on.spot(slot).y);
                pile.spoil(*item, temperature(room, p, up, world, heat, &fires, &weather), dt);
            }
        }
        // There may be no slot for what has gone bad.
        let mut spilled = Vec::new();
        for sled in &mut self.sleds {
            let p = sled.cell();
            for stored in sled.crates.iter_mut().flatten().filter_map(|l| l.stored.as_mut()) {
                let temperature = stored.temperature(p, world, heat, &fires, &weather);
                stored.pile.spoil(stored.item, temperature, dt);
            }
            for chest in sled.crates.iter_mut().flatten().filter_map(|l| l.chest.as_mut()) {
                let outdoors = temperature(&mut chest.room, p, None, world, heat, &fires, &weather);
                chest.items.spoil(outdoors, dt);
                spilled.extend(chest.items.take_spilled().into_iter().map(|(item, batch)| (item, batch, sled.pos)));
            }
        }
        for boat in &mut self.boats {
            let p = (boat.pos + Vec3::Y * 0.1).floor().as_ivec3();
            for stored in boat.stored_mut() {
                let temperature = stored.temperature(p, world, heat, &fires, &weather);
                stored.pile.spoil(stored.item, temperature, dt);
            }
        }
        for drop in &mut self.drops {
            drop.spoil(heat.temperature(world, &weather, drop.pos.floor().as_ivec3()), dt);
        }
        for (item, batch, at) in spilled {
            self.drop_item(item, batch, at + Vec3::Y);
        }
    }

    fn stored_in(&self, holder: Holder) -> Option<&Stored> {
        match holder {
            Holder::Block(p) => self.crates.get(&p),
            Holder::Sled(i, n) => self.sleds.get(i)?.crates[n].as_ref()?.stored.as_ref(),
            Holder::Boat(i, s, n) => self.boats.get(i)?.loaded(s, n)?.stored.as_ref(),
        }
    }

    /// How much is in there.
    pub(crate) fn count_in(&self, holder: Holder) -> u32 {
        self.stored_in(holder).map_or(0, |s| s.pile.count())
    }

    /// Take everything out, to put it back with `put_stored`.
    fn take_all(&mut self, holder: Holder) -> Option<Stored> {
        match holder {
            Holder::Block(p) => self.crates.remove(&p),
            Holder::Sled(i, n) => self.sleds.get_mut(i)?.crates[n].as_mut()?.stored.take(),
            Holder::Boat(i, s, n) => self.boats.get_mut(i)?.loaded_mut(s, n)?.stored.take(),
        }
    }

    fn put_stored(&mut self, holder: Holder, mut stored: Stored) {
        if stored.pile.count() == 0 {
            if stored.charcoal == 0 {
                return;
            }
            // That's all that's left.
            let batch = Batch { rot: 0.0, count: stored.charcoal };
            stored = Stored { temperature: stored.temperature, room: stored.room, ..Stored::new(Item::Charcoal) };
            stored.pile.add(batch);
        }
        match holder {
            Holder::Block(p) => {
                self.crates.insert(p, stored);
            }
            Holder::Sled(i, n) => {
                if let Some(loaded) = &mut self.sleds[i].crates[n] {
                    loaded.stored = Some(stored);
                }
            }
            Holder::Boat(i, s, n) => {
                if let Some(loaded) = self.boats[i].loaded_mut(s, n) {
                    loaded.stored = Some(stored);
                }
            }
        }
    }

    /// Put what's in hand in a crate, a cast, a pot or a mill, or on a rack. Returns whether it's for that, even if it's full.
    pub(crate) fn store(&mut self, holder: Holder) -> bool {
        // Sleds and boats have crates.
        let block = if let Holder::Block(p) = holder { self.world.at(p).map(Block::in_spruce) } else { None };
        let is_driven = matches!(holder, Holder::Block(p) if self.world.driven_from(p).is_some());
        let mut stored = self.take_all(holder);
        let is_for_it = self.inventory.store(&mut stored, block, is_driven);
        if let Some(stored) = stored {
            self.put_stored(holder, stored);
        }
        is_for_it
    }

    /// What's in the crate, the cast, the pot or the mill, or on the rack, that the player is looking at, and which of
    /// those it is, of spruce, if they can reach it.
    pub fn stored_in_reach(&self) -> Option<(Block, &Stored)> {
        if self.animal_in_reach().is_some() {
            return None;
        }
        if let Some((i, SledPart::Crate(n))) = self.sled_in_reach() {
            return Some((Block::Crate, self.stored_in(Holder::Sled(i, n))?));
        }
        if let Some((i, BoatPart::Fitting(s, n))) = self.boat_in_reach() {
            return Some((Block::Crate, self.stored_in(Holder::Boat(i, s, n))?));
        }
        let p = self.target()?.pos;
        let block = self.world.at(p).filter(|b| b.holds_things() && self.world.buried(p) < 8)?;
        Some((block.in_spruce(), self.crates.get(&p)?))
    }

    /// Whether something can be put in what's there, or taken out. A mill that nothing drives is turned by hand, and only
    /// has what's left from when it was driven.
    pub(crate) fn holds_things_at(&self, p: IVec3) -> bool {
        match self.world.at(p) {
            Some(Block::Mill) => self.crates.contains_key(&p) || self.world.driven_from(p).is_some(),
            block => block.is_some_and(Block::holds_things),
        }
    }

    /// Some food in a crate or on a rack that rats can get at.
    pub(crate) fn stored_feeds_rats(&self, p: IVec3) -> Option<Item> {
        let food = self.crates.get(&p).map(|s| s.item).filter(|item| item.keeps().is_some())?;
        (!self.world.at(p).is_some_and(Block::is_stone_store)).then_some(food)
    }

    /// What's in a crate or on a rack, or some food in a chest on a sled: what `lose_stored` removes a piece of.
    pub(crate) fn held_in(&self, holder: Holder) -> Option<Item> {
        if let Holder::Sled(i, n) = holder
            && let Some(chest) = &self.sleds.get(i)?.crates[n].as_ref()?.chest
        {
            return chest.food();
        }
        Some(self.stored_in(holder)?.item)
    }

    /// Remove a piece of what's in a crate or on a rack, the oldest.
    pub(crate) fn lose_stored(&mut self, holder: Holder) {
        if let Holder::Sled(i, n) = holder
            && let Some(chest) = self.sleds[i].crates[n].as_mut().and_then(|l| l.chest.as_mut())
        {
            return chest.lose_food();
        }
        if let Some(mut stored) = self.take_all(holder) {
            stored.pile.take(1);
            self.put_stored(holder, stored);
        }
    }

    /// Take this much out of a crate, a cast, a pot or a mill, or off a rack, and all that's gone bad, but nothing molten.
    /// Tools are taken one by one. Returns whether there was any, and room for it.
    pub(crate) fn take_stored(&mut self, holder: Holder, count: u32) -> bool {
        if !self.stored_in(holder).is_some_and(|s| s.molten().is_none() && self.inventory.has_room_for(s.item)) {
            return false;
        }
        let Some(mut stored) = self.take_all(holder) else { return false };
        let count = if stored.item.is_single() { 1 } else { count };
        // The bad food is the oldest, so it comes out first.
        let taken = stored.pile.take(stored.pile.rotten().saturating_add(count));
        let (item, worn) = (stored.item, stored.take_wear());
        self.put_stored(holder, stored);
        for batch in taken {
            let becomes = if item.keeps().is_some() && batch.rot >= 1.0 { item.gone_bad() } else { item };
            if !self.inventory.pick_up(becomes, batch, worn) {
                self.drop_worn(item, batch, worn, self.player.pos + Vec3::Y * 0.5);
            }
        }
        true
    }

    /// Have all that's in a crate or a chest, or on a rack, a table or a shelf, fall out of it.
    pub(crate) fn spill(&mut self, p: IVec3) {
        if let Some(stored) = self.crates.remove(&p) {
            self.spill_stored(stored, Point::from(p.as_vec3() + 0.5));
        }
        self.spill_chest(p);
        self.clear_table(p);
    }

    /// The same, for what was in one.
    pub(crate) fn spill_stored(&mut self, mut stored: Stored, from: impl Into<Point>) {
        let from = from.into();
        for batch in stored.pile.batches().to_vec() {
            // Tools each by themselves, as worn as they are.
            let (times, count) = if stored.item.is_single() { (batch.count, 1) } else { (1, batch.count) };
            for _ in 0..times {
                let worn = stored.take_wear();
                self.drop_worn(stored.item, Batch { count, ..batch }, worn, from);
            }
        }
        if stored.charcoal > 0 {
            self.drop_worn(Item::Charcoal, Batch { rot: 0.0, count: stored.charcoal }, 0, from);
        }
    }

    /// Whether it's a crate with something in it, which is too much to take along.
    pub(crate) fn is_full_crate(&self, p: IVec3) -> bool {
        self.world.at(p).is_some_and(Block::is_crate) && self.crates.contains_key(&p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LIT_TORCH, Meat, Piece, TORCH};

    /// On a rack under a roof, where it freezes.
    const HUNG: Around =
        Around { block: Some(Block::Rack), temperature: -5.0, smoke: 0.0, rain: 0.0, open: false, flooded: false };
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
        assert_eq!(heated(iron, 0, Block::Cast, 1550.0).item, steel);
        let melted = heated(iron, 0, Block::Cast, 1450.0);
        assert_eq!((melted.item, melted.molten()), (iron, Some(Metal::Iron)));

        let mut stored = heated(Item::Block(Block::IronOre), 4, Block::Cast, 1550.0);
        let mut leave = |temperature| {
            let around = Around { block: Some(Block::Cast), temperature, ..HUNG };
            (0..200).for_each(|_| stored.leave(around, 1.0));
            stored.item
        };
        assert_eq!([leave(1550.0), leave(1000.0), leave(1550.0)], [iron, iron, steel]);
    }

    #[test]
    fn wood_chars_only_in_a_pot_that_is_hot() {
        let made = |block, holder, temperature| {
            let stored = heated(Item::Block(block), 0, holder, temperature);
            (stored.item, stored.pile.count())
        };
        assert_eq!(made(Block::BirchLog, Block::Pot, 500.0), (Item::Charcoal, 8));
        assert_eq!(made(Block::ThinPineLog, Block::Pot, 500.0), (Item::Charcoal, 4));
        let log = (Item::Block(Block::BirchLog), 4);
        assert_eq!(made(Block::BirchLog, Block::Pot, 300.0), log);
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

    /// What's in a block after these are put there one after the other.
    fn stored(block: Block, items: &[(Item, u32)]) -> (Item, u32) {
        let mut stored = None;
        for &(item, count) in items {
            let mut inventory = Inventory::default();
            inventory.add(item, count);
            assert!(inventory.store(&mut stored, Some(block), false));
        }
        stored.map(|s| (s.item, s.pile.count())).expect("there's something in it")
    }

    #[test]
    fn a_stone_crate_holds_a_fifth_more_than_a_wooden_one_and_a_rack_little() {
        let planks = Item::Block(Block::Planks);
        assert_eq!([Block::Crate, Block::StoneCrate].map(|b| stored(b, &[(planks, 100)]).1), [40, 48]);
        assert_eq!(stored(Block::Rack, &[(RAW, RACK_HOLDS + 3)]), (RAW, RACK_HOLDS));
    }

    #[test]
    fn torches_go_out_in_crates() {
        assert_eq!(stored(Block::Crate, &[(TORCH, 1), (LIT_TORCH, 1)]), (TORCH, 2));
    }

    #[test]
    fn salting_uses_up_salt_and_food_then_keeps_much_longer() {
        let (berries, salted) = (Item::Berries(Berry::Blueberry), Item::Meat(Meat::Game(Piece::Medium), Cure::Salted));
        let mut inventory = Inventory::default();
        inventory.add(Item::Salt, 3);
        inventory.add(berries, 1);
        assert!(!inventory.salt_food() && inventory.count(Item::Salt) == 3, "it stays without anything to salt");
        inventory.add(RAW, 4);
        inventory.spoil(WARM, 0.2 * DAY as f32);
        let rot = inventory.rot(RAW);
        assert_eq!([(); 4].map(|()| inventory.salt_food()), [true, true, true, false]);
        assert_eq!([Item::Salt, RAW, salted, berries].map(|i| inventory.count(i)), [0, 1, 3, 1]);
        assert!(rot > 0.0 && inventory.rot(salted) >= rot, "it's no fresher for it");
        inventory.spoil(WARM, 2.0 * DAY as f32);
        assert_eq!([RAW, salted].map(|i| inventory.count(i)), [0, 3]);
        assert_eq!(Item::named(salted.name()), Some(salted), "it's saved by its name");
    }

    #[test]
    fn cabbage_is_salted() {
        let mut inventory = Inventory::default();
        inventory.add(Item::Cabbage, 1);
        inventory.add(Item::Salt, 1);
        assert!(inventory.salt_food());
        assert_eq!([Item::Cabbage, Item::Salt, Item::Sauerkraut].map(|i| inventory.count(i)), [0, 0, 1]);
        assert!(Item::Sauerkraut.keeps() > Item::Cabbage.keeps());
    }

    #[test]
    fn any_meat_can_be_salted() {
        for meat in Meat::ALL {
            assert_eq!(Item::Meat(meat, Cure::Raw).salted(), Some(Item::Meat(meat, Cure::Salted)));
        }
    }
}
