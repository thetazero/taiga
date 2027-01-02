//! Sleeping in a bed. The game goes by faster meanwhile. Everything in it still happens, but most animals sleep too: see
//! `doze`.

use crate::places::same;
use crate::ranks::Sorts;
use crate::{Block, ChunkPos, Input, Player, Point, Setting, Sim, TICK, climate};
use glam::{IVec3, Vec2, Vec3};
use serde::{Deserialize, Serialize};

/// Colder than this, and getting colder, the player doesn't sleep.
const TOO_COLD: f32 = 30.0;
/// How high over the bottom of a bed a sleeper's eyes are.
const EYES: f32 = 0.8;
/// More layers of snow than this bury a bed.
const BURIED: u8 = 4;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Sleep {
    /// The head of the bed, and which way that is from its foot.
    pub head: IVec3,
    pub way: IVec3,
    /// How long they've slept, in seconds.
    pub time: f32,
    /// Whether the keys that get them up are still down from before.
    restless: bool,
    /// What their health was in the last tick.
    health: f32,
}

impl Sleep {
    /// How high someone in bed reaches from the floor, in blocks.
    pub(crate) const LIES: f32 = 0.9;

    /// The middles of the bottoms of its two cells, the head first.
    pub(crate) fn halves(&self) -> [Point; 2] {
        [self.head, self.head - self.way].map(|p| (p.as_vec3() + Vec3::new(0.5, 0.0, 0.5)).into())
    }
}

/// Where the eyes of someone are who sleeps in the bed with this head.
pub fn sleep_eye(head: IVec3) -> Vec3 {
    head.as_vec3() + Vec3::new(0.5, EYES, 0.5)
}

pub(crate) fn is_bed_head(block: Block) -> bool {
    block.bed().is_some_and(|bed| bed.is_head)
}

impl Setting {
    /// Whether the sun is down.
    pub fn is_night(&self) -> bool {
        climate::is_night(self.time)
    }
}

impl Sim {
    /// Where the player's eyes are, `t` (0 to 1) of the way from the last tick to this one.
    pub fn eye(&self, t: f32) -> Point {
        match &self.entities.me.sleep {
            Some(sleep) => sleep_eye(sleep.head).into(),
            None => self.entities.me.player.eye(t),
        }
    }

    /// Which way they look, `t` (0 to 1) of the way from the last tick to this one: in bed, up past its foot.
    pub fn look_direction(&self, t: f32) -> Vec3 {
        match &self.entities.me.sleep {
            Some(sleep) => (Vec3::Y * 0.15 - sleep.way.as_vec3()).normalize(),
            None => self.entities.me.player.looks_to(t),
        }
    }

    /// Whether they could sleep in the bed with this head now, or go on sleeping.
    fn can_sleep(&self, head: IVec3) -> bool {
        let is_free =
            |p: IVec3, bed: Block| self.world.buried(p) <= BURIED && !self.world.is_flooded(p, bed.standing_height());
        let is_bed = |p: IVec3| self.world.at(p).is_some_and(|b| b.bed().is_some() && is_free(p, b));
        let foot = self.world.bed_at(head);
        let freezing = self.entities.me.vitals.warmth < TOO_COLD && self.warming() < 0.0;
        self.is_night() && is_bed(head) && foot.is_some_and(is_bed) && !freezing
    }

    /// Go to sleep in a bed, either half of which is here, if that's possible now.
    pub(crate) fn go_to_sleep(&mut self, pos: IVec3) {
        let Some(bed) = self.world.at(pos).and_then(Block::bed) else { return };
        let head = if bed.is_head { pos } else { pos + bed.to_other };
        let is_taken = self.others().any(|p| p.sleep.is_some_and(|sleep| same(sleep.head, head)));
        if self.can_sleep(head) && !is_taken {
            self.entities.me.bed = Some(head);
            self.entities.me.sleep =
                Some(Sleep { head, way: bed.way, time: 0.0, restless: true, health: self.entities.me.player.health });
        }
    }

    /// Whoever's asleep as a tick begins goes nowhere in it.
    pub(crate) fn rest(&mut self) {
        let Some(sleep) = &mut self.entities.me.sleep else { return };
        sleep.time += TICK;
        self.entities.me.doing = Input::default();
    }

