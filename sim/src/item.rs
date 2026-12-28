//! What the player carries, and what they can make of it.

use crate::chests::{CHEST_HOLDS, CHEST_SLOTS};
use crate::food::{Batch, Pile};
use crate::hash::HashMap;
use crate::meat::{Cure, Meat, once_named};
use crate::metal::{Metal, Tool};
use crate::milk::Vessel;
use crate::wood::Wood;
use crate::{Berry, Block};
use Need::{Any, One};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Item {
    Block(Block),
    Stick,
    Rock,
    Berries(Berry),
    Mushroom,
    /// Cut from tall grass, to tie tools together with.
    Fiber,
    /// Cut, for thatch. They also give fiber.
    Reeds,
    /// Peeled off a birch.
    BirchBark,
    Hatchet,
    Pick,
    Shovel,
    /// To till the ground with, for sowing.
    Hoe,
    Spear,
    Knife,
    /// One of metal.
    Tool(Tool, Metal),
    /// Worn over clothes.
    Armor(Metal),
    /// Found, unless it's steel, and to be melted into an ingot.
    Nugget(Metal),
    Ingot(Metal),
    /// Of wood, for melting iron: see `charcoal`.
    Charcoal,
    /// Out of the ground, to burn: see `coal`.
    Coal,
    Bow,
    Arrow,
    /// Cast, it has a `Line`.
    FishingRod,
    /// Put down, it's a `Sled`.
    Sled,
    /// The same, on wheels.
    Cart,
    /// For a tame moose: see `riding`.
    Saddle,
    /// The same, for `trains`.
    EngineCar,
    TrainCar,
    /// What a `Boat` is built of. Ribs each make it a block wider.
    Keel,
    Ribs,
    HidePanel,
    WoodPanel,
    Seat,
    Meat(Meat, Cure),
    SmokedMushroom,
    DriedMushroom,
    DriedBerries(Berry),
    /// To sow or grind too.
    DriedGrain,
    /// To sow, or to grind in a mill.
    Grain,
    /// With water, it becomes dough.
    Flour,
    /// To bake.
    Dough,
    Flatbread,
    Salt,
    SaltedMushroom,
    Turnip,
    RoastTurnip,
    Cabbage,
    /// Salted cabbage.
    Sauerkraut,
    /// Its stalks, to make linen of.
    Flax,
    Linen,
    /// To sow.
    TurnipSeeds,
    CabbageSeeds,
    FlaxSeeds,
    /// Of animals. Hung up, it dries to rawhide.
    Hide,
    /// Lets light through. In smoke, it becomes leather.
    Rawhide,
    Leather,
    LeatherHat,
    LeatherCoat,
    LeatherTrousers,
    LeatherBoots,
    LinenHat,
    LinenShirt,
    LinenTrousers,
    LinenShoes,
    /// Of bears and beavers.
    Fur,
    FurHat,
    FurCoat,
    FurTrousers,
    FurBoots,
    /// Shorn off tame sheep.
    Wool,
    WoolHat,
    WoolSweater,
    WoolTrousers,
    FeltBoots,
    /// Worn instead of boots, to glide over snow: see `skis`.
    Skis,
    /// Out of nests.
    Egg,
    RoastEgg,
    DragonEgg,
    RoastDragonEgg,
    /// A comb of it, out of bees' nests.
    Honey,
    /// What those combs are built of.
    Wax,
    /// Of clay, to be fired into a pot.
    UnfiredPot,
    /// Of copper. The other `Vessel` is a block.
    Bucket,
    /// Of copper, to shear sheep with.
    Shears,
    /// Of tame deer.
    Milk(Vessel),
    Cheese,
    /// Of birds.
    Feather,
    /// Of animals.
    Fat,
    Bone,
    /// Any food that has gone bad.
    Rotten,
    /// With seeds in it, off a tree or out of a squirrel's hoard.
    Cone,
}

impl Item {
    pub fn name(self) -> &'static str {
        match self {
            Item::Block(block) => block.name(),
            Item::Stick => "stick",
            Item::Rock => "rock",
            Item::Berries(Berry::Blueberry) => "blueberries",
            Item::Berries(Berry::Lingonberry) => "lingonberries",
            Item::Berries(Berry::Raspberry) => "raspberries",
            Item::Mushroom => "mushroom",
            Item::Fiber => "fiber",
            Item::Reeds => "reeds",
            Item::BirchBark => "birch bark",
            Item::Hatchet => "hatchet",
            Item::Pick => "stone pick",
            Item::Shovel => "stone shovel",
            Item::Hoe => "stone hoe",
            Item::Spear => "spear",
            Item::Knife => "stone knife",
            Item::Tool(tool, metal) => metal.tool_name(tool),
            Item::Armor(metal) => metal.armor_name(),
            Item::Nugget(metal) => metal.nugget_name(),
            Item::Ingot(metal) => metal.ingot_name(),
            Item::Charcoal => "charcoal",
            Item::Coal => "coal",
            Item::Bow => "bow",
            Item::Arrow => "arrow",
            Item::FishingRod => "fishing rod",
            Item::Saddle => "saddle",
            Item::Sled => "sled",
            Item::Cart => "cart",
            Item::EngineCar => "engine car",
            Item::TrainCar => "train car",
            Item::Keel => "keel",
            Item::Ribs => "ribs",
            Item::HidePanel => "hide panel",
            Item::WoodPanel => "wood panel",
            Item::Seat => "seat",
            Item::Meat(meat, cure) => meat.name(cure),
            Item::SmokedMushroom => "smoked mushroom",
            Item::DriedMushroom => "dried mushroom",
            Item::DriedBerries(Berry::Blueberry) => "dried blueberries",
            Item::DriedBerries(Berry::Lingonberry) => "dried lingonberries",
            Item::DriedBerries(Berry::Raspberry) => "dried raspberries",
            Item::DriedGrain => "dried grain",
            Item::Grain => "barley grain",
            Item::Flour => "flour",
            Item::Dough => "dough",
            Item::Flatbread => "flatbread",
            Item::Salt => "salt",
            Item::SaltedMushroom => "salted mushroom",
            Item::Turnip => "turnip",
            Item::RoastTurnip => "roast turnip",
            Item::Cabbage => "cabbage",
            Item::Sauerkraut => "sauerkraut",
            Item::Flax => "flax",
            Item::Linen => "linen",
            Item::TurnipSeeds => "turnip seeds",
            Item::CabbageSeeds => "cabbage seeds",
            Item::FlaxSeeds => "flax seeds",
            Item::Hide => "hide",
            Item::Rawhide => "rawhide",
            Item::Leather => "leather",
            Item::LeatherHat => "leather hat",
            Item::LeatherCoat => "leather coat",
            Item::LeatherTrousers => "leather trousers",
            Item::LeatherBoots => "leather boots",
            Item::LinenHat => "linen hat",
            Item::LinenShirt => "linen shirt",
            Item::LinenTrousers => "linen trousers",
            Item::LinenShoes => "linen shoes",
            Item::Fur => "fur",
            Item::FurHat => "fur hat",
            Item::FurCoat => "fur coat",
            Item::FurTrousers => "fur trousers",
            Item::FurBoots => "fur boots",
            Item::Wool => "wool",
            Item::WoolHat => "wool hat",
            Item::WoolSweater => "wool sweater",
            Item::WoolTrousers => "wool trousers",
            Item::FeltBoots => "felt boots",
            Item::Skis => "skis",
            Item::Egg => "egg",
            Item::RoastEgg => "roast egg",
            Item::DragonEgg => "dragon egg",
            Item::RoastDragonEgg => "roast dragon egg",
            Item::Honey => "honey",
            Item::Wax => "wax",
            Item::UnfiredPot => "unfired pot",
            Item::Bucket => "copper bucket",
            Item::Shears => "copper shears",
            Item::Milk(Vessel::Pot) => "pot of milk",
            Item::Milk(Vessel::Bucket) => "bucket of milk",
            Item::Cheese => "cheese",
            Item::Feather => "feather",
            Item::Fat => "fat",
            Item::Bone => "bone",
            Item::Rotten => "rotten food",
            Item::Cone => "cone",
        }
    }

    /// All meat there is, however it's prepared.
    pub fn meats() -> impl Iterator<Item = Self> {
        Meat::ALL.into_iter().flat_map(|meat| Cure::ALL.map(|cure| Item::Meat(meat, cure)))
    }

    /// All that aren't blocks.
    fn things() -> impl Iterator<Item = Self> {
        let items = [
            Item::Stick,
            Item::Rock,
            Item::Mushroom,
            Item::Fiber,
            Item::Reeds,
            Item::BirchBark,
            Item::Hatchet,
            Item::Pick,
            Item::Shovel,
            Item::Hoe,
            Item::Spear,
            Item::Knife,
            Item::Bow,
            Item::Arrow,
            Item::FishingRod,
            Item::Sled,
            Item::Saddle,
            Item::Cart,
            Item::EngineCar,
            Item::TrainCar,
            Item::Keel,
            Item::Ribs,
            Item::HidePanel,
            Item::WoodPanel,
            Item::Seat,
            Item::SmokedMushroom,
            Item::DriedMushroom,
            Item::Grain,
            Item::DriedGrain,
            Item::Flour,
            Item::Dough,
            Item::Flatbread,
            Item::Salt,
            Item::SaltedMushroom,
            Item::Turnip,
            Item::RoastTurnip,
            Item::Cabbage,
            Item::Sauerkraut,
            Item::Flax,
            Item::Linen,
            Item::TurnipSeeds,
            Item::CabbageSeeds,
            Item::FlaxSeeds,
            Item::Hide,
            Item::Rawhide,
            Item::Leather,
            Item::LeatherHat,
            Item::LeatherCoat,
            Item::LeatherTrousers,
            Item::LeatherBoots,
            Item::LinenHat,
            Item::LinenShirt,
            Item::LinenTrousers,
            Item::LinenShoes,
            Item::Fur,
            Item::FurHat,
            Item::FurCoat,
            Item::FurTrousers,
            Item::FurBoots,
            Item::Wool,
            Item::WoolHat,
            Item::WoolSweater,
            Item::WoolTrousers,
            Item::FeltBoots,
            Item::Skis,
            Item::Egg,
            Item::RoastEgg,
            Item::DragonEgg,
            Item::RoastDragonEgg,
            Item::Honey,
            Item::Wax,
            Item::UnfiredPot,
            Item::Bucket,
            Item::Shears,
            Item::Charcoal,
            Item::Coal,
            Item::Cheese,
            Item::Feather,
            Item::Fat,
            Item::Bone,
            Item::Rotten,
            Item::Cone,
        ];
        items
            .into_iter()
            .chain(Berry::ALL.into_iter().flat_map(|berry| [Item::Berries(berry), Item::DriedBerries(berry)]))
            .chain(Vessel::ALL.into_iter().map(Item::Milk))
            .chain(Item::meats())
            .chain(Item::metals())
    }

    /// All there are, and blocks that can't be carried, but not logs on their sides.
    pub(crate) fn all() -> impl Iterator<Item = Self> {
        Self::things().chain(Block::ALL.iter().copied().filter(|b| b.upright() == *b).map(Item::Block))
    }

    pub fn named(name: &str) -> Option<Self> {
        // Blocks last: the mushroom that's carried is the food, not the block.
        let thing = Self::things().find(|i| i.name() == name);
        thing.or_else(|| Block::named(name).map(Item::Block)).or_else(|| once_named(name))
    }

    /// Whether it doesn't stack, as tools and clothes don't: each wears by itself.
    pub fn is_single(self) -> bool {
        self.tool().is_some() || matches!(self, Item::Bow | Item::FishingRod | Item::Shears) || self.worn_in().is_some()
    }

    /// The slot that it's worn in, if it's clothes, armor or skis.
    pub fn worn_in(self) -> Option<usize> {
        match self {
            Item::Armor(_) => return Some(ARMOR),
            Item::Skis => return Some(FEET),
            _ => {}
        }
        let place = |set: [Item; 4]| set.iter().position(|&c| c == self);
        [CLOTHES, FUR_CLOTHES, WOOL_CLOTHES, LINEN_CLOTHES].into_iter().find_map(place).map(|i| CLOTHES_FROM + i)
    }

    /// How much less heat a body loses with it on, 0 to 1.
    fn insulates(self) -> f32 {
        match self {
            Item::LinenHat => 0.025,
            Item::LinenShirt => 0.05,
            Item::LinenTrousers => 0.035,
            Item::LinenShoes => 0.02,
            Item::LeatherHat => 0.04,
            Item::LeatherCoat => 0.08,
            Item::LeatherTrousers => 0.05,
            Item::LeatherBoots => 0.03,
            Item::WoolHat => 0.05,
            Item::WoolSweater => 0.1,
            Item::WoolTrousers => 0.065,
            Item::FeltBoots => 0.035,
            // All four are just enough at -7°C.
            Item::FurHat => 0.06,
            Item::FurCoat => 0.12,
            Item::FurTrousers => 0.08,
            Item::FurBoots => 0.04,
            _ => 0.0,
        }
    }

    /// How often it can be used before it's worn out, if it's a tool, a torch, a candle, armor or clothes.
    pub fn durability(self) -> Option<u32> {
        match self {
            // In arrows.
            Item::Bow => Some(30),
            // In fish.
            Item::FishingRod => Some(15),
            // In fleeces.
            Item::Shears => Some(40),
            // In tenths of damage.
            Item::Armor(_) => Some(self.armor_lasts()),
            // In seconds of gliding over snow.
            Item::Skis => Some(2400),
            // In seconds in the cold: 5 days.
            _ if self.worn_in().is_some() => Some(4800),
            // In seconds.
            _ if let Some((kind, _)) = self.torch() => Some(kind.lasts()),
            _ => self.tool_lasts(),
        }
    }

    /// How many kcal a player gets from it.
    pub fn food(self) -> Option<f32> {
        match self {
            Item::Berries(_) | Item::DriedBerries(_) | Item::Cone => Some(90.0),
            Item::Turnip => Some(420.0),
            Item::RoastTurnip => Some(840.0),
            Item::Cabbage | Item::Sauerkraut => Some(1080.0),
            Item::Mushroom | Item::SmokedMushroom | Item::DriedMushroom | Item::SaltedMushroom => Some(540.0),
            Item::Meat(meat, cure) => Some(meat.food(cure)),
            Item::Flatbread => Some(900.0),
            Item::Egg => Some(300.0),
            Item::RoastEgg => Some(720.0),
            Item::DragonEgg => Some(2100.0),
            Item::RoastDragonEgg => Some(4200.0),
            Item::Honey => Some(1200.0),
            Item::Milk(vessel) => Some(vessel.feeds()),
            Item::Cheese => Some(900.0),
            _ => None,
        }
    }

    /// How long it burns, in seconds. Four logs last a night.
    pub fn fuel(self) -> Option<f32> {
        match self {
            Item::Block(block) if block.is_full_log() => Some(160.0),
            Item::Block(block) if block.is_thin_log() => Some(80.0),
            Item::Block(block) if block.is_planks() => Some(40.0),
            Item::Stick => Some(20.0),
            // Most of a night: as long as three logs.
            Item::Coal => Some(480.0),
            // Mostly stone, or too easily burned by mistake: tools and torches are often in hand at a fire, as are bellows.
            Item::Block(Block::Campfire | Block::Mill | Block::Bellows) => None,
            _ if self.durability().is_some() => None,
            // As long as the wood that it's made of.
            _ => {
                let recipe = RECIPES.iter().find(|r| r.makes.0 == self)?;
                // The metal would be lost.
                if recipe.needs.iter().any(|(need, _)| matches!(need, One(Item::Ingot(_)))) {
                    return None;
                }
                let wood: f32 =
                    recipe.needs.iter().filter_map(|(need, n)| Some(need.items()[0].fuel()? * *n as f32)).sum();
                (wood > 0.0).then_some(wood / recipe.makes.1 as f32)
            }
        }
    }
}

