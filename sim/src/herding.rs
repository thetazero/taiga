//! How the real ones of a herd stay together. Its spot is where the whole herd is, or goes to: see `regions::herds`. They
//! keep to a place between them and that, so they walk there together, and off loaded land if it's elsewhere. They only see
//! the way for a bit, so where they get no nearer, as under a cliff, they go around, or elsewhere: see `Headway`.

use crate::animals::{Animal, Kind};
use crate::birds::Alarm;
use crate::chunk::ChunkPos;
use crate::hash::HashMap;
use crate::paths::Aim;
use crate::regions::{GATHERS, middle_of};
use crate::{Flat, Point, Sim};
use glam::{Vec2, Vec3};

/// How far from the middle of its herd one grazes: at least this, and so much more the more there are.
const ROOM: f32 = 6.0;
const ROOM_EACH: f32 = 2.0;
/// How near one comes, of that, once it goes.
const COMES: f32 = 0.7;
/// How fast it goes there, in blocks per second, and how fast if it's far off, of how fast it can.
const WALKS: f32 = 1.6;
const HURRIES: f32 = 0.5;
/// The share of a herd that finds nothing to eat for all of it to move on.
const MOVES_ON: f32 = 0.25;
/// How much there is to eat at least for each of a herd where it goes, as far as that's loaded: two plants of grass.
const FEEDS_EACH: f32 = 6.0;
/// A herd that got no nearer to where it goes by so many blocks, in so many seconds, goes around.
const GAINS: f32 = 5.0;
const HELD_UP: f32 = 40.0;
/// It goes by every so many of the squares of a way that it found: see `detours`.
const CORNERS: usize = 3;
/// How near the edge of loaded land one leaves it, in blocks, if its herd goes on there.
const EDGE: f32 = 8.0;
/// From how far off one hears its herd's warning.
pub(crate) const WARNS: f32 = 60.0;

/// Where a herd's real ones keep to, and how far from there they may be.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Gathering {
    at: Point,
    /// Where the middle of them is now.
    middle: Point,
    room: f32,
    /// Whether it's where it was going.
    arrived: bool,
}

/// How a herd gets on that goes to its spot.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Headway {
    spot: Flat,
    /// Where it goes first, the next last, as it was held up.
    around: Vec<Flat>,
    /// How near it got to where it goes now, and the tick when it did.
    nearest: f32,
    since: u32,
    /// Whether it was held up already on its way to this spot.
    went_around: bool,
}

impl Headway {
    fn new(spot: Flat, ticks: u32) -> Self {
        Self { spot, around: Vec::new(), nearest: f32::INFINITY, since: ticks, went_around: false }
    }

    /// The middle of the herd is here now. While it `rests`, it isn't held up. `finds` tells the way around, if there's any.
    /// Returns whether it gives up on its spot: there's none, or that didn't help.
    fn go_on(
        &mut self,
        middle: Flat,
        room: f32,
        (rests, ticks): (bool, u32),
        finds: impl FnOnce(Flat) -> Option<Vec<Flat>>,
    ) -> bool {
        // It cuts corners, but not by as much as it's wide.
        if self.around.last().is_some_and(|to| to.distance(middle) <= room / 2.0) {
            self.around.pop();
            (self.nearest, self.since) = (f32::INFINITY, ticks);
        }
        let far = self.goal().distance(middle);
        if far < self.nearest - GAINS {
            (self.nearest, self.since) = (far, ticks);
        }
        if rests || self.around.is_empty() && far <= room {
            // It may have fled far from there.
            (self.nearest, self.since) = (far, ticks);
        }
        if ((ticks - self.since) as f32) < HELD_UP * crate::TICK_RATE {
            return false;
        }
        let found = if self.went_around { None } else { finds(self.spot) };
        // Without where it is already. The last is always one of them.
        let around = found.map(|way| way.into_iter().skip(1).rev().step_by(CORNERS).collect());
        let gives_up = around.is_none();
        self.around = around.unwrap_or_default();
        (self.nearest, self.since, self.went_around) = (f32::INFINITY, ticks, true);
        gives_up
    }

    fn goal(&self) -> Flat {
        self.around.last().copied().unwrap_or(self.spot)
    }
}

impl Gathering {
    /// Of so many around a point, that go to `spot`.
    fn of(count: usize, middle: Point, spot: Option<Flat>) -> Self {
        let room = room_for(count);
        let way = spot.map(|spot| spot - middle.xz()).filter(|way| way.length() > room).unwrap_or_default();
        let ahead = way.clamp_length_max(room);
        Self { at: middle + Vec3::new(ahead.x, 0.0, ahead.y), middle, room, arrived: ahead == Vec2::ZERO }
    }

