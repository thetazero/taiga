//! The block textures, painted in code.

use taiga_sim::noise::hash01;
use taiga_sim::{Block, Item};

pub const SIZE: usize = 16;

#[derive(Clone, Copy, PartialEq)]
#[repr(u8)]
enum Layer {
    Water,
    Stone,
    Gravel,
    Dirt,
    GrassTop,
    GrassSide,
    NeedlesTop,
    NeedlesSide,
    MossTop,
    MossSide,
    Mud,
    Clay,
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
    Fire,
    BerryBush,
    BareBush,
    Mushroom,
    Pebbles,
    Stick,
    Berries,
    Axe,
    Pick,
    Shovel,
    PackedSnow,
    Cracks,
}

use Layer::*;

pub const LAYER_COUNT: u32 = LAYERS.len() as u32;

/// In order.
const LAYERS: [Layer; 34] = [
    Water,
    Stone,
    Gravel,
    Dirt,
    GrassTop,
    GrassSide,
    NeedlesTop,
    NeedlesSide,
    MossTop,
    MossSide,
    Mud,
    Clay,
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
    Fire,
    BerryBush,
    BareBush,
    Mushroom,
    Pebbles,
    Stick,
    Berries,
    Axe,
    Pick,
    Shovel,
    PackedSnow,
    Cracks,
];

/// The texture of a block's face; `up` is 1 for the top, -1 for the bottom, and 0 for a side.
pub fn layer(block: Block, up: i32) -> u8 {
    let pick = |top, side, bottom| match up {
        1 => top,
        0 => side,
        _ => bottom,
    };
    let layer = match block {
        Block::Air | Block::Water => Water,
        Block::Stone => Stone,
        Block::Gravel => Gravel,
        Block::Dirt => Dirt,
        Block::Grass => pick(GrassTop, GrassSide, Dirt),
        Block::Needles => pick(NeedlesTop, NeedlesSide, Dirt),
        Block::Moss => pick(MossTop, MossSide, Dirt),
        Block::Mud => Mud,
        Block::Clay => Clay,
        Block::Snow => Snow,
        Block::SpruceLog => pick(SpruceEnd, SpruceBark, SpruceEnd),
        Block::SpruceLeaves => SpruceLeaves,
        Block::BirchLog => pick(BirchEnd, BirchBark, BirchEnd),
        Block::BirchLeaves => BirchLeaves,
        Block::Planks => Planks,
        Block::Door | Block::OpenDoor => Door,
        Block::Campfire => Campfire,
        Block::LitCampfire => Fire,
        Block::BerryBush => BerryBush,
        Block::BareBush => BareBush,
        Block::Mushroom => Mushroom,
        Block::Pebbles => Pebbles,
        _ => match block.snow() {
            Some((_, true)) => PackedSnow,
            _ => Snow,
        },
    };
    layer as u8
}

/// The texture that glows.
pub const FIRE: u8 = Fire as u8;

/// Not a picture: the alpha of each pixel is how far along breaking a block is when it cracks.
/// It's 1 where it never does.
pub const CRACKS: u8 = Cracks as u8;

/// The texture of something that falls apart pixel by pixel as it's broken, instead of cracking.
pub fn crumbling(block: Block) -> Option<u8> {
    let crumbles = block.is_leaves() || block.is_campfire() || (block.is_plant() && block != Block::Pebbles);
    crumbles.then(|| layer(block, 0))
}

/// The picture of an item.
pub fn icon(item: Item) -> u8 {
    let layer = match item {
        Item::Block(block) => return layer(block, 0),
        Item::Stick => Stick,
        Item::Rock => Pebbles,
        Item::Berries => Berries,
        Item::Mushroom => Mushroom,
        Item::Axe => Axe,
        Item::Pick => Pick,
        Item::Shovel => Shovel,
    };
    layer as u8
}

