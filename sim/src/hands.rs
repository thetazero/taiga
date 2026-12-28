//! What the player does with their hands: dig, till, pick, place, eat, grind grain, pump bellows and tend fires and engines.

use crate::bees::out_of_combs;
use crate::block::Stairs;
use crate::blows::{Arm, Blow, Moved, Owes, SWING, go_on};
use crate::boats::BoatPart;
use crate::chunk::HEIGHT;
use crate::deeds::{Deed, Finds, Use};
use crate::engines::Engine;
use crate::food::{ARMFUL, Batch, HANDFUL, Holder};
use crate::heat::SIDES;
use crate::item::{ICE, Inventory, Item};
use crate::litter::Litter;
use crate::metal::{Metal, Tool};
use crate::noise::place_hash;
use crate::places::same;
use crate::players::Motion;
use crate::shape::Part;
use crate::sleds::{SledKind, SledPart};
use crate::sound::Material;
use crate::tame::AnimalClick;
use crate::vitals::Vitals;
use crate::{Block, Bush, Input, OpenChest, Sim, Sound, Sown, TICK};
use glam::{IVec3, Vec3};
use serde::{Deserialize, Serialize};
use std::f32::consts::PI;

/// How far the player can reach, in blocks.
pub(crate) const REACH: f32 = 5.0;
/// Seconds between blocks placed while the button is held.
const PLACE_INTERVAL: f32 = 0.14;
/// Seconds the button is held before more is taken out of a crate or off a rack, so that a click isn't.
const TAKE_MORE: f32 = 0.4;
/// Seconds between hits.
pub(crate) const HIT_INTERVAL: f32 = 0.5;
/// Seconds between the sounds of digging, and the least from one to that of something breaking.
pub(crate) const DIG_SOUND: f32 = 0.25;
const BREAK_SOUND: f32 = 0.1;
/// How much flour dough takes, for one flatbread. A grain gives one.
pub(crate) const FLOUR_PER_DOUGH: u32 = 2;
/// Seconds between grains ground while the button is held: one to each swing of the arm.
const GRIND_INTERVAL: f32 = SWING;
/// Seconds that the button is held to eat a piece of food, after how many of them it's chewed, and how long that takes each
/// time, as it sounds.
pub(crate) const EAT_TIME: f32 = 1.0;
/// How many kcal of small things, like berries, are eaten at once, and how many of them at most.
const MOUTHFUL: (f32, f32) = (500.0, 5.0);
const CHEW_FROM: f32 = 0.25;
const CHEW_TIME: f32 = 0.2;
const CHEWS: f32 = 3.0;
/// Seconds that it takes to raise a hand to the mouth, and to lower it.
const TO_MOUTH: f32 = 0.2;
const FROM_MOUTH: f32 = 0.3;
/// The most a campfire holds, in seconds: more than a night.
pub const MAX_FUEL: f32 = 960.0;

#[derive(Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hands {
    digging: Option<IVec3>,
    /// How far along that is, 0 to 1.
    pub progress: f32,
    /// The tool it's being dug with, if that helps.
    with: Option<Item>,
    /// The tool that what's being dug can't be dug without, if it's not in hand, or what lights the campfire or
    /// engine that's being used.
    pub needs: Option<Item>,
    /// Whether the button was down.
    pub(crate) use_held: bool,
    pub(crate) until_next_use: f32,
    /// What the other button is for.
    pub(crate) arm: Arm,
    /// The crate or rack that things are being taken from, for as long as the button is held.
    taking_from: Option<Holder>,
    /// Whether a crate was put on a sled or in a boat or taken out, or a sled or part of a boat taken, for as long as
    /// the button is held.
    lifted: bool,
    /// For a client: the same as the server has it, which lifts what's on sleds and in boats.
    #[serde(skip)]
    pub(crate) lifted_there: bool,
    /// For a client: what the server has them dig, which is how it digs what's `only_dug_there`.
    #[serde(skip)]
    pub(crate) dug_there: Option<(IVec3, f32)>,
    /// For a client: whether the button was pressed for something other than placing. Then nothing is placed for as long as
    /// it's held.
    #[serde(skip)]
    pub(crate) is_taken: bool,
    /// How often the arm has swung for what the player's client can't foresee.
    pub(crate) surprises: u8,
    /// Whether a birch was peeled, for as long as the button is held.
    peeled: bool,
    /// Whether something was picked, for as long as the button is held: more is, but nothing is placed there.
    picking: bool,
    /// Whether an animal was fed, for as long as the button is held: it gets more.
    pub(crate) feeding: bool,
    /// What's being eaten, and for how many seconds it has been.
    eating: Option<(Item, f32)>,
    /// Whether the button was pressed to eat. Then it does nothing else for as long as it's held.
    pressed_to_eat: bool,
    /// Whether what's eaten, or last was, is in the off-hand.
    pub eats_from_off_hand: bool,
    /// How far that hand is raised to the mouth, 0 to 1, at the last tick and at this one.
    at_mouth: [f32; 2],
    /// How soon the player's client can say that they hit, throw or shoot again.
    pub(crate) owes: Owes,
    until_dig_sound: f32,
    /// Seconds since the arm began to swing to use something, if it's swinging for that.
    pub(crate) swing: Option<f32>,
}

/// How many of something with so many kcal are eaten at once.
fn mouthful(kcal: f32) -> u32 {
    (MOUTHFUL.0 / kcal).clamp(1.0, MOUTHFUL.1) as u32
}

impl Hands {
    /// Leave out what only the server goes by, and changes all the time.
    pub(crate) fn thin(&mut self) {
        (self.until_next_use, self.until_dig_sound, self.owes) = (0.0, 0.0, Owes::default());
        self.arm.until_next_hit = 0.0;
    }

    /// What's being dug, and how far along that is, 0 to 1.
    pub fn digging(&self) -> Option<(IVec3, f32)> {
        self.digging.map(|pos| (pos, self.progress))
    }

    /// How far along the swing of the arm is, 0 to 1, `t` (0 to 1) of the way from the last tick to this one.
    pub fn swing(&self, t: f32) -> f32 {
        let uses = || self.swing.map_or(0.0, |time| self.arm.drawn(time, t).max(0.0) / SWING);
        self.arm.swing(t).unwrap_or_else(uses)
    }

    /// The same, of the other arm.
    pub fn off_hand_swing(&self, t: f32) -> f32 {
        if self.arm.both_swing() { self.swing(t) } else { 0.0 }
    }

    /// How far the arm is raised to throw, 0 to 1, `t` (0 to 1) of the way from the last tick to this one.
    pub fn aim(&self, t: f32) -> f32 {
        self.arm.aim(t)
    }

    /// How far the bow is drawn, 0 to 1, `t` (0 to 1) of the way from the last tick to this one.
    pub fn draw(&self, t: f32) -> f32 {
        self.arm.draw(t)
    }

    /// How far a hand is raised to the mouth, 0 to 1, `t` (0 to 1) of the way from the last tick to this one.
    pub fn at_mouth(&self, t: f32) -> f32 {
        let [from, to] = self.at_mouth;
        from + (to - from) * (t + self.arm.later / TICK).clamp(0.0, 1.0)
    }

    /// How far what's being eaten is bitten into, 0 to 1 and back each time, `t` (0 to 1) of the way from the last tick to
    /// this one.
    pub fn chew(&self, t: f32) -> f32 {
        let chews = self.eating.map_or(0.0, |(_, time)| (self.arm.drawn(time, t) - CHEW_FROM) / CHEW_TIME);
        if (0.0..CHEWS).contains(&chews) { (chews * PI).sin().abs() } else { 0.0 }
    }

    /// Whether they're about to throw or shoot.
    pub(crate) fn takes_aim(&self) -> bool {
        self.arm.takes_aim()
    }

    /// Don't throw or shoot after all.
    pub fn lower(&mut self) {
        self.arm.lower();
    }

    fn stop_digging(&mut self) {
        (self.digging, self.progress) = (None, 0.0);
    }

    /// Keep taking something off that takes so many seconds. Returns whether that's long enough.
    fn gets_off(&mut self, seconds: f32) -> bool {
        if self.digging.is_some() {
            self.stop_digging();
        }
        self.progress += TICK / seconds;
        let is_done = self.progress >= 1.0;
        if is_done {
            self.stop_digging();
        }
        is_done
    }

    /// Go on eating what's `in_hand`, which is none if the button isn't held for that. Returns how that sounds, once for each
    /// piece, and whether it's time to swallow.
    fn go_on_eating(&mut self, in_hand: Option<Item>) -> (Option<Sound>, bool) {
        let Some((item, was)) = self.eating.take().filter(|&(item, _)| in_hand == Some(item)) else {
            return (None, false);
        };
        let time = was + TICK;
        self.eating = Some((item, time));
        // Float sums fall a little short.
        ((was < CHEW_FROM && time >= CHEW_FROM).then_some(Sound::Eat), time >= EAT_TIME - TICK / 2.0)
    }

    /// Eat as much of something as fits in the mouth.
    fn swallow(&mut self, item: Item, inventory: &mut Inventory, vitals: &mut Vitals) {
        self.eating = None;
        let Some(kcal) = item.food() else { return };
        let count = mouthful(kcal).min(inventory.count(item));
        if count == 0 || !inventory.take(item, count) {
            return;
        }
        let fills = Vitals::filled_by(kcal * count as f32);
        vitals.food = (vitals.food + fills).min(100.0);
        if let Some(empty) = item.emptied() {
            inventory.add(empty, count);
        }
        // More, for as long as none of it goes to waste.
        self.eating = (vitals.food + fills <= 100.0).then_some((item, 0.0));
    }

    /// Whatever goes on for as long as the button is held is over, unless it is.
    pub(crate) fn let_go_unless(&mut self, held: bool) {
        self.pressed_to_eat &= held;
        self.picking &= held;
        self.feeding &= held;
        self.peeled &= held;
    }

    /// They let go of the button in between.
    pub(crate) fn let_go(&mut self) {
        self.lifted = false;
    }

    /// Whether nothing is dug until the button is let go, as something big was just taken up with it.
    pub(crate) fn lifted(&self) -> bool {
        self.lifted
    }

    /// Those of someone who can't use them now. A click that wakes them does nothing else.
    pub(crate) fn idle(input: &Input) -> Self {
        let mut hands = Self { use_held: input.use_held, is_taken: input.use_held, ..Self::default() };
        hands.arm.dig_held = input.dig;
        hands
    }

    pub(crate) fn hold_still(&mut self) {
        self.swing = None;
        self.eating = None;
        self.at_mouth = [0.0; 2];
        self.arm.hold_still();
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Target {
    pub pos: IVec3,
    /// The cell in front of the face that's looked at.
    pub front: IVec3,
}

/// What a click does, or the button that's held. See `Sim::click`.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Click {
    OfAnimal(AnimalClick),
    UseSled(usize, SledPart),
    UseBoat(usize, BoatPart),
    /// Of flour, with the water that's looked at.
    MakeDough,
    /// Open or close a door, a gate or a trapdoor: what it is, and what it becomes.
    Toggle(IVec3, Block, Block),
    Pump(IVec3),
    OpenChest(IVec3, Block),
    /// Whether it's a candle there that's looked at.
    UseTable(IVec3, bool),
    UseStored(IVec3, Block),
    Sleep(IVec3),
    Sit(IVec3),
    /// On a sign.
    Write(IVec3),
    /// With what's in this slot.
    Tend(usize, IVec3, Block, Tending),
    PickUp(IVec3),
    TakeEggs(IVec3, Block),
    TakeComb(IVec3, Block),
    Pick(IVec3, Block),
    Cast,
    Eat(Item),
    ThrowAway(Item),
    PutOn(Item),
    Salt,
    Till(Item, IVec3),
    Sow(Item, IVec3, Sown),
    PlaceSled(Target, SledKind),
    LayKeel(Target),
    Place(Block, Target),
    /// Take the bark off a birch.
    Peel(IVec3),
    /// Nothing more, until the button is pressed again.
    Wait,
}

/// What something in hand does to the block that's looked at.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Tending {
    /// In a fire, it becomes this.
    Roast(Item),
    Grind,
    /// An engine.
    Stoke,
    /// Of flour, with snow that melts at a fire.
    MakeDough,
    /// It burns in a campfire for so many seconds.
    Fuel(f32),
    /// It's lit there.
    Light,
    /// It lights the torch there.
    LightBlock,
}

impl Block {
    /// What something in hand is for here, if it's not to be placed.
    fn tended_with(self, item: Item) -> Option<Tending> {
        let burns = self.fire() > 0.0;
        let torch = self.torch();
        match item.torch() {
            _ if let Some(roast) = item.roasted().filter(|_| burns) => Some(Tending::Roast(roast)),
            _ if self == Block::Mill && item.is_grain() => Some(Tending::Grind),
            _ if self.in_engine() && item.engine_fuel().is_some() => Some(Tending::Stoke),
            _ if burns && item == Item::Flour => Some(Tending::MakeDough),
            _ if let Some(fuel) = item.fuel().filter(|_| self.is_campfire()) => Some(Tending::Fuel(fuel)),
            Some((_, false)) if burns || torch.is_some_and(|t| t.lit) => Some(Tending::Light),
            Some((_, true)) if torch.is_some_and(|t| !t.lit) => Some(Tending::LightBlock),
            _ => None,
        }
    }

