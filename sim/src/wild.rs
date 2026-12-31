//! What grows in the wild. The blocks that are there are all there is to it: what's gone is gone, and nothing remembers that
//! it was there, or who planted it. New plants come up by chance wherever it's warm and light enough and the ground suits
//! them. Bushes and clover mostly do near others, and moss and lichen only spread from beside. Berries, cones, bark and the
//! height of grass come by chance as well.
//!
//! What's random goes by the place and the time. So it's the same whether someone stays, or comes back later.

use crate::block::Table;
use crate::chunk::chunks_from;
use crate::chunk::{ChunkPos, HEIGHT, SIZE};
use crate::climate::{YEAR, under_clouds};
use crate::dark::{Hole, bears_fungus};
use crate::generate::{MUSHROOM_SHARE, reed_share, sedge_share, shrub_share};
use crate::grass::goes_in_snow;
use crate::jobs::Job;
use crate::noise::place_hash01;
use crate::plants::{self, Canopy, Needs};
use crate::ranks::Sorts;
use crate::shape::fills_cell;
use crate::snow::Past;
use crate::{Berry, Block, Bush, DAY, Sim, World, crops, flowers, grass};
use glam::IVec3;
use std::cell::{Cell, LazyCell};
use std::sync::LazyLock;

/// Each spot has one chance for something to happen in each of these, in seconds.
const TURN: f64 = DAY / 4.0;
/// Chunks this near to a player grow often enough to watch; others only now and then.
const NEAR: i32 = 3;
const NEAR_INTERVAL: f64 = 5.0;
const FAR_INTERVAL: f64 = 60.0;
const CHUNKS_PER_STEP: usize = 4;
/// How often bushes and clover under a roof are looked at, in seconds.
const ROOFED_INTERVAL: f64 = Job::Roofed.seconds() as f64;
/// How far from a bush, or from clover, others come up, in blocks.
const BUSH_REACH: i32 = 3;
/// How likely a spot in the sun would have a young bush, if it had long enough and nothing else came up: near a bush, and
/// elsewhere, where birds drop seeds. However many are there already, so they grow in clusters. Only the shade of trees
/// stops those.
const BUSH_SHARE: f32 = 0.06;
const LONE_BUSH_SHARE: f32 = 0.0002;
/// The same for clover, where grass grows. On tilled soil nothing else comes up, so there it takes every spot near another.
const CLOVER_SHARE: f32 = 0.01;
const LONE_CLOVER_SHARE: f32 = 0.0001;
/// How likely grown clover in grass dies in a hard frost, rather than being small again. That's what keeps it as sparse as
/// bushes, however long a world is played: see `report_bushes`.
const CLOVER_DIES: f32 = 0.3;

/// What spreads onto bare ground beside it: the first of these that can. Grass is quicker than the others.
const SPREADING: [Block; 6] =
    [Block::Grass, Block::LushGrass, Block::Moss, Block::Lichen, Block::SandyLichen, Block::BogMoss];

/// A part of a `TURN` that passed. All times are in days since that began.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Step {
    turn: i64,
    /// For how long it had been as warm as wild plants need, before and after.
    warm: (f32, f32),
    /// The same for all of the time.
    all: (f32, f32),
    /// Whether there was a hard frost.
    froze: bool,
}

/// Below which chances what happens once in so many days, on average, has happened by some time.
fn by(time: f32, days: f32) -> f32 {
    1.0 - (-time / days).exp()
}

/// Whether that happens in a part of a turn. `chance` is random for the turn.
fn happens(chance: f32, (before, after): (f32, f32), days: f32) -> bool {
    before < after && (by(before, days)..by(after, days)).contains(&chance)
}

/// The top of the ground in a column, under trees and whatever else lets daylight through.
#[derive(Clone, Copy)]
struct Top {
    p: IVec3,
    /// Whether glass or the like is over it.
    roofed: bool,
}

/// Whether things grow under it as if it weren't there. Loose snow is gone when they do, though it may lie there when a chunk
/// catches up. What's packed is a roof. The limbs of giants aren't.
fn is_over(block: Block) -> bool {
    let is_loose_snow = block.lying_snow().is_some_and(|(_, packed)| !packed);
    block == Block::Air || block.is_leaves() || block.is_plant() || block.is_thin_log() || is_loose_snow
}

/// Whether grass, moss and lichen spread onto the ground right under it: under plants, webs and
/// anything else that isn't a full block, but not under snow, water or ice.
fn lets_spread_under(block: Block) -> bool {
    // It's asked all the time.
    static LETS: LazyLock<Table<bool>> = LazyLock::new(|| {
        Block::table(|b| {
            (b.is_plant() || !fills_cell(b)) && b.lying_snow().is_none() && !b.is_water() && !b.is_any_ice()
        })
    });
    LETS[block as usize]
}

/// The cells around a bush or clover in which others come up.
fn in_bush_reach() -> impl Iterator<Item = IVec3> {
    let reach = -BUSH_REACH..=BUSH_REACH;
    let around = reach.clone().flat_map(|x| (-BUSH_REACH..=BUSH_REACH).map(move |z| (x, z)));
    let around = around.filter(|(x, z)| x * x + z * z <= BUSH_REACH * BUSH_REACH);
    around.flat_map(move |(x, z)| reach.clone().map(move |y| IVec3::new(x, y, z)))
}

impl World {
    /// The parts of turns between two times in a chunk, as warm as it was there.
    fn parts_of_turns(&self, pos: ChunkPos, from: f64, to: f64) -> Vec<Step> {
        let Some(soils) = self.soils.get(&pos) else { return Vec::new() };
        // It's as warm for all that grows wild.
        let needs = plants::GRASS.at(self.ground_height(pos).as_ivec3());
        let mut from = from.max(to - YEAR).max(soils.began);
        let mut steps = Vec::new();
        while from < to {
            let turn = ((from - soils.began) / TURN).floor();
            let began = soils.began + turn * TURN;
            let until = to.min(began + TURN);
            if until <= from {
                break;
            }
            let days = |time: f64| ((time - began) / DAY) as f32;
            let before = soils.warm(began, from, &needs);
            steps.push(Step {
                turn: turn as i64,
                warm: (before, before + soils.warm(from, until, &needs)),
                all: (days(from), days(until)),
                froze: soils.froze(from, until, &needs),
            });
            from = until;
        }
        steps
    }

    /// Let chunks that are due grow, the nearest first. Those that don't have their snow catch up once they get it.
    pub(crate) fn grow_near(&mut self, centers: &[ChunkPos]) {
        let is_due = |(pos, last): (&ChunkPos, &f64)| {
            let near = chunks_from(centers, *pos) <= NEAR * NEAR;
            self.time - last >= if near { NEAR_INTERVAL } else { FAR_INTERVAL } || self.time < *last
        };
        let mut due: Vec<_> =
            self.grown.iter().filter(|&d| self.is_snowed(*d.0) && is_due(d)).map(|(pos, last)| (*pos, *last)).collect();
        due.sort_by_rank(|(pos, _)| chunks_from(centers, *pos));
        due.truncate(CHUNKS_PER_STEP);
        for (pos, last) in due {
            self.grow_wild(pos, last, self.time);
        }
    }

