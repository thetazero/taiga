//! Where daylight, firelight and pale light reach.

use glam::{IVec3, Vec3};
use std::sync::{Arc, LazyLock};
use taiga_sim::block::Hue;
use taiga_sim::chunk::{HEIGHT, SIZE, all_columns, nth_column};
use taiga_sim::hash::HashMap;
use taiga_sim::places::Places;
use taiga_sim::{Block, Chunk, ChunkPos, shape};

/// How bright it is at a fire or under the open sky. It's less by `STEP` for each block from there, or
/// `DIAGONAL` for one across an edge, so it reaches 12 blocks: not past the chunks around a chunk.
const FULL: u8 = 39;
/// How far that is, in blocks, at most.
pub const REACH: i32 = 13;
const STEP: u8 = 3;
const DIAGONAL: u8 = 4;
/// The same, inside of leaves.
const LEAVES: u8 = 9;
/// The same, into a window.
const WINDOW: u8 = 4;

const WIDTH: i32 = 3 * SIZE;
const ALL: u64 = (1 << WIDTH) - 1;

#[derive(Clone, Copy, PartialEq)]
enum Cell {
    Clear,
    /// Light gets in, but not through: they can be a wall.
    Leaves,
    /// Light gets through, but less of it.
    Window,
    /// Stairs, a slab or a shut trapdoor. Light gets through what they leave open. These are the eighths that they fill.
    Cut(u8),
    Opaque,
}

impl Cell {
    /// Whether light goes on to another cell that's on a side, as in `Light::sides`.
    fn opens_to(self, other: Self, side: usize) -> bool {
        let open = |cell: Cell| if let Cell::Cut(filled) = cell { !filled } else { !0 };
        // Those at this end along x, y or z, next to those at the other end of the next cell.
        let (far, apart) = [(0b1010_1010, 1), (0b1100_1100, 2), (0b1111_0000, 4)][side / 2];
        match side % 2 {
            0 => (open(self) & far) >> apart & open(other) != 0,
            _ => (open(other) & far) >> apart & open(self) != 0,
        }
    }

    /// What a block is, by itself, and how bright a light is in it.
    #[inline]
    fn with_glow(block: Block) -> (Self, u8) {
        // It's asked for every block around each chunk that's drawn.
        static ALL: LazyLock<Vec<(Cell, u8)>> = LazyLock::new(|| {
            // Light is squared when it's drawn.
            let glow = |block: Block| (f32::from(FULL) * block.glow().sqrt()) as u8;
            Block::ALL.iter().map(|&block| (Cell::of(block), glow(block))).collect()
        });
        ALL[block as usize]
    }

    fn of(block: Block) -> Self {
        match block {
            _ if block.in_spruce() == Block::Window => Cell::Window,
            _ if block.is_leaves() => Cell::Leaves,
            _ if is_cut(block) => Cell::Cut(filled(block)),
            _ if block.blocks_light() => Cell::Opaque,
            _ => Cell::Clear,
        }
    }
}

/// The bit of an eighth of a cell, which is 0 or 1 along x, y and z.
pub fn eighth(at: IVec3) -> u8 {
    1 << (at.x + 2 * at.y + 4 * at.z)
}

/// Which eighths of its cell a block keeps light out of: all, none, or some if it's cut. Stairs that turn a corner fill
/// others: see `Light::filled`.
fn filled(block: Block) -> u8 {
    static ALL: LazyLock<Vec<u8>> =
        LazyLock::new(|| Block::ALL.iter().map(|&block| find_filled(block, |_| Block::Air)).collect());
    ALL[block as usize]
}

/// Whether it's stairs, a slab or a shut trapdoor.
pub fn is_cut(block: Block) -> bool {
    !matches!(filled(block), 0 | u8::MAX)
}

