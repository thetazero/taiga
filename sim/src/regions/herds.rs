//! Deer live in herds. A herd is a size and a yearly route: it goes south along it in autumn, and back north in spring. Where
//! it is on a day, it counts as that region's deer, so it eats and is hunted there. Its size stays with it. Where it
//! stays, it moves on once there's too little left to live on, or too many wolves.
//!
//! Routes drift at random. Herds that get too big split, and small ones that meet become one.

use super::{CHUNKS, DEER, Regions, SIDE, YEAR_DAYS, warmth};

/// How many regions south of its summer place a herd goes, how many it goes in a day, and on which days of the year it
/// leaves.
const LONG: usize = 10;
const A_DAY: usize = 2;
const LEAVES: usize = 5;
const RETURNS: usize = 19;
/// By how many regions its summer place moves in a year, at most.
const DRIFTS: usize = 2;
/// How often it goes east or west rather than south.
const ASIDE: f32 = 0.25;
/// Above how many deer a herd splits, and below how many two that meet become one.
const SPLITS: f32 = 300.0;
const MERGES: f32 = 50.0;
/// In a new world, how many are in a herd, and how many chunks of land there are for each.
const STARTS: f32 = 100.0;
const LAND: u32 = 80 * (SIDE * SIDE) as u32;

#[derive(Clone)]
pub struct Herd {
    /// It keeps this for as long as there is any of it.
    pub tag: u32,
    pub size: f32,
    /// The regions it goes through, from its summer place to where it is in winter.
    pub route: Vec<u32>,
    /// Where it is on that.
    along: usize,
}

impl Herd {
    pub fn at(&self) -> usize {
        self.route[self.along] as usize
    }
}

impl Regions {
    /// Give a new world its herds.
    pub fn add_herds(&mut self) {
        let land: Vec<_> = (0..self.all.len())
            .filter(|&i| !self.all[i].swims && self.all[i].size * 2 >= (SIDE * SIDE) as u32)
            .collect();
        let chunks: u32 = land.iter().map(|&i| self.all[i].size).sum();
        for _ in 0..chunks / LAND {
            let at = land[(self.random.next() * land.len() as f32) as usize];
            self.add_herd(at as u32, STARTS);
        }
        self.count_herds();
    }

    fn add_herd(&mut self, at: u32, size: f32) {
        self.herds.push(Herd { tag: self.next_tag, size, route: vec![at], along: 0 });
        self.next_tag += 1;
    }

    /// One of them, at random.
    fn pick(&mut self, from: &[u32]) -> Option<u32> {
        from.get((self.random.next() * from.len() as f32) as usize).copied()
    }

    /// A way south from a region, at random. South is always towards where it's usually the warmest.
    fn find_route(&mut self, from: u32) -> Vec<u32> {
        let mut route = vec![from];
        while route.len() <= LONG {
            let here = &self.all[route[route.len() - 1] as usize];
            let warmer = |to: u32| warmth(self.all[to as usize].row()) - warmth(here.row());
            let new = here.beside.iter().map(|b| b.0).filter(|to| !route.contains(to));
            let (south, others): (Vec<_>, Vec<_>) = new.partition(|&to| warmer(to) > 0.0);
            let aside: Vec<_> = others.into_iter().filter(|&to| warmer(to) == 0.0).collect();
            let goes_aside = !aside.is_empty() && (south.is_empty() || self.random.next() < ASIDE);
            let Some(to) = self.pick(if goes_aside { &aside } else { &south }) else { break };
            route.push(to);
        }
        route
    }

    /// Once a day has passed: herds get as big as what's left of the deer where they are, and move on.
    pub(super) fn move_herds(&mut self) {
        let mut were = vec![0.0; self.all.len()];
        self.herds.iter().for_each(|h| were[h.at()] += h.size);
        for herd in &mut self.herds {
            herd.size *= self.all[herd.at()].count(DEER) / were[herd.at()];
        }
        let day = self.day % YEAR_DAYS;
        for i in 0..self.herds.len() {
            if day == LEAVES {
                let from = self.drift(self.herds[i].at() as u32);
                (self.herds[i].route, self.herds[i].along) = (self.find_route(from), 0);
            }
            (0..A_DAY).for_each(|_| self.step(i, (LEAVES..RETURNS).contains(&day)));
        }
        self.split_herds();
        self.merge_herds();
        self.count_herds();
    }

