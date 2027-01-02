use crate::chairs::SEAT;
use crate::food::{CHEST_HOLDS, CRATE_HOLDS, IRON_BOUND_HOLDS, STONE_HOLDS};
use crate::torches::TorchKind;
use crate::{COALS, FADES, Item};
use glam::{IVec3, Vec3};
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::sync::LazyLock;

/// Something about each block, by its number. There's room for more of them.
pub type Table<T> = [T; 1024];

// More blocks than that need a bigger one.
const _: () = assert!(Block::ALL.len() <= size_of::<Table<u8>>());

/// Defines `Block`, with a name for each: what the player and save files call it.
macro_rules! blocks {
    ($($(#[$doc:meta])* $block:ident = $name:literal,)*) => {
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
        #[repr(u16)]
        pub enum Block {
            #[default]
            Air,
            $($(#[$doc])* $block,)*
        }

        impl Block {
            pub const ALL: &[Block] = &[Block::Air, $(Block::$block,)*];

            pub fn name(self) -> &'static str {
                match self {
                    Block::Air => "air",
                    $(Block::$block => $name,)*
                }
            }
        }
    };
}

blocks! {
    Water = "water",
    /// Stages of water freezing over, in order. The first doesn't carry anything.
    ThinIce = "thin ice",
    Ice = "ice",
    ThickIce = "thick ice",
    /// Ice that isn't on water: what the player mined, and placed. In order.
    IceLayer1 = "ice layer",
    IceLayer2 = "2 ice layers",
    IceLayer3 = "3 ice layers",
    IceLayer4 = "4 ice layers",
    IceLayer5 = "5 ice layers",
    IceLayer6 = "6 ice layers",
    IceLayer7 = "7 ice layers",
    IceBlock = "block of ice",
    Stone = "stone",
    /// Other rocks that the ground is made of: see `rock`.
    Granite = "granite",
    Slate = "slate",
    Limestone = "limestone",
    Gravel = "gravel",
    Dirt = "dirt",
    Grass = "grass",
    /// Forest floor: dirt under fallen needles.
    Needles = "needles",
    Moss = "moss",
    /// Pale, on dry ground.
    Lichen = "lichen",
    /// Rich soil.
    DarkEarth = "dark earth",
    /// The only thing that grows over dark earth, and over nothing else.
    LushGrass = "lush grass",
    Sand = "sand",
    /// The same for sand.
    SandyLichen = "sandy lichen",
    BogMoss = "bog moss",
    /// The bottom of a bog's pools, which are dark with it.
    Peat = "peat",
    Mud = "mud",
    Clay = "clay",
    /// Sticks out of the ground here and there.
    RockSalt = "rock salt",
    CopperOre = "copper ore",
    IronOre = "iron ore",
    TitaniumOre = "titanium ore",
    MysteryOre = "??? ore",
    /// Where water comes out of the ground, by how much. They can't be broken.
    SmallSpring = "small spring",
    Spring = "spring",
    LargeSpring = "large spring",
    /// Its water comes out hot.
    HotSpring = "hot spring",
    Snow = "snow",
    SpruceLog = "spruce log",
    SpruceLeaves = "spruce leaves",
    BirchLog = "birch log",
    /// Logs on their side, along x or z. The item is the upright one.
    SpruceLogX = "spruce log along x",
    SpruceLogZ = "spruce log along z",
    BirchLogX = "birch log along x",
    BirchLogZ = "birch log along z",
    BirchLeaves = "birch leaves",
    /// The trunks of small trees, which don't fill their cell.
    ThinBirchLog = "thin birch log",
    ThinSpruceLog = "thin spruce log",
    PineLog = "pine log",
    PineLeaves = "pine leaves",
    LarchLog = "larch log",
    LarchLeaves = "larch leaves",
    DeadLog = "dead log",
    ThinPineLog = "thin pine log",
    ThinLarchLog = "thin larch log",
    ThinPineLogX = "thin pine log along x",
    ThinPineLogZ = "thin pine log along z",
    ThinLarchLogX = "thin larch log along x",
    ThinLarchLogZ = "thin larch log along z",
    ThinBirchLogX = "thin birch log along x",
    ThinBirchLogZ = "thin birch log along z",
    ThinSpruceLogX = "thin spruce log along x",
    ThinSpruceLogZ = "thin spruce log along z",
    PineLogX = "pine log along x",
    PineLogZ = "pine log along z",
    LarchLogX = "larch log along x",
    LarchLogZ = "larch log along z",
    DeadLogX = "dead log along x",
    DeadLogZ = "dead log along z",
    /// Of spruce, as is all that's made of planks and doesn't say what of. Those of other wood differ in looks only: see `wood`.
    Planks = "spruce planks",
    PinePlanks = "pine planks",
    LarchPlanks = "larch planks",
    BirchPlanks = "birch planks",
    DeadPlanks = "weathered planks",
    /// The bottom of a door. It's also the item.
    Door = "spruce door",
    DoorTop = "top of a door",
    /// Too high to jump over, for anything but wolves, bears and dragons.
    Fence = "spruce fence",
    OpenDoor = "open door",
    OpenDoorTop = "top of an open door",
    /// Like a fence until it's opened.
    Gate = "spruce fence gate",
    OpenGate = "open fence gate",
    /// The foot of a bed, by which way its head is: in the order of `WAYS`. The first is also the item.
    Bed = "bed",
    BedEast = "bed to the east",
    BedSouth = "bed to the south",
    BedWest = "bed to the west",
    /// The same for the head.
    BedHead = "head of a bed",
    BedHeadEast = "head of a bed to the east",
    BedHeadSouth = "head of a bed to the south",
    BedHeadWest = "head of a bed to the west",
    /// Straw for a tame goose or hare to sleep on, which is also the nest of a goose: see `beds`. In order.
    SmallBed = "small animal bed",
    SmallBed1 = "small animal bed with an egg",
    SmallBed2 = "small animal bed with 2 eggs",
    SmallBed3 = "small animal bed with 3 eggs",
    SmallBed4 = "small animal bed with 4 eggs",
    /// Half of one for a tame deer, by which way the other half is: in the order of `WAYS`. The first is also the item.
    LargeBed = "large animal bed",
    LargeBedEast = "large animal bed to the east",
    LargeBedSouth = "large animal bed to the south",
    LargeBedWest = "large animal bed to the west",
    /// Holds one kind of anything. What's in it is in `Sim::crates`.
    Crate = "spruce crate",
    /// Rawhide in a frame. Light gets through, but it can't be seen through.
    Window = "spruce rawhide window",
    /// To hang food and hides on, to dry or in smoke. That's in `Sim::crates` too.
    Rack = "spruce rack",
    /// Holds a few of many kinds of things. They're in `Sim::chests`.
    Chest = "spruce chest",
    /// To sit in, by which way its back is: in the order of `WAYS`. The first is also the item.
    Chair = "spruce chair",
    ChairEast = "spruce chair facing west",
    ChairSouth = "spruce chair facing north",
    ChairWest = "spruce chair facing east",
    /// Has a few slots, for one thing each. Those are in `Sim::tables`.
    Table = "spruce table",
    /// The same, with a candle on it that burns.
    LitTable = "lit spruce table",
    /// Has slots like a table, by which way its back is: in the order of `WAYS`. The first is also the item.
    Shelf = "spruce shelf",
    ShelfEast = "spruce shelf facing west",
    ShelfSouth = "spruce shelf facing north",
    ShelfWest = "spruce shelf facing east",
    /// The same, with a candle on it that burns.
    LitShelf = "lit spruce shelf",
    LitShelfEast = "lit spruce shelf facing west",
    LitShelfSouth = "lit spruce shelf facing north",
    LitShelfWest = "lit spruce shelf facing east",
    Campfire = "campfire",
    /// How long it still burns is in `Sim::fires`.
    LitCampfire = "lit campfire",
    /// What becomes of it as it runs out of fuel, in order.
    LowCampfire = "low campfire",
    DyingCampfire = "dying campfire",
    Coals = "coals",
    DyingCoals = "dying coals",
    /// Bushes of each `Berry`, in order: one in each state of `Bush`. The first is also the item, to plant.
    YoungBlueberryBush = "young blueberry bush",
    BlueberryBush = "blueberry bush",
    RipeBlueberryBush = "ripe blueberry bush",
    UnhealthyBlueberryBush = "unhealthy blueberry bush",
    DeadBlueberryBush = "dead blueberry bush",
    YoungLingonberryBush = "young lingonberry bush",
    LingonberryBush = "lingonberry bush",
    RipeLingonberryBush = "ripe lingonberry bush",
    UnhealthyLingonberryBush = "unhealthy lingonberry bush",
    DeadLingonberryBush = "dead lingonberry bush",
    YoungRaspberryBush = "young raspberry bush",
    RaspberryBush = "raspberry bush",
    RipeRaspberryBush = "ripe raspberry bush",
    UnhealthyRaspberryBush = "unhealthy raspberry bush",
    DeadRaspberryBush = "dead raspberry bush",
    /// Only animals eat it. The first is also the item, to plant.
    SmallClover = "small clover",
    Clover = "clover",
    Mushroom = "mushroom",
    /// Low, without any berries yet.
    Shrub = "low shrub",
    /// The rusty grass of bogs.
    Sedge = "sedge",
    SpruceSapling = "spruce sapling",
    BirchSapling = "birch sapling",
    PineSapling = "pine sapling",
    LarchSapling = "larch sapling",
    /// Loose stones lying on the ground.
    Pebbles = "pebbles",
    /// The same, of metals. The item is `Item::Nugget`.
    CopperNugget = "loose copper nugget",
    IronNugget = "loose iron nugget",
    /// Fallen from trees. On snow that's less than a block, they're in the cell above, but lie on it.
    Sticks = "sticks",
    /// One of either, put there by a player. Another makes it `Pebbles` or `Sticks`. The items are `Item::Rock` and
    /// `Item::Stick`.
    LoneRock = "lone rock",
    LoneStick = "lone stick",
    /// Less than a full block of snow, in order.
    Snow1 = "snow layer",
    Snow2 = "2 snow layers",
    Snow3 = "3 snow layers",
    Snow4 = "4 snow layers",
    Snow5 = "5 snow layers",
    Snow6 = "6 snow layers",
    Snow7 = "7 snow layers",
    /// To build with.
    PackedSnow = "packed snow",
    /// Stages of growth, in order. The last two are two blocks high.
    TallGrass1 = "sprouting grass",
    TallGrass2 = "short grass",
    TallGrass3 = "tall grass",
    /// Grass that blooms, when it's as high as that.
    Fireweed = "fireweed",
    Buttercup = "buttercup",
    Harebell = "harebell",
    /// Crops that grow by themselves. They're only good for their seeds, and flax for some fiber.
    WildTurnip = "wild turnip",
    WildCabbage = "wild cabbage",
    WildFlax = "wild flax",
    TallGrass4 = "taller grass",
    TallGrass5 = "seeding grass",
    TallGrassTop4 = "top of taller grass",
    TallGrassTop5 = "top of seeding grass",
    /// Grass a block or more high, with snow on it: in order of how many layers lie around it.
    SnowyGrass1 = "snowy grass in 1 snow layers",
    SnowyGrass2 = "snowy grass in 2 snow layers",
    SnowyGrass3 = "snowy grass in 3 snow layers",
    SnowyGrass4 = "snowy grass in 4 snow layers",
    SnowyGrass5 = "snowy grass in 5 snow layers",
    SnowyGrass6 = "snowy grass in 6 snow layers",
    SnowyGrass7 = "snowy grass in 7 snow layers",
    /// For sowing, and only made with a hoe.
    Soil = "tilled soil",
    DarkSoil = "tilled dark earth",
    /// The same, when it's too cold for crops: see `Block::when`.
    FrozenSoil = "frozen soil",
    FrozenDarkSoil = "frozen dark earth",
    /// The same four, once a bone was used on them: see `Block::fertilized`.
    FertileSoil = "fertilized soil",
    FertileDarkSoil = "fertilized dark earth",
    FrozenFertileSoil = "frozen fertilized soil",
    FrozenFertileDarkSoil = "frozen fertilized dark earth",
    /// What animals dug out of a burrow: the heap, and what's strewn around it, of each kind of ground. See `Block::dug_out`.
    Mound = "mound of dirt",
    LooseDirt = "loose dirt",
    DarkEarthMound = "mound of dark earth",
    LooseDarkEarth = "loose dark earth",
    SandMound = "mound of sand",
    LooseSand = "loose sand",
    MudMound = "mound of mud",
    LooseMud = "loose mud",
    ClayMound = "mound of clay",
    LooseClay = "loose clay",
    GravelMound = "mound of gravel",
    LooseGravel = "loose gravel",
    /// Stages of growth, in order, and frozen: as many of each crop that's sown, in the order of `Sown::FIELD`.
    Barley1 = "sprouting barley",
    Barley2 = "young barley",
    Barley3 = "green barley",
    RipeBarley = "ripe barley",
    FrozenBarley = "frozen barley",
    Turnip1 = "sprouting turnip",
    Turnip2 = "young turnip",
    Turnip3 = "green turnip",
    RipeTurnip = "ripe turnip",
    FrozenTurnip = "frozen turnip",
    Cabbage1 = "sprouting cabbage",
    Cabbage2 = "young cabbage",
    Cabbage3 = "green cabbage",
    RipeCabbage = "ripe cabbage",
    FrozenCabbage = "frozen cabbage",
    Flax1 = "sprouting flax",
    Flax2 = "young flax",
    Flax3 = "flax in bloom",
    RipeFlax = "ripe flax",
    FrozenFlax = "frozen flax",
    /// A torch, by where what it's on is: below, or to one of the `WAYS`. The first is also the item. How long it still
    /// burns is in `Sim::torches`.
    Torch = "torch",
    TorchNorth = "torch on a wall to the north",
    TorchEast = "torch on a wall to the east",
    TorchSouth = "torch on a wall to the south",
    TorchWest = "torch on a wall to the west",
    /// The same, burning.
    LitTorch = "lit torch",
    LitTorchNorth = "lit torch on a wall to the north",
    LitTorchEast = "lit torch on a wall to the east",
    LitTorchSouth = "lit torch on a wall to the south",
    LitTorchWest = "lit torch on a wall to the west",
    /// By which way they go up: in the order of `WAYS`. The first is also the item.
    Stairs = "spruce stairs",
    StairsEast = "stairs up to the east",
    StairsSouth = "stairs up to the south",
    StairsWest = "stairs up to the west",
    /// Sticks and mud that beavers built with.
    Lodge = "beaver lodge",
    /// What they store underwater to eat.
    Branches = "pile of branches",
    /// What's left of a tree that they felled.
    Stump = "gnawed stump",
    /// Of a bird, by how many eggs are in it.
    Nest = "nest",
    Nest1 = "nest with an egg",
    Nest2 = "nest with 2 eggs",
    Nest3 = "nest with 3 eggs",
    Nest4 = "nest with 4 eggs",
    /// Half of a block of planks, in the lower or the upper half of its cell. The first is also the item.
    Slab = "spruce slab",
    TopSlab = "upper slab",
    /// Two stones that grind grain into flour.
    Mill = "hand mill",
    /// Of bees, on a trunk, by how full of honey it is: it holds many more combs than its name says, which is what saves have.
    Hive = "bees' nest",
    Hive1 = "bees' nest with a comb",
    Hive2 = "bees' nest with 2 combs",
    Hive3 = "bees' nest with 3 combs",
    /// What makes fires next to it burn faster while it's pumped.
    Bellows = "bellows",
    /// What metal is melted in, to become ingots.
    Cast = "clay cast",
    /// Milk goes in it: see `Vessel`.
    Pot = "clay pot",
    /// Without its lid. Over a fire, what's in it is boiled: see `pots`.
    PotOfWater = "pot of water",
    /// No air gets in, so what's heated in it doesn't burn.
    Retort = "retort",
    /// Of clay, in the wall of a forge, by which way the fire is from it: see `forge_doors`.
    ForgeDoor = "forge door",
    ForgeDoorEast = "forge door with its back to the east",
    ForgeDoorSouth = "forge door with its back to the south",
    ForgeDoorWest = "forge door with its back to the west",
    OpenForgeDoor = "open forge door",
    OpenForgeDoorEast = "open forge door with its back to the east",
    OpenForgeDoorSouth = "open forge door with its back to the south",
    OpenForgeDoorWest = "open forge door with its back to the west",
    /// Made in a fire, like stone bricks and glass.
    ClayBricks = "clay bricks",
    StoneBricks = "stone bricks",
    /// Of stone bricks that went into a fire once more.
    CrackedStoneBricks = "cracked stone bricks",
    /// It can be seen through, and lets all light by.
    Glass = "glass",
    /// It shines forever, but only weakly, and in another color than fire: see `Hue`.
    PaleLantern = "pale lantern",
    /// Built for bees, by how many combs of honey are in it. The first is also the item.
    Beehive = "beehive",
    Beehive1 = "beehive with a comb",
    Beehive2 = "beehive with 2 combs",
    Beehive3 = "beehive with 3 combs",
    /// What's made of bricks, like that of planks. Walls are to bricks what fences are to planks.
    ClayStairs = "clay brick stairs",
    ClayStairsEast = "clay brick stairs up to the east",
    ClayStairsSouth = "clay brick stairs up to the south",
    ClayStairsWest = "clay brick stairs up to the west",
    ClaySlab = "clay brick slab",
    ClayTopSlab = "upper clay brick slab",
    ClayWall = "clay brick wall",
    StoneStairs = "stone brick stairs",
    StoneStairsEast = "stone brick stairs up to the east",
    StoneStairsSouth = "stone brick stairs up to the south",
    StoneStairsWest = "stone brick stairs up to the west",
    StoneSlab = "stone brick slab",
    StoneTopSlab = "upper stone brick slab",
    StoneWall = "stone brick wall",
    /// Stairs whose whole half is the upper one, by which way they'd go up if they weren't.
    UpsideDownStairs = "upside-down stairs",
    UpsideDownStairsEast = "upside-down stairs up to the east",
    UpsideDownStairsSouth = "upside-down stairs up to the south",
    UpsideDownStairsWest = "upside-down stairs up to the west",
    ClayUpsideDownStairs = "upside-down clay brick stairs",
    ClayUpsideDownStairsEast = "upside-down clay brick stairs up to the east",
    ClayUpsideDownStairsSouth = "upside-down clay brick stairs up to the south",
    ClayUpsideDownStairsWest = "upside-down clay brick stairs up to the west",
    StoneUpsideDownStairs = "upside-down stone brick stairs",
    StoneUpsideDownStairsEast = "upside-down stone brick stairs up to the east",
    StoneUpsideDownStairsSouth = "upside-down stone brick stairs up to the south",
    StoneUpsideDownStairsWest = "upside-down stone brick stairs up to the west",
    /// Laid along z, which is also the item, or x. What shape they have depends on what's around them: see `rails`.
    Rails = "wooden rails",
    RailsX = "wooden rails along x",
    /// What turns, along z, which is also the item, or x: see `turning`.
    Axle = "wooden axle",
    AxleX = "wooden axle along x",
    /// Both are drawn bigger than their cell, which is what they turn around.
    WaterWheel = "water wheel",
    WaterWheelX = "water wheel along x",
    Windmill = "windmill",
    WindmillX = "windmill along x",
    /// By where the wall is that it's on: in the order of `WAYS`. The first is also the item.
    Ladder = "spruce ladder",
    LadderEast = "ladder on a wall to the east",
    LadderSouth = "ladder on a wall to the south",
    LadderWest = "ladder on a wall to the west",
    /// In the ground, where `coal` says. What's dug out of it is the item.
    CoalSeam = "coal seam",
    /// The block of one that its axle is in, and is the item: see `engines`.
    SmallEngine = "small steam engine",
    MediumEngine = "medium steam engine",
    LargeEngine = "large steam engine",
    /// Any other block of one.
    EnginePart = "part of a steam engine",
    /// Laid as the wooden ones are.
    CopperRails = "copper rails",
    CopperRailsX = "copper rails along x",
    IronRails = "iron rails",
    IronRailsX = "iron rails along x",
    SteelRails = "steel rails",
    SteelRailsX = "steel rails along x",
    /// They're like torches: see `TorchKind`. Those on walls are further down.
    Candle = "candle",
    LitCandle = "lit candle",
    TallowCandle = "tallow candle",
    LitTallowCandle = "lit tallow candle",
    /// What's in it is held: see `spiders`.
    Web = "spider web",
    SpiderEggs = "spider eggs",
    /// What's made of planks, of each other wood, in the order of `wood::MADE`.
    PineStairs = "pine stairs",
    PineStairsEast = "pine stairs up to the east",
    PineStairsSouth = "pine stairs up to the south",
    PineStairsWest = "pine stairs up to the west",
    PineUpsideDownStairs = "upside-down pine stairs",
    PineUpsideDownStairsEast = "upside-down pine stairs up to the east",
    PineUpsideDownStairsSouth = "upside-down pine stairs up to the south",
    PineUpsideDownStairsWest = "upside-down pine stairs up to the west",
    PineSlab = "pine slab",
    PineTopSlab = "upper pine slab",
    PineFence = "pine fence",
    PineGate = "pine fence gate",
    PineOpenGate = "open pine fence gate",
    PineLadder = "pine ladder",
    PineLadderEast = "pine ladder on a wall to the east",
    PineLadderSouth = "pine ladder on a wall to the south",
    PineLadderWest = "pine ladder on a wall to the west",
    PineDoor = "pine door",
    PineDoorTop = "top of a pine door",
    PineOpenDoor = "open pine door",
    PineOpenDoorTop = "top of an open pine door",
    PineWindow = "pine rawhide window",
    PineCrate = "pine crate",
    PineRack = "pine rack",
    PineChest = "pine chest",
    PineChair = "pine chair",
    PineChairEast = "pine chair facing west",
    PineChairSouth = "pine chair facing north",
    PineChairWest = "pine chair facing east",
    PineTable = "pine table",
    PineLitTable = "lit pine table",
    PineShelf = "pine shelf",
    PineShelfEast = "pine shelf facing west",
    PineShelfSouth = "pine shelf facing north",
    PineShelfWest = "pine shelf facing east",
    PineLitShelf = "lit pine shelf",
    PineLitShelfEast = "lit pine shelf facing west",
    PineLitShelfSouth = "lit pine shelf facing north",
    PineLitShelfWest = "lit pine shelf facing east",
    PineTrapdoor = "pine trapdoor",
    PineTrapdoorEast = "pine trapdoor hinged on the east",
    PineTrapdoorSouth = "pine trapdoor hinged on the south",
    PineTrapdoorWest = "pine trapdoor hinged on the west",
    PineOpenTrapdoor = "open pine trapdoor",
    PineOpenTrapdoorEast = "open pine trapdoor hinged on the east",
    PineOpenTrapdoorSouth = "open pine trapdoor hinged on the south",
    PineOpenTrapdoorWest = "open pine trapdoor hinged on the west",
    PineShingles = "pine shingles",
    PineShingleStairs = "pine shingle stairs",
    PineShingleStairsEast = "pine shingle stairs up to the east",
    PineShingleStairsSouth = "pine shingle stairs up to the south",
    PineShingleStairsWest = "pine shingle stairs up to the west",
    PineShingleUpsideDownStairs = "upside-down pine shingle stairs",
    PineShingleUpsideDownStairsEast = "upside-down pine shingle stairs up to the east",
    PineShingleUpsideDownStairsSouth = "upside-down pine shingle stairs up to the south",
    PineShingleUpsideDownStairsWest = "upside-down pine shingle stairs up to the west",
    PineShingleSlab = "pine shingle slab",
    PineShingleTopSlab = "upper pine shingle slab",
    PineFlap = "pine animal flap",
    PineSign = "pine sign",
    PineSignSsw = "pine sign facing south-southwest",
    PineSignSw = "pine sign facing southwest",
    PineSignWsw = "pine sign facing west-southwest",
    PineSignWest = "pine sign facing west",
    PineSignWnw = "pine sign facing west-northwest",
    PineSignNw = "pine sign facing northwest",
    PineSignNnw = "pine sign facing north-northwest",
    PineSignNorth = "pine sign facing north",
    PineSignNne = "pine sign facing north-northeast",
    PineSignNe = "pine sign facing northeast",
    PineSignEne = "pine sign facing east-northeast",
    PineSignEast = "pine sign facing east",
    PineSignEse = "pine sign facing east-southeast",
    PineSignSe = "pine sign facing southeast",
    PineSignSse = "pine sign facing south-southeast",
    PineSignOnNorth = "pine sign on a wall to the north",
    PineSignOnEast = "pine sign on a wall to the east",
    PineSignOnSouth = "pine sign on a wall to the south",
    PineSignOnWest = "pine sign on a wall to the west",
    PineIronBoundChest = "pine iron-bound chest",
    PineIronBoundCrate = "pine iron-bound crate",
    LarchStairs = "larch stairs",
    LarchStairsEast = "larch stairs up to the east",
    LarchStairsSouth = "larch stairs up to the south",
    LarchStairsWest = "larch stairs up to the west",
    LarchUpsideDownStairs = "upside-down larch stairs",
    LarchUpsideDownStairsEast = "upside-down larch stairs up to the east",
    LarchUpsideDownStairsSouth = "upside-down larch stairs up to the south",
    LarchUpsideDownStairsWest = "upside-down larch stairs up to the west",
    LarchSlab = "larch slab",
    LarchTopSlab = "upper larch slab",
    LarchFence = "larch fence",
    LarchGate = "larch fence gate",
    LarchOpenGate = "open larch fence gate",
    LarchLadder = "larch ladder",
    LarchLadderEast = "larch ladder on a wall to the east",
    LarchLadderSouth = "larch ladder on a wall to the south",
    LarchLadderWest = "larch ladder on a wall to the west",
    LarchDoor = "larch door",
    LarchDoorTop = "top of a larch door",
    LarchOpenDoor = "open larch door",
    LarchOpenDoorTop = "top of an open larch door",
    LarchWindow = "larch rawhide window",
    LarchCrate = "larch crate",
    LarchRack = "larch rack",
    LarchChest = "larch chest",
    LarchChair = "larch chair",
    LarchChairEast = "larch chair facing west",
    LarchChairSouth = "larch chair facing north",
    LarchChairWest = "larch chair facing east",
    LarchTable = "larch table",
    LarchLitTable = "lit larch table",
    LarchShelf = "larch shelf",
    LarchShelfEast = "larch shelf facing west",
    LarchShelfSouth = "larch shelf facing north",
    LarchShelfWest = "larch shelf facing east",
    LarchLitShelf = "lit larch shelf",
    LarchLitShelfEast = "lit larch shelf facing west",
    LarchLitShelfSouth = "lit larch shelf facing north",
    LarchLitShelfWest = "lit larch shelf facing east",
    LarchTrapdoor = "larch trapdoor",
    LarchTrapdoorEast = "larch trapdoor hinged on the east",
    LarchTrapdoorSouth = "larch trapdoor hinged on the south",
    LarchTrapdoorWest = "larch trapdoor hinged on the west",
    LarchOpenTrapdoor = "open larch trapdoor",
    LarchOpenTrapdoorEast = "open larch trapdoor hinged on the east",
    LarchOpenTrapdoorSouth = "open larch trapdoor hinged on the south",
    LarchOpenTrapdoorWest = "open larch trapdoor hinged on the west",
    LarchShingles = "larch shingles",
    LarchShingleStairs = "larch shingle stairs",
    LarchShingleStairsEast = "larch shingle stairs up to the east",
    LarchShingleStairsSouth = "larch shingle stairs up to the south",
    LarchShingleStairsWest = "larch shingle stairs up to the west",
    LarchShingleUpsideDownStairs = "upside-down larch shingle stairs",
    LarchShingleUpsideDownStairsEast = "upside-down larch shingle stairs up to the east",
    LarchShingleUpsideDownStairsSouth = "upside-down larch shingle stairs up to the south",
    LarchShingleUpsideDownStairsWest = "upside-down larch shingle stairs up to the west",
    LarchShingleSlab = "larch shingle slab",
    LarchShingleTopSlab = "upper larch shingle slab",
    LarchFlap = "larch animal flap",
    LarchSign = "larch sign",
    LarchSignSsw = "larch sign facing south-southwest",
    LarchSignSw = "larch sign facing southwest",
    LarchSignWsw = "larch sign facing west-southwest",
    LarchSignWest = "larch sign facing west",
    LarchSignWnw = "larch sign facing west-northwest",
    LarchSignNw = "larch sign facing northwest",
    LarchSignNnw = "larch sign facing north-northwest",
    LarchSignNorth = "larch sign facing north",
    LarchSignNne = "larch sign facing north-northeast",
    LarchSignNe = "larch sign facing northeast",
    LarchSignEne = "larch sign facing east-northeast",
    LarchSignEast = "larch sign facing east",
    LarchSignEse = "larch sign facing east-southeast",
    LarchSignSe = "larch sign facing southeast",
    LarchSignSse = "larch sign facing south-southeast",
    LarchSignOnNorth = "larch sign on a wall to the north",
    LarchSignOnEast = "larch sign on a wall to the east",
    LarchSignOnSouth = "larch sign on a wall to the south",
    LarchSignOnWest = "larch sign on a wall to the west",
    LarchIronBoundChest = "larch iron-bound chest",
    LarchIronBoundCrate = "larch iron-bound crate",
    BirchStairs = "birch stairs",
    BirchStairsEast = "birch stairs up to the east",
    BirchStairsSouth = "birch stairs up to the south",
    BirchStairsWest = "birch stairs up to the west",
    BirchUpsideDownStairs = "upside-down birch stairs",
    BirchUpsideDownStairsEast = "upside-down birch stairs up to the east",
    BirchUpsideDownStairsSouth = "upside-down birch stairs up to the south",
    BirchUpsideDownStairsWest = "upside-down birch stairs up to the west",
    BirchSlab = "birch slab",
    BirchTopSlab = "upper birch slab",
    BirchFence = "birch fence",
    BirchGate = "birch fence gate",
    BirchOpenGate = "open birch fence gate",
    BirchLadder = "birch ladder",
    BirchLadderEast = "birch ladder on a wall to the east",
    BirchLadderSouth = "birch ladder on a wall to the south",
    BirchLadderWest = "birch ladder on a wall to the west",
    BirchDoor = "birch door",
    BirchDoorTop = "top of a birch door",
    BirchOpenDoor = "open birch door",
    BirchOpenDoorTop = "top of an open birch door",
    BirchWindow = "birch rawhide window",
    BirchCrate = "birch crate",
    BirchRack = "birch rack",
    BirchChest = "birch chest",
    BirchChair = "birch chair",
    BirchChairEast = "birch chair facing west",
    BirchChairSouth = "birch chair facing north",
    BirchChairWest = "birch chair facing east",
    BirchTable = "birch table",
    BirchLitTable = "lit birch table",
    BirchShelf = "birch shelf",
    BirchShelfEast = "birch shelf facing west",
    BirchShelfSouth = "birch shelf facing north",
    BirchShelfWest = "birch shelf facing east",
    BirchLitShelf = "lit birch shelf",
    BirchLitShelfEast = "lit birch shelf facing west",
    BirchLitShelfSouth = "lit birch shelf facing north",
    BirchLitShelfWest = "lit birch shelf facing east",
    BirchTrapdoor = "birch trapdoor",
    BirchTrapdoorEast = "birch trapdoor hinged on the east",
    BirchTrapdoorSouth = "birch trapdoor hinged on the south",
    BirchTrapdoorWest = "birch trapdoor hinged on the west",
    BirchOpenTrapdoor = "open birch trapdoor",
    BirchOpenTrapdoorEast = "open birch trapdoor hinged on the east",
    BirchOpenTrapdoorSouth = "open birch trapdoor hinged on the south",
    BirchOpenTrapdoorWest = "open birch trapdoor hinged on the west",
    BirchShingles = "birch shingles",
    BirchShingleStairs = "birch shingle stairs",
    BirchShingleStairsEast = "birch shingle stairs up to the east",
    BirchShingleStairsSouth = "birch shingle stairs up to the south",
    BirchShingleStairsWest = "birch shingle stairs up to the west",
    BirchShingleUpsideDownStairs = "upside-down birch shingle stairs",
    BirchShingleUpsideDownStairsEast = "upside-down birch shingle stairs up to the east",
    BirchShingleUpsideDownStairsSouth = "upside-down birch shingle stairs up to the south",
    BirchShingleUpsideDownStairsWest = "upside-down birch shingle stairs up to the west",
    BirchShingleSlab = "birch shingle slab",
    BirchShingleTopSlab = "upper birch shingle slab",
    BirchFlap = "birch animal flap",
    BirchSign = "birch sign",
    BirchSignSsw = "birch sign facing south-southwest",
    BirchSignSw = "birch sign facing southwest",
    BirchSignWsw = "birch sign facing west-southwest",
    BirchSignWest = "birch sign facing west",
    BirchSignWnw = "birch sign facing west-northwest",
    BirchSignNw = "birch sign facing northwest",
    BirchSignNnw = "birch sign facing north-northwest",
    BirchSignNorth = "birch sign facing north",
    BirchSignNne = "birch sign facing north-northeast",
    BirchSignNe = "birch sign facing northeast",
    BirchSignEne = "birch sign facing east-northeast",
    BirchSignEast = "birch sign facing east",
    BirchSignEse = "birch sign facing east-southeast",
    BirchSignSe = "birch sign facing southeast",
    BirchSignSse = "birch sign facing south-southeast",
    BirchSignOnNorth = "birch sign on a wall to the north",
    BirchSignOnEast = "birch sign on a wall to the east",
    BirchSignOnSouth = "birch sign on a wall to the south",
    BirchSignOnWest = "birch sign on a wall to the west",
    BirchIronBoundChest = "birch iron-bound chest",
    BirchIronBoundCrate = "birch iron-bound crate",
    DeadStairs = "weathered stairs",
    DeadStairsEast = "weathered stairs up to the east",
    DeadStairsSouth = "weathered stairs up to the south",
    DeadStairsWest = "weathered stairs up to the west",
    DeadUpsideDownStairs = "upside-down weathered stairs",
    DeadUpsideDownStairsEast = "upside-down weathered stairs up to the east",
    DeadUpsideDownStairsSouth = "upside-down weathered stairs up to the south",
    DeadUpsideDownStairsWest = "upside-down weathered stairs up to the west",
    DeadSlab = "weathered slab",
    DeadTopSlab = "upper weathered slab",
    DeadFence = "weathered fence",
    DeadGate = "weathered fence gate",
    DeadOpenGate = "open weathered fence gate",
    DeadLadder = "weathered ladder",
    DeadLadderEast = "weathered ladder on a wall to the east",
    DeadLadderSouth = "weathered ladder on a wall to the south",
    DeadLadderWest = "weathered ladder on a wall to the west",
    DeadDoor = "weathered door",
    DeadDoorTop = "top of a weathered door",
    DeadOpenDoor = "open weathered door",
    DeadOpenDoorTop = "top of an open weathered door",
    DeadWindow = "weathered rawhide window",
    DeadCrate = "weathered crate",
    DeadRack = "weathered rack",
    DeadChest = "weathered chest",
    DeadChair = "weathered chair",
    DeadChairEast = "weathered chair facing west",
    DeadChairSouth = "weathered chair facing north",
    DeadChairWest = "weathered chair facing east",
    DeadTable = "weathered table",
    DeadLitTable = "lit weathered table",
    DeadShelf = "weathered shelf",
    DeadShelfEast = "weathered shelf facing west",
    DeadShelfSouth = "weathered shelf facing north",
    DeadShelfWest = "weathered shelf facing east",
    DeadLitShelf = "lit weathered shelf",
    DeadLitShelfEast = "lit weathered shelf facing west",
    DeadLitShelfSouth = "lit weathered shelf facing north",
    DeadLitShelfWest = "lit weathered shelf facing east",
    DeadTrapdoor = "weathered trapdoor",
    DeadTrapdoorEast = "weathered trapdoor hinged on the east",
    DeadTrapdoorSouth = "weathered trapdoor hinged on the south",
    DeadTrapdoorWest = "weathered trapdoor hinged on the west",
    DeadOpenTrapdoor = "open weathered trapdoor",
    DeadOpenTrapdoorEast = "open weathered trapdoor hinged on the east",
    DeadOpenTrapdoorSouth = "open weathered trapdoor hinged on the south",
    DeadOpenTrapdoorWest = "open weathered trapdoor hinged on the west",
    DeadShingles = "weathered shingles",
    DeadShingleStairs = "weathered shingle stairs",
    DeadShingleStairsEast = "weathered shingle stairs up to the east",
    DeadShingleStairsSouth = "weathered shingle stairs up to the south",
    DeadShingleStairsWest = "weathered shingle stairs up to the west",
    DeadShingleUpsideDownStairs = "upside-down weathered shingle stairs",
    DeadShingleUpsideDownStairsEast = "upside-down weathered shingle stairs up to the east",
    DeadShingleUpsideDownStairsSouth = "upside-down weathered shingle stairs up to the south",
    DeadShingleUpsideDownStairsWest = "upside-down weathered shingle stairs up to the west",
    DeadShingleSlab = "weathered shingle slab",
    DeadShingleTopSlab = "upper weathered shingle slab",
    DeadFlap = "weathered animal flap",
    DeadSign = "weathered sign",
    DeadSignSsw = "weathered sign facing south-southwest",
    DeadSignSw = "weathered sign facing southwest",
    DeadSignWsw = "weathered sign facing west-southwest",
    DeadSignWest = "weathered sign facing west",
    DeadSignWnw = "weathered sign facing west-northwest",
    DeadSignNw = "weathered sign facing northwest",
    DeadSignNnw = "weathered sign facing north-northwest",
    DeadSignNorth = "weathered sign facing north",
    DeadSignNne = "weathered sign facing north-northeast",
    DeadSignNe = "weathered sign facing northeast",
    DeadSignEne = "weathered sign facing east-northeast",
    DeadSignEast = "weathered sign facing east",
    DeadSignEse = "weathered sign facing east-southeast",
    DeadSignSe = "weathered sign facing southeast",
    DeadSignSse = "weathered sign facing south-southeast",
    DeadSignOnNorth = "weathered sign on a wall to the north",
    DeadSignOnEast = "weathered sign on a wall to the east",
    DeadSignOnSouth = "weathered sign on a wall to the south",
    DeadSignOnWest = "weathered sign on a wall to the west",
    DeadIronBoundChest = "weathered iron-bound chest",
    DeadIronBoundCrate = "weathered iron-bound crate",
    /// Of an ice dragon, by how many eggs are in it: see `nests`.
    DragonNest = "dragon nest",
    DragonNest1 = "dragon nest with an egg",
    /// Candles on walls, as torches are.
    CandleNorth = "candle on a wall to the north",
    CandleEast = "candle on a wall to the east",
    CandleSouth = "candle on a wall to the south",
    CandleWest = "candle on a wall to the west",
    LitCandleNorth = "lit candle on a wall to the north",
    LitCandleEast = "lit candle on a wall to the east",
    LitCandleSouth = "lit candle on a wall to the south",
    LitCandleWest = "lit candle on a wall to the west",
    TallowCandleNorth = "tallow candle on a wall to the north",
    TallowCandleEast = "tallow candle on a wall to the east",
    TallowCandleSouth = "tallow candle on a wall to the south",
    TallowCandleWest = "tallow candle on a wall to the west",
    LitTallowCandleNorth = "lit tallow candle on a wall to the north",
    LitTallowCandleEast = "lit tallow candle on a wall to the east",
    LitTallowCandleSouth = "lit tallow candle on a wall to the south",
    LitTallowCandleWest = "lit tallow candle on a wall to the west",
    /// Of fur, on a floor. It's one with those beside it.
    Rug = "fur rug",
    /// By which side its hinges are on: see `trapdoors`.
    Trapdoor = "spruce trapdoor",
    TrapdoorEast = "spruce trapdoor hinged on the east",
    TrapdoorSouth = "spruce trapdoor hinged on the south",
    TrapdoorWest = "spruce trapdoor hinged on the west",
    OpenTrapdoor = "open spruce trapdoor",
    OpenTrapdoorEast = "open spruce trapdoor hinged on the east",
    OpenTrapdoorSouth = "open spruce trapdoor hinged on the south",
    OpenTrapdoorWest = "open spruce trapdoor hinged on the west",
    /// Two blocks high, by water: see `reeds`.
    Reeds = "reeds",
    ReedsTop = "top of reeds",
    /// Split from logs, for roofs, and what's made of them, like that of planks. Those of other wood are above.
    Shingles = "spruce shingles",
    ShingleStairs = "spruce shingle stairs",
    ShingleStairsEast = "shingle stairs up to the east",
    ShingleStairsSouth = "shingle stairs up to the south",
    ShingleStairsWest = "shingle stairs up to the west",
    ShingleUpsideDownStairs = "upside-down shingle stairs",
    ShingleUpsideDownStairsEast = "upside-down shingle stairs up to the east",
    ShingleUpsideDownStairsSouth = "upside-down shingle stairs up to the south",
    ShingleUpsideDownStairsWest = "upside-down shingle stairs up to the west",
    ShingleSlab = "spruce shingle slab",
    ShingleTopSlab = "upper shingle slab",
    /// Animals that fit under it go through a wall there: see `flaps`.
    Flap = "spruce animal flap",
    /// To write on, standing on the ground, by which way it faces: in sixteenths of a turn to the right, from the south. The
    /// first is also the item. Then those on walls, by where the wall is: in the order of `WAYS`. What's written there is in
    /// `Sim::signs`.
    Sign = "spruce sign",
    SignSsw = "spruce sign facing south-southwest",
    SignSw = "spruce sign facing southwest",
    SignWsw = "spruce sign facing west-southwest",
    SignWest = "spruce sign facing west",
    SignWnw = "spruce sign facing west-northwest",
    SignNw = "spruce sign facing northwest",
    SignNnw = "spruce sign facing north-northwest",
    SignNorth = "spruce sign facing north",
    SignNne = "spruce sign facing north-northeast",
    SignNe = "spruce sign facing northeast",
    SignEne = "spruce sign facing east-northeast",
    SignEast = "spruce sign facing east",
    SignEse = "spruce sign facing east-southeast",
    SignSe = "spruce sign facing southeast",
    SignSse = "spruce sign facing south-southeast",
    SignOnNorth = "spruce sign on a wall to the north",
    SignOnEast = "spruce sign on a wall to the east",
    SignOnSouth = "spruce sign on a wall to the south",
    SignOnWest = "spruce sign on a wall to the west",
    /// Of reeds, for roofs, and keeps heat in well.
    Thatch = "thatch",
    ThatchStairs = "thatch stairs",
    ThatchStairsEast = "thatch stairs up to the east",
    ThatchStairsSouth = "thatch stairs up to the south",
    ThatchStairsWest = "thatch stairs up to the west",
    ThatchUpsideDownStairs = "upside-down thatch stairs",
    ThatchUpsideDownStairsEast = "upside-down thatch stairs up to the east",
    ThatchUpsideDownStairsSouth = "upside-down thatch stairs up to the south",
    ThatchUpsideDownStairsWest = "upside-down thatch stairs up to the west",
    ThatchSlab = "thatch slab",
    ThatchTopSlab = "upper thatch slab",
    /// It grows on the floors of caves.
    CaveFungus = "cave fungus",
    /// Like a wooden one, but rats can't get into it.
    StoneChest = "stone chest",
    /// Of wood with iron around it. The same, but it holds more.
    IronBoundChest = "spruce iron-bound chest",
    /// An iron-bound one that nobody has opened yet. What's in it is only decided once someone does: see `loot`.
    OldChest = "old chest",
    /// The same, with better things in it: there's one in each mine.
    ForemansChest = "foreman's chest",
    /// The same, for a crate.
    StoneCrate = "stone crate",
    IronBoundCrate = "spruce iron-bound crate",
    /// What the leaves of birches and larches are in winter: see `twigs`.
    BirchTwigs = "birch twigs",
    LarchTwigs = "larch twigs",
    /// What squirrels hoard for winter, in order.
    Cones1 = "hoarded cone",
    Cones2 = "2 hoarded cones",
    Cones3 = "3 hoarded cones",
    Cones4 = "heap of hoarded cones",
    /// Leaves with cones on them, and larch twigs: see `cones`.
    SpruceCones = "spruce leaves with cones",
    PineCones = "pine leaves with cones",
    LarchCones = "larch leaves with cones",
    LarchTwigCones = "larch twigs with cones",
    /// Where the roots of a giant spread from the foot of its trunk.
    PineRoots = "pine roots",
    LarchRoots = "larch roots",
    /// Of a moose, on a wall to the north, and to the east, south and west.
    Antlers = "moose antlers",
    AntlersEast = "moose antlers on an eastern wall",
    AntlersSouth = "moose antlers on a southern wall",
    AntlersWest = "moose antlers on a western wall",
    /// Of an ice dragon, on the floor, and on a wall to the north, and to the east, south and west.
    DragonTooth = "dragon tooth",
    DragonToothOnNorth = "dragon tooth on a northern wall",
    DragonToothOnEast = "dragon tooth on an eastern wall",
    DragonToothOnSouth = "dragon tooth on a southern wall",
    DragonToothOnWest = "dragon tooth on a western wall",
    /// Ingots that were put down, by how many there are. In order: see `ingots`.
    CopperIngots1 = "stack of 1 copper ingot",
    CopperIngots2 = "stack of 2 copper ingots",
    CopperIngots3 = "stack of 3 copper ingots",
    CopperIngots4 = "stack of 4 copper ingots",
    CopperIngots5 = "stack of 5 copper ingots",
    CopperIngots6 = "stack of 6 copper ingots",
    CopperIngots7 = "stack of 7 copper ingots",
    CopperIngots8 = "stack of 8 copper ingots",
    CopperIngots9 = "stack of 9 copper ingots",
    CopperIngots10 = "stack of 10 copper ingots",
    CopperIngots11 = "stack of 11 copper ingots",
    CopperIngots12 = "stack of 12 copper ingots",
    IronIngots1 = "stack of 1 iron ingot",
    IronIngots2 = "stack of 2 iron ingots",
    IronIngots3 = "stack of 3 iron ingots",
    IronIngots4 = "stack of 4 iron ingots",
    IronIngots5 = "stack of 5 iron ingots",
    IronIngots6 = "stack of 6 iron ingots",
    IronIngots7 = "stack of 7 iron ingots",
    IronIngots8 = "stack of 8 iron ingots",
    IronIngots9 = "stack of 9 iron ingots",
    IronIngots10 = "stack of 10 iron ingots",
    IronIngots11 = "stack of 11 iron ingots",
    IronIngots12 = "stack of 12 iron ingots",
    SteelIngots1 = "stack of 1 steel ingot",
    SteelIngots2 = "stack of 2 steel ingots",
    SteelIngots3 = "stack of 3 steel ingots",
    SteelIngots4 = "stack of 4 steel ingots",
    SteelIngots5 = "stack of 5 steel ingots",
    SteelIngots6 = "stack of 6 steel ingots",
    SteelIngots7 = "stack of 7 steel ingots",
    SteelIngots8 = "stack of 8 steel ingots",
    SteelIngots9 = "stack of 9 steel ingots",
    SteelIngots10 = "stack of 10 steel ingots",
    SteelIngots11 = "stack of 11 steel ingots",
    SteelIngots12 = "stack of 12 steel ingots",
    /// What's left of a miner, who rises from it: see `skeletons`.
    BoneHeap = "heap of bones",
    /// The same, of one of the few that still have their helmet.
    BonesWithHelmet = "heap of bones with a helmet",
    /// What miners found in the end, which draws bones together for as long as it's cold: see `hearts`.
    PaleHeart = "pale heart",
    /// The same, while it's too hot for that.
    DarkHeart = "dark heart",
    /// What volcanoes are made of, and what lava turns into where water gets to it: see `lava`.
    Basalt = "basalt",
    Obsidian = "obsidian",
    /// Worn-down basalt, on the shores of volcanoes.
    BlackSand = "black sand",
    Lava = "lava",
    /// What's left of a smith, who rises from it as miners do.
    AshHeap = "heap of ashes",
    /// What smiths built of, and what they found in the end: it makes more of them, until something wet or frozen is beside it.
    BasaltBricks = "basalt bricks",
    EmberHeart = "ember heart",
    /// The same, while something like that is.
    QuenchedHeart = "quenched ember heart",
    /// A bit of the heart in a frame. It burns forever.
    EmberLantern = "ember lantern",
}

// By number. Derived code would match on each block, which takes long to compile.
impl Serialize for Block {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_u16(*self as u16)
    }
}

impl<'de> Deserialize<'de> for Block {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let number = u16::deserialize(from)?;
        let block = Block::ALL.get(usize::from(number)).copied();
        block.ok_or_else(|| D::Error::custom(format_args!("there's no block {number}")))
    }
}

/// What's built in several shapes of the same thing.
pub(crate) struct Shapes {
    whole: Block,
    /// The first of them, and the first of those that are upside down. The very first is also the item.
    pub(crate) stairs: [Block; 2],
    /// In the lower half of its cell, which is also the item, and in the upper half.
    slabs: [Block; 2],
    /// If there's one.
    fence: Option<Block>,
}

pub(crate) const SHAPES: [Shapes; 13] = [
    Shapes {
        whole: Block::Planks,
        stairs: [Block::Stairs, Block::UpsideDownStairs],
        slabs: [Block::Slab, Block::TopSlab],
        fence: Some(Block::Fence),
    },
    Shapes {
        whole: Block::ClayBricks,
        stairs: [Block::ClayStairs, Block::ClayUpsideDownStairs],
        slabs: [Block::ClaySlab, Block::ClayTopSlab],
        fence: Some(Block::ClayWall),
    },
    Shapes {
        whole: Block::StoneBricks,
        stairs: [Block::StoneStairs, Block::StoneUpsideDownStairs],
        slabs: [Block::StoneSlab, Block::StoneTopSlab],
        fence: Some(Block::StoneWall),
    },
    Shapes {
        whole: Block::PinePlanks,
        stairs: [Block::PineStairs, Block::PineUpsideDownStairs],
        slabs: [Block::PineSlab, Block::PineTopSlab],
        fence: Some(Block::PineFence),
    },
    Shapes {
        whole: Block::LarchPlanks,
        stairs: [Block::LarchStairs, Block::LarchUpsideDownStairs],
        slabs: [Block::LarchSlab, Block::LarchTopSlab],
        fence: Some(Block::LarchFence),
    },
    Shapes {
        whole: Block::BirchPlanks,
        stairs: [Block::BirchStairs, Block::BirchUpsideDownStairs],
        slabs: [Block::BirchSlab, Block::BirchTopSlab],
        fence: Some(Block::BirchFence),
    },
    Shapes {
        whole: Block::DeadPlanks,
        stairs: [Block::DeadStairs, Block::DeadUpsideDownStairs],
        slabs: [Block::DeadSlab, Block::DeadTopSlab],
        fence: Some(Block::DeadFence),
    },
    Shapes {
        whole: Block::Shingles,
        stairs: [Block::ShingleStairs, Block::ShingleUpsideDownStairs],
        slabs: [Block::ShingleSlab, Block::ShingleTopSlab],
        fence: None,
    },
    Shapes {
        whole: Block::PineShingles,
        stairs: [Block::PineShingleStairs, Block::PineShingleUpsideDownStairs],
        slabs: [Block::PineShingleSlab, Block::PineShingleTopSlab],
        fence: None,
    },
    Shapes {
        whole: Block::LarchShingles,
        stairs: [Block::LarchShingleStairs, Block::LarchShingleUpsideDownStairs],
        slabs: [Block::LarchShingleSlab, Block::LarchShingleTopSlab],
        fence: None,
    },
    Shapes {
        whole: Block::BirchShingles,
        stairs: [Block::BirchShingleStairs, Block::BirchShingleUpsideDownStairs],
        slabs: [Block::BirchShingleSlab, Block::BirchShingleTopSlab],
        fence: None,
    },
    Shapes {
        whole: Block::DeadShingles,
        stairs: [Block::DeadShingleStairs, Block::DeadShingleUpsideDownStairs],
        slabs: [Block::DeadShingleSlab, Block::DeadShingleTopSlab],
        fence: None,
    },
    Shapes {
        whole: Block::Thatch,
        stairs: [Block::ThatchStairs, Block::ThatchUpsideDownStairs],
        slabs: [Block::ThatchSlab, Block::ThatchTopSlab],
        fence: None,
    },
];

impl Shapes {
    fn stairs(&self, block: Block) -> Option<Stairs> {
        let [upright, upside_down] = self.stairs;
        let stairs = |first, upside_down| Some(Stairs { way: block.way_from(first)?, upside_down });
        stairs(upright, false).or_else(|| stairs(upside_down, true))
    }
}

/// Logs: upright, along x and along z.
const LOGS: [[Block; 3]; 9] = [
    [Block::SpruceLog, Block::SpruceLogX, Block::SpruceLogZ],
    [Block::BirchLog, Block::BirchLogX, Block::BirchLogZ],
    [Block::PineLog, Block::PineLogX, Block::PineLogZ],
    [Block::LarchLog, Block::LarchLogX, Block::LarchLogZ],
    [Block::DeadLog, Block::DeadLogX, Block::DeadLogZ],
    [Block::ThinBirchLog, Block::ThinBirchLogX, Block::ThinBirchLogZ],
    [Block::ThinSpruceLog, Block::ThinSpruceLogX, Block::ThinSpruceLogZ],
    [Block::ThinPineLog, Block::ThinPineLogX, Block::ThinPineLogZ],
    [Block::ThinLarchLog, Block::ThinLarchLogX, Block::ThinLarchLogZ],
];

/// What turns: along z and along x.
const TURNERS: [(Turner, [Block; 2]); 3] = [
    (Turner::Axle, [Block::Axle, Block::AxleX]),
    (Turner::WaterWheel, [Block::WaterWheel, Block::WaterWheelX]),
    (Turner::Windmill, [Block::Windmill, Block::WindmillX]),
];

/// How wide an axle is.
pub const AXLE: f32 = 0.25;
/// How wide a thin log is.
pub const THIN_LOG: f32 = 6.0 / 16.0;

/// How bright an ember lantern is, where a fire is 1.
const EMBER_GLOW: f32 = 0.7;

/// How many miners still have their helmet, 0 to 1. There's no end to miners, so there's none to helmets either.
pub const HELMETS: f32 = 0.01;

/// North, east, south and west.
pub const WAYS: [IVec3; 4] = [IVec3::NEG_Z, IVec3::X, IVec3::Z, IVec3::NEG_X];

/// How stairs are put. What shape that makes also depends on what's next to them: see `shape::Steps`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Stairs {
    /// Which way they go up.
    pub way: IVec3,
    /// Whether the whole half is the upper one. They're as high as a block on that side all the same.
    pub upside_down: bool,
}

