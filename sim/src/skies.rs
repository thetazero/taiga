//! The weather of a world. Only the server simulates it: it keeps the air of the past year and a little ahead, for the whole
//! world, and clients are told of what's around them. So something can change the weather, and then everyone sees it, and it
//! does all that weather does.
//!
//! - It's kept by the step, see `air.rs` in `taiga-climate`: a new one takes the place of the oldest, so it always takes as
//!   much memory. Nothing looks back farther than that.
//! - The step after the next is worked out in the background, as a tick has better things to do. It never waits for that: if
//!   it isn't done in time, the tick does it.
//! - It's saved, so it goes on as it was.

use crate::air::{self, Frame, Near, Now, STEPS_A_YEAR, State, start_of, step_at};
use crate::background;
use crate::climate::{Forced, Weather};
use crate::ranks::Sorts;
use crate::snow::Past;
use crate::torus::closest;
use crate::{DAY, Point, Sim, World};
use glam::{IVec2, Vec2, Vec3};
use std::collections::{BTreeSet, VecDeque};
use std::sync::Arc;
use std::thread::JoinHandle;

/// Where a world has its weather from.
pub(crate) enum Skies {
    /// How it'd be if nothing ever changed it, by the seed. For what isn't played in: tools and tests.
    Usual(u32),
    /// The server's.
    Kept(Box<Kept>),
    /// What a client was told, by the step, the oldest first.
    Told(Vec<(i64, Arc<Frame>)>),
}

pub(crate) struct Kept {
    seed: u32,
    /// The step that the first is of. They're of a year up to now, and of the next step.
    first: i64,
    frames: VecDeque<Arc<Frame>>,
    /// What the last two of those carry along.
    states: [Arc<State>; 2],
    /// The one after them, once it's worked out.
    next: Option<JoinHandle<State>>,
    conjured: Vec<Conjured>,
    /// Steps whose air isn't saved as it is now.
    unsaved: BTreeSet<i64>,
}

/// Weather that someone conjured. While it's kept up, the air there is like that. It goes with the wind, and once it's let go,
/// it fades like any other.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Conjured {
    /// One of `Forced::NAMES`.
    pub name: &'static str,
    pub at: Vec3,
    pub since: f64,
    /// How many of the `EASES` it's been bent by.
    pub eased: u32,
}

/// How many steps are known: those of a year, the one it is, and the next.
pub(crate) const KEPT: usize = STEPS_A_YEAR + 2;
/// For how long it's kept up, in seconds.
const KEPT_UP: f64 = DAY / 2.0;
/// It gets there in this many parts, a second apart, rather than at once.
const EASES: u32 = 8;

impl Conjured {
    fn is_over(&self, time: f64) -> bool {
        !(self.since..self.since + KEPT_UP).contains(&time)
    }

    /// Bend some air at a time toward it, all of the way or a share of it.
    fn bend(&self, state: &mut State, time: f64, share: f32) {
        let forced = Forced::named(self.name).expect("it's one of them");
        let at = Vec2::new(self.at.x, self.at.z);
        state.bend(at, |is| forced.of_air(is, time, at), share);
    }
}

/// What comes of the air at the start of a step by the start of the next, with what's kept up there.
fn next(state: &State, seed: u32, step: i64, conjured: &[Conjured]) -> State {
    let (mut state, then) = (state.next(seed, step), start_of(step + 1));
    conjured.iter().filter(|c| !c.is_over(then)).for_each(|c| c.bend(&mut state, then, 1.0));
    state
}

fn begin(state: &Arc<State>, seed: u32, step: i64, conjured: &[Conjured]) -> JoinHandle<State> {
    let (state, conjured) = (state.clone(), conjured.to_vec());
    background::spawn("weather", move || next(&state, seed, step, &conjured))
}

impl Kept {
    pub fn new(seed: u32, time: f64) -> Self {
        let step = step_at(time);
        let (frames, states) = air::past_year(seed, step);
        let first = step - STEPS_A_YEAR as i64;
        Self::with(seed, first, frames.into(), states, Vec::new(), (first..=step + 1).collect())
    }