    /// Where a herd that was here leaves from this year.
    fn drift(&mut self, mut at: u32) -> u32 {
        for _ in 0..DRIFTS {
            let mut to = vec![at];
            to.extend(self.all[at as usize].beside.iter().map(|b| b.0));
            at = self.pick(&to).unwrap_or(at);
        }
        at
    }

    /// A herd goes on to the next region: south or back north if it isn't there yet, or else to where it's better,
    /// if it would get smaller here.
    fn step(&mut self, i: usize, south: bool) {
        let herd = &self.herds[i];
        let last = herd.route.len() - 1;
        if south && herd.along < last {
            self.herds[i].along += 1;
        } else if !south && herd.along > 0 {
            self.herds[i].along -= 1;
        } else if let Some(to) = self.better(herd.at()) {
            let herd = &mut self.herds[i];
            // In summer that's where it leaves from. In winter it has to find its way back, but not in circles.
            herd.route.truncate(if south { herd.route.iter().position(|r| *r == to).unwrap_or(last + 1) } else { 0 });
            herd.route.push(to);
            herd.along = herd.route.len() - 1;
        }
    }

    /// Which region beside this one is the best for deer, if there'd be fewer of them each day here and it's better there.
    fn better(&self, here: usize) -> Option<u32> {
        let good = |r: u32| self.all[r as usize].good(DEER);
        let best = self.all[here].beside.iter().map(|b| b.0).max_by(|a, b| good(*a).total_cmp(&good(*b)))?;
        let here = self.all[here].good(DEER);
        (here < 0.0 && good(best) > here).then_some(best)
    }

    fn split_herds(&mut self) {
        for i in 0..self.herds.len() {
            if self.herds[i].size > SPLITS {
                self.herds[i].size /= 2.0;
                // It goes the same way for now.
                self.herds.push(Herd { tag: self.next_tag, ..self.herds[i].clone() });
                self.next_tag += 1;
            }
        }
    }

    fn merge_herds(&mut self) {
        for i in 0..self.herds.len() {
            for j in 0..i {
                let (a, b) = (&self.herds[i], &self.herds[j]);
                if a.at() == b.at() && [a.size, b.size].iter().all(|size| (1.0..MERGES).contains(size)) {
                    // The bigger one leads.
                    let (from, to) = if a.size > b.size { (j, i) } else { (i, j) };
                    self.herds[to].size += std::mem::take(&mut self.herds[from].size);
                }
            }
        }
    }

    /// Those that are left are the deer where they are. Less than one is none.
    pub(super) fn count_herds(&mut self) {
        self.herds.retain(|h| h.size >= 1.0);
        self.all.iter_mut().for_each(|r| r.set_count(DEER, 0.0));
        for herd in &self.herds {
            let here = &mut self.all[herd.at()];
            here.set_count(DEER, here.count(DEER) + herd.size);
        }
    }

    /// The regions aren't the same anymore: `now` is what each became, if there's anything left of it.
    pub(super) fn keep_herds(&mut self, now: &[Option<u32>]) {
        for i in 0..self.herds.len() {
            let herd = &self.herds[i];
            let stays = |r: &u32| now[*r as usize];
            // Where it is, or else the nearest place on its route that's still there.
            let near = (0..herd.route.len()).filter(|&at| stays(&herd.route[at]).is_some());
            let Some(at) = near.min_by_key(|at| at.abs_diff(herd.along)) else {
                self.herds[i].size = 0.0;
                continue;
            };
            let still = |a: u32, b: u32| self.all[a as usize].beside.iter().any(|x| x.0 == b);
            let route: Vec<_> = herd.route.iter().map(stays).collect();
            // It can only go as far as the way is still open.
            let open = |a: usize, b: usize| route[a].zip(route[b]).is_some_and(|(a, b)| a == b || still(a, b));
            let first = (0..at).rev().take_while(|&n| open(n, n + 1)).last().unwrap_or(at);
            let last = (at + 1..route.len()).take_while(|&n| open(n - 1, n)).last().unwrap_or(at);
            let mut route: Vec<_> = route[first..=last].iter().flatten().copied().collect();
            let here = route[at - first];
            route.dedup();
            self.herds[i].along = route.iter().position(|r| *r == here).unwrap_or(0);
            self.herds[i].route = route;
        }
        self.count_herds();
    }
}

