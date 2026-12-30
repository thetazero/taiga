//! What the weather does to loaded chunks, each in its turn: heat passes in their ground and water, and snow falls and melts.
//! And how chunks catch up with that once they're loaded.

use crate::chunk::ChunkPos;
use crate::chunk::SIZE;
use crate::chunk::chunks_from;
use crate::noise::hash;
use crate::ranks::Sorts;
use crate::torus::wrap_cell;
use crate::{Heat, TICK, TICK_RATE, Weather, World};
use std::time::Instant;

/// Ticks between a chunk's turns to get snow, or for it to melt there. They're not all at once.
pub(crate) const TURN: u32 = 30 * TICK_RATE as u32;
/// Chunks in a square this wide have their turns within `GROUP_TURN` ticks, and what changed is logged after
/// that. So most of them are drawn anew once, rather than each time that one next to them changes.
const GROUP: i32 = 4;
const GROUP_TURN: u32 = 20;
const _: () = assert!(TURN.is_multiple_of(GROUP_TURN) && (GROUP * GROUP) as u32 <= GROUP_TURN);
/// How many chunks catch up in a tick, at most: see `pace`.
const CATCH_UP: usize = 2;

impl World {
    /// Some chunks have their turn.
    pub(crate) fn pass_weather(&mut self, weather: &Weather, heat: &Heat) {
        let tick = self.snow_tick();
        if tick.is_multiple_of(GROUP_TURN) {
            self.log_snow();
        }
        let seed = self.seed();
        let turn = |p: &ChunkPos| {
            let group = |v: i32| wrap_cell(v.div_euclid(GROUP), GROUP * SIZE);
            let group = hash(seed, group(p.x), group(p.z)) % (TURN / GROUP_TURN);
            group * GROUP_TURN + (p.x.rem_euclid(GROUP) * GROUP + p.z.rem_euclid(GROUP)) as u32
        };
        let now: Vec<_> = self
            .chunks
            .loaded()
            .copied()
            .filter(|p| turn(p) == tick % TURN)
            .filter(|p| self.caught_up.contains(p))
            .collect();
        for pos in now {
            if !self.is_surrounded(pos) {
                self.fall_behind(pos);
                continue;
            }
            // Before it snows on them.
            self.turn_leaves(pos);
            let seconds = TURN as f32 * TICK;
            self.pass_heat(pos, weather, heat, seconds);
            self.pass_snow(pos, weather, heat, seconds, tick / TURN);
        }
    }

    /// Let chunks catch up with the snow that fell and melted while they weren't loaded, the nearest first.
    pub(crate) fn catch_up_near(&mut self, centers: &[ChunkPos]) {
        let mut behind: Vec<_> = self.behind().collect();
        behind.sort_by_rank(|pos| chunks_from(centers, *pos));
        behind.truncate(CATCH_UP);
        for pos in behind {
            if !self.pace.has_time() {
                break;
            }
            let start = Instant::now();
            self.catch_up(&[pos]);
            self.pace.add(start.elapsed());
        }
        self.pace.go_on();
    }

    pub(crate) fn catch_up(&mut self, chunks: &[ChunkPos]) {
        if chunks.is_empty() {
            return;
        }
        self.turnover += 1;
        let past = self.past();
        for &pos in chunks {
            self.caught_up.insert(pos);
            // Before it snows on them.
            self.tend(pos);
            let before = (self.chunks[&pos].clone(), self.buried_in(pos));
            self.fell_shares(pos);
            let from = self.snowed.remove(&pos);
            // What came up before the snow that lies by now is under that, and nothing comes up through it. It may have grown
            // for a bit after it stopped to get its snow.
            let grew = self.grown.get(&pos).copied().or(from).unwrap_or(f64::NEG_INFINITY);
            let bare = self.time - past.bare_ago(crate::climate::under_clouds(self.middle(pos).raw()));
            let anew = self.has_new_snow(pos, from);
            self.turn_leaves(pos);
            // First, so that snow falls on it.
            self.catch_up_heat(pos, &past, from);
            // Before anything grows, or what lay here in spring would keep it from coming up all summer.
            self.melt_old_snow(pos, &past, from, anew);
            let grew = if anew { self.grow_in_snow(pos, grew, &past) } else { grew };
            self.grow_wild(pos, grew, bare.max(grew));
            self.catch_up_snow(pos, &past, from, anew);
            self.grow_wild(pos, bare.max(grew), self.time);
            self.eat_shares(pos);
            self.log_changes_since(pos, &before.0, &before.1);
            if self.is_built_on(pos) {
                // What held something up may have melted, or been taken away right before everyone left.
                self.disturbed.insert(pos);
            }
        }
        self.unslid.extend(chunks);
        self.shed_snow();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_time_left_only_one_chunk_catches_up_until_that_is_made_up_for() {
        let here = [ChunkPos::new(0, 0)];
        let mut world = crate::made::world(1, 4);
        world.pace.begin(Instant::now());
        // The first only asks for land.
        (0..4).for_each(|_| world.stream(&here));
        assert_eq!(world.caught_up.len(), 1);
        assert!(world.behind().next().is_some());
    }
}