    /// Let what's wild in a chunk grow, as it has between two times.
    pub(crate) fn grow_wild(&mut self, pos: ChunkPos, from: f64, to: f64) {
        self.grown.insert(pos, to);
        self.know_soils(&[pos]);
        // All take a while to find, and nothing else that grows changes them.
        let (mut canopy, mut holes, mut cones) = (None, None, None);
        // Looked for again only once there's a new one, or one changed.
        let mut bushes = None;
        // Whether all that frost kills is gone, and nothing grew since.
        let mut frozen = false;
        let mut changed = false;
        for step in self.parts_of_turns(pos, from, to) {
            let seed = self.seed() ^ (step.turn as u32).wrapping_mul(0x9E37_79B1);
            if step.froze && !frozen {
                changed |= self.freeze_wild(pos, seed);
                frozen = true;
            }
            if step.warm.0 < step.warm.1 {
                frozen = false;
                let canopy = canopy.get_or_insert_with(|| Canopy::over_chunk(self, pos));
                changed |= self.grow_step(pos, seed, step.warm, canopy, &mut bushes);
                self.heal_bark(pos, seed, step.warm);
                let spots = cones.get_or_insert_with(|| self.cones_missing(pos));
                changed |= self.grow_cones(spots, seed, |chance| happens(chance, step.warm, plants::CONES.days));
            }
            // It's never too cold down there.
            let fungi = by(step.all.0, plants::FUNGI.days)..by(step.all.1, plants::FUNGI.days);
            let is_due = |&(x, z): &(i32, i32)| fungi.contains(&place_hash01(seed ^ 0xF1, x, z));
            let columns: Vec<_> = pos.columns().filter(is_due).collect();
            if !columns.is_empty() {
                let holes = holes.get_or_insert_with(|| self.holes(pos));
                changed |= self.come_up_below(pos, &columns, holes);
            }
        }
        if changed {
            // One for all of it: the middle, as chunks around it needn't be drawn anew.
            self.log_change(IVec3::new(pos.x * SIZE + SIZE / 2, 0, pos.z * SIZE + SIZE / 2), false);
        }
        self.find_plants(pos);
    }

    /// Let what's wild in a chunk grow since some time, and have snow that lay there since then, but not before the world
    /// began, take tall grass. Returns until when it has grown.
    pub(crate) fn grow_in_snow(&mut self, pos: ChunkPos, from: f64, past: &Past) -> f64 {
        self.know_soils(&[pos]);
        let mut grew = from.max(self.soils.get(&pos).map_or(0.0, |soils| soils.began));
        for lay in past.lay(under_clouds(self.middle(pos).raw())) {
            // What's still there falls later, on what's left.
            let until = self.time - lay.melted.unwrap_or(lay.began);
            if until > grew {
                self.grow_wild(pos, grew, until);
                self.lose_grass(pos, lay.most, lay.melted.is_some());
                grew = until;
            }
        }
        grew
    }

    /// Snow that was this deep at most in the open takes the tall grass that it lay around.
    fn lose_grass(&mut self, pos: ChunkPos, most: f32, melted: bool) {
        let reaches = self.snow_reaches(pos);
        for (x, z) in pos.columns() {
            let Some(Top { p: ground, .. }) = self.wild_top(x, z) else { continue };
            let Some(share) = reaches.get(&ground) else { continue };
            let p = ground + IVec3::Y;
            let layers = (most * share + self.snow_patch(x, z, 0)) as u8;
            let goes = goes_in_snow(0, layers) || (melted && goes_in_snow(layers, 0));
            if goes && self.at(p).is_some_and(|b| b.is_tall_grass() || b.is_flower()) {
                self.put(p, Block::Air);
                self.drop_grass_top(p);
            }
        }
        self.find_plants(pos);
    }

    fn grow_step(
        &mut self,
        pos: ChunkPos,
        seed: u32,
        warm: (f32, f32),
        canopy: &Canopy,
        bushes: &mut Option<Vec<IVec3>>,
    ) -> bool {
        let mut changed = false;
        // The chances of all that may happen, so that most columns needn't be looked at.
        let coming = by(warm.0, plants::GRASS.days)..by(warm.1, plants::GRASS.days);
        let growing = by(warm.1, grass::STAGE_DAYS);
        for (x, z) in pos.columns() {
            let (grows, comes) = (place_hash01(seed ^ 0x6206, x, z), place_hash01(seed ^ 0xC0E, x, z));
            let (comes_up, may_grow) = (coming.contains(&comes), grows < growing);
            // What came up before may already have grown.
            let when = |chance: f32, days: f32| -(1.0 - chance).ln() * days;
            let is_first = comes_up && when(comes, plants::GRASS.days) < when(grows, grass::STAGE_DAYS);
            let first = is_first.then(|| self.come_up(x, z, seed, canopy)).flatten();
            changed |= may_grow && self.go_on_growing(x, z, grows, warm, canopy);
            let later = (comes_up && !is_first).then(|| self.come_up(x, z, seed, canopy)).flatten();
            for came in first.into_iter().chain(later) {
                changed = true;
                if came.regrows() {
                    *bushes = None;
                }
            }
        }
        // Under a roof, they go by how warm it is there: see `Sim::tick_roofed`.
        let known: Vec<_> = bushes
            .take()
            .unwrap_or_else(|| self.bushes_in(pos).into_iter().filter(|&p| !self.is_under_any_roof(p)).collect());
        // Not one after the other, which would leave out the rest.
        let grew = known.iter().filter(|&&p| self.grow_bush(p, seed, warm, canopy.open(p))).count() > 0;
        changed |= grew;
        *bushes = (!grew).then_some(known);
        changed
    }

    /// The bushes and clover in a chunk, but only the highest in each column.
    pub(crate) fn bushes_in(&self, pos: ChunkPos) -> Vec<IVec3> {
        let Some(chunk) = self.chunk(pos) else { return Vec::new() };
        let highest = |(x, z)| Some(IVec3::new(x, chunk.under_sky(x, z).iter().rposition(|b| b.regrows())? as i32, z));
        pos.columns().filter_map(highest).collect()
    }

    /// Something may become of a bush or clover in the open.
    fn grow_bush(&mut self, p: IVec3, seed: u32, warm: (f32, f32), sky: f32) -> bool {
        let Some(here) = self.at(p) else { return false };
        // Another chance for each state, or it would go through several right after each other.
        let state = here.bush().map_or(0, |(_, bush)| bush as u32);
        let chance = place_hash01(seed ^ (0xB05 + state), p.x, p.z);
        let next = crops::regrows_to(here, Some(sky));
        let Some((next, _)) = next.filter(|(_, days)| happens(chance, warm, *days)) else { return false };
        self.turn_bush(p, next);
        true
    }

    /// A bush or clover is in another state from now on, or gone.
    fn turn_bush(&mut self, p: IVec3, next: Option<Block>) {
        match next {
            Some(next) => self.put(p, next),
            // The snow around it stays.
            None => self.set_snow(p, self.left_without(p)),
        }
    }