    /// The same, for those that go around by here. However near that is, they don't stop there.
    fn by(count: usize, middle: Point, corner: Flat) -> Self {
        let room = room_for(count);
        let ahead = (corner - middle.xz()).normalize_or_zero() * room;
        Self { at: middle + Vec3::new(ahead.x, 0.0, ahead.y), middle, room, arrived: false }
    }
}

/// How far from its middle a herd of so many reaches.
fn room_for(count: usize) -> f32 {
    ROOM + ROOM_EACH * (count as f32).sqrt()
}

/// Whether so many deer find enough in some chunks, given how much there is in each. What isn't loaded is like the rest.
fn is_enough(chunks: impl Iterator<Item = Option<f32>>, count: usize) -> bool {
    let all: Vec<_> = chunks.collect();
    let food: f32 = all.iter().flatten().sum();
    let share = all.iter().flatten().count() as f32 / all.len() as f32;
    food >= FEEDS_EACH * count as f32 * share
}

impl Gathering {
    /// Where one goes that's here. It keeps its side of the herd, or they'd all get to the same place.
    fn place(&self, pos: Point) -> Point {
        let aside = (pos.xz() - self.middle.xz()).clamp_length_max(COMES * self.room);
        self.at + Vec3::new(aside.x, 0.0, aside.y)
    }

    /// Whether one that's here is about to go off loaded land with its herd. It couldn't walk there itself.
    pub(crate) fn takes_off(&self, animal: &Animal, is_loaded: impl Fn(Flat) -> bool) -> bool {
        let way = self.at.xz() - animal.pos.xz();
        animal.keeps_to_herd() && !is_loaded(self.at.xz()) && !is_loaded(animal.pos.xz() + way.clamp_length_max(EDGE))
    }
}

impl Animal {
    /// What it tells its herd when it notices something.
    pub(crate) fn warns(&self, danger: Point) -> Option<Alarm> {
        self.herd.map(|herd| Alarm { at: self.pos, danger, herd: Some(herd) })
    }

    /// Whether it goes where its herd does. Geese fly together instead, and swim by each other.
    fn keeps_to_herd(&self) -> bool {
        self.kind == Kind::Deer && !self.life.tame && !self.is_dead()
    }
}

impl Sim {
    /// Where each herd goes from where it is now.
    pub(crate) fn gather_herds(&mut self) {
        let mut herds: HashMap<u32, (Vec<Point>, usize)> = HashMap::default();
        for animal in self.animals.all.iter().filter(|a| a.keeps_to_herd()) {
            if let Some(tag) = animal.herd {
                let (all, rest) = herds.entry(tag).or_default();
                all.push(animal.pos);
                *rest += usize::from(animal.asleep || animal.dozes || animal.fear > 0.0);
            }
        }
        let spot = |tag| self.populations.regions().and_then(|regions| regions.herd_spot(tag));
        let (mut before, ticks) = (std::mem::take(&mut self.animals.headways), self.ticks);
        let (mut gathered, mut headways) = (HashMap::default(), HashMap::default());
        // Until all are there again, it's as it was.
        let waits = self.animals.are_aside();
        let mut lost = Vec::new();
        for (tag, (all, rest)) in herds {
            let Some(middle) = Point::middle_of(all.iter().copied()) else { continue };
            let headway = spot(tag).map(|spot| {
                if waits {
                    return before.remove(&tag).unwrap_or_else(|| Headway::new(spot, ticks));
                }
                let last = before.remove(&tag).filter(|h| h.spot == spot && h.since <= ticks);
                let mut headway = last.unwrap_or_else(|| Headway::new(spot, ticks));
                // The middle itself may be in a cliff.
                let room = room_for(all.len());
                let finds = |to| {
                    let far = |p: &&Point| p.distance(middle);
                    let from = all.iter().min_by(|a, b| far(a).total_cmp(&far(b)))?;
                    self.world.way_around(from.xz(), to, room)
                };
                if headway.go_on(middle.xz(), room, (2 * rest > all.len(), ticks), finds) {
                    lost.push((tag, all.len()));
                }
                headway
            });
            let corner = headway.as_ref().and_then(|h| h.around.last().copied());
            let gathering = match corner {
                Some(corner) => Gathering::by(all.len(), middle, corner),
                None => Gathering::of(all.len(), middle, headway.as_ref().map(|h| h.spot)),
            };
            gathered.insert(tag, gathering);
            headways.extend(headway.map(|h| (tag, h)));
        }
        if waits {
            headways.extend(before);
        }
        (self.animals.herds, self.animals.headways) = (gathered, headways);
        // Always in the same order.
        lost.sort_unstable();
        for (tag, count) in lost {
            let to = self.next_spot(tag, count);
            self.populations.move_on(tag, to, false);
        }
    }