/// `next` is the block that's some way from it.
fn find_filled(block: Block, next: impl Fn(IVec3) -> Block) -> u8 {
    if block.is_shut_trapdoor() {
        // Like an upper slab, though it's thinner.
        return find_filled(Block::TopSlab, next);
    }
    if !block.is_cut() {
        return if block.blocks_light() { !0 } else { 0 };
    }
    let parts = shape::parts(block, IVec3::ZERO, next);
    let eighths = (0..8).map(|i| IVec3::new(i & 1, i >> 1 & 1, i >> 2));
    let is_filled = |at: &IVec3| {
        let middle = at.as_vec3() / 2.0 + 0.25;
        parts.iter().any(|part| middle.cmpgt(part.min).all() && middle.cmplt(part.max).all())
    };
    eighths.filter(is_filled).map(eighth).sum()
}

/// How many steps there are from the color of firelight to that of pale light: half a byte.
pub const HUES: u8 = 15;

/// How much daylight, firelight and pale light there is, each 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Level {
    pub sky: f32,
    pub fire: f32,
    pub pale: f32,
}

impl Level {
    pub const DARK: Self = Self { sky: 0.0, fire: 0.0, pale: 0.0 };
    pub const OUTDOORS: Self = Self { sky: 1.0, ..Self::DARK };
    /// In a fire.
    pub const FIRE: Self = Self { fire: 1.0, ..Self::DARK };
    /// In a pale lantern.
    pub const PALE: Self = Self { pale: 1.0, ..Self::DARK };

    /// Each of them, of two.
    pub fn with(self, other: Self, both: impl Fn(f32, f32) -> f32) -> Self {
        let (sky, fire) = (both(self.sky, other.sky), both(self.fire, other.fire));
        Self { sky, fire, pale: both(self.pale, other.pale) }
    }

    /// Some of the way from this to another, 0 to 1.
    pub fn towards(self, other: Self, far: f32) -> Self {
        self.with(other, |a, b| a + (b - a) * far)
    }

    /// As vertices have it.
    pub fn bytes(self) -> [u8; 4] {
        let [lamps, hue] = self.lamps();
        [(self.sky * 255.0) as u8, lamps, 0, hue]
    }

    /// How bright firelight or pale light is, whichever is brighter, 0 to 255. Then which of them there is, 0 to
    /// `HUES`: only firelight, as much of both halfway, or only pale light. `lamps_of` in the shader is the inverse.
    pub fn lamps(self) -> [u8; 2] {
        let (fire, pale) = (self.fire, self.pale);
        let hue = match pale {
            0.0 => 0.0,
            _ if pale < fire => 0.5 * pale / fire,
            _ => 1.0 - 0.5 * fire / pale,
        };
        [(fire.max(pale) * 255.0) as u8, (hue * f32::from(HUES)).round() as u8]
    }
}

/// The light in a chunk and the eight around it. Only right in the middle one, and next to it.
#[derive(Default)]
pub struct Light {
    /// Everything higher up is under the open sky.
    height: i32,
    sky: Vec<u8>,
    fire: Vec<u8>,
    /// Empty if there's none at all, as nearly everywhere.
    pale: Vec<u8>,
    /// Whether there's anything that's cut.
    pub has_cut: bool,
    /// What stairs that turn a corner fill, relative to the middle chunk.
    corners: Places<IVec3, u8>,
}

/// Which of the nine chunks a column is in, and where in there.
fn column(chunks: &[Arc<Chunk>; 9], x: i32, z: i32) -> (&Arc<Chunk>, i32, i32) {
    (&chunks[(x / SIZE * 3 + z / SIZE) as usize], x % SIZE, z % SIZE)
}

