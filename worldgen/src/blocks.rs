//! What a mine or a forge is made of while it's built, and the things that pieces put there.

use glam::{IVec2, IVec3};
use taiga_matter::Block;
use taiga_matter::block::WAYS;
use taiga_matter::hash::{HashMap, HashSet};
use taiga_matter::noise::Random;

/// How much of the floors is rubble, and how many bricks have cracked.
const RUBBLE: f32 = 0.12;
const CRACKED: f32 = 0.25;

pub(crate) struct Blocks {
    pub seed: u32,
    pub random: Random,
    pub all: HashMap<IVec3, Block>,
    /// Where nothing is put, so that one gets in through the doorways.
    pub kept: HashSet<IVec3>,
}

impl Blocks {
    /// A whole number from one to another, both included.
    pub fn pick(&mut self, from: i32, to: i32) -> i32 {
        between(&mut self.random, from, to)
    }

    pub fn is_lucky(&mut self, chance: f32) -> bool {
        self.random.next() < chance
    }

    pub fn set(&mut self, p: IVec3, block: Block) {
        self.all.insert(p, block);
    }

    pub fn hollow(&mut self, p: IVec3) {
        self.set(p, Block::Air);
    }

    /// Put something there, unless there's already anything of the mine, like air.
    pub fn wall(&mut self, p: IVec3, block: Block) {
        self.all.entry(p).or_insert(block);
    }

    /// Put a part of a frame there, but never in the way.
    pub fn brace(&mut self, p: IVec3, block: Block) {
        if !self.is_air(p) {
            self.set(p, block);
        }
    }

    /// Put something on the floor there, or as near as there's a place, up to two blocks off.
    pub fn put_near(&mut self, p: IVec3, block: Block) -> bool {
        let mut places: Vec<_> = square(IVec2::ZERO, 2).collect();
        places.sort_by_key(|off| off.length_squared());
        places.into_iter().any(|off| self.put(p + IVec3::new(off.x, 0, off.y), block))
    }

    pub fn bricks(&mut self) -> Block {
        if self.is_lucky(CRACKED) { Block::CrackedStoneBricks } else { Block::StoneBricks }
    }

    /// What's walked on, which is this where it's still whole.
    pub fn floor(&mut self, p: IVec3, whole: Block) {
        let block = if self.is_lucky(RUBBLE) { Block::Gravel } else { whole };
        self.wall(p, block);
    }

    pub fn is_air(&self, p: IVec3) -> bool {
        self.all.get(&p) == Some(&Block::Air)
    }

    /// Put something on a floor, if nothing's there yet. Returns whether it's there now.
    pub fn put(&mut self, p: IVec3, block: Block) -> bool {
        let is_free = self.is_air(p) && !self.kept.contains(&p);
        let fits = is_free && self.all.get(&(p - IVec3::Y)).is_some_and(|b| b.is_solid() && !b.is_stairs());
        if fits {
            self.set(p, block);
        }
        fits
    }

    /// What's left of a miner.
    pub fn miner(&mut self, p: IVec3) -> bool {
        let bones = Block::bones_of(self.random.next());
        self.put(p, bones)
    }

    /// Something over something else, if there's room.
    pub fn over(&mut self, p: IVec3, block: Block) {
        if self.is_air(p) {
            self.set(p, block);
        }
    }

    /// A few blocks of something, on top of each other.
    pub fn pile(&mut self, p: IVec3, block: Block) {
        if self.put(p, block) && self.is_lucky(0.6) {
            self.over(p + IVec3::Y, block);
        }
    }

    /// This likely, with a lamp on it.
    pub fn table(&mut self, p: IVec3, lamp: f32) {
        if self.put(p, Block::DeadTable) && self.is_lucky(lamp) {
            self.over(p + IVec3::Y, Block::PaleLantern);
        }
    }