/// Half of a bed.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Bed {
    pub is_head: bool,
    /// From the foot to the head.
    pub way: IVec3,
    /// From this half to the other.
    pub to_other: IVec3,
}

/// What turns around an axis, and has others on it turn along.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Turner {
    Axle,
    WaterWheel,
    Windmill,
    /// It isn't a `Block::turner`, as the block doesn't know its axis.
    Engine(EngineSize),
}

/// Of a steam engine.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EngineSize {
    Small,
    Medium,
    Large,
}

impl EngineSize {
    pub const ALL: [Self; 3] = [EngineSize::Small, EngineSize::Medium, EngineSize::Large];

    /// The one with the axle.
    pub fn block(self) -> Block {
        match self {
            EngineSize::Small => Block::SmallEngine,
            EngineSize::Medium => Block::MediumEngine,
            EngineSize::Large => Block::LargeEngine,
        }
    }
}

/// A torch that's been put somewhere, or a candle.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Torch {
    pub kind: TorchKind,
    pub lit: bool,
    /// Where what it's on is.
    pub on: IVec3,
}

impl Torch {
    /// Not burning, and burning: what it is on the ground, and the first of those on walls, which are in the order of `WAYS`.
    fn blocks(kind: TorchKind) -> [(Block, Block); 2] {
        match kind {
            TorchKind::Torch => [(Block::Torch, Block::TorchNorth), (Block::LitTorch, Block::LitTorchNorth)],
            TorchKind::Candle => [(Block::Candle, Block::CandleNorth), (Block::LitCandle, Block::LitCandleNorth)],
            TorchKind::Tallow => {
                [(Block::TallowCandle, Block::TallowCandleNorth), (Block::LitTallowCandle, Block::LitTallowCandleNorth)]
            }
        }
    }

