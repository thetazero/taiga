//! How the real ones of a herd stay together. Its spot is where the whole herd is, or goes to: see `regions::herds`. They
//! keep to a place between them and that, so they walk there together, and off loaded land if it's elsewhere. They only see
//! the way for a bit, so where they get no nearer, as under a cliff, they go around, or elsewhere: see `Headway`.

use crate::animals::{Animal, Doing, Kind};
use crate::birds::Alarm;
use crate::chunk::{ChunkPos, SIZE};
use crate::ecology::appetite;
use crate::hash::HashMap;
use crate::paths::Aim;
use crate::populations::chunk_of;
use crate::{Flat, Point, Sim};
use glam::{Vec2, Vec3};

/// How far from the middle of its herd one grazes: at least this, and so much more the more there are.
const ROOM: f32 = 6.0;
const ROOM_EACH: f32 = 2.0;
/// How near one comes, of that, once it goes.
const COMES: f32 = 0.7;
/// How far ahead of its middle they go to, of that. It's farther than most of them are ahead, or those would wait.
const LEADS: f32 = 1.5;
/// How fast it goes there, in blocks per second, and how fast if it's far off, of how fast it can.
const WALKS: f32 = 1.6;
/// The same if it's far to where they all go.
const TREKS: f32 = 3.0;
const HURRIES: f32 = 0.5;
/// How far behind one may be that grazes on the way, of how far it may be from where they keep to.
const STRAGGLES: f32 = 2.0;
/// The share of a herd that finds nothing to eat for all of it to move on.
const MOVES_ON: f32 = 0.25;
/// How many chunks from its middle it looks for where to go then, and for how many days there has to be enough for it there.
/// It would go south otherwise.
const LOOKS_AROUND: i32 = 8;
const LASTS: f32 = 1.0;
/// A herd that got no nearer to where it goes by so many blocks, in so many seconds, goes around.
const GAINS: f32 = 5.0;
const HELD_UP: f32 = 40.0;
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
    /// Whether it's where it was going, and whether that's farther than where it looks for food.
    arrived: bool,
    treks: bool,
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
    /// Whether it was held up already on its way to this spot, since it last got to the end of a way around.
    went_around: bool,
    /// Whether it still has to look for the way, if it's far.
    unplanned: bool,
}