    fn wild_top(&self, x: i32, z: i32) -> Option<Top> {
        let column = self.chunk(ChunkPos::of_block(x, z))?.under_sky(x, z);
        // It's asked all the time.
        static ON: LazyLock<Table<bool>> = LazyLock::new(|| Block::table(|b| !is_over(b) && !b.lets_daylight_by()));
        let y = column.iter().rposition(|&b| ON[b as usize])?;
        let roofed = column[y + 1..].iter().any(|&b| !is_over(b));
        (y as i32 + 2 < HEIGHT).then_some(Top { p: IVec3::new(x, y as i32, z), roofed })
    }

    /// Something new may come up in a column, if there's room.
    fn come_up(&mut self, x: i32, z: i32, seed: u32, canopy: &Canopy) -> Option<Block> {
        let Top { p: ground, .. } = self.wild_top(x, z)?;
        let p = ground + IVec3::Y;
        let (Some(on), Some(Block::Air)) = (self.at(ground), self.at(p)) else { return None };
        let sky = Some(canopy.open(p));
        if let Some(berry) = self.new_bush(p, on, place_hash01(seed ^ 0xB054, x, z), sky) {
            let bush = berry.bush(Bush::Young);
            self.put(p, bush);
            return Some(bush);
        }
        if self.has_new_clover(p, on, place_hash01(seed ^ 0xC107, x, z), sky) {
            self.put(p, Block::SmallClover);
            return Some(Block::SmallClover);
        }
        let left = Cell::new(place_hash01(seed ^ 0xC0F, x, z));
        // Of all that comes up as often as grass would if it grew everywhere.
        let after =
            |share: f32, needs: &Needs| left.get() - share * needs.light.of(sky) * plants::GRASS.days / needs.days;
        let is_it = |share: f32, needs: &Needs| {
            left.set(after(share, needs));
            left.get() < 0.0
        };
        let world_seed = self.seed();
        let over_water = LazyCell::new(|| self.height_over_water(ground));
        let block = if on.is_grassy() && is_it(grass::density(world_seed, x, z), &plants::GRASS) {
            flowers::flower(world_seed, seed, x, z).unwrap_or(Block::TallGrass1)
        } else if is_it(if on.is_forest_floor() { MUSHROOM_SHARE } else { 0.0 }, &plants::MUSHROOMS) {
            Block::Mushroom
        } else if after(3.0, &plants::REEDS) >= 0.0 {
            // It's none of the 3 that are left, wherever they grow. How far the water is takes a while to tell.
            return None;
        } else if self.at(p + IVec3::Y) == Some(Block::Air)
            && *over_water <= 1.0
            && is_it(reed_share(world_seed, x, z, (on, ground.y), *over_water as i32), &plants::REEDS)
        {
            Block::Reeds
        } else if is_it(sedge_share(world_seed, x, z, on, *over_water <= 2.0), &plants::REEDS) {
            Block::Sedge
        } else if is_it(shrub_share(world_seed, x, z, on, false), &plants::REEDS) {
            Block::Shrub
        } else {
            return None;
        };
        self.put(p, block);
        Some(block)
    }

    /// Which bush comes up in a free spot, if one does: mostly near another, and of its kind.
    fn new_bush(&self, p: IVec3, on: Block, chance: f32, sky: Option<f32>) -> Option<Berry> {
        let usual = Berry::on(on)?;
        let light = plants::BUSH.light.of(sky) * plants::GRASS.days / plants::BUSH.days;
        // It takes a while to look around.
        if chance >= BUSH_SHARE * light {
            return None;
        }
        let bushes = in_bush_reach().filter_map(|by| match self.at(p + by)?.bush()? {
            (_, Bush::Dead) => None,
            (berry, _) => Some((by.x * by.x + by.z * by.z, berry)),
        });
        match bushes.min_by_key(|b| b.0) {
            Some((_, berry)) => Some(berry),
            None => (chance < LONE_BUSH_SHARE * light).then_some(usual),
        }
    }

    /// Whether clover comes up in a free spot: mostly near other clover.
    fn has_new_clover(&self, p: IVec3, on: Block, chance: f32, sky: Option<f32>) -> bool {
        let often = plants::CLOVER.light.of(sky) * plants::GRASS.days / plants::CLOVER.days;
        let (near, lone) = match on {
            _ if on.is_tilled() => (1.0, 0.0),
            _ if on.is_grassy() => (CLOVER_SHARE, LONE_CLOVER_SHARE),
            _ => return false,
        };
        // It takes a while to look around.
        chance < near * often
            && (chance < lone * often || in_bush_reach().any(|by| self.at(p + by).is_some_and(Block::is_clover)))
    }

    /// Fungi come up on dark floor in some columns of a chunk, wherever they have their spots there.
    fn come_up_below(&mut self, pos: ChunkPos, columns: &[(i32, i32)], holes: &[Hole]) -> bool {
        let mut comes = false;
        for floor in holes.iter().flat_map(|hole| &hole.floors) {
            let p = IVec3::new(pos.x * SIZE + i32::from(floor[0]), floor[1].into(), pos.z * SIZE + i32::from(floor[2]));
            if columns.contains(&(p.x, p.z))
                && bears_fungus(self.seed(), p)
                && self.at(p) == Some(Block::Air)
                && self.at(p - IVec3::Y).is_some_and(Block::is_solid)
                && self.buried(p) == 0
            {
                self.put(p, Block::CaveFungus);
                comes = true;
            }
        }
        comes
    }

    /// What's in a column may get higher or ripe, or something spreads onto it from beside.
    fn go_on_growing(&mut self, x: i32, z: i32, chance: f32, warm: (f32, f32), canopy: &Canopy) -> bool {
        let Some(Top { p: ground, .. }) = self.wild_top(x, z) else { return false };
        let p = ground + IVec3::Y;
        let (Some(on), Some(here)) = (self.at(ground), self.at(p)) else { return false };
        // How light it is takes a while to tell, and is only needed if it would grow in the best light.
        let grows = |days: f32, needs: &Needs| {
            let light = || needs.light.of(Some(canopy.open(p)));
            chance < by(warm.1, days) && happens(chance, warm, days / light().max(f32::MIN_POSITIVE))
        };
        if let Some(stage) = here.grass_stage().filter(|&stage| stage < grass::STAGES) {
            let above = self.at(p + IVec3::Y);
            let has_room = stage < grass::ONE_BLOCK || above.is_some_and(|b| b == Block::Air || b.is_grass_top());
            if has_room && grows(grass::days_to_next(stage), &plants::GRASS) {
                let (block, top) = Block::of_grass(stage + 1);
                self.put(p, block);
                if top != Block::Air {
                    self.put(p + IVec3::Y, top);
                }
                return true;
            }
        }
        // Nothing spreads quicker than grass.
        if chance >= by(warm.1, grass::STAGE_DAYS) {
            return false;
        }
        // Slabs, stairs and the like keep daylight from what's further below, but not from the ground they're on.
        let (ground, on, here) = if lets_spread_under(on) {
            // Doors are two blocks high.
            let below = ground - IVec3::Y * if on.is_door_top() { 2 } else { 1 };
            let Some(earth) = self.at(below) else { return false };
            (below, earth, on)
        } else {
            (ground, on, here)
        };
        let Some(spreads) = self.spreads_onto(ground, on, here) else { return false };
        let grown = if spreads.is_grassy() {
            grows(grass::STAGE_DAYS, &plants::GRASS)
        } else {
            grows(plants::MOSS.days, &plants::MOSS)
        };
        if grown {
            self.set(ground, spreads);
        }
        grown
    }

