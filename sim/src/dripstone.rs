//! Stalactites, which hang from the ceilings of caves, and the stalagmites under them, where what drips down lands. Both taper
//! towards their tip: how thick one is somewhere follows from how far that is from there, so one that's broken off is
//! pointed again.

use crate::Block;
use crate::noise::{mix, noise_over, place_hash01, smoothstep};
use crate::shape::Part;
use glam::{IVec3, Vec3};

/// The big ones are kept apart by having at most one per square cell this wide, with small ones right around it.
const CELL: i32 = 4;
/// How many of those cells have one, and how many columns a small one, where the most drips.
const BIG: f32 = 0.65;
const SMALL: f32 = 0.2;
/// And how many of those there are where the least does.
const DRY: f32 = 0.3;
/// How much of the room the longest stalactites and stalagmites take up, and how many blocks at most.
const HANGS: (f32, f32) = (0.55, 7.0);
const STANDS: (f32, f32) = (0.35, 4.0);
/// How many stalactites have a stalagmite under them.
const UNDER: f32 = 0.65;
/// Where the steps that one gets thinner by end, from its foot, in each cell. Not level with any layers of snow, which would
/// flicker.
const STEPS: [f32; 5] = [0.0, 0.3, 0.56, 0.81, 1.0];
/// How far its tip is from the foot of the cell that it's in.
const TIPS: [f32; 3] = [0.69, 0.81, 0.92];
/// How far its sides are from its middle, at most.
const THICKEST: f32 = 0.46;
/// How many cells from its tip it's surely that thick.
const LONGEST: i32 = 5;

impl Block {
    pub fn is_dripstone(self) -> bool {
        matches!(self, Block::Stalagmite | Block::Stalactite)
    }
}

/// How far the sides of one are from its middle, this far from its tip. Stalagmites are blunter.
fn radius(block: Block, from_tip: f32) -> f32 {
    let (tip, widens) = if block == Block::Stalagmite { (0.12, 0.13) } else { (0.06, 0.12) };
    (tip + widens * from_tip).min(THICKEST)
}

/// Its parts in a cell. `next` is the block that's some way from that.
pub(crate) fn parts(block: Block, at: IVec3, next: impl Fn(IVec3) -> Block) -> Vec<Part> {
    let to_tip = if block == Block::Stalagmite { IVec3::Y } else { IVec3::NEG_Y };
    let beyond = (1..LONGEST).take_while(|&i| next(to_tip * i) == block).count();
    let random = |salt: u32| place_hash01(0xD41 ^ salt << 12, at.x, at.z);
    let tip = TIPS[(random(0) * TIPS.len() as f32) as usize];
    let end = if beyond > 0 { 1.0 } else { tip };
    let aside = [random(1), random(2)].map(|r| (r - 0.5) * 0.2);
    // Not quite up to the ceiling, where snow around it ends too.
    let is_foot = next(-to_tip) != block;
    let start = if is_foot && block == Block::Stalactite { 0.003 } else { 0.0 };
    let part = |step: &[f32]| {
        let (from, to) = (step[0].max(start), step[1].min(end));
        let wide = radius(block, beyond as f32 + tip - (from + to) / 2.0);
        let [x, z] = aside.map(|a| 0.5 + a.clamp(wide - THICKEST, THICKEST - wide));
        let (low, high) = if block == Block::Stalagmite { (from, to) } else { (1.0 - to, 1.0 - from) };
        Part::new(Vec3::new(x - wide, low, z - wide), Vec3::new(x + wide, high, z + wide))
    };
    STEPS.windows(2).filter(|step| step[0] < end).map(part).collect()
}