    /// Whether it takes a press of the button for each: what was just pulled up, or made in a fire, shouldn't be placed
    /// right away.
    fn is_put_singly(self) -> bool {
        self.has_to_root() || self == Block::Pot || self.lone().is_some() || self.is_sign() || self.is_antlers()
    }

    /// What's taken from the inventory to place it.
    fn placed_from(self) -> Item {
        self.lone().unwrap_or(Item::Block(self))
    }
}

impl Item {
    /// What it's placed as, if it can be.
    fn places(self) -> Option<Block> {
        match self {
            Item::Block(block) => Some(block),
            Item::Rock => Some(Block::LoneRock),
            Item::Stick => Some(Block::LoneStick),
            _ => None,
        }
    }
}

impl Click {
    /// Whether a client does it as soon as its player clicks, as it knows all that it takes.
    fn is_foreseen(&self) -> bool {
        match self {
            Click::OfAnimal(_) | Click::UseSled(..) | Click::UseBoat(..) | Click::PlaceSled(..) => false,
            Click::OpenChest(..) | Click::Sleep(_) | Click::Sit(_) | Click::Write(_) | Click::LayKeel(_) => false,
            // Only the server knows how many feathers are in a nest, and what bees think of it.
            Click::TakeEggs(..) | Click::TakeComb(..) => false,
            // Nor are clients told how much fuel is in a fire.
            Click::Tend(.., Tending::Fuel(_)) => false,
            // Nor how much is left of a candle.
            Click::UseTable(_, true) => false,
            // Nor whether the ground is frozen.
            Click::Till(..) => false,
            _ => true,
        }
    }

    /// Whether it does something for as long as the button is held, rather than once for each press.
    fn goes_on(&self) -> bool {
        match self {
            Click::Tend(.., how) => {
                matches!(how, Tending::Roast(_) | Tending::Grind | Tending::Stoke | Tending::MakeDough)
            }
            Click::MakeDough | Click::Pump(_) | Click::UseStored(..) | Click::PickUp(_) | Click::Pick(..) => true,
            Click::Salt | Click::Till(..) | Click::Sow(..) | Click::Place(..) => true,
            // They see to it by themselves that some of it takes a press.
            Click::OfAnimal(_) | Click::UseSled(..) | Click::UseBoat(..) => true,
            _ => false,
        }
    }
}

/// Where a crate or a chest goes that's dug, if it has something in it.
#[derive(Clone, Copy, PartialEq)]
enum Load {
    Nothing,
    Sled(usize),
    /// The room in it.
    Boat((usize, usize, usize)),
}

/// What came of a player's hands in a tick, for a client to tell.
#[derive(Default)]
pub(crate) struct Did {
    pub uses: Vec<Use>,
    pub blow: Option<Blow>,
}

/// Seconds to dig a block, by hand, which may be forever, and the tool that helps and how long it takes with one of stone.
fn dig_time(block: Block) -> (f32, Option<(Tool, f32)>) {
    let block = block.in_spruce();
    let wooden = (1.0, Some((Tool::Axe, 0.35)));
    match block {
        // Meant to be hopeless by hand.
        _ if block.is_stone() || block.is_ore() => (30.0, Some((Tool::Pick, 5.0))),
        // Softer than stone.
        Block::CoalSeam => (15.0, Some((Tool::Pick, 2.5))),
        Block::Ice => (3.0, Some((Tool::Pick, 0.8))),
        Block::ThickIce => (8.0, Some((Tool::Pick, 2.0))),
        _ if let Some(layers) = block.ice_layers() => (f32::from(layers), Some((Tool::Pick, 0.25 * f32::from(layers)))),
        _ if block == Block::RockSalt || block.is_stone_store() || block.is_bricks() => (6.0, Some((Tool::Pick, 1.5))),
        Block::Glass => (0.6, None),
        Block::Mill => (1.5, Some((Tool::Pick, 0.5))),
        _ if block.is_spring() => (f32::INFINITY, None),
        _ if block.is_log() => (f32::INFINITY, Some((Tool::Axe, 0.7))),
        _ if block.is_thatch() => (0.5, None),
        _ if block.bed().is_some() || block.is_chair() || block.is_cut() || block.has_slots() => wooden,
        _ if block.is_planks() || block.is_shingles() || block.is_beehive() || block.turner().is_some() => wooden,
        _ if block.in_fence() || block.toggled().is_some() => wooden,
        Block::Window | Block::Crate | Block::Rack | Block::Chest | Block::Bellows => wooden,
        _ if block.in_engine() => (3.0, Some((Tool::Pick, 1.0))),
        // A layer at a time.
        // As long as all of its layers would take.
        Block::PackedSnow => (2.0, Some((Tool::Shovel, 0.56))),
        _ if block.is_snow() => (0.25, Some((Tool::Shovel, 0.07))),
        _ if block.has_cones() => (0.05, None),
        _ if block.is_leaves() => (0.25, None),
        _ if block.is_campfire() || (block.is_bush() && !block.is_ripe_bush()) => (0.6, None),
        Block::Lodge => (2.0, Some((Tool::Axe, 0.8))),
        Block::Branches => (0.8, Some((Tool::Axe, 0.4))),
        _ if block == Block::Stump || block.is_roots() => (1.5, Some((Tool::Axe, 0.4))),
        _ if block.is_dug_out() => (0.4, Some((Tool::Shovel, 0.15))),
        Block::Web => (1.2, Some((Tool::Knife, 0.35))),
        Block::SpiderEggs => (0.6, Some((Tool::Knife, 0.3))),
        _ if block.is_hive() => (1.0, Some((Tool::Axe, 0.5))),
        _ if block.rails().is_some() || block.is_ladder() || block == Block::Rug || block.is_animal_bed() => {
            (0.4, None)
        }
        _ if block.is_sign() || block.is_antlers() => (0.4, None),
        _ if block.is_plant() || block.torch().is_some() => (0.05, None),
        _ => (0.8, Some((Tool::Shovel, 0.25))),
    }
}

/// Seconds to dig a block with this in hand, and whether that's the tool that helps.
fn time_with(block: Block, held: Option<Item>) -> (f32, bool) {
    let (by_hand, tool) = dig_time(block);
    let helps = tool.zip(held).filter(|((tool, _), held)| held.tool() == Some(*tool));
    helps.map_or((by_hand, false), |((_, time), held)| (time / held.speed(), true))
}

/// Seconds to dig a block with the tool of stone that helps, if any does.
pub(crate) fn stone_tool_time(block: Block) -> f32 {
    let (by_hand, tool) = dig_time(block);
    tool.map_or(by_hand, |t| t.1)
}

/// Whether digging it wears the tool that helps. Snow is too soft to.
fn wears_tools(block: Block) -> bool {
    !block.is_snow()
}

/// What a block gives. `now` is the tick it breaks in: with leaves it's by chance each time, not by where they are.
fn drops(block: Block, p: IVec3, now: u32) -> Vec<(Item, u32)> {
    let half = |salt| u32::from(place_hash(salt, p.x, p.z).is_multiple_of(2));
    let third = || u32::from(place_hash(p.y as u32, p.x, p.z).is_multiple_of(3));
    let twig = || u32::from(place_hash(now ^ (p.y as u32) << 20, p.x, p.z).is_multiple_of(3));
    match block {
        // The top of reeds is cut along with what's under it.
        Block::Air | Block::ReedsTop => vec![],
        // How thick ice on water is, `gather` knows, and `drop_torch` how much of a torch is left.
        _ if block.is_wet() || block.torch().is_some() => vec![],
        _ if let Some(layers) = block.ice_layers() => vec![(ICE, layers.into())],
        // Wild barley is some of the grass that's going to seed.
        Block::TallGrass5 | Block::TallGrassTop5 => vec![(Item::Grain, half(0xBA)), (Item::Fiber, 2)],
        Block::TallGrass4 | Block::TallGrassTop4 | Block::SpiderEggs => vec![(Item::Fiber, 2)],
        // That of shrubs and sedge is of their bark.
        Block::TallGrass3 | Block::Web | Block::Shrub | Block::Sedge => vec![(Item::Fiber, 1)],
        Block::WildTurnip => vec![(Item::TurnipSeeds, 1)],
        Block::WildCabbage => vec![(Item::CabbageSeeds, 1)],
        Block::WildFlax => vec![(Item::FlaxSeeds, 1), (Item::Fiber, 2)],
        _ if block.is_flower() => vec![(Item::Fiber, 1)],
        _ if block == Block::TallGrass2 || block.snowy_grass().is_some() => vec![(Item::Fiber, half(0xF1B))],
        _ if block.is_tall_grass() => vec![],
        _ if let Some(harvest) = block.harvest() => harvest,
        _ if block.is_dug_out() => vec![(Item::Block(Block::Dirt), 1)],
        Block::Lodge => vec![(Item::Stick, 1), (Item::Block(Block::Mud), third())],
        Block::Branches | Block::Sticks => vec![(Item::Stick, 2)],
        _ if block == Block::Stump || block.is_roots() => vec![(Item::Stick, 1)],
        _ if block.is_snow() && block != Block::PackedSnow => vec![(Item::Block(Block::Snow1), 1)],
        _ if let Some(earth) = block.earth() => vec![(Item::Block(earth), 1)],
        Block::RockSalt => vec![(Item::Salt, 2)],
        Block::CoalSeam => vec![(Item::Coal, 2)],
        Block::BogMoss | Block::Peat => vec![(Item::Block(Block::Mud), 1)],
        _ if block.has_cones() => vec![(Item::Cone, 1)],
        // They'd be no use to build with: they let snow through.
        _ if block.is_shed() => vec![(Item::Stick, twig())],
        Block::Reeds => vec![(Item::Reeds, 3)],
        // Never both, or putting them back and breaking them again would give sticks without end.
        _ if block.is_leaves() => vec![(Item::Block(block), 1 - twig()), (Item::Stick, twig())],
        _ if block.is_small_bed() => {
            vec![(Item::Block(Block::SmallBed), 1), (Item::Egg, block.eggs().unwrap_or(0).into())]
        }
        _ if block.is_nest() => {
            let twigs = (block.laid() == Some(Item::Egg)).then_some((Item::Stick, 1));
            twigs.into_iter().chain(block.laid().map(|egg| (egg, block.eggs().unwrap_or(0).into()))).collect()
        }
        _ if let Some(combs) = block.combs() => {
            let built = (Item::Block(Block::Beehive), u32::from(block.is_beehive()));
            std::iter::once(built).chain(out_of_combs(combs.into())).collect()
        }
        Block::Mushroom | Block::CaveFungus => vec![(Item::Mushroom, 1)],
        _ if let Some(count) = block.cones() => vec![(Item::Cone, count.into())],
        Block::Pebbles => vec![(Item::Rock, 2)],
        Block::CopperNugget => vec![(Item::Nugget(Metal::Copper), 1)],
        Block::IronNugget => vec![(Item::Nugget(Metal::Iron), 1)],
        _ if let Some(item) = block.lone() => vec![(item, 1)],
        _ => vec![(Item::Block(block.as_carried().upright()), 1)],
    }
}

/// The same for all of it: also the bush that berries were picked from, or the leaves that cones were.
pub(crate) fn all_drops(block: Block, p: IVec3, now: u32) -> Vec<(Item, u32)> {
    let bush = block.bush().filter(|b| b.1 == Bush::Ripe).map(|(berry, _)| berry.bush(Bush::Bare));
    let left = bush.or_else(|| block.has_cones().then(|| block.without_cones()));
    drops(block, p, now).into_iter().chain(left.into_iter().flat_map(|left| drops(left, p, now))).collect()
}

impl Block {
    /// Whether it's a plant that's picked by hand.
    fn is_picked(self) -> bool {
        let only_dug = (self.is_tall_grass() && !self.is_wild_crop())
            || self.snowy_grass().is_some()
            || (self.is_crop() && !self.is_ripe_crop())
            || (self.is_bush() && !self.is_ripe_bush());
        self.has_cones() || self.is_plant() && !self.is_nest() && !self.is_hive() && !self.is_spun() && !only_dug
    }
}

/// A ray passing through a cell.
pub(crate) struct Step {
    pub pos: IVec3,
    /// The cell it comes from.
    pub front: IVec3,
    /// How far along the ray it enters and leaves.
    pub enters: f32,
    pub leaves: f32,
}

/// The cells that a ray enters.
pub(crate) fn march(from: impl Into<Vec3>, direction: Vec3, reach: f32) -> impl Iterator<Item = Step> {
    let from = from.into();
    let mut pos = from.floor().as_ivec3();
    let step = direction.signum().as_ivec3();
    let per_cell = direction.abs().max(Vec3::splat(1e-6)).recip();
    // How far along the ray the next cell begins, for each axis.
    let mut next = Vec3::ZERO;
    for a in 0..3 {
        let into = from[a] - pos[a] as f32;
        next[a] = per_cell[a] * if step[a] > 0 { 1.0 - into } else { into };
    }
    std::iter::from_fn(move || {
        let axis = (0..3).min_by(|&a, &b| next[a].total_cmp(&next[b]))?;
        let enters = next[axis];
        if enters > reach {
            return None;
        }
        let front = pos;
        pos[axis] += step[axis];
        next[axis] += per_cell[axis];
        Some(Step { pos, front, enters, leaves: next.min_element() })
    })
}