/// How many slots are at hand, on the keys 1 to 0.
pub const HOTBAR: usize = 10;
/// How many slots there are, starting with the hotbar.
pub const SLOTS: usize = 40;
/// One more slot, after those: what's held in the other hand. Nothing gets there by itself.
pub const OFF_HAND: usize = SLOTS;
/// Then those of what's worn, which each take only that, of leather, of fur, of wool or of linen.
pub const CLOTHES: [Item; 4] = [Item::LeatherHat, Item::LeatherCoat, Item::LeatherTrousers, Item::LeatherBoots];
pub const FUR_CLOTHES: [Item; 4] = [Item::FurHat, Item::FurCoat, Item::FurTrousers, Item::FurBoots];
pub const WOOL_CLOTHES: [Item; 4] = [Item::WoolHat, Item::WoolSweater, Item::WoolTrousers, Item::FeltBoots];
pub const LINEN_CLOTHES: [Item; 4] = [Item::LinenHat, Item::LinenShirt, Item::LinenTrousers, Item::LinenShoes];
pub const CLOTHES_FROM: usize = OFF_HAND + 1;
/// The last of those, for boots, or skis instead.
pub(crate) const FEET: usize = CLOTHES_FROM + 3;
/// Then that of armor, which is worn over them.
pub const ARMOR: usize = CLOTHES_FROM + CLOTHES.len();
pub const ALL_SLOTS: usize = ARMOR + 1;
/// And last, what the cursor holds while the inventory is open. Nothing gets there by itself either.
pub const ON_CURSOR: usize = ALL_SLOTS;
/// While a chest is open, its slots come after that.
pub const CHEST_FROM: usize = ON_CURSOR + 1;
const WITH_CURSOR: usize = ON_CURSOR + 1;

/// Ice as it's carried, a layer of it.
pub const ICE: Item = Item::Block(Block::IceLayer1);
pub const TORCH: Item = Item::Block(Block::Torch);
pub const LIT_TORCH: Item = Item::Block(Block::LitTorch);
pub const CANDLE: Item = Item::Block(Block::Candle);
pub const LIT_CANDLE: Item = Item::Block(Block::LitCandle);
pub const TALLOW_CANDLE: Item = Item::Block(Block::TallowCandle);
pub const LIT_TALLOW_CANDLE: Item = Item::Block(Block::LitTallowCandle);

/// Slots that stay as they are until the player moves things. A slot takes any number of an item,
/// except for tools, clothes and armor, which have one each. None are ever zero.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Inventory {
    #[serde(with = "crate::wire::array")]
    slots: [Option<(Item, u32)>; WITH_CURSOR],
    /// Which slot of the hotbar is in hand.
    selected: usize,
    /// How often the tool in each slot has been used, or for how long clothes have. Of several torches, one is used until it's worn out.
    #[serde(with = "crate::wire::array")]
    worn: [u32; WITH_CURSOR],
    /// What's on the fishing rod in each slot.
    #[serde(with = "crate::wire::array")]
    pub(crate) bait: [Option<(Item, Batch)>; WITH_CURSOR],
    /// What there was no slot for. It's dropped in the next tick.
    spilled: Vec<(Item, Batch)>,
    /// How old the food in the slots is: as much of it as there is. Stacks of a kind share it.
    food: HashMap<Item, Pile>,
    /// How many of the slots things get to by themselves.
    size: usize,
    /// The weight of what fits in it, if it's the open chest.
    pub(crate) holds: f32,
    /// The open chest, while things are moved: see `Sim::with_chest`.
    pub(crate) chest: Option<Box<Inventory>>,
}

impl Default for Inventory {
    fn default() -> Self {
        Self {
            slots: [None; WITH_CURSOR],
            selected: 0,
            worn: [0; WITH_CURSOR],
            bait: [None; WITH_CURSOR],
            spilled: Vec::new(),
            food: HashMap::default(),
            size: SLOTS,
            holds: CHEST_HOLDS,
            chest: None,
        }
    }
}

impl Inventory {
    /// What's in an empty chest.
    pub(crate) fn of_chest() -> Self {
        Self { size: CHEST_SLOTS, ..Self::default() }
    }

    /// What's in the open chest.
    pub fn chest(&self) -> Option<&Inventory> {
        self.chest.as_deref()
    }

    /// How full the open chest is by weight, 0 to 1.
    pub fn chest_filled(&self) -> f32 {
        self.chest().map_or(0.0, |chest| (chest.weight() / chest.holds).min(1.0))
    }