    /// What would spread onto some bare ground from beside it.
    fn spreads_onto(&self, p: IVec3, on: Block, above: Block) -> Option<Block> {
        let is_earth = on.earth() == Some(on);
        if !is_earth && !matches!(on, Block::Needles | Block::Peat) {
            return None;
        }
        let over = p + IVec3::Y;
        if !lets_spread_under(above) || self.buried(over) > 0 || self.is_soaked_with(over, above) {
            return None;
        }
        let around = (0..27).map(|i| p + IVec3::new(i % 3 - 1, i / 3 % 3 - 1, i / 9 - 1));
        let beside: Vec<_> = around.filter_map(|q| self.at(q)).filter(|b| SPREADING.contains(b)).collect();
        let is_beside = |b: &Block| beside.contains(b);
        if is_earth {
            return SPREADING.into_iter().find(|b| b.earth() == Some(on) && is_beside(b));
        }
        // Needles and peat are fine as they are. Only where it's as damp, or as dry, as moss or lichen likes it, that spreads.
        let suits = SPREADING.into_iter().any(|b| b.when_grazed() == Some(on) && is_beside(&b));
        let liked = suits.then(|| self.land.natural_top(p.x, p.z))?;
        (liked.when_grazed() == Some(on) && is_beside(&liked)).then_some(liked)
    }

    /// A hard frost takes what isn't under snow or a roof, but only the berries of bushes, and it cuts clover short, or kills it in grass.
    fn freeze_wild(&mut self, pos: ChunkPos, seed: u32) -> bool {
        let mut changed = false;
        for (x, z) in pos.columns() {
            let Some(Top { p, roofed: false }) = self.wild_top(x, z) else { continue };
            let p = p + IVec3::Y;
            let Some(here) = self.at(p) else { continue };
            let dies = || place_hash01(seed ^ 0xC1D, x, z) < CLOVER_DIES;
            match here.once_picked().filter(|_| here.regrows()) {
                Some(_) if here == Block::Clover && self.at(p - IVec3::Y).is_some_and(Block::is_grassy) && dies() => {
                    self.put(p, self.left_without(p));
                }
                Some(left) => self.put(p, left),
                _ if here.is_tall_grass() || here == Block::Mushroom => {
                    self.put(p, self.left_without(p));
                    self.drop_grass_top(p);
                }
                _ => continue,
            }
            changed = true;
        }
        changed
    }

    /// Trees that lost their bark may get it back.
    fn heal_bark(&mut self, pos: ChunkPos, seed: u32, warm: (f32, f32)) {
        for p in self.forage.stripped.get(&pos).cloned().unwrap_or_default() {
            if happens(place_hash01(seed ^ 0xBA2, p.x, p.z), warm, plants::BARK.days) || self.tree_at(p).is_none() {
                self.set_stripped(p, false);
            }
        }
    }

    /// Whether glass or the like is over what grows here.
    pub(crate) fn is_under_glass(&self, p: IVec3) -> bool {
        self.wild_top(p.x, p.z).is_some_and(|top| top.roofed && top.p.y + 1 == p.y)
    }

    /// Whether there's a roof over what grows here, of glass or anything else.
    pub(crate) fn is_under_any_roof(&self, p: IVec3) -> bool {
        self.wild_top(p.x, p.z).is_none_or(|top| top.roofed || top.p.y + 1 != p.y)
    }

    /// The bushes and clover that are under a roof.
    pub(crate) fn roofed_bushes(&self) -> Vec<IVec3> {
        self.forage.roofed.values().flatten().copied().collect()
    }
}