const _: () = assert!(CHUNKS / SIDE > LONG as i32);

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::*;

    const WOLF: usize = 2;

    /// A strip of good land, from the start's latitude south, with a herd at its northern end.
    fn strip(size: f32) -> Regions {
        let mut world = Regions::of(Ways::all_land(), vec![[1.0, 1.0, 0.0]; (CHUNKS * CHUNKS) as usize]);
        world.all.truncate(20 * (CHUNKS / SIDE) as usize);
        for (i, region) in world.all.iter_mut().enumerate() {
            region.beside = [i.checked_sub(100), Some(i + 100).filter(|i| *i < 2000)]
                .into_iter()
                .flatten()
                .map(|to| (to as u32, 20))
                .collect();
        }
        world.add_herd(0, size);
        world.count_herds();
        world
    }

    #[test]
    fn a_herd_goes_south_in_autumn_and_back_in_spring() {
        let mut world = strip(10.0);
        let mut on = |day: usize| {
            while world.day < day {
                world.pass();
            }
            world.herds[0].at() / 100
        };
        assert_eq!(on(LEAVES - 1), 0);
        let winter = on(RETURNS - 1);
        assert!(winter >= LONG - DRIFTS, "{winter}");
        assert!(on(RETURNS + 1) < winter);
        assert!(on(YEAR_DAYS + LEAVES - 1) <= DRIFTS);
    }

    #[test]
    fn a_herd_moves_on_from_where_theres_too_little_to_eat_or_too_many_wolves() {
        let mut world = strip(10.0);
        assert_eq!(world.better(500), None);
        world.all[500].has[GRASS] = 0.0;
        world.all[400].has[GRASS] *= 0.8;
        assert_eq!(world.better(500), Some(600));
        (world.herds[0].route, world.herds[0].along) = (vec![300, 400, 500], 2);
        world.step(0, true);
        assert_eq!(world.herds[0].route, [300, 400, 500, 600]);
        world.all[300].set_count(WOLF, 100.0);
        assert!(world.better(300).is_some());
        world.all[300].set_count(WOLF, 0.0);
        assert!(world.better(300).is_none());
        // It doesn't go in circles.
        world.all[600].has[GRASS] = 0.0;
        world.all[700].has[GRASS] = 0.0;
        world.all[500].has[GRASS] = world.all[500].full[GRASS];
        world.step(0, true);
        assert_eq!(world.herds[0].route, [300, 400, 500]);
    }

    #[test]
    fn the_deer_where_a_herd_is_are_that_herd() {
        let mut world = strip(100.0);
        for _ in 0..12 {
            world.pass();
            assert_eq!(world.herds.len(), 1);
            let herd = &world.herds[0];
            assert_eq!(world.all[herd.at()].count(DEER), herd.size);
            assert!((world.count(DEER) - f64::from(herd.size)).abs() < 0.01);
        }
        assert!(world.herds[0].at() > 500, "it went south");
        // Those that are killed are gone from the herd, wherever it is next.
        let at = world.herds[0].at();
        world.all[at].set_count(DEER, 5.0);
        world.pass();
        assert!((3.0..7.0).contains(&world.herds[0].size), "{}", world.herds[0].size);
    }

    #[test]
    fn big_herds_split_and_small_ones_that_meet_become_one() {
        let mut world = strip(SPLITS + 100.0);
        world.split_herds();
        assert_eq!(world.herds.iter().map(|h| h.size).collect::<Vec<_>>(), [200.0, 200.0]);
        world.merge_herds();
        world.count_herds();
        assert_eq!(world.herds.len(), 2);
        world.herds.iter_mut().for_each(|h| h.size = 20.0);
        world.merge_herds();
        world.count_herds();
        assert_eq!(world.herds.iter().map(|h| h.size).collect::<Vec<_>>(), [40.0]);
    }

    #[test]
    fn a_herd_goes_only_as_far_as_its_way_is_open() {
        let mut world = Regions::of(Ways::all_land(), vec![[1.0, 1.0, 0.0]; (CHUNKS * CHUNKS) as usize]);
        world.add_herd(0, 100.0);
        world.herds[0].route = world.find_route(0);
        world.count_herds();
        let mut ways = Ways::all_land();
        // A river all the way across, after 3 squares.
        (0..CHUNKS).for_each(|x| ways.set(ChunkPos { x, z: 3 * SIDE }, false, true));
        world.change(ways);
        let herd = &world.herds[0];
        assert!(herd.size == 100.0 && herd.route.iter().all(|r| world.all[*r as usize].row() < 3), "{:?}", herd.route);
    }
}