    /// What's in a slot, which can be the open chest's.
    pub fn at(&self, slot: usize) -> Option<(Item, u32)> {
        match slot.checked_sub(CHEST_FROM) {
            Some(i) => self.chest()?.slots[i],
            None => self.slots[slot],
        }
    }

    /// All of them, with what's on the cursor.
    pub fn slots(&self) -> &[Option<(Item, u32)>; WITH_CURSOR] {
        &self.slots
    }

    /// The first slot with some, other than the cursor.
    fn find(&self, item: Item) -> Option<usize> {
        self.slots[..ALL_SLOTS].iter().position(|s| s.is_some_and(|s| s.0 == item))
    }

    /// The first slot with some of those for what's carried: not worn, nor in the other hand.
    fn find_carried(&self, item: Item) -> Option<usize> {
        self.slots[..SLOTS].iter().position(|s| s.is_some_and(|s| s.0 == item))
    }

    /// The slot of the one that's being used: in hand, if there's one.
    pub(crate) fn in_use(&self, item: Item) -> Option<usize> {
        let hands = [self.selected, OFF_HAND].into_iter();
        hands.chain(self.find(item)).chain([ON_CURSOR]).find(|&i| self.slots[i].is_some_and(|s| s.0 == item))
    }

    /// The first empty slot.
    fn empty(&self) -> Option<usize> {
        self.slots[..self.size].iter().position(Option::is_none)
    }

    pub fn count(&self, item: Item) -> u32 {
        self.slots.iter().flatten().filter(|s| s.0 == item).map(|s| s.1).sum()
    }

    /// To where there is some already, or else to the first empty slot. If there's none, it's dropped.
    pub fn add(&mut self, item: Item, count: u32) {
        self.add_food(item, Batch { rot: 0.0, count });
    }

    /// The same, for food that may not be fresh.
    pub(crate) fn add_food(&mut self, mut item: Item, batch: Batch) {
        let count = batch.count;
        if item.keeps().is_some() && batch.rot >= 1.0 {
            item = item.gone_bad();
        }
        if count == 0 {
            return;
        }
        if item.is_single() {
            for left in (1..=count).rev() {
                if !self.add_tool(item, 0) {
                    self.spilled.push((item, Batch { count: left, ..batch }));
                    break;
                }
            }
        } else if let Some(i) = self.find(item).or_else(|| self.empty()) {
            self.slots[i].get_or_insert((item, 0)).1 += count;
            if item.keeps().is_some() {
                self.food.entry(item).or_default().add(batch);
            }
        } else {
            self.spilled.push((item, batch));
        }
    }

    /// Add a tool that may have been used. Returns whether there's room.
    fn add_tool(&mut self, tool: Item, uses: u32) -> bool {
        let Some(i) = self.empty() else { return false };
        (self.slots[i], self.worn[i]) = (Some((tool, 1)), uses);
        true
    }

    /// Add what lay in the world, if there's room for it. Returns whether there was.
    pub(crate) fn pick_up(&mut self, item: Item, batch: Batch, uses: u32) -> bool {
        if item.is_single() {
            return self.add_tool(item, uses);
        }
        let room = self.has_room_for(item);
        if room {
            self.add_food(item, batch);
            self.add_wear(item, uses);
        }
        room
    }

    pub(crate) fn spilled(&self) -> &[(Item, Batch)] {
        &self.spilled
    }

    pub(crate) fn take_spilled(&mut self) -> Vec<(Item, Batch)> {
        std::mem::take(&mut self.spilled)
    }

    pub(crate) fn has_room_for(&self, item: Item) -> bool {
        (!item.is_single() && self.find(item).is_some()) || self.empty().is_some()
    }

    /// Put an item in an empty slot. Returns whether that was possible.
    pub(crate) fn put(&mut self, slot: usize, item: Item, count: u32) -> bool {
        let fits = fits_in(slot, item) && (count == 1 || !item.is_single());
        let possible = count > 0 && fits && self.slots.get(slot) == Some(&None);
        if possible {
            self.slots[slot] = Some((item, count));
            if item.keeps().is_some() {
                self.food.entry(item).or_default().add(Batch { rot: 0.0, count });
            }
        }
        possible
    }

    /// What's in hand, if it's better to hit with than bare hands.
    pub(crate) fn weapon(&self) -> Option<Item> {
        self.held().filter(|i| matches!(i.tool(), Some(Tool::Spear | Tool::Sword | Tool::Axe | Tool::Knife)))
    }

    /// The knife in the other hand, if there's one in each: both are hit with.
    pub(crate) fn second_knife(&self) -> Option<Item> {
        let is_knife = |item: &Item| item.tool() == Some(Tool::Knife);
        self.held().filter(is_knife).and(self.off_hand()).filter(is_knife)
    }

    /// Use a tool this many times. If that wears it out, it's gone, but for an ingot of what took several, and another
    /// that's carried takes its place in hand.
    pub fn wear(&mut self, tool: Item, uses: u32) {
        let (Some(durability), Some(i)) = (tool.durability(), self.in_use(tool)) else { return };
        self.worn[i] += uses;
        if self.worn[i] >= durability {
            let bait = self.bait[i].take();
            self.take_used(tool);
            let spare = self.find_carried(tool);
            if let Some(spare) = spare.filter(|_| self.slots[i].is_none() && [self.selected, OFF_HAND].contains(&i)) {
                self.swap(i, spare);
            }
            // Only now, or it'd be in the way of the spare one.
            if let Some(remains) = tool.remains() {
                self.add(remains, 1);
            }
            if let Some((item, batch)) = bait {
                self.add_food(item, batch);
            }
        }
    }

    /// Add the wear of torches that were just added.
    fn add_wear(&mut self, tool: Item, uses: u32) {
        if let Some(i) = self.find(tool) {
            self.add_wear_in(i, uses);
        }
    }

    /// The same, to a slot. If that and the wear of those already there add up to a whole torch, that's one less.
    fn add_wear_in(&mut self, slot: usize, uses: u32) {
        let Some((item, count)) = self.slots[slot] else { return };
        let Some(durability) = item.durability() else { return };
        self.worn[slot] += uses;
        if self.worn[slot] >= durability {
            self.worn[slot] -= durability;
            self.slots[slot] = (count > 1).then_some((item, count - 1));
        }
    }

    /// How much is left of the tool that's being used, 0 to 1, if the item is one.
    pub fn condition(&self, item: Item) -> Option<f32> {
        let durability = item.durability()?;
        Some(1.0 - self.uses(item) as f32 / durability as f32)
    }

    /// The same, of what's in a slot.
    pub fn condition_in(&self, slot: usize) -> Option<f32> {
        let durability = self.slots[slot]?.0.durability()?;
        Some(1.0 - self.worn[slot] as f32 / durability as f32)
    }

    /// How often the tool that's being used has been.
    pub(crate) fn uses(&self, tool: Item) -> u32 {
        self.in_use(tool).map_or(0, |i| self.worn[i])
    }

    /// How often what's in each slot has been used.
    pub(crate) fn worn(&self) -> &[u32; WITH_CURSOR] {
        &self.worn
    }

    /// Returns whether there's something in the slot that wears.
    pub fn set_worn_in(&mut self, slot: usize, uses: u32) -> bool {
        let durability = self.slots.get(slot).copied().flatten().and_then(|s| s.0.durability());
        if let Some(durability) = durability {
            self.worn[slot] = uses.min(durability - 1);
        }
        durability.is_some()
    }

    /// Returns whether there were enough; if not, nothing is taken.
    pub fn take(&mut self, item: Item, count: u32) -> bool {
        if self.count(item) < count {
            return false;
        }
        let mut more = count;
        while let Some(i) = self.in_use(item).filter(|_| more > 0) {
            let here = self.slots[i].map_or(0, |s| s.1);
            let left = here.saturating_sub(more);
            more -= here - left;
            self.slots[i] = (left > 0).then_some((item, left));
            if left == 0 {
                self.worn[i] = 0;
            }
        }
        if let Some(pile) = self.food.get_mut(&item) {
            pile.take(count);
        }
        self.keep_bait();
        true
    }

    /// Take as much of something as that, or all there is.
    pub(crate) fn take_food(&mut self, item: Item, most: u32) -> Vec<Batch> {
        let count = self.count(item).min(most);
        let batches = match self.food.get(&item) {
            Some(pile) => pile.clone().take(count),
            None if count > 0 => vec![Batch { rot: 0.0, count }],
            None => Vec::new(),
        };
        self.take(item, count);
        batches
    }

    /// Take as much as that of what's in a slot, or all of it, the one that has been used first. Returns what it is,
    /// and how often that one has been. What's on a fishing rod stays.
    pub(crate) fn take_from(&mut self, slot: usize, most: u32) -> Option<(Item, Vec<Batch>, u32)> {
        if let Some(i) = slot.checked_sub(CHEST_FROM) {
            return self.chest.as_mut()?.take_from(i, most);
        }
        let (item, here) = self.slots[slot]?;
        let count = here.min(most);
        if count == 0 {
            return None;
        }
        self.slots[slot] = (here > count).then_some((item, here - count));
        let batches = match self.food.get_mut(&item) {
            Some(pile) => pile.take(count),
            None => vec![Batch { rot: 0.0, count }],
        };
        let worn = std::mem::take(&mut self.worn[slot]);
        self.keep_bait();
        Some((item, batches, worn))
    }

    /// Add what `take_from` gave to a slot that accepts it.
    pub(crate) fn add_to(&mut self, slot: usize, item: Item, batches: Vec<Batch>, worn: u32) {
        if let Some(i) = slot.checked_sub(CHEST_FROM) {
            if let Some(chest) = &mut self.chest {
                chest.add_to(i, Item::put_out(item), batches, worn);
            }
            return;
        }
        for batch in batches {
            self.slots[slot].get_or_insert((item, 0)).1 += batch.count;
            if item.keeps().is_some() {
                self.food.entry(item).or_default().add(batch);
            }
        }
        self.add_wear_in(slot, worn);
    }