    /// None on a ceiling.
    pub fn block(self) -> Option<Block> {
        let (ground, wall) = Self::blocks(self.kind)[usize::from(self.lit)];
        if self.on == IVec3::NEG_Y {
            return Some(ground);
        }
        WAYS.contains(&self.on).then(|| wall.put_to(self.on))
    }

    fn all() -> impl Iterator<Item = Self> {
        let places = || [IVec3::NEG_Y].into_iter().chain(WAYS);
        let of =
            move |kind| [false, true].into_iter().flat_map(move |lit| places().map(move |on| Torch { kind, lit, on }));
        TorchKind::ALL.into_iter().flat_map(of)
    }
}

/// The colors that light comes in. Each spreads by itself, and where they meet, they mix.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hue {
    /// The orange of all that burns.
    Fire,
    /// A pale blue.
    Pale,
}

impl Block {
    /// The torch or candle that it is.
    pub fn torch(self) -> Option<Torch> {
        // It's asked all the time.
        static TORCHES: LazyLock<Table<Option<Torch>>> =
            LazyLock::new(|| Block::table(|block| Torch::all().find(|torch| torch.block() == Some(block))));
        TORCHES[self as usize]
    }

    /// How bright a light it is, 0 to 1.
    pub fn glow(self) -> f32 {
        // Either kind of candle is as bright.
        let on_table = self.has_lit_slots().then_some(TorchKind::Candle);
        let kind = on_table.or(self.torch().filter(|t| t.lit).map(|t| t.kind));
        let other = match self {
            Block::PaleLantern | Block::PaleHeart => 0.35,
            Block::EmberLantern => EMBER_GLOW,
            Block::Lava | Block::EmberHeart => 1.0,
            _ => self.fire(),
        };
        kind.map_or(other, |kind| 0.8 * kind.brightness())
    }