impl Sim {
    /// Whether they reach that where they look, with no whole block in front of it. It may be the cell over the snow that's looked
    /// at, or a table under it: see `look`.
    pub(crate) fn can_look_at(&self, target: Target) -> bool {
        let is_in_front = |p: IVec3| self.world.aimed_at(p).contains(&Part::CELL.moved(p.as_vec3()));
        let is = |p: IVec3, what: fn(Block) -> bool| self.world.at(p).is_some_and(what);
        let is_it = |p: IVec3| {
            let (above, below) = (p + IVec3::Y, p - IVec3::Y);
            same(p, target.pos)
                || (same(above, target.pos) && is(p, Block::is_thin_snow) && is(above, Block::lies_on_snow))
                || (same(below, target.pos) && is(below, Block::is_table) && !is_in_front(p))
        };
        let is_beside = |p: IVec3| same(p, target.pos) || SIDES.iter().any(|side| same(p + side, target.pos));
        march(self.player.eye(1.0), self.player.look_direction(), REACH)
            .find(|step| is_it(step.pos) || is_in_front(step.pos))
            .is_some_and(|step| is_it(step.pos))
            && is_beside(target.front)
    }

    /// The block the player is looking at, if they can reach it.
    pub fn target(&self) -> Option<Target> {
        let target = self.target_block();
        target.filter(|_| self.sled_before(target, REACH).is_none() && self.boat_to_dig(target, REACH).is_none())
    }

    /// The sled that they're looking at, and what of it.
    pub fn sled_in_reach(&self) -> Option<(usize, SledPart)> {
        self.sled_before(self.target_block(), REACH)
    }

    /// The same as `target`, through sleds and boats.
    pub(crate) fn target_block(&self) -> Option<Target> {
        self.look(REACH, false)
    }

    /// The nearest of what the player looks at, by how far each is, if it's in reach and in front of what they'd otherwise look at.
    pub(crate) fn nearest_before<T>(
        &self,
        hits: impl Iterator<Item = (usize, (f32, T))>,
        target: Option<Target>,
        reach: f32,
    ) -> Option<(usize, T)> {
        let (i, (far, part)) = hits.min_by(|a, b| a.1.0.total_cmp(&b.1.0))?;
        let (eye, direction) = (self.player.eye(1.0), self.player.look_direction());
        let block = target.and_then(|t| {
            let hits = self.world.aimed_at(t.pos).into_iter().filter_map(|p| Some(p.hit(eye, direction)?.0));
            hits.min_by(f32::total_cmp)
        });
        (far <= reach && block.is_none_or(|b| far < b)).then_some((i, part))
    }

    /// The cell of the block the player is looking at, however far up to this, unless an animal, a sled or a boat is in
    /// front of it.
    pub fn looked_at(&self, reach: f32) -> Option<IVec3> {
        let (eye, dir) = (self.player.eye(1.0), self.player.look_direction());
        let in_water = self.world.has_water(eye.floor().as_ivec3());
        let target = self.look(reach, !in_water)?;
        let pos = target.pos;
        let distance = eye.distance(pos.as_vec3() + 0.5);
        let is_behind_animal = self.animals.living().any(|a| a.hit(eye, dir).is_some_and(|at| at < distance));
        let is_behind_sled = self.sled_before(Some(target), distance).is_some();
        let is_behind_boat = self.boat_to_dig(Some(target), distance).is_some();
        (!is_behind_animal && !is_behind_sled && !is_behind_boat).then_some(pos)
    }

    /// What the player is looking at. `water` is whether that can be water, rather than what's in it.
    fn look(&self, reach: f32, water: bool) -> Option<Target> {
        let (eye, dir) = (self.player.eye(1.0), self.player.look_direction());
        for Step { mut front, pos, .. } in march(eye, dir, reach) {
            let block = self.world.at(pos)?;
            if water && self.is_water_hit(pos, block, eye, dir, reach) {
                return Some(Target { pos, front });
            }
            // Rocks or sticks on snow that's less than a block.
            let above = pos + IVec3::Y;
            if block.is_thin_snow()
                && self.world.at(above).is_some_and(Block::lies_on_snow)
                && Litter::at(&self.world, above).is_some_and(|l| l.is_hit(eye, dir, reach))
            {
                return Some(Target { pos: above, front: above });
            }
            let mut hit = block.is_litter() && Litter::at(&self.world, pos).is_some_and(|l| l.is_hit(eye, dir, reach));
            // What's on a table is for that, and over it.
            let table = pos - IVec3::Y;
            let shape = self.world.aimed_at(pos);
            if self.world.at(table).is_some_and(Block::is_table)
                && let Some((at, _)) = self.thing_hit(table, eye, dir)
                && shape.iter().filter_map(|part| part.hit(eye, dir)).all(|snow| at <= snow.0)
            {
                return Some(Target { pos: table, front: pos });
            }
            if shape.contains(&Part::CELL.moved(pos.as_vec3())) {
                hit = true;
            } else if !hit
                && let Some((at, axis)) =
                    shape.iter().filter_map(|part| part.hit(eye, dir)).min_by(|a, b| a.0.total_cmp(&b.0))
            {
                hit = at <= reach;
                // The side that it's hit on.
                if let Some(axis) = axis {
                    front = pos;
                    front[axis] -= dir[axis].signum() as i32;
                }
            }
            if hit {
                return Some(Target { pos, front });
            }
        }
        None
    }

    /// Whether someone who looks into a cell sees water there, and not what's in it first.
    fn is_water_hit(&self, p: IVec3, block: Block, eye: crate::Point, dir: Vec3, reach: f32) -> bool {
        if block.is_water() || !self.world.has_water_with(p, block) {
            return block.is_water();
        }
        let water = Part::between(Vec3::ZERO, Vec3::ONE.with_y(self.world.fill(p))).moved(p.as_vec3());
        let hit = |part: &Part| part.hit(eye, dir).map(|(at, _)| at);
        let is_first = |at: f32| self.world.aimed_at(p).iter().filter_map(hit).all(|block| at < block);
        hit(&water).is_some_and(|at| at <= reach && is_first(at))
    }

    /// Take in hand what the block that's looked at is made with, or what it gives, if the player has any.
    pub fn pick_block(&mut self) {
        if !self.is_up() || self.sleep.is_some() {
            return;
        }
        let Some((pos, block)) = self.target().and_then(|t| Some((t.pos, self.world.at(t.pos)?))) else { return };
        let block = self.engine_at(pos).map_or(block, |(_, size)| size.block());
        let same = match block.torch() {
            Some(torch) => [torch.lit, false].map(|lit| torch.kind.item(lit)),
            None => [Item::Block(block.upright()); 2],
        };
        // Of what it may give, too: that's not the same everywhere.
        let gives = drops(block, pos, self.ticks).into_iter().map(|d| d.0);
        let _ = same.into_iter().chain(gives).any(|item| self.inventory.take_in_hand(item));
    }

    /// Go on eating, for as long as the button is held and it's in hand. Returns whether it's time to swallow.
    fn eat(&mut self, input: &Input) -> bool {
        let off_hand = self.hands.eats_from_off_hand;
        let in_hand = if off_hand { self.inventory.off_hand() } else { self.inventory.held() };
        let (sound, swallows) = self.hands.go_on_eating(in_hand.filter(|_| input.use_held && !input.dig));
        if let Some(sound) = sound {
            self.make_noise(sound, self.player.eye(1.0));
        }
        let chewed = CHEW_FROM + CHEW_TIME * CHEWS;
        let raises = self.hands.eating.is_some_and(|(_, time)| time < chewed);
        let by = if raises { TICK / TO_MOUTH } else { -TICK / FROM_MOUTH };
        let was = self.hands.at_mouth[1];
        self.hands.at_mouth = [was, (was + by).clamp(0.0, 1.0)];
        swallows
    }

    /// Do this, unless that's for the player's client to say, or this is that client: then it's to be told.
    fn finds(&mut self, deed: Deed, did: &mut Did) {
        match self.finds {
            Finds::Here => {
                self.do_deed(deed, 0);
            }
            Finds::Client => {}
            Finds::ForServer => did.uses.push(self.as_use(deed)),
        }
    }

    /// The same, as someone who saw the world as it was so many ticks `ago`. Returns whether a client does all of it ahead of
    /// the server.
    pub(crate) fn do_deed(&mut self, deed: Deed, ago: u32) -> bool {
        match deed {
            Deed::Click { target, pressed } => {
                if pressed {
                    self.hands.let_go_unless(false);
                }
                self.hands.until_next_use = PLACE_INTERVAL;
                // They had it in already, or they'd have pulled it instead. They may have put the rod away in between.
                self.take_in_line();
                let foreseen = self.click(target, pressed).is_none_or(|click| click.is_foreseen());
                // Something else may have come in the way since a client did it. Then it's for the server to say, which goes by what
                // it has them look at.
                if foreseen {
                    self.use_held(target, pressed, ago);
                }
                foreseen
            }
            Deed::Dig(pos) => self.finish_digging(pos),
            Deed::PickUp(pos) => {
                self.pick_up(pos);
                true
            }
            Deed::Swallow { off_hand } => {
                let item = if off_hand { self.inventory.off_hand() } else { self.inventory.held() };
                if let Some(item) = item {
                    self.hands.swallow(item, &mut self.inventory, &mut self.vitals);
                }
                true
            }
            Deed::PullLine => {
                self.pull_line(ago);
                true
            }
            Deed::PutLineAway => {
                match self.finds {
                    Finds::ForServer => self.line = None,
                    _ => self.take_in_line(),
                }
                true
            }
        }
    }

    /// Move the player's hands for a tick. Returns what they did, if this is their client.
    pub(crate) fn use_hands(&mut self, input: &Input) -> Did {
        let mut did = Did::default();
        let since = self.noises.len();
        let swallows = self.eat(input);
        if self.finds == Finds::Client {
            self.are_foretold(since);
        }
        if swallows {
            self.finds(Deed::Swallow { off_hand: self.hands.eats_from_off_hand }, &mut did);
        }
        self.hands.swing = go_on(self.hands.swing);
        // Or it would keep them from hitting with what they hold by now.
        if self.inventory.held() != Some(Item::FishingRod) {
            match self.finds {
                // The rest comes with the news.
                Finds::ForServer => {
                    if self.line.take().is_some() {
                        self.finds(Deed::PutLineAway, &mut did);
                    }
                }
                _ => self.take_in_line(),
            }
        }
        let pressed = self.hold(input);
        let clicks = self.uses.iter().any(|told| matches!(told.used.deed, Deed::Click { .. }));
        // Any click pulls out a fishing line, and does nothing else.
        if let Some(line) = &self.line {
            let is_pulled = line.is_pulled();
            let pulls = pressed || (input.dig && !self.hands.arm.dig_held);
            self.do_told_uses();
            self.hands.is_taken |= pressed;
            self.hands.arm.dig_held = input.dig;
            self.hands.stop_digging();
            self.hands.needs = None;
            self.hands.arm.keep_swinging(false);
            if pulls && !is_pulled {
                self.finds(Deed::PullLine, &mut did);
            }
            return did;
        }
        let target = self.target();
        self.hands.until_dig_sound -= TICK;
        let moved = self.move_arm(input);
        self.hands.lifted &= input.dig;
        self.hands.lifted_there &= input.dig;
        match self.finds {
            Finds::Here => moved.blow.iter().for_each(|blow| self.deal(blow, 0)),
            // What the player's client says goes, as that's what they saw.
            Finds::Client => self.deal_told(),
            Finds::ForServer => did.blow = moved.blow,
        }
        self.hands.needs = None;
        let through = self.dig_with(&moved, target);
        if let Some(deed) = through {
            self.finds(deed, &mut did);
        }
        if input.use_held {
            self.hands.needs = self.lacks_fuel(target).or(self.hands.needs);
        }
        self.hands.until_next_use -= TICK;
        let is_left = self.do_told_uses();
        if clicks && !is_left {
            return did;
        }
        if is_left {
            self.hands.let_go_unless(false);
        }
        let pressed = pressed || is_left;
        // It's yet to be gone here.
        if self.finds == Finds::ForServer && through.is_some() {
            self.hands.use_held &= !pressed;
            return did;
        }
        let again = input.use_held && self.hands.until_next_use <= 0.0 && !self.hands.pressed_to_eat;
        if pressed || again {
            self.hands.until_next_use = PLACE_INTERVAL;
            // Digging may have changed what's there.
            let target = self.target();
            let click = self.click(target, pressed);
            match self.finds {
                Finds::Here => self.use_held(target, pressed, 0),
                Finds::Client => {
                    if click.is_some_and(|click| !click.is_foreseen()) {
                        self.hands.swing = self.hands.swing.filter(|time| *time > 0.0);
                        self.use_held(target, pressed, 0);
                        let swings = self.hands.swing == Some(0.0);
                        self.hands.surprises = self.hands.surprises.wrapping_add(u8::from(swings));
                    }
                }
                Finds::ForServer => {
                    let places = matches!(click, Some(Click::Place(..)));
                    self.hands.is_taken |= pressed && !places && (click.is_some() || self.can_use_something());
                    let does = |click: &Click| click.is_foreseen() && (pressed || click.goes_on());
                    if click.is_some_and(|click| does(&click)) && !(places && self.hands.is_taken) {
                        did.uses.push(self.as_use(Deed::Click { target, pressed }));
                    }
                }
            }
        }
        did
    }

