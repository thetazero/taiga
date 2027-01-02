//! The block textures, painted in code.

use std::collections::HashMap;
use std::fmt::Display;
use std::ops::Range;
use std::sync::OnceLock;
use taiga_sim::character::{Dye, HairColor, Skin};
use taiga_sim::noise::{hash01, smoothstep};
use taiga_sim::torches::TorchKind;
use taiga_sim::wood::Wood;
use taiga_sim::{Berry, Block, Cure, EggOf, Item, Meat, Metal, Noodles, Piece, Tool, Vessel};

pub const SIZE: usize = 16;

/// Names the layers, and lists them all in order.
macro_rules! layers {
    ($($(#[$doc:meta])* $layer:ident,)*) => {
        #[derive(Clone, Copy, PartialEq, Debug)]
        #[repr(u16)]
        enum Layer {
            $($(#[$doc])* $layer,)*
        }

        const LAYERS: &[Layer] = &[$(Layer::$layer),*];
    };
}

layers! {
    Water,
    Stone,
    Gravel,
    Granite,
    Slate,
    Limestone,
    Basalt,
    BasaltTop,
    BasaltBricks,
    Obsidian,
    BlackSand,
    Dirt,
    GrassTop,
    GrassSide,
    NeedlesTop,
    NeedlesSide,
    MossTop,
    MossSide,
    Mud,
    Clay,
    RockSalt,
    Snow,
    SpruceBark,
    SpruceEnd,
    SpruceLeaves,
    BirchBark,
    BirchEnd,
    BirchLeaves,
    Planks,
    Door,
    Campfire,
    Embers,
    Coals,
    Char,
    Mushroom,
    Pebbles,
    PackedSnow,
    HareFur,
    DeerFur,
    WolfFur,
    PaleFur,
    DarkFur,
    RatFur,
    RatSkin,
    BearFur,
    Fleece,
    Knit,
    Straw,
    Blanket,
    Linen,
    TallGrass1,
    TallGrass2,
    TallGrass3,
    TallGrass4,
    TallGrass5,
    TallGrassTop4,
    TallGrassTop5,
    SnowyGrass3,
    SnowyGrass4,
    SnowyGrass5,
    Soil,
    Barley1,
    Barley2,
    Barley3,
    RipeBarley,
    FrozenBarley,
    YoungBlueberryBush,
    BlueberryBush,
    RipeBlueberryBush,
    UnhealthyBlueberryBush,
    YoungLingonberryBush,
    LingonberryBush,
    RipeLingonberryBush,
    UnhealthyLingonberryBush,
    YoungRaspberryBush,
    RaspberryBush,
    RipeRaspberryBush,
    UnhealthyRaspberryBush,
    DeadBush,
    DeadRaspberryBush,
    SmallClover,
    Clover,
    Sprout,
    Turnip2,
    Turnip3,
    RipeTurnip,
    FrozenTurnip,
    Cabbage2,
    Cabbage3,
    RipeCabbage,
    FrozenCabbage,
    Flax1,
    Flax2,
    Flax3,
    RipeFlax,
    FrozenFlax,
    Twig,
    LichenTop,
    LichenSide,
    BogMossTop,
    BogMossSide,
    Peat,
    DarkWater,
    PineBark,
    PineEnd,
    PineLeaves,
    LarchBark,
    LarchEnd,
    LarchLeaves,
    LarchTwigs,
    DeadBark,
    DeadEnd,
    Shrub,
    Sedge,
    ShrubTop,
    Cracks,
    ThinIce,
    Ice,
    ThickIce,
    StrippedSpruce,
    StrippedBirch,
    StrippedPine,
    StrippedLarch,
    Window,
    Plumage,
    Rust,
    Scales,
    Fin,
    PikeScales,
    SalmonScales,
    DragonScales,
    DragonBelly,
    DragonWing,
    Horn,
    BeaverFur,
    BeaverTail,
    Yellow,
    Olive,
    Lodge,
    Branches,
    Gnawed,
    Tanned,
    Cloth,
    WhiteCloth,
    OchreCloth,
    RedCloth,
    GreenCloth,
    BlueCloth,
    BrownCloth,
    PaleFace,
    Face,
    TanFace,
    BrownFace,
    DarkFace,
    DeepFace,
    BrownHair,
    RedHair,
    BlondHair,
    GrayHair,
    WhiteHair,
    SmallSpring,
    Spring,
    LargeSpring,
    HotSpring,
    WetStone,
    SpruceSapling,
    PineSapling,
    BirchSapling,
    LarchSapling,
    OwlFeathers,
    EagleFeathers,
    Beak,
    Nest,
    Eggshell,
    DragonEggshell,
    Bellows,
    CopperOre,
    IronOre,
    TitaniumOre,
    MysteryOre,
    CoalSeam,
    Copper,
    Iron,
    Steel,
    Titanium,
    Mystery,
    Fireweed,
    Buttercup,
    Harebell,
    Hive,
    Comb,
    Molten,
    /// Right after that, which glows too: see `glows` in the shader.
    Lava,
    PaleGlow,
    ClayBricks,
    StoneBricks,
    CrackedStoneBricks,
    Glass,
    DarkEarth,
    LushGrassTop,
    LushGrassSide,
    DarkSoil,
    FrozenSoil,
    FrozenDarkSoil,
    FertileSoil,
    FertileDarkSoil,
    FrozenFertileSoil,
    FrozenFertileDarkSoil,
    Sand,
    SandyLichenTop,
    SandyLichenSide,
    /// Fired clay, of pots.
    Earthenware,
    CastSide,
    RetortSide,
    /// Smooth, unlike metal that was hammered.
    CopperIngot,
    IronIngot,
    SteelIngot,
    /// The side of a forge's door that's away from the fire.
    ForgeDoorFront,
    Wax,
    Tallow,
    PinePlanks,
    LarchPlanks,
    BirchPlanks,
    DeadPlanks,
    Web,
    CaveFungus,
    BeetleShell,
    SalamanderSkin,
    SpiderEggs,
    SpiderShell,
    SquirrelFur,
    MooseFur,
    Antler,
    /// The scales of a cone.
    Cone,
    SpiderLeg,
    /// Of what's made of each wood but spruce: doors, windows, and what's darker than its planks, like posts and ladders.
    PineDoor,
    LarchDoor,
    BirchDoor,
    DeadDoor,
    PineWindow,
    LarchWindow,
    BirchWindow,
    DeadWindow,
    PineTrim,
    LarchTrim,
    BirchTrim,
    DeadTrim,
    RugFur,
    Reeds,
    ReedsTop,
    Shingles,
    PineShingles,
    LarchShingles,
    BirchShingles,
    DeadShingles,
    Thatch,
    SpruceFace,
    PineFace,
    LarchFace,
    BirchFace,
    DeadFace,
    // From here on, only pictures of items.
    DoorIcon,
    Stick,
    Hatchet,
    Pick,
    Shovel,
    Hoe,
    Spear,
    Salt,
    SaltedMushroom,
    DriedMushroom,
    DriedGrain,
    SmokedMushroom,
    FenceIcon,
    GateIcon,
    BedIcon,
    SmallBedIcon,
    LargeBedIcon,
    CrateIcon,
    Rotten,
    Grain,
    Flatbread,
    Fiber,
    ThinBirchIcon,
    ThinSpruceIcon,
    Hide,
    Rawhide,
    Leather,
    Bark,
    TorchIcon,
    LitTorchIcon,
    Sled,
    HatIcon,
    CoatIcon,
    TrousersIcon,
    BootsIcon,
    Fur,
    FurHatIcon,
    FurCoatIcon,
    FurTrousersIcon,
    FurBootsIcon,
    FishingRod,
    ThinPineIcon,
    ThinLarchIcon,
    KeelIcon,
    RibsIcon,
    HidePanelIcon,
    WoodPanelIcon,
    SeatIcon,
    Egg,
    RoastEgg,
    DragonEgg,
    RoastDragonEgg,
    Feather,
    BowIcon,
    ArrowIcon,
    Flour,
    Dough,
    Honey,
    BeehiveIcon,
    /// Of tame animals.
    Collar,
    /// Hide that hangs in animal flaps.
    Strip,
}

use Layer::*;

/// After `LAYERS` come the rest of the pictures of each of `RUNNING`, then all `Item::meats`, then all `Item::metals`, then `ICONS`.
const MEATS_FROM: u32 = LAYERS.len() as u32 + (RUN * RUN - 1) as u32 * RUNNING.len() as u32;
const METALS_FROM: u32 = MEATS_FROM + (Meat::ALL.len() * Cure::ALL.len()) as u32;
/// Of each metal, an ingot, its tools, armor and, but for steel, a nugget.
const ICONS_FROM: u32 = METALS_FROM + (Metal::ALL.len() * (Tool::ALL.len() + 4) - 1) as u32;
pub const LAYER_COUNT: u32 = ICONS_FROM + ICONS.len() as u32;
/// `corner` has 11 bits for them, and any GPU for desktops has room for as many.
const _: () = assert!(LAYER_COUNT <= 1 << 11);

/// A corner of a picture as vertices have it. As u and v are at most 16, the layer goes on in the upper bits of u, as it
/// doesn't fit in a byte.
pub fn corner([u, v]: [u8; 2], layer: u16) -> [u8; 3] {
    let [low, high] = layer.to_le_bytes();
    [u | high << 5, v, low]
}

/// The u, v and layer that `corner` got.
pub fn from_corner([u, v, low]: [u8; 3]) -> ([u8; 2], u16) {
    ([u & 31, v], u16::from_le_bytes([low, u >> 5]))
}

/// The boards of planks, shingles, thatch, the cracks in clay and the pieces in coal seams run on from block to block, so
/// those have a picture for each of this many blocks across and down, after which they repeat. So do copper and iron ore,
/// for their lumps not to be the same in each, the fur of rugs, and stone bricks that are each cracked in their own way.
const RUN: i32 = 4;
const RUNNING: [Layer; 17] = [
    Planks,
    Clay,
    CopperOre,
    IronOre,
    CoalSeam,
    PinePlanks,
    LarchPlanks,
    BirchPlanks,
    DeadPlanks,
    Shingles,
    PineShingles,
    LarchShingles,
    BirchShingles,
    DeadShingles,
    RugFur,
    Thatch,
    CrackedStoneBricks,
];

/// The side of a log whose bark animals ate.
pub fn stripped(log: Block) -> u16 {
    let layer = match log.upright() {
        Block::BirchLog | Block::ThinBirchLog => StrippedBirch,
        Block::PineLog | Block::ThinPineLog => StrippedPine,
        Block::LarchLog | Block::ThinLarchLog => StrippedLarch,
        _ => StrippedSpruce,
    };
    layer as u16
}

/// The texture of a block's face; `up` is 1 for the top, -1 for the bottom, and 0 for a side. Along the block's
/// axis, that is: the top of a log on its side is one of its ends.
pub fn layer(block: Block, up: i32) -> u16 {
    let pick = |top, side, bottom| match up {
        1 => top,
        0 => side,
        _ => bottom,
    };
    let layer = match block.upright().whole() {
        Block::Air | Block::Water => Water,
        _ if block.has_cones() => return self::layer(block.without_cones(), up),
        Block::ThinIce => ThinIce,
        Block::Ice => Ice,
        Block::ThickIce => ThickIce,
        block if block.ice_layers().is_some() => ThickIce,
        Block::Stone | Block::Mill | Block::StoneChest | Block::StoneCrate => Stone,
        Block::Granite => Granite,
        Block::Slate => Slate,
        Block::Limestone => Limestone,
        Block::Basalt => pick(BasaltTop, Basalt, BasaltTop),
        Block::Obsidian | Block::EmberHeart | Block::QuenchedHeart => Obsidian,
        Block::BasaltBricks => BasaltBricks,
        Block::BlackSand => BlackSand,
        Block::Lava => Lava,
        Block::Gravel => Gravel,
        _ if let Some((ground, _)) = block.dug_out() => return self::layer(ground, up),
        Block::Dirt => Dirt,
        Block::Grass => pick(GrassTop, GrassSide, Dirt),
        Block::Needles => pick(NeedlesTop, NeedlesSide, Dirt),
        Block::Moss => pick(MossTop, MossSide, Dirt),
        Block::Lichen => pick(LichenTop, LichenSide, Dirt),
        Block::DarkEarth => DarkEarth,
        Block::LushGrass => pick(LushGrassTop, LushGrassSide, DarkEarth),
        Block::Sand => Sand,
        Block::SandyLichen => pick(SandyLichenTop, SandyLichenSide, Sand),
        Block::BogMoss => pick(BogMossTop, BogMossSide, Peat),
        Block::Peat => Peat,
        Block::Mud => Mud,
        Block::Clay => Clay,
        Block::ClayBricks => ClayBricks,
        Block::StoneBricks => StoneBricks,
        Block::CrackedStoneBricks => CrackedStoneBricks,
        Block::OldChest | Block::ForemansChest => DeadPlanks,
        Block::Glass => Glass,
        Block::Bellows => pick(Planks, Bellows, Planks),
        _ if block.in_engine() => Steel,
        Block::Lodge => Lodge,
        Block::Branches => Branches,
        Block::Stump => Gnawed,
        Block::PineRoots => PineBark,
        Block::LarchRoots => LarchBark,
        Block::Web => Web,
        Block::SpiderEggs => SpiderEggs,
        _ if block.cones().is_some() => Cone,
        Block::CaveFungus => CaveFungus,
        Block::DragonNest | Block::DragonNest1 => ThickIce,
        _ if block.is_nest() => Nest,
        _ if block.is_hive() => Hive,
        Block::RockSalt => RockSalt,
        Block::CopperOre => CopperOre,
        Block::IronOre => IronOre,
        Block::TitaniumOre => TitaniumOre,
        Block::MysteryOre => MysteryOre,
        Block::CoalSeam => CoalSeam,
        Block::SmallSpring => pick(SmallSpring, WetStone, Stone),
        Block::Spring => pick(Spring, WetStone, Stone),
        Block::LargeSpring => pick(LargeSpring, WetStone, Stone),
        Block::HotSpring => pick(HotSpring, WetStone, Stone),
        Block::Snow => Snow,
        Block::SpruceLog => pick(SpruceEnd, SpruceBark, SpruceEnd),
        Block::SpruceLeaves => SpruceLeaves,
        Block::ThinSpruceLog => pick(SpruceEnd, SpruceBark, SpruceEnd),
        Block::PineLog | Block::ThinPineLog => pick(PineEnd, PineBark, PineEnd),
        Block::PineLeaves => PineLeaves,
        Block::LarchLog | Block::ThinLarchLog => pick(LarchEnd, LarchBark, LarchEnd),
        Block::LarchLeaves => LarchLeaves,
        Block::DeadLog => pick(DeadEnd, DeadBark, DeadEnd),
        Block::BirchLog | Block::ThinBirchLog => pick(BirchEnd, BirchBark, BirchEnd),
        Block::BirchLeaves => BirchLeaves,
        Block::BirchTwigs | Block::LarchTwigs => LarchTwigs,
        _ if let Some(wood) = block.wood() => wooden(block, wood),
        _ if block.rails().is_some() => block.rail_metal().map_or(Planks, metal_layer),
        Block::Rug => RugFur,
        Block::AshHeap => Char,
        _ if block.is_antlers() || block.is_bone_heap() => Antler,
        _ if let Some((metal, _)) = block.ingots() => match metal {
            Metal::Copper => CopperIngot,
            Metal::Iron => IronIngot,
            _ => SteelIngot,
        },
        // As in its mouth.
        _ if block.is_tooth() => DragonBelly,
        _ if block.turner().is_some() => SpruceBark,
        _ if block.is_beehive() => Planks,
        Block::Cast => pick(Clay, CastSide, Clay),
        Block::Retort => pick(Earthenware, RetortSide, Earthenware),
        _ if block.is_pot() => Earthenware,
        Block::PaleLantern | Block::PaleHeart | Block::DarkHeart => Stone,
        Block::EmberLantern => Steel,
        _ if block.forge_door().is_some() => Clay,
        _ if block.bed().is_some() => Blanket,
        _ if block.is_animal_bed() => Straw,
        Block::Campfire => Campfire,
        _ if block.is_campfire() => Embers,
        _ if let Some(torch) = block.torch() => match torch.kind {
            TorchKind::Torch => BirchBark,
            TorchKind::Candle => Wax,
            TorchKind::Tallow => Tallow,
        },
        Block::YoungBlueberryBush => YoungBlueberryBush,
        Block::BlueberryBush => BlueberryBush,
        Block::RipeBlueberryBush => RipeBlueberryBush,
        Block::UnhealthyBlueberryBush => UnhealthyBlueberryBush,
        Block::YoungLingonberryBush => YoungLingonberryBush,
        Block::LingonberryBush => LingonberryBush,
        Block::RipeLingonberryBush => RipeLingonberryBush,
        Block::UnhealthyLingonberryBush => UnhealthyLingonberryBush,
        Block::YoungRaspberryBush => YoungRaspberryBush,
        Block::RaspberryBush => RaspberryBush,
        Block::RipeRaspberryBush => RipeRaspberryBush,
        Block::UnhealthyRaspberryBush => UnhealthyRaspberryBush,
        Block::DeadBlueberryBush | Block::DeadLingonberryBush => DeadBush,
        Block::DeadRaspberryBush => DeadRaspberryBush,
        Block::SmallClover => SmallClover,
        Block::Clover => Clover,
        Block::Mushroom => Mushroom,
        Block::Shrub => Shrub,
        Block::Sedge => Sedge,
        Block::Reeds => Reeds,
        Block::ReedsTop => ReedsTop,
        Block::Thatch => Thatch,
        Block::SpruceSapling => SpruceSapling,
        Block::BirchSapling => BirchSapling,
        Block::PineSapling => PineSapling,
        Block::LarchSapling => LarchSapling,
        Block::Pebbles | Block::LoneRock => Pebbles,
        Block::CopperNugget => Copper,
        Block::IronNugget => Iron,
        Block::Sticks | Block::LoneStick => Twig,
        Block::TallGrass1 => TallGrass1,
        Block::TallGrass2 => TallGrass2,
        Block::TallGrass3 => TallGrass3,
        Block::Fireweed => Fireweed,
        Block::Buttercup => Buttercup,
        Block::Harebell => Harebell,
        Block::TallGrass4 => TallGrass4,
        Block::TallGrass5 => TallGrass5,
        Block::TallGrassTop4 => TallGrassTop4,
        Block::TallGrassTop5 => TallGrassTop5,
        _ if block.snowy_grass().is_some() => SnowyGrass3,
        Block::Soil => pick(Soil, Dirt, Dirt),
        Block::DarkSoil => pick(DarkSoil, DarkEarth, DarkEarth),
        Block::FrozenSoil => pick(FrozenSoil, Dirt, Dirt),
        Block::FrozenDarkSoil => pick(FrozenDarkSoil, DarkEarth, DarkEarth),
        Block::FertileSoil => pick(FertileSoil, Dirt, Dirt),
        Block::FertileDarkSoil => pick(FertileDarkSoil, DarkEarth, DarkEarth),
        Block::FrozenFertileSoil => pick(FrozenFertileSoil, Dirt, Dirt),
        Block::FrozenFertileDarkSoil => pick(FrozenFertileDarkSoil, DarkEarth, DarkEarth),
        Block::Barley1 => Barley1,
        Block::Barley2 => Barley2,
        Block::Barley3 => Barley3,
        Block::RipeBarley => RipeBarley,
        Block::FrozenBarley => FrozenBarley,
        Block::Turnip1 | Block::Cabbage1 => Sprout,
        Block::Turnip2 => Turnip2,
        Block::Turnip3 | Block::WildTurnip => Turnip3,
        Block::RipeTurnip => RipeTurnip,
        Block::FrozenTurnip => FrozenTurnip,
        Block::Cabbage2 => Cabbage2,
        Block::Cabbage3 | Block::WildCabbage => Cabbage3,
        Block::RipeCabbage => RipeCabbage,
        Block::FrozenCabbage => FrozenCabbage,
        Block::Flax1 => Flax1,
        Block::Flax2 => Flax2,
        Block::Flax3 | Block::WildFlax => Flax3,
        Block::RipeFlax => RipeFlax,
        Block::FrozenFlax => FrozenFlax,
        _ => match block.snow() {
            Some((_, true)) => PackedSnow,
            _ => Snow,
        },
    };
    layer as u16
}

fn wooden(block: Block, wood: Wood) -> Layer {
    let of = |layers: [Layer; Wood::ALL.len()]| layers[wood as usize];
    match block.in_spruce() {
        Block::Window => of([Window, PineWindow, LarchWindow, BirchWindow, DeadWindow]),
        // Darker than what it's likely to be on.
        block if block.is_ladder() => trim_layer(wood),
        Block::Shingles => of([Shingles, PineShingles, LarchShingles, BirchShingles, DeadShingles]),
        block if block.is_door() => of([Door, PineDoor, LarchDoor, BirchDoor, DeadDoor]),
        _ => of([Planks, PinePlanks, LarchPlanks, BirchPlanks, DeadPlanks]),
    }
}

fn trim_layer(wood: Wood) -> Layer {
    [SpruceBark, PineTrim, LarchTrim, BirchTrim, DeadTrim][wood as usize]
}

/// The posts of crates and the straps of chests that are made of it.
pub fn trim(wood: Wood) -> u16 {
    trim_layer(wood) as u16
}

/// What signs that are made of it are written on.
pub fn sign_face(wood: Wood) -> u16 {
    [SpruceFace, PineFace, LarchFace, BirchFace, DeadFace][wood as usize] as u16
}

/// The texture of a block that is so many blocks across and down a wall or floor, if it's not the same everywhere.
pub fn running(block: Block, across: i32, down: i32) -> Option<u16> {
    let runs = matches!(block, Block::Clay | Block::CopperOre | Block::IronOre | Block::CoalSeam | Block::Rug)
        || block.is_planks()
        || block.is_shingles()
        || matches!(block, Block::Thatch | Block::CrackedStoneBricks);
    let first = layer(block, 0);
    let nth = RUNNING.iter().position(|&running| runs && running as u16 == first)? as i32;
    let rest = LAYERS.len() as i32 + (RUN * RUN - 1) * nth;
    Some(match down.rem_euclid(RUN) * RUN + across.rem_euclid(RUN) {
        0 => first,
        i => (rest + i - 1) as u16,
    })
}

/// The top of low bushes.
pub const SHRUB_TOP: u16 = ShrubTop as u16;

/// Water over peat.
pub const DARK_WATER: u16 = DarkWater as u16;

/// The first of the four springs.
pub const SPRING: u16 = SmallSpring as u16;

/// Ice that's too thin to carry anything, which doesn't ripple like water.
pub const THIN_ICE: u16 = ThinIce as u16;

/// The overall color of water over peat.
pub fn dark_water() -> [u8; 3] {
    let [r, g, b, _] = pixel(DarkWater, 0, 0);
    [r, g, b]
}

/// The texture of snowy grass under a block, which may be the top of it.
pub fn snowy_grass(above: Block) -> u16 {
    let layer = match above {
        Block::TallGrassTop4 => SnowyGrass4,
        Block::TallGrassTop5 => SnowyGrass5,
        _ => SnowyGrass3,
    };
    layer as u16
}

/// The textures that glow, one after the other.
pub const EMBERS: u16 = Embers as u16;
pub const COALS: u16 = Coals as u16;
/// Metal, which glows too.
pub const MOLTEN: u16 = Molten as u16;
/// What shines in pale lanterns.
pub const PALE_GLOW: u16 = PaleGlow as u16;
/// Burnt wood.
pub const CHAR: u16 = Char as u16;
pub const EARTHENWARE: u16 = Earthenware as u16;
pub const FORGE_DOOR_FRONT: u16 = ForgeDoorFront as u16;

/// Not a picture: the alpha of each pixel is how far along breaking a block is when it cracks.
/// It's 1 where it never does.
pub const CRACKS: u16 = Cracks as u16;

/// The texture of something under a block that falls apart pixel by pixel as it's broken, instead of cracking.
pub fn crumbling(block: Block, above: Block) -> Option<u16> {
    if block.snowy_grass().is_some() {
        return Some(snowy_grass(above));
    }
    let crumbles = block.is_leaves()
        || (block.is_plant()
            && !matches!(block, Block::Pebbles | Block::LoneRock | Block::CopperNugget | Block::IronNugget));
    crumbles.then(|| layer(block, 0))
}

/// The textures of leaves that turn yellow in autumn.
pub const TURNING: [u16; 2] = [BirchLeaves as u16, LarchLeaves as u16];
/// The first of the two saplings that do so too.
pub const SHEDDING: u16 = BirchSapling as u16;

/// What engines are made of.
pub const STEEL: u16 = Steel as u16;

/// Of the eggs in a nest.
pub const EGGSHELL: u16 = Eggshell as u16;
pub const DRAGON_EGGSHELL: u16 = DragonEggshell as u16;

/// Of the honey in a bees' nest.
pub const COMB: u16 = Comb as u16;
/// Of bees: both kinds of stripes, and their wings.
pub const BEE: [u16; 3] = [DarkFur as u16, Yellow as u16, PaleFur as u16];

/// What beds are made of.
pub const STRAW: u16 = Straw as u16;
pub const BLANKET: u16 = Blanket as u16;
pub const LINEN: u16 = Linen as u16;

/// Of hares, deer and wolves, pale and dark, and of rats, and their skin; of birds; of bears; of fish; of beavers; of owls and eagles, and their beaks; of songbirds; of pike and salmon; of giant beetles and salamanders; of squirrels; of sheep; and of moose, and their antlers.
pub const FUR: [u16; 27] = [
    HareFur as u16,
    DeerFur as u16,
    WolfFur as u16,
    PaleFur as u16,
    DarkFur as u16,
    RatFur as u16,
    RatSkin as u16,
    Plumage as u16,
    Rust as u16,
    BearFur as u16,
    Scales as u16,
    Fin as u16,
    BeaverFur as u16,
    BeaverTail as u16,
    OwlFeathers as u16,
    EagleFeathers as u16,
    Beak as u16,
    Yellow as u16,
    Olive as u16,
    PikeScales as u16,
    SalmonScales as u16,
    BeetleShell as u16,
    SalamanderSkin as u16,
    SquirrelFur as u16,
    Fleece as u16,
    MooseFur as u16,
    Antler as u16,
];

pub const CONE: u16 = Cone as u16;
/// Of what's only bones.
pub const BONES: u16 = Antler as u16;
/// Those of a smith, who stands in fire.
pub const BURNT_BONES: u16 = Obsidian as u16;

/// Of ice dragons: their backs, their bellies, their wings, their horns and claws, and their eyes.
pub const DRAGON: [u16; 5] = [DragonScales as u16, DragonBelly as u16, DragonWing as u16, Horn as u16, Beak as u16];

/// What tame animals wear, so that they're easily told from wild ones.
pub const COLLAR: u16 = Collar as u16;
pub const STRIP: u16 = Strip as u16;

/// Of cave spiders: their shells, their legs and their fangs.
pub const SPIDER: [u16; 3] = [SpiderShell as u16, SpiderLeg as u16, Horn as u16];

/// Of frost walkers.
pub const SNOW: u16 = Snow as u16;

/// What the player wears, of leather and of fur.
pub const TANNED: u16 = Tanned as u16;
pub const WARM_FUR: u16 = BearFur as u16;
pub const WOOLEN: u16 = Knit as u16;

/// What they wear underneath.
pub fn cloth(dye: Dye) -> u16 {
    let layer = match dye {
        Dye::Gray => Cloth,
        Dye::White => WhiteCloth,
        Dye::Ochre => OchreCloth,
        Dye::Red => RedCloth,
        Dye::Green => GreenCloth,
        Dye::Blue => BlueCloth,
        Dye::Brown => BrownCloth,
    };
    layer as u16
}

pub fn skin(skin: Skin) -> u16 {
    let layer = match skin {
        Skin::Pale => PaleFace,
        Skin::Light => Face,
        Skin::Tan => TanFace,
        Skin::Brown => BrownFace,
        Skin::Dark => DarkFace,
        Skin::Deep => DeepFace,
    };
    layer as u16
}

pub fn hair(color: HairColor) -> u16 {
    let layer = match color {
        HairColor::Black => DarkFur,
        HairColor::Brown => BrownHair,
        HairColor::Red => RedHair,
        HairColor::Blond => BlondHair,
        HairColor::Gray => GrayHair,
        HairColor::White => WhiteHair,
    };
    layer as u16
}

fn metal_layer(metal: Metal) -> Layer {
    match metal {
        Metal::Copper => Copper,
        Metal::Iron => Iron,
        Metal::Steel => Steel,
        Metal::Titanium => Titanium,
        Metal::Mystery => Mystery,
    }
}

pub fn metal(metal: Metal) -> u16 {
    metal_layer(metal) as u16
}

/// What the head of a spear is of.
pub fn spear_head(spear: Item) -> u16 {
    match spear {
        Item::Tool(_, metal) => metal_layer(metal) as u16,
        Item::ToothSpear => DragonBelly as u16,
        _ => Stone as u16,
    }
}

/// The picture of an item. Only ladders have one for each wood: the rest of what's made of it is shown as it is.
pub fn icon(item: Item) -> u16 {
    let item = match item {
        Item::Block(block) if !block.is_ladder() && !block.is_planks() => Item::Block(block.in_spruce()),
        Item::Noodles(_, noodles) => Item::Noodles(EggOf::Goose, noodles),
        _ => item,
    };
    if let Some(i) = ICONS.iter().position(|i| i.0 == item) {
        return (ICONS_FROM as usize + i) as u16;
    }
    let layer = match item {
        Item::Block(Block::Fence) => FenceIcon,
        Item::Block(Block::Gate) => GateIcon,
        Item::Block(Block::Door) => DoorIcon,
        Item::Block(Block::Bed) => BedIcon,
        Item::Block(Block::SmallBed) => SmallBedIcon,
        Item::Block(Block::LargeBed) => LargeBedIcon,
        Item::Block(Block::ThinBirchLog) => ThinBirchIcon,
        Item::Block(Block::ThinSpruceLog) => ThinSpruceIcon,
        Item::Block(Block::ThinPineLog) => ThinPineIcon,
        Item::Block(Block::ThinLarchLog) => ThinLarchIcon,
        Item::Block(Block::Crate) => CrateIcon,
        Item::Block(Block::Beehive) => BeehiveIcon,
        Item::Block(Block::Torch) => TorchIcon,
        Item::Block(Block::LitTorch) => LitTorchIcon,
        Item::Block(block) => return layer(block, 0),
        Item::Stick => Stick,
        Item::Rock => Pebbles,
        Item::Mushroom => Mushroom,
        Item::Fiber => Fiber,
        Item::BirchBark => Bark,
        Item::Hatchet => Hatchet,
        Item::Pick => Pick,
        Item::Shovel => Shovel,
        Item::Hoe => Hoe,
        Item::Spear => Spear,
        Item::Bow => BowIcon,
        Item::Arrow => ArrowIcon,
        Item::FishingRod => FishingRod,
        Item::Sled => Sled,
        Item::Keel => KeelIcon,
        Item::Ribs => RibsIcon,
        Item::HidePanel => HidePanelIcon,
        Item::WoodPanel => WoodPanelIcon,
        Item::Seat => SeatIcon,
        Item::Meat(..) => {
            let i = Item::meats().position(|m| m == item).expect("it's one of them");
            return (MEATS_FROM as usize + i) as u16;
        }
        Item::Tool(..) | Item::Armor(_) | Item::RimmedShield(_) | Item::Nugget(_) | Item::Ingot(_) => {
            let i = Item::metals().position(|m| m == item).expect("it's one of them");
            return (METALS_FROM as usize + i) as u16;
        }
        Item::SmokedMushroom => SmokedMushroom,
        Item::DriedMushroom => DriedMushroom,
        Item::DriedGrain => DriedGrain,
        Item::Grain => Grain,
        Item::Flour => Flour,
        Item::Dough => Dough,
        Item::Flatbread => Flatbread,
        Item::Salt => Salt,
        Item::SaltedMushroom => SaltedMushroom,
        Item::Hide => Hide,
        Item::Rawhide => Rawhide,
        Item::Leather => Leather,
        Item::LeatherHat => HatIcon,
        Item::LeatherCoat => CoatIcon,
        Item::LeatherTrousers => TrousersIcon,
        Item::LeatherBoots => BootsIcon,
        Item::Fur => Fur,
        Item::FurHat => FurHatIcon,
        Item::FurCoat => FurCoatIcon,
        Item::FurTrousers => FurTrousersIcon,
        Item::FurBoots => FurBootsIcon,
        Item::Egg(EggOf::Goose) => Egg,
        Item::RoastEgg(EggOf::Goose) => RoastEgg,
        Item::Egg(EggOf::Dragon) => DragonEgg,
        Item::RoastEgg(EggOf::Dragon) => RoastDragonEgg,
        Item::Honey => Honey,
        Item::Feather => Feather,
        Item::Rotten => Rotten,
        _ => unreachable!("{item:?} is in `ICONS`"),
    };
    layer as u16
}

/// How many pixels wide and high small pictures are. They're twice as big as those of other textures.
pub const SPRITE: i32 = 8;

/// Whether there's anything at a pixel of a small picture.
pub fn is_filled(layer: u16, x: i32, y: i32) -> bool {
    let inside = (0..SPRITE).contains(&x) && (0..SPRITE).contains(&y);
    inside && is_seen(layer, x * 2, y * 2)
}

/// Whether a pixel isn't see-through.
pub fn is_seen(layer: u16, x: i32, y: i32) -> bool {
    static PAINTED: std::sync::LazyLock<Vec<Vec<Image>>> = std::sync::LazyLock::new(paint);
    PAINTED[usize::from(layer)][0][(y * SIZE as i32 + x) as usize][3] > 0
}

/// The small pictures, in letters that stand for colors.
fn sprite(layer: Layer) -> Option<[&'static str; 8]> {
    Some(match layer {
        Campfire => ["", "", "", "", "", "   bb   ", " bBbBbb ", "sSbBbsSs"],
        // Snow can hide any of these from the bottom up, so each bit is joined to what's under or next to it.
        // Without berries, they look the same but for those.
        BlueberryBush => ["", "", "", "  g G   ", " gGggGg ", "gGgGggGg", "gGGgGgGG", " GgbGbg "],
        RipeBlueberryBush => ["", "", "", "  g G   ", " gGigGg ", "gIgGgiGg", "giGgIgiG", " GgbGbg "],
        LingonberryBush => ["", "", "", "", " q  Qq  ", "qQqQqQQq", "QqQqqQqQ", " qQbQbq "],
        RipeLingonberryBush => ["", "", "", "", " q  Qq  ", "qQrQqQrq", "RrQqrRqQ", " qQbQrq "],
        YoungBlueberryBush => ["", "", "", "", "", "  g G   ", "  GgGg  ", "   gb   "],
        YoungLingonberryBush => ["", "", "", "", "", "  q  Q  ", "  QqQq  ", "   qb   "],
        YoungRaspberryBush => ["", "", "", "", "", "  U  u  ", "  uUuU  ", "   ub   "],
        // Yellow and brown, with gaps.
        UnhealthyBlueberryBush => ["", "", "", "  # t   ", " t## #  ", "#b#t b# ", " #bb#bt#", " b#b#b  "],
        UnhealthyLingonberryBush => ["", "", "", "", " #  t#  ", "#t b# #t", " #b#bt# ", " b#b#b  "],
        UnhealthyRaspberryBush => {
            ["", "  t  #  ", " #b# b# ", "  b#t#  ", " #  b t ", "t##b b# ", "  b#bt  ", "  b  b  "]
        }
        // Only twigs.
        DeadBush => ["", "", "", "  ~  ~  ", " ~ ~ ~ ~", " ~~ ~~~ ", "  ~~~~  ", "   ~~   "],
        DeadRaspberryBush => ["", "  ~  ~  ", " ~ ~ ~ ~", "  ~  ~~ ", "  ~~ ~  ", "   ~~~  ", "   ~~   ", "  ~  ~  "],
        RaspberryBush => ["", "  U  u  ", " uUu Uu ", "  UuUuU ", " uUbuUu ", "uUuUbuUu", " ubUubu ", "  b  b  "],
        RipeRaspberryBush => ["", "  U  u  ", " uJu Uu ", "  UuUjU ", " jUbuJu ", "uUuJbuUj", " ubUubu ", "  b  b  "],
        // Low and dense, and once it's grown, with small red heads.
        SmallClover => ["", "", "", "", "", "  G  G  ", " GgGGgG ", "  g  g  "],
        Clover => ["", "", "", " 4   J  ", " gG4 gG ", "GGgGGgGG", "gGYgGYGg", " gGggGg "],
        Sprout => ["", "", "", "", "", "", " YG GY  ", "  G G   "],
        Turnip2 => ["", "", "", "", " G  G G ", " GGgGGG ", "  gGGg  ", "   aa   "],
        Turnip3 => ["", "", " G   G  ", " GG GGG ", "GGgGgGGG", " gGGGGg ", "  gGGg  ", "  aaaa  "],
        RipeTurnip => [" G   G  ", "GGG GGG ", "GgGGGgGG", " GgGgGG ", "  gGGg  ", " aaaaaa ", " aaaaaa ", "  cccc  "],
        FrozenTurnip => ["", "", "", " K   K  ", "kKK KKk ", " kKKKKk ", " vvvvvv ", "  wwww  "],
        Cabbage2 => ["", "", "", "", "  Y  Y  ", " YYGYYY ", "YGYYYGYY", " GYGGYG "],
        Cabbage3 => ["", "", "", "  YYYY  ", " YYCCYY ", "YYCCCCYY", "YGYCCYGY", " GYYYYG "],
        RipeCabbage => ["", "  YCCY  ", " YCCCCY ", "YCCYCCCY", "CYCCCYCC", "YCCYCCYC", "GYCCCCYG", " GYYYYG "],
        FrozenCabbage => ["", "", "", "  KwwK  ", " KwwwwK ", "KwwKwwwK", "KkwwwwkK", " kKKKKk "],
        Shrub => ["", "", "", "", "", " l   Ll ", "lLlLllLl", " llLlLl "],
        ThinBirchIcon => {
            ["  cccc  ", "  ccsc  ", "  cccc  ", "  bccc  ", "  cccc  ", "  ccbb  ", "  cccc  ", "  sccc  "]
        }
        ThinSpruceIcon => {
            ["  bBbb  ", "  bBbb  ", "  bbBb  ", "  Bbbb  ", "  Bbbb  ", "  bbBb  ", "  bBbb  ", "  bBbb  "]
        }
        // Snow can hide these from the bottom up too.
        SpruceSapling => {
            ["   q    ", "   q    ", "  qQq   ", "  QqQ   ", " qQqQq  ", " QqQqQ  ", "qQqQqQq ", "   b    "]
        }
        BirchSapling => {
            ["  uU    ", " UuuU   ", " uBUuU  ", "UuBuBu  ", " UuBUuU ", "  uBu   ", "   B    ", "   B    "]
        }
        PineSapling => ["   P    ", " P P P  ", " PPbPP  ", "  PbP   ", "PP b PP ", " PPbPP  ", "   b    ", "   b    "],
        LarchSapling => {
            ["   z    ", "   z    ", "  zZz   ", "   z    ", " zZbZz  ", "   b    ", "zZzbzZz ", "   b    "]
        }
        ThinPineIcon => {
            ["  hHhh  ", "  hHhh  ", "  hhHh  ", "  Hhhh  ", "  Hhhh  ", "  hhHh  ", "  hHhh  ", "  hHhh  "]
        }
        ThinLarchIcon => {
            ["  bBhb  ", "  hBbb  ", "  bhBb  ", "  Bbbh  ", "  Bhbb  ", "  bbBh  ", "  hBbb  ", "  bBhb  "]
        }
        Mushroom => ["", "", "", "  mmm   ", " mMmmm  ", " mmmMm  ", "   c    ", "   c    "],
        // A clump, of several sizes.
        CaveFungus => ["", "", "  OOo   ", " OWWOo  ", "   c OO ", "OO c OWO", " c cc c ", " c  c c "],
        Pebbles => ["", "", "", "", "", "    s   ", " ss SSs ", "sSSs sSs"],
        Stick => ["", "      b ", "     bB ", "    bB  ", "   bB   ", "  bB b  ", " bB     ", "        "],
        Hatchet => ["   ss   ", "  sSSb  ", " sSSbB  ", "  sbBSs ", "   bB s ", "  bB    ", " bB     ", " b      "],
        Pick => ["  sSSs  ", "    bSs ", "   bB Ss", "   bB  s", "  bB    ", "  bB    ", " bB     ", " b      "],
        Shovel => ["     sS ", "    sSSs", "    sSS ", "    bs  ", "   bB   ", "  bB    ", " bB     ", " b      "],
        Hoe => ["  sSSb  ", " sS bB  ", " s bB   ", "   bB   ", "  bB    ", "  bB    ", " bB     ", " b      "],
        Spear => ["      ss", "     sSs", "     bs ", "    bB  ", "   bB   ", "  bB    ", " bB     ", " b      "],
        BowIcon => ["  bBBb  ", " bB  Bb ", "bB    cb", "B    c  ", "B   c   ", "Bb c    ", " bc     ", " bb     "],
        ArrowIcon => ["     sss", "      Ss", "     B s", "    B   ", "W  B    ", "WWB     ", " cWW    ", "c WW    "],
        FishingRod => ["      bc", "     bBc", "    bB c", "   bB  c", "   bB  c", "  bB   c", " bB   rr", " b    cc"],
        Sled => ["", "", "       b", "MMMMMM b", "mmmmmmbb", " b  b b ", "BBBBBB  ", ""],
        KeelIcon => ["", "", "", "b      b", "bb    bb", "BbbbbbbB", " BBBBBB ", ""],
        RibsIcon => ["", "b      b", "bB    Bb", "bB    Bb", " bB  Bb ", " bBBBBb ", "  bbbb  ", ""],
        HidePanelIcon => ["", "bBBBBBBb", "BtttcttB", "BttcttcB", "BtctttcB", "BttttctB", "bBBBBBBb", ""],
        WoodPanelIcon => ["", "MMMMMMMM", "mmmmmmmm", "MMMMMMMM", "mmmmmmmm", "MMMMMMMM", "mmmmmmmm", ""],
        SeatIcon => ["", "", "", "MMMMMMMM", "mmmmmmmm", " b    b ", " b    b ", ""],
        GateIcon => ["", "b      b", "bBBBBBBb", "b  bb  b", "b  bb  b", "bBBBBBBb", "b      b", "b      b"],
        DoorIcon => ["  bBbBb ", "  bbbbb ", "  bBbBb ", "  bBbBb ", "  bBbsb ", "  bBbBb ", "  bbbbb ", "  bBbBb "],
        FenceIcon => [" bB  bB ", " bB  bB ", "BBBBBBBB", " bB  bB ", " bB  bB ", "BBBBBBBB", " bB  bB ", " bB  bB "],
        BedIcon => ["", "b       ", "b       ", "bcc    b", "bccGgGgb", "bMMgGgGb", "bBBBBBBb", "b      b"],
        SmallBedIcon => ["", "", "", "  yFy   ", " yFyyFy ", "bFyyFyyb", "bBBBBBBb", " bbbbbb "],
        LargeBedIcon => ["", "", "  yFyyF ", "yFyyFyyF", "byFyyFyb", "bBBBBBBb", "bBBBBBBb", "bbbbbbbb"],
        CrateIcon => ["", "BBBBBBBB", "bMMbbMMb", "BBBBBBBB", "bMMbbMMb", "BBBBBBBB", "bMMbbMMb", "BBBBBBBB"],
        BeehiveIcon => ["BBBBBBBB", " MMMMMM ", " yyyyyy ", " MMMMMM ", " yyyyyy ", " MMMMMM ", " MbbbbM ", " BBBBBB "],
        // With the fur on, scraped and dried, and smoked.
        Hide => ["bb    bb", "bBBbbBBb", " BBBBBB ", "  BbBB  ", " BBBBbB ", " BbBBBB ", "bBBbbBBb", "bb    bb"],
        Rawhide => ["tt    tt", "tccttcct", " cccccc ", "  ctcc  ", " cccctc ", " ctcccc ", "tccttcct", "tt    tt"],
        Leather => ["hh    hh", "hHHhhHHh", " HHHHHH ", "  HhHH  ", " HHHHhH ", " HhHHHH ", "hHHhhHHh", "hh    hh"],
        HatIcon => ["", "  HHHH  ", " HHHHHH ", " HHHHHH ", "hhhhhhhh", "hH    Hh", "hH    Hh", " h    h "],
        CoatIcon => ["  H  H  ", " HHHHHH ", "HHHhHHHH", "HhHhHHhH", "HhHhHHhH", "hhHhHHhh", "  HhHH  ", "  hhhh  "],
        TrousersIcon => {
            [" hhhhhh ", " HHHHHH ", " HHhhHH ", " HH  HH ", " HH  HH ", " HH  HH ", " HH  HH ", " hh  hh "]
        }
        BootsIcon => ["", " HH  HH ", " hh  hh ", " HH  HH ", " HH  HH ", " HHH HHH", " hhh hhh", ""],
        Fur => ["e  EE  e", "eEEeEEEe", " EeEEeE ", " EEEeEE ", " eEEEEe ", "eEEeEEEe", "e EEeE e", "   ee   "],
        FurHatIcon => ["", "  EEEE  ", " EEeEEE ", " EEEEeE ", "wwwwwwww", "eE    Ee", "eE    Ee", " e    e "],
        FurCoatIcon => ["  w  w  ", " EwwwwE ", "EEEeEEEE", "EeEeEEeE", "EeEeEEeE", "wwEeEEww", "  EeEE  ", "  wwww  "],
        FurTrousersIcon => {
            [" eeeeee ", " EEEEEE ", " EEeeEE ", " Ee  EE ", " EE  eE ", " EE  EE ", " eE  Ee ", " ee  ee "]
        }
        FurBootsIcon => ["", " ww  ww ", " Ee  eE ", " EE  Ee ", " eE  EE ", " EEE EEE", " eee eee", ""],
        Rotten => ["", "   kk   ", "  kKok  ", " kOokKk ", " koKkOok", "kKkoOokk", " kkKkkk ", ""],
        Egg => ["", "   WW   ", "  WWWc  ", "  WWcW  ", " WWWWWc ", " WcWWcc ", "  WWcc  ", "   cc   "],
        RoastEgg => ["", "   tt   ", "  ttth  ", "  tttt  ", " ttHtth ", " tttthh ", "  tthh  ", "   hh   "],
        DragonEgg => ["   WS   ", "  WSSs  ", "  SISS  ", " WSSSIs ", " SSISSs ", " SISSIs ", " sSSSss ", "  ssss  "],
        RoastDragonEgg => {
            ["   tH   ", "  ttHh  ", "  tDHH  ", " ttHHDh ", " tHDHHh ", " HDHHDh ", " hHHHhh ", "  hhhh  "]
        }
        Feather => ["      sW", "    sWWS", "   sWSW ", "  sWSWS ", "  WSWS  ", " sSWS   ", " cS     ", "c       "],
        Honey => ["", "  FyyF  ", " yFyFyy ", "yyFyyFyf", "yFyyFyyf", " yyFyff ", "  fyff  ", "    f   "],
        SmokedMushroom => ["", "", "", "  ddd   ", " dDddd  ", " dddDd  ", "   m    ", "   m    "],
        // Slices.
        DriedMushroom => ["", "  ccc   ", " cMMMc  ", "  ccc   ", "   cccc ", "  cMMMMc", "   cccc ", "    c   "],
        DriedGrain => ["", "   t    ", "  tB t  ", "  B tB  ", " t  B t ", " Bt  tB ", "  B  B  ", ""],
        Salt => ["", "", "", "   W    ", "  WpW   ", " WWWpWW ", "WpWWWWpW", " WWpWWW "],
        SaltedMushroom => ["", "", "", "  mWm   ", " WMmmW  ", " mmWMm  ", "   c    ", "  WcW   "],
        Fiber => ["", " G   G  ", "  G G g ", "  gGGg  ", "  MMMM  ", "  gGGg  ", " g G gG ", " G g  G "],
        Grain => ["", "   y    ", "  yM y  ", "  M yM  ", " y  M y ", " My  yM ", "  M  M  ", ""],
        Bark => ["", "  cccc  ", " cccscc ", " cccccM ", " bbcccM ", " cccccM ", "  ccsc  ", ""],
        TorchIcon => ["     cc ", "    cccc", "    ccsc", "    bcc ", "   bB   ", "  bB    ", " bB     ", " b      "],
        LitTorchIcon => {
            ["    fF f", "    FFFf", "   fFFcc", "    bcc ", "   bB   ", "  bB    ", " bB     ", " b      "]
        }
        Flour => ["", "", "", "   cW   ", "  cWWc  ", " cWcWWc ", "cWWWcWWc", ""],
        Dough => ["", "", "  cccc  ", " cWWccc ", "cWcccccw", "cccccccw", " wcccww ", ""],
        Flatbread => ["", "", "  MMMM  ", " McMMmM ", "MMMmMMcM", "mMcMMMMm", " mmmmmm ", ""],
        _ => return None,
    })
}

/// The pictures of items that aren't drawn as anything else, in the same letters.
const ICONS: &[(Item, [&str; 8])] = &[
    // A sheaf of them.
    (Item::Reeds, [" m  m m ", " mM mM  ", "  tMtm  ", "  tott  ", "  EEEE  ", "  totM  ", " tMtto  ", " t ot t "]),
    (Item::Knife, KNIFE),
    (Item::Egg(EggOf::Songbird), ["", "", "", "   WW   ", "  WSWS  ", "  SWSs  ", "   Ss   ", ""]),
    (Item::RoastEgg(EggOf::Songbird), ["", "", "", "   tt   ", "  tHth  ", "  tthh  ", "   hh   ", ""]),
    (Item::Egg(EggOf::Jay), ["", "", "   cc   ", "  cGct  ", "  cctG  ", "  Gctt  ", "   tt   ", ""]),
    (Item::RoastEgg(EggOf::Jay), ["", "", "   tt   ", "  ttth  ", "  tHth  ", "  tthh  ", "   hh   ", ""]),
    (Item::Egg(EggOf::Grouse), ["", "   tt   ", "  tBtt  ", "  tttB  ", " tBttth ", " ttthBh ", "  Bthh  ", ""]),
    (Item::RoastEgg(EggOf::Grouse), ["", "   tt   ", "  tHtt  ", "  tttH  ", " tHttth ", " ttthHh ", "  Hthh  ", ""]),
    (Item::Egg(EggOf::Owl), ["", "", "  WWWc  ", " WWWWWc ", " WWWWcc ", " WWWccc ", "  cccc  ", ""]),
    (Item::RoastEgg(EggOf::Owl), ["", "", "  ttth  ", " tttHth ", " tHtthh ", " ttthhh ", "  hhhh  ", ""]),
    (
        Item::Egg(EggOf::Eagle),
        ["   WW   ", "  WWtc  ", " WWWWWc ", " WtWWtc ", "WWWWWWcc", "WWtWWccc", " WWcctc ", "  cccc  "],
    ),
    (
        Item::RoastEgg(EggOf::Eagle),
        ["   tt   ", "  tttH  ", " ttHtth ", " tttttH ", "tHttttHh", "tttHtthh", " ttthhh ", "  hhhh  "],
    ),
    (Item::Shield, ["BBBBBBBB", "BMMbMMbB", "BMMbMMbB", "BMMBBMbB", "BMMBBMbB", "BMMbMMbB", " BMbMbB ", "  BBBB  "]),
    (
        Item::Block(Block::Antlers),
        ["t t  t t", "ttt  ttt", "tMt  tMt", "ttt  ttt", " tMttMt ", "  MccM  ", "   cc   ", ""],
    ),
    (
        Item::Block(Block::DragonTooth),
        ["     W  ", "    WW  ", "   WW   ", "   WWS  ", "  WWWS  ", "  WWWS  ", "  WWWS  ", "  cccs  "],
    ),
    (
        Item::ToothSpear,
        ["      WW", "     WWW", "    SWW ", "    bS  ", "   bB   ", "  bB    ", " bB     ", " b      "],
    ),
    (Item::Saddle, ["", " h    hh", " HhhhHH ", " HHHHHH ", " hHHHHh ", "  HHHH  ", "  h  h  ", "  bb bb "]),
    (Item::Fat, ["", "   WWW  ", "  WWcWW ", " WcWWWWc", " WWWWcWc", "  cWWWc ", "   ccc  ", ""]),
    (
        Item::WeakPotion,
        ["  bBBb  ", "   WW   ", "   WW   ", "  WWWW  ", " WrrrrW ", " WrRrrW ", " WrrrrW ", "  WWWW  "],
    ),
    (Item::Bone, ["     WW ", "     WWW", "    WWWW", "   Wc W ", " W Wc   ", "WWWc    ", "WWWW    ", " cW     "]),
    (
        Item::Berries(Berry::Blueberry),
        ["", "    G   ", "   Gg   ", "  ii ii ", " iiIiiiI", " iii ii ", "  iIii  ", "   ii   "],
    ),
    // On a sprig.
    (
        Item::Berries(Berry::Lingonberry),
        ["  Q  Q  ", " QqQqqQ ", "  qqqq  ", "  r rR  ", " rRrrrr ", " rr rRr ", "  rr r  ", "  Rr    "],
    ),
    // A few big ones.
    (
        Item::Berries(Berry::Raspberry),
        ["", "  G G   ", "   GG G ", " jJj GG ", "JjjJ jJ ", "jJjjJjjJ", " jJ jJjj", "     jJ "],
    ),
    // Wrinkled.
    (
        Item::DriedBerries(Berry::Blueberry),
        ["", "    b   ", "   b    ", "  11 1  ", " 121 12 ", "  1 121 ", "  21 1  ", "   1    "],
    ),
    (
        Item::DriedBerries(Berry::Lingonberry),
        ["", "    b   ", "   b    ", "  vv v  ", " vVv vV ", "  v vVv ", "  Vv v  ", "   v    "],
    ),
    (
        Item::DriedBerries(Berry::Raspberry),
        ["", "    b   ", "   b    ", "  34 4  ", " 343 34 ", "  4 343 ", "  43 3  ", "   3    "],
    ),
    (Item::Turnip, ["  G  G  ", "  GgGG  ", "   gg   ", " aaaaaa ", " aaaaaa ", " cccccc ", "  cWcc  ", "   cc   "]),
    (Item::RoastTurnip, ["", "   mm   ", "  mMMm  ", " mMttMm ", " MtttMm ", " mMttMm ", "  mMMm  ", "   mm   "]),
    (Item::Cabbage, ["  YYYY  ", " YCCCCY ", "YCCYCCCY", "YCYCCYCY", "YCCCYCCY", "YYCCCCYY", " YYYYYY ", ""]),
    (Item::Sauerkraut, ["", "", "", "   cC   ", "  cCcWc ", " CccCcCc", "cCWccCcc", " cCccCc "]),
    (Item::UnfiredPot, ["", "  9999  ", "   88   ", "  8888  ", " 888889 ", " 888889 ", "  8899  ", ""]),
    (Item::Block(Block::Pot), ["", "  HkkH  ", "   HH   ", "  HHHh  ", " HMHHHh ", " HHHHhh ", "  HHhh  ", ""]),
    (
        Item::Block(Block::PaleLantern),
        ["   ss   ", " SSSSSS ", " S?W??S ", " S????S ", " S?W??S ", " S????S ", " ssssss ", ""],
    ),
    (
        Item::Block(Block::EmberLantern),
        ["   ss   ", " SSSSSS ", " SmMMmS ", " SMWWMS ", " SMWWMS ", " SmMMmS ", " ssssss ", ""],
    ),
    // Without its lid.
    (Item::Block(Block::PotOfWater), ["", " H[[[[H ", " HH[[HH ", "  HHHh  ", " HMHHHh ", " HHHHhh ", "  HHhh  ", ""]),
    // A tangle, the same of every egg.
    (
        Item::Noodles(EggOf::Goose, Noodles::Raw),
        ["", "  (( (  ", " ()()(( ", "()(()()(", "(()()(()", " ()(()( ", "  (()(  ", ""],
    ),
    // Hung up in a bundle.
    (
        Item::Noodles(EggOf::Goose, Noodles::Dried),
        [" )))))) ", " )t)t)t ", " )t)t)t ", " )t)t)t ", " )t)t)t ", " )t)t)t ", " ) ) )  ", ""],
    ),
    // Loose and swollen.
    (
        Item::Noodles(EggOf::Goose, Noodles::Boiled),
        ["", " ((W((  ", "((()(((W", "()((W)((", "W(()((((", "((((()(W", " (W(((( ", ""],
    ),
    (Item::Milk(Vessel::Pot), ["", "  HWWH  ", "   HH   ", "  HHHh  ", " HMHHHh ", " HHHHhh ", "  HHhh  ", ""]),
    (
        Item::Block(Block::Rails),
        [" b    b ", "BMBBBBMB", " b    b ", "BMBBBBMB", " b    b ", "BMBBBBMB", " b    b ", "BMBBBBMB"],
    ),
    (
        Item::Block(Block::CopperRails),
        [" 6    6 ", "B5BBBB5B", " 6    6 ", "B5BBBB5B", " 6    6 ", "B5BBBB5B", " 6    6 ", "B5BBBB5B"],
    ),
    (
        Item::Block(Block::IronRails),
        [" 0    0 ", "BABBBBAB", " 0    0 ", "BABBBBAB", " 0    0 ", "BABBBBAB", " 0    0 ", "BABBBBAB"],
    ),
    (
        Item::Block(Block::SteelRails),
        [" !    ! ", "B@BBBB@B", " !    ! ", "B@BBBB@B", " !    ! ", "B@BBBB@B", " !    ! ", "B@BBBB@B"],
    ),
    (
        Item::Block(Block::WaterWheel),
        ["b MMMM b", " MbBBbM ", "MbBBBBbM", "MBB55BBM", "MBB55BBM", "MbBBBBbM", " MbBBbM ", "b MMMM b"],
    ),
    (
        Item::Block(Block::Windmill),
        ["  bccc  ", "  bWWW  ", "cccbWbbb", "cWcBBWWc", "cWWBBcWc", "bbbWbccc", "  WWWb  ", "  cccb  "],
    ),
    (Item::Block(Block::SmallEngine), ["", "", "    -   ", "    +   ", " -++++- ", " +++-+-B", " 8f8-+- ", " ------ "]),
    (
        Item::Block(Block::MediumEngine),
        ["  -     ", "  +     ", "-++++++-", "-++++--+", "-+++-++-", "-888-+BB", "-8F8--+-", "--------"],
    ),
    (
        Item::Block(Block::LargeEngine),
        [" --     ", " ++     ", "-+-++-+-", "++-++-++", "-+-++-+-", "8888-++-", "8FF8-+BB", "--------"],
    ),
    (
        Item::Block(Block::Ladder),
        [" b    b ", " bBBBBb ", " b    b ", " bBBBBb ", " b    b ", " bBBBBb ", " b    b ", " bBBBBb "],
    ),
    (
        Item::Block(Block::PineLadder),
        [" #    # ", " #$$$$# ", " #    # ", " #$$$$# ", " #    # ", " #$$$$# ", " #    # ", " #$$$$# "],
    ),
    (
        Item::Block(Block::LarchLadder),
        [" %    % ", " %&&&&% ", " %    % ", " %&&&&% ", " %    % ", " %&&&&% ", " %    % ", " %&&&&% "],
    ),
    (
        Item::Block(Block::BirchLadder),
        [" *    * ", " *====* ", " *    * ", " *====* ", " *    * ", " *====* ", " *    * ", " *====* "],
    ),
    (
        Item::Block(Block::DeadLadder),
        [" ~    ~ ", " ~^^^^~ ", " ~    ~ ", " ~^^^^~ ", " ~    ~ ", " ~^^^^~ ", " ~    ~ ", " ~^^^^~ "],
    ),
    (Item::Block(Block::Table), ["", "", "MMMMMMMM", "mmmmmmmm", " b    b ", " b    b ", " b    b ", " b    b "]),
    (
        Item::Block(Block::Shelf),
        ["b      b", "b      b", "MMMMMMMM", "bmmmmmmb", "b      b", "b      b", "MMMMMMMM", "bmmmmmmb"],
    ),
    (Item::BigSled, ["", "       b", "MMMMMM b", "mmmmmm b", "MMMMMMbb", "mmmmmmb ", "b  b  b ", "BBBBBBB "]),
    (Item::Cart, ["", "b      b", "bMMMMMMb", "bmmmmmmb", "bMMMMMMb", "BBBBBBBB", " 56  56 ", " 65  65 "]),
    (Item::EngineCar, ["----    ", "-  - 55 ", "-  - -- ", "MMM-5-- ", "MMM-5---", "BBBBBBBB", "+-+++-+5", " +   +  "]),
    (Item::TrainCar, ["", "b  b  bb", "BMMBMMBB", "bmmbmmbb", "BMMBMMBB", "++++++++", " +-  +- ", " -+  -+ "]),
    (Item::Bucket, ["  6666  ", " 6    6 ", "5kkkkkk6", "57555566", " 755556 ", " 755556 ", "  55566 ", ""]),
    (
        Item::Milk(Vessel::Bucket),
        ["  6666  ", " 6    6 ", "5WWWWWW6", "57555566", " 755556 ", " 755556 ", "  55566 ", ""],
    ),
    (Item::Shears, ["7    7  ", "57   57 ", " 57 57  ", "  5757  ", "   65   ", "  6  6  ", " 6    6 ", "  6666  "]),
    (Item::Wool, ["", "  WWcW  ", " WcWWWc ", "WWWcWWWW", "cWWWWcWW", "WWcWWWWc", " cWWcWc ", "  cccc  "]),
    (Item::WoolHat, ["   WW   ", "   WW   ", "  cccc  ", " cTccTc ", " ccTccT ", " cccccc ", "WWWWWWWW", "WWWWWWWW"]),
    (
        Item::WoolSweater,
        ["  WWWW  ", " cTccTc ", "ccWWWWcc", "cTcTcTcT", "ccWWWWcc", "WWcTcTWW", "  cccc  ", "  WWWW  "],
    ),
    (
        Item::WoolTrousers,
        [" WWWWWW ", " cTcTcT ", " cccccc ", " Tc  cT ", " cT  Tc ", " Tc  cT ", " cc  cc ", " WW  WW "],
    ),
    (Item::FeltBoots, ["", " TT  TT ", " cc  cc ", " cc  cc ", " cc  cc ", " ccc ccc", " TTT TTT", ""]),
    (Item::MinersHelmet, ["", "", "  AAAA  ", " AA??SS ", " AS??Ss ", " SSSSSs ", "SSSSSSss", ""]),
    (Item::Skis, ["  M   M ", " MB  MB ", " MB  MB ", " MB  MB ", " HH  HH ", " MB  MB ", " MB  MB ", " Mb  Mb "]),
    (Item::Charcoal, ["", "    xX  ", "  xXXxx ", " xXxxXx ", " xxXxxxx", "xXxxXXx ", " xxxxx  ", ""]),
    (Item::Cone, ["   BM   ", "  BMbM  ", "  MbMB  ", " BbMBbM ", " MBbMbB ", " bMBbMB ", "  bMbB  ", "   bb   "]),
    (Item::Coal, ["", "  xXX   ", " xXxxXx ", "xXxxxxXx", "xxxxXxxx", " xxXXxxx", "  xxxx  ", ""]),
    (Item::Wax, ["", "", "   ccc  ", "  cFFFt ", " cFFFFt ", " FFFFtt ", " tttttt ", ""]),
    (
        Item::Block(Block::Candle),
        ["", "   x    ", "  cFt   ", "  FFt   ", "  FFt   ", "  cFt   ", "  FFt   ", "  FFt   "],
    ),
    (
        Item::Block(Block::LitCandle),
        ["   F    ", "   f    ", "  cFt   ", "  FFt   ", "  FFt   ", "  cFt   ", "  FFt   ", "  FFt   "],
    ),
    (
        Item::Block(Block::TallowCandle),
        ["", "   x    ", "  WWc   ", "  WWc   ", "  cWc   ", "  WWc   ", "  WWc   ", "  WWc   "],
    ),
    (
        Item::Block(Block::LitTallowCandle),
        ["   F    ", "   f    ", "  WWc   ", "  WWc   ", "  cWc   ", "  WWc   ", "  WWc   ", "  WWc   "],
    ),
    (Item::Cheese, ["", "", "    cc  ", "  ccccc ", " ccccccc", "tttttttt", "tcttttct", "tttttttt"]),
    (Item::Flax, [" H t H t", " tHt tH ", "  tTtt  ", "  BBBB  ", "  tTtt  ", "  tTtt  ", " tT tTt ", " t  t t "]),
    (Item::Linen, ["", "", " TTTTTT ", "TccccccT", "TTTTTTTT", "TccccccT", "TTTTTTTT", ""]),
    (Item::TurnipSeeds, ["", "", "   v    ", "  v  V  ", "    v   ", " V vv v ", " vv  vV ", ""]),
    (Item::CabbageSeeds, ["", "", "   K    ", "  O  K  ", "    o   ", " K oK O ", " oK  Ko ", ""]),
    (Item::FlaxSeeds, ["", "", "   H    ", "  hH H  ", "   hH   ", " H  h H ", " hH Hhh ", ""]),
    (Item::LinenHat, ["", "", "  cccc  ", " cccccc ", " cccccc ", " TTTTTT ", "cccccccc", ""]),
    (
        Item::LinenShirt,
        ["  c  c  ", " ccTTcc ", "cccTcccc", "cTcTccTc", "cTccccTc", "  cccc  ", "  cccc  ", "  TTTT  "],
    ),
    (
        Item::LinenTrousers,
        [" TTTTTT ", " cccccc ", " ccTTcc ", " cc  cc ", " cc  cc ", " cc  cc ", " cc  cc ", " TT  TT "],
    ),
    (Item::LinenShoes, ["", "", "", " TT  TT ", " cc  cc ", " ccc ccc", " TTT TTT", ""]),
];

/// The seeds of pictures that keep the look they've had. One that's new needs none here.
const SEEDS: &str = include_str!("texture-seeds.txt");

/// What the random pattern of a picture comes from: never where it is in a list, so that adding others doesn't change it.
/// It leaves room to add to it.
fn seed_of(name: impl Display) -> u32 {
    static KNOWN: OnceLock<HashMap<&str, u32>> = OnceLock::new();
    let known = KNOWN.get_or_init(|| {
        let seed = |line: &'static str| {
            let (name, seed) = line.rsplit_once(' ').expect("a name and a seed");
            (name, seed.parse().expect("a number"))
        };
        SEEDS.lines().map(seed).collect()
    });
    let name = name.to_string();
    // FNV-1a.
    let hash = || name.bytes().fold(0x811C_9DC5, |h: u32, byte| (h ^ u32::from(byte)).wrapping_mul(0x0100_0193)) >> 1;
    known.get(name.as_str()).copied().unwrap_or_else(hash)
}

/// A color of the small picture of an item, a bit darker or brighter from pixel to pixel: by this much in all.
fn speckled(item: Item, color: [u8; 3], by: f32, x: i32, y: i32) -> [u8; 4] {
    let seed = seed_of(format_args!("Item {item:?}"));
    let speckle = (hash01(seed, x, y) + hash01(seed + 1, x / 2, y / 2)) / 2.0;
    let [r, g, b] = color.map(|c| (f32::from(c) * (1.0 - by / 2.0 + by * speckle)).min(255.0) as u8);
    [r, g, b, 255]
}

fn icon_pixel((item, rows): &(Item, [&str; 8]), x: i32, y: i32) -> [u8; 4] {
    let letter = rows[y as usize / 2].as_bytes().get(x as usize / 2).copied().unwrap_or(b' ');
    sprite_color(letter).map_or([0; 4], |color| speckled(*item, color, 0.16, x, y))
}

/// Meat, whole: r and R are the meat itself, and x and X what's in it. Fresh, only x differs from the rest.
fn whole(meat: Meat) -> [&'static str; 8] {
    match meat {
        Meat::Game(Piece::Tiny) => ["", "", "", "   rr   ", "   Rr   ", "", "", ""],
        Meat::Game(Piece::Small) => ["", "", "   rr   ", "  rRRr  ", "  rxRr  ", "   rrc  ", "", ""],
        Meat::Game(Piece::Medium) => ["", "   rrr  ", "  rRRrr ", " rRxRRr ", " rRRXrr ", "  rrrrc ", "      cc", ""],
        Meat::Game(Piece::Large) => {
            ["  rrrr  ", " rRRRRrr", "rRRxRRRr", "rRxccxRr", "rRRxXRRr", "rrRRRRrr", " rrrrrc ", "      cc"]
        }
        Meat::Fish(Piece::Tiny) => ["", "", "", "  sS s  ", "  WWs   ", "", "", ""],
        Meat::Fish(Piece::Small) => ["", "", "", "  sSs s ", " xSSSs  ", "  WWs s ", "", ""],
        Meat::Fish(Piece::Medium) => ["", "", "  sSs  s", " sSSSssS", "sxSsSSs ", " SWWWSsS", "  WW   s", ""],
        Meat::Fish(Piece::Large) => {
            ["   ss   ", "  sSSs s", " sSSSSss", "sxSSsSSs", "sSSsSSs ", " SWWWSss", " WWWWs s", "   s    "]
        }
    }
}

/// Meat, in strips.
fn strips(meat: Meat) -> [&'static str; 8] {
    match meat {
        Meat::Game(Piece::Tiny) => ["", "", "", "   nN   ", "    n   ", "", "", ""],
        Meat::Game(Piece::Small) => ["", "", "   nN N ", "   nN N ", "  nN nN ", "  nN n  ", "   n    ", ""],
        Meat::Game(Piece::Medium) => {
            ["  nN nN ", "  nN nN ", " nNn nN ", " nN nNn ", " nN nN  ", " nNnnN  ", "  n nN  ", "     n  "]
        }
        Meat::Game(Piece::Large) => {
            ["nN nN nN", "nN nN nN", "nNnnNnnN", "nN nN nN", "nN nNnnN", "nNnnN nN", "nN nN nN", " n  n  n"]
        }
        Meat::Fish(Piece::Tiny) => ["", "", "", "  nN n  ", "   nn   ", "", "", ""],
        Meat::Fish(Piece::Small) => ["", "", "", "  nn  n ", " nNNnN  ", "  nn  n ", "", ""],
        Meat::Fish(Piece::Medium) => ["", "  nn   n", " nNNNnN ", "  nn   n", "  nn   n", " nNNNnN ", "  nn   n", ""],
        Meat::Fish(Piece::Large) => {
            [" nnnn  n", "nNNNNnnN", "nNNNNNN ", " nnnn  n", " nnnn  n", "nNNNNnnN", "nNNNNNN ", " nnnn  n"]
        }
    }
}

/// Where grains of salt are on meat, across and down.
const GRAINS: [(i32, i32); 8] = [(4, 1), (2, 2), (6, 2), (3, 3), (1, 4), (4, 4), (3, 5), (6, 5)];

fn meat_pixel(item: Item, x: i32, y: i32) -> [u8; 4] {
    let Item::Meat(meat, cure) = item else { return [0; 4] };
    sprite_color(meat_letter(meat, cure, x / 2, y / 2)).map_or([0; 4], |color| speckled(item, color, 0.16, x, y))
}

/// What's at a place in the small picture of a meat.
fn meat_letter(meat: Meat, cure: Cure, x: i32, y: i32) -> u8 {
    let rows = if cure == Cure::Dried { strips(meat) } else { whole(meat) };
    let letter = rows[y as usize].as_bytes().get(x as usize).copied().unwrap_or(b' ');
    match (cure, letter) {
        (_, b' ') | (Cure::Dried, _) => letter,
        (Cure::Salted, _) if GRAINS.contains(&(x, y)) => b'W',
        // Fish.
        (Cure::Roast, b's') => b'm',
        (Cure::Roast, b'S') => b'M',
        (Cure::Roast, b'W') => b't',
        (Cure::Smoked, b's') => b'h',
        (Cure::Smoked, b'S') => b'H',
        (Cure::Smoked, b'W') => b't',
        (Cure::Raw | Cure::Salted | Cure::Roast | Cure::Smoked, b'x') if matches!(meat, Meat::Fish(_)) => b'k',
        (Cure::Roast, b'r') => b'm',
        (Cure::Roast, b'R') => b'M',
        (Cure::Roast, b'x' | b'X') => b'b',
        (Cure::Smoked, b'r') => b'd',
        (Cure::Smoked, b'R') => b'D',
        (Cure::Smoked, b'x' | b'X') => b'r',
        (_, b'x') => b'c',
        (_, b'X') => b'R',
        _ => letter,
    }
}

/// A knife of stone, and of metal in its colors.
const KNIFE: [&str; 8] = ["", "     ss ", "    sSS ", "   sSS  ", "   SS   ", "  bB    ", " bB     ", " b      "];

/// The small picture of something of metal, which s, S and A are: dark, normal and bright.
fn metal_sprite(item: Item) -> [&'static str; 8] {
    let stone = |layer| sprite(layer).expect("it's one");
    match item {
        Item::Tool(Tool::Axe, _) => stone(Hatchet),
        Item::Tool(Tool::Pick, _) => stone(Pick),
        Item::Tool(Tool::Shovel, _) => stone(Shovel),
        Item::Tool(Tool::Hoe, _) => stone(Hoe),
        Item::Tool(Tool::Spear, _) => stone(Spear),
        Item::Tool(Tool::Knife, _) => KNIFE,
        Item::Tool(Tool::Sword, _) => {
            ["      AS", "     ASs", "    ASs ", " b ASs  ", " bBSs   ", "  bB    ", " bBbb   ", " b      "]
        }
        // Its long point droops, and its shaft ends in a spike.
        Item::Tool(Tool::ClimbingPick, _) => {
            ["  AASS  ", " AS  Ss ", "AS   bSs", "S   bB s", "   bB   ", "  bB    ", " bB     ", "s       "]
        }
        Item::Tool(Tool::Scythe, _) => {
            [" AAAAS  ", "AS  sSSb", "S     bB", "     bB ", "    bB  ", "  bbB   ", "  bB    ", " bB     "]
        }
        Item::Armor(_) => {
            ["SS    SS", "ASS  SSs", "AASSSSSs", " ASASSs ", " ASASSs ", " ssssss ", " ASSSSs ", "  ssss  "]
        }
        Item::RimmedShield(_) => {
            ["AAAAAAAS", "AMMbMMbS", "AMMbMMbS", "SMMASMbS", "SMMSsMbs", "SMMbMMbs", " SMbMbs ", "  SSss  "]
        }
        Item::Ingot(_) => ["", "", "   AAAA ", "  AAAAAs", " AAAAAss", " SSSSSss", " SSSSSs ", ""],
        _ => ["", "", "   AS   ", "  ASSS  ", " SSSASs ", " SsSSSs ", "  sSss  ", ""],
    }
}

/// Dark, normal and bright.
fn metal_colors(metal: Metal) -> [[u8; 3]; 3] {
    match metal {
        Metal::Copper => [[146, 74, 44], [200, 112, 68], [238, 162, 114]],
        // Warmer than stone.
        Metal::Iron => [[112, 98, 90], [170, 156, 146], [214, 202, 192]],
        Metal::Steel => [[74, 92, 118], [122, 146, 178], [184, 206, 232]],
        Metal::Titanium => [[158, 158, 164], [212, 212, 216], [250, 250, 252]],
        Metal::Mystery => [[72, 34, 124], [128, 66, 200], [202, 156, 255]],
    }
}

fn metal_pixel(item: Item, x: i32, y: i32) -> [u8; 4] {
    let (Item::Tool(_, metal)
    | Item::Armor(metal)
    | Item::RimmedShield(metal)
    | Item::Nugget(metal)
    | Item::Ingot(metal)) = item
    else {
        return [0; 4];
    };
    let letter = metal_sprite(item)[y as usize / 2].as_bytes().get(x as usize / 2).copied().unwrap_or(b' ');
    let [dark, normal, bright] = metal_colors(metal);
    let color = match letter {
        b's' => Some(dark),
        b'S' => Some(normal),
        b'A' => Some(bright),
        _ => sprite_color(letter),
    };
    color.map_or([0; 4], |color| speckled(item, color, 0.12, x, y))
}

/// Smooth noise, -1 to 1, with blotches this many pixels across, which repeats after `RUN` blocks.
fn blotches(seed: u32, x: i32, y: i32, across: i32) -> f32 {
    let around = RUN * SIZE as i32 / across;
    let corner = |dx, dy| hash01(seed, (x / across + dx) % around, (y / across + dy) % around);
    let along = |n: i32| smoothstep(0.0, 1.0, (n % across) as f32 / across as f32);
    let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let row = |dy| mix(corner(0, dy), corner(1, dy), along(x));
    2.0 * mix(row(0), row(1), along(y)) - 1.0
}

/// Lumps of ore, lit from above and the left: `h` is bright, `m` is in between, `d` is dark.
const LUMPS: [&[&str]; 9] = [
    &["  hhm ", "hhmmmm", "hmmmmd", "mmmmdd", " ddd  "],
    &["   hhm", "  hmmm", "hhmmmd", "hmmmd ", "mmmd  ", " d    "],
    &["hhhmm   ", "mmmmmmm ", " mmmmmmd", "   mddd "],
    &["  hh ", "hhmmm", "mmmmd", " mmd ", "  d  "],
    &["hhm  ", "mmmmm", " mmdd"],
    &[" hm", "hmm", "mmd", "d  "],
    &["hmm ", " mmd"],
    &["hm", "md"],
    &["mm ", " md"],
];
/// From which of those each picture takes one at a time: first a big one, then smaller ones where there's room.
const LUMPS_SHOWN: [Range<usize>; 4] = [0..3, 3..6, 5..9, 7..9];

/// The lumps in a block of ore, and where their upper left corners are. They're whole: none gets to the edge of the block,
/// nor touches another.
fn lumps(seed: u32) -> Vec<(usize, i32, i32)> {
    let size = |lump: usize| (LUMPS[lump][0].len() as i32, LUMPS[lump].len() as i32);
    let mut placed: Vec<(usize, i32, i32)> = Vec::new();
    for (i, kinds) in (0..).zip(LUMPS_SHOWN) {
        let random = |salt: i32, n: i32| (hash01(seed, i, salt) * n as f32) as i32;
        let lump = kinds.start + random(0, kinds.len() as i32) as usize;
        let (wide, high) = size(lump);
        let is_free = |&(x, y): &(i32, i32)| {
            placed.iter().all(|&(other, left, top)| {
                let (w, h) = size(other);
                x > left + w || left > x + wide || y > top + h || top > y + high
            })
        };
        let last = SIZE as i32 - 1;
        let spots = (0..20).map(|t| (1 + random(2 * t + 1, last - wide), 1 + random(2 * t + 2, last - high)));
        placed.extend(spots.into_iter().find(is_free).map(|(x, y)| (lump, x, y)));
    }
    placed
}

/// Which of the lumps of a block of ore is at a pixel, and how it's lit there, as in `LUMPS`.
fn lump_at(seed: u32, x: i32, y: i32) -> Option<(usize, u8)> {
    lumps(seed).into_iter().enumerate().find_map(|(i, (lump, left, top))| {
        let row = LUMPS[lump].get(usize::try_from(y - top).ok()?)?;
        let letter = *row.as_bytes().get(usize::try_from(x - left).ok()?)?;
        (letter != b' ').then_some((i, letter))
    })
}

/// What lumps of an ore look like where they're bright, in between and dark. Some are of the second kind. They're dull, as
/// ore is a part of the rock.
fn ore_colors(ore: Layer) -> [[[u8; 3]; 3]; 2] {
    match ore {
        // Some of it has turned green.
        CopperOre => {
            [[[164, 130, 108], [144, 108, 86], [108, 86, 72]], [[124, 138, 122], [106, 124, 110], [84, 96, 86]]]
        }
        // Rusty, and dark where it hasn't rusted.
        IronOre => [[[134, 94, 76], [112, 74, 60], [82, 60, 54]], [[100, 90, 88], [82, 72, 71], [66, 59, 60]]],
        TitaniumOre => [[[240, 240, 246], [196, 196, 206], [92, 92, 104]]; 2],
        _ => [[[200, 150, 250], [146, 86, 220], [72, 34, 124]]; 2],
    }
}

fn sprite_color(letter: u8) -> Option<[u8; 3]> {
    Some(match letter {
        b'f' => [240, 120, 30],
        b'F' => [255, 214, 100],
        b'b' => [92, 68, 46],
        b'B' => [122, 92, 62],
        b'e' => [66, 46, 34],
        b'E' => [100, 70, 50],
        b'w' => [186, 172, 148],
        b's' => [112, 114, 118],
        b'S' => [146, 148, 150],
        b'g' => [62, 92, 48],
        b'G' => [86, 116, 60],
        b'l' => [44, 66, 42],
        b'L' => [60, 84, 48],
        b'r' => [176, 34, 44],
        b'R' => [226, 90, 90],
        b'm' => [124, 84, 56],
        b'M' => [148, 106, 74],
        b'c' => [226, 214, 190],
        b'd' => [66, 34, 26],
        b'D' => [98, 50, 34],
        b'n' => [92, 36, 28],
        b'N' => [122, 56, 40],
        b'h' => [138, 78, 38],
        b'H' => [170, 102, 52],
        b't' => [204, 168, 104],
        b'v' => [70, 22, 40],
        b'V' => [112, 44, 62],
        b'W' => [240, 236, 232],
        b'p' => [224, 184, 168],
        // Charcoal.
        b'x' => [34, 32, 33],
        b'X' => [66, 62, 62],
        b'k' => [54, 46, 34],
        b'K' => [78, 70, 44],
        b'o' => [112, 128, 84],
        b'O' => [172, 184, 156],
        b'y' => [255, 190, 50],
        // Blueberries and raspberries, fresh and dried.
        b'i' => [54, 66, 136],
        b'I' => [104, 122, 190],
        b'j' => [204, 46, 92],
        b'J' => [240, 112, 142],
        b'1' => [36, 36, 66],
        b'2' => [68, 68, 108],
        b'3' => [112, 28, 54],
        b'4' => [152, 62, 86],
        // Copper.
        b'5' => [200, 112, 68],
        b'6' => [146, 74, 44],
        b'7' => [238, 162, 114],
        // Iron and steel.
        b'0' => [112, 98, 90],
        b'A' => [170, 156, 146],
        b'!' => [74, 92, 118],
        b'@' => [122, 146, 178],
        // Wet clay.
        b'8' => [142, 98, 80],
        b'9' => [110, 74, 60],
        // Pale light.
        b'?' => [186, 216, 250],
        // Steel.
        b'+' => [122, 146, 178],
        b'-' => [74, 92, 118],
        // Turnips, the leaves of cabbage, and linen.
        b'a' => [158, 74, 138],
        b'Y' => [122, 162, 92],
        b'C' => [174, 204, 136],
        b'T' => [196, 184, 154],
        // The needles and leaves of saplings.
        b'q' => [40, 66, 46],
        b'Q' => [56, 88, 58],
        b'u' => [98, 124, 60],
        b'U' => [124, 148, 76],
        b'P' => [78, 108, 72],
        b'z' => [112, 136, 70],
        b'Z' => [134, 156, 84],
        // Pine, larch, birch and weathered wood.
        b'#' => [150, 106, 56],
        b'$' => [190, 142, 80],
        b'%' => [96, 54, 38],
        b'&' => [134, 80, 56],
        b'*' => [170, 144, 104],
        b'=' => [212, 188, 144],
        b'~' => [88, 84, 78],
        b'^' => [128, 124, 116],
        // Noodles, and water in a pot.
        b'(' => [246, 220, 142],
        b')' => [214, 176, 94],
        b'[' => [66, 104, 140],
        _ => return None,
    })
}

/// The overall color of a block's face.
pub fn average(block: Block, up: i32) -> [u8; 3] {
    // It takes a while to work out, and it's asked for every bit of land that's drawn.
    static KNOWN: [OnceLock<[u8; 3]>; LAYERS.len()] = [const { OnceLock::new() }; LAYERS.len()];
    let index = layer(block, up) as usize;
    *KNOWN[index].get_or_init(|| {
        let layer = LAYERS[index];
        let pixels: Vec<_> = (0..SIZE * SIZE).map(|i| pixel(layer, (i % SIZE) as i32, (i / SIZE) as i32)).collect();
        let visible: Vec<_> = pixels.iter().filter(|p| p[3] > 0).collect();
        std::array::from_fn(|c| (visible.iter().map(|p| p[c] as usize).sum::<usize>() / visible.len()) as u8)
    })
}

type Image = Vec<[u8; 4]>;

/// Every layer, each with its mip levels from largest to smallest.
pub fn paint() -> Vec<Vec<Image>> {
    let size = SIZE as i32;
    let running =
        RUNNING.into_iter().flat_map(|layer| (1..RUN * RUN).map(move |i| (layer, i % RUN * size, i / RUN * size)));
    let image = |pixel: &dyn Fn(i32, i32) -> [u8; 4]| (0..size * size).map(|i| pixel(i % size, i / size)).collect();
    let layers = LAYERS.iter().map(|&layer| (layer, 0, 0)).chain(running).map(|(layer, left, top)| {
        let thin = tall_grass(layer).is_some() || matches!(layer, LarchTwigs | Glass | Web);
        mips(image(&|x, y| pixel(layer, left + x, top + y)), thin)
    });
    let meats = Item::meats().map(|meat| mips(image(&|x, y| meat_pixel(meat, x, y)), false));
    let metals = Item::metals().map(|item| mips(image(&|x, y| metal_pixel(item, x, y)), false));
    let icons = ICONS.iter().map(|icon| mips(image(&|x, y| icon_pixel(icon, x, y)), false));
    layers.chain(meats).chain(metals).chain(icons).collect()
}

/// An image, and smaller and smaller ones of it.
fn mips(image: Image, thin: bool) -> Vec<Image> {
    let mut mips = vec![image];
    while mips.last().unwrap().len() > 1 {
        mips.push(halve(mips.last().unwrap(), thin));
    }
    mips
}

/// Grass that closed up with distance would be a wall, so `thin` things stay as thin as they are.
fn halve(image: &Image, thin: bool) -> Image {
    let size = image.len().isqrt();
    (0..size / 2 * (size / 2))
        .map(|i| {
            let (x, y) = (i % (size / 2) * 2, i / (size / 2) * 2);
            let from = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(dx, dy)| image[(y + dy) * size + x + dx]);
            // Holes in leaves close up with distance instead of dissolving the tree.
            let mut out = [0; 4];
            out[3] = from.iter().map(|p| p[3]).max().unwrap();
            if thin && from.iter().filter(|p| p[3] > 0).count() < 2 {
                out[3] = 0;
            }
            let visible: Vec<_> = from.iter().filter(|p| p[3] > 0).collect();
            for c in 0..3 {
                let sum: usize = visible.iter().map(|p| p[c] as usize).sum();
                out[c] = (sum / visible.len().max(1)) as u8;
            }
            out
        })
        .collect()
}

/// Whether a thread of a web is at a pixel: from the middle out, and around that, sagging in between.
fn is_thread(x: i32, y: i32) -> bool {
    const SPOKES: f32 = 8.0;
    let (dx, dy) = (x as f32 - 7.5, y as f32 - 7.5);
    let (far, angle) = (dx.hypot(dy), dy.atan2(dx) / std::f32::consts::TAU * SPOKES);
    // How far it is from the nearest spoke, along the way around.
    let off = (angle - angle.round()).abs();
    let on_spoke = off * std::f32::consts::TAU / SPOKES * far < 0.5;
    let ring = (far + 3.0 * (0.25 - off * off) - 0.75) % 3.2;
    on_spoke || ring < 0.8
}

/// How far along breaking a block is when a pixel cracks, if it does. Cracks spread from the middle, and fork.
fn cracks_when(x: i32, y: i32) -> Option<f32> {
    const MAIN: i32 = 5;
    /// Steps of half a pixel.
    const LENGTH: i32 = 24;
    let mut first: Option<f32> = None;
    let mut spread = |crack: i32, mut at: (f32, f32), mut angle: f32, start: i32| {
        let mut path = Vec::new();
        for step in start..LENGTH {
            if (at.0.floor() as i32, at.1.floor() as i32) == (x, y) {
                let when = 0.9 * (step + 1) as f32 / LENGTH as f32;
                first = Some(first.map_or(when, |f| f.min(when)));
            }
            path.push((at, angle));
            // Zigzags, a few steps at a time.
            let bend = if step % 4 == 3 { (hash01(91, crack, step) - 0.5) * 1.8 } else { 0.0 };
            angle += bend;
            at = (at.0 + angle.cos() * 0.5, at.1 + angle.sin() * 0.5);
        }
        path
    };
    for i in 0..MAIN {
        let angle = (i as f32 + 0.7 * hash01(90, i, 0)) / MAIN as f32 * std::f32::consts::TAU;
        let path = spread(i, (7.8, 7.8), angle, 0);
        for (fork, step) in [(1, 8), (2, 14)] {
            let (at, angle) = path[step as usize];
            let side = if (i + fork) % 2 == 0 { 1.0 } else { -1.0 };
            spread(i + fork * MAIN, at, angle + side, step);
        }
    }
    first
}

/// For grass, barley, sedge, flax and reeds: the stage of growth that a picture is of, and how far up the grass its bottom is, in pixels.
fn tall_grass(layer: Layer) -> Option<(usize, i32)> {
    Some(match layer {
        TallGrass1 => (0, 0),
        TallGrass2 => (1, 0),
        TallGrass3 | SnowyGrass3 => (2, 0),
        TallGrass4 | SnowyGrass4 => (3, 0),
        TallGrassTop4 => (3, 16),
        TallGrass5 | SnowyGrass5 => (4, 0),
        TallGrassTop5 => (4, 16),
        Barley1 => (5, 0),
        Barley2 => (6, 0),
        Barley3 => (7, 0),
        RipeBarley => (8, 0),
        FrozenBarley => (9, 0),
        Sedge => (10, 0),
        Flax1 => (11, 0),
        Flax2 => (12, 0),
        RipeFlax => (13, 0),
        FrozenFlax => (14, 0),
        Reeds => (15, 0),
        ReedsTop => (15, 16),
        _ => return None,
    })
}

/// How far up a blade of snowy grass the snow starts, and what color it is.
const SNOWY_FROM: f32 = 0.82;
const SNOW_ON_BLADES: [u8; 3] = [222, 229, 240];

/// Blades of grass, from 5 up of barley, at 10 of sedge, from 11 up of flax, or at 15 of reeds, at a stage of growth, from the roots up. If it's `snowy`,
/// snow lies on their tips.
fn blades(stage: usize, x: i32, up: i32, snowy: bool) -> Option<[u8; 3]> {
    // How tall, how many, and the colors of roots and tips.
    let (tall, count, roots, tips) = [
        (5.0, 5, [64, 84, 46], [108, 132, 72]),
        (10.0, 8, [60, 80, 44], [102, 124, 68]),
        (16.0, 9, [56, 74, 42], [100, 118, 66]),
        (24.0, 9, [58, 74, 42], [114, 122, 72]),
        (32.0, 9, [66, 74, 44], [140, 130, 84]),
        (5.0, 6, [70, 120, 40], [120, 190, 70]),
        (9.0, 7, [64, 112, 38], [112, 178, 64]),
        (14.0, 8, [70, 112, 40], [132, 178, 70]),
        (16.0, 8, [150, 124, 56], [214, 178, 88]),
        (15.0, 7, [104, 94, 74], [158, 160, 150]),
        (12.0, 10, [74, 66, 42], [116, 96, 60]),
        (5.0, 8, [78, 118, 70], [126, 172, 110]),
        (10.0, 9, [72, 110, 66], [120, 162, 106]),
        (16.0, 10, [138, 122, 62], [204, 182, 112]),
        (15.0, 8, [98, 92, 76], [150, 148, 136]),
        (31.0, 6, [70, 94, 48], [134, 138, 76]),
    ][stage];
    // The shortest with seeds, how far up those are, and their color.
    let seeds = match stage {
        4 => Some((25.0, 0.78, [158.0, 132.0, 86.0])),
        8 => Some((0.0, 0.6, [226.0, 182.0, 84.0])),
        13 => Some((0.0, 0.85, [152.0, 104.0, 56.0])),
        15 => Some((25.0, 0.82, [136.0, 108.0, 78.0])),
        _ => None,
    };
    let blade = |i: i32| {
        let random = |salt: u32| hash01(0x6A55 + salt, i, stage as i32);
        // Reeds and frozen crops stand stiff, so that what's above snow doesn't look like it floats.
        let stiff = matches!(stage, 9 | 14 | 15);
        let shortest = if stiff { 0.75 } else { 0.5 };
        let height = tall * if i == 0 { 1.0 } else { shortest + (1.0 - shortest) * random(0) };
        let along = (up as f32 + 0.5) / height;
        if along > 1.0 {
            return None;
        }
        let root = (i as f32 + 0.2 + 0.6 * random(1)) / count as f32 * 12.0 + 2.0;
        let lean = (random(2) - 0.5) * if stiff { 2.0 } else { 4.0 + tall * 0.2 };
        // Wide enough to meet the row below.
        let middle = |up: i32| root + lean * ((up as f32 + 0.5) / height).powi(2);
        let (here, below) = (middle(up), middle((up - 1).max(0)));
        let head = seeds.filter(|s| height > s.0 && along > s.1);
        let is_head = head.is_some();
        // Thicker at the bottom, and at the seeds.
        let width = if is_head || along < 0.25 { 2.0 } else { 1.0 };
        let (left, right) = (here.min(below) - width / 2.0, here.max(below) + width / 2.0);
        if !(left..right).contains(&(x as f32 + 0.5)) {
            return None;
        }
        if snowy && along > SNOWY_FROM {
            return Some((true, SNOW_ON_BLADES));
        }
        let color = std::array::from_fn(|c| roots[c] as f32 + (tips[c] as f32 - roots[c] as f32) * up as f32 / tall);
        let shade = if is_head { 0.75 + 0.4 * hash01(0x5EED, x, up) } else { 0.85 + 0.3 * random(3) };
        let color: [f32; 3] = head.map_or(color, |h| h.2);
        Some((false, color.map(|c| (c * shade).min(255.0) as u8)))
    };
    // White in front of a blade would look like a gap in it, with snow all around, so tips come last.
    let covering = (0..count).rev().filter_map(blade);
    covering.min_by_key(|&(is_tip, _)| is_tip).map(|(_, color)| color)
}

/// What's at a pixel of a flower, from the roots up: its stems and blossoms, among short grass.
fn flower(layer: Layer, x: i32, up: i32) -> Option<Option<[u8; 3]>> {
    // Where each stem is, and how high. The colors are muted, as brighter ones stand out from all the land around them.
    let (stems, petals, middle): (&[(i32, i32)], [u8; 3], [u8; 3]) = match layer {
        Fireweed => (&[(4, 15), (8, 13), (12, 14)], [146, 84, 122], [168, 108, 142]),
        Buttercup => (&[(2, 10), (6, 14), (10, 11), (13, 14)], [198, 174, 82], [164, 130, 56]),
        Harebell => (&[(2, 12), (6, 9), (9, 14), (13, 11)], [108, 112, 164], [136, 140, 184]),
        Flax3 => (&[(2, 12), (5, 15), (8, 13), (11, 15), (14, 12)], [114, 146, 178], [188, 188, 152]),
        _ => return None,
    };
    let blossom = stems.iter().find_map(|&(stem, high)| {
        let (dx, down) = (x - stem, high - up);
        match layer {
            // A loose spike of them, narrower at the top, with gaps between it and the next.
            Fireweed if (0..8).contains(&down) && (dx == 0 || (dx.abs() == 1 && down > 1 && (down + dx) % 3 != 0)) => {
                Some(if hash01(0xF1E, x, up) < 0.6 { petals } else { middle })
            }
            Fireweed => None,
            _ if dx == 0 && down == 1 => Some(middle),
            // Bells are open below.
            Harebell if (dx == 0 && (0..3).contains(&down)) || (dx.abs() == 1 && (1..4).contains(&down)) => {
                Some(petals)
            }
            Buttercup | Flax3 if dx.abs() + (down - 1).abs() <= 1 => Some(petals),
            _ => None,
        }
    });
    let is_stem = stems.iter().any(|&(stem, high)| x == stem && up < high);
    let stem = || is_stem.then_some([84, 112, 56]);
    let among = if layer == Flax3 { 12 } else { 1 };
    Some(blossom.or_else(stem).or_else(|| blades(among, x, up, false)))
}

/// Rounded tufts, so many across so many blocks: how far it is from the middle of one, 0 to 1 in the gaps, and a
/// random number for it. Seamless from block to block.
fn tufts(seed: u32, x: i32, y: i32, across: i32, blocks: i32) -> (f32, f32) {
    let size = (SIZE as i32 * blocks) as f32 / across as f32;
    let (cell_x, cell_y) = ((x as f32 / size) as i32, (y as f32 / size) as i32);
    let mut nearest = (f32::MAX, 0.0);
    for (cx, cy) in (-1..=1).flat_map(|dx| (-1..=1).map(move |dy| (cell_x + dx, cell_y + dy))) {
        let random = |salt| hash01(seed + salt, cx.rem_euclid(across), cy.rem_euclid(across));
        let middle = |c: i32, r: f32| (c as f32 + r) * size;
        let (dx, dy) = (x as f32 + 0.5 - middle(cx, random(11)), y as f32 + 0.5 - middle(cy, random(12)));
        let distance = dx.hypot(dy) / (0.8 * size);
        if distance < nearest.0 {
            nearest = (distance, random(13));
        }
    }
    (nearest.0.min(1.0), nearest.1)
}

/// How the boards of a kind of wood look.
struct Boards {
    /// Whether they go up and down, rather than across.
    upright: bool,
    /// Where the boards of each block start, from its top, and where the last one ends.
    tops: [&'static [i32]; RUN as usize],
    /// How long they are at least, and how much longer at most, in pixels.
    length: (i32, f32),
    /// Each is somewhere in between these.
    colors: [[f32; 3]; 2],
    /// How much lighter some are than others.
    uneven: f32,
    /// How dark the darkest streaks of the grain are, how many there are, and how much the rest differ.
    streaks: (f32, f32, f32),
    /// How many have a knot, and how big those are.
    knotty: f32,
    knot: i32,
    /// How dark the gaps between them are, and how much lighter in some places than in others.
    gap: (f32, f32),
    /// How light the edge is that catches the light.
    edge: f32,
    /// How much of them is split along the grain.
    split: f32,
}

/// Rough-sawn, of all widths.
const SPRUCE: Boards = Boards {
    upright: false,
    tops: [&[0, 5, 11, 16], &[0, 6, 10, 16], &[0, 4, 11, 16], &[0, 6, 11, 16]],
    length: (22, 20.0),
    colors: [[172.0, 128.0, 80.0], [148.0, 122.0, 90.0]],
    uneven: 0.2,
    streaks: (0.9, 0.2, 0.1),
    knotty: 0.6,
    knot: 1,
    gap: (0.6, 0.26),
    edge: 1.0,
    split: 0.0,
};

/// Honey-colored panels that stand upright, with big knots.
const PINE: Boards = Boards {
    upright: true,
    tops: [&[0, 5, 11, 16], &[0, 6, 11, 16], &[0, 5, 10, 16], &[0, 6, 10, 16]],
    // One to a row, so that few end in sight.
    length: (64, 0.0),
    colors: [[208.0, 162.0, 94.0], [190.0, 138.0, 76.0]],
    uneven: 0.12,
    streaks: (0.84, 0.25, 0.12),
    knotty: 0.9,
    knot: 2,
    gap: (0.6, 0.1),
    edge: 1.06,
    split: 0.0,
};

/// Narrow red strips that overlap.
const LARCH: Boards = Boards {
    upright: false,
    tops: [&[0, 4, 8, 12, 16]; RUN as usize],
    length: (26, 12.0),
    colors: [[158.0, 98.0, 68.0], [128.0, 76.0, 55.0]],
    uneven: 0.16,
    streaks: (0.9, 0.15, 0.08),
    knotty: 0.15,
    knot: 1,
    gap: (0.52, 0.08),
    edge: 1.16,
    split: 0.0,
};

/// Wide, pale and smooth.
const BIRCH: Boards = Boards {
    upright: false,
    tops: [&[0, 9, 16], &[0, 16], &[0, 7, 16], &[0, 10, 16]],
    length: (38, 12.0),
    colors: [[222.0, 202.0, 160.0], [208.0, 182.0, 136.0]],
    uneven: 0.08,
    streaks: (0.91, 0.18, 0.07),
    knotty: 0.12,
    knot: 1,
    gap: (0.76, 0.1),
    edge: 1.03,
    split: 0.0,
};

/// Gray from years in the weather, and split.
const DEAD: Boards = Boards {
    upright: false,
    tops: [&[0, 7, 11, 16], &[0, 5, 9, 16], &[0, 6, 12, 16], &[0, 4, 9, 16]],
    length: (14, 34.0),
    colors: [[152.0, 150.0, 144.0], [122.0, 114.0, 104.0]],
    uneven: 0.2,
    streaks: (0.86, 0.25, 0.12),
    knotty: 0.3,
    knot: 1,
    gap: (0.36, 0.4),
    edge: 1.0,
    split: 0.07,
};

/// One board of it, planed smooth to be written on: with no gaps or knots, and hardly any grain.
fn planed(wood: &Boards, seed: u32, x: i32, y: i32) -> [u8; 3] {
    let light = 1.04 + 0.1 * (hash01(seed, x / 6, y) - 0.5);
    std::array::from_fn(|c| ((wood.colors[0][c] + wood.colors[1][c]) / 2.0 * light).min(255.0) as u8)
}

/// Boards over `RUN` blocks each way. Each block is whole boards high, or wide if they're upright.
fn boards(wood: &Boards, seed: u32, x: i32, y: i32) -> [u8; 3] {
    const ACROSS: i32 = RUN * SIZE as i32;
    let (x, y) = if wood.upright { (y, x) } else { (x, y) };
    let (block, y_in_block) = (y / SIZE as i32, y % SIZE as i32);
    let tops = wood.tops[block as usize];
    let i = tops.iter().rposition(|&top| top <= y_in_block).unwrap_or(0);
    let row = wood.tops[..block as usize].iter().map(|tops| tops.len() as i32 - 1).sum::<i32>() + i as i32;
    let (down, high) = (y_in_block - tops[i], tops[i + 1] - tops[i]);

    // Two boards to a row, the second of which goes on at the other side.
    let random = |salt: u32, n: i32| hash01(seed + salt, row, n);
    let first = (random(3, 0) * ACROSS as f32) as i32;
    let length = wood.length.0 + (random(3, 1) * wood.length.1) as i32;
    let from_first = (x - first).rem_euclid(ACROSS);
    let (board, along) = if from_first < length { (0, from_first) } else { (1, from_first - length) };

    let mix = random(4, board);
    let color: [f32; 3] = std::array::from_fn(|c| wood.colors[0][c] * (1.0 - mix) + wood.colors[1][c] * mix);
    let mut light = 0.99 - wood.uneven / 2.0 + wood.uneven * random(5, board) + 0.05 * (hash01(seed + 6, x, y) - 0.5);

    // Grain in streaks, which bends around a knot.
    let (knot_x, knot_y) = (5 + (random(7, board) * 12.0) as i32, 1 + (random(8, board) * (high - 3) as f32) as i32);
    let (dx, dy) = (along - knot_x, down - knot_y);
    let knotty = random(9, board) < wood.knotty;
    let bend = if knotty && dx.abs() <= 2 && dy != 0 { dy.signum() } else { 0 };
    let line = y + bend;
    let streak = hash01(seed + 10, line, (along + (hash01(seed + 11, line, 0) * 9.0) as i32) / 9 + board * 16);
    let (darkest, many, differ) = wood.streaks;
    light *= if streak < many { darkest } else { 1.04 - differ + differ * streak };
    if knotty && (0..wood.knot).contains(&dy) && (0..2).contains(&dx) {
        light *= if dx == 0 { 0.58 } else { 0.7 };
    }
    if down < high - 1 && hash01(seed + 14, line, (along + row * 5) / 7 + board * 16) < wood.split {
        light *= 0.55;
    }

    // Edges are chipped, and gaps are wider in some places than others.
    let chip = hash01(seed + 12, row, x / 3);
    if along == 0 {
        light *= wood.gap.0;
    } else if down == high - 1 {
        light *= wood.gap.0 + wood.gap.1 * chip;
    } else if down == 0 {
        light *= if hash01(seed + 13, row, x / 2) < 0.06 { 0.8 } else { wood.edge };
    }
    color.map(|c| (c * light).min(255.0) as u8)
}

/// Shingles over `RUN` blocks each way: in rows that overlap, with grain that runs down them and ends that aren't even.
fn shingles(wood: &Boards, seed: u32, x: i32, y: i32) -> [u8; 3] {
    /// How much of each shows, which is as high as a step of stairs, and how wide they are on average, in pixels.
    const HIGH: i32 = 8;
    const WIDE: i32 = 4;
    const ACROSS: i32 = RUN * SIZE as i32 / WIDE;
    let (row, down) = (y / HIGH, y % HIGH);
    let random = |salt: u32, n: i32| hash01(seed + salt, row, n.rem_euclid(ACROSS));
    // Every other row is moved, so that gaps aren't over each other.
    let x = x + row % 2 * (WIDE / 2);
    let start = |n: i32| n * WIDE + (random(3, n) * 3.0) as i32 - 1;
    let n = (x / WIDE - 1..=x / WIDE + 1).rev().find(|&n| start(n) <= x).unwrap_or(x / WIDE - 1);

    let mix = random(4, n);
    let color: [f32; 3] = std::array::from_fn(|c| wood.colors[0][c] * (1.0 - mix) + wood.colors[1][c] * mix);
    let mut light = 0.72 + 0.2 * random(5, n);
    let along = x.rem_euclid(ACROSS * WIDE);
    light *= 0.88 + 0.2 * hash01(seed + 6, row, along) + 0.06 * hash01(seed + 7, along, y);
    // Some are shorter than others, so that the ones below show under them.
    let end = HIGH - 1 - i32::from(random(8, n) < 0.4);
    if down > end || down == 0 {
        light *= 0.6;
    } else if x == start(n) {
        light *= 0.66;
    } else {
        // They're darker where the row above keeps them in its shadow, and their thick ends catch the light.
        light *= 0.88 + 0.22 * down as f32 / HIGH as f32;
    }
    color.map(|c| (c * light).min(255.0) as u8)
}

/// Thatch over `RUN` blocks each way: stalks that run down it, in layers with ragged ends.
fn thatch(seed: u32, x: i32, y: i32) -> [u8; 3] {
    /// How high a layer is, which is as high as a step of stairs, in pixels.
    const HIGH: i32 = 8;
    const LAYERS: i32 = RUN * SIZE as i32 / HIGH;
    // Ends are in tufts, some of which hang over the layer below.
    let hangs = |row: i32| (hash01(seed + 3, row, x / 2) * 1.6 + hash01(seed + 4, row, x) * 1.6) as i32;
    let above = (y / HIGH + LAYERS - 1) % LAYERS;
    let over = y % HIGH - hangs(above);
    let (row, down) = if over < 0 { (above, HIGH + y % HIGH) } else { (y / HIGH, y % HIGH) };
    let stalk = hash01(seed + 5, row, x);
    let color: [f32; 3] =
        std::array::from_fn(|c| [158.0, 132.0, 82.0][c] * (1.0 - stalk) + [204.0, 178.0, 118.0][c] * stalk);
    // Stalks end and others begin along it.
    let mut light = 0.84 + 0.22 * hash01(seed + 6, x, (y + (stalk * 5.0) as i32) / 4);
    light *= match over {
        // In the shadow of the ends above.
        0 => 0.7,
        1 => 0.85,
        _ => 0.92 + 0.1 * down as f32 / HIGH as f32,
    };
    color.map(|c| (c * light).min(255.0) as u8)
}

/// Stone bricks over `RUN` blocks each way, lying as whole ones do. Most have a thin crack from a joint into them or
/// through them, some have lost a corner, and a few are whole.
fn cracked_bricks(seed: u32, x: i32, y: i32) -> [u8; 3] {
    const LAST: i32 = 6;
    let size = SIZE as i32;
    let [r, g, b, _] = pixel(StoneBricks, x % size, y % size);
    let shade = |light: f32| [r, g, b].map(|c| (f32::from(c) * light).min(255.0) as u8);
    // As in `StoneBricks`: which of them it is, and where in that.
    let (row, down) = (y / 8, y % 8);
    let along = (x + row % 2 * 5) % (RUN * size);
    let (nth, across, width) = match along % size {
        at @ 0..9 => (along / size * 2, at, 8),
        at => (along / size * 2 + 1, at - 9, 6),
    };
    if down > LAST || across == width {
        return [r, g, b];
    }
    let random = |i: u32| hash01(seed + i, nth, row);
    let kind = random(3);
    let (is_cracked, is_chipped) = ((0.12..0.85).contains(&kind), kind >= 0.6);

    // The crack starts at the joint above or below, and leans to one side.
    let from_joint = if random(7) < 0.5 { down } else { LAST - down };
    let length = if random(8) < 0.7 { LAST + 1 } else { 4 + (random(9) * 2.0) as i32 };
    let lean = if random(5) < 0.5 { 1 } else { -1 };
    let start = 1 + (random(4) * (width - 2) as f32) as i32;
    let crack = (1..=from_joint).fold(start, |at, i| match hash01(seed + 6, nth * 8 + i, row) {
        step if step < 0.5 => at + lean,
        step if step > 0.92 => at - lean,
        _ => at,
    });
    let has_crack = is_cracked && from_joint < length && (0..width).contains(&crack);

    // How far it is from the corner that's gone.
    let from_side = if random(10) < 0.5 { across } else { width - 1 - across };
    let from_corner = from_side + if random(11) < 0.5 { down } else { LAST - down };
    let gone = 2 + (random(12) * 3.0) as i32;
    match from_corner - gone {
        ..-1 if is_chipped => shade(0.58),
        -1 if is_chipped => shade(0.7),
        _ if has_crack && across == crack => shade(0.56),
        // The edges of what broke catch the light.
        0 if is_chipped => shade(1.1),
        _ if has_crack && across == crack + 1 => shade(1.1),
        _ => [r, g, b],
    }
}

fn pixel(layer: Layer, x: i32, y: i32) -> [u8; 4] {
    let seed = seed_of(format_args!("Layer {layer:?}"));
    let fine = hash01(seed, x, y);
    // Blotches two pixels across.
    let coarse = hash01(seed + 1, x / 2, y / 2);
    let speckle = (fine + coarse) / 2.0;
    let shade = |[r, g, b]: [u8; 3], light: f32| [r, g, b].map(|c| (c as f32 * light).clamp(0.0, 255.0) as u8);
    let rough = |color, amount: f32| shade(color, 1.0 - amount + 2.0 * amount * speckle);
    let dirt = || rough([112, 82, 58], 0.18);
    let dark_earth = || rough([58, 44, 36], 0.16);
    let sand = || rough([164, 148, 118], 0.08);
    // Frost lies in the furrows of tilled soil, and a bit on what's between them.
    let frosted = |soil: [u8; 3]| {
        let share = if y % 4 < 2 { 0.55 } else { 0.15 } + 0.2 * (hash01(seed + 4, x, y) - 0.5);
        let [soil, frost] = [rough(soil, 0.16), rough([176, 190, 204], 0.06)];
        std::array::from_fn(|i| (f32::from(soil[i]) + (f32::from(frost[i]) - f32::from(soil[i])) * share) as u8)
    };
    // A covering that hangs raggedly over the earth: far enough down that slopes aren't striped.
    let over = |earth: [u8; 3], top: Layer| {
        let [r, g, b, _] = pixel(top, x, y);
        if y < 9 + (hash01(seed + 2, x, 0) * 6.0) as i32 { [r, g, b] } else { earth }
    };
    let over_dirt = |top: Layer| over(dirt(), top);
    let from_middle = (x as f32 - 7.5).abs().max((y as f32 - 7.5).abs());
    let log_end = |bark, wood: [u8; 3]| match from_middle {
        d if d > 7.0 => rough(bark, 0.2),
        d if d as i32 % 2 == 0 => rough(wood, 0.06),
        _ => shade(rough(wood, 0.06), 0.84),
    };
    // Bits of bone in tilled soil, one or two pixels long.
    let with_bone = |soil: Layer| {
        let [r, g, b, _] = pixel(soil, x, y);
        let is_bit = |x: i32| hash01(seed + 5, x, y) < 0.05;
        if is_bit(x) || is_bit(x - 1) && hash01(seed + 6, x, y) < 0.5 { rough([222, 216, 200], 0.1) } else { [r, g, b] }
    };
    let leaves = |color, holes: f32| if fine < holes { None } else { Some(rough(color, 0.35)) };

    if let Some((stage, bottom)) = tall_grass(layer) {
        let up = bottom + SIZE as i32 - 1 - y;
        let snowy = matches!(layer, SnowyGrass3 | SnowyGrass4 | SnowyGrass5);
        return blades(stage, x, up, snowy).map_or([0; 4], |[r, g, b]| [r, g, b, 255]);
    }
    if let Some(flower) = flower(layer, x, SIZE as i32 - 1 - y) {
        return flower.map_or([0; 4], |[r, g, b]| [r, g, b, 255]);
    }
    if let Some(rows) = sprite(layer) {
        let letter = rows[y as usize / 2].as_bytes().get(x as usize / 2).copied().unwrap_or(b' ');
        return sprite_color(letter).map_or([0; 4], |color| {
            let [r, g, b] = rough(color, 0.08);
            [r, g, b, 255]
        });
    }

    let color = match layer {
        Planks => boards(&SPRUCE, seed, x, y),
        PinePlanks => boards(&PINE, seed, x, y),
        LarchPlanks => boards(&LARCH, seed, x, y),
        BirchPlanks => boards(&BIRCH, seed, x, y),
        DeadPlanks => boards(&DEAD, seed, x, y),
        Shingles => shingles(&SPRUCE, seed, x, y),
        PineShingles => shingles(&PINE, seed, x, y),
        LarchShingles => shingles(&LARCH, seed, x, y),
        BirchShingles => shingles(&BIRCH, seed, x, y),
        DeadShingles => shingles(&DEAD, seed, x, y),
        Thatch => thatch(seed, x, y),
        // Upright boards.
        Door | PineDoor | LarchDoor | BirchDoor | DeadDoor => {
            let board = hash01(seed + 3, x / 4, 0);
            let color = match layer {
                PineDoor => [176, 126, 68],
                LarchDoor => [124, 72, 50],
                BirchDoor => [196, 172, 128],
                DeadDoor => [116, 112, 104],
                _ => [140, 100, 62],
            };
            shade(rough(color, 0.08), if x % 4 == 3 { 0.6 } else { 0.88 + 0.2 * board })
        }
        // Hide that's stretched in a frame of sticks, and laced to it.
        Window | PineWindow | LarchWindow | BirchWindow | DeadWindow => {
            let frame = match layer {
                PineWindow => [168, 120, 64],
                LarchWindow => [110, 62, 44],
                BirchWindow => [192, 166, 122],
                DeadWindow => [106, 102, 96],
                _ => [104, 76, 50],
            };
            let edge = x.min(y).min(15 - x).min(15 - y);
            let along = if x.min(15 - x) < y.min(15 - y) { y } else { x };
            match edge {
                0 | 1 => shade(rough(frame, 0.14), if edge == 0 { 0.8 } else { 1.0 }),
                2 if along % 4 == 1 => [150, 122, 82],
                2 => rough([196, 164, 112], 0.05),
                _ => {
                    let blotch = hash01(seed + 3, x / 3, y / 4) + hash01(seed + 4, (x + 1) / 4, (y + 2) / 3);
                    shade(rough([232, 204, 152], 0.04), 0.9 + 0.06 * blotch)
                }
            }
        }
        // Streaked along the grain.
        SpruceFace => planed(&SPRUCE, seed, x, y),
        PineFace => planed(&PINE, seed, x, y),
        LarchFace => planed(&LARCH, seed, x, y),
        BirchFace => planed(&BIRCH, seed, x, y),
        DeadFace => planed(&DEAD, seed, x, y),
        PineTrim | LarchTrim | BirchTrim | DeadTrim => {
            let color = match layer {
                PineTrim => [150, 104, 54],
                LarchTrim => [98, 54, 38],
                BirchTrim => [174, 148, 106],
                _ => [88, 84, 78],
            };
            shade(rough(color, 0.06), 0.86 + 0.24 * hash01(seed + 3, x, y / 6))
        }
        ClayBricks => {
            // Four rows, whose joints meet those of the next block.
            let (row, along) = (y / 4, (x + y / 4 % 2 * 4) % 16);
            if y % 4 == 3 || along % 8 == 7 {
                rough([168, 152, 134], 0.07)
            } else {
                let fired = hash01(seed + 3, along / 8, row);
                shade(rough([154, 94, 72], 0.07), 0.84 + 0.28 * fired)
            }
        }
        StoneBricks => {
            // Two rows, of a long and a short one each.
            let (row, along) = (y / 8, (x + y / 8 * 5) % 16);
            let (brick, from, to) = if along < 9 { (0, 0, 8) } else { (1, 9, 15) };
            if y % 8 == 7 || along == to {
                rough([84, 85, 86], 0.08)
            } else {
                let [r, g, b, _] = pixel(Stone, x, y);
                let edge = if y % 8 == 0 || along == from { 1.12 } else { 1.0 };
                shade([r, g, b], edge * (0.94 + 0.16 * hash01(seed + 3, brick, row)))
            }
        }
        CrackedStoneBricks => cracked_bricks(seed, x, y),
        // Clear, but for its edges and where it glints.
        Glass => match x.min(y).min(15 - x).min(15 - y) {
            0 => rough([176, 198, 200], 0.04),
            _ if matches!((x + y, x - y), (9, -3..=3) | (11, -1..=1)) => [222, 236, 238],
            _ => return [0; 4],
        },
        // Folds of leather, nailed between two boards.
        Bellows => match y.min(15 - y) {
            0..3 => {
                let nail = y.min(15 - y) == 1 && x % 5 == 2;
                let [r, g, b] = shade(rough([150, 112, 70], 0.08), if y == 2 || y == 15 { 0.7 } else { 1.0 });
                if nail { [64, 58, 54] } else { [r, g, b] }
            }
            _ => shade(rough([138, 80, 42], 0.09), [0.95, 1.2, 1.0, 0.72, 0.5][(y - 3) as usize % 5]),
        },
        Nest => shade(rough([112, 88, 58], 0.14), if hash01(seed + 3, x / 4, y) < 0.35 { 0.65 } else { 1.0 }),
        // Papery, in bands.
        Hive => {
            let band = (y + (hash01(seed + 3, x / 4, 0) * 2.0) as i32) % 4;
            shade(rough([164, 124, 74], 0.1), if band == 0 { 0.72 } else { 1.0 })
        }
        Comb => {
            let cell = (x + y / 2 % 2) % 3 == 0 || y % 2 == 0;
            rough(if cell { [226, 150, 34] } else { [255, 196, 64] }, 0.08)
        }
        Eggshell => rough([226, 212, 184], 0.1),
        // Speckled.
        DragonEggshell => rough(if hash01(seed + 3, x, y) < 0.22 { [104, 126, 158] } else { [156, 178, 200] }, 0.08),
        Straw => shade(rough([190, 162, 98], 0.12), if hash01(seed + 3, x / 3, y) < 0.3 { 0.8 } else { 1.0 }),
        Char => rough([44, 38, 35], 0.3),
        Embers => match fine {
            // Sparks are this pixel.
            _ if (x, y) == (0, 0) => [255, 140, 40],
            f if f < 0.14 => [255, 176, 58],
            f if f < 0.34 => [236, 92, 18],
            f if f < 0.55 => [140, 36, 10],
            _ => rough([40, 22, 18], 0.3),
        },
        Coals => match fine {
            f if f < 0.08 => [190, 62, 16],
            f if f < 0.25 => [120, 28, 10],
            f if f < 0.45 => [66, 20, 12],
            _ => rough([34, 25, 23], 0.3),
        },
        Molten => match fine {
            f if f < 0.2 => [255, 206, 96],
            f if f < 0.65 => [255, 158, 44],
            _ => [246, 122, 28],
        },
        Lava => {
            // Crust in plates, and cracks between them that shine.
            let (gap, plate) = tufts(seed, x, y, 5, 1);
            let hot = 0.65 * gap + 0.35 * fine;
            match () {
                _ if hot > 0.62 => [255, 196, 78],
                _ if hot > 0.42 => [250, 128, 28],
                _ if plate < 0.4 => rough([196, 62, 14], 0.2),
                _ => rough([226, 86, 18], 0.2),
            }
        }
        PaleGlow => match fine {
            f if f < 0.25 => [255, 255, 255],
            f if f < 0.7 => [228, 240, 255],
            _ => [196, 222, 250],
        },
        Linen => rough([214, 204, 178], 0.05),
        Wax => rough([226, 190, 112], 0.06),
        Tallow => rough([222, 216, 198], 0.05),
        Blanket => {
            // Woven, with stripes both ways.
            let weave = if (x + y) % 2 == 0 { 1.0 } else { 0.9 };
            let stripes = u8::from(x % 8 == 3) + u8::from(y % 8 == 3);
            let color = [[92, 104, 62], [150, 132, 78], [186, 164, 98]][usize::from(stripes)];
            shade(rough(color, 0.06), weave)
        }
        Cracks => return [0, 0, 0, cracks_when(x, y).map_or(255, |when| (when * 255.0) as u8)],
        Water => return [46, 74, 90, 175],
        Stone => {
            let streak = hash01(seed + 3, x / 5, y / 2);
            shade(rough([126, 128, 130], 0.08), 0.9 + 0.2 * streak)
        }
        Granite => {
            // Grains of three minerals.
            let color = match hash01(seed + 3, x, y) {
                grain if grain < 0.14 => [116, 113, 113],
                grain if grain < 0.5 => [134, 128, 126],
                _ => [141, 137, 135],
            };
            shade(rough(color, 0.05), 0.95 + 0.1 * coarse)
        }
        Slate => {
            // In thin sheets, which end here and there.
            let sheet = hash01(seed + 3, (x + 5 * y) / 7, y);
            shade(rough([112, 115, 119], 0.05), 0.9 + 0.16 * sheet)
        }
        Limestone => {
            // Smooth, with pits where shells were.
            let patch = hash01(seed + 3, x / 4, (y + x / 4 % 2) / 3);
            let pit = hash01(seed + 4, x / 2, y) > 0.975;
            shade(rough([151, 150, 145], 0.05), if pit { 0.89 } else { 0.95 + 0.09 * patch })
        }
        Basalt => {
            // It cooled into columns.
            let column = hash01(seed + 3, x / 4, 0);
            let joint = x % 4 == 0 || (y + (column * 16.0) as i32) % 16 == 0;
            shade(rough([66, 65, 69], 0.12), if joint { 0.88 } else { 0.96 + 0.1 * column })
        }
        BasaltBricks => {
            // Wide and low, with light joints, or one wouldn't see them.
            let (row, along) = (y / 4, (x + y / 4 % 2 * 4) % 8);
            if y % 4 == 3 || along == 7 {
                rough([38, 36, 40], 0.1)
            } else {
                let edge = if y % 4 == 0 { 1.2 } else { 1.0 };
                shade(rough([80, 77, 82], 0.09), edge * (0.86 + 0.26 * hash01(seed + 3, (x + row % 2 * 4) / 8, row)))
            }
        }
        BasaltTop => shade(rough([64, 63, 67], 0.14), 0.92 + 0.16 * coarse),
        Obsidian => {
            // Glass, which breaks into curves that catch the light.
            let curve = ((x as f32 - 3.0).hypot(y as f32 - 19.0) * 0.9 + 2.0 * coarse).sin();
            shade(rough([34, 30, 44], 0.1), if curve > 0.86 { 1.9 } else { 1.0 + 0.2 * curve })
        }
        BlackSand => shade(rough([52, 50, 54], 0.2), 0.92 + 0.16 * coarse),
        Gravel => {
            let pebble = hash01(seed + 3, (x + y / 3) / 3, y / 3);
            shade(rough([132, 124, 116], 0.14), 0.75 + 0.45 * pebble)
        }
        Dirt => dirt(),
        Twig => shade(rough([150, 116, 80], 0.1), if hash01(seed + 3, x / 3, y) < 0.25 { 0.75 } else { 1.0 }),
        Soil => shade(rough([88, 62, 42], 0.16), if y % 4 < 2 { 0.75 } else { 1.05 }),
        GrassTop => rough([84, 98, 60], 0.2),
        GrassSide => over_dirt(GrassTop),
        NeedlesTop => {
            let needle = hash01(seed + 3, (x + y) / 3, x - y);
            if needle < 0.3 { rough([112, 86, 58], 0.15) } else { rough([86, 70, 50], 0.2) }
        }
        NeedlesSide => over_dirt(NeedlesTop),
        MossTop => {
            let (gap, tuft) = tufts(seed, x, y, 3, 1);
            shade(rough([64, 82, 52], 0.2), (1.06 - 0.26 * gap) * (0.94 + 0.12 * tuft))
        }
        LichenTop => {
            // With moss in between.
            let (gap, tuft) = tufts(seed, x, y, 5, 1);
            let color = if tuft * 0.3 + fine * 0.7 < 0.3 { [72, 88, 58] } else { [114, 126, 102] };
            shade(rough(color, 0.12), 1.08 - 0.25 * gap)
        }
        LichenSide => over_dirt(LichenTop),
        DarkEarth => {
            // Crumbly.
            let crumb = hash01(seed + 3, x / 2, y / 2);
            shade(dark_earth(), 0.85 + 0.3 * crumb)
        }
        DarkSoil => shade(rough([46, 34, 28], 0.16), if y % 4 < 2 { 0.75 } else { 1.05 }),
        FrozenSoil => frosted([104, 88, 78]),
        FrozenDarkSoil => frosted([70, 64, 64]),
        FertileSoil => with_bone(Soil),
        FertileDarkSoil => with_bone(DarkSoil),
        FrozenFertileSoil => with_bone(FrozenSoil),
        FrozenFertileDarkSoil => with_bone(FrozenDarkSoil),
        LushGrassTop => rough([54, 82, 40], 0.22),
        LushGrassSide => over(dark_earth(), LushGrassTop),
        Sand => {
            // Faint ripples.
            let ripple = ((y as f32 + 2.0 * coarse) * std::f32::consts::TAU / 8.0).sin();
            shade(sand(), 1.0 + 0.03 * ripple)
        }
        // Pale cushions, with a little sand in between.
        SandyLichenTop if coarse * 0.6 + fine * 0.4 < 0.28 => sand(),
        SandyLichenTop => rough([150, 154, 134], 0.14),
        SandyLichenSide => over(sand(), SandyLichenTop),
        BogMossTop => {
            let (gap, tuft) = tufts(seed, x, y, 3, 1);
            let color = if tuft * 0.4 + fine * 0.6 < 0.3 { [104, 80, 56] } else { [96, 92, 54] };
            shade(rough(color, 0.2), 1.06 - 0.16 * gap)
        }
        BogMossSide => {
            let [r, g, b, _] = pixel(BogMossTop, x, y);
            if y < 5 + (hash01(seed + 2, x, 0) * 3.0) as i32 { [r, g, b] } else { rough([52, 40, 30], 0.15) }
        }
        ShrubTop => {
            // A round clump of leaves, seen from above.
            let from_middle = (x as f32 - 7.5).hypot(y as f32 - 7.5);
            if from_middle + 3.0 * coarse > 8.5 || fine < 0.2 {
                return [0; 4];
            }
            rough([58, 82, 47], 0.3)
        }
        Peat => rough([52, 40, 30], 0.15),
        DarkWater => return [24, 24, 20, 215],
        ThinIce => {
            // Needles of ice, growing together.
            let needle = hash01(seed + 3, (x + y) / 5, x - y) < 0.2 || hash01(seed + 4, x - 2 * y, (x + y) / 4) < 0.15;
            let [r, g, b] = rough(if needle { [108, 135, 147] } else { [92, 120, 134] }, 0.03);
            return [r, g, b, if needle { 205 } else { 190 }];
        }
        Ice => {
            let streak = hash01(seed + 3, (x + y) / 6, (x - y).div_euclid(2));
            shade(rough([112, 146, 166], 0.04), if streak < 0.14 { 1.06 } else { 1.0 })
        }
        ThickIce => {
            let streak = hash01(seed + 3, (x + y) / 6, (x - y).div_euclid(2));
            shade(rough([168, 192, 206], 0.05), if streak < 0.14 { 1.04 } else { 1.0 })
        }
        PineBark => {
            let plate = hash01(seed + 3, x / 3, (y + x / 3 * 5) / 5);
            let seam = x % 3 == 0 && fine < 0.7;
            shade(rough([132, 94, 68], 0.08), if seam { 0.78 } else { 0.84 + 0.22 * plate })
        }
        PineEnd => log_end([120, 78, 52], [196, 156, 100]),
        PineLeaves => match leaves([70, 98, 66], 0.26) {
            Some(color) => color,
            None => return [0; 4],
        },
        LarchBark => {
            let ridge = hash01(seed + 3, x, (y + (hash01(seed + 4, x, 0) * 8.0) as i32) / 8);
            shade(rough([98, 84, 74], 0.06), 0.72 + 0.4 * ridge)
        }
        LarchEnd => log_end([96, 72, 58], [186, 130, 88]),
        LarchLeaves => match leaves([82, 110, 64], 0.34) {
            Some(color) => color,
            None => return pixel(LarchTwigs, x, y),
        },
        LarchTwigs => {
            // Crooked twigs across, and a few up.
            let bend = |along: i32, row: i32| (hash01(seed + 4, along / 3, row) * 3.0) as i32;
            let across = y % 8 == 2 + bend(x, y / 8);
            let up = x % 8 == 3 + bend(y, x / 8) && hash01(seed + 5, x / 8, y / 4) < 0.7;
            if !across && !up {
                return [0; 4];
            }
            rough([110, 98, 88], 0.12)
        }
        StrippedSpruce | StrippedBirch | StrippedPine | StrippedLarch => {
            let (bark, wood) = match layer {
                StrippedBirch => (BirchBark, [206, 160, 104]),
                StrippedPine => (PineBark, [226, 184, 120]),
                StrippedLarch => (LarchBark, [218, 160, 108]),
                _ => (SpruceBark, [222, 190, 136]),
            };
            // Strips of bark are left.
            let strip = hash01(seed + 3, x / 2, (y + x / 2 * 7) / 9);
            if strip < 0.22 {
                return pixel(bark, x, y);
            }
            // Tooth marks.
            let bitten = hash01(seed + 4, x / 3, y) < 0.18;
            shade(rough(wood, 0.05), if bitten { 0.82 } else { 1.0 })
        }
        DeadBark => {
            let (along, around) = if layer == DeadBark { (y, x) } else { (x, y) };
            let grain = hash01(77, around, (along + around * 5) / 7);
            let crack = hash01(78, around, (along + around * 3) / 5) < 0.1;
            shade(rough([138, 132, 122], 0.06), if crack { 0.66 } else { 0.78 + 0.3 * grain })
        }
        DeadEnd => log_end([112, 106, 98], [150, 130, 102]),
        MossSide => over_dirt(MossTop),
        Mud => {
            let wet = hash01(seed + 3, x / 4, y / 3);
            shade(rough([74, 58, 46], 0.1), 0.85 + 0.3 * wet)
        }
        Clay => {
            // Smooth, with cracks from drying between flat pieces.
            let piece = |x, y| tufts(seed, x, y, 6, RUN).1;
            let here = piece(x, y);
            let cracked = (piece(x + 1, y) != here || piece(x, y + 1) != here) && hash01(seed + 3, x / 4, y / 4) < 0.8;
            shade(rough([140, 108, 86], 0.035), if cracked { 0.8 } else { 0.97 + 0.06 * here })
        }
        WetStone => {
            let [r, g, b, _] = pixel(Stone, x, y);
            // Water runs down it.
            let runs = hash01(seed + 3, x, (y + x * 5) / 6) < 0.3;
            if runs { rough([96, 132, 150], 0.08) } else { shade([r, g, b], 0.55) }
        }
        SmallSpring | Spring | LargeSpring | HotSpring => {
            // A pool in wet stone, as big as how much comes out, whose water the shader makes bubble.
            let from_middle = (x as f32 - 7.5).hypot(y as f32 - 7.5) + 1.4 * (coarse - 0.5);
            let radius = [3.4, 5.6, 8.2, 5.6][layer as usize - SmallSpring as usize];
            let hot = layer == HotSpring;
            match from_middle - radius {
                // What was dissolved in hot water is left around it, in rings.
                d if hot && d > 3.0 => rough([168, 146, 112], 0.1),
                d if hot && d > 1.6 => rough([176, 108, 48], 0.12),
                d if hot && d > 0.0 => rough([206, 170, 84], 0.1),
                _ if hot => [58, 138, 150],
                d if d > 1.0 => {
                    let [r, g, b, _] = pixel(Stone, x, y);
                    shade([r, g, b], 0.6)
                }
                d if d > 0.0 => rough([44, 56, 62], 0.1),
                // So blue that the shader knows it's water.
                _ => [64, 118, 142],
            }
        }
        RockSalt => {
            // In layers, with a few crystals that glint.
            let layers = hash01(seed + 3, 0, (y + (hash01(seed + 4, x / 4, 0) * 2.0) as i32) % 16 / 2);
            let color = if layers < 0.4 { [204, 160, 144] } else { [216, 192, 182] };
            if fine > 0.93 { [242, 234, 230] } else { rough(color, 0.07) }
        }
        CoalSeam => {
            // In flat pieces, some of which shine, with a few glints.
            let shines = blotches(seed + 3, x, 2 * y, 8) + 0.6 * blotches(seed + 4, x, 2 * y, 4);
            let color = match shines {
                s if s > 0.35 => [60, 59, 65],
                s if s > -0.3 => [42, 41, 45],
                _ => [28, 27, 30],
            };
            rough(if hash01(seed + 5, x, y) > 0.985 { [92, 92, 102] } else { color }, 0.1)
        }
        CopperOre | IronOre | TitaniumOre | MysteryOre => {
            let size = SIZE as i32;
            let (block, x, y) = (y / size * RUN + x / size, x % size, y % size);
            let lumps = seed + 101 * block as u32;
            match lump_at(lumps, x, y) {
                Some((lump, letter)) => {
                    let kind = usize::from(hash01(lumps + 1, lump as i32, 0) < 0.3);
                    let lit = b"hmd".iter().position(|&l| l == letter).unwrap();
                    rough(ore_colors(layer)[kind][lit], 0.06)
                }
                None => {
                    let [r, g, b, _] = pixel(Stone, x, y);
                    [r, g, b]
                }
            }
        }
        Earthenware => rough([158, 94, 52], 0.1),
        CastSide => {
            // A mold in two halves, held together at the corners, with a mouth.
            let (across, down) = ((x as f32 - 7.5).abs(), (y as f32 - 7.5).abs());
            let edge = across.max(down);
            match () {
                _ if across < 3.0 && down < 1.0 => rough([38, 28, 24], 0.1),
                _ if across < 4.0 && down < 2.0 => rough([112, 84, 66], 0.05),
                _ if down < 1.0 => rough([100, 76, 60], 0.05),
                _ if edge > 7.0 => rough([116, 88, 69], 0.05),
                _ => rough([148, 116, 93], 0.05),
            }
        }
        RetortSide => {
            // A round lid, with a knob in its middle.
            let from_middle = (x as f32 - 7.5).hypot(y as f32 - 7.5);
            match from_middle {
                d if d < 1.6 => rough([196, 128, 78], 0.06),
                d if d < 2.6 => rough([112, 64, 36], 0.08),
                d if d < 5.4 => rough([174, 106, 60], 0.08),
                d if d < 6.4 => rough([92, 52, 30], 0.08),
                _ => rough([158, 94, 52], 0.1),
            }
        }
        ForgeDoorFront => {
            // A hatch in a frame, with two slots, and a knob at its edge.
            let (across, down) = ((x as f32 - 7.5).abs(), (y as f32 - 7.5).abs());
            let edge = across.max(down);
            match () {
                _ if across < 3.0 && (y == 5 || y == 9) => rough([34, 24, 20], 0.1),
                _ if (11..=12).contains(&x) && (7..=8).contains(&y) => rough([92, 66, 50], 0.05),
                _ if edge > 7.0 => rough([116, 88, 69], 0.05),
                _ if edge > 6.0 => rough([148, 116, 93], 0.05),
                _ if edge > 5.0 => rough([84, 62, 49], 0.05),
                _ => rough([158, 94, 52], 0.08),
            }
        }
        Copper => rough(metal_colors(Metal::Copper)[1], 0.08),
        CopperIngot => rough(metal_colors(Metal::Copper)[2], 0.05),
        IronIngot => rough(metal_colors(Metal::Iron)[2], 0.05),
        SteelIngot => rough(metal_colors(Metal::Steel)[2], 0.05),
        Iron => rough(metal_colors(Metal::Iron)[1], 0.08),
        Steel => rough(metal_colors(Metal::Steel)[1], 0.08),
        Titanium => rough(metal_colors(Metal::Titanium)[1], 0.08),
        Mystery => rough(metal_colors(Metal::Mystery)[1], 0.08),
        Snow => rough([236, 241, 248], 0.025),
        PackedSnow => {
            let dent = hash01(seed + 3, x / 3, y / 4);
            shade(rough([200, 210, 226], 0.03), if dent < 0.3 { 0.9 } else { 1.0 })
        }
        SpruceBark => {
            let ridge = hash01(seed + 3, x, (y + x * 5) / 6);
            shade([84, 62, 46], 0.65 + 0.55 * ridge)
        }
        SpruceEnd => log_end([74, 54, 40], [170, 134, 88]),
        SpruceLeaves => match leaves([42, 70, 48], 0.2) {
            Some(color) => color,
            None => return [0; 4],
        },
        BirchBark => {
            let mark = hash01(seed + 3, x / 4, y) < 0.16;
            if mark { rough([52, 48, 46], 0.15) } else { rough([216, 212, 202], 0.06) }
        }
        BirchEnd => log_end([206, 200, 190], [200, 172, 122]),
        BirchLeaves => match leaves([98, 120, 64], 0.3) {
            Some(color) => color,
            None => return [0; 4],
        },
        HareFur => rough([150, 124, 98], 0.12),
        DeerFur => rough([128, 88, 56], 0.1),
        MooseFur => rough([66, 48, 36], 0.12),
        Antler => rough([206, 190, 160], 0.07),
        WolfFur => rough([98, 98, 102], 0.16),
        PaleFur => rough([206, 198, 184], 0.06),
        DarkFur => rough([44, 38, 36], 0.12),
        RatFur => rough([92, 76, 62], 0.14),
        RatSkin => rough([186, 136, 124], 0.06),
        Plumage => rough([112, 78, 54], 0.4),
        // Barred.
        OwlFeathers => rough(if (y + x / 5 % 2) % 4 == 0 { [84, 76, 70] } else { [142, 134, 124] }, 0.14),
        EagleFeathers => rough([84, 64, 46], 0.3),
        Beak => rough([226, 172, 52], 0.06),
        Rust => rough([156, 84, 50], 0.1),
        SquirrelFur => rough([160, 78, 38], 0.15),
        // Scales in rows, each darker below.
        Cone => rough(if (y + x / 4 % 2 * 2) % 4 == 3 { [88, 58, 36] } else { [142, 100, 62] }, 0.12),
        Yellow => rough([214, 186, 58], 0.08),
        Olive => rough([112, 116, 58], 0.16),
        BearFur => rough([84, 58, 40], 0.16),
        // In curls.
        Fleece => {
            let curl = hash01(seed + 3, (x + y / 3 % 2) / 2, y / 3);
            shade(rough([212, 204, 186], 0.05), 0.86 + 0.16 * curl)
        }
        // Rows of stitches.
        Knit => shade(rough([178, 166, 144], 0.05), if (x + y % 4 / 2) % 4 == 0 { 0.82 } else { 1.0 }),
        // Lighter than on a bear, as it's seen indoors, and in tufts.
        RugFur => {
            let tuft = hash01(seed + 3, x, (y + (hash01(seed + 4, x, 0) * 3.0) as i32) / 3);
            shade(rough([118, 86, 64], 0.1), 0.82 + 0.26 * tuft)
        }
        Tanned => rough([138, 88, 50], 0.07),
        Collar => rough([198, 34, 30], 0.05),
        // Worn, and dirty at the bottom.
        Strip => shade(rough([204, 168, 116], 0.07), 1.0 - 0.02 * y as f32),
        Cloth => rough([112, 112, 104], 0.08),
        WhiteCloth => rough([204, 200, 188], 0.05),
        OchreCloth => rough([176, 130, 58], 0.08),
        RedCloth => rough([136, 52, 44], 0.08),
        GreenCloth => rough([74, 98, 62], 0.08),
        BlueCloth => rough([62, 84, 122], 0.08),
        BrownCloth => rough([96, 70, 50], 0.08),
        PaleFace => rough([232, 194, 170], 0.04),
        Face => rough([206, 160, 128], 0.04),
        TanFace => rough([186, 134, 96], 0.04),
        BrownFace => rough([148, 98, 66], 0.04),
        DarkFace => rough([108, 70, 48], 0.05),
        DeepFace => rough([74, 48, 36], 0.05),
        BrownHair => rough([94, 62, 40], 0.12),
        RedHair => rough([158, 78, 38], 0.12),
        BlondHair => rough([206, 168, 96], 0.1),
        GrayHair => rough([134, 132, 130], 0.12),
        WhiteHair => rough([222, 220, 214], 0.06),
        BeaverFur => rough([88, 62, 43], 0.18),
        // Scaly.
        BeaverTail => {
            rough(if (x + y) % 3 == 0 || (x - y).rem_euclid(3) == 0 { [44, 38, 36] } else { [70, 62, 58] }, 0.08)
        }
        // Peeled and gray sticks every which way, with mud in between.
        Lodge => {
            let mut stick = None;
            for i in 0..14 {
                let random = |salt: u32| hash01(seed + salt, i, 0);
                let (from_x, from_y, angle) = (random(3) * 16.0, random(4) * 16.0, random(5) * 2.4 - 1.2);
                let (dx, dy) = (x as f32 + 0.5 - from_x, y as f32 + 0.5 - from_y);
                let (along, across) = (dx * angle.cos() + dy * angle.sin(), dy * angle.cos() - dx * angle.sin());
                if along.abs() < 4.0 + 5.0 * random(6) && across.abs() < 0.8 {
                    let color = if random(7) < 0.35 { [178, 152, 112] } else { [112, 92, 72] };
                    stick = Some(shade(rough(color, 0.08), if across > 0.2 { 0.75 } else { 1.0 }));
                }
            }
            stick.unwrap_or_else(|| rough([66, 52, 41], 0.15))
        }
        // Fresh twigs and leaves, packed together.
        Branches => {
            let twig = (x + 2 * y) % 7 == 0 || (2 * x - y).rem_euclid(9) == 0 || (x - y).rem_euclid(11) == 3;
            match () {
                _ if twig => rough([150, 124, 92], 0.14),
                _ if coarse > 0.55 => rough([86, 92, 50], 0.2),
                _ => rough([46, 40, 32], 0.2),
            }
        }
        Gnawed => {
            let bitten = hash01(seed + 4, x / 3, y) < 0.3;
            shade(rough([214, 176, 120], 0.06), if bitten { 0.8 } else { 1.0 })
        }
        Scales => rough([112, 122, 62], 0.18),
        Fin => rough([204, 84, 40], 0.1),
        // With pale spots.
        PikeScales if hash01(seed + 9, x, y) < 0.16 => rough([158, 160, 96], 0.1),
        PikeScales => rough([76, 88, 50], 0.14),
        SalmonScales => rough([158, 168, 176], 0.12),
        // Each with a dark edge below.
        DragonScales => {
            let edge = (y % 4 == 3) != ((x + y / 4 * 2) % 4 == 0 && y % 4 > 1);
            rough(if edge { [96, 128, 158] } else { [148, 180, 204] }, 0.1)
        }
        // In plates across.
        DragonBelly => rough(if y % 4 == 3 { [166, 186, 196] } else { [212, 226, 232] }, 0.05),
        // Thin, dark skin between paler bones.
        DragonWing => rough(if x % 5 == 0 { [112, 144, 172] } else { [84, 112, 146] }, 0.1),
        Horn => rough([62, 72, 88], 0.12),
        Web => {
            return if is_thread(x, y) {
                let [r, g, b] = rough([206, 210, 212], 0.08);
                [r, g, b, 255]
            } else {
                [0; 4]
            };
        }
        // Wound around them.
        SpiderEggs => {
            let wound = (x + 2 * y) % 5 == 0 || (2 * x - y).rem_euclid(7) == 0;
            rough(if wound { [226, 226, 216] } else { [192, 190, 178] }, 0.08)
        }
        // Dark and shiny, with grooves along it.
        BeetleShell => rough(if x % 4 == 3 { [52, 26, 18] } else { [98, 50, 30] }, 0.12),
        // With dark spots.
        SalamanderSkin if hash01(seed + 9, x / 2, y / 2) < 0.2 => rough([44, 32, 34], 0.1),
        SalamanderSkin => rough([214, 112, 48], 0.1),
        // Pale, as nothing sees it, with a darker mark along its back.
        SpiderShell => {
            let hair = if hash01(seed + 3, x, y / 2) < 0.25 { 0.82 } else { 1.0 };
            shade(rough([150, 134, 124], 0.12), hair)
        }
        SpiderLeg => rough(if x % 5 == 4 { [78, 62, 58] } else { [116, 98, 90] }, 0.12),
        _ => unreachable!("it's a sprite"),
    };
    [color[0], color[1], color[2], 255]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corners_keep_layers_that_do_not_fit_in_a_byte() {
        for layer in [0, 255, 256, LAYER_COUNT as u16 - 1, (1 << 11) - 1] {
            assert_eq!(from_corner(corner([16, 3], layer)), ([16, 3], layer));
        }
    }

    #[test]
    fn seeds_are_known_or_from_the_name() {
        assert_eq!(seed_of("Layer Stone"), 7919);
        assert_ne!(seed_of("Layer New"), seed_of("Layer Newer"));
    }

    #[test]
    fn lumps_of_ore_are_whole_in_each_block() {
        let size = SIZE as i32;
        for (ore, i) in [CopperOre, IronOre].into_iter().flat_map(|ore| (0..RUN * RUN).map(move |i| (ore, i))) {
            let (left, top) = (i % RUN * size, i / RUN * size);
            let is_ore = |&(x, y): &(i32, i32)| pixel(ore, left + x, top + y) != pixel(Stone, x, y);
            let shown: Vec<_> = (0..size * size).map(|i| (i % size, i / size)).filter(is_ore).collect();
            assert!((25..100).contains(&shown.len()), "{} pixels at {left}, {top}", shown.len());
            let is_inside = |n: i32| (1..size - 1).contains(&n);
            assert!(shown.iter().all(|&(x, y)| is_inside(x) && is_inside(y)), "cut off at {left}, {top}");
        }
    }
}
