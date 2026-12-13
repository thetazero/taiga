//! Snow slides off anything steep, hills and roofs alike, and goes on until there's room for it, so it piles up below.
//!
//! None is lost on the way, but for what slides into water or onto salt. While chunks catch up with their snow, one by
//! one, nothing slides. Once those around one have theirs too, what's on its steep ground does, all at once. Where some
//! gets from one chunk to another, both are kept from then on, so that it's neither there twice nor gone once they're
//! loaded again.

use crate::chunk::{ChunkPos, SIZE};
use crate::hash::{HashMap, HashSet};
use crate::snow::{AROUND, DEEPEST, STEEPEST};
use crate::{Block, World};
use glam::IVec3;

/// How many layers stay where it's steep.
const STICKS: i32 = 2;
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

/// The highest block somewhere that isn't leaves, whatever it is, and the snow on it.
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
    /// Whether the wind keeps it open, in front of a cave or a house.
    windswept: bool,
    /// Whether hardly any snow stays there, once that's known.
    steep: Option<bool>,
}

/// The columns that snow may slide over, as far as they've been looked at.
#[derive(Default)]
pub(crate) struct Slopes {
    chunks: HashMap<ChunkPos, Vec<Option<Column>>>,
    /// Where layers were added, and how many.
    added: HashMap<(i32, i32), i32>,
    /// The chunks that some got out of or into.
    crossed: HashSet<ChunkPos>,
    /// The chunks that some would go on from, once the next has its snow.
    waiting: HashSet<ChunkPos>,
}

fn index(p: IVec3) -> usize {
    (p.x.rem_euclid(SIZE) * SIZE + p.z.rem_euclid(SIZE)) as usize
}

impl Slopes {
    fn at(&mut self, world: &World, p: IVec3) -> Column {
        let columns = self.chunks.entry(ChunkPos::of_block(p.x, p.z));
        let columns = columns.or_insert_with(|| vec![None; (SIZE * SIZE) as usize]);
        *columns[index(p)].get_or_insert_with(|| world.snow_column(p.x, p.z))
    }

    /// Whether hardly any snow stays there: on a slope, or on what's only a block wide. It does stay at the edge of what's
    /// level.
    fn is_steep(&mut self, world: &World, p: IVec3) -> bool {
        let here = self.at(world, p);
        if let Some(steep) = here.steep {
            return steep;
        }
        let steep = AROUND.into_iter().any(|side| {
            let [behind, next, after] = [-side, side, side * 2].map(|d| here.ground - self.at(world, p + d).ground);
            // Where a wall that's a block wide turns, as on a chimney.
            let turn = side.cross(IVec3::Y);
            let [beside, within] = [turn, -side - turn].map(|d| here.ground - self.at(world, p + d).ground);
            let is_corner = beside >= STEEPEST && within >= STEEPEST;
            next >= STEEPEST && (behind >= STEEPEST || is_corner || (behind <= -STEEPEST && next.max(after) >= STEEP))
        });
        self.put(p, Column { steep: Some(steep), ..here });
        steep
    }

    /// Change what's known of a column that was looked at.
    fn put(&mut self, p: IVec3, column: Column) {
        let columns = self.chunks.get_mut(&ChunkPos::of_block(p.x, p.z)).expect("it was looked at");
        columns[index(p)] = Some(column);
    }

    /// Where a layer on top of a column goes on to, if it doesn't stay there.
    fn next(&mut self, world: &World, p: IVec3) -> Option<IVec3> {
        let here = self.at(world, p);
        if here.snow < STICKS {
            return None;
        }
        let sides = AROUND.map(|side| (p + side, self.at(world, p + side)));
        if sides.iter().any(|(_, c)| c.kind == Kind::Unknown) {
            self.waiting.insert(ChunkPos::of_block(p.x, p.z));
        }
        let open = sides.into_iter().filter(|(_, c)| match c.kind {
            Kind::Ground => c.snow < c.room && !c.windswept,
            Kind::Melts => true,
            Kind::Wall | Kind::Unknown => false,
        });
        let (to, next) = open.min_by_key(|(_, c)| c.ground + c.snow)?;
        let down = here.ground + here.snow - next.ground - next.snow;
        if down < STEEPEST {
            return None;
        }
        // Where it isn't steep, it only goes to where there's less of it, or if it's a wall of snow itself.
        let goes = self.is_steep(world, p) || here.snow >= next.snow + STEEPEST || down.min(here.snow) > STEEP;
        goes.then_some(to)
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
            let chunks = [p, next].map(|p| ChunkPos::of_block(p.x, p.z));
            if chunks[0] != chunks[1] {
                self.crossed.extend(chunks);
            }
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
        *self.added.entry((p.x, p.z)).or_default() += layers;
    }

