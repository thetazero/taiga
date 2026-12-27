//! Pines and larches with lots of room and good soil slowly become giants, with a trunk that's 2 by 2. Nothing about that is
//! random: any that has both does, whether it was planted, sprouted or was there from the start. In new land, those that
//! would be one already are.

use crate::generate::{GIANT_REACH, Species, TREE_CELL, TREE_REACH, Tree, ground, is_wet, usual_tree};
use crate::noise::{place_hash, place_hash01};
use crate::soil::Soil;
use crate::{Block, boulders, caves};
use glam::{IVec3, Vec2};
use std::f32::consts::TAU;

/// How far away all other living trees have to be, in blocks along x or z.
pub(crate) const ROOM: i32 = 12;
/// How well the soil has to suit a giant.
pub(crate) const GOOD_SOIL: f32 = 0.9;
/// How high it has to get, in blocks. Close to where trees stop, none do.
const BIG: i32 = 22;
/// After how long it's as high as it gets, in how long it takes to be full-grown.
pub(crate) const DONE: f64 = 2.5;
/// How much lower than the first column of a trunk the others end.
pub(crate) const LOWER: [i32; 3] = [1, 3, 2];
/// How far around its limbs turn from one to the next, as leaves do on most plants: so none is right over another.
const TURN: f32 = 2.4;

impl Species {
    /// What it becomes where it has lots of room and good soil.
    pub(crate) fn giant(self) -> Option<Self> {
        match self {
            Species::Pine => Some(Species::GiantPine),
            Species::Larch => Some(Species::GiantLarch),
            _ => None,
        }
    }

    pub fn is_giant(self) -> bool {
        matches!(self, Species::GiantPine | Species::GiantLarch)
    }

    /// How far its leaves and limbs reach sideways from where it is.
    pub(crate) fn reach(self) -> i32 {
        if self.is_giant() { GIANT_REACH } else { TREE_REACH }
    }
}

/// Which way the trunk of a giant gets thicker, along x or z. It stays in its tree cell, and so in its chunk.
fn thickens(v: i32) -> i32 {
    if v.rem_euclid(TREE_CELL) == TREE_CELL - 1 { -1 } else { 1 }
}

/// The other columns of a giant's trunk.
pub(crate) fn beside(x: i32, z: i32) -> [(i32, i32); 3] {
    let (to_x, to_z) = (x + thickens(x), z + thickens(z));
    [(to_x, z), (x, to_z), (to_x, to_z)]
}

/// Whether one that gets this high is a giant.
pub(crate) fn gets_big(height: i32) -> bool {
    height >= BIG
}

/// Whether another tree is so close that one here has no room to be a giant.
pub(crate) fn is_crowded_by(tree: &Tree, other: &Tree) -> bool {
    other.species != Species::Dead && (tree.x - other.x).abs().max((tree.z - other.z).abs()) < ROOM
}

/// The giant that stands in new land instead of a usual tree, if it has what that takes.
pub(crate) fn instead_of(seed: u32, tree: &Tree, size: i32, soil: Soil) -> Option<Tree> {
    let species = tree.species.giant().filter(|giant| giant.fit(soil) >= GOOD_SOIL)?;
    let Tree { x, y, z, .. } = *tree;
    let height = species.height(seed, size, (x, y, z));
    if !gets_big(height) {
        return None;
    }
    // Most have another one close by, so look there first.
    let (cell_x, cell_z) = (x.div_euclid(TREE_CELL), z.div_euclid(TREE_CELL));
    for ring in 1..=ROOM / TREE_CELL {
        for (dx, dz) in (-ring..=ring).flat_map(|dx| (-ring..=ring).map(move |dz| (dx, dz))) {
            let is_new = dx.abs().max(dz.abs()) == ring;
            let other = || usual_tree(seed, cell_x + dx, cell_z + dz);
            if is_new && other().is_some_and(|(other, ..)| is_crowded_by(tree, &other)) {
                return None;
            }
        }
    }
    let is_level = |(x, z)| {
        let is_open = !is_wet(seed, x, z) && !caves::opens_at(seed, x, z) && boulders::at(seed, x, z).is_none();
        is_open && ground(seed, x, z) == y
    };
    beside(x, z).into_iter().all(is_level).then_some(Tree { height, species, ..*tree })
}