/// How much drips in a column of a cave: how long a stalactite is there, from 0, where there's none, to 1.
pub(crate) fn drips(seed: u32, (x, z): (i32, i32)) -> f32 {
    let wet = mix([DRY, 1.0], smoothstep(-0.3, 0.3, noise_over(seed ^ 0xD21, x as f32, z as f32, 13.0)));
    let here = |salt: u32| place_hash01(seed ^ 0xD22 ^ (salt << 12), x, z);
    let small = if here(0) < SMALL * wet { mix([0.1, 0.45], here(1)) } else { 0.0 };
    let cell = (x.div_euclid(CELL) * CELL, z.div_euclid(CELL) * CELL);
    let random = |salt: u32| place_hash01(seed ^ 0xD23 ^ (salt << 12), cell.0, cell.1);
    if random(0) >= BIG * wet {
        return small;
    }
    let middle = [random(1), random(2)].map(|r| 1 + (r * (CELL - 2) as f32) as i32);
    let long = mix([0.45, 1.0], random(3));
    match (x - cell.0 - middle[0]).abs() + (z - cell.1 - middle[1]).abs() {
        0 => long,
        1 => small.max(0.5 * long * here(2)),
        _ => small,
    }
}

/// How high a stalagmite stands on the floor of a column with this much room, if there's space for one, and how far down a
/// stalactite hangs. `lying` is what would be on the floor: none stands where fungi grow, as beetles live on those. They never meet: so thin a pillar would be crushed. And over where one can walk, there's still this much room.
pub(crate) fn grown(
    seed: u32,
    (x, z): (i32, i32),
    room: i32,
    (stands, lying): (bool, Option<Block>),
    clear: i32,
) -> [i32; 2] {
    let drips = drips(seed, (x, z));
    let long = |(share, most): (f32, f32)| (drips * (share * room as f32).min(most)).round() as i32;
    let has_both = stands && lying != Some(Block::CaveFungus) && place_hash01(seed ^ 0xD24, x, z) < UNDER;
    let up = if has_both { long(STANDS) } else { 0 };
    let most = if up > 0 { room - up - 1 } else { room - clear };
    let down = if drips > 0.0 { long(HANGS).max(1) } else { 0 };
    [up, down.min(most).max(0)]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stalactite or stalagmite of so many blocks, from its tip.
    fn whole(block: Block, long: i32) -> Vec<Vec<Part>> {
        let to_tip = if block == Block::Stalagmite { 1 } else { -1 };
        let next = |i: i32| move |to: IVec3| if (0..long).contains(&(i - to.y * to_tip)) { block } else { Block::Air };
        (0..long).map(|i| parts(block, IVec3::new(3, 9, 4), next(i))).collect()
    }

    #[test]
    fn they_taper_to_their_tip_and_touch_what_they_are_on() {
        let wide = |part: &Part| part.max.x - part.min.x;
        for block in [Block::Stalagmite, Block::Stalactite] {
            let cells = whole(block, 6);
            let from_foot: Vec<_> = cells.iter().rev().flatten().map(wide).collect();
            assert!(from_foot.is_sorted_by(|a, b| a >= b), "{block:?}: {from_foot:?}");
            assert!(from_foot[0] > 0.8 && *from_foot.last().unwrap() < 0.35, "{block:?}: {from_foot:?}");
            let foot = cells.last().unwrap();
            let low = foot.iter().map(|p| p.min.y).fold(1.0, f32::min);
            let high = foot.iter().map(|p| p.max.y).fold(0.0, f32::max);
            assert!(low == 0.0 && high > 0.99, "{block:?}: {low} to {high}");
            let inside = |p: &Part| p.min.cmpge(Vec3::ZERO).all() && p.max.cmple(Vec3::ONE).all();
            assert!(cells.iter().flatten().all(inside));
        }
        // A short one isn't as thick.
        assert!(wide(&whole(Block::Stalactite, 1)[0][0]) < 0.4);
    }

    #[test]
    fn they_never_meet_and_leave_room_to_walk() {
        let columns = || (0..80).flat_map(|x| (0..80).map(move |z| (x, z)));
        let mut found = [0; 2];
        for (at, room) in columns().map(|at| (at, 2 + (at.0 + at.1) % 12)) {
            let [up, down] = grown(1, at, room, (true, Some(Block::Pebbles)), 3);
            assert!(up + down < room);
            assert!(up > 0 || down == 0 || room - down >= 3);
            found = [found[0] + i32::from(up > 1), found[1] + i32::from(down > 1)];
            assert_eq!(grown(1, at, room, (false, None), 3)[0], 0);
            assert_eq!(grown(1, at, room, (true, Some(Block::CaveFungus)), 3)[0], 0);
        }
        assert!(found.iter().all(|&n| n > 50), "{found:?}");
    }
}