    /// Whether there's enough to eat around a chunk for so many deer, given how much there is in those that were looked at.
    fn feeds_herd(&self, pos: ChunkPos, count: usize, known: &mut HashMap<ChunkPos, Option<f32>>) -> bool {
        let look = |pos| *known.entry(pos).or_insert_with(|| self.world.food_for(Kind::Deer, pos));
        is_enough(pos.within(GATHERS).into_iter().map(look), count)
    }

    /// Where else a herd of so many goes in its region, if there's anywhere with enough to eat, or off loaded land.
    fn next_spot(&mut self, tag: u32, count: usize) -> Option<ChunkPos> {
        let (mut random, mut known) = (self.animals.random.clone(), HashMap::default());
        let feeds = |pos| self.feeds_herd(pos, count, &mut known);
        let to = self.populations.regions().and_then(|r| r.next_spot(tag, &mut random, feeds));
        self.animals.random = random;
        to
    }

    /// Each day herds get another spot, which goes by what can grow there. If that's on loaded land without enough to eat,
    /// they go elsewhere. Those that go to their spot already, or are there, only move on once they find nothing.
    pub(crate) fn skip_bare_spots(&mut self) {
        let Some(regions) = self.populations.regions() else { return };
        for (tag, spot, count) in regions.deer_that_come() {
            let goes_there = self.animals.headways.get(&tag).is_some_and(|h| h.spot == middle_of(spot));
            if goes_there || self.feeds_herd(spot, count, &mut HashMap::default()) {
                continue;
            }
            if let Some(to) = self.next_spot(tag, count) {
                self.populations.move_on(tag, Some(to), false);
            }
        }
    }

    /// Herds go on from where they are once there's too little left to eat, to where there's more.
    pub(crate) fn move_herds_on(&mut self) {
        let mut herds: HashMap<u32, (u32, u32)> = HashMap::default();
        for animal in self.animals.all.iter().filter(|a| a.keeps_to_herd()) {
            if let Some(tag) = animal.herd.filter(|tag| self.animals.herds.get(tag).is_some_and(|h| h.arrived)) {
                let (all, hungry) = herds.entry(tag).or_default();
                (*all, *hungry) = (*all + 1, *hungry + u32::from(animal.finds_nothing));
            }
        }
        let is_bare = |(all, hungry): (u32, u32)| hungry as f32 > MOVES_ON * all as f32;
        let mut on: Vec<_> = herds.into_iter().filter(|h| is_bare(h.1)).map(|h| (h.0, h.1.0)).collect();
        // Always in the same order.
        on.sort_unstable();
        for (tag, count) in on {
            let to = self.next_spot(tag, count as usize);
            self.populations.move_on(tag, to, true);
            // They look again where they get to.
            self.animals.all.iter_mut().filter(|a| a.herd == Some(tag)).for_each(|a| {
                (a.finds_nothing, a.looked[Aim::Meal as usize]) = (false, 0);
            });
        }
    }