impl Sim {
    /// Bushes and clover under a roof grow, or freeze, by how warm it is there. What's under glass in a warm room bears berries
    /// in winter, too. Where no daylight gets in, bushes die.
    pub(crate) fn tick_roofed(&mut self) {
        let weather = self.weather();
        let seed = self.world.seed() ^ (self.world.time as u32).wrapping_mul(0x9E37_79B1);
        for p in self.world.roofed_bushes() {
            let Some(here) = self.world.at(p).filter(|b| b.regrows()) else { continue };
            let needs = plants::BERRIES.at(p);
            let soil = self.heat.temperature(&self.world, &weather, p - IVec3::Y);
            let warm = (ROOFED_INTERVAL / DAY) as f32 * needs.warmth(soil);
            let chance = place_hash01(seed ^ 0x600F, p.x, p.z);
            let next = if here.is_ripe_again() && needs.is_frost(soil) {
                here.once_picked()
            } else if let Some((next, days)) = crops::regrows_to(here, self.world.open_sky(p))
                && happens(chance, (0.0, warm), days)
            {
                next
            } else {
                continue;
            };
            self.world.turn_bush(p, next);
            self.world.log_change(p, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made;

    fn settled() -> World {
        let mut world = made::world(1, 4);
        world.prepare(0, 0);
        while !world.is_settled() {
            world.stream(&[ChunkPos::new(0, 0)]);
        }
        world
    }

    /// Only where things grow: not at the edge of what's loaded, which waits for its snow.
    fn all(world: &World, is: impl Fn(Block) -> bool) -> Vec<IVec3> {
        let grows = ChunkPos::new(0, 0).within(3).into_iter().filter(|&pos| world.is_snowed(pos));
        let columns = grows.flat_map(|pos| pos.columns());
        let cells = columns.flat_map(|(x, z)| (1..HEIGHT - 1).map(move |y| IVec3::new(x, y, z)));
        cells.filter(|&p| world.at(p).is_some_and(&is)).collect()
    }

    #[test]
    fn it_happens_as_often_however_often_someone_looks() {
        let mut count = 0;
        for i in 0..1000 {
            let chance = i as f32 / 1000.0;
            let once = happens(chance, (0.0, 0.25), 0.5);
            let parts = (0..10).filter(|&i| happens(chance, (i as f32 * 0.025, (i + 1) as f32 * 0.025), 0.5)).count();
            assert_eq!(parts, usize::from(once), "{chance}");
            count += parts;
        }
        assert!((count as f32 / 1000.0 - 0.39).abs() < 0.01, "a quarter day of a half: {count}");
        assert!(!happens(0.0, (0.1, 0.1), 0.5), "it was too cold");
    }

    #[test]
    fn grass_goes_through_every_stage_and_the_same_grows_whether_someone_stays_or_leaves() {
        let (mut stayed, mut left) = (settled(), settled());
        let stage = |world: &World, p: IVec3| {
            let stage = world.at(p)?.grass_stage()?;
            let above = world.at(p + IVec3::Y).filter(|b| b.is_grass_top()).unwrap_or_default();
            assert_eq!(above, Block::of_grass(stage).1, "{p}");
            assert!(world.at(p - IVec3::Y).is_some_and(Block::is_grassy), "{p}");
            Some(stage)
        };
        let new: Vec<_> = all(&left, |b| b.grass_stage().is_some()).into_iter().map(|p| (p, stage(&left, p))).collect();
        for stage in 1..=grass::STAGES {
            let count = new.iter().filter(|g| g.1 == Some(stage)).count();
            assert!(count > 2, "stage {stage}: {count} of {}", new.len());
        }
        left.let_grow(1.25);
        assert!(new.iter().all(|&(p, was)| stage(&left, p) >= was));
        let can: Vec<_> = new.iter().filter(|g| g.1 < Some(grass::STAGES)).collect();
        let grew = can.iter().filter(|g| stage(&left, g.0) > g.1).count();
        assert!(grew * 3 > can.len(), "{grew} of {}", can.len());
        (0..10).for_each(|_| stayed.let_grow(0.125));
        let grown =
            |world: &World| all(world, |b| b.is_plant()).into_iter().map(|p| (p, world.at(p))).collect::<Vec<_>>();
        assert!(grown(&left) != grown(&settled()));
        let (stayed, left) = (grown(&stayed), grown(&left));
        // Something that came up beside may have been in the shade, or in the way.
        let differ = stayed.iter().filter(|p| !left.contains(p)).count();
        assert!(stayed.len() > 1000 && differ * 30 < stayed.len(), "{differ} of {}", stayed.len());
    }

    #[test]
    fn what_is_gone_is_gone_and_others_come_up_elsewhere() {
        let mut world = settled();
        let is_bush = |b: Block| b.is_bush();
        let (bushes, grass) = (all(&world, is_bush), all(&world, Block::is_tall_grass));
        assert!(!bushes.is_empty() && !grass.is_empty());
        bushes.iter().chain(&grass).for_each(|&p| world.set(p, Block::Air));
        world.let_grow(6.0);
        assert!(all(&world, is_bush).len() < 6, "hardly any come up where there are none");
        let now = all(&world, Block::is_tall_grass);
        assert!(now.len() * 2 > grass.len(), "{} {}", now.len(), grass.len());
        assert!(now.iter().any(|p| !grass.contains(p)) && grass.iter().any(|p| !now.contains(p)));
    }

    #[test]
    fn nothing_comes_up_under_a_roof_unless_its_leaves() {
        let mut world = settled();
        let grass = all(&world, Block::is_tall_grass);
        grass.iter().for_each(|&p| world.set(p, Block::Air));
        for (x, z) in ChunkPos::new(0, 0).columns() {
            let roof = if x % 2 == 0 { Block::PackedSnow } else { Block::Planks };
            world.set(IVec3::new(x, HEIGHT - 3, z), roof);
        }
        let shaded = |p: &IVec3| ChunkPos::of_block(p.x, p.z) == ChunkPos::new(1, 0) && (p.x + p.z) % 3 == 0;
        for (x, z) in ChunkPos::new(1, 0).columns().filter(|&(x, z)| shaded(&IVec3::new(x, 0, z))) {
            world.set(IVec3::new(x, HEIGHT - 3, z), Block::SpruceLeaves);
        }
        world.let_grow(12.0);
        let (under, beside): (Vec<_>, Vec<_>) = all(&world, Block::is_tall_grass)
            .into_iter()
            .partition(|p| ChunkPos::of_block(p.x, p.z) == ChunkPos::new(0, 0));
        assert!(under.is_empty() && beside.len() > 100, "{} {}", under.len(), beside.len());
        assert!(beside.iter().any(shaded));
    }

    /// Make level ground of something in a chunk, with other earth in the middle, this far to each side. Returns where
    /// that is.
    fn bare(world: &mut World, around: Block, earth: Block, out: i32) -> Vec<IVec3> {
        for (x, z) in ChunkPos::new(0, 0).columns() {
            let is_bare = (x - 8).abs().max((z - 8).abs()) <= out;
            world.set(IVec3::new(x, 200, z), if is_bare { earth } else { around });
            (201..HEIGHT).for_each(|y| world.set(IVec3::new(x, y, z), Block::Air));
        }
        let columns = (-out..=out).flat_map(|x| (-out..=out).map(move |z| (x, z)));
        columns.map(|(x, z)| IVec3::new(8 + x, 200, 8 + z)).collect()
    }

    /// Let the chunk with that grow for half a stage of grass at a time, and return how much of some ground is left after each.
    fn left_of(world: &mut World, all: &[IVec3], earth: Block, times: u32) -> Vec<usize> {
        let pos = ChunkPos::new(0, 0);
        let count = |time: u32| {
            let canopy = Canopy::over_chunk(world, pos);
            world.grow_step(pos, time.wrapping_mul(0x9E37_79B1), (0.0, grass::STAGE_DAYS / 2.0), &canopy, &mut None);
            all.iter().filter(|p| world.at(**p) == Some(earth)).count()
        };
        (0..times).map(count).collect()
    }

    #[test]
    fn what_covers_the_ground_spreads_from_beside_onto_its_own_earth_but_not_under_a_roof() {
        use Block::*;
        let mut world = made::world(1, 1);
        world.prepare(0, 0);
        let dirt = bare(&mut world, Grass, Dirt, 4);
        let first = left_of(&mut world, &dirt, Dirt, 1)[0];
        assert!(first > 49 && world.at(IVec3::new(8, 200, 8)) == Some(Dirt), "it comes from outside: {first}");
        let left = left_of(&mut world, &dirt, Dirt, 80);
        assert!(left[5] > 0 && left[79] == 0, "{left:?}");

        let mut roofed = bare(&mut world, Grass, Dirt, 1);
        roofed.iter().for_each(|&p| world.set(p + IVec3::Y * 4, Planks));
        let alone = IVec3::new(2, 208, 2);
        world.set(alone, Dirt);
        roofed.push(alone);
        assert_eq!(left_of(&mut world, &roofed, Dirt, 50)[49], 10);

        for (around, cover, earth) in [(Moss, Moss, Dirt), (Grass, LushGrass, DarkEarth), (Grass, SandyLichen, Sand)] {
            let all = bare(&mut world, around, earth, 4);
            if around != cover {
                assert_eq!(left_of(&mut world, &all, earth, 50)[49], all.len(), "{around:?} spread onto {earth:?}");
                world.set(IVec3::new(8, 200, 8), cover);
            }
            left_of(&mut world, &all, earth, 300);
            assert!(all.iter().all(|&p| world.at(p) == Some(cover)), "{cover:?} doesn't spread");
        }
    }

    #[test]
    fn grass_spreads_under_all_that_is_not_a_full_block() {
        use Block::*;
        let not_full = [
            Air,
            Fence,
            Gate,
            Door,
            Slab,
            TopSlab,
            Stairs,
            Trapdoor,
            Table,
            Chair,
            Rug,
            Rails,
            Torch,
            StoneWall,
            Shrub,
            Web,
            ThinBirchLog,
        ];
        assert!(not_full.into_iter().all(lets_spread_under));
        let others =
            [Planks, Stone, Glass, SpruceLeaves, Water, ThinIce, IceLayer2, Snow1, Snow, PackedSnow, SnowyGrass3];
        assert!(!others.into_iter().any(lets_spread_under));

        let mut world = made::world(1, 1);
        world.prepare(0, 0);
        let mut left_under = |over: Block, higher: Block| {
            let dirt = bare(&mut world, Grass, Dirt, 1);
            for &p in &dirt {
                world.set(p + IVec3::Y, over);
                if over == Door {
                    world.set(p + IVec3::Y * 2, DoorTop);
                }
                world.set(p + IVec3::Y * 4, higher);
            }
            left_of(&mut world, &dirt, Dirt, 50)[49]
        };
        assert_eq!([Fence, Slab, Stairs, Door].map(|over| left_under(over, Air)), [0; 4]);
        assert_eq!(left_under(Planks, Air), 9);
        assert_eq!([Fence, Slab].map(|over| left_under(over, Planks)), [9; 2], "there's a roof over it");
    }

    #[test]
    fn frost_takes_grass_and_berries_but_not_bushes_nor_what_is_under_snow() {
        let mut world = settled();
        let grass = all(&world, |b| b.grass_stage().is_some());
        world.put(grass[0], Block::SnowyGrass3);
        let (bushes, shrubs) = (all(&world, Block::is_bush), all(&world, |b| b == Block::Shrub));
        assert!(!all(&world, Block::is_ripe_bush).is_empty() && !all(&world, |b| b == Block::Mushroom).is_empty());
        world.let_freeze();
        assert_eq!(all(&world, |b| b.is_tall_grass() || b.is_ripe_bush() || b == Block::Mushroom), []);
        assert_eq!((all(&world, Block::is_bush), all(&world, |b| b == Block::Shrub)), (bushes, shrubs));
        assert_eq!(world.at(grass[0]), Some(Block::SnowyGrass3));
        // Years later, too, it's neither bare nor all overgrown.
        for _ in 0..4 {
            world.let_freeze();
            world.let_grow(12.0);
        }
        let grassy = all(&world, Block::is_grassy).len();
        let share = all(&world, |b| b.grass_stage().is_some()).len() as f32 / grassy as f32;
        assert!((0.4..0.95).contains(&share), "{share}");
    }

    #[test]
    fn moss_only_comes_back_from_beside_and_where_it_was_damp() {
        let mut world = settled();
        let is_moss = |b: Block| b == Block::Moss;
        let in_moss = |world: &World, p: &IVec3| {
            let around = (-2..=2).flat_map(|x| (-2..=2).map(move |z| IVec3::new(x, 0, z)));
            around.into_iter().all(|by| world.at(*p + by) == Some(Block::Moss))
        };
        let moss = all(&world, is_moss);
        let middle = *moss.iter().find(|p| in_moss(&world, p)).expect("a patch of it");
        world.set(middle + IVec3::Y, Block::Air);
        world.set(middle, Block::Needles);
        let needles = all(&world, |b| b == Block::Needles).len();
        world.let_grow(30.0);
        assert_eq!(world.at(middle), Some(Block::Moss));
        // Where there were needles before, they stay.
        assert_eq!(all(&world, |b| b == Block::Needles).len(), needles - 1);
        // If all of it is gone, none comes back.
        let is_any = |b: Block| b == Block::Moss || b == Block::Lichen;
        let everywhere: Vec<_> = world.chunks.loaded().copied().collect();
        for (x, z) in everywhere.into_iter().flat_map(|pos| pos.columns()) {
            let top = (1..HEIGHT).rev().map(|y| IVec3::new(x, y, z)).find(|&p| world.at(p).is_some_and(is_any));
            if let Some(p) = top {
                world.put(p, Block::Needles);
            }
        }
        world.let_grow(30.0);
        assert_eq!(all(&world, is_moss), []);
    }

    #[test]
    fn fungi_come_up_in_the_dark_and_deep_down() {
        let mut world = settled();
        let deep = made::GROUND - 20;
        let hall: Vec<_> = (0..256).map(|i| IVec3::new(i % 16, deep, i / 16)).collect();
        for &p in &hall {
            world.put(p, Block::Mud);
            world.put(p + IVec3::Y, Block::Air);
        }
        // No more than a year at once counts.
        (0..3).for_each(|_| world.let_grow(2.0 * plants::FUNGI.days));
        let grew = |p: IVec3| world.at(p + IVec3::Y) == Some(Block::CaveFungus);
        let (spots, others): (Vec<_>, Vec<_>) = hall.iter().partition(|p| bears_fungus(world.seed(), **p + IVec3::Y));
        assert!(!others.into_iter().any(|p| grew(p)));
        let grown = spots.iter().filter(|p| grew(**p)).count();
        assert!(grown > spots.len() * 2 / 3, "{grown} of {}", spots.len());
    }

    /// Level moss in a chunk with bushes in some places, after so many warm days. `leaves` tells which columns have some high up.
    fn bushes_after(days: f32, bushes: &[(i32, i32, Bush)], leaves: impl Fn(i32, i32) -> bool) -> Vec<(IVec3, Bush)> {
        let mut world = made::world(1, 1);
        world.prepare(0, 0);
        bare(&mut world, Block::Moss, Block::Moss, 0);
        for (x, z) in ChunkPos::new(0, 0).columns().filter(|&(x, z)| leaves(x, z)) {
            world.set(IVec3::new(x, 210, z), Block::SpruceLeaves);
        }
        for &(x, z, bush) in bushes {
            world.set(IVec3::new(x, 201, z), Berry::Lingonberry.bush(bush));
        }
        for turn in 0..(days * 4.0) as u32 {
            let canopy = Canopy::over_chunk(&world, ChunkPos::new(0, 0));
            world.grow_step(ChunkPos::new(0, 0), turn.wrapping_mul(0x9E37_79B1), (0.0, 0.25), &canopy, &mut None);
        }
        let columns = ChunkPos::new(0, 0).columns().map(|(x, z)| IVec3::new(x, 201, z));
        columns.filter_map(|p| Some((p, world.at(p)?.bush()?.1))).collect()
    }

    #[test]
    fn bushes_in_deep_shade_get_unhealthy_then_die_and_are_gone_but_recover_in_the_light() {
        let some: Vec<_> = (0..64).map(|i| (4 + i % 8, 4 + i / 8, Bush::Ripe)).collect();
        let count = |days: f32, is: Bush| bushes_after(days, &some, |_, _| true).iter().filter(|b| b.1 == is).count();
        assert!(count(3.0, Bush::Unhealthy) > 10 && count(3.0, Bush::Dead) < 10);
        assert!(count(18.0, Bush::Dead) > 4, "about a fifth");
        assert!(bushes_after(100.0, &some, |_, _| true).is_empty());
        let ill = [(8, 8, Bush::Unhealthy)];
        let lit = bushes_after(40.0, &ill, |_, _| false);
        assert!(lit.iter().any(|b| (b.0.x, b.0.z) == (8, 8) && b.1 == Bush::Ripe), "{lit:?}");
    }

    #[test]
    fn a_bush_is_unhealthy_for_as_long_however_often_someone_looks() {
        let mut world = made::world(1, 1);
        world.prepare(0, 0);
        bare(&mut world, Block::Moss, Block::Moss, 0);
        let bushes: Vec<_> = ChunkPos::new(0, 0).columns().map(|(x, z)| IVec3::new(x, 201, z)).collect();
        bushes.iter().for_each(|&p| world.set(p, Berry::Blueberry.bush(Bush::Bare)));
        for step in 0..12 * 40 {
            let (turn, part) = (step / 40, (step % 40) as f32);
            let warm = (part / 160.0, (part + 1.0) / 160.0);
            for &p in &bushes {
                world.grow_bush(p, (turn as u32).wrapping_mul(0x9E37_79B1), warm, 0.0);
            }
        }
        let count = |is: Bush| bushes.iter().filter(|&&p| world.at(p) == Some(Berry::Blueberry.bush(is))).count();
        // After 3 days.
        let (unhealthy, dead) = (count(Bush::Unhealthy), count(Bush::Dead));
        assert!(unhealthy > 60 && dead * 4 < unhealthy, "{unhealthy} {dead}");
    }

    #[test]
    fn a_dead_bush_leaves_the_snow_around_it() {
        let mut world = made::world(1, 1);
        world.prepare(0, 0);
        let p = bare(&mut world, Block::Moss, Block::Moss, 0)[0] + IVec3::Y;
        world.set(p, Berry::Blueberry.bush(Bush::Dead));
        world.bury(p, 3);
        world.turn_bush(p, None);
        assert_eq!((world.at(p), world.buried(p)), (Some(Block::Snow3), 0));
    }

    #[test]
    fn young_bushes_come_up_in_the_sun_by_others_and_grow_into_a_big_cluster() {
        let one = [(8, 8, Bush::Bare)];
        let sunny = bushes_after(300.0, &one, |_, _| false);
        let near =
            |p: IVec3| sunny.iter().filter(|b| (b.0 - p).length_squared() <= BUSH_REACH * BUSH_REACH).count() - 1;
        let most = sunny.iter().map(|b| near(b.0)).max();
        assert!(sunny.len() > 20 && most > Some(6), "{} with up to {most:?} around one", sunny.len());
        let shady = bushes_after(300.0, &one, |x, z| (x + z) % 2 == 0);
        // It's lighter at the edge.
        assert!(!shady.iter().any(|b| b.0.x != 8 && (3..13).contains(&b.0.x) && (3..13).contains(&b.0.z)), "{shady:?}");
    }

    /// How many bushes there are, and how much clover, on real land after years, while trees grow, too. 40 years take a minute: `YEARS=40 cargo test --release
    /// report_bushes -- --ignored --nocapture`.
    #[test]
    #[ignore = "a report"]
    fn report_bushes() {
        let years = std::env::var("YEARS").map_or(40, |years| years.parse().expect("a number"));
        let report = |seed: u32| {
            let mut world = Sim::new(seed, 7).world;
            let middle = ChunkPos::containing(world.prepare(0, 0));
            while !world.is_settled() {
                world.stream(&[middle]);
            }
            let land: Vec<_> = middle.within(6).into_iter().filter(|&pos| world.is_snowed(pos)).collect();
            let mut out = format!("seed {seed}, {} chunks\nyear", land.len());
            Bush::ALL.iter().for_each(|bush| out += &format!(" {bush:?}"));
            out += " Clover Grassy";
            for year in 0..=years {
                if year % 5 == 0 || year < 3 {
                    let mut counts = [0; Bush::ALL.len()];
                    let (mut clover, mut grassy) = (0, 0);
                    let mut light = [0; 11];
                    for &pos in &land {
                        let canopy = Canopy::over_chunk(&world, pos);
                        for (x, z) in pos.columns() {
                            let Some(top) = world.wild_top(x, z) else { continue };
                            if Berry::on(world.at(top.p).unwrap_or_default()).is_some() {
                                light[(canopy.open(top.p + IVec3::Y) * 10.0) as usize] += 1;
                            }
                            clover += u32::from(world.at(top.p + IVec3::Y).is_some_and(Block::is_clover));
                            grassy += u32::from(world.at(top.p).is_some_and(Block::is_grassy));
                            if let Some((_, bush)) = world.at(top.p + IVec3::Y).and_then(Block::bush) {
                                counts[bush as usize] += 1;
                            }
                        }
                    }
                    out += &format!("\n{year} {counts:?} {clover} {grassy}");
                    out += &format!(" light of the ground they grow on, in tenths: {light:?}");
                }
                land.iter().for_each(|&pos| world.fall_behind(pos));
                world.time += YEAR;
                world.catch_up(&land);
            }
            println!("{out}");
        };
        std::thread::scope(|s| {
            (1..=4).for_each(|seed| {
                s.spawn(move || report(seed));
            })
        });
    }

    /// Level ground in a chunk with grown clover in its middle, after so many warm days: how much clover there is.
    fn clover_after(days: f32, ground: Block) -> usize {
        let mut world = made::world(1, 1);
        world.prepare(0, 0);
        let pos = ChunkPos::new(0, 0);
        for (x, z) in pos.columns() {
            world.set(IVec3::new(x, 200, z), ground);
        }
        world.set(IVec3::new(8, 201, 8), Block::Clover);
        let canopy = Canopy::over_chunk(&world, pos);
        let turn = (TURN / DAY) as f32;
        for i in 0..(days / turn) as u32 {
            world.grow_step(pos, i.wrapping_mul(0x9E37_79B1), (0.0, turn), &canopy, &mut None);
        }
        pos.columns().filter(|&(x, z)| world.at(IVec3::new(x, 201, z)).is_some_and(Block::is_clover)).count()
    }

    #[test]
    fn one_clover_fills_a_field_but_stays_sparse_in_the_grass() {
        // About a year where the player starts.
        assert!(clover_after(12.0, Block::Soil) > 230, "of 256");
        assert!(clover_after(12.0, Block::Grass) < 10);
        assert_eq!(clover_after(12.0, Block::Moss), 1);
    }

    #[test]
    fn clover_is_grown_again_a_while_after_it_is_cut_but_not_in_the_dark() {
        let to = |block: Block, sky| crops::regrows_to(block, sky);
        assert_eq!(to(Block::SmallClover, Some(1.0)), Some((Some(Block::Clover), plants::CLOVER_GROWS)));
        assert_eq!(to(Block::SmallClover, None), None);
        assert_eq!(to(Block::Clover, Some(1.0)), None);
        let mut world = settled();
        let p = all(&world, Block::is_grassy)[0] + IVec3::Y;
        world.set(p - IVec3::Y, Block::Soil);
        world.set(p, Block::Clover);
        world.freeze_wild(ChunkPos::of_block(p.x, p.z), 1);
        assert_eq!(world.at(p), Some(Block::SmallClover), "frost cuts it");
    }

    #[test]
    fn frost_kills_some_clover_in_grass_but_none_on_tilled_soil_or_that_was_cut() {
        let left = |ground: Block, clover: Block| {
            let mut world = made::world(1, 1);
            world.prepare(0, 0);
            let pos = ChunkPos::new(0, 0);
            for (x, z) in pos.columns() {
                world.set(IVec3::new(x, 200, z), ground);
                world.set(IVec3::new(x, 201, z), clover);
            }
            world.freeze_wild(pos, 1);
            pos.columns().filter(|&(x, z)| world.at(IVec3::new(x, 201, z)) == Some(Block::SmallClover)).count()
        };
        assert!((150..210).contains(&left(Block::Grass, Block::Clover)), "of 256");
        assert_eq!(left(Block::Soil, Block::Clover), 256);
        assert_eq!(left(Block::Grass, Block::SmallClover), 256);
    }

    #[test]
    fn bushes_under_glass_go_by_how_warm_it_is_there() {
        let mut sim = made::sim(1, 1);
        sim.collapses = false;
        made::settle(&mut sim);
        let p = sim.world.prepare(0, 0).floor().as_ivec3();
        let (bare, ripe) = (Berry::Raspberry.bush(Bush::Bare), Berry::Raspberry.bush(Bush::Ripe));
        sim.world.set(p - IVec3::Y, Block::Dirt);
        sim.world.set(p, ripe);
        sim.world.set(p + IVec3::Y * 3, Block::Glass);
        let pos = ChunkPos::of_block(p.x, p.z);
        sim.world.find_plants(pos);
        assert_eq!(sim.world.roofed_bushes(), [p]);
        sim.world.let_freeze();
        assert_eq!(sim.world.at(p), Some(ripe), "that's outside");
        sim.world.put(p, bare);
        sim.world.let_grow(40.0);
        assert_eq!(sim.world.at(p), Some(bare));
        for _ in 0..24 * 20 {
            sim.world.time += ROOFED_INTERVAL;
            sim.tick_roofed();
        }
        assert_eq!(sim.world.at(p), Some(ripe));
        // In the dark it dies, and is gone.
        sim.world.set(p + IVec3::Y * 3, Block::Planks);
        for _ in 0..24 * 120 {
            sim.world.time += ROOFED_INTERVAL;
            sim.tick_roofed();
        }
        assert_eq!(sim.world.at(p), Some(Block::Air));
    }

    #[test]
    fn snow_takes_the_grass_it_lay_around_once_it_melts_or_is_a_block_deep() {
        let mut world = settled();
        let pos = ChunkPos::new(0, 0);
        let grass = |world: &World| {
            all(world, Block::is_tall_grass).into_iter().filter(|p| ChunkPos::of_block(p.x, p.z) == pos).count()
        };
        let before = grass(&world);
        world.lose_grass(pos, 6.0, false);
        assert!(before > 0 && grass(&world) == before, "it still stands in that");
        world.lose_grass(pos, 0.5, true);
        assert!((1..before).contains(&grass(&world)), "{} of {before}", grass(&world));
        world.lose_grass(pos, 8.0, false);
        assert!(grass(&world) * 20 < before, "{} of {before}", grass(&world));
    }

    #[test]
    fn snow_that_never_got_under_a_tree_took_no_grass_there() {
        let mut world = settled();
        let pos = ChunkPos::new(0, 0);
        let under = |x: i32, z: i32| (x - 8).abs().max((z - 8).abs());
        for (x, z) in pos.columns() {
            (200..HEIGHT).for_each(|y| world.set(IVec3::new(x, y, z), Block::Air));
            world.set(IVec3::new(x, 200, z), Block::Grass);
            world.put(IVec3::new(x, 201, z), Block::TallGrass3);
            if under(x, z) <= 6 {
                world.set(IVec3::new(x, 206, z), Block::SpruceLeaves);
            }
        }
        world.lose_grass(pos, 3.0, true);
        let left = |x: i32, z: i32| world.at(IVec3::new(x, 201, z)) == Some(Block::TallGrass3);
        assert!(pos.columns().all(|(x, z)| under(x, z) <= 6 || !left(x, z)), "in the open");
        assert!(pos.columns().all(|(x, z)| under(x, z) > 3 || left(x, z)), "deep under it");
        assert!(!left(2, 8), "some blows in");
    }

    #[test]
    fn a_summer_is_not_missed_by_who_comes_back_in_winter() {
        let mut world = settled();
        let is_shrub = |b: Block| matches!(b, Block::Shrub | Block::Sedge);
        for p in all(&world, is_shrub) {
            world.put(p, Block::Air);
        }
        let near: Vec<_> = world.grown.keys().copied().collect();
        near.iter().for_each(|&pos| world.fall_behind(pos));
        world.time += 1.6 * YEAR;
        world.catch_up(&near);
        let snowy = all(&world, |b| b.lying_snow().is_some()).len();
        let shrubs = all(&world, is_shrub).len();
        assert!(snowy > 1000 && shrubs > 10, "{snowy} {shrubs}");
    }

    /// How many blocks of moss spread onto bare earth in a year, in a chunk that was left under snow and seen again in winter.
    fn spread_after_left_in_snow(is_built_on: bool) -> usize {
        let mut world = settled();
        let pos = ChunkPos::new(0, 0);
        for (x, z) in pos.columns() {
            (200..HEIGHT).for_each(|y| world.set(IVec3::new(x, y, z), Block::Air));
            world.set(IVec3::new(x, 200, z), if x % 16 == 0 { Block::Moss } else { Block::Dirt });
        }
        if is_built_on {
            world.set(IVec3::new(8, 201, 8), Block::Planks);
        }
        assert_eq!(world.is_built_on(pos), is_built_on);
        let ground = || pos.columns().map(|(x, z)| IVec3::new(x, 200, z));
        let moss = |world: &World| ground().filter(|&p| world.at(p) == Some(Block::Moss)).count();
        let snowy = |world: &World| ground().filter(|&p| world.snow_on(p) > 0).count();
        let mut pass = |years: f64| {
            // What spread before has taken nearly all of it.
            ground().filter(|p| p.x % 16 != 0).for_each(|p| world.set(p, Block::Dirt));
            world.fall_behind(pos);
            world.time += years * YEAR;
            world.catch_up(&[pos]);
            (moss(&world), snowy(&world))
        };
        let (left, now) = (pass(0.6), pass(1.0));
        assert!(left.1 > 200 && now.1 > 200, "it's under snow both times: {left:?} {now:?}");
        now.0 - pos.columns().filter(|(x, _)| x % 16 == 0).count()
    }

    #[test]
    fn moss_spreads_in_a_summer_between_two_winters_that_someone_came_by() {
        for is_built_on in [false, true] {
            let spread = spread_after_left_in_snow(is_built_on);
            assert!(spread > 20, "{spread}, built on: {is_built_on}");
        }
    }
}
