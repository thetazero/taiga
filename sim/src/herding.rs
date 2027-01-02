//! How the real ones of a herd stay together. Its spot is where the whole herd is, or goes to: see `regions::herds`. They
//! keep to a place between them and that, so they walk there together, and off loaded land if it's elsewhere. They only see
//! the way for a bit, so where they get no nearer, as under a cliff, they go around, or elsewhere: see `Headway`.
//! Those that have no way off loaded land when their herd leaves become a herd of their own.

use crate::animals::{Animal, Kind};
use crate::birds::Alarm;
use crate::ecology::HUNGRY;
use crate::hash::HashMap;
use crate::paths::Aim;
use crate::ranks::Sorts;
use crate::species::Moves;
use crate::{Flat, Point, Sim, Turn};
use glam::{Vec2, Vec3};

/// How far from the middle of its herd one grazes: at least this, and so much more the more there are.
const ROOM: f32 = 6.0;
const ROOM_EACH: f32 = 2.0;
/// How near one comes, of that, once it goes.
const COMES: f32 = 0.7;
/// How fast it goes there if it's far off, of how fast it can.
const HURRIES: f32 = 0.5;
/// The share of a herd that finds nothing to eat for all of it to move on.
const MOVES_ON: f32 = 0.25;
/// A herd that got no nearer to where it goes by so many blocks, in so many seconds, goes around.
const GAINS: f32 = 5.0;
const HELD_UP: f32 = 40.0;
/// After how many seconds those that were stuck see again whether they get away.
const TRIES_AGAIN: f32 = 300.0;
/// How near the edge of loaded land one leaves it, in blocks, if its herd goes on there.
const EDGE: f32 = 8.0;
/// From how far off one hears its herd's warning.
pub(crate) const WARNS: f32 = 60.0;

/// How far from danger a herd's next spot is at least, in blocks: farther than its real ones reach, and they hear.
const SAFE: f32 = 80.0;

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
#[derive(Clone)]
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

    /// The middle of the herd is here now. While it `rests`, it isn't held up. `looks` looks for a way around, or returns
    /// nothing if that has to wait.
    /// Returns whether it gives up on its spot: there's none, or that didn't help.
    fn go_on(
        &mut self,
        middle: Flat,
        room: f32,
        (rests, ticks): (bool, u32),
        looks: impl FnOnce(Flat) -> Option<Option<Vec<Flat>>>,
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
        if !self.is_held_up(ticks) {
            return false;
        }
        let looked = if self.went_around { Some(None) } else { looks(self.spot) };
        let Some(way) = looked else { return false };
        let gives_up = way.is_none();
        self.around = way.unwrap_or_default();
        self.around.reverse();
        (self.nearest, self.since, self.went_around) = (f32::INFINITY, ticks, true);
        gives_up
    }

    fn is_held_up(&self, ticks: u32) -> bool {
        (ticks - self.since) as f32 >= HELD_UP * crate::TICK_RATE
    }

    fn goal(&self) -> Flat {
        self.around.last().copied().unwrap_or(self.spot)
    }
}

impl Gathering {
    /// Of so many around a point, that go to `spot`.
    fn of(count: usize, middle: Point, spot: Option<Flat>) -> Self {
        let room = room_for(count, (ROOM, ROOM_EACH));
        let way = spot.map(|spot| spot - middle.xz()).filter(|way| way.length() > room).unwrap_or_default();
        let ahead = way.clamp_length_max(room);
        Self { at: middle + Vec3::new(ahead.x, 0.0, ahead.y), middle, room, arrived: ahead == Vec2::ZERO }
    }

    /// The same, for those that go around by here. However near that is, they don't stop there.
    fn by(count: usize, middle: Point, corner: Flat) -> Self {
        let room = room_for(count, (ROOM, ROOM_EACH));
        let ahead = (corner - middle.xz()).normalize_or_zero() * room;
        Self { at: middle + Vec3::new(ahead.x, 0.0, ahead.y), middle, room, arrived: false }
    }
}