    /// Let food go bad for a while.
    pub fn spoil(&mut self, temperature: f32, dt: f32) {
        let mut bad = Vec::new();
        for (&item, pile) in &mut self.food {
            pile.spoil(item, temperature, dt);
            bad.push((item, pile.rotten()));
        }
        for (item, count) in bad {
            // The oldest, which are the bad ones.
            self.take(item, count);
            self.add(item.gone_bad(), count);
        }
        self.spoil_bait(temperature, dt);
    }

    /// How old the food of a kind is, the oldest first.
    pub fn ages(&self, item: Item) -> &[Batch] {
        self.food.get(&item).map_or(&[], Pile::batches)
    }

    /// How bad the oldest of a food is, 0 to 1.
    pub fn rot(&self, item: Item) -> f32 {
        self.food.get(&item).map_or(0.0, Pile::rot)
    }

    /// The food that isn't fresh.
    pub(crate) fn old_food(&self) -> impl Iterator<Item = (self::Item, Batch)> {
        self.food.iter().flat_map(|(item, pile)| pile.batches().iter().map(|b| (*item, *b))).filter(|b| b.1.rot > 0.0)
    }

    /// Some of the food that's fresh isn't.
    pub(crate) fn set_old(&mut self, item: Item, old: Batch) -> bool {
        let Some(pile) = self.food.get_mut(&item) else { return false };
        pile.make_old(old)
    }

    /// Exchange what's in two slots, unless that would wear what isn't clothes, or be too heavy for a chest.
    pub fn swap(&mut self, a: usize, b: usize) {
        let fits = |from: usize, to: usize| self.at(from).is_none_or(|s| fits_in(to, s.0));
        if !fits(a, b) || !fits(b, a) {
            return;
        }
        match (a.checked_sub(CHEST_FROM), b.checked_sub(CHEST_FROM)) {
            (None, None) => {}
            (Some(a), Some(b)) => {
                if let Some(chest) = &mut self.chest {
                    chest.swap(a, b);
                }
                return;
            }
            (Some(_), None) => return self.swap_with_chest(b, a),
            (None, Some(_)) => return self.swap_with_chest(a, b),
        }
        self.slots.swap(a, b);
        self.worn.swap(a, b);
        self.bait.swap(a, b);
    }

    /// The same, for a slot of the player's and one of the open chest's.
    fn swap_with_chest(&mut self, own: usize, theirs: usize) {
        let Some(chest) = self.chest() else { return };
        let weight = |slot: usize| {
            self.at(slot).map_or(0.0, |(item, count)| Item::put_out(item).weight() * count as f32)
                + self.bait_weight(slot)
        };
        let heavier = weight(own) - weight(theirs);
        if heavier > 0.0 && chest.weight() + heavier > chest.holds + 0.001 {
            return;
        }
        let on_rods = [self.take_bait(own), self.take_bait(theirs)];
        let (put, taken) = (self.take_from(own, u32::MAX), self.take_from(theirs, u32::MAX));
        for (to, moved) in [(theirs, put), (own, taken)] {
            if let Some((item, batches, worn)) = moved {
                self.add_to(to, item, batches, worn);
            }
        }
        for (to, bait) in [theirs, own].into_iter().zip(on_rods) {
            self.set_bait(to, bait);
        }
    }

    /// Whether some of an item can be added to what's in a slot.
    fn accepts(&self, slot: usize, item: Item) -> bool {
        if let Some(i) = slot.checked_sub(CHEST_FROM) {
            return self.chest().is_some_and(|c| c.accepts(i, Item::put_out(item)));
        }
        fits_in(slot, item) && self.slots[slot].is_none_or(|s| s.0 == item && !item.is_single())
    }

    /// Move as much as that from a slot to another, or all of it, if it can be added there. Of torches, the one that
    /// has been used goes last.
    fn shift(&mut self, from: usize, to: usize, most: u32) {
        let Some((item, here)) = self.at(from) else { return };
        let count = here.min(most);
        if from == to || count == 0 || !self.accepts(to, item) {
            return;
        }
        match (from.checked_sub(CHEST_FROM), to.checked_sub(CHEST_FROM)) {
            (None, None) => {}
            (Some(from), Some(to)) => {
                if let Some(chest) = &mut self.chest {
                    chest.shift(from, to, count);
                }
                return;
            }
            (_, into) => {
                let count = if into.is_some() { count.min(self.room_in_chest(item)) } else { count };
                let bait = self.bait_weight(from);
                if into.is_some() && bait > 0.0 && bait + item.weight() > self.weight_left_in_chest() {
                    return;
                }
                let bait = self.take_bait(from);
                if let Some((item, batches, worn)) = self.take_from(from, count) {
                    self.add_to(to, item, batches, worn);
                    self.set_bait(to, bait);
                }
                return;
            }
        }
        self.slots[to].get_or_insert((item, 0)).1 += count;
        self.slots[from] = (here > count).then_some((item, here - count));
        if here == count {
            let uses = std::mem::take(&mut self.worn[from]);
            self.add_wear_in(to, uses);
            self.bait.swap(from, to);
        }
    }

    /// How many more of an item the open chest can hold.
    fn room_in_chest(&self, item: Item) -> u32 {
        // Not one less for rounding.
        let room = |chest: &Inventory| (chest.holds - chest.weight()) / Item::put_out(item).weight() + 0.01;
        self.chest().map_or(0, |chest| room(chest).max(0.0) as u32)
    }

    /// What the cursor holds.
    pub fn on_cursor(&self) -> Option<(Item, u32)> {
        self.slots[ON_CURSOR]
    }

    /// Take what's in a slot on the empty cursor, or half of it, rounded up. Instead of half a fishing rod, that's its bait.
    pub fn lift(&mut self, slot: usize, half: bool) {
        let count = self.at(slot).map_or(0, |s| s.1);
        if self.on_cursor().is_none() && !(half && self.lift_bait(slot)) {
            self.shift(slot, ON_CURSOR, if half { count.div_ceil(2) } else { count });
        }
    }

    /// Put what the cursor holds in a slot, or only one of it. It's exchanged for something else that's there,
    /// unless it's bait for a fishing rod, which goes on that.
    pub fn put_down(&mut self, slot: usize, one: bool) {
        let Some((item, count)) = self.on_cursor() else { return };
        if self.put_bait(slot, one) {
            return;
        }
        if self.accepts(slot, item) {
            self.shift(ON_CURSOR, slot, if one { 1 } else { count });
        } else {
            self.swap(ON_CURSOR, slot);
        }
    }

    /// Whether what the cursor holds can be spread to a slot, and to this many others.
    pub fn can_spread(&self, slot: usize, others: usize) -> bool {
        self.on_cursor().is_some_and(|(item, count)| {
            let has_room = slot < CHEST_FROM || self.room_in_chest(item) > 0;
            others < count as usize && has_room && self.accepts(slot, item)
        })
    }

    /// Put as much of what the cursor holds in each of some slots, or only one. The cursor keeps the rest.
    pub fn spread(&mut self, slots: &[usize], one: bool) {
        let Some((_, count)) = self.on_cursor() else { return };
        let each = if one { 1 } else { (count / slots.len().max(1) as u32).max(1) };
        for &slot in slots {
            self.shift(ON_CURSOR, slot, each);
        }
    }

    /// Add all there is of what the cursor holds to it.
    pub fn gather(&mut self) {
        let chest = if self.chest.is_some() { CHEST_FROM..CHEST_FROM + CHEST_SLOTS } else { 0..0 };
        for i in (0..ALL_SLOTS).chain(chest) {
            if self.at(i).map(|s| s.0) == self.on_cursor().map(|s| s.0) {
                self.shift(i, ON_CURSOR, u32::MAX);
            }
        }
    }

    /// Only what others see of it: what's in the hands, and what's worn.
    pub(crate) fn shown(&self) -> Self {
        let mut shown = Self { selected: self.selected, ..Self::default() };
        for i in [self.selected, OFF_HAND].into_iter().chain(CLOTHES_FROM..ALL_SLOTS) {
            (shown.slots[i], shown.worn[i], shown.bait[i]) = (self.slots[i], self.worn[i], self.bait[i]);
        }
        shown
    }

    /// Put what the cursor holds back in the slots, if there's room.
    pub(crate) fn clear_cursor(&mut self) {
        let Some((item, count)) = self.on_cursor() else { return };
        let same = self.find(item).filter(|_| !item.is_single());
        if let Some(to) = same.or_else(|| self.empty()) {
            self.shift(ON_CURSOR, to, count);
        }
    }

    /// Move what's in a slot to the hotbar, or from there to the rest: to more of the same, or else the first empty slot. If the
    /// hotbar is full, it trades places with what's in hand. Clothes are put on, unless others are, or taken off.
    /// With a chest open, it's moved into that, or out of it.
    pub fn send_across(&mut self, from: usize) {
        if self.chest.is_some() {
            return self.send_to_chest(from);
        }
        if from >= CLOTHES_FROM {
            let mut slots = (HOTBAR..SLOTS).chain(0..HOTBAR);
            if let Some(to) = slots.find(|&i| self.slots[i].is_none()) {
                self.swap(from, to);
            }
            return;
        }
        let worn_in = self.slots[from].and_then(|s| s.0.worn_in());
        if let Some(to) = worn_in.filter(|&i| self.slots[i].is_none()) {
            return self.swap(from, to);
        }
        let Some((item, count)) = self.slots[from] else { return };
        let to_hotbar = from >= HOTBAR;
        let mut there = if to_hotbar { 0..HOTBAR } else { HOTBAR..SLOTS };
        let is_same = |&i: &usize| self.slots[i].is_some_and(|s| s.0 == item) && !item.is_single();
        if let Some(to) = there.clone().find(is_same) {
            return self.shift(from, to, count);
        }
        let empty = there.find(|&i| self.slots[i].is_none());
        if let Some(to) = empty.or(to_hotbar.then_some(self.selected)) {
            self.swap(from, to);
        }
    }

