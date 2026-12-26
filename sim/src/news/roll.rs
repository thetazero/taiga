//! What clients elsewhere believe of the animals, which is the same for all of them. They have each go on as it did, by the
//! same rule as here. So they only have to be told of those that did something else, and that's packed once for everyone.

use crate::animals::{ANIMAL, Animal, LOOKS_HIT};
use crate::hash::HashMap;
use crate::wire::{Expect, In, Out};
use crate::{Block, ChunkPos, Point, TICK_RATE};
use glam::IVec3;
use std::array::from_fn;
use std::ops::Range;
use std::sync::Arc;

/// Every so many ticks, a client is told all of an animal that it sees. They take turns.
const WHOLE: u64 = 20 * TICK_RATE as u64;
/// More animals than there can be.
const MOST: usize = 1 << 20;
/// Who has had no news for this many ticks is told of all of them anew.
const LONGEST: u64 = 1 << 12;
/// Who missed no more than this many is told how animals differ from what it has them do meanwhile.
const LATE: u64 = 2 * TICK_RATE as u64;
/// Every so many ticks, and when its player gets into another chunk, it's looked at which animals each client sees. In
/// between, they only come and go where the land ends.
const LOOKS: u64 = 20;

type Row = [i32; ANIMAL];

/// An animal as it's believed to be, and by how much it changed in the last tick.
#[derive(Clone)]
pub(super) struct Believed {
    row: Row,
    step: Row,
}

impl Believed {
    fn new(row: Row) -> Self {
        Self { row, step: [0; ANIMAL] }
    }

    fn become_row(&mut self, now: Row) {
        self.step = from_fn(|n| now[n].wrapping_sub(self.row[n]));
        self.row = now;
    }

    /// How far off from what's believed it is now.
    fn off(&self, now: &Row, expect: &[Expect; ANIMAL]) -> Row {
        from_fn(|n| now[n].wrapping_sub(expect[n].next(self.row[n], self.step[n], now)))
    }

    /// It goes on as it did, but for being this far off.
    fn go_on(&mut self, off: &Row, expect: &[Expect; ANIMAL]) {
        let mut now = [0; ANIMAL];
        for n in 0..ANIMAL {
            now[n] = expect[n].next(self.row[n], self.step[n], &now).wrapping_add(off[n]);
        }
        self.become_row(now);
    }

    /// Whether it's believed to stay as it is.
    fn is_still(&self, expect: &[Expect; ANIMAL]) -> bool {
        (0..ANIMAL).all(|n| match expect[n] {
            Expect::Same => true,
            Expect::Step => self.step[n] == 0,
            Expect::By(other) => self.row[other] == 0,
        })
    }

    /// How far off it is from another: its numbers, and by how much those that go on by themselves changed.
    fn unlike(&self, other: &Self, expect: &[Expect; ANIMAL]) -> (Row, Row) {
        let step = |n: usize| self.step[n].wrapping_sub(other.step[n]);
        let steps = from_fn(|n| if matches!(expect[n], Expect::Step) { step(n) } else { 0 });
        (from_fn(|n| self.row[n].wrapping_sub(other.row[n])), steps)
    }

    fn change(&mut self, (row, step): (Row, Row)) {
        for n in 0..ANIMAL {
            self.row[n] = self.row[n].wrapping_add(row[n]);
            self.step[n] = self.step[n].wrapping_add(step[n]);
        }
    }

    fn write(&self, out: &mut Out, expect: &[Expect; ANIMAL]) {
        let (row, step) = self.unlike(&Self::new([0; ANIMAL]), expect);
        write_some(out, &row);
        write_some(out, &step);
    }

    fn read(from: &mut In) -> Option<Self> {
        Some(Self { row: read_some(from)?, step: read_some(from)? })
    }
}

/// Only those that aren't 0, and which those are.
fn write_some(out: &mut Out, all: &Row) {
    out.uint((0..ANIMAL).filter(|&n| all[n] != 0).map(|n| 1 << n).sum());
    all.iter().filter(|v| **v != 0).for_each(|&v| out.int(v.into()));
}

