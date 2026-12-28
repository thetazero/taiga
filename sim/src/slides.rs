//! Snow slides off anything steep, hills, roofs and trees alike, and goes on until there's room for it, so it piles up
//! below. It goes in under whatever it fits under, as between trees.
//!
//! None is lost on the way, but for what slides into water or onto salt. While chunks catch up with their snow, one by
//! one, nothing slides. Once those around one have theirs too, what's on its steep ground does, all at once. Where some
//! gets from one chunk to another, both are kept from then on, so that it's neither there twice nor gone once they're
//! loaded again.

use crate::FLAT_SIDES;
use crate::chunk::{ChunkPos, SIZE, nth_column};
use crate::hash::{HashMap, HashSet};
use crate::places::{PlaceSet, Places, same};
use crate::snow::{DEEPEST, STEEPEST, lets_snow_by};
use crate::{Block, World};
use glam::IVec3;

/// How many layers stay where it's steep.
pub(crate) const STICKS: i32 = 2;
/// A slope is steep if it goes down by this many layers within 2 blocks. So a step of one block isn't.
const STEEP: i32 = 12;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// Snow lies on it.
    Ground,
    /// Snow melts on it, as in water.
    Melts,
    /// It doesn't get there.
    Wall,
    /// Its chunk doesn't have its snow yet.
    Unknown,
}

/// A block with room for snow on it, whatever it is, and the snow there: the highest one somewhere, or one under a roof or
/// a tree.
#[derive(Clone, Copy)]
struct Column {
    kind: Kind,
    under: IVec3,
    /// How high that is, in layers.
    ground: i32,
    /// How many layers are on it, how many of those can't slide, as they were built, and how many fit.
    snow: i32,
    built: i32,
    room: i32,
    /// Whether hardly any snow stays there, once that's known.
    steep: Option<bool>,
}

/// The columns that snow may slide over, as far as they've been looked at.
#[derive(Default)]
pub(crate) struct Slopes {
    tops: HashMap<ChunkPos, Vec<Option<Column>>>,
    /// Those under others, by the block that's under the snow.
    covered: Places<IVec3, Column>,
    /// On which blocks layers were added, and how many.
    added: Places<IVec3, i32>,
    /// The chunks that some would go on from, once the next has its snow.
    waiting: HashSet<ChunkPos>,
    /// The same as `World::windswept`, for chunks where it wasn't known, as no snow lay or fell there. There's none where
    /// it can't be known yet.
    windswept: HashMap<ChunkPos, Option<PlaceSet<IVec3>>>,
}

fn index(p: IVec3) -> usize {
    nth_column(p.x, p.z)
}

impl Slopes {
    /// The highest in a column.
    fn top(&mut self, world: &World, p: IVec3) -> Column {
        let columns = self.tops.entry(ChunkPos::of_block(p.x, p.z));
        let columns = columns.or_insert_with(|| vec![None; (SIZE * SIZE) as usize]);
        *columns[index(p)]
            .get_or_insert_with(|| world.snow_column(world.under_snow(IVec3::new(p.x, world.highest(p.x, p.z), p.z))))
    }

    /// What's known of the snow on a block.
    fn at(&mut self, world: &World, under: IVec3) -> Column {
        let top = self.top(world, under);
        if same(top.under, under) {
            top
        } else {
            *self.covered.entry(under).or_insert_with(|| world.snow_column(under))
        }
    }

    /// Where snow gets to from a cell, if it fits in there.
    fn below(&mut self, world: &World, p: IVec3) -> Option<Column> {
        let top = self.top(world, p);
        if p.y > top.under.y {
            return Some(top);
        }
        world.lets_snow_past(p).then(|| self.at(world, world.floor_under(p)))
    }

    /// Whether hardly any snow stays there. It's only worked out once.
    fn is_steep(&mut self, world: &World, p: IVec3) -> bool {
        let here = self.at(world, p);
        let steep = here.steep.unwrap_or_else(|| world.is_steep(p));
        self.put(p, Column { steep: Some(steep), ..here });
        steep
    }