    /// Go on digging, or whatever else that button does here. Returns what of that is done now.
    fn dig_with(&mut self, moved: &Moved, target: Option<Target>) -> Option<Deed> {
        let digs = moved.digs && !moved.aims;
        // Those are for the server.
        let is_here = self.finds != Finds::ForServer;
        match target {
            _ if moved.victim.is_some() || self.hands.lifted || self.hands.lifted_there => self.hands.stop_digging(),
            _ if let Some(i) = self.carcass_in_reach().filter(|_| digs) => {
                self.hands.stop_digging();
                if is_here {
                    let slices = self.hands.until_dig_sound <= 0.0;
                    if slices {
                        self.hands.until_dig_sound = DIG_SOUND;
                    }
                    self.cut_up(i, slices);
                }
            }
            _ if let Some((i, part)) = self.sled_in_reach().filter(|_| digs) => {
                if !is_here {
                    self.hands.stop_digging();
                } else if self.hands.gets_off(self.unloading_time(i, part)) {
                    self.hands.lifted = self.unload(i, part);
                }
            }
            _ if let Some((i, part)) = self.boat_to_dig(self.target_block(), REACH).filter(|_| digs) => {
                if !is_here {
                    self.hands.stop_digging();
                } else if self.hands.gets_off(self.dismantling_time(i, part)) {
                    self.hands.lifted = self.dismantle(i, part);
                }
            }
            Some(Target { pos, .. }) if moved.digs && self.sticks_out(pos) => {
                self.hands.stop_digging();
                return self.has_room_to_pick_up(pos).then_some(Deed::PickUp(pos));
            }
            Some(Target { pos, .. }) if digs && self.finds != Finds::Here && self.is_only_dug_there(pos) => {
                if is_here {
                    if self.dig(pos) {
                        self.finish_digging(pos);
                    }
                } else {
                    let there = self.hands.dug_there.filter(|there| same(there.0, pos));
                    self.hands.digging = there.map(|there| there.0);
                    self.hands.progress = there.map_or(0.0, |there| there.1);
                }
            }
            Some(Target { pos, .. }) if digs => {
                let since = self.noises.len();
                let is_done = self.dig(pos);
                if self.finds == Finds::Client {
                    self.are_foretold(since);
                }
                return is_done.then_some(Deed::Dig(pos));
            }
            _ => self.hands.stop_digging(),
        }
        None
    }

    /// Do something as if the player stood there and looked that way: their yaw and pitch.
    pub(crate) fn standing<T>(&mut self, from: Motion, way: (f32, f32), what: impl FnOnce(&mut Self) -> T) -> T {
        let (now, yaw, pitch) = (Motion::of(&self.player), self.player.yaw, self.player.pitch);
        from.give(&mut self.player);
        (self.player.yaw, self.player.pitch) = way;
        let done = what(self);
        now.give(&mut self.player);
        (self.player.yaw, self.player.pitch) = (yaw, pitch);
        done
    }

    /// Whether the button would do something, even without anything in hand.
    fn can_use_something(&self) -> bool {
        self.target().is_some()
            || self.line.is_some()
            || self.animal_in_reach().is_some()
            || self.sled_in_reach().is_some()
            || self.boat_in_reach().is_some()
    }

    /// Where a sign would be put up by that click, if one is.
    pub(crate) fn sign_to_place(&self, target: Option<Target>, pressed: bool) -> Option<IVec3> {
        let (block, target) = self.to_place(target, pressed).filter(|(block, _)| block.is_sign())?;
        self.placed(block, target).first().map(|&(p, _)| p)
    }

    /// What would light the campfire or the engine that the player looks at, or that of an engine car that they're in or
    /// that's in reach, if it's out and there's nothing in hand to light it with.
    fn lacks_fuel(&self, target: Option<Target>) -> Option<Item> {
        let holds = |burns: fn(Item) -> bool| {
            self.hand_slots().into_iter().any(|slot| self.inventory.slots()[slot].is_some_and(|(item, _)| burns(item)))
        };
        let engine = target.and_then(|t| self.engine_at(t.pos)).and_then(|(at, _)| self.engines.get(&at));
        let motor = self.sled_in_reach().and_then(|(i, part)| self.sleds[i].motor.filter(|_| part == SledPart::Motor));
        let is_out = engine.is_some_and(|engine| !engine.burns()) || motor.is_some_and(|motor| !motor.burns());
        if is_out && !holds(|item| item.engine_fuel().is_some()) {
            return Some(Item::Coal);
        }
        let is_out = target.is_some_and(|t| self.world.at(t.pos) == Some(Block::Campfire));
        (is_out && !holds(|item| item.fuel().is_some())).then_some(Item::Stick)
    }

    /// Whether there are rocks or sticks here that snow doesn't cover.
    fn sticks_out(&self, pos: IVec3) -> bool {
        // Rocks are higher than a layer of snow, but not than two. Sticks are lower.
        let most = |b: Block| u8::from(b != Block::LoneStick);
        self.world.at(pos).is_some_and(|b| b.is_litter() && self.world.buried(pos) <= most(b))
    }

    /// Whether there's a single rock or stick here, and another in hand to put there, rather than picking it up.
    fn adds_to(&self, pos: IVec3) -> bool {
        let lone = self.world.at(pos).and_then(Block::lone);
        lone.is_some() && self.inventory.held() == lone && self.sticks_out(pos)
    }

    fn has_room_to_pick_up(&self, pos: IVec3) -> bool {
        let block = self.world.at(pos).unwrap_or_default();
        drops(block, pos, self.ticks).iter().all(|&(item, _)| self.inventory.has_room_for(item))
    }

    /// Take rocks or sticks off the ground, unless there's no room for them, or someone else just did.
    fn pick_up(&mut self, pos: IVec3) {
        let Some(block) = self.world.at(pos).filter(|b| b.is_litter()) else { return };
        if !self.has_room_to_pick_up(pos) {
            return;
        }
        self.block_noise(Sound::PickUp, block, pos);
        for (item, batch) in self.gather(pos, block) {
            self.inventory.add_food(item, batch);
        }
    }

    /// What a crate or a chest that's dug goes on or in, if that's near: a sled, or a boat. None if it has to be emptied first.
    /// A full crate can't be taken along otherwise. Nor can a chest, but not in a boat, and those of stone are too heavy for
    /// either.
    fn load_for(&self, pos: IVec3, dug: Block) -> Option<Load> {
        let buried = self.world.buried(pos);
        let is_full = buried == 0 && self.is_full_crate(pos);
        let is_full_chest = buried == 0 && self.chests.contains_key(&pos);
        let sled = self.sled_for(pos).filter(|_| (is_full || is_full_chest) && !dug.is_stone_store());
        let boat = || self.boat_for(pos).filter(|_| is_full && !dug.is_stone_store());
        // Nor does metal come out of a cast before it has set.
        let is_molten = self.crates.get(&pos).is_some_and(|stored| stored.molten().is_some());
        match sled.map(Load::Sled).or_else(|| boat().map(Load::Boat)) {
            None if is_full || is_full_chest || is_molten => None,
            load => Some(load.unwrap_or(Load::Nothing)),
        }
    }

    /// Whether the server digs it for a client, which isn't told what's in chests that are closed. If there's something, they
    /// stay, or go on a sled.
    pub(crate) fn is_only_dug_there(&self, pos: IVec3) -> bool {
        self.world.buried(pos) == 0 && self.world.at(pos).is_some_and(Block::is_chest)
    }

    /// Seconds to dig what's first in a cell with what's in hand, if there's anything to dig there, and it can be.
    pub(crate) fn time_to_dig(&self, pos: IVec3) -> Option<f32> {
        let block = self.world.at(pos)?;
        let dug = self.world.outermost(pos)?;
        if self.world.aimed_at(pos).is_empty() && !block.is_litter() {
            return None;
        }
        self.load_for(pos, dug)?;
        Some(time_with(dug, self.inventory.held()).0).filter(|time| time.is_finite())
    }

    /// Go on digging what's in a cell. Returns whether that's done, but not what comes of it.
    fn dig(&mut self, pos: IVec3) -> bool {
        // What's buried has to be dug out first.
        let Some(dug) = self.world.outermost(pos) else { return false };
        let (time, helps) = time_with(dug, self.inventory.held());
        let with = self.inventory.held().filter(|_| helps);
        // Changing tools starts over, or else the last blow with another would save the wear.
        if !self.hands.digging.is_some_and(|p| same(p, pos)) || self.hands.with != with {
            (self.hands.digging, self.hands.progress) = (Some(pos), 0.0);
            self.hands.with = with;
        }
        let stays = self.load_for(pos, dug).is_none();
        if time.is_infinite() && !stays {
            self.hands.needs = dig_time(dug).1.and_then(|t| t.0.of_stone());
        }
        let time = if stays { f32::INFINITY } else { time };
        // What's about to break, or does at once, only breaks.
        let left = time * (1.0 - self.hands.progress);
        if left > BREAK_SOUND + TICK && self.hands.until_dig_sound <= 0.0 {
            self.hands.until_dig_sound = DIG_SOUND;
            self.block_noise(Sound::Dig, dug, pos);
        }
        self.hands.progress += TICK / time;
        self.hands.progress >= 1.0
    }

    /// Be done with digging what's first in a cell. Returns whether a client does all of it ahead of the server.
    fn finish_digging(&mut self, pos: IVec3) -> bool {
        self.hands.stop_digging();
        let Some(dug) = self.world.outermost(pos) else { return true };
        let Some(load) = self.load_for(pos, dug) else { return true };
        let is_here = self.finds != Finds::ForServer;
        let tool = self.inventory.held().filter(|&held| time_with(dug, Some(held)).1 && wears_tools(dug));
        self.hands.lifted = load != Load::Nothing;
        match load {
            Load::Sled(sled) if is_here => self.load_sled(sled, pos),
            Load::Boat(room) if is_here => self.load_boat(room, pos),
            Load::Nothing => {
                self.sound_broken(dug, pos);
                // How much more ice floats up is only known to the server.
                let floats_up = dug.is_ice() && self.world.ice_in(pos - IVec3::Y).is_some();
                if is_here || !floats_up {
                    self.dig_out(pos);
                }
            }
            _ => {}
        }
        if let Some(tool) = tool {
            self.wear_tool(tool, 1);
        }
        load == Load::Nothing
    }

    /// Unless it would be a rattle, as when shoveling layers of snow.
    fn sound_broken(&mut self, block: Block, pos: IVec3) {
        if self.hands.until_dig_sound <= DIG_SOUND - BREAK_SOUND {
            self.hands.until_dig_sound = DIG_SOUND;
            self.block_noise(Sound::Break, block, pos);
        }
    }

    /// Take away what has to be dug first in a cell, and leave what it gives lying there: the block, or a layer of snow.
    pub(crate) fn dig_out(&mut self, pos: IVec3) {
        let buried = self.world.buried(pos);
        if buried == 0 {
            if let Some(block) = self.world.at(pos) {
                self.break_block(pos, block);
            }
            return;
        }
        let from = pos.as_vec3() + Vec3::new(0.5, f32::from(buried) / 8.0, 0.5);
        self.drop_item(Item::Block(Block::Snow1), Batch { rot: 0.0, count: 1 }, from);
        self.world.bury(pos, buried - 1);
        // So that it's drawn anew.
        self.world.log_change(pos, false);
        if self.world.at(pos + IVec3::Y).is_some_and(Block::is_thin_snow) {
            self.world.set(pos + IVec3::Y, Block::Air);
        }
    }

    /// Remove a block, and leave what it gives lying there.
    pub(crate) fn break_block(&mut self, pos: IVec3, block: Block) {
        for (item, batch) in self.gather(pos, block) {
            self.drop_item(item, batch, pos.as_vec3() + 0.5);
        }
        self.drop_torch(pos);
    }