fn read_some(from: &mut In) -> Option<Row> {
    let which = from.uint()?;
    let mut all = [0; ANIMAL];
    for (_, v) in all.iter_mut().enumerate().filter(|(n, _)| which >> n & 1 == 1) {
        *v = from.int()? as i32;
    }
    Some(all)
}

/// What can become different of an animal that does nothing, as when it's cold, heals, or someone milks it.
type Undergoes = ([f32; 5], [bool; 5], Option<IVec3>, Option<Block>);

fn undergoes(animal: &Animal) -> Undergoes {
    let Animal { health, food, cut, asleep, hibernating, in_nest, eaten, home, carries, .. } = *animal;
    let life = &animal.life;
    ([health, food, cut, life.age, life.milk], [life.tame, asleep, hibernating, in_nest, eaten], home, carries)
}

/// Places in the list are told in order, each by how many are left out before it, as that mostly takes a single byte.
fn write_place(out: &mut Out, at: usize, next: &mut usize) {
    out.uint((at - *next) as u64);
    *next = at + 1;
}

fn read_place(from: &mut In, next: &mut usize) -> Option<usize> {
    let at = next.checked_add(usize::try_from(from.uint()?).ok()?).filter(|at| *at < MOST)?;
    *next = at + 1;
    Some(at)
}

/// Where an animal is in the list. It stays there for as long as it's around.
struct Slot {
    /// Of the animal that's there, or 0.
    tag: u32,
    pos: Point,
    undergoes: Undergoes,
    /// As `Animal::skipped`, then.
    skipped: u32,
    is: Believed,
    /// What it was before it was last compared, and when that was.
    was: Believed,
    compared: u64,
    /// When it was last there, and last did something else than was believed.
    there: u64,
    changed: u64,
    came: u64,
    /// How that's told, if it was just now.
    part: Range<usize>,
}

pub(crate) struct Roll {
    expect: [Expect; ANIMAL],
    slots: Vec<Slot>,
    free: Vec<usize>,
    /// By tag, and by where it was in `Animals::all`, as they mostly stay in the same order.
    places: HashMap<u32, usize>,
    order: Vec<usize>,
    /// Those that there's something to tell of since the last time, by place: they did something, came, are gone, or have
    /// their turn. With whether it just came, so that nobody knows yet if they see it.
    fresh: Vec<(usize, bool)>,
    /// How many times it was brought up to date, and in which tick of the world last.
    times: u64,
    ticks: u32,
    packed: Arc<Vec<u8>>,
}

impl Default for Roll {
    fn default() -> Self {
        Self {
            expect: Animal::expected(),
            slots: Vec::new(),
            free: Vec::new(),
            places: HashMap::default(),
            order: Vec::new(),
            fresh: Vec::new(),
            times: 0,
            ticks: 0,
            packed: Arc::default(),
        }
    }
}