    /// Go after its herd, if that's too far off: how it moves.
    pub(crate) fn keep_to_herd(&self, animal: &mut Animal) -> Option<Vec3> {
        if !animal.keeps_to_herd() || animal.pull.is_some() {
            return None;
        }
        let herd = *self.animals.herds.get(&animal.herd?)?;
        let Gathering { at, room, .. } = herd;
        let far = at.xz().distance(animal.pos.xz());
        let near = if animal.is_under_way(Aim::Flock) { COMES * room } else { room };
        if far < near {
            return None;
        }
        let to = herd.place(animal.pos);
        let to = self.world.place_to_stand(to).unwrap_or(to);
        if !self.gets_to(animal, Aim::Flock, to) {
            return None;
        }
        let speed = if far > 2.0 * room { HURRIES * animal.speed() } else { WALKS };
        Some(animal.walk(&self.world, speed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Input;
    use crate::regions::GOOD_LAND;

    #[test]
    fn a_herd_goes_to_its_spot_a_bit_at_a_time() {
        let middle = Point::from(Vec3::new(10.0, 5.0, 10.0));
        let to = |x: f32| Gathering::of(25, middle, Some(Vec2::new(x, 10.0).into())).at;
        assert_eq!([10.0, 20.0, 500.0].map(|x| to(x).distance(middle)), [0.0, 0.0, 16.0]);
        assert!((to(500.0) - middle).x > 0.0);
        assert!(Gathering::of(100, middle, None).room > Gathering::of(5, middle, None).room);
        let by = Gathering::by(25, middle, Vec2::new(12.0, 10.0).into());
        assert!(!by.arrived && by.at.distance(middle) > 15.0, "it goes on past a corner");
    }

    #[test]
    fn each_keeps_its_side_of_the_herd() {
        let middle = Point::from(Vec3::new(10.0, 5.0, 10.0));
        let herd = Gathering::of(25, middle, Some(Vec2::new(500.0, 10.0).into()));
        let off = |z: f32| herd.place(middle + Vec3::Z * z) - herd.at;
        assert_eq!([-5.0, 0.0, 5.0].map(|z| off(z).z), [-5.0, 0.0, 5.0]);
        assert!(off(300.0).length() < herd.room, "those that strayed come back");
    }

    #[test]
    fn a_herd_thats_held_up_goes_around_and_then_on() {
        let at = |x: f32, z: f32| Flat::from(Vec2::new(x, z));
        let late = (HELD_UP * crate::TICK_RATE) as u32;
        let (spot, room) = (at(500.0, 0.0), 10.0);
        let mut begun = Headway::new(spot, 0);
        begun.go_on(at(0.0, 0.0), room, (false, 0), |_| None);
        // Where it goes once it's here then, if it finds this way.
        let goes = |x: f32, when, way: Option<Vec<Flat>>| {
            let mut headway = begun.clone();
            headway.go_on(at(x, 0.0), room, when, |_| way);
            headway
        };
        assert_eq!(goes(1.0, (false, late - 1), None).goal(), spot);
        assert_eq!(goes(2.0 * GAINS, (false, late), None).goal(), spot, "it gets nearer");
        assert_eq!(goes(1.0, (true, late), None).goal(), spot, "it sleeps");
        let mut fled = goes(-200.0, (true, late), None);
        fled.go_on(at(-200.0 + 2.0 * GAINS, 0.0), room, (false, 2 * late), |_| None);
        assert_eq!(fled.goal(), spot, "it comes back");
        let way: Vec<_> = (0..=2 * CORNERS).map(|i| at(1.0, 10.0 * i as f32)).collect();
        let mut around = goes(1.0, (false, late), Some(way.clone()));
        for to in [way[CORNERS], way[2 * CORNERS]] {
            assert_eq!(around.goal(), to);
            around.go_on(to, room, (false, late + 1), |_| None);
        }
        assert_eq!(around.goal(), spot);
    }

    #[test]
    fn a_herd_gives_up_on_a_spot_if_theres_no_way_or_that_doesnt_help() {
        let at = |x: f32| Flat::from(Vec2::new(x, 0.0));
        let late = (HELD_UP * crate::TICK_RATE) as u32;
        let held_up = |way: Option<Vec<Flat>>| {
            let mut headway = Headway::new(at(500.0), 0);
            [0, late, late + 1, 2 * late + 1].map(|ticks| headway.go_on(at(0.0), 10.0, (false, ticks), |_| way.clone()))
        };
        assert_eq!(held_up(None), [false, true, false, true]);
        assert_eq!(held_up(Some((0..9).map(|i| at(10.0 * i as f32)).collect())), [false, false, false, true]);
    }

    #[test]
    fn what_isnt_loaded_isnt_taken_for_bare() {
        let enough = 10.0 * FEEDS_EACH;
        assert!(is_enough([Some(enough), Some(0.0)].into_iter(), 10));
        assert!(!is_enough([Some(enough / 3.0), Some(0.0)].into_iter(), 10));
        assert!(is_enough([Some(enough / 3.0), None, None, None].into_iter(), 10));
        assert!(is_enough([None, None].into_iter(), 10));
    }

    /// Some deer of a herd in a field, this far apart.
    fn herd(apart: f32) -> Sim {
        let mut sim = crate::made::sim(1, 2);
        sim.animals.spawning = false;
        sim.animals.all.clear();
        for i in 0..5 {
            let at = sim.player.pos + Vec3::new(20.0, 0.0, (i as f32 - 2.0) * apart);
            let pos = sim.world.place_to_stand(at).expect("it's a field");
            let mut deer = Animal::at(Kind::Deer, pos);
            (deer.herd, deer.food) = (Some(3), 1.0);
            sim.animals.all.push(deer);
        }
        sim
    }

    fn farthest(sim: &Sim) -> f32 {
        let all = &sim.animals.all;
        let far = all.iter().flat_map(|a| all.iter().map(|b| a.pos.distance(b.pos)));
        far.fold(0.0, f32::max)
    }

    #[test]
    fn those_that_strayed_come_back_to_their_herd() {
        let mut sim = herd(8.0);
        assert!(farthest(&sim) > 30.0);
        let herd = Gathering::of(5, sim.animals.all[2].pos, None);
        let together = (0..30 * crate::TICK_RATE as u32).any(|_| {
            sim.tick(&Input::default());
            farthest(&sim) < 2.0 * herd.room
        });
        assert!(together, "{} {}", farthest(&sim), herd.room);
    }

    #[test]
    fn what_one_notices_scares_only_its_herd() {
        let mut sim = herd(3.0);
        sim.animals.all[4].herd = None;
        let alarm = sim.animals.all[0].warns(sim.player.pos).unwrap();
        let world = &sim.world;
        sim.animals.all.iter_mut().for_each(|a| a.hear_alarm(world, &alarm));
        let scared: Vec<_> = sim.animals.all.iter().map(|a| a.fear > 0.0).collect();
        assert_eq!(scared, [true, true, true, true, false]);
    }

    /// Let a herd go to a spot this far east, until it's there or none of it is real anymore.
    fn walk_to(east: f32) -> (Sim, u32) {
        let mut sim = herd(3.0);
        sim.animals.spawning = true;
        let mut regions = GOOD_LAND.clone();
        let to = sim.player.pos + Vec3::X * east;
        let to = ChunkPos::of_block(to.x.floor() as i32, to.z.floor() as i32);
        let tag = regions.add_real_herd(Kind::Deer, to, 5);
        sim.animals.all.iter_mut().for_each(|a| a.herd = Some(tag));
        sim.populations.set(regions, &sim.world.chunks);
        // Nobody's there to run from.
        sim.player.pos.x -= 25.0;
        for _ in 0..90 * crate::TICK_RATE as u32 {
            sim.tick(&Input::default());
            if sim.animals.herds.get(&tag).is_none_or(|herd| herd.arrived) {
                break;
            }
        }
        (sim, tag)
    }

    fn of(sim: &Sim, tag: u32) -> Vec<Point> {
        sim.animals.all.iter().filter(|a| a.herd == Some(tag)).map(|a| a.pos).collect()
    }

    #[test]
    fn a_herd_walks_to_its_next_spot() {
        let (sim, tag) = walk_to(-30.0);
        let (all, spot) = (of(&sim, tag), sim.populations.regions().unwrap().herd_spot(tag).unwrap());
        assert_eq!(all.len(), 5);
        assert!(
            all.iter().all(|at| at.xz().distance(spot) < 25.0),
            "{:?}",
            all.iter().map(|a| a.xz().distance(spot)).collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_herd_moves_on_from_where_theres_nothing_left_to_eat() {
        let (mut sim, tag) = walk_to(-30.0);
        let spot = |sim: &Sim| sim.populations.regions().unwrap().herd_spot(tag).unwrap();
        let first = spot(&sim);
        sim.gather_herds();
        sim.animals.all.iter_mut().for_each(|a| a.finds_nothing = false);
        let mut hungry = |count: usize| {
            sim.animals.all.iter_mut().filter(|a| a.herd == Some(tag)).take(count).for_each(|a| a.finds_nothing = true);
            sim.move_herds_on();
            spot(&sim) != first
        };
        assert_eq!([1, 3].map(&mut hungry), [false, true]);
    }

    #[test]
    fn a_herd_doesnt_set_out_for_a_bare_spot() {
        let (mut sim, tag) = walk_to(-30.0);
        let spot = |sim: &Sim| sim.populations.regions().unwrap().herd_spot(tag).unwrap();
        let first = spot(&sim);
        let stays = |sim: &mut Sim| {
            sim.skip_bare_spots();
            spot(sim) == first
        };
        let there = std::mem::take(&mut sim.animals.headways);
        assert!(stays(&mut sim), "there's enough");
        sim.world.forage.clear_all();
        sim.animals.headways = there;
        assert!(stays(&mut sim), "it's there already");
        sim.animals.headways.clear();
        assert!(!stays(&mut sim));
    }

    #[test]
    fn a_herd_that_leaves_walks_off_loaded_land() {
        let (sim, tag) = walk_to(400.0);
        assert!(of(&sim, tag).is_empty(), "they're numbers");
        let herd = sim.populations.regions().unwrap().herds.iter().find(|h| h.tag == tag).unwrap();
        assert!((herd.size - 5.0).abs() < 0.01, "{}", herd.size);
    }
}