    /// Remove a block. Returns what it gives.
    pub(crate) fn gather(&mut self, mut pos: IVec3, mut block: Block) -> Vec<(Item, Batch)> {
        // All of grass or reeds, whichever part was cut.
        if let Some(bottom) = self.under_grass_top(pos) {
            pos.y -= 1;
            block = bottom;
        }
        // All of an engine, whichever block of it was broken.
        if let Some((at, size)) = self.engine_at(pos) {
            self.take_apart(at, size);
            (pos, block) = (at, size.block());
        }
        let mut given = drops(block, pos, self.ticks);
        if block.combs().is_some()
            && let Some(combs) = self.break_hive(pos).filter(|_| block.is_hive())
        {
            // More than it looks like.
            given = out_of_combs(combs).into();
        }
        let given: Vec<_> = given.into_iter().map(|(item, count)| (item, Batch { rot: 0.0, count })).collect();
        self.spill(pos);
        // Over all of a door.
        let above = self.world.door_at(pos).map_or(pos, |other| pos.max(other)) + IVec3::Y;
        let left = match (block.snow(), block.snowy_grass()) {
            (Some((layers, false)), _) => Block::of_snow(layers - 1),
            (_, Some(layers)) => Block::of_snow(layers),
            _ if let Some((berry, Bush::Ripe)) = block.bush() => berry.bush(Bush::Bare),
            _ if block.has_cones() => block.without_cones(),
            _ => self.world.left_without(pos),
        };
        if block.is_ice() {
            let count = self.world.mine_ice(pos).into();
            return vec![(ICE, Batch { rot: 0.0, count })];
        }
        if block.is_small_bed() {
            self.lose_eggs(pos);
        }
        self.world.set(pos, left);
        // Ice that was around it stays.
        let left = self.world.at(pos).unwrap_or(left);
        self.fires.remove(&pos);
        // Rocks and sticks have come down by themselves, and nests of bees hang on trunks.
        let breaks =
            |b: Block| (b.is_plant() && !b.lies_on_snow() && !b.is_hive() && b != Block::Web) || b.needs_floor();
        if !left.is_solid() {
            let comes_off = |b: &Block| breaks(*b) || b.is_thin_snow() || b.is_dug_out();
            if let Some(on_it) = self.world.at(above).filter(comes_off) {
                for (item, count) in all_drops(on_it, above, self.ticks).into_iter().filter(|_| breaks(on_it)) {
                    self.drop_item(item, Batch { rot: 0.0, count }, above.as_vec3() + 0.5);
                }
                if on_it.is_small_bed() {
                    self.lose_eggs(above);
                }
                self.world.set(above, Block::Air);
                self.fires.remove(&above);
            }
            self.world.bury(above, 0);
        }
        given
    }

    /// The bottom of the grass or reeds that a cell has the top of, unless snow buried the grass.
    fn under_grass_top(&self, p: IVec3) -> Option<Block> {
        let bottom = self.world.at(p - IVec3::Y)?;
        if bottom == Block::Reeds && self.world.at(p)? == Block::ReedsTop {
            return Some(bottom);
        }
        let is_grass = bottom.is_tall_grass() || bottom.snowy_grass().is_some();
        (is_grass && self.world.at(p)?.is_grass_top()).then_some(bottom)
    }

    /// What the button does, if anything, when it's used on this target. `pressed` is whether it was only just pressed,
    /// rather than held. Only this decides it: `use_held` does it, and a client goes by it to place blocks ahead of the server.
    /// The first of these that there is comes first.
    fn click(&self, target: Option<Target>, pressed: bool) -> Option<Click> {
        // Any click only pulls that out. See `use_hands`.
        if self.line.is_some() {
            return None;
        }
        let flour_at_water = || self.inventory.held() == Some(Item::Flour) && self.looks_at_water();
        self.click_on_animal()
            .map(Click::OfAnimal)
            .or_else(|| self.sled_in_reach().map(|(i, part)| Click::UseSled(i, part)))
            .or_else(|| self.boat_in_reach().map(|(i, part)| Click::UseBoat(i, part)))
            .or_else(|| flour_at_water().then_some(Click::MakeDough))
            .or_else(|| self.click_on_block(target?.pos, pressed))
            .or_else(|| self.click_with_held(target, pressed))
            // What's in the other hand is used if what's in this one is of no use by itself, as most tools are.
            .or_else(|| self.click_to_peel(target, pressed))
            .or_else(|| self.click_with(self.inventory.off_hand()?, target, pressed))
    }

    /// The sign that the button would write on now.
    pub(crate) fn clicked_sign(&self) -> Option<IVec3> {
        match self.click(self.target(), true)? {
            Click::Write(pos) => Some(pos),
            _ => None,
        }
    }

    /// What the button does with the block that's looked at, rather than with what's in hand by itself.
    fn click_on_block(&self, pos: IVec3, pressed: bool) -> Option<Click> {
        let block = self.world.at(pos)?;
        // What's buried has to be dug out first.
        let in_sight = self.world.buried(pos) < 8;
        let held = self.inventory.held();
        let covers = held == Some(Item::Block(Block::Snow1));
        // An axle or a wheel is put against bellows, rather than pumping them.
        let turns = matches!(held, Some(Item::Block(held)) if held.turner().is_some());
        let tends =
            |slot: usize| Some(Click::Tend(slot, pos, block, block.tended_with(self.inventory.slots()[slot]?.0)?));
        let picks = (pressed || self.hands.picking) && in_sight && !self.adds_to(pos);
        Some(match block {
            _ if let Some(to) = block.toggled().filter(|_| in_sight) => Click::Toggle(pos, block, to),
            Block::Bellows if !turns => Click::Pump(pos),
            _ if block.is_chest() && in_sight => Click::OpenChest(pos, block),
            _ if block.has_slots() && in_sight => Click::UseTable(pos, self.looks_at_candle(pos)),
            _ if self.holds_things_at(pos) && in_sight => Click::UseStored(pos, block),
            _ if block.bed().is_some() && !covers => Click::Sleep(pos),
            _ if block.is_chair() && !covers => Click::Sit(pos),
            _ if block.is_sign() && in_sight => Click::Write(pos),
            _ if let Some(click) = self.hand_slots().into_iter().find_map(tends) => click,
            _ if block.is_litter() && picks => Click::PickUp(pos),
            // The nest stays, and something is only placed there with another click.
            _ if block.eggs().is_some_and(|eggs| eggs > 0 || !pressed) && in_sight => Click::TakeEggs(pos, block),
            _ if block.combs().is_some() => Click::TakeComb(pos, block),
            _ if block.is_picked() && picks => Click::Pick(pos, block),
            _ => return None,
        })
    }

    /// Whether a click does something with what's in the main hand by itself, if there's a block in reach to do it to.
    pub(crate) fn uses_held(&self) -> bool {
        let anywhere = Target { pos: IVec3::ZERO, front: IVec3::ZERO };
        self.click_with_held(Some(anywhere), true).is_some()
    }

    /// What the button does with what's in the main hand by itself.
    fn click_with_held(&self, target: Option<Target>, pressed: bool) -> Option<Click> {
        match self.inventory.held()? {
            Item::FishingRod => Some(Click::Cast),
            held => self.click_with(held, target, pressed),
        }
    }

    /// What the button does with an item that's in either hand, if that's of use by itself here.
    /// It goes by whether there's a target, never by where that is, as `uses_held` has none to give.
    fn click_with(&self, item: Item, target: Option<Target>, pressed: bool) -> Option<Click> {
        Some(match item {
            _ if item.food().is_some() => Click::Eat(item),
            _ if item.worn_in().is_some() => Click::PutOn(item),
            Item::Flour if self.looks_at_water() => Click::MakeDough,
            Item::Rotten => Click::ThrowAway(item),
            Item::Salt => Click::Salt,
            _ if item.tool() == Some(Tool::Hoe) => Click::Till(item, target?.pos),
            _ if let Some(sown) = item.sows() => Click::Sow(item, target?.pos, sown),
            _ if let Some(kind) = SledKind::of(item) => Click::PlaceSled(target?, kind),
            Item::Keel => Click::LayKeel(target?),
            _ => {
                let (block, target) = (item.places()?, target?);
                // Or else it would be planted again right after it's pulled up. Nor is it a row of torches.
                let goes_on = !(block.is_put_singly() || block.torch().is_some() || self.hands.picking);
                if pressed || goes_on { Click::Place(block, target) } else { Click::Wait }
            }
        })
    }

    /// Whether the button peels a birch, or did since it was pressed.
    fn click_to_peel(&self, target: Option<Target>, pressed: bool) -> Option<Click> {
        if !pressed {
            return self.hands.peeled.then_some(Click::Wait);
        }
        target.filter(|t| self.world.bark_at(t.pos).is_some()).map(|t| Click::Peel(t.pos))
    }

    /// `pressed` is whether the button was only just pressed, rather than held.
    fn use_held(&mut self, target: Option<Target>, pressed: bool, ago: u32) {
        let click = self.click(target, pressed);
        if pressed {
            self.hands.peeled = matches!(click, Some(Click::Peel(_)));
        }
        let Some(click) = click.filter(|click| pressed || click.goes_on()) else { return };
        match click {
            Click::OfAnimal(click) => self.use_animal(click, pressed),
            Click::UseSled(i, part) => self.use_sled(i, part, pressed),
            Click::UseBoat(i, part) => self.use_boat(i, part, pressed),
            Click::MakeDough => self.make_dough(None),
            Click::Pump(pos) => self.pump(pos),
            Click::UseStored(pos, block) => self.use_stored(Holder::Block(pos), block, pos, pressed),
            Click::Tend(slot, pos, block, how) => self.tend(slot, pos, block, how),
            Click::PickUp(pos) => {
                self.hands.picking = true;
                self.pick_up(pos);
            }
            Click::Pick(pos, block) => {
                self.hands.picking = true;
                self.block_noise(Sound::Break, block, pos);
                // Picked by hand, so that's where it goes.
                for (item, batch) in self.gather(pos, block) {
                    self.inventory.add_food(item, batch);
                }
            }
            Click::Salt => {
                if self.inventory.salt_food() {
                    self.block_noise(Sound::Place, Block::RockSalt, self.player.eye(1.0).floor().as_ivec3());
                }
            }
            Click::Till(hoe, pos) => {
                if let Some((ground, is_frozen)) = self.to_till(pos) {
                    self.hands.swing = Some(0.0);
                    self.hands.until_next_use = PLACE_INTERVAL / hoe.speed();
                    if is_frozen {
                        // It's as hard as rock.
                        self.block_noise(Sound::Dig, Block::Stone, ground);
                        return;
                    }
                    self.till(ground);
                    self.wear_tool(hoe, 1);
                    self.block_noise(Sound::Dig, Block::Soil, ground);
                }
            }
            Click::Sow(seed, pos, sown) => {
                if self.sow(pos, sown) {
                    self.inventory.take(seed, 1);
                    self.block_noise(Sound::Place, Block::Soil, pos);
                }
            }
            Click::Place(block, target) => self.place(block, target),
            Click::Toggle(pos, block, to) => self.toggle(pos, block, to),
            Click::OpenChest(pos, block) => {
                self.open_chest = Some(OpenChest::At(pos));
                self.block_noise(Sound::Place, block, pos);
            }
            Click::UseTable(pos, _) => self.use_table(pos),
            Click::Sleep(pos) => self.go_to_sleep(pos),
            Click::Sit(pos) => self.sit_down(pos),
            // Whoever clicked says what, once they've typed it.
            Click::Write(_) => {}
            Click::TakeEggs(pos, block) => {
                self.block_noise(Sound::PickUp, block, pos);
                let (eggs, feathers) = self.take_eggs(pos);
                self.inventory.add(block.laid().unwrap_or(Item::Egg), eggs);
                self.inventory.add(Item::Feather, feathers);
            }
            Click::TakeComb(pos, block) => {
                // The hive stays.
                if block.combs() > Some(0) {
                    self.anger_bees(pos);
                }
                let combs = self.take_comb(pos);
                if combs > 0 {
                    self.block_noise(Sound::PickUp, block, pos);
                    for (item, count) in out_of_combs(combs) {
                        self.inventory.add(item, count);
                    }
                }
            }
            Click::Cast => self.cast(ago),
            Click::Eat(item) => {
                // It takes a click, as it may only just have been roasted or picked.
                if self.vitals.food < 99.0 {
                    self.hands.eating = Some((item, 0.0));
                    self.hands.pressed_to_eat = true;
                    self.hands.eats_from_off_hand = self.inventory.held() != Some(item);
                }
            }
            Click::ThrowAway(item) => {
                self.inventory.take(item, self.inventory.count(item));
            }
            Click::PutOn(item) => {
                self.inventory.put_on(item);
            }
            Click::PlaceSled(target, kind) => self.place_sled(target, kind),
            Click::LayKeel(target) => self.lay_keel(target),
            Click::Peel(pos) => {
                self.peel(pos);
                self.hands.swing = Some(0.0);
            }
            Click::Wait => {}
        }
    }

    /// Whether water is in reach, in front of anything else.
    fn looks_at_water(&self) -> bool {
        let is_water = |t: Target| {
            let (eye, dir) = (self.player.eye(1.0), self.player.look_direction());
            self.world.at(t.pos).is_some_and(|block| self.is_water_hit(t.pos, block, eye, dir, REACH))
        };
        self.look(REACH, true).is_some_and(is_water)
    }

    /// Make dough of flour and water: of snow that's melted, if that's given.
    fn make_dough(&mut self, snow: Option<Item>) {
        let has_snow = snow.is_none_or(|snow| self.inventory.count(snow) > 0);
        if has_snow && self.inventory.take(Item::Flour, FLOUR_PER_DOUGH) {
            if let Some(snow) = snow {
                self.inventory.take(snow, 1);
            }
            self.inventory.add(Item::Dough, 1);
            self.make_noise(Sound::Place(Material::Water), self.player.eye(1.0));
        }
    }