    /// The color of its light, if it gives any.
    pub fn hue(self) -> Hue {
        if matches!(self, Block::PaleLantern | Block::PaleHeart) { Hue::Pale } else { Hue::Fire }
    }

    pub fn bed(self) -> Option<Bed> {
        let foot = self.way_from(Block::Bed).map(|way| Bed { is_head: false, way, to_other: way });
        foot.or_else(|| self.way_from(Block::BedHead).map(|way| Bed { is_head: true, way, to_other: -way }))
    }

    /// Half of a bed whose head is that way from its foot.
    pub fn of_bed(is_head: bool, way: IVec3) -> Self {
        if is_head { Block::BedHead } else { Block::Bed }.put_to(way)
    }

    pub fn stairs(self) -> Option<Stairs> {
        // It's asked all the time.
        static STAIRS: LazyLock<Table<Option<Stairs>>> =
            LazyLock::new(|| Block::table(|block| SHAPES.iter().find_map(|shapes| shapes.stairs(block))));
        STAIRS[self as usize]
    }

    /// Stairs of the same, put like that. Anything else is as it is.
    pub fn put_as(self, Stairs { way, upside_down }: Stairs) -> Self {
        let Some(shapes) = SHAPES.iter().find(|shapes| shapes.stairs(self).is_some()) else { return self };
        shapes.stairs[usize::from(upside_down)].put_to(way)
    }