/// Of trees that were found by the first column they're in, make those one that are the trunk of a giant.
pub(crate) fn find(trees: &mut Vec<Tree>) {
    let all = trees.clone();
    let mut parts = Vec::new();
    for tree in trees.iter_mut() {
        let Some(giant) = tree.species.giant() else { continue };
        let is_part = |&(x, z): &(i32, i32)| {
            all.iter().any(|t| (t.x, t.y, t.z, t.species) == (x, tree.y, z, tree.species) && t.height < tree.height)
        };
        let beside = beside(tree.x, tree.z);
        if beside.iter().all(is_part) {
            parts.extend(beside);
            let bare = tree.height - tree.species.tip();
            *tree = Tree { species: giant, height: bare + giant.tip(), ..*tree };
        }
    }
    trees.retain(|t| t.species.is_giant() || !parts.contains(&(t.x, t.z)));
}

/// Puts the blocks of a giant, but for its trunk.
struct Builder<'a, F: FnMut(i32, i32, i32, Block)> {
    seed: u32,
    tree: &'a Tree,
    /// The middle of its trunk, where four blocks meet.
    middle: Vec2,
    leaves: Block,
    /// Of thin wood: upright, along x and along z.
    wood: [Block; 3],
    put: &'a mut F,
}

impl<'a, F: FnMut(i32, i32, i32, Block)> Builder<'a, F> {
    fn new(seed: u32, tree: &'a Tree, put: &'a mut F) -> Self {
        let middle = |v: i32| v as f32 + if thickens(v) > 0 { 1.0 } else { 0.0 };
        let (leaves, wood) = match tree.species {
            Species::GiantPine => (Block::PineLeaves, [Block::ThinPineLog, Block::ThinPineLogX, Block::ThinPineLogZ]),
            _ => (Block::LarchLeaves, [Block::ThinLarchLog, Block::ThinLarchLogX, Block::ThinLarchLogZ]),
        };
        Self { seed, tree, middle: Vec2::new(middle(tree.x), middle(tree.z)), leaves, wood, put }
    }

    /// 0 to 1, for something about the tree.
    fn random(&self, salt: u32) -> f32 {
        place_hash01(self.seed ^ 0x61A7 ^ salt << 8, self.tree.x, self.tree.z)
    }

    /// How far a column is from the trunk, in steps along x and z. 0 is in it.
    fn steps_out(&self, x: i32, z: i32) -> i32 {
        let out = |v: i32, middle: f32| ((v as f32 + 0.5 - middle).abs() - 0.5) as i32;
        out(x, self.middle.x) + out(z, self.middle.y)
    }

    /// A limb that starts at the trunk and goes out so many steps, and up by one each `rises`. Returns where it ends.
    fn limb(&mut self, y: i32, way: Vec2, steps: i32, rises: i32) -> IVec3 {
        let mut at =
            IVec3::new((self.middle.x + way.x * 0.9).floor() as i32, y, (self.middle.y + way.y * 0.9).floor() as i32);
        let mut out = 0;
        while out < steps {
            // Along whichever keeps it closest to its way.
            let sides = [IVec3::X * sign(way.x), IVec3::Z * sign(way.y)];
            let off = |p: IVec3| {
                let from = Vec2::new(p.x as f32 + 0.5, p.z as f32 + 0.5) - self.middle;
                from.perp_dot(way).abs()
            };
            let along_x = off(at + sides[0]) <= off(at + sides[1]);
            at += if along_x { sides[0] } else { sides[1] };
            if self.steps_out(at.x, at.z) == 0 {
                continue;
            }
            out += 1;
            let wood = self.wood[if along_x { 1 } else { 2 }];
            if out % rises == 0 && out < steps {
                // It stands on what it came from.
                (self.put)(at.x, at.y, at.z, self.wood[0]);
                at.y += 1;
                (self.put)(at.x, at.y, at.z, self.wood[0]);
            } else {
                (self.put)(at.x, at.y, at.z, wood);
            }
        }
        at
    }

    /// A flat disk of leaves around a point, with some at its edge missing. None is farther out than leaves hold.
    fn disk(&mut self, y: i32, middle: Vec2, radius: f32, missing: f32) {
        let reach = |v: f32| (v - radius).floor() as i32..=(v + radius).floor() as i32;
        let seed = self.seed ^ y as u32;
        let is_there = |x: i32, z: i32| {
            let far = (Vec2::new(x as f32, z as f32) + 0.5).distance(middle);
            let gone = far > radius - 0.8 && far > 1.0 && place_hash01(seed, x, z) < missing;
            far <= radius && !gone
        };
        for (x, z) in reach(middle.x).flat_map(|x| reach(middle.y).map(move |z| (x, z))) {
            // Not without the one that's next to it toward the middle.
            let to = middle - Vec2::new(x as f32, z as f32) - 0.5;
            let inward = if to.x.abs() > to.y.abs() { (x + sign(to.x), z) } else { (x, z + sign(to.y)) };
            let holds = to.length() <= 1.0 || is_there(inward.0, inward.1);
            if is_there(x, z) && holds && self.steps_out(x, z) <= HOLDS {
                (self.put)(x, y, z, self.leaves);
            }
        }
    }
}