/// How far from its middle a herd or flock of so many reaches: at least so far, and so much more the more there are.
pub(crate) fn room_for(count: usize, (least, each): (f32, f32)) -> f32 {
    least + each * (count as f32).sqrt()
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

/// Whether a herd that's here, and reaches so far, gets away from danger if it goes to a spot, and doesn't have to come by
/// it. If that's among them, any way is as good, and if they're there already, they stay.
fn is_safe((here, room): (Flat, f32), danger: Flat, spot: Flat) -> bool {
    let is_near = |at: Flat| here.distance(at) < room;
    spot.distance(danger) > SAFE && (is_near(danger) || is_near(spot) || (spot - here).dot(here - danger) >= 0.0)
}

/// How a herd's real ones fare.
#[derive(Default)]
struct Hunger {
    all: u32,
    find_nothing: u32,
    /// How full they are together.
    food: f32,
}

impl Hunger {
    /// Whether there's too little left to eat where they are.
    fn is_bare(&self) -> bool {
        self.find_nothing as f32 > MOVES_ON * self.all as f32
    }

    fn is_hungry(&self) -> bool {
        self.food < HUNGRY * self.all as f32
    }
}

impl Kind {
    /// Whether wild ones graze, go and run together. Geese have flocks.
    pub(crate) fn walks_in_herds(self) -> bool {
        self.species().herds.is_some() && self.species().moves == Moves::Walks
    }
}

impl Animal {
    /// What it tells its herd when it notices something.
    pub(crate) fn warns(&self, danger: Point) -> Option<Alarm> {
        self.herd.map(|herd| Alarm { at: self.pos, danger, spares_tame: false, herd: Some(herd) })
    }

    /// Whether it goes where its herd does. Geese keep to their flock instead: see `Raft`.
    fn keeps_to_herd(&self) -> bool {
        self.kind.walks_in_herds() && !self.life.is_kept() && !self.is_dead()
    }
}

impl Sim {
    /// Of a herd that has too many, those nearest to where the new one goes are that. The young stay with their mothers.
    fn split_herds(&mut self) {
        let mut counts: HashMap<u32, u32> = HashMap::default();
        let its = self.entities.animals.iter().filter(|a| a.keeps_to_herd());
        its.filter_map(|a| a.herd).for_each(|tag| *counts.entry(tag).or_default() += 1);
        let Some(regions) = self.around.populations.regions_mut() else { return };
        let counts: Vec<_> = counts.into_iter().collect();
        for (tag, count) in counts {
            let Some(new) = regions.split_real(tag, count) else { continue };
            let Some(spot) = regions.herd_spot(new) else { continue };
            let is_its = |a: &&mut Animal| a.keeps_to_herd() && a.herd == Some(tag);
            let mut its: Vec<_> = self.entities.animals.iter_mut().filter(is_its).collect();
            its.sort_by_rank(|a| a.pos.xz().distance(spot));
            its.iter_mut().take(count as usize / 2).for_each(|a| a.herd = Some(new));
            let herds: HashMap<_, _> =
                its.iter().filter(|a| a.life.id > 0 && !a.is_young()).map(|a| (a.life.id, a.herd)).collect();
            for young in its.into_iter().filter(|a| a.is_young()) {
                young.herd = herds.get(&young.life.mother).copied().unwrap_or(young.herd);
            }
        }
    }

    /// Where each herd goes from where it is now.
    pub(crate) fn gather_herds(&mut self) {
        // Those that are aside are of some herd too.
        if !self.entities.are_aside() {
            self.split_herds();
        }
        let mut herds: HashMap<u32, (Kind, Vec<Point>, usize)> = HashMap::default();
        for animal in self.entities.animals.iter().filter(|a| a.keeps_to_herd()) {
            if let Some(tag) = animal.herd {
                let (_, all, rest) = herds.entry(tag).or_insert((animal.kind, Vec::new(), 0));
                all.push(animal.pos);
                *rest += usize::from(animal.asleep || animal.dozes || animal.fear > 0.0);
            }
        }
        let spot = |tag| self.around.populations.regions().and_then(|regions| regions.herd_spot(tag));
        let (mut before, ticks) = (std::mem::take(&mut self.around.animals.headways), self.ticks);
        let (mut gathered, mut headways) = (HashMap::default(), HashMap::default());
        // Until all are there again, it's as it was.
        let waits = self.entities.are_aside();
        let mut lost = Vec::new();
        for (tag, (kind, all, rest)) in herds {
            let Some(middle) = Point::middle_of(all.iter().copied()) else { continue };
            let headway = spot(tag).map(|spot| {
                if waits {
                    return before.remove(&tag).unwrap_or_else(|| Headway::new(spot, ticks));
                }
                let last = before.remove(&tag).filter(|h| h.spot == spot && h.since <= ticks);
                let mut headway = last.unwrap_or_else(|| Headway::new(spot, ticks));
                // The middle itself may be in a cliff.
                let room = room_for(all.len(), (ROOM, ROOM_EACH));
                let looks = |to| {
                    // One at a time, as it takes long.
                    if self.have_looked_enough() || self.world.footing.is_behind() {
                        return None;
                    }
                    let far = |p: &&Point| p.distance(middle);
                    let from = all.iter().min_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or(&middle);
                    let (way, looked) =
                        self.world.paths().way_over_land(&Animal::at(kind, *from).gait(), *from, to, room);
                    self.animals.looks.set(self.animals.looks.get() + looked);
                    Some(way)
                };
                // To give up takes a look at who's stuck, so that's for one at a time too, and it waits until it can.
                let busy = self.have_looked_enough() || self.world.footing.is_behind() || !lost.is_empty();
                if headway.went_around && headway.is_held_up(ticks) && busy {
                    return headway;
                }
                if headway.go_on(middle.xz(), room, (2 * rest > all.len(), ticks), looks) {
                    lost.push(tag);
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
        for tag in lost {
            if !self.is_leaving(tag) || self.part_from_stuck(tag) {
                self.populations.move_on(tag, false);
            }
        }
    }

    /// Whether a herd goes to where nothing is loaded.
    fn is_leaving(&self, tag: u32) -> bool {
        let spot = self.populations.regions().and_then(|regions| regions.herd_spot(tag));
        spot.is_some_and(|spot| !self.world.is_loaded_at(spot.floor().as_ivec2()))
    }

    /// A herd that leaves was held up for long, and gives up. Those of it that have no way off loaded land are stuck: they're a
    /// herd of their own from now on, which lives where it is and decides for itself. Returns whether any others go on.
    fn part_from_stuck(&mut self, tag: u32) -> bool {
        let its = self.entities.animals.iter().filter(|a| a.keeps_to_herd() && a.herd == Some(tag));
        let (ids, all): (Vec<_>, Vec<_>) = its.clone().map(|a| (a.id, a.pos)).unzip();
        let Some(gait) = its.map(|a| Animal::at(a.kind, a.pos).gait()).next() else { return true };
        let (is_stuck, looked) = self.world.paths().are_shut_in(&gait, &all);
        self.animals.looks.set(self.animals.looks.get() + looked);
        let stuck: HashMap<u32, Point> =
            ids.into_iter().zip(all).zip(is_stuck).filter(|one| one.1).map(|one| one.0).collect();
        let goes_on = self
            .entities
            .animals
            .iter()
            .any(|a| a.keeps_to_herd() && a.herd == Some(tag) && !stuck.contains_key(&a.id));
        let Some(middle) = Point::middle_of(stuck.values().copied()) else { return true };
        let Some(regions) = self.populations.regions_mut() else { return true };
        let Some(new) = regions.settle(tag, stuck.len() as u32, goes_on, middle.xz()) else { return true };
        let its = self.entities.animals.iter_mut().filter(|a| a.keeps_to_herd() && a.herd == Some(tag));
        its.filter(|a| stuck.contains_key(&a.id)).for_each(|a| a.herd = Some(new));
        self.around.animals.settled.insert(new, self.around.ticks);
        goes_on
    }

    /// Herds go on from where they are once there's too little left to eat, to where there's more. Hungry ones don't look
    /// around here any longer, wherever they are: they walk off south.
    pub(crate) fn move_herds_on(&mut self) {
        // Those that are left wouldn't tell how the herd fares.
        if self.entities.are_aside() {
            return;
        }
        let ticks = self.ticks;
        let is_new = |since: u32| ticks.checked_sub(since).is_some_and(|t| (t as f32) < TRIES_AGAIN * crate::TICK_RATE);
        self.animals.settled.retain(|_, since| is_new(*since));
        let mut herds: HashMap<u32, Hunger> = HashMap::default();
        for animal in self.entities.animals.iter().filter(|a| a.keeps_to_herd()) {
            // Those that are stuck live where they are.
            if let Some(tag) = animal.herd.filter(|tag| !self.animals.settled.contains_key(tag)) {
                let herd = herds.entry(tag).or_default();
                herd.all += 1;
                herd.find_nothing += u32::from(animal.finds_nothing);
                herd.food += animal.food;
            }
        }
        for (tag, hunger) in herds.into_iter().filter(|h| h.1.is_bare()) {
            let goes_south = hunger.is_hungry()
                && !self.is_leaving(tag)
                && self.populations.regions_mut().is_some_and(|regions| regions.go_south(tag));
            if !goes_south {
                if self.animals.herds.get(&tag).is_none_or(|herd| !herd.arrived) {
                    continue;
                }
                self.populations.move_on(tag, true);
            }
            // They look again where they get to.
            self.entities.animals.iter_mut().filter(|a| a.herd == Some(tag)).for_each(|a| {
                (a.finds_nothing, a.looked[Aim::Meal as usize], a.looked_for) = (false, 0, (0, 0));
            });
        }
    }

    /// A herd that's warned goes on to a spot away from the danger, once it has run far enough, unless it's on its way to
    /// one already.
    pub(crate) fn leave_danger(&mut self, alarm: &Alarm) {
        let Some((tag, regions)) = alarm.herd.zip(self.around.populations.regions_mut()) else { return };
        let (Some(herd), Some(last)) = (self.around.animals.herds.get(&tag), regions.herd_spot(tag)) else { return };
        let (here, was_there, danger) = ((herd.middle.xz(), herd.room), herd.arrived, alarm.danger.xz());
        if is_safe(here, danger, last) {
            return;
        }
        let finds_safe = regions.move_to(tag, was_there, |spot| is_safe(here, danger, spot));
        // Where its region ends, it has to come by, and keeps to that.
        if !finds_safe && last.distance(danger) <= SAFE {
            regions.move_to(tag, was_there, |spot| spot.distance(danger) > SAFE);
        }
    }
}

impl Turn<'_> {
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
        let speed = if far > 2.0 * room { HURRIES * animal.speed() } else { animal.heads_on(&self.world) };
        Some(animal.walk(&self.world, speed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunk::ChunkPos;
    use crate::regions::GOOD_LAND;
    use crate::{Block, Input};
    use glam::IVec3;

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
        begun.go_on(at(0.0, 0.0), room, (false, 0), |_| Some(None));
        // Where it goes once it's here then, if it finds this way.
        let goes = |x: f32, when, way: Option<Vec<Flat>>| {
            let mut headway = begun.clone();
            headway.go_on(at(x, 0.0), room, when, |_| Some(way));
            headway
        };
        assert_eq!(goes(1.0, (false, late - 1), None).goal(), spot);
        assert_eq!(goes(2.0 * GAINS, (false, late), None).goal(), spot, "it gets nearer");
        assert_eq!(goes(1.0, (true, late), None).goal(), spot, "it sleeps");
        let mut fled = goes(-200.0, (true, late), None);
        fled.go_on(at(-200.0 + 2.0 * GAINS, 0.0), room, (false, 2 * late), |_| Some(None));
        assert_eq!(fled.goal(), spot, "it comes back");
        let way: Vec<_> = (1..3).map(|i| at(1.0, 30.0 * i as f32)).collect();
        let mut around = goes(1.0, (false, late), Some(way.clone()));
        for to in way {
            assert_eq!(around.goal(), to);
            around.go_on(to, room, (false, late + 1), |_| Some(None));
        }
        assert_eq!(around.goal(), spot);
    }

    #[test]
    fn a_herd_thats_held_up_waits_until_it_can_look() {
        let late = (HELD_UP * crate::TICK_RATE) as u32;
        let (middle, spot): (Flat, Flat) = (Vec2::ZERO.into(), Vec2::new(100.0, 0.0).into());
        let mut headway = Headway::new(spot, 0);
        headway.go_on(middle, 10.0, (false, 0), |_| None);
        assert!(!headway.go_on(middle, 10.0, (false, late), |_| None) && !headway.went_around);
        assert!(!headway.go_on(middle, 10.0, (false, late + 1), |to| Some(Some(vec![to]))) && headway.went_around);
    }

    #[test]
    fn a_herd_gives_up_on_a_spot_if_theres_no_way_or_that_doesnt_help() {
        let at = |x: f32| Flat::from(Vec2::new(x, 0.0));
        let late = (HELD_UP * crate::TICK_RATE) as u32;
        let held_up = |way: Option<Vec<Flat>>| {
            let mut headway = Headway::new(at(500.0), 0);
            [0, late, late + 1, 2 * late + 1]
                .map(|ticks| headway.go_on(at(0.0), 10.0, (false, ticks), |_| Some(way.clone())))
        };
        assert_eq!(held_up(None), [false, true, false, true]);
        assert_eq!(held_up(Some((1..9).map(|i| at(10.0 * i as f32)).collect())), [false, false, false, true]);
    }

    /// Some deer of a herd in a field, this far apart.
    fn herd(apart: f32) -> Sim {
        herd_in(2, apart)
    }

    /// The same, with so many chunks loaded around them.
    fn herd_in(radius: i32, apart: f32) -> Sim {
        let mut sim = crate::made::sim(1, radius);
        sim.animals.spawning = false;
        sim.entities.animals.clear();
        for i in 0..5 {
            let at = sim.entities.me.player.pos + Vec3::new(20.0, 0.0, (i as f32 - 2.0) * apart);
            let pos = sim.world.place_to_stand(at).expect("it's a field");
            let mut deer = Animal::at(Kind::Deer, pos);
            (deer.herd, deer.food) = (Some(3), 1.0);
            sim.entities.animals.push(deer);
        }
        sim
    }

    fn farthest(sim: &Sim) -> f32 {
        let all = &sim.entities.animals;
        let far = all.iter().flat_map(|a| all.iter().map(|b| a.pos.distance(b.pos)));
        far.fold(0.0, f32::max)
    }

    #[test]
    fn those_that_strayed_come_back_to_their_herd() {
        let mut sim = herd(8.0);
        assert!(farthest(&sim) > 30.0);
        let herd = Gathering::of(5, sim.entities.animals[2].pos, None);
        let together = (0..30 * crate::TICK_RATE as u32).any(|_| {
            sim.tick(&Input::default());
            farthest(&sim) < 2.0 * herd.room
        });
        assert!(together, "{} {}", farthest(&sim), herd.room);
    }

    #[test]
    fn what_one_notices_scares_only_its_herd() {
        let mut sim = herd(3.0);
        sim.entities.animals[4].herd = None;
        let alarm = sim.entities.animals[0].warns(sim.entities.me.player.pos).unwrap();
        let world = &sim.around.world;
        sim.entities.animals.iter_mut().for_each(|a| a.hear_alarm(world, &alarm));
        let scared: Vec<_> = sim.entities.animals.iter().map(|a| a.fear > 0.0).collect();
        assert_eq!(scared, [true, true, true, true, false]);
    }

    #[test]
    fn a_spot_is_safe_if_its_far_from_danger_and_not_beyond_it() {
        let at = |x: f32| Flat::from(Vec2::new(x, 0.0));
        let safe = |spot: f32| is_safe((at(20.0), 10.0), at(0.0), at(spot));
        assert_eq!([-200.0, 0.0, 40.0, 200.0].map(safe), [false, false, false, true]);
        assert!([-200.0, 200.0].iter().all(|spot| is_safe((at(5.0), 10.0), at(0.0), at(*spot))), "it's among them");
        assert!(is_safe((at(150.0), 10.0), at(0.0), at(145.0)), "it's there, and far off");
    }

    #[test]
    fn a_herd_thats_warned_goes_on_to_a_spot_away_from_the_danger_once() {
        let (mut sim, tag) = walk(herd(3.0), 0.0, 0.0);
        sim.gather_herds();
        let spot = |sim: &Sim| sim.populations.regions().unwrap().herd_spot(tag).unwrap();
        let first = spot(&sim);
        let mut warned = |danger: Vec3| {
            let deer = &sim.entities.animals[0];
            let alarm = deer.warns(deer.pos + danger).unwrap();
            sim.leave_danger(&alarm);
            assert!(spot(&sim).distance(alarm.danger.xz()) > SAFE);
            spot(&sim)
        };
        let next = warned(Vec3::X * 10.0);
        assert_ne!(next, first);
        assert_eq!(warned(Vec3::X * 12.0), next, "it's on its way");
        assert_eq!(warned(Vec3::X * 8.0), next);
    }

    /// Let a herd go to a spot this far east, until it's there or none of it is real anymore.
    fn walk_to(east: f32) -> (Sim, u32) {
        walk(herd(3.0), east, 90.0)
    }

    /// The same, for so many seconds at most.
    fn walk(mut sim: Sim, east: f32, seconds: f32) -> (Sim, u32) {
        sim.animals.spawning = true;
        let mut regions = GOOD_LAND.clone();
        let to = sim.entities.me.player.pos + Vec3::X * east;
        let to = ChunkPos::of_block(to.x.floor() as i32, to.z.floor() as i32);
        let tag = regions.add_real_herd(Kind::Deer, to, 5);
        sim.entities.animals.iter_mut().for_each(|a| a.herd = Some(tag));
        sim.around.populations.set(regions, &sim.around.world.chunks);
        // Nobody's there to run from.
        sim.entities.me.player.pos.x -= 25.0;
        for _ in 0..(seconds * crate::TICK_RATE) as u32 {
            sim.tick(&Input::default());
            if sim.animals.herds.get(&tag).is_none_or(|herd| herd.arrived) {
                break;
            }
        }
        (sim, tag)
    }

    fn of(sim: &Sim, tag: u32) -> Vec<Point> {
        sim.entities.animals.iter().filter(|a| a.herd == Some(tag)).map(|a| a.pos).collect()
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
    fn a_herd_walks_around_a_cliff() {
        let mut sim = herd_in(4, 3.0);
        while !sim.world.is_settled() {
            sim.stream();
        }
        let foot = sim.entities.me.player.pos.floor().as_ivec3() + IVec3::new(8, 0, 0);
        // It's at the end of a gorge, which is only open far behind it.
        let ends = (-14..=14).map(|z| (0, z));
        // Not up to where the land that's loaded ends, or it leaves that on its way out.
        let sides = (0..22).flat_map(|x| [(x, -14), (x, 14)]);
        for (x, z) in ends.chain(sides) {
            (-4..6).for_each(|y| sim.world.set(foot + IVec3::new(x, y, z), Block::Stone));
        }
        let (sim, tag) = walk(sim, -30.0, 240.0);
        assert!(sim.animals.herds[&tag].arrived && sim.animals.headways[&tag].went_around);
    }

    #[test]
    fn a_herd_moves_on_from_where_theres_nothing_left_to_eat() {
        let (mut sim, tag) = walk_to(-30.0);
        let spot = |sim: &Sim| sim.populations.regions().unwrap().herd_spot(tag).unwrap();
        let first = spot(&sim);
        sim.gather_herds();
        sim.entities.animals.iter_mut().for_each(|a| a.finds_nothing = false);
        let mut hungry = |count: usize| {
            sim.entities
                .animals
                .iter_mut()
                .filter(|a| a.herd == Some(tag))
                .take(count)
                .for_each(|a| a.finds_nothing = true);
            sim.move_herds_on();
            spot(&sim) != first
        };
        assert_eq!([1, 3].map(&mut hungry), [false, true]);
    }

    #[test]
    fn a_hungry_herd_goes_south_off_loaded_land_and_a_fed_one_to_another_spot_nearby() {
        let goes = |food: f32| {
            let (mut sim, tag) = walk(herd(3.0), 0.0, 0.0);
            sim.gather_herds();
            sim.animals.herds.get_mut(&tag).unwrap().arrived = true;
            let is = |sim: &Sim| {
                (
                    sim.populations.regions().unwrap().herds[0].at(),
                    sim.populations.regions().unwrap().herd_spot(tag).unwrap(),
                )
            };
            let (region, spot) = is(&sim);
            sim.entities.animals.iter_mut().for_each(|a| (a.food, a.finds_nothing) = (food, true));
            sim.move_herds_on();
            let (next, to) = is(&sim);
            assert_ne!(to, spot);
            (next != region, !sim.world.is_loaded_at(to.floor().as_ivec2()) && (to - spot).y > 0.0)
        };
        assert_eq!(goes(0.5 * HUNGRY), (true, true));
        assert!(!goes(1.0).0);
    }

    #[test]
    fn those_that_are_stuck_become_a_herd_of_their_own_and_none_are_lost() {
        // Of five that leave, so many are up on pillars. How many are in each herd then, and whether it still leaves.
        let parts = |stuck: usize| {
            let (mut sim, tag) = walk(herd(3.0), 400.0, 0.0);
            while !sim.world.is_settled() {
                sim.stream();
            }
            (1..).zip(&mut sim.entities.animals).for_each(|(i, a)| a.id = i);
            for i in 0..stuck {
                let foot = sim.entities.animals[i].pos.floor().as_ivec3();
                (0..12).for_each(|y| sim.world.set(foot + IVec3::Y * y, Block::Stone));
                sim.entities.animals[i].pos += Vec3::Y * 12.0;
            }
            let goes_on = sim.part_from_stuck(tag);
            // However hungry they are, they aren't sent off again at once.
            sim.entities.animals.iter_mut().for_each(|a| (a.food, a.finds_nothing) = (0.1, true));
            sim.move_herds_on();
            let herds = &sim.populations.regions().unwrap().herds;
            let parts = herds.iter().map(|h| (of(&sim, h.tag).len(), sim.is_leaving(h.tag)));
            (goes_on, parts.collect::<Vec<_>>())
        };
        assert_eq!(parts(0), (true, vec![(5, true)]));
        assert_eq!(parts(2), (true, vec![(3, true), (2, false)]));
        assert_eq!(parts(5), (false, vec![(5, false)]));
    }

    #[test]
    fn a_herd_of_over_fifty_becomes_two_that_part() {
        let split = |count: usize| {
            let mut sim = herd(3.0);
            let mut regions = GOOD_LAND.clone();
            let here = ChunkPos::of_block(
                sim.entities.me.player.pos.x.floor() as i32,
                sim.entities.me.player.pos.z.floor() as i32,
            );
            let tag = regions.add_real_herd(Kind::Deer, here, count as u32);
            sim.around.populations.set(regions, &sim.around.world.chunks);
            sim.entities.animals[0].herd = Some(tag);
            sim.entities.animals[0].life.id = 1;
            let deer = sim.entities.animals[0].clone();
            sim.entities.animals = vec![deer; count].into();
            // The last is a young one, of the first.
            sim.entities.animals[1..].iter_mut().for_each(|a| a.life.id = 0);
            let young = &mut sim.entities.animals[count - 1];
            (young.life.age, young.life.mother) = (0.0, 1);
            sim.gather_herds();
            assert_eq!(sim.entities.animals[count - 1].herd, sim.entities.animals[0].herd);
            let regions = sim.populations.regions().unwrap();
            let all: Vec<_> = regions.herds.iter().map(|h| (of(&sim, h.tag).len(), h.spot)).collect();
            all
        };
        assert_eq!(split(50).len(), 1);
        let two = split(60);
        assert!(two.len() == 2 && two[0].0 + two[1].0 == 60 && two[0].0.abs_diff(two[1].0) <= 2, "{two:?}");
        assert_ne!(two[0].1, two[1].1);
    }

    #[test]
    fn a_herd_that_leaves_walks_off_loaded_land() {
        let (sim, tag) = walk_to(400.0);
        assert!(of(&sim, tag).is_empty(), "they're numbers");
        let herd = sim.populations.regions().unwrap().herds.iter().find(|h| h.tag == tag).unwrap();
        // The five are full, so they count as a little more.
        let mut deer = Animal::at(Kind::Deer, glam::Vec3::ZERO);
        deer.food = 1.0;
        let full = deer.makes();
        assert!(full > 1.0 && (herd.size - 5.0 * full).abs() < 0.05, "{} {full}", herd.size);
    }
}