    pub fn is_stairs(self) -> bool {
        self.stairs().is_some()
    }

    pub fn is_slab(self) -> bool {
        self.is_low_slab() || self.is_top_slab()
    }

    /// Whether it's a slab in the lower half of its cell.
    pub fn is_low_slab(self) -> bool {
        matches!(
            self.in_spruce(),
            Block::Slab | Block::ClaySlab | Block::StoneSlab | Block::ShingleSlab | Block::ThatchSlab
        )
    }

    /// Or in the upper half.
    pub fn is_top_slab(self) -> bool {
        matches!(
            self.in_spruce(),
            Block::TopSlab | Block::ClayTopSlab | Block::StoneTopSlab | Block::ShingleTopSlab | Block::ThatchTopSlab
        )
    }

    /// The slab that makes a whole block with this one. Anything else is as it is.
    pub fn other_slab(self) -> Self {
        let [low, top] = SHAPES.iter().map(|shapes| shapes.slabs).find(|s| s.contains(&self)).unwrap_or([self; 2]);
        if self == low { top } else { low }
    }

    /// The whole block of what it's built of, like planks for stairs. Anything else is as it is.
    pub fn whole(self) -> Self {
        // It's asked all the time.
        static WHOLE: LazyLock<Table<Block>> = LazyLock::new(|| {
            Block::table(|block| {
                let is_of =
                    |s: &&Shapes| s.stairs(block).is_some() || s.slabs.contains(&block) || s.fence == Some(block);
                SHAPES.iter().find(is_of).map_or(block, |shapes| shapes.whole)
            })
        });
        WHOLE[self as usize]
    }