    fn send_to_chest(&mut self, from: usize) {
        let Some((item, count)) = self.at(from) else { return };
        let out = from >= CHEST_FROM;
        let there = if out { 0..SLOTS } else { CHEST_FROM..CHEST_FROM + CHEST_SLOTS };
        let same = there.clone().find(|&i| self.at(i).is_some() && self.accepts(i, item));
        if let Some(to) = same.or_else(|| there.clone().find(|&i| self.at(i).is_none())) {
            self.shift(from, to, count);
        }
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    pub fn held(&self) -> Option<Item> {
        self.slots[self.selected].map(|s| s.0)
    }

    /// What's in the other hand.
    pub fn off_hand(&self) -> Option<Item> {
        self.slots[OFF_HAND].map(|s| s.0)
    }

    /// Whether it's in either hand.
    pub fn holds(&self, item: Item) -> bool {
        [self.held(), self.off_hand()].contains(&Some(item))
    }

    /// Exchange what's in the two hands.
    pub fn swap_hands(&mut self) {
        self.swap(self.selected, OFF_HAND);
    }

    /// Whether it's worn.
    pub fn wears(&self, clothes: Item) -> bool {
        clothes.worn_in().is_some_and(|i| self.slots[i].is_some_and(|s| s.0 == clothes))
    }

    /// Put on clothes or armor in hand, in exchange for what's worn there.
    pub(crate) fn put_on(&mut self, clothes: Item) {
        if let (Some(from), Some(to)) = (self.in_use(clothes), clothes.worn_in()) {
            self.swap(from, to);
        }
    }

    /// How much of the heat that a body would lose it does, with what's worn, 0 to 1.
    pub fn heat_lost(&self) -> f32 {
        1.0 - self.slots[CLOTHES_FROM..ARMOR].iter().flatten().map(|s| s.0.insulates()).sum::<f32>()
    }

    /// How much what's worn insulates, compared to the best clothes, 0 to 1.
    pub fn insulation(&self) -> f32 {
        (1.0 - self.heat_lost()) / FUR_CLOTHES.iter().map(|c| c.insulates()).sum::<f32>()
    }

    /// How much of what hits the player the armor that's worn keeps off, compared to the best armor, 0 to 1.
    pub fn protection(&self) -> f32 {
        let keeps_off = |armor: Item| 1.0 - armor.lets_through();
        let best = Metal::ALL.into_iter().map(|m| keeps_off(Item::Armor(m))).fold(0.0, f32::max);
        self.slots[ARMOR].map_or(0.0, |(armor, _)| keeps_off(armor) / best)
    }

    /// Wear clothes for a second. Returns whether any wore out.
    pub(crate) fn wear_clothes(&mut self) -> bool {
        let warm = |item: Item| item != Item::Skis;
        let worn = (CLOTHES_FROM..ARMOR).filter(|&i| self.slots[i].is_some_and(|s| warm(s.0))).collect::<Vec<_>>();
        worn.into_iter().fold(false, |tore, i| self.wear_in(i, 1) || tore)
    }

    /// Wear skis by this much, if they're worn. Returns whether they broke.
    pub(crate) fn wear_skis(&mut self, by: u32) -> bool {
        self.wears(Item::Skis) && self.wear_in(FEET, by)
    }

    /// What armor lets through of something that hits the player, which wears it by all of the damage. Also returns whether
    /// that was its last.
    pub(crate) fn take_hit(&mut self, damage: f32) -> (f32, bool) {
        let Some((armor, _)) = self.slots[ARMOR] else { return (damage, false) };
        (damage * armor.lets_through(), self.wear_in(ARMOR, (damage * 10.0).round() as u32))
    }

    /// Wear what's worn in a slot by this much. If that wears it out, it's gone, but for what remains of it, and another that's
    /// carried is put on. Returns whether it did.
    fn wear_in(&mut self, slot: usize, by: u32) -> bool {
        let Some((item, durability)) = self.slots[slot].and_then(|s| Some((s.0, s.0.durability()?))) else {
            return false;
        };
        self.worn[slot] += by;
        if self.worn[slot] < durability {
            return false;
        }
        (self.slots[slot], self.worn[slot]) = (None, 0);
        if let Some(spare) = self.find_carried(item) {
            self.swap(slot, spare);
        }
        if let Some(remains) = item.remains() {
            self.add(remains, 1);
        }
        true
    }

    /// Forget how often the tool that's being used has been, because it's going elsewhere. Returns it.
    pub(crate) fn take_wear(&mut self, tool: Item) -> u32 {
        self.in_use(tool).map_or(0, |i| std::mem::take(&mut self.worn[i]))
    }

    /// Take the tool or torch that's being used. Returns how often it has been.
    pub(crate) fn take_used(&mut self, tool: Item) -> Option<u32> {
        let uses = self.take_wear(tool);
        self.take(tool, 1).then_some(uses)
    }

    /// Light one of the torches or candles in a slot. It joins those that burn already. If there are none, it stays
    /// there, and the others go elsewhere. Returns whether there's one, and room.
    pub(crate) fn light_torch(&mut self, slot: usize) -> bool {
        let Some((unlit, count)) = self.slots[slot] else { return false };
        let Some((kind, false)) = unlit.torch() else { return false };
        let burning = kind.item(true);
        let (lit, empty) = (self.find(burning), self.empty());
        if lit.is_none() && count > 1 && empty.is_none() {
            return false;
        }
        let uses = self.take_used(unlit).unwrap_or(0);
        if lit.is_none() {
            let others = self.slots[slot].replace((burning, 1));
            if let Some(empty) = empty.filter(|_| others.is_some()) {
                self.slots[empty] = others;
            }
        } else {
            self.add(burning, 1);
        }
        self.add_wear(burning, uses);
        true
    }

    /// Put out all torches and candles.
    pub(crate) fn douse_torches(&mut self) {
        for i in 0..WITH_CURSOR {
            let Some((item, count)) = self.slots[i].filter(|s| s.0.put_out() != s.0) else { continue };
            let others = self.find(item.put_out()).filter(|_| i != ON_CURSOR);
            self.slots[i] = Some((item.put_out(), count));
            if let Some(to) = others {
                self.shift(i, to, count);
            }
        }
    }

    pub fn select(&mut self, i: usize) {
        if i < HOTBAR {
            self.selected = i;
        }
    }

    pub fn scroll(&mut self, by: i32) {
        self.selected = (self.selected as i32 + by % HOTBAR as i32).rem_euclid(HOTBAR as i32) as usize;
    }

    /// How many there are of what does for something in a recipe, all kinds together.
    pub fn count_for(&self, need: &Need) -> u32 {
        need.items().iter().map(|&item| self.count(item)).sum()
    }

    /// Whether there's enough of all that something takes.
    pub fn has(&self, needs: &[(Need, u32)]) -> bool {
        needs.iter().all(|(need, count)| self.count_for(need) >= *count)
    }

    pub fn can_craft(&self, recipe: &Recipe) -> bool {
        self.has(recipe.needs)
    }

    pub fn craft(&mut self, recipe: &Recipe) -> bool {
        if !self.can_craft(recipe) {
            return false;
        }
        for (need, count) in recipe.needs {
            let mut left = *count;
            for &item in need.items() {
                let taken = self.count(item).min(left);
                self.take(item, taken);
                left -= taken;
            }
        }
        self.add(recipe.makes.0, recipe.makes.1);
        true
    }

    /// As often as there's enough for, and room for what's made.
    pub fn craft_all(&mut self, recipe: &Recipe) {
        while self.craft(recipe) && self.has_room_for(recipe.makes.0) {}
    }

    /// Take something that's carried in hand: from the hotbar, or else it's moved there first. Returns whether there's any.
    pub fn take_in_hand(&mut self, item: Item) -> bool {
        if self.held() == Some(item) {
            return true;
        }
        let Some(from) = self.find_carried(item) else { return false };
        if from < HOTBAR {
            self.selected = from;
            return true;
        }
        // What's in hand only makes way if it has to.
        if self.held().is_some()
            && let Some(empty) = self.empty().filter(|&i| i < HOTBAR)
        {
            self.selected = empty;
        }
        self.swap(from, self.selected);
        true
    }
}

/// Whether something can be in a slot.
fn fits_in(slot: usize, item: Item) -> bool {
    !(CLOTHES_FROM..ALL_SLOTS).contains(&slot) || item.worn_in() == Some(slot)
}

/// What recipes are sorted into.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Group {
    #[default]
    Tools,
    Building,
    Home,
    Food,
    Clothes,
    Boats,
}

impl Group {
    pub const ALL: [Self; 6] = [Group::Tools, Group::Building, Group::Home, Group::Food, Group::Clothes, Group::Boats];

    pub fn name(self) -> &'static str {
        match self {
            Group::Tools => "tools",
            Group::Building => "building",
            Group::Home => "home",
            Group::Food => "food",
            Group::Clothes => "clothes",
            Group::Boats => "boats",
        }
    }
}

/// Something that a recipe takes.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Need {
    One(Item),
    /// Any of these, also some of each.
    Any(&'static Kinds),
}

/// Things that do for each other in recipes.
#[derive(PartialEq, Debug)]
pub struct Kinds {
    pub name: &'static str,
    /// Those that are used up first come first.
    pub items: &'static [Item],
}

impl Need {
    /// All that will do.
    pub fn items(&self) -> &[Item] {
        match self {
            Need::One(item) => std::slice::from_ref(item),
            Need::Any(kinds) => kinds.items,
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Need::One(item) => item.name(),
            Need::Any(kinds) => kinds.name,
        }
    }
}

static THICK_LOGS: Kinds = Kinds {
    name: "any thick log",
    items: &[
        Item::Block(Block::SpruceLog),
        Item::Block(Block::PineLog),
        Item::Block(Block::LarchLog),
        Item::Block(Block::DeadLog),
        Item::Block(Block::BirchLog),
    ],
};

static THIN_LOGS: Kinds = Kinds {
    name: "any thin log",
    items: &[
        Item::Block(Block::ThinBirchLog),
        Item::Block(Block::ThinSpruceLog),
        Item::Block(Block::ThinPineLog),
        Item::Block(Block::ThinLarchLog),
    ],
};

static PLANKS: Kinds = Kinds {
    name: "any planks",
    items: &[
        Item::Block(Block::Planks),
        Item::Block(Block::PinePlanks),
        Item::Block(Block::LarchPlanks),
        Item::Block(Block::DeadPlanks),
        Item::Block(Block::BirchPlanks),
    ],
};