impl Light {
    /// `chunks` are in order of x, then z.
    pub fn new(chunks: &[Arc<Chunk>; 9]) -> Self {
        let columns = || (0..WIDTH).flat_map(|x| (0..WIDTH).map(move |z| (x, z)));
        let column = |x: i32, z: i32| column(chunks, x, z);
        let top = |(x, z)| {
            let (chunk, x, z) = column(x, z);
            chunk.top(x, z)
        };
        let height = (columns().map(top).max().unwrap_or(0) + 4).min(HEIGHT);
        let count = (WIDTH * WIDTH * height) as usize;
        let mut light = Self { height, sky: vec![0; count], fire: vec![0; count], ..Self::default() };

        let mut cells = Vec::with_capacity(count);
        let (mut fires, mut pales) = (Vec::new(), Vec::new());
        for (at_x, at_z) in columns() {
            let (chunk, x, z) = column(at_x, at_z);
            let above = std::iter::repeat(&Block::Air);
            for (y, &block) in (0..height).zip(chunk.column(x, z).iter().chain(above)) {
                let (mut cell, glow) = Cell::with_glow(block);
                if glow > 0 {
                    let sources = if block.hue() == Hue::Pale { &mut pales } else { &mut fires };
                    sources.push((cells.len(), glow));
                }
                if let Cell::Cut(alone) = &mut cell {
                    *alone = light.cut(chunks, IVec3::new(at_x, y, at_z), block);
                }
                cells.push(cell);
            }
        }
        light.find_sky(&cells);
        // The outermost cells stop light, so that it stays in bounds.
        for (x, z) in columns() {
            let at = light.index(x, 0, z);
            if x == 0 || z == 0 || x == WIDTH - 1 || z == WIDTH - 1 {
                cells[at..at + height as usize].fill(Cell::Opaque);
            }
            cells[at] = Cell::Opaque;
            cells[at + height as usize - 1] = Cell::Opaque;
        }
        if !pales.is_empty() {
            light.pale = vec![0; count];
        }
        let dark = |at: usize| cells[at] != Cell::Opaque && light.sky[at] == 0;
        let sides = light.sides();
        let edges = (0..count)
            .filter(|&at| light.sky[at] > 0 && cells[at] == Cell::Clear)
            .filter(|&at| sides.iter().any(|side| dark(at.wrapping_add_signed(*side))))
            .collect();
        spread(&mut light.sky, &cells, sides, edges);
        for (levels, sources) in [(&mut light.fire, fires), (&mut light.pale, pales)] {
            let clear: Vec<_> = sources.into_iter().filter(|&(at, _)| cells[at] == Cell::Clear).collect();
            clear.iter().for_each(|&(at, glow)| levels[at] = glow);
            spread(levels, &cells, sides, clear.into_iter().map(|(at, _)| at).collect());
        }
        light
    }

    /// For tests of shapes, where it doesn't matter how bright it is: that takes long to find.
    #[cfg(test)]
    pub fn unlit(chunks: &[Arc<Chunk>; 9]) -> Self {
        let mut light = Self::default();
        // Most are the same empty one.
        let mut without: Option<&Arc<Chunk>> = None;
        for (chunk, corner) in chunks.iter().zip((0..9).map(|i| IVec3::new(i / 3, 0, i % 3) * SIZE)) {
            if without.is_some_and(|other| Arc::ptr_eq(chunk, other)) {
                continue;
            }
            let mut has_cut = false;
            for (x, z) in (0..SIZE).flat_map(|x| (0..SIZE).map(move |z| (x, z))) {
                for (y, &block) in (0..).zip(chunk.under_sky(x, z)).filter(|(_, block)| is_cut(**block)) {
                    has_cut = true;
                    light.cut(chunks, corner + IVec3::new(x, y, z), block);
                }
            }
            if !has_cut {
                without = Some(chunk);
            }
        }
        light
    }

    /// Take in something that's cut, from the corner of all chunks. Returns which eighths of its cell it fills there.
    fn cut(&mut self, chunks: &[Arc<Chunk>; 9], p: IVec3, block: Block) -> u8 {
        let get = |p: IVec3| {
            if !(0..WIDTH).contains(&p.x) || !(0..WIDTH).contains(&p.z) || !(0..HEIGHT).contains(&p.y) {
                return Block::Air;
            }
            let (chunk, x, z) = column(chunks, p.x, p.z);
            chunk.get(x, p.y, z)
        };
        self.cut_at(p - IVec3::new(SIZE, 0, SIZE), block, |to| get(p + to))
    }