    /// What's carried of what was made, whichever way it is, and whether it's open or burns. Anything else is as it is.
    pub fn as_carried(self) -> Self {
        self.in_its_wood(Self::find_carried)
    }

    fn find_carried(self) -> Self {
        match SHAPES.iter().find(|s| s.stairs(self).is_some() || s.slabs.contains(&self)) {
            Some(shapes) if self.is_stairs() => shapes.stairs[0],
            Some(shapes) => shapes.slabs[0],
            None if self.bed().is_some() => Block::Bed,
            None if self.is_small_bed() => Block::SmallBed,
            None if self.large_bed().is_some() => Block::LargeBed,
            None if self.is_door() => Block::Door,
            None if self == Block::OpenGate => Block::Gate,
            None if self == Block::LitTable => Block::Table,
            None if self.shelf().is_some() => Block::Shelf,
            None if self.trapdoor().is_some() => Block::Trapdoor,
            None if self.forge_door().is_some() => Block::ForgeDoor,
            None if self.rails().is_some() => self.rails_along(IVec3::Z),
            None if self.turner().is_some() => self.turned(IVec3::Z),
            None if self.is_ladder() => Block::Ladder,
            None if self.is_chair() => Block::Chair,
            None if self.is_sign() => Block::Sign,
            None if self.is_antlers() => Block::Antlers,
            None if self.is_tooth() => Block::DragonTooth,
            None if self.is_campfire() => Block::Campfire,
            None if let Some(torch) = self.torch() => {
                Torch { lit: false, on: IVec3::NEG_Y, ..torch }.block().unwrap_or(self)
            }
            None if self.is_beehive() => Block::Beehive,
            None if self.loot().is_some() => Block::DeadIronBoundChest,
            None => self,
        }
    }

    /// Whether what's on it, like snow, is in the same cell, from halfway up: upright stairs, and slabs in the lower half.
    pub fn has_step(self) -> bool {
        self.is_low_slab() || self.stairs().is_some_and(|stairs| !stairs.upside_down)
    }

    /// Whether snow lies on top of it, and not around it or in it.
    pub fn bears_snow(self) -> bool {
        self.is_solid() && !self.stands_in_snow() && !self.is_twigs()
    }

    /// Whether what's put on it stands right on it, as its top is at the top of its cell, and stays there. Those with
    /// slots have things in them instead.
    pub fn is_level(self) -> bool {
        self.is_solid()
            && !self.has_slots()
            && !self.has_step()
            && !self.is_shut_trapdoor()
            // What stood on one would float once it's open.
            && self.forge_door().is_none()
            // Only a full stack is.
            && self.ingots().is_none_or(|(_, count)| count == crate::ingots::MOST_INGOTS)
            && self.standing_height() >= 1.0
    }