/// How many steps from the trunk there are leaves.
const HOLDS: i32 = 6;

fn sign(v: f32) -> i32 {
    if v < 0.0 { -1 } else { 1 }
}

/// A tall bare trunk, with a few broken stubs, and heavy limbs that each carry a cloud of needles, under a wide, flat top.
pub(crate) fn pine(seed: u32, tree: &Tree, put: &mut impl FnMut(i32, i32, i32, Block)) {
    let mut b = Builder::new(seed, tree, put);
    let top = tree.y + tree.height;
    let start = place_hash(seed ^ 0x9134, tree.x, tree.z) as f32 % TAU;
    let way = |i: i32| Vec2::from_angle(start + TURN * i as f32);
    // From the top down.
    let crown = tree.height * 3 / 5;
    let (mut down, mut i) = (3, 0);
    while down < crown {
        let steps = if down < 5 { 4 } else { 5 - (b.random(i as u32) * 1.6) as i32 };
        let end = b.limb(top - down, way(i), steps, 3);
        let at = Vec2::new(end.x as f32, end.z as f32) + 0.5;
        let wide = 2.3 + 0.7 * b.random(100 + i as u32);
        for (up, less, missing) in [(0, 0.3, 0.5), (1, 0.0, 0.3), (2, 1.1, 0.2)] {
            b.disk(end.y + up, at, wide - less, missing);
        }
        down += if i % 2 == 0 { 1 } else { 3 };
        i += 1;
    }
    // Dead ones broke off.
    for stub in 0..2 {
        let y = top - crown - 2 - 3 * stub;
        if y > tree.y + 4 {
            b.limb(y, way(i + stub), 1, 9);
        }
    }
    let middle = b.middle;
    for (up, radius, missing) in [(-2, 3.6, 0.5), (-1, 4.7, 0.4), (0, 4.4, 0.3), (1, 3.4, 0.3), (2, 2.1, 0.3)] {
        b.disk(top + up, middle, radius, missing);
    }
}