/// The small pictures, in letters that stand for colors.
fn sprite(layer: Layer) -> Option<[&'static str; 8]> {
    Some(match layer {
        Campfire => ["", "", "", "", "", "   bb   ", " bBbBbb ", "sSbBbsSs"],
        Fire => ["    f   ", "   ff   ", "  fyf f ", " ffyff  ", " fyyyff ", " fywyyf ", " bywwybb", "sSbywbSs"],
        BerryBush => ["", "  g G   ", " gGrgGg ", "gGgGgrG ", "grGgGgGg", " GgrGgG ", "  gbGr  ", "   bb   "],
        BareBush => ["", "  b  B  ", " g b Bg ", "  B bb B", "b Bbb B ", " b bBg  ", "  bbB   ", "   bb   "],
        Mushroom => ["", "", "", "  mmm   ", " mMmmm  ", " mmmMm  ", "   c    ", "   c    "],
        Pebbles => ["", "", "", "", "", "    s   ", " ss SSs ", "sSSs sSs"],
        Stick => ["", "      b ", "     bB ", "    bB  ", "   bB   ", "  bB b  ", " bB     ", "        "],
        Berries => ["", "    G   ", "   Gg   ", "  rr rr ", " rrRrrrR", " rrr rr ", "  rRrr  ", "   rr   "],
        Axe => ["   ss   ", "  sSSb  ", " sSSbB  ", "  sbBSs ", "   bB s ", "  bB    ", " bB     ", " b      "],
        Pick => ["  sSSs  ", "    bSs ", "   bB Ss", "   bB  s", "  bB    ", "  bB    ", " bB     ", " b      "],
        Shovel => ["     sS ", "    sSSs", "    sSS ", "    bs  ", "   bB   ", "  bB    ", " bB     ", " b      "],
        _ => return None,
    })
}

fn sprite_color(letter: u8) -> Option<[u8; 3]> {
    Some(match letter {
        b'b' => [92, 68, 46],
        b'B' => [122, 92, 62],
        b's' => [112, 114, 118],
        b'S' => [146, 148, 150],
        b'g' => [62, 92, 48],
        b'G' => [86, 116, 60],
        b'r' => [176, 34, 44],
        b'R' => [226, 90, 90],
        b'm' => [158, 92, 52],
        b'M' => [196, 134, 84],
        b'c' => [226, 214, 190],
        b'f' => [242, 106, 24],
        b'y' => [255, 190, 50],
        b'w' => [255, 244, 190],
        _ => return None,
    })
}

/// The overall color of a block's top.
pub fn average(block: Block) -> [u8; 3] {
    let layer = LAYERS[layer(block, 1) as usize];
    let pixels: Vec<_> = (0..SIZE * SIZE).map(|i| pixel(layer, (i % SIZE) as i32, (i / SIZE) as i32)).collect();
    let visible: Vec<_> = pixels.iter().filter(|p| p[3] > 0).collect();
    std::array::from_fn(|c| (visible.iter().map(|p| p[c] as usize).sum::<usize>() / visible.len()) as u8)
}

type Image = Vec<[u8; 4]>;

/// Every layer, each with its mip levels from largest to smallest.
pub fn paint() -> Vec<Vec<Image>> {
    LAYERS
        .iter()
        .map(|&layer| {
            let pixels = (0..SIZE * SIZE).map(|i| pixel(layer, (i % SIZE) as i32, (i / SIZE) as i32));
            let mut mips = vec![pixels.collect::<Image>()];
            while mips.last().unwrap().len() > 1 {
                mips.push(halve(mips.last().unwrap()));
            }
            mips
        })
        .collect()
}

fn halve(image: &Image) -> Image {
    let size = image.len().isqrt();
    (0..size / 2 * (size / 2))
        .map(|i| {
            let (x, y) = (i % (size / 2) * 2, i / (size / 2) * 2);
            let from = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(dx, dy)| image[(y + dy) * size + x + dx]);
            // Holes in leaves close up with distance instead of dissolving the tree.
            let mut out = [0; 4];
            out[3] = from.iter().map(|p| p[3]).max().unwrap();
            let visible: Vec<_> = from.iter().filter(|p| p[3] > 0).collect();
            for c in 0..3 {
                let sum: usize = visible.iter().map(|p| p[c] as usize).sum();
                out[c] = (sum / visible.len().max(1)) as u8;
            }
            out
        })
        .collect()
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