    /// The same, from the corner of the middle chunk. `next` is the block that's some way from it.
    pub fn cut_at(&mut self, p: IVec3, block: Block, next: impl Fn(IVec3) -> Block) -> u8 {
        self.has_cut = true;
        let filled = find_filled(block, next);
        if filled != self::filled(block) {
            self.corners.insert(p, filled);
        }
        filled
    }

    fn index(&self, x: i32, y: i32, z: i32) -> usize {
        ((x * WIDTH + z) * self.height + y) as usize
    }

    /// How far apart cells next to each other are: along x, y and z, both ways.
    fn sides(&self) -> [isize; 6] {
        let (x, z) = ((WIDTH * self.height) as isize, self.height as isize);
        [x, -x, 1, -1, z, -z]
    }

    /// Light the cells that are under the open sky. Deep in a hole, it's too small a part of the sky to count.
    fn find_sky(&mut self, cells: &[Cell]) {
        let directions = || (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))).filter(|&d| d != (0, 0));
        // For eight directions that slant upwards, where the sky is seen: by x, a bit for each z.
        let mut slanted = [[ALL; WIDTH as usize]; 8];
        // The same, straight up.
        let mut above = [ALL; WIDTH as usize];
        for y in (0..self.height).rev() {
            if above == [0; WIDTH as usize] {
                break;
            }
            let (mut clear, mut not_opaque) = ([0u64; WIDTH as usize], [0u64; WIDTH as usize]);
            for x in 0..WIDTH {
                for z in 0..WIDTH {
                    let cell = cells[self.index(x, y, z)];
                    clear[x as usize] |= u64::from(cell == Cell::Clear) << z;
                    // Leaves don't count here, or it would be dark between trees.
                    not_opaque[x as usize] |= u64::from(!matches!(cell, Cell::Opaque | Cell::Cut(_))) << z;
                }
            }
            let mut any = [0; WIDTH as usize];
            for (seen, (dx, dz)) in slanted.iter_mut().zip(directions()) {
                *seen = std::array::from_fn(|x| {
                    let next = usize::try_from(x as i32 + dx).ok().and_then(|x| seen.get(x)).copied().unwrap_or(ALL);
                    let shifted = match dz {
                        1 => next >> 1 | 1 << (WIDTH - 1),
                        -1 => (next << 1 | 1) & ALL,
                        _ => next,
                    };
                    shifted & not_opaque[x]
                });
                for (any, seen) in any.iter_mut().zip(seen) {
                    *any |= *seen;
                }
            }
            for x in 0..WIDTH {
                above[x as usize] &= clear[x as usize];
                let mut lit = above[x as usize] & any[x as usize];
                while lit != 0 {
                    let at = self.index(x, y, lit.trailing_zeros() as i32);
                    self.sky[at] = FULL;
                    lit &= lit - 1;
                }
            }
        }
    }

    /// The light in a cell, relative to the middle chunk.
    pub fn get(&self, p: IVec3) -> Level {
        if p.y >= self.height {
            return Level::OUTDOORS;
        }
        if p.y < 0 {
            return Level::DARK;
        }
        let at = self.index(p.x + SIZE, p.y, p.z + SIZE);
        let part = |level: u8| f32::from(level) / f32::from(FULL);
        let pale = self.pale.get(at).map_or(0.0, |&level| part(level));
        Level { sky: part(self.sky[at]), fire: part(self.fire[at]), pale }
    }

    /// Which eighths of its cell a block keeps light out of, where it is.
    pub fn filled(&self, p: IVec3, block: Block) -> u8 {
        let alone = filled(block);
        if matches!(alone, 0 | u8::MAX) { alone } else { self.corners.get(&p).copied().unwrap_or(alone) }
    }

    /// What to keep of it: the middle chunk.
    pub fn middle(&self) -> ChunkLight {
        let columns = all_columns();
        let cells = columns.flat_map(|(x, z)| (0..self.height).map(move |y| IVec3::new(x, y, z)));
        let part = |level: f32| (level * 15.0).round() as u8;
        let mut pale = Vec::new();
        if !self.pale.is_empty() {
            pale.extend(cells.clone().map(|p| part(self.get(p).pale)));
            // It may all be in the chunks around it.
            if pale.iter().all(|&level| level == 0) {
                pale = Vec::new();
            }
        }
        let pack = |level: Level| part(level.sky) | part(level.fire) << 4;
        ChunkLight { height: self.height, levels: cells.map(|p| pack(self.get(p))).collect(), pale }
    }
}