    /// Whether the wind keeps the ground open there, in front of a cave or a house.
    fn is_windswept(&mut self, world: &World, under: IVec3) -> bool {
        let pos = ChunkPos::of_block(under.x, under.z);
        let known = world.windswept.get(&pos);
        let found = known.or_else(|| self.windswept.entry(pos).or_insert_with(|| world.find_windswept(pos)).as_ref());
        found.is_some_and(|open| open.contains(&under))
    }

    /// Change what's known of a column that was looked at.
    fn put(&mut self, p: IVec3, column: Column) {
        let columns = self.tops.get_mut(&ChunkPos::of_block(p.x, p.z)).expect("it was looked at");
        match &mut columns[index(p)] {
            Some(top) if same(top.under, p) => *top = column,
            _ => _ = self.covered.insert(p, column),
        }
    }

    /// Where a layer on top of a column goes on to, if it doesn't stay there.
    fn next(&mut self, world: &World, p: IVec3) -> Option<IVec3> {
        let here = self.at(world, p);
        if here.snow < STICKS {
            return None;
        }
        let surface = p.with_y((here.ground + here.snow).div_euclid(8));
        let sides = FLAT_SIDES.map(|side| self.below(world, surface + side));
        if sides.iter().flatten().any(|c| c.kind == Kind::Unknown) {
            self.waiting.insert(ChunkPos::of_block(p.x, p.z));
        }
        let open = sides.into_iter().flatten().filter(|c| match c.kind {
            Kind::Ground => c.snow < c.room,
            Kind::Melts => true,
            Kind::Wall | Kind::Unknown => false,
        });
        let height = |c: &Column| c.ground + c.snow;
        let lower = open.filter(|c| height(&here) - height(c) >= STEEPEST);
        // The wind keeps it out of openings, unless there's no other way.
        let is_only = lower.clone().count() < 2;
        let next = lower.min_by_key(|c| (!is_only && self.is_windswept(world, c.under), height(c)))?;
        let down = height(&here) - height(&next);
        // Where it isn't steep, it only goes to where there's less of it, or if it's a wall of snow itself.
        let goes = self.is_steep(world, p) || here.snow >= next.snow + STEEPEST || down.min(here.snow) > STEEP;
        goes.then_some(next.under)
    }

    /// Let some layers that fall on a column slide.
    pub fn fall(&mut self, world: &World, p: IVec3, layers: i32) {
        let mut left = layers;
        while left > 0 && self.at(world, p).kind == Kind::Ground {
            let before = left;
            left = self.slide(world, p, left);
            if left == before {
                // There's no room.
                break;
            }
        }
    }

    /// Let layers go on from a column, or stay there. As soon as one does, the rest are left to go another way. Returns how
    /// many that is.
    fn slide(&mut self, world: &World, p: IVec3, mut layers: i32) -> i32 {
        while layers > 0 {
            let Some(next) = self.next(world, p) else {
                if self.at(world, p).snow >= self.at(world, p).room {
                    return layers;
                }
                self.add(world, p, 1);
                return layers - 1;
            };
            if self.at(world, next).kind == Kind::Melts {
                return 0;
            }
            layers = self.slide(world, next, layers);
        }
        0
    }

    /// Let layers on level ground go on from where they're piled up higher than what's beside them, as where wind blew them
    /// against a wall at the edge of a cliff. Returns whether any did.
    fn slump(&mut self, world: &World, p: IVec3) -> bool {
        let start = self.at(world, p).snow;
        while self.at(world, p).snow > self.at(world, p).built && self.next(world, p).is_some() {
            let before = self.at(world, p).snow;
            self.add(world, p, -1);
            self.fall(world, p, 1);
            if self.at(world, p).snow == before {
                break;
            }
        }
        self.at(world, p).snow < start
    }

    fn add(&mut self, world: &World, p: IVec3, layers: i32) {
        let column = self.at(world, p);
        self.put(p, Column { snow: column.snow + layers, ..column });
        *self.added.entry(p).or_default() += layers;
    }