    fn with(
        seed: u32,
        first: i64,
        frames: VecDeque<Arc<Frame>>,
        states: [State; 2],
        conjured: Vec<Conjured>,
        unsaved: BTreeSet<i64>,
    ) -> Self {
        let states = states.map(Arc::new);
        let next = Some(begin(&states[1], seed, first + frames.len() as i64 - 1, &conjured));
        Self { seed, first, frames, states, next, conjured, unsaved }
    }

    /// As it was saved, if it's all there for that time.
    pub fn saved(
        seed: u32,
        time: f64,
        mut frames: Vec<(i64, Frame)>,
        states: [State; 2],
        conjured: Vec<Conjured>,
    ) -> Option<Self> {
        frames.sort_by_rank(|(step, _)| *step);
        let first = step_at(time) - STEPS_A_YEAR as i64;
        let is_all = frames.iter().map(|(step, _)| *step).eq(first..=step_at(time) + 1);
        let frames = frames.into_iter().map(|(_, frame)| Arc::new(frame)).collect();
        is_all.then(|| Self::with(seed, first, frames, states, conjured, BTreeSet::new()))
    }

    /// The last step that's known.
    fn last(&self) -> i64 {
        self.first + self.frames.len() as i64 - 1
    }

    fn frame(&self, step: i64) -> Option<&Arc<Frame>> {
        self.frames.get(usize::try_from(step - self.first).ok()?)
    }

    /// Have it be known up to a time, and a bit ahead.
    pub fn keep_up(&mut self, time: f64) {
        let step = step_at(time);
        // Someone set the time to one that it's not known for.
        if step < self.last() - 1 || step > self.last() + STEPS_A_YEAR as i64 {
            *self = Self::new(self.seed, time);
            return;
        }
        while self.last() <= step {
            self.go_on();
        }
        self.ease(time);
        self.conjured.retain(|c| !c.is_over(time));
    }

    fn go_on(&mut self) {
        let step = self.last() + 1;
        let next = match self.next.take().filter(JoinHandle::is_finished) {
            Some(done) => done.join().expect("it can be worked out"),
            // That thread gives way to all others, so on a busy computer it could take long. This doesn't.
            None => next(&self.states[1], self.seed, step - 1, &self.conjured),
        };
        self.states.swap(0, 1);
        self.states[1] = Arc::new(next);
        self.next = Some(begin(&self.states[1], self.seed, step, &self.conjured));
        self.frames.pop_front();
        self.first += 1;
        self.frames.push_back(Arc::new(self.states[1].frame()));
        self.unsaved.insert(step);
    }

    /// Have what was just conjured come on.
    fn ease(&mut self, time: f64) {
        let step = self.last() - 1;
        let mut any = false;
        for conjured in &mut self.conjured {
            let due = ((time - conjured.since) as u32 + 1).min(EASES);
            while conjured.eased < due {
                let share = 1.0 / (EASES - conjured.eased) as f32;
                for (i, state) in (0..).zip(&mut self.states) {
                    conjured.bend(Arc::make_mut(state), start_of(step + i), share);
                }
                conjured.eased += 1;
                any = true;
            }
        }
        if any {
            // What was worked out ahead isn't what comes of this.
            self.next = Some(begin(&self.states[1], self.seed, step + 1, &self.conjured));
            for (i, state) in (0..).zip(&self.states) {
                let at = (step + i - self.first) as usize;
                self.frames[at] = Arc::new(state.frame());
                self.unsaved.insert(step + i);
            }
        }
    }

    /// Have there be such weather around a place from now on, in place of any that was conjured nearby.
    pub fn conjure(&mut self, name: &'static str, at: Point, time: f64) {
        let at = at.raw();
        let far = |c: &Conjured| {
            let off = Vec2::new(closest(c.at.x, at.x) - at.x, closest(c.at.z, at.z) - at.z);
            off.length() > 2.0 * air::BENDS
        };
        self.conjured.retain(far);
        self.conjured.push(Conjured { name, at, since: time, eased: 0 });
        self.keep_up(time);
    }

    pub fn conjured(&self) -> &[Conjured] {
        &self.conjured
    }

    /// What its last two steps carry along.
    pub fn states(&self) -> &[Arc<State>; 2] {
        &self.states
    }