/// A mast with tiers of long limbs, that get shorter toward a thin tip. Light falls through between them.
pub(crate) fn larch(seed: u32, tree: &Tree, put: &mut impl FnMut(i32, i32, i32, Block)) {
    let mut b = Builder::new(seed, tree, put);
    let top = tree.y + tree.height;
    let start = place_hash(seed ^ 0x9135, tree.x, tree.z) as f32 % TAU;
    let crown = tree.height * 3 / 4;
    let first = Vec2::new(tree.x as f32, tree.z as f32) + 0.5;
    for (up, radius) in [(1, 0.5), (0, 0.5), (-1, 1.1), (-2, 0.5), (-3, 1.5)] {
        b.disk(top + up, first, radius, 0.0);
    }
    let (mut down, mut i) = (5, 0);
    while down < crown {
        let part = down as f32 / crown as f32;
        let steps = (1.5 + 4.0 * part).round() as i32;
        for _ in 0..3 {
            let way = Vec2::from_angle(start + TURN * i as f32);
            let y = top - down - i % 2;
            let shorter = (b.random(i as u32) * 1.7) as i32;
            let end = b.limb(y, way, (steps - shorter).max(1), 9);
            let from = b.middle + way;
            let to = Vec2::new(end.x as f32, end.z as f32) + 0.5;
            // Tufts along the limb, that thin out toward its end.
            b.disk(y, from.lerp(to, 0.6), 1.2 + 0.5 * part, 0.3);
            b.disk(y, to, 1.2, 0.2);
            b.disk(y + 1, from.lerp(to, 0.7), 1.1, 0.3);
            i += 1;
        }
        down += if part < 0.4 { 2 } else { 3 };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::saplings::Stage;
    use crate::{ChunkPos, Sim, World, made};

    /// Flat ground of deep earth without trees, and its middle.
    fn field() -> (Sim, IVec3) {
        let mut sim = made::sim(1, 3);
        let ground = IVec3::new(8, 80, 8);
        ChunkPos::new(0, 0).within(1).into_iter().for_each(|pos| _ = sim.world.prepare(pos.x * 16, pos.z * 16));
        sim.clear_trees(ground.x, ground.z, 48);
        for pos in ChunkPos::new(0, 0).within(2) {
            for (x, z) in pos.columns() {
                for y in -7..60 {
                    let block = if y > 0 { Block::Air } else { Block::Dirt };
                    sim.world.set(ground.with_y(ground.y + y) + IVec3::new(x - ground.x, 0, z - ground.z), block);
                }
            }
        }
        (sim, ground)
    }

    /// Of a tree that has all the warmth it needs for some years.
    fn after_years(world: &mut World, ground: IVec3, years: i32) -> Tree {
        for _ in 0..years * 48 {
            let growing = *world.growing_in(ground.x, ground.z).expect("it stands");
            world.grow_tree(growing, 1.0);
        }
        world.tree_in(ground.x, ground.z).expect("it's a tree")
    }

    #[test]
    fn a_planted_tree_with_room_becomes_a_giant_and_a_crowded_one_does_not() {
        for (sapling, giant) in [(Block::PineSapling, Species::GiantPine), (Block::LarchSapling, Species::GiantLarch)] {
            for (away, is_giant) in [(ROOM, true), (ROOM - 1, false)] {
                let (mut sim, ground) = field();
                assert!(sim.grow_at(ground, sapling, Stage::Sapling));
                assert!(sim.grow_at(ground + IVec3::X * away, Block::BirchSapling, Stage::Full));
                assert!(!after_years(&mut sim.world, ground, 1).species.is_giant(), "it's slow");
                let tree = after_years(&mut sim.world, ground, 3);
                assert_eq!(tree.species == giant, is_giant, "{tree:?} {away}");
                assert!(!is_giant || tree.height >= BIG && sim.world.stands(&tree), "{tree:?}");
            }
        }
    }

    /// Wherever it is in its tree cell, all of it holds, and all columns of its trunk are known to be its.
    #[test]
    fn giants_hold_together() {
        for i in 0..4 {
            for sapling in [Block::PineSapling, Block::LarchSapling] {
                let (mut sim, ground) = field();
                let ground = ground + IVec3::new(i, 0, 3 - i);
                assert!(sim.grow_to(ground, sapling, Stage::Giant, 15 + 6 * i));
                let tree = sim.world.tree_in(ground.x, ground.z).unwrap();
                assert!(tree.trunk().all(|p| sim.world.tree_at(p) == Some(tree)) && tree.stems().count() == 4);
                for pos in ChunkPos::new(0, 0).within(1) {
                    let failing = sim.world.failing(pos);
                    let falls: Vec<_> =
                        failing.floating.iter().chain(&failing.too_far).filter(|p| p.y > ground.y).collect();
                    assert!(falls.is_empty(), "{tree:?} {falls:?}");
                }
                let reach = |p: &IVec3| (p.x - tree.x).abs().max((p.z - tree.z).abs());
                let farthest = crate::saplings::blocks_of(1, &tree).keys().map(reach).max();
                assert!(farthest <= Some(GIANT_REACH), "{farthest:?}");
            }
        }
    }

    #[test]
    fn a_thick_trunk_is_one_tree() {
        for (species, giant) in [(Species::Pine, Species::GiantPine), (Species::Larch, Species::GiantLarch)] {
            let tree = Tree { x: 7, y: 60, z: 5, height: 26, species: giant };
            let part = |(x, z, logs): (i32, i32, i32)| Tree { x, z, height: logs + species.tip(), species, ..tree };
            let alone = Tree { x: 12, species, ..tree };
            let mut trees: Vec<_> = tree.stems().map(part).chain([alone]).collect();
            trees.sort_by_key(|t| (t.x, t.z));
            find(&mut trees);
            assert_eq!(trees, [tree, alone]);
        }
    }

    #[test]
    fn new_land_has_a_few_and_their_blocks_tell_which() {
        let near = |cell: i32| cell..cell + 75;
        let cells = || near(4050).flat_map(|x| near(1250).map(move |z| (x, z)));
        let trees: Vec<_> = cells().filter_map(|(x, z)| crate::generate::tree(3, x, z)).collect();
        let giants: Vec<_> = trees.iter().filter(|t| t.species.is_giant()).collect();
        assert!((1..trees.len() / 200).contains(&giants.len()), "{} of {}", giants.len(), trees.len());
        let mut world = World::new(3, 1);
        for tree in giants {
            world.make_chunk(ChunkPos::of_block(tree.x, tree.z));
            assert_eq!(world.land.tree_in(tree.x, tree.z), Some(*tree));
        }
    }
}