    /// Let what lies on the steep ground of a chunk slide, the lowest first.
    fn shed(&mut self, world: &World, pos: ChunkPos) {
        let corner = IVec3::new(pos.x * SIZE, 0, pos.z * SIZE);
        let all = (0..SIZE).flat_map(|x| (0..SIZE).map(move |z| corner + IVec3::new(x, 0, z)));
        let mut deep: Vec<_> = all
            .map(|p| self.top(world, p))
            .filter(|c| c.kind == Kind::Ground && c.snow > STICKS.max(c.built))
            .collect();
        deep.sort_unstable_by_key(|c| (c.ground, c.under.x, c.under.z));
        for Column { under: p, built, .. } in deep {
            if self.is_steep(world, p) {
                let loose = self.at(world, p).snow - STICKS.max(built);
                self.add(world, p, -loose);
                self.fall(world, p, loose);
            }
        }
        // What leaned on that, also in the chunks beside it, until it all holds. What slid there earlier may lean on it from
        // farther up, as on a roof. Those that are yet to slide do so on their own.
        let around = (-1..=SIZE).flat_map(|x| (-1..=SIZE).map(move |z| corner + IVec3::new(x, 0, z)));
        let mut leaning: Vec<_> =
            around.map(|p| self.top(world, p)).filter(|c| c.kind == Kind::Ground).map(|c| c.under).collect();
        let mut known: HashSet<_> = leaning.iter().copied().collect();
        loop {
            leaning.sort_by_cached_key(|&p| (self.at(world, p).ground, p.x, p.z));
            let mut slumped = Vec::new();
            for &p in &leaning {
                if self.slump(world, p) {
                    slumped.push(p);
                }
            }
            if slumped.is_empty() {
                break;
            }
            for p in slumped.into_iter().flat_map(|p| FLAT_SIDES.map(|side| p + side)) {
                let slid = !world.unslid.contains(&ChunkPos::of_block(p.x, p.z));
                let top = self.top(world, p);
                if slid && top.kind == Kind::Ground && known.insert(top.under) {
                    leaning.push(top.under);
                }
            }
        }
    }
}

impl World {
    /// How high the top of a block is, in layers.
    pub(crate) fn ground_layers(&self, under: IVec3) -> i32 {
        8 * under.y + if self.has_step(under) && self.at(under).is_some_and(Block::is_low_slab) { 4 } else { 8 }
    }

    /// Whether hardly any snow stays on a block: on a slope, or on what's only a block wide. It does stay at the edge of
    /// what's level.
    pub(crate) fn is_steep(&self, under: IVec3) -> bool {
        let here = self.ground_layers(under);
        // How far it goes down to what's beside it, or up if it's negative. It doesn't matter how far past `STEEP`.
        let down = |d: IVec3| {
            let mut p = under + d;
            for _ in 0..2 {
                p.y += i32::from(!self.lets_snow_past(p + IVec3::Y));
            }
            for _ in 0..4 {
                p.y -= i32::from(self.lets_snow_past(p));
            }
            here - self.ground_layers(p)
        };
        FLAT_SIDES.into_iter().any(|side| {
            let next = down(side);
            if next < STEEPEST {
                return false;
            }
            let behind = down(-side);
            // Where a wall that's a block wide turns, as on a chimney.
            let turn = side.cross(IVec3::Y);
            let is_corner = || down(turn) >= STEEPEST && down(-side - turn) >= STEEPEST;
            behind >= STEEPEST || (behind <= -STEEPEST && next.max(down(side * 2)) >= STEEP) || is_corner()
        })
    }

    /// Whether snow gets through a cell, or lies in it.
    fn lets_snow_past(&self, p: IVec3) -> bool {
        // Ice around a block doesn't.
        self.at(p).is_some_and(|b| (lets_snow_by(b) || self.covering(p).is_some()) && !self.is_iced_with(p, b))
    }

    /// What it lands on from there, and what's under the snow that's there already.
    pub(crate) fn floor_under(&self, mut p: IVec3) -> IVec3 {
        let is_iced = |p: IVec3| self.at(p).is_some_and(|b| self.is_iced_with(p, b));
        while p.y > 0 && !is_iced(p) && (self.lets_snow_past(p) || self.lets_fall_past(p)) {
            p.y -= 1;
        }
        p
    }