    /// Do this with what's in a slot, and the block that's looked at.
    fn tend(&mut self, slot: usize, pos: IVec3, block: Block, how: Tending) {
        let Some((item, _)) = self.inventory.slots()[slot] else { return };
        match how {
            Tending::Roast(roast) => self.inventory.roast(item, roast),
            Tending::Grind => {
                if self.world.mill_is_clear(pos) && self.inventory.take(item, 1) {
                    self.inventory.add(Item::Flour, 1);
                    self.hands.until_next_use = GRIND_INTERVAL;
                    self.hands.swing = Some(0.0);
                    self.block_noise(Sound::Dig, block, pos);
                }
            }
            // For as long as the button is held, as big ones hold a lot.
            Tending::Stoke => {
                if self.stoke(pos, item) {
                    self.block_noise(Sound::Place, Block::Campfire, pos);
                }
            }
            Tending::MakeDough => self.make_dough(Some(Item::Block(Block::Snow1))),
            Tending::Fuel(fuel) => {
                let left = self.fires.get(&pos).map_or(0.0, |left| left.max(0.0));
                if left + fuel <= MAX_FUEL && self.inventory.take(item, 1) {
                    self.fires.insert(pos, left + fuel);
                    let block = Block::of_fire(left + fuel);
                    self.world.set(pos, block);
                    self.block_noise(Sound::Place, block, pos);
                }
            }
            Tending::Light | Tending::LightBlock => {
                let in_hand = how == Tending::Light;
                let is_lit = if in_hand { self.inventory.light_torch(slot) } else { self.set_lit(pos, true) };
                if is_lit {
                    self.block_noise(Sound::Place, Block::Torch, pos);
                }
            }
        }
    }

    /// Put what's in hand in a crate or on a rack, or else take some: more as long as the button is held.
    pub(crate) fn use_stored(&mut self, holder: Holder, block: Block, p: IVec3, pressed: bool) {
        if pressed {
            self.hands.taking_from = None;
            if self.store(holder) {
                return self.block_noise(Sound::Place, block, p);
            }
            // What's taken may end up in hand, and shouldn't go back in.
            self.hands.taking_from = Some(holder);
            self.hands.until_next_use = TAKE_MORE;
        }
        let part = if pressed { 0 } else { self.count_in(holder) / ARMFUL };
        if self.hands.taking_from == Some(holder) && self.take_stored(holder, HANDFUL.max(part)) {
            self.block_noise(Sound::Place, block, p);
        }
    }

    /// Where something is placed, if not just at what's looked at.
    pub(crate) fn place_at(&self, mut target: Target) -> Target {
        // In place of grass or reeds, on the ground it grows on.
        let deep = || self.world.buried(target.pos - IVec3::Y) == 8;
        let of_reeds = || self.world.at(target.pos) == Some(Block::ReedsTop) && !deep();
        if self.world.at(target.pos).is_some_and(Block::is_tall_grass) || of_reeds() {
            target.pos.y -= i32::from(self.under_grass_top(target.pos).is_some());
            target.front = target.pos;
        }
        // In place of sticks, or of the snow they lie on.
        if self.world.at(target.pos) == Some(Block::Sticks) {
            let on_snow = self.world.at(target.pos - IVec3::Y).is_some_and(Block::is_thin_snow);
            target.pos.y -= i32::from(on_snow);
            target.front = target.pos;
        }
        target
    }

    /// Place a block that's in hand, if there's room.
    fn place(&mut self, block: Block, target: Target) {
        // How it floats up is only known to the server.
        let floats = |(p, _): &(IVec3, Block)| self.world.at(*p).is_some_and(Block::is_water);
        if self.finds == Finds::ForServer
            && Item::Block(block) == ICE
            && let Some((p, ice)) = self.placed_ice(target).filter(floats)
        {
            return self.block_noise(Sound::Place, ice, p);
        }
        let way = self.engine_way(self.place_at(target));
        let Some((pos, placed)) = self.put(block, target) else { return };
        if block.engine().is_some() {
            self.engines.insert(pos, Engine::new(way, 0.0));
        }
        if block.is_sapling() {
            self.world.plant(pos, block);
        }
        if block == Block::Beehive {
            self.put_beehive(pos);
        }
        self.block_noise(Sound::Place, placed, pos);
    }

    /// All of that which a client does too, before it's told. Returns what was placed, and where.
    fn put(&mut self, block: Block, target: Target) -> Option<(IVec3, Block)> {
        match Item::Block(block) {
            item if item.torch().is_some() => return self.put_torch(item, target),
            ICE => return self.put_ice(target),
            _ if block == Block::Snow1 => return self.put_layer(self.place_at(target)),
            _ => {}
        }
        let blocks = self.placed(block, target);
        let first = *blocks.first()?;
        if !self.inventory.take(block.placed_from(), 1) {
            return None;
        }
        for (p, block) in blocks {
            self.world.set(p, block);
            self.chill(p);
        }
        Some(first)
    }

    /// Where ice would be put, and the block there would be: as much as there's room for, or as there is. In water, it
    /// floats up from there.
    fn placed_ice(&self, target: Target) -> Option<(IVec3, Block)> {
        let has = self.inventory.count(ICE).min(8) as u8;
        let Target { pos, front } = self.place_at(target);
        let layers = |p: IVec3| self.world.at(p).filter(|b| b.is_low_ice()).and_then(Block::ice_layers);
        if let Some((p, lying)) = [pos, front].into_iter().find_map(|p| Some((p, layers(p)?))) {
            let block = Block::of_ice(lying + has.min(8 - lying));
            return (!self.is_occupied(p, block)).then_some((p, block));
        }
        let &(p, _) = self.placed(Block::IceLayer1, target).first()?;
        if self.world.at(p).is_some_and(Block::is_water) && self.is_occupied(self.world.floats_to(p).0, Block::IceBlock)
        {
            return None;
        }
        Some((p, Block::of_ice(has)))
    }

    fn put_ice(&mut self, target: Target) -> Option<(IVec3, Block)> {
        let (p, block) = self.placed_ice(target)?;
        let before = self.world.at(p).unwrap_or_default();
        let layers = block.ice_layers().unwrap_or(0);
        let added = layers - before.ice_layers().unwrap_or(0);
        if added == 0 || !self.inventory.take(ICE, added.into()) {
            return None;
        }
        if before.is_water() {
            self.world.float_ice(p, layers);
        } else {
            self.world.set(p, block);
            if before.ice_layers().is_none() {
                self.chill(p);
            }
        }
        Some((p, block))
    }

    /// The blocks there would be if one is placed, if it can be.
    fn placed(&self, block: Block, target: Target) -> Vec<(IVec3, Block)> {
        if let Some(pair) = block.with_another().filter(|_| self.world.at(target.pos) == Some(block)) {
            return if self.sticks_out(target.pos) { vec![(target.pos, pair)] } else { Vec::new() };
        }
        let target = self.place_at(target);
        if self.is_in_the_way(target.pos) {
            return Vec::new();
        }
        let replaces = self.world.at(target.pos).is_some_and(Block::is_junk);
        let pos = if replaces { target.pos } else { target.front };
        if block.lone().is_some() {
            return self.placed_lone(block, pos).into_iter().collect();
        }
        let top = block.is_cut() && !replaces && self.is_high(target);
        if block.is_slab()
            && let Some(p) = self.completed(if top { block.other_slab() } else { block }, target)
        {
            let whole = block.whole();
            return if self.is_occupied(p, whole) { Vec::new() } else { vec![(p, whole)] };
        }
        let in_water = self.world.at(pos).is_some_and(Block::is_water);
        let on_floor = || !in_water && self.world.at(pos - IVec3::Y).is_some_and(Block::is_level);
        match block {
            _ if block.is_ladder() => return self.placed_ladder(block, target, pos).into_iter().collect(),
            _ if !self.has_room(pos) => return Vec::new(),
            _ if block.is_sign() => return self.placed_sign(block, target, pos).into_iter().collect(),
            _ if block.is_antlers() => return self.placed_antlers(target, pos).into_iter().collect(),
            Block::Bed => return self.placed_bed(pos),
            Block::LargeBed => return self.placed_large_bed(pos),
            _ if block.in_spruce() == Block::Door => return self.placed_door(block, pos),
            _ if let Some(size) = block.engine() => {
                let rest = size.rest(self.engine_way(target)).map(|d| (pos + d, Block::EnginePart));
                let blocks: Vec<_> = std::iter::once((pos, block)).chain(rest).collect();
                return if blocks.iter().all(|&(p, block)| self.fits(p, block)) { blocks } else { Vec::new() };
            }
            _ if block.is_solid() && self.is_occupied(pos, if top { block.other_slab() } else { block }) => {
                return Vec::new();
            }
            _ if block.needs_floor() && !on_floor() => return Vec::new(),
            _ if block.has_to_root() && (in_water || !self.world.can_root(pos)) => return Vec::new(),
            _ => {}
        }
        // Logs point away from what they're placed against, and stand on what they replace.
        let block = match block {
            // They go up away from the player.
            _ if block.is_stairs() => block.put_as(Stairs { way: self.player.way(), upside_down: top }),
            // It faces the player.
            _ if block.is_chair() => block.backed_to(self.player.way()),
            // Against the wall that's looked at, or else across from the player.
            _ if block.trapdoor().is_some() || block.shelf().is_some() => {
                let on = target.pos - target.front;
                let on = if replaces || on.y != 0 || on == IVec3::ZERO { self.player.way() } else { on };
                if block.shelf().is_some() { block.shelf_on(on) } else { block.hinged_on(on) }
            }
            _ if block.rails().is_some() => block.rails_along(self.player.way()),
            // Axles go on from the side of what they're placed against, or else away from the player.
            _ if block.turner().is_some() => block.turned(self.engine_way(target)),
            _ if top => block.other_slab(),
            _ if replaces => block,
            _ => block.turned(target.front - target.pos),
        };
        if self.world.lets_turn(pos, block) { vec![(pos, block)] } else { Vec::new() }
    }

    /// Whether a block could be built here, if nobody is in the way.
    pub(crate) fn has_room(&self, p: IVec3) -> bool {
        (0..HEIGHT).contains(&p.y) && self.world.at(p).is_some_and(|b| b.is_water() || b.has_room())
    }

    fn fits(&self, p: IVec3, block: Block) -> bool {
        self.has_room(p) && !self.is_occupied(p, block)
    }

    /// Where a rock or stick would lie: on the ground, or on the snow there. Sticks that fell aren't lost to it.
    fn placed_lone(&self, block: Block, mut pos: IVec3) -> Option<(IVec3, Block)> {
        pos.y += i32::from(self.world.at(pos)?.is_thin_snow());
        let has_room = self.world.at(pos).is_some_and(|b| b.has_room() && !b.is_litter());
        let lies = self.world.at(pos - IVec3::Y).is_some_and(Block::holds_lone);
        ((0..HEIGHT).contains(&pos.y) && has_room && lies).then_some((pos, block))
    }

    /// Whether something worth having is here, so that nothing is built there, nor against it. Under a whole block of snow
    /// it's only snow to build on. Nor is anything built over webs, or it would be easy to get out of them, but they can be
    /// built against.
    pub(crate) fn is_in_the_way(&self, p: IVec3) -> bool {
        self.world.at(p).is_some_and(|b| b.is_worth_having() && !b.is_spun()) && self.world.buried(p) < 8
    }

    /// Which way an engine, an axle or a wheel faces that's put there: away from the side of what it's against, or else from
    /// the player.
    fn engine_way(&self, target: Target) -> IVec3 {
        let out = target.front - target.pos;
        let replaces = self.world.at(target.pos).is_some_and(Block::is_junk);
        if replaces || out.y != 0 || out == IVec3::ZERO { self.player.way() } else { out }
    }

    /// Whether a slab put there goes in the upper half of its cell, and stairs are upside down: under something, or against the upper half of it.
    fn is_high(&self, target: Target) -> bool {
        let up = (target.front - target.pos).y;
        if up != 0 {
            return up < 0;
        }
        let (eye, dir) = (self.player.eye(1.0), self.player.look_direction());
        let hits = self.world.aimed_at(target.pos).into_iter().filter_map(|part| part.hit(eye, dir));
        let nearest = hits.map(|hit| hit.0).reduce(f32::min);
        nearest.is_some_and(|at| eye.y + dir.y * at > target.pos.y as f32 + 0.5)
    }

    /// The slab of the same that this one makes a whole block of, if it's put there.
    fn completed(&self, slab: Block, Target { pos, front }: Target) -> Option<IVec3> {
        let at = self.world.at(pos)?;
        let open = if at.is_low_slab() { IVec3::Y } else { IVec3::NEG_Y };
        if at.is_slab() && at.whole() == slab.whole() && front == pos + open {
            return Some(pos);
        }
        (self.world.at(front) == Some(slab.other_slab())).then_some(front)
    }

    /// A door here, up from this cell or else from the one below, if there's room.
    fn placed_door(&self, door: Block, pos: IVec3) -> Vec<(IVec3, Block)> {
        let bottom = [pos, pos - IVec3::Y].into_iter().find(|&p| self.fits(p, door) && self.fits(p + IVec3::Y, door));
        bottom.map_or_else(Vec::new, |p| vec![(p, door), (p + IVec3::Y, door.in_its_wood(|_| Block::DoorTop))])
    }

    /// What the button would place now, if there's room, and what it would be placed at.
    fn to_place(&self, target: Option<Target>, pressed: bool) -> Option<(Block, Target)> {
        match self.click(target, pressed)? {
            Click::Place(block, target) => Some((block, target)),
            _ => None,
        }
    }