    /// Whether the player does nothing in a step because they're asleep. Trying to do anything wakes them.
    pub(crate) fn sleeps_on(&mut self, input: &Input) -> bool {
        let me = &mut *self.entities.me;
        let Some(sleep) = &mut me.sleep else { return false };
        // So that a click to get up doesn't go right back to bed, and a later one works.
        me.hands.use_held = input.use_held;
        me.hands.arm.guard.put_down(input.use_held);
        let moves = input.walk != Vec2::ZERO || input.jump || input.dig || input.use_held;
        if moves && !sleep.restless {
            me.sleep = None;
            return false;
        }
        sleep.restless &= moves;
        true
    }

    /// Wake up in the morning, or when something's wrong.
    pub(crate) fn wake(&mut self) {
        let health = self.entities.me.player.health;
        let Some(sleep) = &mut self.entities.me.sleep else { return };
        let hurt = health < std::mem::replace(&mut sleep.health, health);
        let head = sleep.head;
        if hurt || self.entities.me.death.is_some() || self.entities.me.won || !self.can_sleep(head) {
            self.entities.me.sleep = None;
        }
    }

    /// How many of those who are up are in bed, and how many are up at all.
    pub fn in_bed(&self) -> (usize, usize) {
        self.those_up().fold((0, 0), |(in_bed, all), p| (in_bed + usize::from(p.sleep.is_some()), all + 1))
    }

    /// Whether everyone who's up is asleep, so that time may go by faster.
    pub(crate) fn all_sleep(&self) -> bool {
        let (in_bed, all) = self.in_bed();
        all > 0 && in_bed == all
    }

    /// A bed here, its foot first, with its head away from the player, if there's room.
    pub(crate) fn placed_bed(&self, foot: IVec3) -> Vec<(IVec3, Block)> {
        let way = self.entities.me.player.way();
        let head = foot + way;
        let fits = [foot, head].into_iter().all(|p| {
            let someone = self.entities.me.someone_overlaps(p) || self.entities.animal_overlaps(p);
            self.world.at(p).is_some_and(Block::has_room) && self.world.is_firm(p - IVec3::Y) && !someone
        });
        if fits { vec![(foot, Block::of_bed(false, way)), (head, Block::of_bed(true, way))] } else { Vec::new() }
    }

    /// The head of the bed that the player last slept in, while it's there.
    pub fn bed(&self) -> Option<IVec3> {
        self.entities.me.bed
    }

    /// Those whose bed was destroyed have none any more, whether they're here or not.
    pub(crate) fn lose_beds(&mut self) {
        for head in std::mem::take(&mut self.world.beds_gone) {
            self.keep_beds(|bed| !same(bed, head));
        }
    }

    /// The same for beds that already weren't there when the world was saved.
    pub(crate) fn lose_missing_beds(&mut self) {
        let of_all = self.entities.me.all().chain(&self.away).map(|p| p.bed);
        let is_there = |p: &IVec3| {
            let chunk = self.world.known_chunk(ChunkPos::of_block(p.x, p.z));
            chunk.is_some_and(|c| is_bed_head(c.at(*p)))
        };
        let missing: Vec<_> = of_all.flatten().filter(|p| !is_there(p)).collect();
        self.keep_beds(|bed| !missing.contains(&bed));
    }

    fn keep_beds(&mut self, stays: impl Fn(IVec3) -> bool) {
        let all = self.entities.me.all_mut().chain(&mut self.around.away).map(|p| &mut p.bed);
        all.for_each(|bed| *bed = bed.filter(|p| stays(*p)));
    }

    /// Where to stand by the player's bed, which is loaded if need be.
    pub(crate) fn by_bed(&mut self) -> Option<Point> {
        let head = self.bed()?;
        let top = self.world.prepare(head.x, head.z);
        let foot = self.world.bed_at(head).unwrap_or(head);

        let range = |r: i32| -r..=r;
        let around = range(4).flat_map(|x| range(3).flat_map(move |y| range(4).map(move |z| IVec3::new(x, y, z))));
        let mut around: Vec<IVec3> = around.map(|d| head + d).collect();
        around.sort_by_rank(|&p| {
            let far = |half: IVec3| (p - half).abs().element_sum();
            // Right next to it, where there's no wall in between, or else on it.
            match far(head).min(far(foot)) {
                0 => 3,
                n => 2 * n,
            }
        });
        Some(around.into_iter().find_map(|p| self.standing_room(p)).map_or(top, Point::from))
    }