    /// Whether it's like a whole block, but for a part that's cut out.
    pub fn is_cut(self) -> bool {
        self.is_stairs() || self.is_slab()
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|b| b.name() == name)
    }

    /// Whether the player collides with it.
    #[inline]
    pub fn is_solid(self) -> bool {
        // It's asked all the time.
        static SOLID: LazyLock<Table<bool>> = LazyLock::new(|| Block::table(Block::find_solid));
        SOLID[self as usize]
    }

    /// Something about each block, by its number.
    pub fn table<T: Copy>(about: fn(Block) -> T) -> Table<T> {
        std::array::from_fn(|i| about(Self::ALL.get(i).copied().unwrap_or_default()))
    }

    /// How many after `first` it is, if it's from there to `last`, in the order they're defined in.
    pub fn nth(self, first: Block, last: Block) -> Option<u8> {
        (first as u16..=last as u16).contains(&(self as u16)).then(|| (self as u16 - first as u16) as u8)
    }

    /// The one that's so many after it, in the order they're defined in.
    pub fn plus(self, n: u8) -> Self {
        Self::ALL[self as usize + usize::from(n)]
    }

    fn find_solid(self) -> bool {
        !(matches!(self.in_spruce(), Block::Air | Block::Water | Block::Lava | Block::ThinIce)
            || self.is_strewn()
            || self.is_opened()
            || self.is_campfire()
            || self.torch().is_some()
            || self.rails().is_some()
            || self == Block::Rug
            || self.is_animal_bed()
            || self.is_ladder()
            || self.is_sign()
            || self.is_trophy()
            || self.is_bone_heap()
            || self.is_plant()
            || self.is_thin_snow())
    }

    pub fn is_spring(self) -> bool {
        matches!(self, Block::SmallSpring | Block::Spring | Block::LargeSpring | Block::HotSpring)
    }

    /// How many layers of snow it is, 1 to 8, and whether it's packed, which only full blocks are.
    pub fn snow(self) -> Option<(u8, bool)> {
        match self {
            Block::Snow => Some((8, false)),
            Block::PackedSnow => Some((8, true)),
            _ => Some((self.nth(Block::Snow1, Block::Snow7)? + 1, false)),
        }
    }

    /// The block that's this many layers of loose snow: none is air.
    pub fn of_snow(layers: u8) -> Self {
        match layers {
            0 => Block::Air,
            8 => Block::Snow,
            n => Block::Snow1.plus(n - 1),
        }
    }

    pub fn is_snow(self) -> bool {
        self.snow().is_some()
    }

    /// Like `snow`, but also the snow that snowy grass stands in.
    pub fn lying_snow(self) -> Option<(u8, bool)> {
        self.snow().or_else(|| Some((self.snowy_grass()?, false)))
    }

    /// Less than a full block of it.
    pub fn is_thin_snow(self) -> bool {
        self.nth(Block::Snow1, Block::Snow7).is_some()
    }

    /// How much of its cell a bed, snow or layers of ice fill, from the bottom, to the eye. For anything else, see
    /// `shape`.
    pub fn height(self) -> f32 {
        match self {
            _ if self.bed().is_some() => 9.0 / 16.0,
            _ if self.is_low_ice() => f32::from(self.ice_layers().unwrap_or(8)) / 8.0,
            _ => self.snow().map_or(1.0, |(layers, _)| f32::from(layers) / 8.0),
        }
    }

    /// How high the player stands on it: 0 if they don't. They sink into loose snow.
    pub fn standing_height(self) -> f32 {
        self.standing_height_with(0)
    }

    /// The same, sinking this many more layers into loose snow.
    pub fn standing_height_with(self, sinks: u8) -> f32 {
        match self.lying_snow() {
            Some((layers, false)) if layers < 8 => f32::from(sunk(layers, sinks)) / 8.0,
            Some((8, false)) => f32::from(8 - sinks.min(7)) / 8.0,
            Some((layers, _)) => f32::from(layers) / 8.0,
            None if self.is_fence() => 1.5,
            // Low enough to walk onto.
            None if self.is_low_slab() => 0.5,
            None if self.is_roots() => 0.5,
            None if self.is_mound() || matches!(self, Block::Stump | Block::Mill) => 0.5,
            // Too high to walk onto without jumping.
            None if self.bed().is_some() => self.height(),
            None if self.is_chair() => SEAT,
            None if self.is_lantern() || self == Block::PotOfWater => 13.0 / 16.0,
            None if let Some((_, count)) = self.ingots() => crate::ingots::height(count),
            None if self.is_low_ice() => self.height(),
            None if self.is_thin_log() && self.axis() != IVec3::Y => 0.5 + THIN_LOG / 2.0,
            None if self.turner().is_some() => 0.5 + AXLE / 2.0,
            None => f32::from(u8::from(self.is_solid())),
        }
    }

    /// Whether it's the leaves of a tree, or the twigs that they are in winter.
    pub fn is_leaves(self) -> bool {
        let leaves = self.without_cones().in_leaf();
        matches!(leaves, Block::SpruceLeaves | Block::BirchLeaves | Block::PineLeaves | Block::LarchLeaves)
    }

    /// Whether rain lands on it, rather than on what's below.
    pub fn stops_rain(self) -> bool {
        self.is_solid() && !self.is_twigs()
    }

    /// Whether it's planks, of any wood.
    pub fn is_planks(self) -> bool {
        self.in_spruce() == Block::Planks
    }

    /// Whether it's a whole block of shingles, of any wood.
    pub fn is_shingles(self) -> bool {
        self.in_spruce() == Block::Shingles
    }

    pub fn is_log(self) -> bool {
        self.is_full_log() || self.is_thin_log()
    }

    /// Whether it's the roots at the foot of a giant.
    pub fn is_roots(self) -> bool {
        matches!(self, Block::PineRoots | Block::LarchRoots)
    }

    /// Whether it's one that a trunk is made of.
    pub fn is_upright_log(self) -> bool {
        self.is_log() && self.axis() == IVec3::Y
    }

    pub fn is_full_log(self) -> bool {
        use Block::*;
        matches!(self.upright(), SpruceLog | BirchLog | PineLog | LarchLog | DeadLog)
    }

    pub fn is_thin_log(self) -> bool {
        use Block::*;
        matches!(self.upright(), ThinBirchLog | ThinSpruceLog | ThinPineLog | ThinLarchLog)
    }

    /// How far its sides are from those of its cell.
    pub fn inset(self) -> Vec3 {
        let inset = match self {
            _ if self.is_thin_log() || self == Block::Stump => (1.0 - THIN_LOG) / 2.0,
            _ if self.turner().is_some() => (1.0 - AXLE) / 2.0,
            _ => 0.0,
        };
        (IVec3::ONE - self.axis()).as_vec3() * inset
    }

    /// The same log standing up. Anything else is as it is.
    pub fn upright(self) -> Self {
        // It's asked all the time.
        static UPRIGHT: LazyLock<Table<Block>> = LazyLock::new(|| {
            Block::table(|block| LOGS.iter().find(|log| log[1..].contains(&block)).map_or(block, |log| log[0]))
        });
        UPRIGHT[self as usize]
    }

    /// What turns here, if anything does, around its `axis`.
    #[inline]
    pub fn turner(self) -> Option<Turner> {
        // It's asked all the time.
        static KINDS: LazyLock<Table<Option<Turner>>> =
            LazyLock::new(|| Block::table(|block| TURNERS.iter().find(|t| t.1.contains(&block)).map(|t| t.0)));
        KINDS[self as usize]
    }

    /// How big a steam engine it has the axle of, if it does.
    pub fn engine(self) -> Option<EngineSize> {
        EngineSize::ALL.into_iter().find(|size| size.block() == self)
    }

    /// Whether it's any block of a steam engine.
    pub fn in_engine(self) -> bool {
        self == Block::EnginePart || self.engine().is_some()
    }

    /// The same log, or what turns, along the axis that a direction is on. Anything else is as it is.
    pub fn turned(self, direction: IVec3) -> Self {
        if let Some((_, [along_z, along_x])) = TURNERS.iter().find(|t| t.1.contains(&self)) {
            return if direction.x != 0 { *along_x } else { *along_z };
        }
        let axis = [IVec3::Y, IVec3::X, IVec3::Z].iter().position(|&a| a == direction.abs()).unwrap_or(0);
        LOGS.iter().find(|log| log.contains(&self)).map_or(self, |log| log[axis])
    }

    /// The axis it's upright along, or turns around: y, but for logs on their side, axles and wheels.
    pub fn axis(self) -> IVec3 {
        static AXES: LazyLock<Table<IVec3>> = LazyLock::new(|| {
            Block::table(|block| match LOGS.iter().find_map(|log| log.iter().position(|&l| l == block)) {
                Some(1) => IVec3::X,
                Some(2) => IVec3::Z,
                Some(_) => IVec3::Y,
                None => match TURNERS.iter().find_map(|t| t.1.iter().position(|&b| b == block)) {
                    Some(0) => IVec3::Z,
                    Some(_) => IVec3::X,
                    None => IVec3::Y,
                },
            })
        });
        AXES[self as usize]
    }

    /// What it becomes when it's opened or closed.
    pub fn toggled(self) -> Option<Self> {
        let to = self.in_spruce().find_toggled()?;
        Some(self.in_its_wood(|_| to))
    }

    fn find_toggled(self) -> Option<Self> {
        Some(match self {
            Block::Door => Block::OpenDoor,
            Block::OpenDoor => Block::Door,
            Block::DoorTop => Block::OpenDoorTop,
            Block::OpenDoorTop => Block::DoorTop,
            Block::Gate => Block::OpenGate,
            Block::OpenGate => Block::Gate,
            _ => return self.swung().or_else(|| self.forge_door_swung()),
        })
    }

    /// Whether it's a door of any kind, a gate or a trapdoor that's open, so that water and whoever walks get through.
    pub fn is_opened(self) -> bool {
        self.is_open_door()
            || self.is_open_trapdoor()
            || self.is_open_forge_door()
            || self.in_spruce() == Block::OpenGate
    }

    /// Whether it's half of a door, open or closed.
    pub fn is_door(self) -> bool {
        matches!(self.in_spruce(), Block::Door | Block::DoorTop) || self.is_open_door()
    }

    pub fn is_open_door(self) -> bool {
        matches!(self.in_spruce(), Block::OpenDoor | Block::OpenDoorTop)
    }

    pub fn is_door_top(self) -> bool {
        matches!(self.in_spruce(), Block::DoorTop | Block::OpenDoorTop)
    }

    /// Whether it's a fence, or closed off like one.
    pub fn is_fence(self) -> bool {
        matches!(self.in_spruce(), Block::Fence | Block::Gate) || self.is_brick_wall()
    }

    /// Whether it's like a fence, but of bricks.
    pub fn is_brick_wall(self) -> bool {
        matches!(self, Block::ClayWall | Block::StoneWall)
    }

    /// Whether it's part of a fence, even if it's open.
    pub fn in_fence(self) -> bool {
        self.is_fence() || self.in_spruce() == Block::OpenGate
    }

    /// Whether it's the bottom of a bog's pool, so that the water over it is dark: peat, or where coal comes up through it.
    pub fn darkens_water(self) -> bool {
        matches!(self, Block::Peat | Block::CoalSeam)
    }

    /// Whether things can be put in or on it: in a mill, only while an axle drives it.
    pub fn holds_things(self) -> bool {
        use Block::*;
        matches!(self.in_spruce(), Rack | Mill | PotOfWater)
            || self.heats_through()
            || self.is_crate()
            || self.is_chest()
    }

    pub fn is_pot(self) -> bool {
        matches!(self, Block::Pot | Block::PotOfWater)
    }

    /// Whether what's in it is heated from outside: that's as hot as the block itself, which is a whole one.
    pub fn heats_through(self) -> bool {
        matches!(self, Block::Cast | Block::Retort)
    }

    /// Whether it's what draws bones together, or does once it's cold again. Nobody gets it out of there, and it needs nothing
    /// to hold it.
    pub fn is_heart(self) -> bool {
        matches!(self, Block::PaleHeart | Block::DarkHeart) || self.is_ember_heart()
    }

    pub fn is_ember_heart(self) -> bool {
        matches!(self, Block::EmberHeart | Block::QuenchedHeart)
    }

    /// Whether it shines without burning down, and is carried in a frame.
    pub fn is_lantern(self) -> bool {
        matches!(self, Block::PaleLantern | Block::EmberLantern)
    }

    /// The bones of a miner, by luck: few still have their helmet.
    pub fn bones_of(luck: f32) -> Self {
        if luck < HELMETS { Block::BonesWithHelmet } else { Block::BoneHeap }
    }

    /// Whether a miner rises from it, or a smith.
    pub fn is_bone_heap(self) -> bool {
        matches!(self, Block::BoneHeap | Block::BonesWithHelmet | Block::AshHeap)
    }

    /// Whether it holds a lot of one kind of thing, which is in `Sim::crates`.
    pub fn is_crate(self) -> bool {
        matches!(self.in_spruce(), Block::Crate | Block::StoneCrate | Block::IronBoundCrate)
    }

    /// Whether it holds many kinds of things, which are in `Sim::chests`.
    pub fn is_chest(self) -> bool {
        use Block::*;
        matches!(self.in_spruce(), Chest | StoneChest | IronBoundChest | OldChest | ForemansChest)
    }

    /// Whether it's a crate or a chest of wood with iron around it.
    pub fn is_iron_bound(self) -> bool {
        use Block::*;
        matches!(self.in_spruce(), IronBoundCrate | IronBoundChest | OldChest | ForemansChest)
    }

    /// Whether it's a crate or a chest of stone, or an iron-bound one. Rats can't get into those, and they don't go on sleds
    /// or in boats.
    pub fn is_sturdy_store(self) -> bool {
        matches!(self, Block::StoneCrate | Block::StoneChest) || self.is_iron_bound()
    }

    /// The weight of what fits in a crate or a chest. That of planks is 1.
    pub fn capacity(self) -> f32 {
        let of_wood = if self.is_chest() { CHEST_HOLDS } else { CRATE_HOLDS };
        match self {
            _ if self.is_iron_bound() => of_wood * IRON_BOUND_HOLDS,
            _ if self.is_sturdy_store() => of_wood * STONE_HOLDS,
            _ => of_wood,
        }
    }

    pub fn is_table(self) -> bool {
        matches!(self.in_spruce(), Block::Table | Block::LitTable)
    }

    /// Which way the back of a shelf is.
    pub fn shelf(self) -> Option<IVec3> {
        let block = self.in_spruce();
        block.way_from(Block::Shelf).or_else(|| block.way_from(Block::LitShelf))
    }

    /// Whether it has slots for one thing each, which are in `Sim::tables`.
    pub fn has_slots(self) -> bool {
        self.is_table() || self.shelf().is_some()
    }

    /// And whether a candle burns in one.
    fn has_lit_slots(self) -> bool {
        let block = self.in_spruce();
        block == Block::LitTable || block.way_from(Block::LitShelf).is_some()
    }

    /// The same table or shelf, with a candle on it that burns, or not.
    pub fn with_lit_slots(self, lit: bool) -> Self {
        self.in_its_wood(|block| match (block.shelf(), lit) {
            (Some(back), true) => Block::LitShelf.put_to(back),
            (Some(back), false) => Block::Shelf.put_to(back),
            (None, true) => Block::LitTable,
            (None, false) => Block::Table,
        })
    }

    pub fn is_campfire(self) -> bool {
        self == Block::Campfire || self.fire() > 0.0
    }

    /// The campfire that has this much left of what's in `Sim::fires`.
    pub fn of_fire(fuel: f32) -> Self {
        match fuel {
            f if f > FADES => Block::LitCampfire,
            f if f > FADES / 2.0 => Block::LowCampfire,
            f if f > 0.0 => Block::DyingCampfire,
            f if f > -COALS / 2.0 => Block::Coals,
            f if f > -COALS => Block::DyingCoals,
            _ => Block::Campfire,
        }
    }

    /// How hot and bright a fire it is, 0 to 1. Coals count.
    pub fn fire(self) -> f32 {
        match self {
            Block::LitCampfire => 1.0,
            Block::LowCampfire => 0.8,
            Block::DyingCampfire => 0.6,
            Block::Coals => 0.35,
            Block::DyingCoals => 0.15,
            _ => 0.0,
        }
    }

    /// Whether it's a fire that isn't just coals. Only those make smoke.
    pub fn has_flames(self) -> bool {
        matches!(self, Block::LitCampfire | Block::LowCampfire | Block::DyingCampfire)
    }

    /// Whether it only lies on a floor, or stands there, which has to be level, and comes off when that's gone.
    pub fn needs_floor(self) -> bool {
        self.is_campfire()
            || self.rails().is_some()
            || self == Block::Rug
            || self.is_animal_bed()
            || self.sign().is_some_and(|sign| sign.on.is_none())
            || self == Block::DragonTooth
            || self.is_bone_heap()
            || self.ingots().is_some()
    }

    /// Whether it's made by cave spiders.
    pub fn is_spun(self) -> bool {
        matches!(self, Block::Web | Block::SpiderEggs)
    }

    /// How many cones a squirrel hoarded here, if any.
    pub fn cones(self) -> Option<u8> {
        Self::CONES.iter().position(|b| *b == self).map(|i| i as u8 + 1)
    }

    /// So many hoarded cones, up to `CONES`.
    pub fn of_cones(count: u8) -> Self {
        if count == 0 { Block::Air } else { Self::CONES[usize::from(count) - 1] }
    }

    pub const CONES: [Block; 4] = [Block::Cones1, Block::Cones2, Block::Cones3, Block::Cones4];

    /// Small things that lie or grow on the ground, nests, and webs.
    pub fn is_plant(self) -> bool {
        matches!(self, Block::Shrub | Block::Sedge | Block::Reeds | Block::ReedsTop)
            || self.regrows()
            || matches!(
                self,
                Block::Mushroom
                    | Block::CaveFungus
                    | Block::Pebbles
                    | Block::CopperNugget
                    | Block::IronNugget
                    | Block::Sticks
                    | Block::LoneRock
                    | Block::LoneStick
            )
            || self.is_spun()
            || self.cones().is_some()
            || self.is_sapling()
            || self.is_nest()
            || self.is_hive()
            || self.is_tall_grass()
            || self.snowy_grass().is_some()
            || self.is_crop()
    }

    /// What's left of it without what grows on it, and if it wasn't tilled.
    pub fn earth(self) -> Option<Self> {
        use Block::*;
        match self {
            Dirt | Grass | Needles | Moss | Lichen | Soil | FrozenSoil | FertileSoil | FrozenFertileSoil => Some(Dirt),
            DarkEarth | LushGrass | DarkSoil | FrozenDarkSoil | FertileDarkSoil | FrozenFertileDarkSoil => {
                Some(DarkEarth)
            }
            Sand | SandyLichen => Some(Sand),
            _ => None,
        }
    }

    /// What it's like once it's tilled, if it can be.
    pub fn tilled(self) -> Option<Self> {
        match self.earth() {
            _ if self.is_tilled() => None,
            Some(Block::DarkEarth) => Some(Block::DarkSoil),
            Some(Block::Dirt) => Some(Block::Soil),
            _ => (self == Block::Mud).then_some(Block::Soil),
        }
    }

    pub fn is_tilled(self) -> bool {
        matches!(self, Block::Soil | Block::DarkSoil) || self.is_frozen_soil() || self.is_fertilized()
    }

    /// Whether tall grass and flowers grow on it.
    pub fn is_grassy(self) -> bool {
        matches!(self, Block::Grass | Block::LushGrass)
    }

    /// Whether it's what mushrooms grow on.
    pub fn is_forest_floor(self) -> bool {
        matches!(self, Block::Needles | Block::Moss | Block::Lichen)
    }

    /// Rocks, nuggets or sticks lying on the ground.
    pub fn is_litter(self) -> bool {
        matches!(self, Block::Pebbles | Block::CopperNugget | Block::IronNugget | Block::Sticks)
            || self.lone().is_some()
    }

    /// The item that was put on the ground, if it's a single one.
    pub fn lone(self) -> Option<Item> {
        match self {
            Block::LoneRock => Some(Item::Rock),
            Block::LoneStick => Some(Item::Stick),
            _ => None,
        }
    }

    /// What a single rock or stick becomes when another is put there.
    pub fn with_another(self) -> Option<Self> {
        match self {
            Block::LoneRock => Some(Block::Pebbles),
            Block::LoneStick => Some(Block::Sticks),
            _ => None,
        }
    }

    /// Whether it lies on top of snow that's less than a block, in the cell above, and comes down when what's under it goes.
    pub fn lies_on_snow(self) -> bool {
        matches!(self, Block::Sticks | Block::Pebbles) || self.lone().is_some()
    }

    /// Whether snow lies around it, in the same cell. It also falls past it, unless it `has_step`. Sticks it buries for good.
    #[inline]
    pub fn stands_in_snow(self) -> bool {
        // It's asked all the time.
        static STANDS: LazyLock<Table<bool>> = LazyLock::new(|| Block::table(Block::find_stands_in_snow));
        STANDS[self as usize]
    }

    fn find_stands_in_snow(self) -> bool {
        let grass = self.is_tall_grass() || self.snowy_grass().is_some();
        self.in_fence()
            || self.has_step()
            || self.is_thin_log()
            || self.bed().is_some()
            || self.is_chair()
            || self.is_open_door()
            || self.is_open_trapdoor()
            || self.is_open_forge_door()
            || self.is_dug_out()
            || self == Block::Stump
            || self.is_roots()
            || self.is_low_ice()
            || matches!(self.in_spruce(), Block::Campfire | Block::Rack | Block::Mill)
            || self.is_lantern()
            || self.is_pot()
            || self.is_heart()
            || self.torch().is_some()
            || self.rails().is_some()
            || self == Block::Rug
            || self.is_animal_bed()
            || self.turner().is_some()
            || self.is_ladder()
            || self.is_sign()
            || self.is_trophy()
            || self.is_bone_heap()
            || self.ingots().is_some()
            || self.shelf().is_some()
            || (self.is_plant() && !grass && self != Block::Sticks)
    }

    /// Whether it keeps light out. Fences, thin logs and axles are too thin to, as are the leaves of birches and
    /// larches. Beds, chairs, mounds, stumps, roots and mills are too low. What holds things, beehives and engines aren't whole
    /// blocks, and ice and glass are clear. How much gets through a window is up to `light.rs`.
    #[inline]
    pub fn blocks_light(self) -> bool {
        // It's asked for all blocks of each chunk that's drawn, several times.
        static BLOCKS: LazyLock<Table<bool>> = LazyLock::new(|| Block::table(Block::find_blocks_light));
        BLOCKS[self as usize]
    }

    fn find_blocks_light(self) -> bool {
        let low = self.is_dug_out() || self.is_roots() || matches!(self, Block::Stump | Block::Mill);
        let thin = low || self.is_fence() || self.is_thin_log() || self.turner().is_some() || self.is_shed();
        self.is_solid()
            && !thin
            && self.bed().is_none()
            && !self.is_chair()
            && (!self.holds_things() || self.heats_through())
            && self != Block::Pot
            && !self.is_lantern()
            && !self.is_heart()
            && self.ingots().is_none()
            && !self.has_slots()
            && !self.is_beehive()
            && !self.in_engine()
            && !self.is_any_ice()
            && self != Block::Glass
    }

    /// Whether it makes a difference to the light around if one becomes the other.
    pub fn lit_differently(self, other: Self) -> bool {
        self.blocks_light() != other.blocks_light()
            || self.is_shut_trapdoor() != other.is_shut_trapdoor()
            || self.is_leaves() != other.is_leaves()
            || (self.in_spruce() == Block::Window) != (other.in_spruce() == Block::Window)
            || ((self.is_cut() || other.is_cut()) && self != other)
            || (self.glow(), self.hue()) != (other.glow(), other.hue())
    }

    /// Whether daylight gets through from above, for plants and the sun's heat, and how it looks. It does through leaves, but not
    /// through a whole block of snow.
    #[inline]
    pub fn lets_daylight_by(self) -> bool {
        // It's asked all the time.
        static LETS: LazyLock<Table<bool>> =
            LazyLock::new(|| Block::table(|b| !b.blocks_light() || b.is_leaves() || b.in_spruce() == Block::Window));
        LETS[self as usize]
    }

    /// Whether it's made of bricks, in any shape.
    pub fn is_bricks(self) -> bool {
        matches!(self.whole(), Block::ClayBricks | Block::StoneBricks | Block::CrackedStoneBricks | Block::BasaltBricks)
    }

    /// Whether it's what roofs are covered with, which lies in rows, in any shape.
    pub fn is_roofing(self) -> bool {
        self.whole().is_shingles() || self.is_thatch()
    }

    /// Whether it's made of thatch, in any shape.
    pub fn is_thatch(self) -> bool {
        self.whole() == Block::Thatch
    }

    /// Whether it's a whole block that fences, doors and torches can be joined to, also if it's clear.
    pub fn is_wall(self) -> bool {
        self.is_opaque() || self == Block::Glass
    }

    /// Whether it completely hides what's behind it.
    #[inline]
    pub fn is_opaque(self) -> bool {
        // As for `blocks_light`.
        static OPAQUE: LazyLock<Table<bool>> = LazyLock::new(|| Block::table(Block::find_opaque));
        OPAQUE[self as usize]
    }

    fn find_opaque(self) -> bool {
        (self.blocks_light() && !self.is_leaves() && !self.is_cut() && !self.is_shut_trapdoor())
            || self.is_ice()
            || self == Block::IceBlock
    }
}