    /// What the player is about to place: the blocks that would hold, or have to be held.
    pub fn placing(&self) -> Vec<(IVec3, Block)> {
        let Some((block, target)) = self.to_place(self.target(), true) else { return Vec::new() };
        if block.torch().is_some() || block == Block::Snow1 {
            return Vec::new();
        }
        let in_water = |p: IVec3| self.world.at(p).is_some_and(Block::is_water);
        let mut blocks = match Item::Block(block) {
            // It floats.
            ICE => self.placed_ice(target).filter(|b| !in_water(b.0)).into_iter().collect(),
            _ => self.placed(block, target),
        };
        blocks.retain(|b| b.1.holds());
        blocks
    }

    /// Whether someone is where a block would be.
    pub(crate) fn is_occupied(&self, pos: IVec3, block: Block) -> bool {
        // Fences are higher than their block.
        let cells = [Some(pos), block.is_fence().then_some(pos + IVec3::Y)];
        // Someone may lean out over what's lower than its cell.
        let height = block.standing_height();
        let top = pos.y as f32 + if height > 0.0 { height } else { 1.0 };
        cells.into_iter().flatten().any(|p| {
            let sled = self.sleds.iter().any(|s| s.overlaps(p));
            let boat = self.boats.iter().any(|b| b.overlaps(p));
            self.someone_overlaps_under(p, top) || self.animals.overlap(p) || sled || boat
        })
    }

    fn carries_snow(&self, p: IVec3) -> bool {
        self.world.buried(p) == 8
            || self.world.at(p).is_some_and(|b| (b.is_solid() && !b.stands_in_snow()) || self.world.is_iced_with(p, b))
    }

    /// Add a layer of snow to what's there.
    fn put_layer(&mut self, target: Target) -> Option<(IVec3, Block)> {
        let around = [target.pos, target.front].into_iter().find(|&p| {
            let room = self.world.at(p).is_some_and(Block::stands_in_snow) && self.world.buried(p) < 8;
            let ground = p - IVec3::Y;
            let on_step = self.world.at(p).is_some_and(Block::has_step);
            room && !self.world.is_soaked(p)
                && (on_step || self.world.is_firm(ground) || self.world.buried(ground) == 8)
        });
        if let Some(p) = around {
            if !self.inventory.take(Item::Block(Block::Snow1), 1) {
                return None;
            }
            self.world.bury(p, self.world.buried(p) + 1);
            self.world.log_change(p, false);
            return Some((p, Block::Snow1));
        }
        let on_snow = self.world.at(target.pos).is_some_and(Block::is_thin_snow);
        let pos = if on_snow { target.pos } else { target.front };
        let there = self.world.at(pos)?;
        let gives_way = there == Block::Air || there == Block::Sticks || there.is_tall_grass();
        let block = match there.snow().filter(|_| there.is_thin_snow()) {
            Some((layers, _)) => Block::of_snow(layers + 1),
            None if gives_way && self.carries_snow(pos - IVec3::Y) => Block::Snow1,
            None => return None,
        };
        let in_the_way = self.someone_overlaps_under(pos, pos.y as f32 + block.standing_height());
        if !(0..HEIGHT).contains(&pos.y) || in_the_way || !self.inventory.take(Item::Block(Block::Snow1), 1) {
            return None;
        }
        self.world.set(pos, block);
        self.chill(pos);
        Some((pos, block))
    }