static STONES: Kinds = Kinds {
    name: "any stone",
    items: &[
        Item::Block(Block::Stone),
        Item::Block(Block::Granite),
        Item::Block(Block::Slate),
        Item::Block(Block::Limestone),
    ],
};

/// Those that fires take too.
pub(crate) static BURNT: [&Kinds; 3] = [&THICK_LOGS, &THIN_LOGS, &STONES];

#[derive(Clone, Copy)]
pub struct Recipe {
    pub group: Group,
    pub makes: (Item, u32),
    pub needs: &'static [(Need, u32)],
}

impl Recipe {
    /// What it makes, and all that it can be made of.
    pub fn items(&self) -> impl Iterator<Item = Item> + use<> {
        self.needs.iter().flat_map(|(need, _)| need.items()).copied().chain([self.makes.0])
    }
}

const CLAY_BRICKS: Item = Item::Block(Block::ClayBricks);
const AXLE: Item = Item::Block(Block::Axle);
const STEEL: Item = Item::Ingot(Metal::Steel);
const STONE_BRICKS: Item = Item::Block(Block::StoneBricks);
const THATCH: Item = Item::Block(Block::Thatch);

/// The tools of a metal.
macro_rules! metal_tools {
    ($metal:ident: $($tool:ident)*) => {
        [$(Recipe {
            group: Group::Tools,
            makes: (Item::Tool(Tool::$tool, Metal::$metal), 1),
            needs: &[(One(Item::Stick), Tool::$tool.sticks()), (One(Item::Ingot(Metal::$metal)), Tool::$tool.ingots())],
        }),*]
    };
    ($metal:ident) => {
        metal_tools!($metal: Axe Pick Shovel Hoe Spear Knife Sword)
    };
}

const METAL_TOOLS: [[Recipe; Tool::ALL.len()]; Metal::ALL.len()] =
    [metal_tools!(Copper), metal_tools!(Iron), metal_tools!(Steel), metal_tools!(Titanium), metal_tools!(Mystery)];

/// What each kind of log is cut up into, and how much of it one gives.
macro_rules! from_logs {
    ($($log:ident: $count:literal $makes:ident)*) => {
        &[$(Recipe {
            group: Group::Building,
            makes: (Item::Block(Block::$makes), $count),
            needs: &[(One(Item::Block(Block::$log)), 1)],
        }),*]
    };
}

const PLANKS_FROM_LOGS: &[Recipe] = from_logs!(
    SpruceLog: 4 Planks
    PineLog: 4 PinePlanks
    LarchLog: 4 LarchPlanks
    BirchLog: 4 BirchPlanks
    DeadLog: 4 DeadPlanks
    ThinSpruceLog: 2 Planks
    ThinPineLog: 2 PinePlanks
    ThinLarchLog: 2 LarchPlanks
    ThinBirchLog: 2 BirchPlanks
);

/// As much as of planks.
const SHINGLES_FROM_LOGS: &[Recipe] = from_logs!(
    SpruceLog: 4 Shingles
    PineLog: 4 PineShingles
    LarchLog: 4 LarchShingles
    BirchLog: 4 BirchShingles
    DeadLog: 4 DeadShingles
    ThinSpruceLog: 2 Shingles
    ThinPineLog: 2 PineShingles
    ThinLarchLog: 2 LarchShingles
    ThinBirchLog: 2 BirchShingles
);

/// What's made of planks or shingles, of those of each wood.
macro_rules! of_each_wood {
    ($group:ident $count:literal, $made:ident, $planks:ident $n:literal $(, $item:ident $of_it:literal)*) => {
        Recipe {
            group: Group::$group,
            makes: (Item::Block(Block::$made), $count),
            needs: &[(One(Item::Block(Block::$planks)), $n) $(, (One(Item::$item), $of_it))*],
        }
    };
    (
        $group:ident $count:literal [$spruce:ident $pine:ident $larch:ident $birch:ident $dead:ident]:
        planks $n:literal $(, $item:ident $of_it:literal)?
    ) => {
        [
            of_each_wood!($group $count, $spruce, Planks $n $(, $item $of_it)?),
            of_each_wood!($group $count, $pine, PinePlanks $n $(, $item $of_it)?),
            of_each_wood!($group $count, $larch, LarchPlanks $n $(, $item $of_it)?),
            of_each_wood!($group $count, $birch, BirchPlanks $n $(, $item $of_it)?),
            of_each_wood!($group $count, $dead, DeadPlanks $n $(, $item $of_it)?),
        ]
    };
    ($group:ident $count:literal [$spruce:ident $pine:ident $larch:ident $birch:ident $dead:ident]: shingles $n:literal) => {
        [
            of_each_wood!($group $count, $spruce, Shingles $n),
            of_each_wood!($group $count, $pine, PineShingles $n),
            of_each_wood!($group $count, $larch, LarchShingles $n),
            of_each_wood!($group $count, $birch, BirchShingles $n),
            of_each_wood!($group $count, $dead, DeadShingles $n),
        ]
    };
}

const WOODEN: [[Recipe; Wood::ALL.len()]; 16] = [
    of_each_wood!(Building 4 [Stairs PineStairs LarchStairs BirchStairs DeadStairs]: planks 3),
    of_each_wood!(Building 2 [Slab PineSlab LarchSlab BirchSlab DeadSlab]: planks 1),
    of_each_wood!(Building 1 [Door PineDoor LarchDoor BirchDoor DeadDoor]: planks 3),
    of_each_wood!(Building 1 [Trapdoor PineTrapdoor LarchTrapdoor BirchTrapdoor DeadTrapdoor]: planks 2),
    of_each_wood!(Building 1 [Flap PineFlap LarchFlap BirchFlap DeadFlap]: planks 2, Rawhide 1),
    of_each_wood!(Building 1 [Window PineWindow LarchWindow BirchWindow DeadWindow]: planks 2, Rawhide 1),
    of_each_wood!(Building 3 [Ladder PineLadder LarchLadder BirchLadder DeadLadder]: planks 3, Fiber 3),
    of_each_wood!(Building 2 [Fence PineFence LarchFence BirchFence DeadFence]: planks 1, Stick 2),
    of_each_wood!(Building 1 [Gate PineGate LarchGate BirchGate DeadGate]: planks 2, Stick 2),
    of_each_wood!(Home 1 [Crate PineCrate LarchCrate BirchCrate DeadCrate]: planks 4, Stick 2),
    of_each_wood!(Home 1 [Chest PineChest LarchChest BirchChest DeadChest]: planks 6, Fiber 4),
    of_each_wood!(Home 1 [Table PineTable LarchTable BirchTable DeadTable]: planks 2, Stick 4),
    of_each_wood!(Home 1 [Shelf PineShelf LarchShelf BirchShelf DeadShelf]: planks 2, Stick 2),
    of_each_wood!(Home 1 [Rack PineRack LarchRack BirchRack DeadRack]: planks 2, Fiber 2),
    of_each_wood!(Home 1 [Chair PineChair LarchChair BirchChair DeadChair]: planks 2, Stick 2),
    of_each_wood!(Home 2 [Sign PineSign LarchSign BirchSign DeadSign]: planks 1, Stick 1),
];

const OF_SHINGLES: [[Recipe; Wood::ALL.len()]; 2] = [
    of_each_wood!(Building 4 [ShingleStairs PineShingleStairs LarchShingleStairs BirchShingleStairs DeadShingleStairs]: shingles 3),
    of_each_wood!(Building 2 [ShingleSlab PineShingleSlab LarchShingleSlab BirchShingleSlab DeadShingleSlab]: shingles 1),
];

/// The armor of each metal.
macro_rules! armor {
    ($($metal:ident)*) => {
        [$(Recipe {
            group: Group::Clothes,
            makes: (Item::Armor(Metal::$metal), 1),
            needs: &[(One(Item::Ingot(Metal::$metal)), 5), (One(Item::Leather), 1)],
        }),*]
    };
}

const METAL_ARMOR: [Recipe; Metal::ALL.len()] = armor!(Copper Iron Steel Titanium Mystery);

pub const RECIPES: &[Recipe] = &{
    let parts = [
        PLANKS_FROM_LOGS,
        WOODEN.as_flattened(),
        SHINGLES_FROM_LOGS,
        OF_SHINGLES.as_flattened(),
        SIMPLE,
        METAL_TOOLS.as_flattened(),
        &METAL_ARMOR,
    ];
    const COUNT: usize = PLANKS_FROM_LOGS.len()
        + WOODEN.as_flattened().len()
        + SHINGLES_FROM_LOGS.len()
        + OF_SHINGLES.as_flattened().len()
        + SIMPLE.len()
        + METAL_TOOLS.as_flattened().len()
        + METAL_ARMOR.len();
    let mut all = [SIMPLE[0]; COUNT];
    let (mut i, mut part) = (0, 0);
    while part < parts.len() {
        let mut j = 0;
        while j < parts[part].len() {
            all[i] = parts[part][j];
            (i, j) = (i + 1, j + 1);
        }
        part += 1;
    }
    all
};