impl Roll {
    /// Bring it up to date, by how many ticks there were in the world. Those without a tag yet are in it from the next time.
    pub fn update(&mut self, all: &[Animal], ticks: u32) {
        self.times += 1;
        let passed = ticks.wrapping_sub(std::mem::replace(&mut self.ticks, ticks));
        let (now, mut out) = (self.times, Out::default());
        let mut order = Vec::with_capacity(all.len());
        for (i, animal) in all.iter().enumerate().filter(|(_, a)| a.tag != 0) {
            let guess = self.order.get(i).copied().filter(|&at| self.slots[at].tag == animal.tag);
            let Some(at) = guess.or_else(|| self.places.get(&animal.tag).copied()) else {
                order.resize(i, 0);
                order.push(self.add(animal));
                continue;
            };
            order.resize(i, 0);
            order.push(at);
            let slot = &mut self.slots[at];
            (slot.there, slot.part) = (now, 0..0);
            // Most do nothing in most ticks, so there's no need to look at all of it. One that did anything since, even if it
            // only turned, skipped fewer.
            let was_idle = animal.skipped == slot.skipped.wrapping_add(passed);
            slot.skipped = animal.skipped;
            let is_idle = was_idle
                && !animal.is_dead()
                && animal.since_hit >= LOOKS_HIT
                && animal.pos == slot.pos
                && undergoes(animal) == slot.undergoes
                && !is_turn(at, now);
            if is_idle && slot.is.is_still(&self.expect) {
                continue;
            }
            let row = animal.row();
            let off = slot.is.off(&row, &self.expect);
            (slot.pos, slot.undergoes) = (animal.pos, undergoes(animal));
            (slot.was, slot.compared) = (slot.is.clone(), now);
            slot.is.become_row(row);
            if off != [0; ANIMAL] {
                let start = out.0.len();
                write_some(&mut out, &off);
                (slot.part, slot.changed) = (start..out.0.len(), now);
            }
        }
        self.order = order;
        self.fresh.clear();
        for (at, slot) in self.slots.iter_mut().enumerate().filter(|(_, s)| s.tag != 0) {
            if slot.there != now {
                self.places.remove(&slot.tag);
                slot.tag = 0;
                self.free.push(at);
                self.fresh.push((at, false));
            } else if slot.changed == now || is_turn(at, now) {
                self.fresh.push((at, slot.came == now));
            }
        }
        self.packed = Arc::new(out.0);
    }

    fn add(&mut self, animal: &Animal) -> usize {
        let is = Believed::new(animal.row());
        let slot = Slot {
            tag: animal.tag,
            pos: animal.pos,
            undergoes: undergoes(animal),
            skipped: animal.skipped,
            is: is.clone(),
            was: is,
            compared: self.times,
            there: self.times,
            changed: self.times,
            came: self.times,
            part: 0..0,
        };
        let at = self.free.pop().unwrap_or(self.slots.len());
        match self.slots.get_mut(at) {
            Some(free) => *free = slot,
            None => self.slots.push(slot),
        }
        self.places.insert(animal.tag, at);
        at
    }
}

/// Whether all of the animal at a place in the list is told now.
fn is_turn(at: usize, now: u64) -> bool {
    (now + at as u64).is_multiple_of(WHOLE)
}

/// What a client was told of it.
#[derive(Default)]
pub(super) struct RollTold {
    /// The tag of the animal at each place in the list that it sees, or 0.
    sees: Vec<u32>,
    times: u64,
    /// When all of them were last looked at.
    looked: u64,
    /// In which chunk its player was then.
    here: Option<ChunkPos>,
    /// What it believed of those when it began to miss ticks.
    late: HashMap<usize, Believed>,
}

impl RollTold {
    /// It's told nothing in this tick, as it's still busy.
    pub fn miss(&mut self, roll: &Roll) {
        // Only in the first of those is it still known what all of them were like in the one before.
        if self.times == 0 || roll.times != self.times + 1 {
            return;
        }
        let seen =
            roll.slots.iter().zip(&self.sees).enumerate().filter(|(_, (slot, tag))| **tag != 0 && slot.tag == **tag);
        let was = |slot: &Slot| if slot.compared == roll.times { slot.was.clone() } else { slot.is.clone() };
        self.late = seen.map(|(at, (slot, _))| (at, was(slot))).collect();
    }