/// Spread light from `sources`, which already have theirs.
fn spread(levels: &mut [u8], cells: &[Cell], sides: [isize; 6], sources: Vec<usize>) {
    // Where each level of light goes on from. The brightest go first, so each cell mostly goes once.
    let mut from: [Vec<usize>; FULL as usize + 1] = std::array::from_fn(|_| Vec::new());
    for at in sources {
        from[levels[at] as usize].push(at);
    }
    for level in (STEP + 1..=FULL).rev() {
        while let Some(at) = from[level as usize].pop() {
            if levels[at] != level {
                continue;
            }
            let mut reach = |to: usize, loss: u8| {
                let left = level.saturating_sub(loss);
                if left > levels[to] {
                    levels[to] = left;
                    from[left as usize].push(to);
                }
            };
            let step = |side: isize| at.wrapping_add_signed(side);
            let clear = sides.map(|side| cells[step(side)] == Cell::Clear && cells[at] == Cell::Clear);
            for (i, side) in sides.into_iter().enumerate() {
                let next = cells[step(side)];
                if !cells[at].opens_to(next, i) {
                    continue;
                }
                match next {
                    // Up or down into one, it's as bright as it would be on a whole block.
                    Cell::Cut(_) if cells[at] != Cell::Leaves => reach(step(side), if i / 2 == 1 { 0 } else { STEP }),
                    Cell::Clear if cells[at] != Cell::Leaves => reach(step(side), STEP),
                    Cell::Leaves => reach(step(side), LEAVES),
                    // Not out of leaves, which can be a wall.
                    Cell::Window if cells[at] != Cell::Leaves => reach(step(side), WINDOW),
                    _ => {}
                }
            }
            // Around no corners, and not through where two walls meet.
            for a in 0..6 {
                for b in (a / 2 + 1) * 2..6 {
                    let to = step(sides[a] + sides[b]);
                    if clear[a] && clear[b] && cells[to] == Cell::Clear {
                        reach(to, DIAGONAL);
                    }
                }
            }
        }
    }
}

/// The light in one chunk: daylight and firelight, 0 to 15, in a byte, and pale light, if there's any.
#[derive(Clone, Default)]
pub struct ChunkLight {
    height: i32,
    levels: Vec<u8>,
    pale: Vec<u8>,
}

/// The light in every chunk that's drawn.
#[derive(Default)]
pub struct Lights(pub HashMap<ChunkPos, ChunkLight>);

impl Lights {
    pub fn at(&self, p: Vec3) -> Level {
        let p = p.floor().as_ivec3();
        match self.0.get(&ChunkPos::of_block(p.x, p.z)) {
            Some(chunk) if (0..chunk.height).contains(&p.y) => {
                let at = nth_column(p.x, p.z) * chunk.height as usize + p.y as usize;
                let part = |level: u8| f32::from(level) / 15.0;
                let (packed, pale) = (chunk.levels[at], chunk.pale.get(at).copied().unwrap_or(0));
                Level { sky: part(packed & 15), fire: part(packed >> 4), pale: part(pale) }
            }
            _ => Level::OUTDOORS,
        }
    }