    fn snow_column(&self, under: IVec3) -> Column {
        let pos = ChunkPos::of_block(under.x, under.z);
        let kind = match self.at(under) {
            _ if !self.is_snowed(pos) => Kind::Unknown,
            Some(b) if b.is_water() || b.is_spring() || b == Block::RockSalt => Kind::Melts,
            Some(b) if b.is_solid() || b.is_ice() || self.is_iced_with(under, b) => Kind::Ground,
            _ => Kind::Wall,
        };
        let cells = (1..=DEEPEST).map_while(|y| self.covering(under + IVec3::Y * y));
        let (mut snow, mut built) = (self.snow_on(under), 0);
        let mut up_to = snow - self.snow_above(under);
        for (layers, packed) in cells {
            up_to += i32::from(layers);
            built = if packed && layers == 8 { up_to } else { built };
        }
        snow = snow.max(built);
        Column {
            kind,
            under,
            ground: self.ground_layers(under),
            snow,
            built,
            room: self.room_for_snow(under),
            steep: None,
        }
    }

    /// The most layers that fit on top of a block.
    pub(crate) fn room_for_snow(&self, under: IVec3) -> i32 {
        let cells = (1..=DEEPEST).take_while(|&y| self.lets_snow_in(under + IVec3::Y * y)).count() as i32;
        8 * cells + if self.has_step(under) { 4 } else { 0 }
    }

    /// Put the layers that slid where they ended up.
    pub(crate) fn put_slid(&mut self, slopes: Slopes) {
        let Slopes { added, waiting, windswept, .. } = slopes;
        self.unslid.extend(waiting);
        self.windswept.extend(windswept.into_iter().filter_map(|(pos, open)| Some((pos, open?))));
        // In order, so that it's the same every time.
        let mut added: Vec<_> = added.into_iter().filter(|a| a.1 != 0).collect();
        added.sort_unstable_by_key(|(p, _)| (p.x, p.z, p.y));
        let changed: HashSet<_> = added.iter().map(|(p, _)| ChunkPos::of_block(p.x, p.z)).collect();
        for &pos in &changed {
            self.note_before_snow(pos);
        }
        for (under, layers) in added {
            self.pile_on(under, layers);
        }
        // What slid may have held something up.
        let built: Vec<_> = changed.into_iter().filter(|pos| self.is_built_on(*pos)).collect();
        self.disturbed.extend(built);
    }

