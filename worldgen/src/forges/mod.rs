//! Forges that smiths dug into volcanoes, and never left. There's one in each.
//!
//! They're planned and built like all dungeons, see `dungeons`. From a gate high up on the flank, rooms go down around the pit, with
//! windows onto the lava. The last is an island in the lake, with a bridge to it. What they made there still burns. A new kind of
//! room is only a row in `rooms.rs`, and a new kind of way is one in `links.rs`.
//!
//! What's in one is only blocks, like all of the land: a smith rises from each heap of ashes, and new ones come from the ember
//! heart, see `sim/src/hearts.rs`.

mod links;
mod pit;
mod rooms;
mod way_in;

use crate::blocks::{Blocks, between};
use crate::dungeons::builder::pick_rooms;
use crate::dungeons::{Dungeon, Plan, Site, Style};
use crate::generate::WATER_LEVEL;
use crate::volcanoes::{self, LAVA, Volcano};
use glam::{IVec2, IVec3};
use std::ops::Deref;
use std::sync::Arc;
use taiga_matter::Block;
use taiga_matter::by_seed::BySeed;
use taiga_matter::chunk::{Chunk, ChunkPos, SIZE};
use taiga_matter::hash::{HashMap, HashSet};
use taiga_matter::noise::{Random, hash};
use way_in::WayIn;

/// How much deeper than the gate the first room is, and how many blocks it goes down for each room there is.
const FIRST: i32 = 4;
const DEEPER: f32 = 4.5;
/// How many rooms there are at least, and how many more than that there can be by luck.
const LEAST: i32 = 7;
const MORE: i32 = 2;
/// The y of the floor of the bridge, over the ocean: there's a block of air under it.
const BRIDGE: i32 = LAVA + 2;
/// How many plans are tried for each.
const TRIES: i32 = 200;

static STYLE: Style = Style {
    rooms: &rooms::KINDS,
    links: &links::KINDS,
    leave: links::add_things,
    dead: |blocks, p| blocks.put(p, Block::AshHeap),
    space: [110.0, 50.0],
    climbs: false,
};

pub struct Forge {
    volcano: Volcano,
    way_in: WayIn,
    /// Where to stand in front of the gate, and the ember heart.
    pub gate: IVec3,
    pub heart: IVec3,
    dungeon: Dungeon,
}

impl Deref for Forge {
    type Target = Dungeon;

    fn deref(&self) -> &Dungeon {
        &self.dungeon
    }
}

/// All that there are, one for each volcano.
fn all(seed: u32) -> Arc<Vec<Forge>> {
    static KNOWN: BySeed<Arc<Vec<Forge>>> = BySeed::new(20);
    let find = |v: &Volcano| (0..TRIES).find_map(|n| build(seed, v, n));
    KNOWN.get(seed, || Arc::new(volcanoes::all(seed).iter().filter_map(find).collect()))
}

/// The one in a volcano, if it's by this column.
pub fn by(seed: u32, x: i32, z: i32) -> Option<(Arc<Vec<Forge>>, usize)> {
    if !volcanoes::is_by(seed, x, z) {
        return None;
    }
    let all = all(seed);
    let i = all.iter().position(|forge| forge.volcano.is_by(x, z))?;
    Some((all, i))
}

/// Whether what grows or lies in a column would be in the way of a gate, or float over what's dug out in front of it.
pub(crate) fn stands_at(seed: u32, x: i32, z: i32) -> bool {
    by(seed, x, z).is_some_and(|(all, i)| {
        let Forge { volcano, way_in, .. } = &all[i];
        way_in.is_by(volcano.middle + volcano.off(x, z).as_ivec2())
    })
}

/// The one in a volcano, if everything has a place the way that it's tried, and one sees the lava from somewhere.
fn build(seed: u32, volcano: &Volcano, n: i32) -> Option<Forge> {
    let middle = volcano.middle;
    let mut random = Random(hash(seed ^ 0xF04E ^ ((n as u32) << 16), middle.x, middle.y));
    let way_in = WayIn::find(seed, volcano, &mut random)?;
    let (top, bottom) = (way_in.floor() - FIRST, WATER_LEVEL + BRIDGE + 1);
    let count = (((top - bottom) as f32 / DEEPER) as i32).max(LEAST) + between(&mut random, 0, MORE);
    let picked = pick_rooms(&rooms::KINDS, count as usize, &mut random);
    let (reach, taken) = (volcano.radius as i32, vec![way_in.space()]);
    let site = Site { seed, style: &STYLE, middle, reach, way_in: way_in.end(), taken, top, bottom };
    let plan = Plan::new(site, picked, random)?;

    let random = plan.random.clone();
    let mut blocks = Blocks { seed, random, all: HashMap::default(), kept: HashSet::default() };
    plan.dig(&mut blocks);
    way_in.build(&mut blocks);
    links::add_lights(&mut blocks, &plan);
    if pit::add_windows(&mut blocks, &plan) == 0 {
        return None;
    }
    pit::pour_lavafalls(&mut blocks, volcano);
    plan.fill(&mut blocks);
    let heart = blocks.all.iter().find(|c| *c.1 == Block::EmberHeart).map(|c| *c.0)?;
    Some(Forge { volcano: volcano.clone(), way_in, gate: way_in.gate(), heart, dungeon: Dungeon::new(&plan, blocks) })
}