/// All but planks and shingles, what comes in each kind of them, and the tools and armor of metal.
const SIMPLE: &[Recipe] = &[
    Recipe { group: Group::Tools, makes: (Item::Stick, 2), needs: &[(Any(&PLANKS), 1)] },
    Recipe { group: Group::Tools, makes: (Item::Fiber, 1), needs: &[(One(Item::Reeds), 1)] },
    // By scraping the hair off.
    Recipe { group: Group::Tools, makes: (Item::Hide, 1), needs: &[(One(Item::Fur), 1)] },
    Recipe { group: Group::Tools, makes: (Item::Rock, 4), needs: &[(Any(&STONES), 1)] },
    Recipe { group: Group::Tools, makes: (Item::Rock, 1), needs: &[(One(Item::Block(Block::Gravel)), 1)] },
    Recipe {
        group: Group::Tools,
        makes: (Item::Hatchet, 1),
        needs: &[(One(Item::Stick), 2), (One(Item::Fiber), 3), (One(Item::Rock), 2)],
    },
    Recipe {
        group: Group::Tools,
        makes: (Item::Shovel, 1),
        needs: &[(One(Item::Stick), 2), (One(Item::Fiber), 3), (One(Item::Rock), 2)],
    },
    Recipe {
        group: Group::Tools,
        makes: (Item::Hoe, 1),
        needs: &[(One(Item::Stick), 2), (One(Item::Fiber), 3), (One(Item::Rock), 2)],
    },
    Recipe {
        group: Group::Tools,
        makes: (Item::Pick, 1),
        needs: &[(One(Item::Stick), 2), (One(Item::Fiber), 3), (One(Item::Rock), 4)],
    },
    Recipe {
        group: Group::Home,
        makes: (Item::Block(Block::Campfire), 1),
        needs: &[(One(Item::Rock), 4), (One(Item::Stick), 3)],
    },
    Recipe {
        group: Group::Building,
        makes: (Item::Block(Block::PackedSnow), 1),
        needs: &[(One(Item::Block(Block::Snow1)), 8)],
    },
    Recipe { group: Group::Tools, makes: (TORCH, 1), needs: &[(One(Item::BirchBark), 1), (One(Item::Stick), 1)] },
    Recipe { group: Group::Tools, makes: (CANDLE, 6), needs: &[(One(Item::Wax), 1), (One(Item::Linen), 1)] },
    Recipe { group: Group::Tools, makes: (TALLOW_CANDLE, 6), needs: &[(One(Item::Fat), 1), (One(Item::Linen), 1)] },
    Recipe { group: Group::Tools, makes: (Item::Spear, 1), needs: &[(One(Item::Stick), 3), (One(Item::Rock), 1)] },
    Recipe {
        group: Group::Tools,
        makes: (Item::Knife, 1),
        needs: &[(One(Item::Stick), 1), (One(Item::Fiber), 1), (One(Item::Rock), 1)],
    },
    Recipe { group: Group::Tools, makes: (Item::Bow, 1), needs: &[(One(Item::Stick), 3), (One(Item::Rawhide), 1)] },
    Recipe {
        group: Group::Tools,
        makes: (Item::Arrow, 4),
        needs: &[(One(Item::Rock), 1), (One(Item::Stick), 1), (One(Item::Feather), 1)],
    },
    Recipe {
        group: Group::Tools,
        makes: (Item::FishingRod, 1),
        needs: &[(One(Item::Stick), 2), (One(Item::Fiber), 4)],
    },
    Recipe {
        group: Group::Tools,
        makes: (Item::Sled, 1),
        needs: &[(Any(&PLANKS), 4), (One(Item::Stick), 6), (One(Item::Fiber), 6)],
    },
    Recipe {
        group: Group::Tools,
        makes: (Item::Saddle, 1),
        needs: &[(One(Item::Leather), 4), (One(Item::Stick), 2), (One(Item::Fiber), 2)],
    },
    Recipe {
        group: Group::Tools,
        makes: (Item::Cart, 1),
        needs: &[(Any(&PLANKS), 6), (One(Item::Ingot(Metal::Copper)), 2)],
    },
    // The engine that goes in it is made by itself.
    Recipe {
        group: Group::Tools,
        makes: (Item::EngineCar, 1),
        needs: &[(Any(&PLANKS), 6), (One(Item::Ingot(Metal::Steel)), 6)],
    },
    Recipe {
        group: Group::Tools,
        makes: (Item::TrainCar, 1),
        needs: &[(Any(&PLANKS), 10), (One(Item::Ingot(Metal::Steel)), 2)],
    },
    Recipe {
        group: Group::Building,
        makes: (Item::Block(Block::Rails), 4),
        needs: &[(Any(&PLANKS), 2), (One(Item::Stick), 4)],
    },
    Recipe {
        group: Group::Building,
        makes: (Item::Block(Block::CopperRails), 4),
        needs: &[(One(Item::Ingot(Metal::Copper)), 1), (One(Item::Stick), 4)],
    },
    Recipe {
        group: Group::Building,
        makes: (Item::Block(Block::IronRails), 4),
        needs: &[(One(Item::Ingot(Metal::Iron)), 1), (One(Item::Stick), 4)],
    },
    Recipe {
        group: Group::Building,
        makes: (Item::Block(Block::SteelRails), 4),
        needs: &[(One(Item::Ingot(Metal::Steel)), 1), (One(Item::Stick), 4)],
    },
    Recipe { group: Group::Building, makes: (Item::Block(Block::Axle), 4), needs: &[(Any(&THICK_LOGS), 1)] },
    Recipe {
        group: Group::Building,
        makes: (Item::Block(Block::WaterWheel), 1),
        needs: &[(Any(&PLANKS), 8), (One(Item::Stick), 8), (One(Item::Ingot(Metal::Iron)), 1)],
    },
    Recipe {
        group: Group::Building,
        makes: (Item::Block(Block::Windmill), 1),
        needs: &[(Any(&PLANKS), 6), (One(Item::Stick), 8), (One(Item::Linen), 4), (One(Item::Ingot(Metal::Iron)), 1)],
    },
    Recipe {
        group: Group::Building,
        makes: (Item::Block(Block::SmallEngine), 1),
        needs: &[(One(STEEL), 4), (One(AXLE), 1)],
    },
    Recipe {
        group: Group::Building,
        makes: (Item::Block(Block::MediumEngine), 1),
        needs: &[(One(STEEL), 10), (One(AXLE), 1)],
    },
    Recipe {
        group: Group::Building,
        makes: (Item::Block(Block::LargeEngine), 1),
        needs: &[(One(STEEL), 24), (One(AXLE), 1)],
    },
    Recipe { group: Group::Building, makes: (Item::Block(Block::ClayStairs), 4), needs: &[(One(CLAY_BRICKS), 3)] },
    Recipe { group: Group::Building, makes: (Item::Block(Block::ClaySlab), 2), needs: &[(One(CLAY_BRICKS), 1)] },
    Recipe { group: Group::Building, makes: (Item::Block(Block::ClayWall), 2), needs: &[(One(CLAY_BRICKS), 1)] },
    Recipe { group: Group::Building, makes: (Item::Block(Block::StoneStairs), 4), needs: &[(One(STONE_BRICKS), 3)] },
    Recipe { group: Group::Building, makes: (Item::Block(Block::StoneSlab), 2), needs: &[(One(STONE_BRICKS), 1)] },
    Recipe { group: Group::Building, makes: (Item::Block(Block::StoneWall), 2), needs: &[(One(STONE_BRICKS), 1)] },
    Recipe { group: Group::Building, makes: (Item::Block(Block::Thatch), 1), needs: &[(One(Item::Reeds), 3)] },
    Recipe { group: Group::Building, makes: (Item::Block(Block::ThatchStairs), 4), needs: &[(One(THATCH), 3)] },
    Recipe { group: Group::Building, makes: (Item::Block(Block::ThatchSlab), 2), needs: &[(One(THATCH), 1)] },
    Recipe {
        group: Group::Home,
        makes: (Item::Block(Block::Mill), 1),
        needs: &[(Any(&STONES), 2), (One(Item::Stick), 1)],
    },
    Recipe { group: Group::Home, makes: (Item::Block(Block::StoneChest), 1), needs: &[(Any(&STONES), 4)] },
    Recipe { group: Group::Home, makes: (Item::Block(Block::StoneCrate), 1), needs: &[(Any(&STONES), 4)] },
    Recipe {
        group: Group::Home,
        makes: (Item::Block(Block::Bellows), 1),
        needs: &[(Any(&PLANKS), 3), (One(Item::Leather), 2)],
    },
    Recipe { group: Group::Home, makes: (Item::Block(Block::Cast), 1), needs: &[(One(Item::Block(Block::Clay)), 1)] },
    Recipe { group: Group::Home, makes: (Item::UnfiredPot, 1), needs: &[(One(Item::Block(Block::Clay)), 2)] },
    Recipe { group: Group::Home, makes: (Item::Bucket, 1), needs: &[(One(Item::Ingot(Metal::Copper)), 2)] },
    Recipe { group: Group::Tools, makes: (Item::Shears, 1), needs: &[(One(Item::Ingot(Metal::Copper)), 2)] },
    Recipe {
        group: Group::Home,
        makes: (Item::Block(Block::Beehive), 1),
        needs: &[(Any(&PLANKS), 4), (One(Item::Fiber), 4)],
    },
    Recipe {
        group: Group::Home,
        makes: (Item::Block(Block::Bed), 1),
        needs: &[(Any(&PLANKS), 3), (One(Item::Fiber), 6)],
    },
    Recipe {
        group: Group::Home,
        makes: (Item::Block(Block::SmallBed), 1),
        needs: &[(Any(&PLANKS), 1), (One(Item::Fiber), 4)],
    },
    Recipe {
        group: Group::Home,
        makes: (Item::Block(Block::LargeBed), 1),
        needs: &[(Any(&PLANKS), 2), (One(Item::Fiber), 12)],
    },
    Recipe { group: Group::Home, makes: (Item::Block(Block::Rug), 2), needs: &[(One(Item::Fur), 1)] },
    Recipe { group: Group::Clothes, makes: (Item::LeatherHat, 1), needs: &[(One(Item::Leather), 1)] },
    Recipe { group: Group::Clothes, makes: (Item::LeatherCoat, 1), needs: &[(One(Item::Leather), 3)] },
    Recipe { group: Group::Clothes, makes: (Item::LeatherTrousers, 1), needs: &[(One(Item::Leather), 2)] },
    Recipe { group: Group::Clothes, makes: (Item::LeatherBoots, 1), needs: &[(One(Item::Leather), 1)] },
    Recipe { group: Group::Clothes, makes: (Item::Linen, 1), needs: &[(One(Item::Flax), 2)] },
    Recipe { group: Group::Clothes, makes: (Item::LinenHat, 1), needs: &[(One(Item::Linen), 1)] },
    Recipe { group: Group::Clothes, makes: (Item::LinenShirt, 1), needs: &[(One(Item::Linen), 3)] },
    Recipe { group: Group::Clothes, makes: (Item::LinenTrousers, 1), needs: &[(One(Item::Linen), 2)] },
    Recipe { group: Group::Clothes, makes: (Item::LinenShoes, 1), needs: &[(One(Item::Linen), 1)] },
    Recipe { group: Group::Clothes, makes: (Item::WoolHat, 1), needs: &[(One(Item::Wool), 1)] },
    Recipe { group: Group::Clothes, makes: (Item::WoolSweater, 1), needs: &[(One(Item::Wool), 3)] },
    Recipe { group: Group::Clothes, makes: (Item::WoolTrousers, 1), needs: &[(One(Item::Wool), 2)] },
    Recipe { group: Group::Clothes, makes: (Item::FeltBoots, 1), needs: &[(One(Item::Wool), 1)] },
    Recipe { group: Group::Clothes, makes: (Item::FurHat, 1), needs: &[(One(Item::Fur), 1)] },
    Recipe { group: Group::Clothes, makes: (Item::FurCoat, 1), needs: &[(One(Item::Fur), 3)] },
    Recipe { group: Group::Clothes, makes: (Item::FurTrousers, 1), needs: &[(One(Item::Fur), 2)] },
    Recipe { group: Group::Clothes, makes: (Item::FurBoots, 1), needs: &[(One(Item::Fur), 1)] },
    Recipe { group: Group::Clothes, makes: (Item::Skis, 1), needs: &[(Any(&PLANKS), 2), (One(Item::Fiber), 4)] },
    Recipe { group: Group::Boats, makes: (Item::Keel, 2), needs: &[(Any(&THICK_LOGS), 1)] },
    Recipe { group: Group::Boats, makes: (Item::Ribs, 1), needs: &[(One(Item::Stick), 3), (One(Item::Fiber), 1)] },
    Recipe { group: Group::Boats, makes: (Item::HidePanel, 2), needs: &[(One(Item::Hide), 1), (One(Item::Fiber), 2)] },
    Recipe { group: Group::Boats, makes: (Item::WoodPanel, 1), needs: &[(Any(&PLANKS), 1), (One(Item::Fiber), 1)] },
    Recipe { group: Group::Boats, makes: (Item::Seat, 1), needs: &[(Any(&PLANKS), 1), (One(Item::Stick), 2)] },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_stack_is_taken_from() {
        let mut inventory = Inventory::default();
        inventory.add(Item::Stick, 8);
        inventory.lift(0, true);
        inventory.put_down(20, false);
        let mut take = |most| {
            let (item, batches, _) = inventory.take_from(20, most).expect("there are some");
            (item, batches.iter().map(|b| b.count).sum::<u32>(), inventory.slots()[20], inventory.slots()[0])
        };
        let rest = Some((Item::Stick, 4));
        assert_eq!(take(1), (Item::Stick, 1, Some((Item::Stick, 3)), rest));
        assert_eq!(take(u32::MAX), (Item::Stick, 3, None, rest));
    }

    #[test]
    fn a_chest_holds_many_kinds_up_to_a_weight() {
        let planks = Item::Block(Block::Planks);
        let mut inventory = Inventory { chest: Some(Box::new(Inventory::of_chest())), ..Inventory::default() };
        for (item, count) in [(Item::Stick, 20), (Item::Rock, 5), (Item::Hatchet, 2), (planks, 50)] {
            inventory.add(item, count);
        }
        (0..5).for_each(|slot| inventory.send_across(slot));
        let hatchet = Some((Item::Hatchet, 1));
        // Sticks, rocks and hatchets weigh 3.96.
        let held = [Some((Item::Stick, 20)), Some((Item::Rock, 5)), hatchet, hatchet, Some((planks, 6))];
        assert_eq!([0, 1, 2, 3, 4].map(|i| inventory.at(CHEST_FROM + i)), held);
        assert!(inventory.count(planks) == 44 && inventory.chest().unwrap().weight() <= CHEST_HOLDS);
        // Nor by swapping, but that's fine for something lighter.
        inventory.swap(4, CHEST_FROM);
        assert_eq!(inventory.at(CHEST_FROM), held[0]);
        inventory.add(Item::Salt, 3);
        inventory.swap(0, CHEST_FROM);
        assert_eq!((inventory.at(CHEST_FROM), inventory.at(0)), (Some((Item::Salt, 3)), held[0]));
        // Back out.
        (0..5).for_each(|i| inventory.send_across(CHEST_FROM + i));
        assert!((0..CHEST_SLOTS).all(|i| inventory.at(CHEST_FROM + i).is_none()));
        assert_eq!((inventory.count(planks), inventory.count(Item::Hatchet)), (50, 2));
    }

    #[test]
    fn each_kind_of_log_gives_its_own_planks() {
        for log in THICK_LOGS.items.iter().chain(THIN_LOGS.items) {
            let mut inventory = Inventory::default();
            inventory.add(*log, 1);
            let makeable = |r: &&Recipe| inventory.can_craft(r) && PLANKS.items.contains(&r.makes.0);
            let made: Vec<_> = RECIPES.iter().filter(makeable).map(|r| r.makes.0.name()).collect();
            let wood = log.name().trim_start_matches("thin ").trim_end_matches(" log");
            let wood = if wood == "dead" { "weathered" } else { wood };
            assert_eq!(made, [format!("{wood} planks")], "{log:?}");
        }
    }

    #[test]
    fn fur_is_scraped_into_hide_for_good() {
        let mut inventory = Inventory::default();
        inventory.add(Item::Fur, 1);
        assert!(inventory.craft(RECIPES.iter().find(|r| r.makes.0 == Item::Hide).unwrap()));
        assert_eq!([Item::Fur, Item::Hide].map(|item| inventory.count(item)), [0, 1]);
        assert!(RECIPES.iter().all(|r| r.makes.0 != Item::Fur));
    }

    #[test]
    fn what_takes_planks_takes_some_of_each_kind() {
        let sled = RECIPES.iter().find(|r| r.makes.0 == Item::Sled).unwrap();
        let mut inventory = Inventory::default();
        for item in [Item::Stick, Item::Fiber] {
            inventory.add(item, 6);
        }
        for block in [Block::BirchPlanks, Block::LarchPlanks, Block::DeadPlanks] {
            inventory.add(Item::Block(block), 1);
        }
        assert!(!inventory.can_craft(sled));
        inventory.add(Item::Block(Block::PinePlanks), 1);
        assert!(inventory.craft(sled) && PLANKS.items.iter().all(|&planks| inventory.count(planks) == 0));
    }

    fn armored(metal: Metal) -> Inventory {
        let mut inventory = Inventory::default();
        inventory.add(Item::Armor(metal), 1);
        inventory.send_across(0);
        assert!(inventory.wears(Item::Armor(metal)));
        inventory
    }

    #[test]
    fn a_second_knife_takes_one_in_each_hand() {
        let copper = Item::Tool(Tool::Knife, Metal::Copper);
        for (held, off_hand, second) in [
            (Some(Item::Knife), Some(copper), Some(copper)),
            (Some(Item::Knife), Some(Item::Knife), Some(Item::Knife)),
            (Some(Item::Knife), None, None),
            (Some(Item::Knife), Some(Item::Hatchet), None),
            (Some(Item::Spear), Some(Item::Knife), None),
            (None, Some(Item::Knife), None),
        ] {
            let mut inventory = Inventory::default();
            for (slot, item) in [(0, held), (OFF_HAND, off_hand)] {
                assert!(item.is_none_or(|item| inventory.put(slot, item, 1)));
            }
            assert_eq!(inventory.second_knife(), second, "{held:?} and {off_hand:?}");
        }
    }

    #[test]
    fn armor_that_wears_out_leaves_an_ingot_and_makes_way_for_a_spare() {
        let armor = Item::Armor(Metal::Copper);
        let mut inventory = armored(Metal::Copper);
        // In hand, and not what's hit.
        inventory.add(armor, 1);
        // As a wolf bites.
        assert_eq!((1..=1000).find(|_| inventory.take_hit(16.0).1), Some(600));
        assert!(inventory.wears(armor) && inventory.condition_in(ARMOR) == Some(1.0));
        assert_eq!((inventory.count(armor), inventory.count(Item::Ingot(Metal::Copper))), (1, 1));
    }

    #[test]
    fn armor_wears_by_the_damage_before_it_takes_any_off() {
        let wears = |metal: Metal, damage: f32| {
            let mut inventory = armored(metal);
            inventory.take_hit(damage);
            inventory.worn()[ARMOR]
        };
        // A sting, a wolf and a bear, and what hardly hurts.
        assert_eq!([3.0, 16.0, 25.0, 0.1].map(|damage| wears(Metal::Copper, damage)), [30, 160, 250, 1]);
        assert_eq!(wears(Metal::Steel, 25.0), 250);
        let lasts = |metal| Item::Armor(metal).durability().unwrap();
        assert!(Metal::ALL.windows(2).all(|m| lasts(m[1]) == 2 * lasts(m[0])));
    }

    #[test]
    fn skis_and_boots_trade_places_and_skis_only_wear_by_themselves() {
        let mut inventory = Inventory::default();
        for item in [Item::FurBoots, Item::Skis] {
            inventory.add(item, 1);
        }
        inventory.put_on(Item::FurBoots);
        inventory.put_on(Item::Skis);
        assert!(inventory.wears(Item::Skis) && inventory.slots()[1] == Some((Item::FurBoots, 1)));
        inventory.wear_clothes();
        assert_eq!(inventory.worn()[FEET], 0);
        assert!(!inventory.wear_skis(5) && inventory.worn()[FEET] == 5);
        inventory.put_on(Item::FurBoots);
        assert!(inventory.wears(Item::FurBoots) && !inventory.wear_skis(5));
        assert_eq!(inventory.condition_in(FEET), Some(1.0));
    }

    #[test]
    fn armor_is_worn_with_all_clothes_and_is_not_warm() {
        let mut inventory = armored(Metal::Iron);
        let bare = inventory.heat_lost();
        for item in FUR_CLOTHES {
            inventory.add(item, 1);
            inventory.send_across(0);
        }
        assert!(FUR_CLOTHES.into_iter().all(|c| inventory.wears(c)) && inventory.wears(Item::Armor(Metal::Iron)));
        assert_eq!(bare, 1.0);
        // The cold wears only clothes.
        inventory.wear_clothes();
        assert!(inventory.condition_in(ARMOR) == Some(1.0) && inventory.condition_in(CLOTHES_FROM) < Some(1.0));
    }
}