    /// `here` is the chunk that its player is in.
    pub fn news(&mut self, roll: &Roll, here: ChunkPos, is_seen: impl Fn(Point) -> bool) -> RollNews {
        // It may have missed some, while it was busy.
        let (last, times) = (self.times, roll.times);
        let passed = if last == 0 { 0 } else { (times - last).min(LONGEST) };
        if passed == LONGEST {
            self.sees.clear();
        }
        self.times = times;
        self.sees.resize(roll.slots.len(), 0);
        let mut late = std::mem::take(&mut self.late);
        if passed > LATE {
            late.clear();
        }
        let mut news = RollNews {
            passed,
            gone: Vec::new(),
            packed: roll.packed.clone(),
            parts: Vec::new(),
            late: Vec::new(),
            whole: Vec::new(),
        };
        let looks = passed != 1 || times - self.looked >= LOOKS || self.here != Some(here);
        if looks {
            (self.looked, self.here) = (times, Some(here));
        }
        let (all, fresh) = if looks { (0..roll.slots.len(), &[][..]) } else { (0..0, &roll.fresh[..]) };
        for (at, may_come) in all.map(|at| (at, true)).chain(fresh.iter().copied()) {
            let seen = &mut self.sees[at];
            if *seen == 0 && !may_come {
                continue;
            }
            let slot = &roll.slots[at];
            let sees = match slot.tag {
                0 => 0,
                tag if may_come => {
                    if is_seen(slot.pos) {
                        tag
                    } else {
                        0
                    }
                }
                _ => *seen,
            };
            let is_new = *seen != sees;
            if is_new && *seen != 0 {
                news.gone.push(at);
            }
            *seen = sees;
            if sees == 0 {
                continue;
            }
            let has_changed = slot.changed > last;
            if is_new || passed > 0 && is_turn(at, times) {
                news.whole.push((at, slot.is.clone()));
            } else if has_changed && passed == 1 {
                news.parts.push((at, slot.part.clone()));
            } else if has_changed {
                match late.remove(&at) {
                    Some(mut has) => {
                        (0..passed).for_each(|_| has.go_on(&[0; ANIMAL], &roll.expect));
                        news.late.push((at, slot.is.unlike(&has, &roll.expect)));
                    }
                    None => news.whole.push((at, slot.is.clone())),
                }
            }
        }
        news
    }
}

/// What's new of the animals that a client sees.
pub(crate) struct RollNews {
    /// For how many ticks they went on since the last news.
    passed: u64,
    gone: Vec<usize>,
    /// Those that did something else, as it was packed for everyone, and which parts of that it sees.
    packed: Arc<Vec<u8>>,
    parts: Vec<(usize, Range<usize>)>,
    /// How others differ from what it has them do, if it missed ticks: see `Believed::unlike`.
    late: Vec<(usize, (Row, Row))>,
    /// Those that it hasn't seen yet, or that are told anew.
    whole: Vec<(usize, Believed)>,
}

impl RollNews {
    /// For a client that's told of all of them anew.
    pub fn all(all: &[Animal]) -> Self {
        let whole = all.iter().map(|a| Believed::new(a.row())).enumerate().collect();
        Self { passed: LONGEST, gone: Vec::new(), packed: Arc::default(), parts: Vec::new(), late: Vec::new(), whole }
    }

    pub fn write(&self, out: &mut Out) {
        let expect = Animal::expected();
        out.uint(self.passed);
        out.uint(self.gone.len() as u64);
        let mut next = 0;
        self.gone.iter().for_each(|&at| write_place(out, at, &mut next));
        out.uint(self.parts.len() as u64);
        next = 0;
        for (at, part) in &self.parts {
            write_place(out, *at, &mut next);
            out.0.extend(&self.packed[part.clone()]);
        }
        out.uint(self.late.len() as u64);
        next = 0;
        for (at, (row, step)) in &self.late {
            write_place(out, *at, &mut next);
            write_some(out, row);
            write_some(out, step);
        }
        out.uint(self.whole.len() as u64);
        next = 0;
        for (at, is) in &self.whole {
            write_place(out, *at, &mut next);
            is.write(out, &expect);
        }
    }
}

/// What a client believes.
#[derive(Default)]
pub(super) struct RollSeen(Vec<Option<Believed>>);