    /// Have snow slide that fell while chunks weren't loaded, where those around them have theirs by now.
    pub(crate) fn shed_snow(&mut self) {
        let has_all = |pos: &ChunkPos| {
            let around = FLAT_SIDES.map(|side| ChunkPos::new(pos.x + side.x, pos.z + side.z));
            self.is_surrounded(*pos) && self.is_snowed(*pos) && around.iter().all(|p| self.is_snowed(*p))
        };
        let mut ready: Vec<_> = self.unslid.iter().copied().filter(has_all).collect();
        ready.sort_unstable_by_key(|pos| (pos.x, pos.z));
        for pos in ready {
            self.unslid.remove(&pos);
            let mut slopes = Slopes::default();
            slopes.shed(self, pos);
            self.put_slid(slopes);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DAY;

    /// A chunk that's bare, and was left and came back to like that, with a house without walls. Returns where that is, on
    /// the ground in the middle of a side.
    fn bare_with_a_house() -> (World, ChunkPos, IVec3) {
        let mut world = crate::made::world(1, 2);
        let p = world.prepare(0, 0).floor().as_ivec3();
        let pos = ChunkPos::of_block(p.x, p.z);
        let corner = IVec3::new(pos.x * SIZE + 4, world.highest(pos.x * SIZE + 7, pos.z * SIZE + 7), pos.z * SIZE + 4);
        for (x, z) in (-2..9).flat_map(|x| (-2..9).map(move |z| (x, z))) {
            for y in -8..=8 {
                let is_roof = y == 4 && (0..7).contains(&x) && (0..7).contains(&z);
                let ground = if y <= 0 { Block::Stone } else { Block::Air };
                world.set(corner + IVec3::new(x, y, z), if is_roof { Block::Planks } else { ground });
            }
        }
        world.windswept.clear();
        world.disturbed.clear();
        world.fall_behind(pos);
        world.time += DAY / 4.0;
        world.catch_up(&[pos]);
        assert!(world.chunk(pos).is_some_and(|c| c.filled().all(|(_, b)| b.lying_snow().is_none())), "it isn't bare");
        (world, pos, corner + IVec3::new(-1, 0, 3))
    }

    #[test]
    fn the_wind_keeps_openings_free_also_where_no_snow_lay() {
        let (mut world, pos, before) = bare_with_a_house();
        assert!(!world.windswept.contains_key(&pos), "it's not looked for before anything slides");
        let mut slopes = Slopes::default();
        assert!(slopes.is_windswept(&world, before));
        assert!(!slopes.is_windswept(&world, before - IVec3::X * 4));
        // It's only looked for once.
        world.put_slid(slopes);
        assert!(world.windswept[&pos].contains(&before));
        // But again after something may have changed.
        world.fall_behind(pos);
        assert!(!world.windswept.contains_key(&pos));
    }

    #[test]
    fn what_the_wind_keeps_open_is_not_known_before_what_is_around_is_loaded() {
        let (mut world, pos, before) = bare_with_a_house();
        let edge = world.chunks.loaded().copied().find(|&p| !world.is_surrounded(p)).expect("the land ends somewhere");
        let mut slopes = Slopes::default();
        slopes.is_windswept(&world, before);
        slopes.is_windswept(&world, IVec3::new(edge.x * SIZE, before.y, edge.z * SIZE));
        world.put_slid(slopes);
        assert!(world.windswept.contains_key(&pos) && !world.windswept.contains_key(&edge));
    }

    #[test]
    fn what_was_built_is_checked_again_also_where_no_snow_lay() {
        let (world, pos, _) = bare_with_a_house();
        assert!(world.disturbed.contains(&pos));
    }

    /// Nor does it at the edge of a cliff, or on narrow ledges.
    #[test]
    fn snow_does_not_stand_in_towers_on_mountains() {
        has_no_towers(&[(1, 0.5, 700, -1000)]);
    }

    #[test]
    fn snow_does_not_stand_in_towers_between_trees() {
        has_no_towers(&[(1, 13.5, 40, 40), (2, 12.0, 100, 100)]);
    }

    /// Check the land around some places, each with a seed, a day, and the x and z.
    fn has_no_towers(places: &[(u32, f64, i32, i32)]) {
        for &(seed, day, x, z) in places {
            // Only the world: with a player in it, whatever kills them would keep it from ever settling.
            let mut world = World::new(seed, 4);
            (world.waits, world.time) = (true, day * DAY);
            let settles = |_| {
                world.stream(&[ChunkPos::of_block(x, z)]);
                world.settle_snow();
                world.is_settled()
            };
            assert!((0..1000).any(settles), "{seed} {x} {z} never settled");
            let world = &world;
            let mut slopes = Slopes::default();
            let (mut deep, mut towers) = (0, Vec::new());
            for p in (x - 48..x + 48).flat_map(|x| (z - 48..z + 48).map(move |z| IVec3::new(x, 0, z))) {
                let here = slopes.top(world, p);
                if here.snow <= STEEP || world.unslid.contains(&ChunkPos::of_block(p.x, p.z)) {
                    continue;
                }
                deep += 1;
                let height = |c: Column| c.ground + c.snow;
                let next = slopes.next(world, here.under).map(|next| slopes.at(world, next));
                if next.is_some_and(|next| height(here) - height(next) > STEEP + STEEPEST) {
                    towers.push(here.under);
                }
            }
            assert!(deep > 100 && towers.len() < 60, "{seed} {x} {z}, of {deep}: {towers:?}");
        }
    }
}