impl Headway {
    fn new(spot: Flat, ticks: u32) -> Self {
        Self { spot, around: Vec::new(), nearest: f32::INFINITY, since: ticks, went_around: false, unplanned: true }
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
            if self.around.is_empty() && is_far(self.spot.distance(middle)) {
                // It may only have led to where loaded land ended.
                (self.went_around, self.unplanned) = (false, true);
            }
        }
        let far = self.goal().distance(middle);
        if far < self.nearest - GAINS {
            (self.nearest, self.since) = (far, ticks);
        }
        if rests || self.around.is_empty() && far <= room {
            // It may have fled far from there.
            (self.nearest, self.since) = (far, ticks);
        }
        // If it's far, it doesn't wait until it's held up.
        let plans = self.unplanned && self.around.is_empty() && !rests && is_far(far);
        if !plans && ((ticks - self.since) as f32) < HELD_UP * crate::TICK_RATE {
            return false;
        }
        let looked = if self.went_around { Some(None) } else { looks(self.spot) };
        let Some(way) = looked else { return false };
        let gives_up = way.is_none() && !plans;
        self.nearest = if way.is_some() { f32::INFINITY } else { far };
        self.around = way.unwrap_or_default();
        self.around.reverse();
        (self.since, self.went_around) = (ticks, !plans);
        self.unplanned = false;
        gives_up
    }

    /// Where it is once it has gone this far on its way around.
    fn ahead(&self, middle: Flat, mut far: f32) -> Option<Flat> {
        let mut at = middle;
        for &to in self.around.iter().rev() {
            let way = to - at;
            if way.length() >= far {
                return Some(at + way.normalize_or_zero() * far);
            }
            far -= way.length();
            at = to;
        }
        self.around.first().copied()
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
        let ahead = way.clamp_length_max(LEADS * room);
        let treks = is_far(way.length());
        Self { at: middle + Vec3::new(ahead.x, 0.0, ahead.y), middle, room, arrived: ahead == Vec2::ZERO, treks }
    }

    /// The same, for those that go around by here. However near that is, they don't stop there.
    fn by(count: usize, middle: Point, here: Flat, treks: bool) -> Self {
        let ahead = here - middle.xz();
        let room = room_for(count, (ROOM, ROOM_EACH));
        Self { at: middle + Vec3::new(ahead.x, 0.0, ahead.y), middle, room, arrived: false, treks }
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

/// Whether it's farther than where a herd looks for food.
fn is_far(way: f32) -> bool {
    way > (LOOKS_AROUND * SIZE) as f32
}

/// The middle of where most of a herd are, on each axis. Of an average, a few that are stuck far behind would hold up all.
fn middle_of_most(all: &[Point]) -> Option<Point> {
    let first = *all.first()?;
    let on = |axis: usize| {
        let mut offs: Vec<_> = all.iter().map(|at| (*at - first)[axis]).collect();
        offs.sort_by(f32::total_cmp);
        (offs[(offs.len() - 1) / 2] + offs[offs.len() / 2]) / 2.0
    };
    Some(first + Vec3::new(on(0), on(1), on(2)))
}

/// Where a herd that was at `last` grazes next, given what it gets at in each chunk near it: around the chunk with the most,
/// if there's as much as it `needs` in all of them.
fn grazes_next(finds: &HashMap<ChunkPos, f32>, last: Option<ChunkPos>, needs: f32) -> Option<ChunkPos> {
    let around = |pos: &ChunkPos| pos.around(1).filter_map(|pos| finds.get(&pos)).sum::<f32>();
    let all = finds.keys().filter(|pos| Some(**pos) != last).map(|pos| (*pos, around(pos)));
    // Always the same one, if several have as much.
    let best = all.max_by(|a, b| a.1.total_cmp(&b.1).then((a.0.x, a.0.z).cmp(&(b.0.x, b.0.z))));
    best.filter(|_| finds.values().sum::<f32>() >= needs).map(|best| best.0)
}

impl Kind {
    /// Whether wild ones graze, go and run together. Geese have flocks.
    pub(crate) fn walks_in_herds(self) -> bool {
        matches!(self, Kind::Deer | Kind::Sheep)
    }
}

impl Animal {
    /// What it tells its herd when it notices something.
    pub(crate) fn warns(&self, danger: Point) -> Option<Alarm> {
        self.herd.map(|herd| Alarm { at: self.pos, danger, is_player: false, herd: Some(herd) })
    }

    /// Whether it goes where its herd does. Geese keep to their flock instead: see `Raft`.
    fn keeps_to_herd(&self) -> bool {
        self.kind.walks_in_herds() && !self.life.tame && !self.is_dead()
    }
}

impl Sim {
    /// Of a herd that has too many, those nearest to where the new one goes are that. The young stay with their mothers.
    fn split_herds(&mut self) {
        let mut counts: HashMap<u32, u32> = HashMap::default();
        let its = self.animals.all.iter().filter(|a| a.keeps_to_herd());
        its.filter_map(|a| a.herd).for_each(|tag| *counts.entry(tag).or_default() += 1);
        let Some(regions) = self.populations.regions_mut() else { return };
        let mut counts: Vec<_> = counts.into_iter().collect();
        // Always in the same order.
        counts.sort_unstable();
        for (tag, count) in counts {
            let Some(new) = regions.split_real(tag, count) else { continue };
            let Some(spot) = regions.herd_spot(new) else { continue };
            let is_its = |a: &&mut Animal| a.keeps_to_herd() && a.herd == Some(tag);
            let mut its: Vec<_> = self.animals.all.iter_mut().filter(is_its).collect();
            its.sort_by(|a, b| a.pos.xz().distance(spot).total_cmp(&b.pos.xz().distance(spot)));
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
        if !self.animals.are_aside() {
            self.split_herds();
        }
        let mut herds: HashMap<u32, (Kind, Vec<Point>, usize)> = HashMap::default();
        for animal in self.animals.all.iter().filter(|a| a.keeps_to_herd()) {
            if let Some(tag) = animal.herd {
                let (_, all, rest) = herds.entry(tag).or_insert((animal.kind, Vec::new(), 0));
                all.push(animal.pos);
                let eats = animal.doing == Some(Doing::Eats);
                *rest += usize::from(animal.asleep || animal.dozes || animal.fear > 0.0 || eats);
            }
        }
        let spot = |tag| self.populations.regions().and_then(|regions| regions.herd_spot(tag));
        let (mut before, ticks) = (std::mem::take(&mut self.animals.headways), self.ticks);
        let (mut gathered, mut headways) = (HashMap::default(), HashMap::default());
        // Until all are there again, it's as it was.
        let waits = self.animals.are_aside();
        let mut lost = Vec::new();
        for (tag, (kind, all, rest)) in herds {
            let Some(middle) = middle_of_most(&all) else { continue };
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
                    if self.have_looked_enough() || self.world.awaits_footing() {
                        return None;
                    }
                    self.way_for_herd(kind, (&all, middle), to, room)
                };
                if headway.go_on(middle.xz(), room, (2 * rest > all.len(), ticks), looks) {
                    lost.push(tag);
                }
                headway
            });
            let leads = LEADS * room_for(all.len(), (ROOM, ROOM_EACH));
            let ahead = headway.as_ref().and_then(|h| Some((h.ahead(middle.xz(), leads)?, h.spot)));
            let gathering = match ahead {
                Some((here, spot)) => Gathering::by(all.len(), middle, here, is_far(spot.distance(middle.xz()))),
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
        lost.into_iter().for_each(|tag| self.populations.move_on(tag, false));
    }

    /// The way for a herd to so near a point: from whoever is nearest to its middle and gets there. The rest may be stuck, as on
    /// a ledge. Returns `Some(None)` if there's none, or `None` if it has to look on later.
    fn way_for_herd(
        &self,
        kind: Kind,
        (all, middle): (&[Point], Point),
        to: Flat,
        room: f32,
    ) -> Option<Option<Vec<Flat>>> {
        let mut all = all.to_vec();
        all.sort_by(|a, b| a.distance(middle).total_cmp(&b.distance(middle)));
        for from in all {
            let (way, looked) = self.world.way_over_land(&Animal::at(kind, from).gait(), from, to, room);
            self.animals.looks.set(self.animals.looks.get() + looked);
            // It isn't stuck if it looked far, so the others won't get there either.
            if way.is_some() || self.have_looked_enough() {
                return Some(way);
            }
        }
        Some(None)
    }

    /// A herd that finds nothing where it is goes to where it gets at the most near there. If there isn't enough, as under deep
    /// snow, it goes south.
    fn leave_bare_land(&mut self, tag: u32) {
        let its = || self.animals.all.iter().filter(|a| a.keeps_to_herd() && a.herd == Some(tag));
        let needs = its().map(|a| a.kind.must_eat() * LASTS).sum::<f32>();
        let count = its().count() as f32;
        let (Some(kind), Some(herd)) = (its().next().map(|a| a.kind), self.animals.herds.get(&tag)) else { return };
        let eats_bark = kind.wants_bark(its().map(|a| a.food).sum::<f32>() / count);
        let Some(regions) = self.populations.regions() else { return };
        let here = ChunkPos::containing(herd.middle);
        let near = here.around(LOOKS_AROUND).filter(|pos| self.world.chunks.is_loaded(pos));
        let near = near.filter(|pos| regions.may_graze(tag, *pos));
        let finds = near.map(|pos| (pos, self.world.within_reach(kind, pos, eats_bark))).collect();
        let to = grazes_next(&finds, regions.herd_spot(tag).map(chunk_of), needs);
        let Some(regions) = self.populations.regions_mut() else { return };
        match to {
            Some(to) => regions.graze_at(tag, to),
            None if regions.go_south(tag) => {}
            None => regions.move_on(tag, true),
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
        let mut on: Vec<_> = herds.into_iter().filter(|h| is_bare(h.1)).map(|h| h.0).collect();
        // Always in the same order.
        on.sort_unstable();
        for tag in on {
            self.leave_bare_land(tag);
            // They look again where they get to.
            self.animals.all.iter_mut().filter(|a| a.herd == Some(tag)).for_each(|a| {
                (a.finds_nothing, a.looked[Aim::Meal as usize], a.looked_for) = (false, 0, (0, 0));
            });
        }
    }

    /// A herd that's warned goes on to a spot away from the danger, once it has run far enough, unless it's on its way to
    /// one already.
    pub(crate) fn leave_danger(&mut self, alarm: &Alarm) {
        let Some((tag, regions)) = alarm.herd.zip(self.populations.regions_mut()) else { return };
        let (Some(herd), Some(last)) = (self.animals.herds.get(&tag), regions.herd_spot(tag)) else { return };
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
        // They graze on their way, or those that go far would starve next to food. The rest wait, as their middle does.
        let may_graze = !herd.arrived && far < STRAGGLES * room && animal.food < appetite(animal.kind, self.time);
        // Which it then eats, as that comes next: see `Doing`.
        if may_graze && self.stops_to_eat(animal) {
            return None;
        }
        let to = herd.place(animal.pos);
        let to = self.world.place_to_stand(to).unwrap_or(to);
        if !self.gets_to(animal, Aim::Flock, to) {
            return None;
        }
        let speed = match herd.treks {
            _ if far > 2.0 * room => HURRIES * animal.speed(),
            true => TREKS,
            false => WALKS,
        };
        Some(animal.walk(&self.world, speed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::regions::GOOD_LAND;
    use crate::{Block, Input};
    use glam::IVec3;

    #[test]
    fn a_herd_goes_to_its_spot_a_bit_at_a_time() {
        let middle = Point::from(Vec3::new(10.0, 5.0, 10.0));
        let to = |x: f32| Gathering::of(25, middle, Some(Vec2::new(x, 10.0).into())).at;
        assert_eq!([10.0, 20.0, 500.0].map(|x| to(x).distance(middle)), [0.0, 0.0, 24.0]);
        assert!((to(500.0) - middle).x > 0.0);
        assert!(Gathering::of(100, middle, None).room > Gathering::of(5, middle, None).room);
        let by = Gathering::by(25, middle, Vec2::new(12.0, 10.0).into(), false);
        assert!(!by.arrived && by.at.distance(middle) == 2.0, "it doesn't stop on its way around");
    }

    #[test]
    fn a_few_that_are_stuck_dont_hold_up_a_herd() {
        let at = |x: f32| Point::from(Vec3::new(x, 5.0, 10.0));
        let herd = |stuck: &[f32]| {
            let all: Vec<_> = [98.0, 99.0, 100.0, 101.0, 102.0].iter().chain(stuck).map(|x| at(*x)).collect();
            middle_of_most(&all).unwrap().distance(at(100.0))
        };
        assert_eq!(herd(&[]), 0.0);
        assert!(herd(&[-200.0, -300.0]) <= 1.0);
        assert_eq!(middle_of_most(&[at(4.0), at(6.0)]).unwrap().distance(at(5.0)), 0.0);
        assert!(middle_of_most(&[]).is_none());
    }

    #[test]
    fn a_herd_trots_if_its_far_to_where_it_goes() {
        let middle = Point::from(Vec3::new(10.0, 5.0, 10.0));
        let treks = |x: f32| Gathering::of(25, middle, Some(Vec2::new(10.0 + x, 10.0).into())).treks;
        assert_eq!([100.0, 200.0].map(treks), [false, true]);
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
    fn a_herd_that_goes_far_plans_its_way_and_does_so_again_at_the_end_of_it() {
        let at = |x: f32, z: f32| Flat::from(Vec2::new(x, z));
        let looks = |headway: &mut Headway, middle: Flat, way: Option<Vec<Flat>>| {
            let mut looked = false;
            let gives_up = headway.go_on(middle, 10.0, (false, 1), |_| {
                looked = true;
                Some(way)
            });
            assert!(!gives_up, "it can still try to go straight there");
            looked
        };
        let mut near = Headway::new(at(100.0, 0.0), 0);
        assert!(!looks(&mut near, at(0.0, 0.0), None));
        let mut far = Headway::new(at(500.0, 0.0), 0);
        assert!(looks(&mut far, at(0.0, 0.0), Some(vec![at(0.0, 30.0), at(30.0, 30.0)])));
        assert_eq!(
            [10.0, 40.0, 100.0].map(|on| far.ahead(at(0.0, 0.0), on).unwrap()),
            [at(0.0, 10.0), at(10.0, 30.0), at(30.0, 30.0)]
        );
        assert!(!looks(&mut far, at(0.0, 30.0), None), "it's on its way");
        assert!(looks(&mut far, at(30.0, 30.0), None));
        assert!(!looks(&mut far, at(30.0, 30.0), None), "there's none, so it goes straight on");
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
            // First it plans its way, which it's then held up on too.
            [0, 1, late + 1, late + 2, 2 * late + 2]
                .map(|ticks| headway.go_on(at(0.0), 10.0, (false, ticks), |_| Some(way.clone())))
        };
        assert_eq!(held_up(None), [false, false, true, false, true]);
        assert_eq!(held_up(Some((1..9).map(|i| at(10.0 * i as f32)).collect())), [false, false, false, false, true]);
    }

    /// Some deer of a herd in a field, this far apart.
    fn herd(apart: f32) -> Sim {
        herd_in(2, apart)
    }

    /// The same, with so many chunks loaded around them.
    fn herd_in(radius: i32, apart: f32) -> Sim {
        let mut sim = crate::made::sim(1, radius);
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
            let deer = &sim.animals.all[0];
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
        let to = sim.player.pos + Vec3::X * east;
        let to = ChunkPos::of_block(to.x.floor() as i32, to.z.floor() as i32);
        let tag = regions.add_real_herd(Kind::Deer, to, 5);
        sim.animals.all.iter_mut().for_each(|a| a.herd = Some(tag));
        sim.populations.set(regions, &sim.world.chunks);
        // Nobody's there to run from.
        sim.player.pos.x -= 25.0;
        for _ in 0..(seconds * crate::TICK_RATE) as u32 {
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
    fn a_herd_walks_around_a_cliff() {
        let mut sim = herd_in(4, 3.0);
        while !sim.world.is_settled() {
            sim.stream();
        }
        let foot = sim.player.pos.floor().as_ivec3() + IVec3::new(8, 0, 0);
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
        sim.animals.all.iter_mut().for_each(|a| a.finds_nothing = false);
        let mut hungry = |count: usize| {
            sim.animals.all.iter_mut().filter(|a| a.herd == Some(tag)).take(count).for_each(|a| a.finds_nothing = true);
            sim.move_herds_on();
            spot(&sim) != first
        };
        assert_eq!([1, 3].map(&mut hungry), [false, true]);
    }

    #[test]
    fn a_herd_grazes_where_it_gets_at_the_most_or_nowhere_near_if_thats_too_little() {
        let at = |x: i32| ChunkPos::new(x, 0);
        // The most in one chunk is at 9, but there's more around 3.
        let finds = [(2, 5.0), (3, 6.0), (4, 5.0), (9, 8.0)].into_iter().map(|(x, kcal)| (at(x), kcal)).collect();
        assert_eq!(grazes_next(&finds, None, 24.0), Some(at(3)));
        assert_ne!(grazes_next(&finds, Some(at(3)), 24.0), Some(at(3)), "it was there");
        assert_eq!(grazes_next(&finds, None, 24.1), None);
        assert_eq!(grazes_next(&HashMap::default(), None, 0.0), None);
    }

    #[test]
    fn hungry_ones_graze_on_their_way_and_the_rest_go_on() {
        // It's far to its spot, and nobody has walked yet.
        let (mut sim, _) = walk(herd(3.0), 400.0, 1.0 / crate::TICK_RATE);
        sim.gather_herds();
        let at = sim.animals.all[0].pos;
        let goes_on = |sim: &mut Sim, food: f32, behind: f32| {
            sim.animals.looks.set(0);
            let mut deer = Animal::at(Kind::Deer, at);
            (deer.food, deer.herd) = (food, sim.animals.all[0].herd);
            deer.pos -= Vec3::X * behind;
            deer.pos = sim.world.place_to_stand(deer.pos).expect("it's a field");
            sim.keep_to_herd(&mut deer).is_some()
        };
        assert_eq!([0.7, 1.0].map(|food| goes_on(&mut sim, food, 0.0)), [false, true]);
        assert!(goes_on(&mut sim, 0.7, 25.0), "it's too far behind");
    }

    #[test]
    fn a_herd_finds_its_way_though_the_one_in_its_middle_is_stuck() {
        let (mut sim, _) = walk(herd(3.0), 400.0, 1.0 / crate::TICK_RATE);
        while sim.world.awaits_footing() {
            sim.world.look_for_footing();
        }
        let free = sim.animals.all[0].pos;
        let far = |a: &&Animal| a.pos.distance(free);
        let stuck = sim.animals.all.iter().max_by(|a, b| far(a).total_cmp(&far(b))).unwrap().pos;
        let to = stuck + Vec3::X * 3.0;
        // Up on a pillar.
        let foot = stuck.floor().as_ivec3();
        (0..8).for_each(|y| sim.world.put(foot + IVec3::Y * y, Block::Stone));
        let stuck = stuck + Vec3::Y * 8.0;
        let finds = |all: &[Point]| {
            sim.animals.looks.set(0);
            sim.way_for_herd(Kind::Deer, (all, stuck), to.xz(), 2.0).unwrap().is_some()
        };
        assert_eq!([finds(&[stuck]), finds(&[stuck, free])], [false, true]);
    }

    #[test]
    fn a_herd_leaves_for_the_south_only_if_theres_no_food_near_it() {
        let goes_south = |grows: bool| {
            let (mut sim, tag) = walk(herd(3.0), 0.0, 0.0);
            sim.gather_herds();
            if !grows {
                let land: Vec<_> = sim.world.chunks.loaded().copied().collect();
                land.iter().for_each(|pos| sim.world.graze(*pos, crate::regions::kinds::Food::Grass, 1e9, || 0.0));
            }
            let spot = |sim: &Sim| sim.populations.regions().unwrap().herd_spot(tag).unwrap();
            let is_loaded = |sim: &Sim| sim.world.chunks.is_loaded(&chunk_of(spot(sim)));
            sim.leave_bare_land(tag);
            (!is_loaded(&sim), spot(&sim).z.raw() > sim.player.pos.z.raw())
        };
        assert!(!goes_south(true).0);
        assert_eq!(goes_south(false), (true, true));
    }

    #[test]
    fn a_herd_of_over_fifty_becomes_two_that_part() {
        let split = |count: usize| {
            let mut sim = herd(3.0);
            let mut regions = GOOD_LAND.clone();
            let here = ChunkPos::of_block(sim.player.pos.x.floor() as i32, sim.player.pos.z.floor() as i32);
            let tag = regions.add_real_herd(Kind::Deer, here, count as u32);
            sim.populations.set(regions, &sim.world.chunks);
            sim.animals.all[0].herd = Some(tag);
            sim.animals.all[0].life.id = 1;
            let deer = sim.animals.all[0].clone();
            sim.animals.all = vec![deer; count];
            // The last is a young one, of the first.
            sim.animals.all[1..].iter_mut().for_each(|a| a.life.id = 0);
            let young = &mut sim.animals.all[count - 1];
            (young.life.age, young.life.mother) = (0.0, 1);
            sim.gather_herds();
            assert_eq!(sim.animals.all[count - 1].herd, sim.animals.all[0].herd);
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
        assert!((herd.size - 5.0).abs() < 0.01, "{}", herd.size);
    }
}