impl RollSeen {
    /// Returns all that it sees now.
    pub fn read(&mut self, from: &mut In) -> Option<Vec<Row>> {
        let expect = Animal::expected();
        let passed = from.uint().filter(|passed| *passed <= LONGEST)?;
        if passed == LONGEST {
            self.0.clear();
        }
        let mut next = 0;
        let gone = (0..from.count()?).map(|_| read_place(from, &mut next)).collect::<Option<Vec<_>>>()?;
        next = 0;
        let off = (0..from.count()?).map(|_| Some((read_place(from, &mut next)?, read_some(from)?)));
        let off: Vec<(usize, Row)> = off.collect::<Option<_>>()?;
        let mut off = off.into_iter().peekable();
        for (at, is) in self.0.iter_mut().enumerate() {
            let off = off.next_if(|off| off.0 == at).map_or([0; ANIMAL], |off| off.1);
            let Some(is) = is else { continue };
            for _ in 0..passed {
                is.go_on(&off, &expect);
            }
        }
        for at in gone {
            *self.0.get_mut(at)? = None;
        }
        next = 0;
        for _ in 0..from.count()? {
            let at = read_place(from, &mut next)?;
            self.0.get_mut(at)?.as_mut()?.change((read_some(from)?, read_some(from)?));
        }
        next = 0;
        for _ in 0..from.count()? {
            let at = read_place(from, &mut next)?;
            if at >= self.0.len() {
                self.0.resize(at + 1, None);
            }
            self.0[at] = Some(Believed::read(from)?);
        }
        Some(self.0.iter().flatten().map(|is| is.row).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animals::Kind;
    use glam::Vec3;

    /// A client that sees as far as this from where its player is.
    struct Client {
        told: RollTold,
        seen: RollSeen,
        sees: f32,
        at: Point,
        rows: Vec<Row>,
        bytes: usize,
    }

    impl Client {
        fn new(sees: f32) -> Self {
            let at = Point::from(Vec3::ZERO);
            Self { told: RollTold::default(), seen: RollSeen::default(), sees, at, rows: Vec::new(), bytes: 0 }
        }

        fn is_told(&mut self, roll: &Roll) {
            let mut out = Out::default();
            let (at, here) = (self.at, ChunkPos::containing(self.at));
            self.told.news(roll, here, |p| p.distance(at) < self.sees).write(&mut out);
            let mut from = In(&out.0);
            self.rows = self.seen.read(&mut from).expect("it can be read");
            assert!(from.0.is_empty());
            self.bytes = out.0.len();
        }

        fn has_all(&self, all: &[Animal]) {
            let mut real: Vec<_> =
                all.iter().filter(|a| a.pos.distance(self.at) < self.sees).map(Animal::row).collect();
            let mut rows = self.rows.clone();
            (real.sort_unstable(), rows.sort_unstable());
            assert!(rows == real, "{} of {}", rows.len(), real.len());
        }
    }

    impl Client {
        /// The same, but for those that came in sight or went out of it since it was last looked, when none goes farther than this.
        fn has_about_all(&self, all: &[Animal], far: f32) {
            let away = |a: &Animal| a.pos.distance(self.at);
            let has = |a: &&Animal| self.rows.contains(&a.row());
            let near: Vec<_> = all.iter().filter(|a| away(a) < self.sees + far).collect();
            assert!(near.iter().filter(|a| away(a) < self.sees - far).all(has), "it sees those that are near");
            assert_eq!(near.iter().copied().filter(has).count(), self.rows.len(), "and nothing that's gone or far");
        }
    }

    fn animal(tag: u32, x: f32) -> Animal {
        let mut animal = Animal::at(Kind::Deer, Vec3::X * x);
        animal.tag = tag;
        animal
    }

    fn walk(animal: &mut Animal, by: f32) {
        animal.previous_pos = animal.pos;
        animal.pos += Vec3::X * by;
        animal.walked += by.abs();
        animal.skipped = 0;
    }

    fn idle(animal: &mut Animal) {
        animal.previous_pos = animal.pos;
        animal.skipped += 1;
    }

    #[test]
    fn each_client_has_the_animals_that_it_sees_after_every_tick() {
        let mut roll = Roll::default();
        let mut all: Vec<_> = (1..=6).map(|i| animal(i, i as f32 * 10.0)).collect();
        let (mut near, mut far, mut slow) = (Client::new(35.0), Client::new(1000.0), Client::new(1000.0));
        for tick in 0..3 * WHOLE {
            match tick % 40 {
                // Two walk, one of them in and out of sight.
                0..20 => (walk(&mut all[0], 0.05), walk(&mut all[2], 0.5)),
                20..39 => (walk(&mut all[0], 0.0), walk(&mut all[2], -0.5)),
                _ => (idle(&mut all[0]), idle(&mut all[2])),
            };
            idle(&mut all[1]);
            match tick {
                100 => (all[1].since_hit, all[1].health) = (0.0, 3.0),
                101..500 => all[1].since_hit += crate::TICK,
                // It does nothing, but things happen to it.
                550 => all[1].health = 2.0,
                560 => all[1].life.tame = true,
                570 => all[1].life.milk = 0.5,
                600 => all[1].health = 0.0,
                601..700 => all[1].dead_for += crate::TICK,
                // One goes, and another comes that may get its place.
                700 => drop(all.remove(1)),
                710 => all.push(animal(9, 20.0)),
                720 => all.swap(0, 3),
                _ => {}
            }
            roll.update(&all, tick as u32 + 1);
            near.is_told(&roll);
            far.is_told(&roll);
            near.has_about_all(&all, 0.5 * LOOKS as f32);
            far.has_all(&all);
            // This one is busy for most of the time.
            if tick % 7 == 0 {
                slow.is_told(&roll);
                slow.has_all(&all);
            } else {
                slow.told.miss(&roll);
            }
        }
    }

    #[test]
    fn nothing_is_told_of_those_that_do_nothing_but_all_of_each_now_and_then() {
        let mut roll = Roll::default();
        let mut all: Vec<_> = (1..=40).map(|i| animal(i, i as f32)).collect();
        let mut client = Client::new(1000.0);
        let mut quiet = 0;
        for tick in 0..WHOLE + 2 {
            all.iter_mut().for_each(idle);
            roll.update(&all, tick as u32 + 1);
            client.is_told(&roll);
            quiet += u64::from(tick > 1 && client.bytes == 5);
        }
        // Each took its turn.
        assert_eq!(quiet, WHOLE - 40);
    }

    #[test]
    fn who_jumps_elsewhere_sees_the_animals_there_at_once() {
        let (mut roll, mut client) = (Roll::default(), Client::new(35.0));
        let mut all = [animal(1, 5.0), animal(2, 1000.0)];
        for tick in 0..10 {
            all.iter_mut().for_each(idle);
            if tick == 5 {
                client.at = Point::from(Vec3::X * 1000.0);
            }
            roll.update(&all, tick + 1);
            client.is_told(&roll);
            client.has_all(&all);
            assert_eq!(client.rows.len(), 1);
        }
    }

    #[test]
    fn one_that_was_idle_is_seen_to_turn_on_the_spot() {
        let (mut roll, mut client) = (Roll::default(), Client::new(1000.0));
        let mut all = [animal(1, 5.0)];
        let mut ticks = 0;
        let mut goes_on = |all: &mut [Animal], passed: u32| {
            ticks += passed;
            roll.update(all, ticks);
            client.is_told(&roll);
            client.has_all(all);
        };
        for _ in 0..5 {
            idle(&mut all[0]);
            goes_on(&mut all, 1);
        }
        // It doesn't start over with what it skipped, as it's about to catch up with that.
        all[0].yaw += 0.5;
        goes_on(&mut all, 1);
        // The same while time goes by faster, and it's idle again after that.
        all[0].yaw += 0.5;
        all[0].skipped = 0;
        (0..3).for_each(|_| idle(&mut all[0]));
        goes_on(&mut all, 9);
    }

    #[test]
    fn who_missed_ticks_is_told_only_how_animals_differ() {
        let (mut roll, mut all) = (Roll::default(), [animal(1, 5.0)]);
        // One of them never said that it's busy, so all is told anew.
        let (mut late, mut anew) = (Client::new(1000.0), Client::new(1000.0));
        for tick in 0..8 {
            walk(&mut all[0], 0.05 * tick as f32);
            roll.update(&all, tick + 1);
            if tick % 4 == 3 || tick == 0 {
                late.is_told(&roll);
                anew.is_told(&roll);
                late.has_all(&all);
            } else {
                late.told.miss(&roll);
            }
        }
        assert!(late.bytes < anew.bytes, "{} and {} bytes", late.bytes, anew.bytes);
    }
}