    /// Where the player's feet would be if they stood in a cell, if they can.
    fn standing_room(&self, p: IVec3) -> Option<Vec3> {
        let height = self.world.standing_height(p.x, p.y, p.z);
        let held_up = height > 0.0 || self.world.standing_height(p.x, p.y - 1, p.z) >= 1.0;
        let pos = p.as_vec3() + Vec3::new(0.5, height, 0.5);
        let player = Player::at(pos);
        let fits = height < 1.0 && held_up && player.body().touched(&self.world.chunks).is_empty();
        (fits && !player.in_water(&self.world) && !player.in_fire(&self.world)).then_some(pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overview::Progress;
    use crate::{DAY, LOAD_RADIUS};
    use std::time::{Duration, Instant};

    #[test]
    fn nobody_sleeps_in_a_flooded_bed() {
        let mut sim = crate::made::sim(1, 1);
        while !sim.is_night() {
            sim.time += DAY / 240.0;
        }
        let foot = sim.entities.me.player.pos.floor().as_ivec3() + IVec3::Y * 20;
        let head = foot - IVec3::Z;
        sim.world.set(foot, Block::Bed);
        sim.world.set(head, Block::BedHead);
        assert!(sim.can_sleep(head));
        sim.world.wet(head);
        assert!(!sim.can_sleep(head));
    }

    #[test]
    fn who_went_to_a_dry_bed_from_the_water_breathes() {
        let mut sim = crate::made::sim(1, 1);
        while !sim.is_night() {
            sim.time += DAY / 240.0;
        }
        let feet = sim.entities.me.player.pos.floor().as_ivec3();
        (0..3).for_each(|up| sim.world.set(feet + IVec3::Y * up, Block::Water));
        let foot = feet + IVec3::Y * 20;
        sim.world.set(foot, Block::Bed);
        sim.world.set(foot - IVec3::Z, Block::BedHead);
        let mut holds_breath = || {
            sim.entities.me.vitals.without_air = 5.0;
            sim.live(false);
            let holds = sim.entities.me.vitals.without_air > 5.0;
            sim.go_to_sleep(foot);
            assert!(sim.entities.me.sleep.is_some());
            holds
        };
        assert_eq!([holds_breath(), holds_breath()], [true, false]);
    }

    #[test]
    fn a_click_that_wakes_them_does_not_put_them_back_to_bed_however_the_steps_come() {
        let mut sim = crate::made::sim(1, 1);
        while !sim.is_night() {
            sim.time += DAY / 240.0;
        }
        let foot = sim.entities.me.player.pos.floor().as_ivec3() - IVec3::Z * 2;
        sim.world.set(foot, Block::Bed);
        sim.world.set(foot - IVec3::Z, Block::BedHead);
        sim.entities.me.player.look_at(foot.as_vec3() + Vec3::new(0.5, 0.2, 0.5));
        let click = Input { use_held: true, ..Input::default() };
        for steps in [&[click][..], &[Input::default(), click], &[Input::default(), click, click]] {
            sim.tick(&Input::default());
            sim.tick(&click);
            assert!(sim.entities.me.sleep.is_some());
            sim.tick(&Input::default());
            sim.entities.me.steps = steps.iter().map(|&input| crate::players::Step::here(input)).collect();
            // As much time passed as they took.
            sim.entities.me.hands.limits.wait(TICK * steps.len() as f32);
            sim.pass();
            assert!(sim.entities.me.sleep.is_none(), "after {} steps", steps.len());
        }
    }

    /// How long the player has to wait for a night in a real world to go by, in `WORLD`, a copy of a save,
    /// or only for the first `HOURS` of it: `WORLD=copy.taiga cargo test --release report_night -- --ignored --nocapture`.
    #[test]
    #[ignore = "it's a report"]
    fn report_night() {
        let path = std::env::var("WORLD").expect("which world");
        let radius = std::env::var("RADIUS").ok().and_then(|r| r.parse().ok()).unwrap_or(LOAD_RADIUS);
        let (mut sim, _saver) = crate::worlds::open(path.as_ref(), radius).unwrap();
        sim.set_up_animals(&Progress::default()).unwrap();
        while !sim.world.is_settled() {
            sim.pass();
            std::thread::sleep(Duration::from_millis(1));
        }
        while sim.is_night() {
            sim.time += DAY / 240.0;
        }
        while !sim.is_night() {
            sim.time += DAY / 2400.0;
        }
        let foot = sim.entities.me.player.pos.floor().as_ivec3();
        sim.world.set(foot, Block::Bed);
        sim.world.set(foot - IVec3::Z, Block::BedHead);
        // What was skipped is caught up with.
        for _ in 0..600 {
            sim.heal();
            sim.pass();
        }
        let hours = std::env::var("HOURS").ok().and_then(|h| h.parse().ok()).unwrap_or(24.0);
        println!("the night begins, on day {:.1}", sim.time / DAY);
        let count = |sim: &Sim| {
            // How many of each kind there are, and how many of those are on their way to a region elsewhere.
            let mut kinds = std::collections::BTreeMap::<_, (usize, usize)>::new();
            for animal in sim.entities.living() {
                let (all, bound) = kinds.entry(animal.kind.name()).or_default();
                (*all, *bound) = (*all + 1, *bound + usize::from(animal.bound.is_some()));
            }
            kinds
        };
        let (from, before) = (sim.time, count(&sim));
        let mut took = Vec::new();
        while sim.is_night() && sim.time - from < hours * DAY / 24.0 {
            sim.heal();
            if sim.entities.me.sleep.is_none() {
                sim.go_to_sleep(foot);
            }
            assert!(sim.all_sleep());
            let start = Instant::now();
            sim.pass();
            took.push(start.elapsed());
        }
        let mut awake = std::collections::BTreeMap::<_, usize>::new();
        sim.entities.animals.iter().filter(|a| !a.dozes).for_each(|a| *awake.entry(a.kind.name()).or_default() += 1);
        println!("awake: {awake:?}");
        // As the server does it.
        let (tick, mut waited, mut i) = (Duration::from_secs_f32(TICK), Duration::ZERO, 0);
        while i < took.len() {
            let mut spent = Duration::ZERO;
            for t in took[i..].iter().take(crate::server::SLEEP_SPEED) {
                (spent, i) = (spent + *t, i + 1);
                if spent > crate::server::SLEEP_TICK {
                    break;
                }
            }
            waited += spent.max(tick);
        }
        let all: Duration = took.iter().sum();
        let mean = all.as_secs_f32() * 1000.0 / took.len() as f32;
        took.sort();
        let part = |of: f32| took[(took.len() as f32 * of) as usize].as_secs_f32() * 1000.0;
        let sum = |all: &std::collections::BTreeMap<_, (usize, usize)>| all.values().map(|c| c.0).sum::<usize>();
        let after = count(&sim);
        println!(
            "{} animals, then {}, and of each kind, with those on their way elsewhere:",
            sum(&before),
            sum(&after)
        );
        for (kind, is) in after {
            println!("{kind:15} {:?} {is:?}", before.get(kind).copied().unwrap_or_default());
        }
        println!("{:.0} s of night in {:.1} s", sim.time - from, waited.as_secs_f32());
        println!("a tick: mean {mean:.2} ms, median {:.2}, 99% {:.2}, 99.9% {:.2}", part(0.5), part(0.99), part(0.999));
    }

    #[test]
    fn a_button_that_was_down_as_they_woke_raises_no_shield_for_them_or_on_the_server() {
        let holds = Input { use_held: true, ..Input::default() };
        for is_client in [true, false] {
            let mut sim = crate::made::sim(1, 1);
            sim.entities.me.inventory = crate::Inventory::default();
            sim.entities.me.inventory.add(crate::Item::Shield, 1);
            sim.entities.me.player.look_along(glam::Vec3::Y);
            let (head, way) = (IVec3::ZERO, IVec3::X);
            sim.entities.me.sleep = Some(Sleep { head, way, time: 1.0, restless: false, health: 100.0 });
            if is_client {
                sim.arm_now(&holds);
            } else {
                assert!(!sim.sleeps_on(&holds));
            }
            sim.entities.me.sleep = None;
            (0..30).for_each(|_| sim.use_hands(&holds));
            assert!(!sim.is_guarding());
            // Until it's pressed again.
            sim.use_hands(&Input::default());
            (0..30).for_each(|_| sim.use_hands(&holds));
            assert!(sim.is_guarding());
        }
    }
}