    /// One with its head there, that way from its foot.
    pub fn bed(&mut self, head: IVec3, way: IVec3) {
        let is_free = |p: IVec3| self.is_air(p) && !self.kept.contains(&p);
        if is_free(head) && is_free(head - way) && self.put(head - way, Block::of_bed(false, way)) {
            self.set(head, Block::of_bed(true, way));
        }
    }

    /// A light on a stump of a pillar.
    pub fn light(&mut self, p: IVec3) {
        if self.put(p, Block::StoneBricks) {
            self.over(p + IVec3::Y, Block::PaleLantern);
        }
    }

    /// Rubble that came down, this far out from its middle, and as high there.
    pub fn heap(&mut self, middle: IVec3, high: i32) {
        for off in square(IVec2::ZERO, high) {
            let over = high - off.abs().element_sum() + i32::from(self.is_lucky(0.3));
            for y in 0..over {
                let block = if self.is_lucky(0.7) { Block::Gravel } else { Block::Stone };
                if !self.put(middle + IVec3::new(off.x, y, off.y), block) {
                    break;
                }
            }
        }
    }

    /// A shaft of bricks for smoke, from over a roof up to this y. Its cap keeps the snow out.
    pub fn chimney(&mut self, from: IVec3, top: i32) {
        for off in square(IVec2::ZERO, 1) {
            let is_corner = off.abs() == IVec2::ONE;
            for y in from.y..=top + 1 {
                let is_open = off == IVec2::ZERO || (y == top && !is_corner);
                let block = match () {
                    _ if y > top => Block::StoneSlab,
                    _ if is_open => Block::Air,
                    _ => self.bricks(),
                };
                self.set(IVec3::new(from.x + off.x, y, from.z + off.y), block);
            }
        }
    }

    /// Where they smelted: a fire in a cube of clay, or it wouldn't get hot enough. In the middle of its sides are bellows, what
    /// the fire heats, and a door to light it through, to this side along z.
    pub fn forge(&mut self, fire: IVec3, front: i32, holds: Block) {
        for (off, up) in square(IVec2::ZERO, 1).flat_map(|off| [-1, 0, 1].map(|up| (off, up))) {
            let block = match (off.x, off.y, up) {
                (0, 0, 0) => Block::Campfire,
                (-1, 0, 0) => Block::Bellows,
                (1, 0, 0) => holds,
                (0, z, 0) if z == front => Block::ForgeDoor.put_to(IVec3::NEG_Z * front),
                _ => Block::Clay,
            };
            self.set(fire + IVec3::new(off.x, up, off.y), block);
        }
    }

    /// A frame of wood around a passage that goes this way and is three wide: posts at its sides, and a beam over it, all in what
    /// would be rock.
    pub fn frame(&mut self, p: IVec3, way: IVec3, high: i32) {
        let across = side_of(way);
        for aside in -2..=2 {
            let at = p + across * aside;
            if i32::abs(aside) == 2 {
                (0..=high).for_each(|y| self.brace(at + IVec3::Y * y, Block::DeadLog));
            } else {
                self.set(at + IVec3::Y * high, Block::DeadLog.turned(across));
            }
        }
    }
}

/// To the side of a way.
pub(crate) fn side_of(way: IVec3) -> IVec3 {
    IVec3::new(-way.z, 0, way.x)
}

pub(crate) fn between(random: &mut Random, from: i32, to: i32) -> i32 {
    (from + (random.next() * (to - from + 1) as f32) as i32).min(to)
}

/// Rails that go this way, or back.
pub(crate) fn rails_along(way: IVec3) -> Block {
    if way.x == 0 { Block::Rails } else { Block::RailsX }
}

/// Stairs of this kind that go up this way.
pub(crate) fn stairs_up(stairs: Block, way: IVec3) -> Block {
    stairs.plus(WAYS.iter().position(|w| *w == way).unwrap_or(0) as u8)
}

/// All columns that are at most this far from one along x and z.
pub(crate) fn square(middle: IVec2, half: i32) -> impl Iterator<Item = IVec2> + Clone {
    (-half..=half).flat_map(move |x| (-half..=half).map(move |z| middle + IVec2::new(x, z)))
}