impl Forge {
    /// Put what's in a chunk of it there, whichever way around the world that is. See `Dungeon::lay`.
    pub(crate) fn lay(&self, chunk: &mut Chunk, pos: ChunkPos, tops: &mut [i32]) {
        let corner = IVec2::new(pos.x, pos.z) * SIZE;
        let there = self.volcano.middle + self.volcano.off(corner.x, corner.y).as_ivec2();
        self.dungeon.lay(chunk, ChunkPos::of_block(there.x, there.y), tops);
    }

    /// Whether there's anything of it in a column.
    #[cfg(test)]
    pub(crate) fn has_column(&self, at: IVec2) -> bool {
        !self.column(at).is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3Swizzles;
    use taiga_matter::block::WAYS;

    #[test]
    fn each_volcano_has_one() {
        for seed in 1..6 {
            assert_eq!(all(seed).len(), volcanoes::all(seed).len(), "{seed}");
        }
    }

    /// Everything can be walked to from the gate, without a jump over lava.
    #[test]
    fn all_of_one_can_be_walked_to_from_its_gate() {
        for forge in (1..4).flat_map(|seed| (0..all(seed).len()).map(move |i| (all(seed), i))) {
            let forge = &forge.0[forge.1];
            let blocks: HashMap<_, _> = forge.blocks().collect();
            let is_open = |p: IVec3| blocks.get(&p).is_some_and(|b| !b.is_solid() && !b.is_lava());
            let stands = |p: IVec3| {
                is_open(p) && is_open(p + IVec3::Y) && blocks.get(&(p - IVec3::Y)).is_some_and(|b| b.is_solid())
            };
            assert!(stands(forge.gate), "{:?}", forge.gate);
            let (mut seen, mut next) = (HashSet::from_iter([forge.gate]), vec![forge.gate]);
            while let Some(from) = next.pop() {
                for p in WAYS.iter().flat_map(|way| [-1, 0, 1].map(|y| from + *way + IVec3::Y * y)) {
                    if stands(p) && seen.insert(p) {
                        next.push(p);
                    }
                }
            }
            // Nor does one get burned by the lights in a roof: a jump takes one's head a bit over 3 blocks up.
            let burns = |p: &&IVec3| (2..=3).any(|y| blocks.get(&(**p + IVec3::Y * y)).is_some_and(|b| b.is_lava()));
            let burning: Vec<_> = seen.iter().filter(burns).collect();
            assert!(burning.is_empty(), "{burning:?}");
            let is_by = |p: IVec3| WAYS.iter().any(|way| (-2..=1).any(|y| seen.contains(&(p + *way + IVec3::Y * y))));
            let things = forge.find(|b| b.is_bone_heap() || b.is_chest());
            let lost: Vec<_> = things.into_iter().filter(|p| !is_by(*p)).collect();
            assert!(lost.is_empty(), "{lost:?} of {:?}, {:?}", forge.rooms, forge.gate);
            assert!(is_by(forge.heart) && forge.find(|b| b == Block::EmberLantern).len() == 1);
            let (smiths, chests) = (forge.find(|b| b == Block::AshHeap).len(), forge.find(Block::is_chest).len());
            assert!((8..40).contains(&smiths) && chests >= 3, "{smiths} {chests} {:?}", forge.rooms);
            for (name, at) in &forge.rooms {
                let is_near = |p: &IVec3| (*p - *at).abs().cmple(IVec3::new(6, 2, 6)).all();
                assert!(seen.iter().any(is_near), "{name} at {at}");
            }
        }
    }

    #[test]
    fn one_goes_down_around_the_pit_and_looks_out_onto_the_lava() {
        for forge in all(1).iter() {
            let middle = forge.volcano.middle;
            let (island, above) = forge.rooms.split_last().unwrap();
            assert!(island.0 == "island" && above.iter().all(|r| r.1.y > island.1.y), "{:?}", forge.rooms);
            assert!(above.iter().all(|r| (r.1.xz() - middle).as_vec2().length() > forge.volcano.pit));
            // Between a sill and a lintel.
            let blocks: HashMap<_, _> = forge.blocks().collect();
            let is_window = |p: &IVec3| {
                let over = [1, 2, 3].map(|y| blocks.get(&(*p + IVec3::Y * y)).copied().unwrap_or_default());
                over == [Block::Air, Block::Air, Block::Obsidian]
            };
            let windows: Vec<_> = forge.find(|b| b == Block::Obsidian).into_iter().filter(is_window).collect();
            let is_by_pit = |p: &IVec3| (p.xz() - middle).as_vec2().length() < forge.volcano.pit + 12.0;
            assert!(!windows.is_empty() && windows.iter().all(is_by_pit), "{middle} {windows:?}");
        }
    }

    #[test]
    fn nothing_grows_or_lies_over_all_that_is_dug_at_its_gate() {
        for forge in all(1).iter() {
            let out = (forge.gate.xz() - forge.volcano.middle).signum();
            // Out to the fires at the corners of the terrace.
            let fires = forge
                .find(Block::is_lava)
                .into_iter()
                .map(|p| p.xz())
                .filter(|p| (*p - forge.gate.xz()).dot(out) >= 0 && (*p - forge.volcano.middle).dot(out) > 0);
            let fires: Vec<_> = fires.collect();
            assert!(fires.len() == 2 && fires.iter().all(|p| stands_at(1, p.x, p.y)), "{fires:?}");
            let far = forge.gate.xz() + out.perp() * 9;
            assert!(!stands_at(1, far.x, far.y));
        }
    }

    #[test]
    fn no_two_are_the_same() {
        let all = all(1);
        let names = |forge: &Forge| forge.rooms.iter().map(|r| r.0).collect::<Vec<_>>();
        assert!(all.windows(2).all(|w| names(&w[0]) != names(&w[1])));
    }
}