    /// Open or close a door or gate, and those right above and below it, or only a trapdoor.
    fn toggle(&mut self, pos: IVec3, block: Block, to: Block) {
        let mut doors = vec![pos];
        for step in [IVec3::Y, IVec3::NEG_Y].into_iter().filter(|_| block.trapdoor().is_none()) {
            doors.extend((1..8).map(|i| pos + step * i).take_while(|&p| {
                let is_same = |b: Block| {
                    b.in_spruce() == block.in_spruce()
                        || (b.is_door() && block.is_door() && b.is_solid() == block.is_solid())
                };
                self.world.at(p).is_some_and(is_same)
            }));
        }
        if to.is_solid() && doors.iter().any(|&p| self.is_occupied(p, to)) {
            return;
        }
        self.make_noise(Sound::Door, pos.as_vec3() + 0.5);
        for p in doors {
            if let Some(to) = self.world.at(p).and_then(Block::toggled) {
                self.world.set(p, to);
            }
        }
        if !to.is_solid() {
            self.world.sink(pos.x, pos.z);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::milk::Vessel;
    use crate::{Cure, Meat, Piece};

    #[test]
    fn water_around_a_block_is_seen_past_it_and_not_from_within() {
        let mut sim = crate::made::sim(1, 1);
        let eye = sim.player.eye(1.0).floor().as_ivec3();
        (sim.player.yaw, sim.player.pitch) = (0.0, 0.0);
        let ahead = sim.player.look_direction().round().as_ivec3();
        for y in -1..=1 {
            (0..4).for_each(|far| sim.world.set(eye + ahead * far + IVec3::Y * y, Block::Air));
        }
        sim.world.set(eye + ahead * 3, Block::Stone);
        // It's under or over where they look.
        let slab = if sim.player.eye(1.0).y.fract() > 0.5 { Block::Slab } else { Block::TopSlab };
        sim.world.set_soaked(eye + ahead * 2, slab, Some(14));
        assert!(sim.looks_at_water());
        assert_eq!(sim.looked_at(9.0), Some(eye + ahead * 2));
        sim.world.set_soaked(eye, Block::OpenDoor, Some(14));
        assert_eq!(sim.looked_at(9.0), Some(eye + ahead * 3), "it's in the water itself");
    }

    #[test]
    fn ice_around_a_block_stops_a_look_and_keeps_its_snow_without_the_block() {
        let mut sim = crate::made::sim(1, 1);
        let p = sim.player.eye(1.0).floor().as_ivec3() - IVec3::Y * 2;
        (0..=2).for_each(|up| sim.world.set(p + IVec3::Y * up, Block::Air));
        sim.world.set(p - IVec3::Y, Block::Stone);
        sim.world.set_soaked(p, Block::Fence, Some(14));
        // Past the post.
        sim.player.look_at(p.as_vec3() + Vec3::new(0.1, 0.3, 0.1));
        sim.world.freeze(p, Block::Ice);
        assert_eq!(sim.look(9.0, false).map(|t| t.pos), Some(p));
        sim.world.pile(p, 3);
        sim.gather(p, Block::Fence);
        assert_eq!((sim.world.at(p), sim.world.snow_on(p)), (Some(Block::Ice), 3));
    }

    /// A slab that's looked at from above, under as much water as that.
    fn over_slab(fill: u8) -> bool {
        let mut sim = crate::made::sim(1, 1);
        let p = sim.player.eye(1.0).floor().as_ivec3() - IVec3::Y * 2;
        (0..=2).for_each(|up| sim.world.set(p + IVec3::Y * up, Block::Air));
        sim.world.set_soaked(p, Block::Slab, Some(fill));
        sim.player.look_at(p.as_vec3() + Vec3::new(0.5, 0.5, 0.5));
        assert_eq!(sim.target().map(|t| t.pos), Some(p));
        sim.looks_at_water()
    }

    #[test]
    fn a_block_comes_before_the_water_at_its_foot_but_not_before_what_covers_it() {
        assert!(over_slab(14));
        assert!(!over_slab(1));
    }

    #[test]
    fn every_wood_takes_as_long_to_break() {
        assert!(Block::ALL.iter().all(|&b| dig_time(b) == dig_time(b.in_spruce())));
    }

    #[test]
    fn small_things_are_eaten_by_the_handful() {
        let small = Item::Meat(Meat::Game(Piece::Small), Cure::Roast);
        let few = [Item::Berries(crate::Berry::Blueberry), small, Item::Turnip, Item::Honey];
        assert_eq!(few.map(|item| mouthful(item.food().unwrap())), [5, 5, 1, 1]);
        let (mut hands, mut inventory, mut vitals) =
            (Hands::default(), Inventory::default(), Vitals { food: 50.0, ..Vitals::default() });
        inventory.add(small, 7);
        hands.eating = Some((small, EAT_TIME));
        hands.swallow(small, &mut inventory, &mut vitals);
        assert_eq!(inventory.count(small), 2);
        assert_eq!(vitals.food, 50.0 + Vitals::filled_by(5.0 * small.food().unwrap()));
    }

    #[test]
    fn metal_digs_faster_than_stone_but_only_what_it_is_for() {
        let time = |block, held| time_with(block, held).0;
        let copper = |tool| Some(Item::Tool(tool, Metal::Copper));
        let stone = time(Block::Stone, Some(Item::Pick));
        assert!(time(Block::Stone, copper(Tool::Pick)) < stone);
        // But those of stone do for everything.
        for ore in Metal::ALL.into_iter().filter_map(Metal::ore) {
            assert_eq!(time(ore, Some(Item::Pick)), stone, "{ore:?}");
        }
        assert!(time(Block::SpruceLog, copper(Tool::Axe)) < time(Block::SpruceLog, Some(Item::Hatchet)));
        assert_eq!(time(Block::Dirt, copper(Tool::Sword)), time(Block::Dirt, None));
    }

    #[test]
    fn springs_cant_be_broken() {
        assert!(crate::rivers::Tier::ALL.iter().all(|tier| dig_time(tier.block()) == (f32::INFINITY, None)));
    }

    #[test]
    fn cave_fungi_give_something_to_eat() {
        let given = drops(Block::CaveFungus, IVec3::ZERO, 0);
        assert!(!given.is_empty() && given.iter().all(|(item, count)| item.food().is_some() && *count > 0));
    }

    #[test]
    fn earth_stays_what_it_is_when_tilled_and_dug_up() {
        for (ground, tilled, earth) in [
            (Block::Grass, Some(Block::Soil), Block::Dirt),
            (Block::LushGrass, Some(Block::DarkSoil), Block::DarkEarth),
            (Block::DarkEarth, Some(Block::DarkSoil), Block::DarkEarth),
            (Block::SandyLichen, None, Block::Sand),
            (Block::Sand, None, Block::Sand),
        ] {
            assert_eq!(ground.tilled(), tilled, "{ground:?}");
            assert!(tilled.is_none_or(Block::is_tilled), "it can be sown on");
            for dug in tilled.into_iter().chain([ground]) {
                assert_eq!(drops(dug, IVec3::ZERO, 0), [(Item::Block(earth), 1)], "{dug:?}");
            }
        }
    }

    /// What ten of a plant give, each in its own place.
    fn ten_give(block: Block, item: Item) -> u32 {
        let places = (1..=2).flat_map(|x| (-2..=2).map(move |z| IVec3::new(x, 0, z)));
        places.flat_map(|p| drops(block, p, 0)).filter(|d| d.0 == item).map(|d| d.1).sum()
    }

    #[test]
    fn many_plants_give_fiber() {
        for (block, least, most) in [
            (Block::TallGrass1, 0, 0),
            (Block::TallGrass2, 1, 9),
            (Block::TallGrass3, 10, 10),
            (Block::Fireweed, 10, 10),
            (Block::Sedge, 10, 10),
            (Block::Shrub, 10, 10),
            (Block::WildFlax, 20, 20),
            (Block::RipeBarley, 20, 20),
            (Block::Mushroom, 0, 0),
        ] {
            let fiber = ten_give(block, Item::Fiber);
            assert!((least..=most).contains(&fiber), "{block:?} {fiber}");
            assert!(dig_time(block).0 < 0.1, "{block:?} comes out at once");
        }
    }

    #[test]
    fn leaves_give_themselves_or_a_stick_by_chance() {
        for block in [Block::SpruceLeaves, Block::PineLeaves] {
            // In the same place each time, as when they're put back.
            let sticks = (0..300).filter(|&now| {
                let given: Vec<_> = drops(block, IVec3::new(3, 70, -5), now).into_iter().filter(|d| d.1 > 0).collect();
                assert!(given == [(Item::Block(block), 1)] || given == [(Item::Stick, 1)], "{block:?} {given:?}");
                given[0].0 == Item::Stick
            });
            assert!((70..130).contains(&sticks.count()), "{block:?}");
        }
    }

    #[test]
    fn wild_crops_give_their_seeds() {
        for (block, seeds) in [
            (Block::WildTurnip, Item::TurnipSeeds),
            (Block::WildCabbage, Item::CabbageSeeds),
            (Block::WildFlax, Item::FlaxSeeds),
        ] {
            assert_eq!(ten_give(block, seeds), 10, "{block:?}");
            assert!(dig_time(block).0 < 0.1, "{block:?} comes out at once");
        }
    }

    #[test]
    fn a_fire_makes_pots_cheese_and_roasts() {
        const ROAST_MEAT: Item = Item::Meat(Meat::Game(Piece::Small), Cure::Roast);
        let [pot, bucket] = Vessel::ALL.map(Vessel::empty);
        let [potful, bucketful] = Vessel::ALL.map(Item::Milk);
        for (from, makes) in [
            (Item::UnfiredPot, &[(pot, 1)][..]),
            (potful, &[(Item::Cheese, 1), (pot, 1)]),
            (bucketful, &[(Item::Cheese, 2), (bucket, 1)]),
            (Item::Turnip, &[(Item::RoastTurnip, 1)]),
            (Item::Meat(Meat::Game(Piece::Small), Cure::Raw), &[(ROAST_MEAT, 1)]),
            (Item::Meat(Meat::Game(Piece::Small), Cure::Dried), &[(ROAST_MEAT, 1)]),
        ] {
            let Some(Tending::Roast(roast)) = Block::LitCampfire.tended_with(from) else { panic!("{from:?}") };
            let mut inventory = Inventory::default();
            inventory.add(from, 1);
            inventory.roast(from, roast);
            assert_eq!(inventory.count(from), 0, "{from:?}");
            assert!(makes.iter().all(|&(item, count)| inventory.count(item) == count), "{from:?}");
        }
        assert!(Item::RoastTurnip.food() > Item::Turnip.food());
    }

    #[test]
    fn eating_is_heard_once_for_each_piece_and_the_pot_of_milk_stays() {
        let (berries, milk) = (Item::Berries(crate::Berry::Blueberry), Item::Milk(Vessel::Pot));
        for (item, feeds, left) in [(berries, 0.0, None), (milk, 4.0, Some(Vessel::Pot.empty()))] {
            let mut hands = Hands { eating: Some((item, 0.0)), ..Hands::default() };
            let (mut inventory, mut vitals) = (Inventory::default(), Vitals { food: 50.0, ..Vitals::default() });
            inventory.add(item, 1);
            let ticks = (1.5 / TICK) as u32;
            let mut heard = Vec::new();
            for _ in 0..ticks {
                let (sound, swallows) = hands.go_on_eating(inventory.held());
                heard.extend(sound);
                if swallows {
                    hands.swallow(item, &mut inventory, &mut vitals);
                }
            }
            assert_eq!((heard, inventory.held()), (vec![Sound::Eat], left));
            assert!(inventory.count(item) == 0 && vitals.food > 50.0 + feeds);
        }
    }

    #[test]
    fn nothing_is_built_where_something_worth_having_is() {
        use crate::item::TORCH;

        let mut sim = crate::made::sim(1, 2);
        sim.animals.spawning = false;
        let feet = sim.player.pos.floor().as_ivec3();
        for (x, y, z) in (-4..=4).flat_map(|x| (-1..4).flat_map(move |y| (-4..=4).map(move |z| (x, y, z)))) {
            sim.world.set(feet + IVec3::new(x, y, z), if y < 0 { Block::Dirt } else { Block::Air });
        }
        let (bush, next) = (feet - IVec3::Z * 2, feet - IVec3::new(1, 0, 2));
        let on = |pos: IVec3, way: IVec3| Target { pos, front: pos + way };
        // At it, at the ground under it, and from beside it.
        let aims = [on(bush, IVec3::Y), on(bush, IVec3::Z), on(bush - IVec3::Y, IVec3::Y), on(next, IVec3::X)];
        sim.world.set(bush, Block::BlueberryBush);
        sim.world.set(next, Block::Stone);
        for item in
            [Block::Planks, Block::Door, Block::Bed, Block::Campfire].map(Item::Block).into_iter().chain([TORCH])
        {
            sim.inventory.add(item, 1);
            let Item::Block(block) = item else { unreachable!() };
            for aim in aims {
                assert_eq!(sim.put(block, aim), None, "{item:?} at {aim:?}");
                assert_eq!((sim.world.at(bush), sim.inventory.count(item)), (Some(Block::BlueberryBush), 1));
            }
        }
        // What's deep in snow can be built on.
        sim.world.bury(bush, 8);
        assert_eq!(sim.put(Block::Planks, aims[0]), Some((bush + IVec3::Y, Block::Planks)));
        assert_eq!(sim.world.at(bush), Some(Block::BlueberryBush));
        // And shrubs are built over.
        sim.world.set(bush, Block::Shrub);
        sim.inventory.add(Item::Block(Block::Planks), 1);
        assert_eq!(sim.put(Block::Planks, aims[0]), Some((bush, Block::Planks)));
    }

    #[test]
    fn only_snow_spares_the_shovel() {
        for snow in (1..=8).map(Block::of_snow).chain([Block::PackedSnow]) {
            assert!(!wears_tools(snow), "{snow:?}");
        }
        for block in [Block::Dirt, Block::Gravel, Block::Mound, Block::LooseDirt, Block::Ice] {
            assert!(wears_tools(block), "{block:?}");
        }
    }

    #[test]
    fn coal_and_anything_made_of_wood_burn() {
        let burns = |item| match Block::Campfire.tended_with(item) {
            Some(Tending::Fuel(seconds)) => seconds,
            _ => 0.0,
        };
        let [plank, stick] = [Item::Block(Block::Planks), Item::Stick].map(burns);
        assert!(plank > 0.0 && stick > 0.0);
        let blocks = [
            (Block::Door, 3.0 * plank),
            (Block::Trapdoor, 2.0 * plank),
            (Block::Bed, 3.0 * plank),
            (Block::Stairs, 0.75 * plank),
            (Block::Slab, 0.5 * plank),
            (Block::Fence, 0.5 * plank + stick),
            (Block::Gate, 2.0 * plank + 2.0 * stick),
            (Block::Crate, 4.0 * plank + 2.0 * stick),
            (Block::Rack, 2.0 * plank),
            (Block::Window, 2.0 * plank),
            (Block::Rails, 0.5 * plank + stick),
            (Block::Ladder, plank),
        ];
        let things = blocks.map(|(block, fuel)| (Item::Block(block), fuel)).into_iter();
        for (item, fuel) in things.chain([(Item::Sled, 4.0 * plank + 6.0 * stick), (Item::Coal, 12.0 * plank)]) {
            assert!((burns(item) - fuel).abs() < 0.1, "{item:?} burns for {}, not {fuel}", burns(item));
        }
        use Block::*;
        let stony = [PackedSnow, Campfire, Mill, Bellows, ClayStairs, StoneWall];
        let metal = [CopperRails, SteelRails, WaterWheel, Windmill, SmallEngine];
        let others = [Item::Hatchet, Item::Spear, crate::LIT_TORCH, Item::Cart];
        for item in others.into_iter().chain(stony.into_iter().chain(metal).map(Item::Block)) {
            assert_eq!(item.fuel(), None, "{item:?}");
        }
    }

    /// Stairs, slabs and walls are made of bricks, hold like them, and come back as they were when they're dug.
    #[test]
    fn bricks_come_in_shapes() {
        use Block::*;
        for (whole, shapes) in
            [(ClayBricks, [ClayStairs, ClaySlab, ClayWall]), (StoneBricks, [StoneStairs, StoneSlab, StoneWall])]
        {
            for shape in shapes {
                let item = Item::Block(shape);
                let recipe = crate::RECIPES.iter().find(|r| r.makes.0 == item).expect("it can be made");
                assert!(recipe.needs.iter().all(|need| need.0 == crate::Need::One(Item::Block(whole))), "{shape:?}");
                assert!(shape.is_bricks() && shape.whole() == whole && dig_time(shape) == dig_time(whole));
            }
            for block in Block::ALL.iter().copied().filter(|b| b.whole() == whole && *b != whole) {
                let given = drops(block, IVec3::ZERO, 0);
                assert!(given.len() == 1 && shapes.map(|s| (Item::Block(s), 1)).contains(&given[0]), "{block:?}");
                assert_eq!(block.is_stairs(), given[0].0 == Item::Block(shapes[0]), "{block:?}");
            }
        }
        assert_eq!(drops(UpsideDownStairsEast, IVec3::ZERO, 0), [(Item::Block(Stairs), 1)]);
    }

    #[test]
    fn a_full_chest_or_crate_is_lifted_onto_a_sled_unless_it_is_of_stone() {
        let of_wood = [(Block::Chest, true), (Block::Crate, true)];
        for (block, lifted) in of_wood.into_iter().chain([(Block::StoneChest, false), (Block::StoneCrate, false)]) {
            let mut sim = crate::made::sim(1, 1);
            sim.inventory.add(Item::Tool(crate::Tool::Pick, crate::Metal::Steel), 1);
            sim.tick(&Input::default());
            let p = sim.player.pos.floor().as_ivec3() + IVec3::new(0, 0, -2);
            sim.player.look_at(p.as_vec3() + 0.5);
            sim.world.set(p, block);
            if block.is_chest() {
                let mut chest = crate::Chest::default();
                chest.items.add(Item::Rock, 3);
                sim.chests.insert(p, chest);
            } else {
                let mut stored = crate::food::Stored::new(Item::Rock);
                stored.pile.add(Batch { rot: 0.0, count: 3 });
                sim.crates.insert(p, stored);
            }
            sim.sleds.push(crate::Sled::at(p.as_vec3() + Vec3::new(2.0, 0.0, 0.5), 0.0));
            for _ in 0..120 {
                sim.tick(&Input { dig: true, ..Default::default() });
            }
            assert_eq!(sim.sleds[0].crates[0].is_some(), lifted, "{block:?}");
            let is_full = sim.chests.contains_key(&p) || sim.crates.contains_key(&p);
            assert_eq!(sim.world.at(p) == Some(block) && is_full, !lifted, "{block:?}");
        }
    }

    #[test]
    fn molten_metal_stays_in_its_cast_and_any_part_of_an_engine_is_picked() {
        let mut sim = crate::made::sim(1, 1);
        sim.collapses = false;
        let pick = Item::Tool(crate::Tool::Pick, crate::Metal::Steel);
        sim.inventory.add(pick, 1);
        sim.inventory.add(Item::Block(Block::MediumEngine), 1);
        sim.tick(&Input::default());
        let p = sim.player.pos.floor().as_ivec3() + IVec3::new(0, 1, -2);
        sim.player.look_at(p.as_vec3() + Vec3::new(0.5, 0.3, 0.5));
        sim.world.set(p, Block::Cast);
        for (temperature, stays) in [(5000.0, true), (0.0, false)] {
            let mut stored = crate::food::Stored::new(Item::Ingot(crate::Metal::Copper));
            stored.pile.add(Batch { rot: 0.0, count: 2 });
            stored.temperature = temperature;
            sim.crates.insert(p, stored);
            for _ in 0..120 {
                sim.tick(&Input { dig: true, ..Default::default() });
            }
            assert_eq!(sim.world.at(p) == Some(Block::Cast), stays, "{temperature}");
        }

        let engine = crate::engines::Engine::new(IVec3::X, 0.0);
        let rest = crate::block::EngineSize::Medium.rest(engine.way).next().unwrap();
        sim.put_engine(p - rest, crate::block::EngineSize::Medium, engine);
        assert_eq!((sim.world.at(p), sim.inventory.held()), (Some(Block::EnginePart), Some(pick)));
        sim.pick_block();
        assert_eq!(sim.inventory.held(), Some(Item::Block(Block::MediumEngine)));
    }

    /// What the button does with the block that someone looks at, with these in hand.
    fn click_at(block: Block, held: Item, off_hand: Option<Item>, pressed: bool) -> Option<Click> {
        let mut sim = looking_at(block);
        if let Some(item) = off_hand {
            sim.inventory.add(item, 1);
            sim.inventory.swap_hands();
        }
        sim.inventory.add(held, 1);
        assert_eq!((sim.inventory.held(), sim.inventory.off_hand()), (Some(held), off_hand));
        sim.click(sim.target(), pressed)
    }

    fn looking_at(block: Block) -> Sim {
        let mut sim = crate::made::sim(1, 1);
        sim.animals.spawning = false;
        let p = sim.player.pos.floor().as_ivec3() + IVec3::new(0, 1, -2);
        sim.world.set(p, block);
        sim.player.look_at(p.as_vec3() + 0.5);
        assert_eq!(sim.target().map(|t| t.pos), Some(p));
        sim
    }

    #[test]
    fn what_is_looked_at_is_used_before_what_is_in_hand() {
        let (planks, pot, stick) = (Item::Block(Block::Planks), Item::Block(Block::Pot), Item::Stick);
        let places = |click, block| matches!(click, Some(Click::Place(b, _)) if b == block);
        let clay = Item::Block(Block::Clay);
        assert!(places(click_at(Block::Stone, planks, Some(clay), true), Block::Planks), "the main hand comes first");
        assert!(places(click_at(Block::Stone, planks, None, false), Block::Planks), "more of them");
        assert_eq!(click_at(Block::Stone, pot, None, false), Some(Click::Wait), "one for each click");
        assert!(matches!(click_at(Block::Chest, planks, None, true), Some(Click::OpenChest(..))));
        let burns = click_at(Block::Campfire, planks, None, true);
        assert!(matches!(burns, Some(Click::Tend(.., Tending::Fuel(_)))), "{burns:?}");
        assert!(matches!(click_at(Block::Bellows, planks, None, true), Some(Click::Pump(_))));
        // A tool is of no use by itself, but what's eaten is, even by who isn't hungry.
        assert!(places(click_at(Block::Stone, Item::Hatchet, Some(stick), true), Block::LoneStick));
        assert_eq!(click_at(Block::Stone, Item::Turnip, Some(stick), true), Some(Click::Eat(Item::Turnip)));
    }

    #[test]
    fn the_click_after_peeling_a_birch_places_again() {
        let mut sim = looking_at(Block::Stone);
        sim.inventory.add(Item::Block(Block::Planks), 1);
        sim.inventory.swap_hands();
        sim.hands.peeled = true;
        assert_eq!(sim.to_place(sim.target(), false), None, "it's still held");
        assert!(sim.to_place(sim.target(), true).is_some());
    }
}