fn pixel(layer: Layer, x: i32, y: i32) -> [u8; 4] {
    let seed = layer as u32 * 7919;
    let fine = hash01(seed, x, y);
    // Blotches two pixels across.
    let coarse = hash01(seed + 1, x / 2, y / 2);
    let speckle = (fine + coarse) / 2.0;
    let shade = |[r, g, b]: [u8; 3], light: f32| [r, g, b].map(|c| (c as f32 * light).clamp(0.0, 255.0) as u8);
    let rough = |color, amount: f32| shade(color, 1.0 - amount + 2.0 * amount * speckle);
    let dirt = || rough([112, 82, 58], 0.18);
    // A covering that hangs raggedly over the top of the dirt.
    let over_dirt = |top: Layer| {
        let [r, g, b, _] = pixel(top, x, y);
        if y < 3 + (hash01(seed + 2, x, 0) * 3.0) as i32 { [r, g, b] } else { dirt() }
    };
    let from_middle = (x as f32 - 7.5).abs().max((y as f32 - 7.5).abs());
    let log_end = |bark, wood: [u8; 3]| match from_middle {
        d if d > 7.0 => rough(bark, 0.2),
        d if d as i32 % 2 == 0 => rough(wood, 0.06),
        _ => shade(rough(wood, 0.06), 0.84),
    };
    let leaves = |color, holes: f32| if fine < holes { None } else { Some(rough(color, 0.35)) };

    if let Some(rows) = sprite(layer) {
        let letter = rows[y as usize / 2].as_bytes().get(x as usize / 2).copied().unwrap_or(b' ');
        return sprite_color(letter).map_or([0; 4], |color| {
            let [r, g, b] = rough(color, 0.08);
            [r, g, b, 255]
        });
    }

    let color = match layer {
        Planks => {
            let seam = y % 4 == 3 || x == [3, 11, 6, 14][y as usize / 4];
            let board = hash01(seed + 3, 0, y / 4);
            shade(rough([168, 130, 86], 0.07), if seam { 0.68 } else { 0.92 + 0.14 * board })
        }
        Door => {
            let handle = (12..14).contains(&x) && (7..10).contains(&y);
            let brace = y == 2 || y == 3 || y == 12 || y == 13;
            match () {
                _ if handle => [50, 46, 44],
                _ if x % 4 == 3 => rough([84, 60, 38], 0.06),
                _ if brace => rough([104, 76, 48], 0.06),
                _ => rough([134, 98, 62], 0.08),
            }
        }
        Cracks => return [0, 0, 0, cracks_when(x, y).map_or(255, |when| (when * 255.0) as u8)],
        Water => return [46, 74, 90, 175],
        Stone => {
            let streak = hash01(seed + 3, x / 5, y / 2);
            shade(rough([126, 128, 130], 0.08), 0.9 + 0.2 * streak)
        }
        Gravel => {
            let pebble = hash01(seed + 3, (x + y / 3) / 3, y / 3);
            shade(rough([132, 124, 116], 0.14), 0.75 + 0.45 * pebble)
        }
        Dirt => dirt(),
        GrassTop => rough([94, 116, 70], 0.16),
        GrassSide => over_dirt(GrassTop),
        NeedlesTop => {
            let needle = hash01(seed + 3, (x + y) / 3, x - y);
            if needle < 0.3 { rough([112, 86, 58], 0.15) } else { rough([86, 70, 50], 0.2) }
        }
        NeedlesSide => over_dirt(NeedlesTop),
        MossTop => rough([84, 102, 54], 0.28),
        MossSide => over_dirt(MossTop),
        Mud => {
            let wet = hash01(seed + 3, x / 4, y / 3);
            shade(rough([74, 58, 46], 0.1), 0.85 + 0.3 * wet)
        }
        Clay => {
            let band = hash01(seed + 3, 0, y / 3);
            shade(rough([164, 146, 140], 0.04), 0.93 + 0.12 * band)
        }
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
        SpruceLeaves => match leaves([44, 78, 56], 0.2) {
            Some(color) => color,
            None => return [0; 4],
        },
        BirchBark => {
            let mark = hash01(seed + 3, x / 4, y) < 0.16;
            if mark { rough([52, 48, 46], 0.15) } else { rough([216, 212, 202], 0.06) }
        }
        BirchEnd => log_end([206, 200, 190], [200, 172, 122]),
        BirchLeaves => match leaves([112, 132, 68], 0.26) {
            Some(color) => color,
            None => return [0; 4],
        },
        _ => unreachable!("it's a sprite"),
    };
    [color[0], color[1], color[2], 255]
}