    /// Whether there's pale light anywhere.
    pub fn has_pale(&self) -> bool {
        self.0.values().any(|chunk| !chunk.pale.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use taiga_sim::FLAT_SIDES;

    const GROUND: i32 = 40;

    /// The light around a middle chunk that `build` changed, on level ground.
    fn light(build: impl FnOnce(&mut Chunk)) -> Light {
        let mut flat = Chunk::default();
        for (x, z) in all_columns() {
            (0..=GROUND).for_each(|y| flat.set(x, y, z, Block::Dirt));
        }
        let mut middle = flat.clone();
        build(&mut middle);
        let mut chunks: [Arc<Chunk>; 9] = std::array::from_fn(|_| Arc::new(flat.clone()));
        chunks[4] = Arc::new(middle);
        Light::new(&chunks)
    }

    /// A room around (7, GROUND + 2, 7).
    fn room(chunk: &mut Chunk, wall: Block) {
        for (x, z) in (4..=10).flat_map(|x| (4..=10).map(move |z| (x, z))) {
            for y in GROUND + 1..=GROUND + 4 {
                let inside = (5..10).contains(&x) && (5..10).contains(&z) && y < GROUND + 4;
                chunk.set(x, y, z, if inside { Block::Air } else { wall });
            }
        }
    }

    fn above_ground(x: i32, y: i32, z: i32) -> IVec3 {
        IVec3::new(x, GROUND + y, z)
    }

    #[test]
    fn sealed_rooms_are_dark() {
        for wall in [Block::Planks, Block::SpruceLeaves, Block::Snow] {
            let light = light(|c| room(c, wall));
            assert_eq!(light.get(above_ground(7, 2, 7)).sky, 0.0, "in {wall:?}");
            assert_eq!(light.get(above_ground(2, 1, 7)).sky, 1.0);
        }
    }

    #[test]
    fn daylight_fades_from_a_doorway() {
        let door = |block| {
            light(move |c| {
                room(c, Block::Planks);
                (1..=2).for_each(|y| c.set(4, GROUND + y, 7, block));
            })
        };
        let open = door(Block::OpenDoor);
        let inside: Vec<_> = (4..10).map(|x| open.get(above_ground(x, 1, 7)).sky).collect();
        assert!(inside.is_sorted_by(|a, b| a > b) && inside[5] > 0.0, "{inside:?}");
        assert_eq!(door(Block::Door).get(above_ground(5, 1, 7)).sky, 0.0);
    }

    #[test]
    fn windows_let_some_light_in_and_out() {
        let inside = |block| {
            let light = light(move |c| {
                room(c, Block::Planks);
                c.set(4, GROUND + 2, 7, block);
            });
            light.get(above_ground(7, 2, 7)).sky
        };
        assert!(inside(Block::Window) > 0.4);
        assert!(inside(Block::Window) < inside(Block::Air));
        assert_eq!(inside(Block::Glass), inside(Block::Air));

        let lit = light(|c| {
            room(c, Block::Planks);
            c.set(7, GROUND + 1, 7, Block::LitCampfire);
            c.set(4, GROUND + 2, 7, Block::Window);
        });
        assert!(lit.get(above_ground(3, 2, 7)).fire > 0.4);
        // Not through a wall of leaves behind one.
        let covered = light(|c| {
            room(c, Block::Planks);
            c.set(4, GROUND + 2, 7, Block::Window);
            c.set(3, GROUND + 2, 7, Block::SpruceLeaves);
        });
        assert_eq!(covered.get(above_ground(5, 2, 7)).sky, 0.0);
    }

    #[test]
    fn rooms_look_lit_under_the_roofs_that_plants_and_heat_get_sun_through() {
        for roof in [Block::Glass, Block::Window, Block::IceBlock, Block::Fence, Block::Planks, Block::PackedSnow] {
            let light = light(|c| {
                room(c, Block::Planks);
                (5..10).for_each(|x| (5..10).for_each(|z| c.set(x, GROUND + 4, z, roof)));
            });
            assert_eq!(light.get(above_ground(7, 1, 7)).sky > 0.5, roof.lets_daylight_by(), "{roof:?}");
        }
    }

    #[test]
    fn firelight_stays_in_unless_theres_a_way_out() {
        let house = |open: bool| {
            light(move |c| {
                room(c, Block::Planks);
                c.set(7, GROUND + 1, 7, Block::LitCampfire);
                if open {
                    c.set(4, GROUND + 1, 7, Block::Air);
                }
            })
        };
        assert!(house(false).get(above_ground(9, 1, 9)).fire > 0.5);
        for out in [above_ground(3, 1, 7), above_ground(11, 1, 7), above_ground(7, 5, 7), above_ground(3, 1, 3)] {
            assert_eq!(house(false).get(out).fire, 0.0);
        }
        assert!(house(true).get(above_ground(2, 1, 7)).fire > 0.4);
        // From around the house, it's hardly there.
        assert!(house(true).get(above_ground(11, 1, 7)).fire < 0.1);
    }

    /// Stairs and slabs, one of each shape: light goes by nothing else.
    fn cut_shapes() -> impl Iterator<Item = Block> {
        let first = |b: &Block| Block::ALL.iter().copied().find(|a| a.is_cut() && filled(*a) == filled(*b));
        Block::ALL.iter().copied().filter(move |b| b.is_cut() && first(b) == Some(*b))
    }

    /// Light gets by stairs and slabs where they're open, and not through where they aren't.
    #[test]
    fn stairs_and_slabs_let_light_by() {
        assert_eq!(cut_shapes().count(), 10);
        for block in cut_shapes() {
            // As a roof.
            let roof = light(|c| {
                room(c, Block::Planks);
                (5..10).for_each(|x| (5..10).for_each(|z| c.set(x, GROUND + 4, z, block)));
            });
            assert_eq!(roof.get(above_ground(7, 2, 7)).sky, 0.0, "under {block:?}");
            // In a doorway that's a block high, with the sky right outside.
            for out in FLAT_SIDES {
                let door = IVec3::new(7, 1, 7) + out * 3;
                let light = light(|c| {
                    room(c, Block::Planks);
                    c.set(door.x, GROUND + door.y, door.z, block);
                });
                let inside = light.get(above_ground(door.x, 1, door.z) - out).sky;
                // Along stairs there's no way through only from or to their high side.
                let closed = block.stairs().is_some_and(|stairs| stairs.way.abs() == out.abs());
                assert_eq!(inside > 0.8, !closed, "{block:?} to {out}: {inside}");
                assert_eq!(inside == 0.0, closed, "{block:?} to {out}: {inside}");
            }
        }
    }

    /// Straight stairs close a doorway on their high side, but ones that turn a corner are low on a part of it.
    #[test]
    fn light_gets_by_where_stairs_turn_a_corner() {
        for block in cut_shapes().filter(|b| b.is_stairs()) {
            let way = block.stairs().unwrap().way;
            // The stairs are in a doorway that's a block high, and go up to the outside.
            let door = IVec3::new(7, 1, 7) + way * 3;
            let inside = |outside: Block| {
                let light = light(|c| {
                    room(c, Block::Planks);
                    let next = door + way;
                    c.set(door.x, GROUND + door.y, door.z, block);
                    c.set(next.x, GROUND + next.y, next.z, outside);
                });
                let p = door - way;
                light.get(above_ground(p.x, p.y, p.z)).sky
            };
            assert_eq!(inside(Block::Air), 0.0, "{block:?}");
            let turned = inside(block.put_to(way.cross(IVec3::Y)));
            assert!(turned > 0.7, "{block:?}: {turned}");
        }
    }

    /// Under the sky or by a fire, they're as bright as the air on a whole block.
    #[test]
    fn stairs_and_low_slabs_are_as_bright_as_whole_blocks() {
        for block in cut_shapes().filter(|b| b.has_step()) {
            let light = light(|c| {
                room(c, Block::Planks);
                c.set(7, GROUND + 2, 7, Block::LitCampfire);
                c.set(9, GROUND + 1, 7, block);
                c.set(1, GROUND + 1, 1, block);
            });
            assert_eq!(light.get(above_ground(1, 1, 1)).sky, 1.0, "{block:?}");
            let (here, above) = (light.get(above_ground(9, 1, 7)).fire, light.get(above_ground(9, 2, 7)).fire);
            assert!(here >= above && above > 0.5, "{block:?}: {here}, {above}");
        }
    }

    #[test]
    fn pale_light_spreads_apart_from_firelight() {
        let lit = |blocks: &'static [(i32, Block)]| {
            light(move |c| {
                room(c, Block::Planks);
                blocks.iter().for_each(|&(x, block)| c.set(x, GROUND + 1, 7, block));
            })
        };
        let at = |light: &Light, x: i32| light.get(above_ground(x, 1, 7));
        let (pale, fire) = (lit(&[(5, Block::PaleLantern)]), lit(&[(9, Block::LitCampfire)]));
        let both = lit(&[(5, Block::PaleLantern), (9, Block::LitCampfire)]);
        assert!(at(&pale, 6).pale > at(&pale, 8).pale && at(&pale, 8).pale > 0.0 && at(&pale, 8).fire == 0.0);
        assert!(at(&fire, 8).fire > 0.0 && at(&fire, 8).pale == 0.0);
        let mixed = Level { pale: at(&pale, 7).pale, ..at(&fire, 7) };
        assert_eq!(at(&both, 7), mixed);

        let kept = Lights([(ChunkPos::new(0, 0), both.middle())].into_iter().collect());
        let found = kept.at(above_ground(7, 1, 7).as_vec3() + 0.5);
        assert!((found.pale - mixed.pale).abs() < 0.04 && (found.fire - mixed.fire).abs() < 0.04, "{found:?}");
        assert!(kept.has_pale() && fire.middle().pale.is_empty());
    }

    #[test]
    fn vertices_tell_apart_firelight_and_pale_light() {
        let lamps = |fire: f32, pale: f32| Level { sky: 0.0, fire, pale }.lamps();
        assert_eq!([lamps(0.0, 0.0), lamps(1.0, 0.0), lamps(0.0, 1.0)], [[0, 0], [255, 0], [255, HUES]]);
        // As in the shader.
        let back = |[lamps, hue]: [u8; 2]| {
            let (lamps, hue) = (f32::from(lamps) / 255.0, f32::from(hue) / f32::from(HUES));
            [2.0 - 2.0 * hue, 2.0 * hue].map(|part| lamps * part.min(1.0))
        };
        for (fire, pale) in [(0.8, 0.2), (0.5, 0.5), (0.1, 0.6)] {
            let [f, p] = back(lamps(fire, pale));
            assert!((f - fire).abs() < 0.05 && (p - pale).abs() < 0.05, "{fire}, {pale}: {f}, {p}");
        }
    }

    #[test]
    fn deep_holes_are_dark() {
        let light = light(|c| (GROUND - 20..=GROUND).for_each(|y| c.set(7, y, 7, Block::Air)));
        let down: Vec<_> = (0..20).map(|y| light.get(above_ground(7, -y, 7)).sky).collect();
        assert_eq!(down[0], 1.0);
        assert!(down.is_sorted_by(|a, b| a >= b));
        assert_eq!(down[16], 0.0);
    }

    #[test]
    fn wide_pits_are_bright() {
        let light = light(|c| {
            for (x, z) in all_columns() {
                (GROUND - 4..=GROUND).for_each(|y| c.set(x, y, z, Block::Air));
            }
        });
        assert_eq!(light.get(above_ground(8, -4, 8)).sky, 1.0);
    }

    #[test]
    fn neighbors_agree_on_the_light_between_them() {
        let mut world = taiga_sim::made::world(1, 4);
        world.prepare(0, 0);
        world.prepare(-SIZE, 0);
        let around = |x: i32, z: i32| {
            std::array::from_fn(|i| {
                world.chunk(ChunkPos::new(x + i as i32 / 3 - 1, z + i as i32 % 3 - 1)).unwrap().clone()
            })
        };
        let (a, b) = (Light::new(&around(-1, 0)), Light::new(&around(0, 0)));
        for (y, z) in (0..HEIGHT).flat_map(|y| (0..SIZE).map(move |z| (y, z))) {
            let p = IVec3::new(0, y, z);
            assert_eq!(a.get(p + IVec3::X * SIZE), b.get(p));
        }
    }
}