/// How many layers of loose snow are under the feet of someone who sinks this many deeper than usual.
pub fn sunk(layers: u8, sinks: u8) -> u8 {
    (layers - (layers / 2).min(3)).saturating_sub(sinks).max(1)
}

impl Block {
    pub fn is_ground(self) -> bool {
        use Block::*;
        matches!(self, Gravel | Clay | BlackSand)
            || self.is_tilled()
            || self.is_rock()
            || self.is_spring()
            || self.is_soft_ground()
    }

    /// What animals and time turn into each other.
    pub fn is_soft_ground(self) -> bool {
        use Block::*;
        (self.earth().is_some() && !self.is_tilled()) || matches!(self, BogMoss | Peat | Mud)
    }

    /// Whether it comes and goes without the player.
    pub fn is_wild(self) -> bool {
        (self == Block::Air || self.is_water() || self.is_lava() || self.is_frozen())
            || (self.lying_snow().is_some() && self != Block::PackedSnow)
            || (self.is_plant() && !self.is_crop() && self.lone().is_none())
            || self.is_dug_out()
            || self.is_roots()
            || matches!(self, Block::Lodge | Block::Branches | Block::Stump)
    }
}

/// Whether a block is somebody's work: it's neither from the ground, nor grows, nor is it of water, snow or ice. Trunks that
/// were put somewhere look like others.
pub fn is_work(block: Block) -> bool {
    !(block.is_ground() || block.is_wild() || block.is_log() || block.is_leaves())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn daylight_gets_by_what_is_clear_or_thin_and_not_through_roofs() {
        let clear = [Block::Glass, Block::Window, Block::Ice, Block::IceBlock, Block::SpruceLeaves, Block::Snow7];
        let thin = [Block::Air, Block::Fence, Block::Crate, Block::OpenTrapdoor];
        assert!(clear.iter().chain(&thin).all(|b| b.lets_daylight_by()));
        let roofs = [Block::Planks, Block::Thatch, Block::Snow, Block::PackedSnow];
        assert!(!roofs.iter().any(|b| b.lets_daylight_by()));
        assert!(!Block::ALL.iter().any(|b| (b.is_cut() || b.is_shut_trapdoor()) && b.lets_daylight_by()));
    }

    #[test]
    fn blocks_are_found_in_their_order_only() {
        assert_eq!(Block::Snow3.nth(Block::Snow1, Block::Snow7), Some(2));
        assert_eq!(Block::Snow1.plus(2), Block::Snow3);
        // Nothing far down the list is taken for what's 256 before it.
        for &block in &Block::ALL[256..] {
            let before = Block::ALL[block as usize - 256];
            assert_eq!(block.nth(before, before), None);
        }
    }

    #[test]
    fn work_is_what_does_not_come_about_by_itself() {
        use Block::*;
        for block in [Air, Stone, Dirt, Grass, Water, Lava, SpruceLog, SpruceLeaves, TallGrass1, Block::of_snow(3)] {
            assert!(!is_work(block), "{block:?}");
        }
        assert!([Planks, Torch, LarchTable, PackedSnow].into_iter().all(is_work));
    }
}
