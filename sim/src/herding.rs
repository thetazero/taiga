//! How the real ones of a herd stay together. Its spot is where the whole herd is, or goes to: see `regions::herds`. They
//! keep to a place between them and that, so they walk there together, and off loaded land if it's elsewhere.

use crate::animals::{Animal, Kind};
use crate::birds::Alarm;
use crate::hash::HashMap;
use crate::paths::Aim;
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

impl Gathering {
    /// Of so many around a point, that go to `spot`.
    fn of(count: usize, middle: Point, spot: Option<Flat>) -> Self {
        let room = ROOM + ROOM_EACH * (count as f32).sqrt();
        let way = spot.map(|spot| spot - middle.xz()).filter(|way| way.length() > room).unwrap_or_default();
        let ahead = way.clamp_length_max(room);
        Self { at: middle + Vec3::new(ahead.x, 0.0, ahead.y), middle, room, arrived: ahead == Vec2::ZERO }
    }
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
    pub(crate) fn gather_herds(&self) -> HashMap<u32, Gathering> {
        let mut herds: HashMap<u32, Vec<Point>> = HashMap::default();
        for animal in self.animals.all.iter().filter(|a| a.keeps_to_herd()) {
            if let Some(tag) = animal.herd {
                herds.entry(tag).or_default().push(animal.pos);
            }
        }
        let spot = |tag| self.populations.regions().and_then(|regions| regions.herd_spot(tag));
        let gather = |(tag, all): (u32, Vec<Point>)| {
            let middle = Point::middle_of(all.iter().copied())?;
            Some((tag, Gathering::of(all.len(), middle, spot(tag))))
        };
        herds.into_iter().filter_map(gather).collect()
    }

    /// Herds go on from where they are once there's too little left to eat.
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
            self.populations.move_on(tag);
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
    use crate::chunk::ChunkPos;
    use crate::regions::Regions;
    use crate::regions::kinds::FOOD;
    use crate::ways::{CHUNKS, Ways};

    #[test]
    fn a_herd_goes_to_its_spot_a_bit_at_a_time() {
        let middle = Point::from(Vec3::new(10.0, 5.0, 10.0));
        let to = |x: f32| Gathering::of(25, middle, Some(Vec2::new(x, 10.0).into())).at;
        assert_eq!([10.0, 20.0, 500.0].map(|x| to(x).distance(middle)), [0.0, 0.0, 16.0]);
        assert!((to(500.0) - middle).x > 0.0);
        assert!(Gathering::of(100, middle, None).room > Gathering::of(5, middle, None).room);
    }

    #[test]
    fn each_keeps_its_side_of_the_herd() {
        let middle = Point::from(Vec3::new(10.0, 5.0, 10.0));
        let herd = Gathering::of(25, middle, Some(Vec2::new(500.0, 10.0).into()));
        let off = |z: f32| herd.place(middle + Vec3::Z * z) - herd.at;
        assert_eq!([-5.0, 0.0, 5.0].map(|z| off(z).z), [-5.0, 0.0, 5.0]);
        assert!(off(300.0).length() < herd.room, "those that strayed come back");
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
        let mut regions = Regions::of(Ways::all_land(), vec![[1.0; FOOD]; (CHUNKS * CHUNKS) as usize]);
        regions.count_real();
        let to = sim.player.pos + Vec3::X * east;
        let to = ChunkPos::of_block(to.x.floor() as i32, to.z.floor() as i32);
        let tag = regions.add_real_herd(to, 5);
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
        sim.animals.herds = sim.gather_herds();
        sim.animals.all.iter_mut().for_each(|a| a.finds_nothing = false);
        let mut hungry = |count: usize| {
            sim.animals.all.iter_mut().filter(|a| a.herd == Some(tag)).take(count).for_each(|a| a.finds_nothing = true);
            sim.move_herds_on();
            spot(&sim) != first
        };
        assert_eq!([1, 3].map(&mut hungry), [false, true]);
    }

    #[test]
    fn a_herd_that_leaves_walks_off_loaded_land() {
        let (sim, tag) = walk_to(400.0);
        assert!(of(&sim, tag).is_empty(), "they're numbers");
        let herd = sim.populations.regions().unwrap().herds.iter().find(|h| h.tag == tag).unwrap();
        assert!((herd.size - 5.0).abs() < 0.01, "{}", herd.size);
    }
}