    /// Let what lies on the steep ground of a chunk slide, the lowest first.
    fn shed(&mut self, world: &World, pos: ChunkPos) {
        let corner = IVec3::new(pos.x * SIZE, 0, pos.z * SIZE);
        let all = (0..SIZE).flat_map(|x| (0..SIZE).map(move |z| corner + IVec3::new(x, 0, z)));
        let mut deep: Vec<_> = all
            .map(|p| (self.at(world, p), p))
            .filter(|(c, _)| c.kind == Kind::Ground && c.snow > STICKS.max(c.built))
            .collect();
        deep.sort_unstable_by_key(|(c, p)| (c.ground, p.x, p.z));
        for (column, p) in deep {
            if self.is_steep(world, p) {
                let loose = self.at(world, p).snow - STICKS.max(column.built);
                self.add(world, p, -loose);
                self.fall(world, p, loose);
            }
        }
        // What leaned on that, also in the chunks beside it, until it all holds. What slid there earlier may lean on it from
        // farther up, as on a roof. Those that are yet to slide do so on their own.
        let mut leaning: Vec<_> =
            (-1..=SIZE).flat_map(|x| (-1..=SIZE).map(move |z| corner + IVec3::new(x, 0, z))).collect();
        leaning.retain(|&p| self.at(world, p).kind == Kind::Ground);
        let mut known: HashSet<_> = leaning.iter().copied().collect();
        loop {
            leaning.sort_unstable_by_key(|&p| (self.at(world, p).ground, p.x, p.z));
            let mut slumped = Vec::new();
            for &p in &leaning {
                if self.slump(world, p) {
                    slumped.push(p);
                    let beside = ChunkPos::of_block(p.x, p.z);
                    if beside != pos {
                        self.crossed.extend([pos, beside]);
                    }
                }
            }
            if slumped.is_empty() {
                break;
            }
            for p in slumped.into_iter().flat_map(|p| AROUND.map(|side| p + side)) {
                let slid = !world.unslid.contains(&ChunkPos::of_block(p.x, p.z));
                if slid && self.at(world, p).kind == Kind::Ground && known.insert(p) {
                    leaning.push(p);
                }
            }
        }
    }
}

impl World {
    fn snow_column(&self, x: i32, z: i32) -> Column {
        // Branches wouldn't carry what slides there, so it goes in under them.
        let top = self.under_snow(IVec3::new(x, self.highest(x, z), z));
        let is_branch = self.at(top).is_some_and(Block::is_leaves);
        let under = if is_branch { self.under_snow(self.under_branches(top)) } else { top };
        let pos = ChunkPos::of_block(x, z);
        let kind = match self.at(under) {
            _ if !self.is_snowed(pos) => Kind::Unknown,
            Some(b) if b.is_water() || b.is_spring() || b == Block::RockSalt => Kind::Melts,
            Some(b) if b.is_solid() || b.is_ice() => Kind::Ground,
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
            ground: 8 * under.y + if self.at(under).is_some_and(Block::is_low_slab) { 4 } else { 8 },
            snow,
            built,
            room: self.room_for_snow(under),
            windswept: self.windswept.get(&pos).is_some_and(|w| w.contains(&under)),
            steep: None,
        }
    }

    /// The most layers that fit on top of a block.
    fn room_for_snow(&self, under: IVec3) -> i32 {
        let cells = (1..=DEEPEST).take_while(|&y| self.lets_snow_in(under + IVec3::Y * y)).count() as i32;
        8 * cells + if self.at(under).is_some_and(Block::has_step) { 4 } else { 0 }
    }

    /// Put the layers that slid where they ended up.
    pub(crate) fn put_slid(&mut self, slopes: Slopes) {
        let Slopes { chunks, added, crossed, waiting } = slopes;
        self.unslid.extend(waiting);
        for pos in crossed {
            self.keep_changes(pos);
        }
        // In order, so that it's the same every time.
        let mut added: Vec<_> = added.into_iter().filter(|a| a.1 != 0).collect();
        added.sort_unstable();
        let changed: HashSet<_> = added.iter().map(|((x, z), _)| ChunkPos::of_block(*x, *z)).collect();
        for &pos in &changed {
            let before = (self.chunks[&pos].clone(), self.buried_in(pos));
            self.before_snow.entry(pos).or_insert(before);
        }
        for ((x, z), layers) in added {
            let column = chunks[&ChunkPos::of_block(x, z)][index(IVec3::new(x, 0, z))].expect("it was looked at");
            self.pile_on(column.under, layers);
        }
        // It's heavy.
        self.disturbed.extend(changed.into_iter().filter(|pos| self.changed.contains_key(pos)));
    }

    /// Have snow slide that fell while chunks weren't loaded, where those around them have theirs by now.
    pub(crate) fn shed_snow(&mut self) {
        let has_all = |pos: &ChunkPos| {
            let around = AROUND.map(|side| ChunkPos::new(pos.x + side.x, pos.z + side.z));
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
    use crate::{DAY, Input, Player, Sim};

    /// Nor does it at the edge of a cliff, or on narrow ledges.
    #[test]
    fn snow_does_not_stand_in_towers_in_mountains() {
        let mut sim = Sim::new(1, 9);
        sim.time = 0.5 * DAY;
        sim.player = Player::at(sim.world.prepare(700, -620));
        while !sim.world.is_settled() {
            sim.tick(&Input::default());
        }
        let world = &sim.world;
        let mut slopes = Slopes::default();
        let (mut deep, mut towers) = (0, Vec::new());
        for p in (640..760).flat_map(|x| (-680..-560).map(move |z| IVec3::new(x, 0, z))) {
            if slopes.at(world, p).snow <= STEEP || world.unslid.contains(&ChunkPos::of_block(p.x, p.z)) {
                continue;
            }
            deep += 1;
            let height = |c: Column| c.ground + c.snow;
            let here = height(slopes.at(world, p));
            if slopes.next(world, p).is_some_and(|next| here - height(slopes.at(world, next)) > STEEP + STEEPEST) {
                towers.push(p);
            }
        }
        assert!(deep > 100 && towers.len() * 100 < deep, "of {deep}: {towers:?}");
    }
}