    /// The steps that aren't saved yet, or all of them. They count as saved from now on.
    pub fn take_unsaved(&mut self, everything: bool) -> Vec<(i64, Arc<Frame>)> {
        let unsaved = std::mem::take(&mut self.unsaved);
        let all = (self.first..).zip(&self.frames);
        all.filter(|(step, _)| everything || unsaved.contains(step)).map(|(step, f)| (step, f.clone())).collect()
    }

    pub fn frames(&self) -> impl Iterator<Item = (i64, &Arc<Frame>)> {
        (self.first..).zip(&self.frames)
    }
}

impl Skies {
    /// The air at the start of the step that a time is in, and of the next.
    fn frames(&self, time: f64) -> [Arc<Frame>; 2] {
        let step = step_at(time);
        match self {
            Self::Usual(seed) => air::usual(*seed, time),
            Self::Kept(kept) => match [0, 1].map(|i| kept.frame(step + i)) {
                [Some(from), Some(to)] => [from.clone(), to.clone()],
                // Only until the next tick, after the time was set to another.
                _ => air::usual(kept.seed, time),
            },
            Self::Told(told) => [0, 1].map(|i| {
                let known = told.iter().rfind(|(of, _)| *of <= step + i).or(told.first());
                known.map_or_else(|| Arc::new(Frame::blank()), |(_, frame)| frame.clone())
            }),
        }
    }

    /// The weather of the whole world at a time.
    pub fn weather(&self, time: f64) -> Weather {
        Weather::of(Now::new(self.frames(time), time), time)
    }

    /// Keep it from now on, if it isn't yet: then it can change, and is saved.
    pub fn keep(&mut self, time: f64) -> &mut Kept {
        if let Self::Usual(seed) = *self {
            *self = Self::Kept(Box::new(Kept::new(seed, time)));
        }
        match self {
            Self::Kept(kept) => kept,
            _ => unreachable!("a client keeps no weather"),
        }
    }

    pub fn kept(&self) -> Option<&Kept> {
        if let Self::Kept(kept) = self { Some(kept) } else { None }
    }

    pub fn kept_mut(&mut self) -> Option<&mut Kept> {
        if let Self::Kept(kept) = self { Some(kept) } else { None }
    }

    /// Learn what a server told, and forget what's from before a time.
    pub fn learn(&mut self, news: Vec<Near>, time: f64) {
        let Self::Told(told) = self else { return };
        for near in news {
            let i = told.iter().position(|(step, _)| *step == near.step).unwrap_or_else(|| {
                told.push((near.step, Arc::new(Frame::blank())));
                told.len() - 1
            });
            Arc::make_mut(&mut told[i].1).learn(&near);
        }
        told.sort_by_rank(|(step, _)| *step);
        told.retain(|(step, _)| (step_at(time)..=step_at(time) + 1).contains(step));
    }
}

/// What a client was told of the air: of which steps, and around where.
#[derive(Default)]
pub(crate) struct SkiesTold(Vec<(i64, IVec2, Arc<Frame>)>);

impl SkiesTold {
    /// What's around the player now and next, where that's new.
    pub fn news(&mut self, skies: &Skies, time: f64, at: Point) -> Vec<Near> {
        let (step, at) = (step_at(time), at.raw());
        let corner = Near::around(at.x, at.z);
        let now = (step..).zip(skies.frames(time)).map(|(step, frame)| (step, corner, frame));
        let now: Vec<_> = now.collect();
        let is_known = |(step, corner, frame): &(i64, IVec2, Arc<Frame>)| {
            self.0.iter().any(|told| (told.0, told.1) == (*step, *corner) && Arc::ptr_eq(&told.2, frame))
        };
        let news = now.iter().filter(|new| !is_known(new)).map(|(step, corner, frame)| frame.near(*step, *corner));
        let news = news.collect();
        self.0 = now;
        news
    }
}

impl World {
    /// The weather at a time that's not over a year ago.
    pub(crate) fn weather_at(&self, time: f64) -> Weather {
        self.skies.weather(time)
    }

    /// The weather since some time, or of all of the past that matters.
    pub(crate) fn past_since(&self, from: f64) -> Past {
        Past::since(&self.skies, from, self.time)
    }

    pub(crate) fn past(&self) -> Past {
        Past::of(&self.skies, self.time)
    }

    /// The weather goes on, and so do the snow and ice all over the world.
    pub(crate) fn keep_up_weather(&mut self) {
        if let Some(kept) = self.skies.kept_mut() {
            kept.keep_up(self.time);
        }
        if let Some(covering) = &mut self.covering {
            covering.keep_up(&self.skies, self.time, &mut self.cover);
        }
    }
}

impl Sim {
    /// Do what a world needs that's played in: from now on, its weather is kept, and how much snow and ice there is all over
    /// it. That's saved with it. Without this, the weather is as if nothing ever changed it.
    pub fn keep_weather(&mut self) {
        self.world.time = self.time;
        self.around.world.skies.keep(self.around.time);
        self.world.covering.get_or_insert_default();
        self.world.keep_up_weather();
    }

    /// Wait until it's known how much snow and ice there is all over the world by now.
    pub fn finish_cover(&mut self) {
        let (time, world) = (self.time, &mut self.world);
        if let Some(covering) = &mut world.covering {
            covering.catch_up(&world.skies, time, &mut world.cover);
        }
    }

    /// Have there be weather of this kind around the player, if there's such a kind, see `Forced::NAMES`.
    pub fn conjure(&mut self, name: &str) {
        if let Some(name) = Forced::NAMES.into_iter().find(|known| *known == name) {
            self.around.world.skies.keep(self.around.time).conjure(name, self.entities.me.player.pos, self.around.time);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::climate::{AUTUMN, WINTER, YEAR};
    use crate::{Action, Input, Rules};

    fn kept(time: f64) -> Skies {
        Skies::Kept(Box::new(Kept::new(3, time)))
    }

    fn at(skies: &Skies, time: f64, p: Vec3) -> crate::climate::Local {
        skies.weather(time).at(p)
    }

    #[test]
    fn it_goes_on_for_years_without_taking_more_memory() {
        let start = YEAR - DAY;
        let mut skies = kept(start);
        let count = skies.kept().unwrap().frames.len();
        for day in 0..30 {
            let time = start + f64::from(day) * DAY;
            skies.keep(time).keep_up(time);
            // It's as it'd be in a world of that age, also a year ago, and past New Year.
            for then in [time, time + 70.0, time - YEAR] {
                for p in [Vec3::ZERO, Vec3::new(9000.0, 0.0, 5000.0)] {
                    let (is, usual) = (at(&skies, then, p), Weather::new(3, then).at(p));
                    assert!((is.temperature - usual.temperature).abs() < 0.2, "{is:?} {usual:?}");
                    assert!((is.clouds - usual.clouds).abs() < 0.05 && (is.wind - usual.wind).abs() < 0.05);
                }
            }
        }
        let kept = skies.kept().unwrap();
        assert!(kept.frames.len() == count && count == KEPT);
    }

    /// Whatever it was like, each kind of weather is there within seconds, and stays for a while.
    #[test]
    fn weather_can_be_conjured() {
        let first = AUTUMN + 0.4 * DAY + 77.0;
        let (mut skies, p) = (kept(first), Vec3::new(40.0, 70.0, 300.0));
        let mut bad = Vec::new();
        for (i, name) in Forced::NAMES.into_iter().enumerate() {
            let start = first + i as f64 * 1.1 * DAY;
            skies.keep(start).keep_up(start);
            skies.keep(start).conjure(name, p.into(), start);
            for after in [10.0, 50.0, 170.0, 200.0, 295.0, 380.0, 410.0] {
                skies.keep(start).keep_up(start + after);
                let is = at(&skies, start + after, p);
                let right = match name {
                    "clear" => is.clouds < 0.1,
                    "cloudy" => (0.2..0.8).contains(&is.clouds) && is.precipitation == 0.0,
                    "overcast" => is.clouds > 0.8 && is.precipitation < 0.1,
                    "drizzle" => (0.05..0.6).contains(&is.rain) && is.snowfall == 0.0,
                    "rain" => is.rain > 0.6 && is.snowfall == 0.0,
                    "light snow" => (0.05..0.6).contains(&is.snowfall) && is.rain == 0.0,
                    "snow" => is.snowfall > 0.4 && is.rain == 0.0 && is.storm < 0.2,
                    "storm" => is.storm > 0.6 && is.snowfall > 0.6,
                    _ => is.severity > 0.5,
                };
                if !right {
                    bad.push(format!("{name} after {after}: {is:?}"));
                }
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }

    /// Whoever flies gets the same weather as whoever stands under them.
    #[test]
    fn it_does_not_matter_how_high_it_is_conjured_from() {
        for (name, start) in [("rain", WINTER + 2.5 * DAY), ("snow", 1.5 * DAY)] {
            let low = Vec3::new(40.0, 70.0, 300.0);
            let mut skies = kept(start);
            let [ground, flying] = [low, low.with_y(400.0)].map(|from| {
                skies.keep(start).conjure(name, from.into(), start);
                skies.keep(start).keep_up(start + 20.0);
                at(&skies, start + 20.0, low)
            });
            assert!((ground.temperature - flying.temperature).abs() < 0.5, "{name}: {ground:?} {flying:?}");
            assert!(if name == "rain" { flying.rain > 0.6 } else { flying.snowfall > 0.4 }, "{name}: {flying:?}");
        }
    }

    #[test]
    fn conjured_weather_comes_on_and_fades_and_is_remembered() {
        let start = 2.0 * DAY;
        let (mut skies, usual, p) = (kept(start), kept(start), Vec3::new(-20.0, 64.0, -90.0));
        let far = Vec3::new(8000.0, 64.0, 8000.0);
        skies.keep(start).conjure("blizzard", p.into(), start);
        // Not at once.
        let first = (at(&skies, start, p).temperature - at(&usual, start, p).temperature).abs();
        assert!((0.1..10.0).contains(&first), "{first}");
        for step in 0..60 {
            let time = start + f64::from(step) * 80.0;
            skies.keep(time).keep_up(time);
        }
        let end = start + 59.0 * 80.0;
        assert!(at(&skies, start + 200.0, p).severity > 0.5, "it's known what it was like");
        assert!((at(&skies, end, p).temperature - Weather::new(3, end).at(p).temperature).abs() < 3.0);
        let off = at(&skies, start + 200.0, far).temperature - at(&usual, start + 60.0, far).temperature;
        assert!(off.abs() < 6.0, "{off}");
        assert!(skies.kept().unwrap().conjured.is_empty());
    }

    #[test]
    fn it_can_be_saved_at_any_time() {
        let start = 5.0 * DAY + 30.0;
        let mut kept = Kept::new(4, start);
        assert_eq!(kept.take_unsaved(false).len(), KEPT);
        assert!(kept.take_unsaved(false).is_empty());
        kept.conjure("rain", Point::from(Vec3::ZERO), start);
        kept.keep_up(start + 3.0);
        // What it was changed to.
        assert_eq!(kept.take_unsaved(false).len(), 2);
        let load = |kept: &Kept, time: f64| {
            let frames = kept.frames().map(|(step, frame)| (step, (**frame).clone())).collect();
            Kept::saved(4, time, frames, kept.states.clone().map(|s| (*s).clone()), kept.conjured.clone())
        };
        let mut loaded = load(&kept, start + 3.0).unwrap();
        // It goes on the same.
        for all in [&mut kept, &mut loaded] {
            all.keep_up(start + 9.0);
            all.keep_up(start + 2.0 * DAY);
        }
        assert!(kept.frames == loaded.frames && kept.states == loaded.states);
        assert_eq!(loaded.take_unsaved(false).len(), 26);
        assert!(load(&kept, start + 3.0 * DAY).is_none(), "that's of another time");
    }

    #[test]
    fn only_with_cheats() {
        let mut sim = Sim::new(1, 1);
        let conjure = Action::Conjure("rain".into());
        sim.act(&conjure);
        assert!(sim.world.skies.kept().is_none());
        sim.rules = Rules { cheats: true, ..sim.rules };
        sim.act(&Action::Conjure("frogs".into()));
        sim.act(&conjure);
        assert_eq!(sim.world.skies.kept().unwrap().conjured.len(), 1);
        // Again, nearby, it's in place of that.
        sim.act(&conjure);
        assert_eq!(sim.world.skies.kept().unwrap().conjured.len(), 1);
        sim.tick(&Input::default());
        assert!(sim.weather().at(sim.entities.me.player.pos).clouds >= 0.0);
    }
}
