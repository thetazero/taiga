//! How warm the soil in loaded chunks was over the last year, so that what grows there can catch up at any time. Before a
//! chunk was loaded, that follows from the weather then.

use crate::chunk::ChunkPos;
use crate::climate::YEAR;
use crate::plants::{FREEZES, Needs};
use crate::{DAY, World};
use std::collections::VecDeque;

/// Turns are added up until they're this long, in seconds.
const SPAN: f64 = 60.0;

/// Some time that passed.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Span {
    ended: f64,
    seconds: f32,
    /// How warm the soil was, on average.
    soil: f32,
}

#[derive(Clone, Default, Debug)]
pub(crate) struct Soils {
    /// Oldest first, without gaps.
    spans: VecDeque<Span>,
    /// When the world began, unless `World::let_grow` made it seem longer ago.
    pub began: f64,
}

impl Soils {
    /// All of these were as long, and the last one ended at `time`.
    pub fn from_past(soil: impl ExactSizeIterator<Item = f32>, step: f32, time: f64) -> Self {
        let count = soil.len();
        let ended = |i: usize| time - (count - 1 - i) as f64 * f64::from(step);
        let spans = soil.enumerate().map(|(i, soil)| Span { ended: ended(i), seconds: step, soil }).collect();
        Self { spans, began: 0.0 }
    }

    /// It was this warm since the last time.
    pub fn pass(&mut self, time: f64, soil: f32) {
        let Some(last) = self.spans.back_mut() else {
            return self.spans.push_back(Span { ended: time, seconds: 0.0, soil });
        };
        let seconds = (time - last.ended).max(0.0) as f32;
        if f64::from(last.seconds + seconds) <= SPAN {
            let all = last.seconds + seconds;
            last.soil += if all > 0.0 { (soil - last.soil) * seconds / all } else { 0.0 };
            (last.ended, last.seconds) = (time, all);
        } else {
            self.spans.push_back(Span { ended: time, seconds, soil });
        }
        while self.spans.front().is_some_and(|first| time - first.ended > YEAR) {
            self.spans.pop_front();
        }
    }

    /// Until when it's known.
    pub fn until(&self) -> Option<f64> {
        self.spans.back().map(|last| last.ended)
    }

    /// How warm it was for some seconds from some time on, of as warm as a plant needs, 0 to 1. What's longer ago than it's
    /// known was like the last year.
    pub fn warmth(&self, from: f64, seconds: f64, needs: &Needs) -> f32 {
        let Some(first) = self.spans.front() else { return 0.0 };
        let known = first.ended - f64::from(first.seconds);
        let from = from + ((known - from) / YEAR).ceil().max(0.0) * YEAR;
        let first = self.spans.partition_point(|span| span.ended <= from);
        let during = self.spans.range(first..).take_while(|span| span.ended - f64::from(span.seconds) < from + seconds);
        let (mut all, mut warm) = (0.0, 0.0);
        for span in during {
            all += span.seconds;
            warm += span.seconds * needs.warmth(span.soil);
        }
        if all > 0.0 { warm / all } else { 0.0 }
    }

    /// For how many days it was as warm as a plant needs between two times, counting less warm ones for less.
    pub fn warm(&self, from: f64, to: f64, needs: &Needs) -> f32 {
        let first = self.spans.partition_point(|span| span.ended <= from);
        let during = self.spans.range(first..).map(|span| {
            let began = (span.ended - f64::from(span.seconds)).max(from);
            (span.ended.min(to) - began).max(0.0) as f32 * needs.warmth(span.soil)
        });
        during.sum::<f32>() / DAY as f32
    }

    /// Whether there was a hard frost between two times: whether it had lasted long enough at any time then.
    pub fn froze(&self, from: f64, to: f64, needs: &Needs) -> bool {
        let first = self.spans.partition_point(|span| span.ended <= from - f64::from(FREEZES));
        let mut chill = 0.0;
        for span in self.spans.range(first..) {
            let began = span.ended - f64::from(span.seconds);
            if began >= to {
                return false;
            }
            if !needs.is_frost(span.soil) {
                chill = 0.0;
                continue;
            }
            let lasted = began + f64::from((FREEZES - chill).max(0.0));
            chill += span.seconds;
            if chill >= FREEZES && lasted.max(began) < to && span.ended > from {
                return true;
            }
        }
        false
    }
}

impl World {
    /// Bring how warm the soil in some loaded chunks was up to date, or find it out where it isn't known yet. The ground itself is only known
    /// later, as snow falls on what grows there.
    pub(crate) fn know_soils(&mut self, chunks: &[ChunkPos]) {
        for pos in chunks {
            if self.soils.contains_key(pos) {
                self.note_soil(*pos);
            }
        }
        let mut past = None;
        for &pos in chunks.iter().filter(|pos| !self.soils.contains_key(pos)).collect::<Vec<_>>() {
            let past = past.get_or_insert_with(|| self.past());
            let soils = past.ground(self.ground_height(pos), false).soils(self.time);
            self.soils.insert(pos, soils);
        }
    }

    /// Have there be a hard frost for what grows on loaded land, and nothing else.
    #[cfg(test)]
    pub(crate) fn let_freeze(&mut self) {
        self.let_pass(2.0 * f64::from(FREEZES), -30.0);
    }

    /// Have so many warm days pass for what grows on loaded land, and nothing else. For tests and screenshots.
    pub fn let_grow(&mut self, days: f32) {
        self.let_pass(f64::from(days) * DAY, 10.0);
    }

    fn let_pass(&mut self, seconds: f64, soil: f32) {
        for soils in self.soils.values_mut() {
            soils.spans.iter_mut().for_each(|span| span.ended -= seconds);
            soils.spans.push_back(Span { ended: self.time, seconds: seconds as f32, soil });
            soils.began -= seconds;
        }
        let since: Vec<_> = self.grown.iter().map(|(pos, last)| (*pos, last - seconds)).collect();
        since.into_iter().for_each(|(pos, last)| self.grow_wild(pos, last, self.time));
    }

    /// Note how warm the soil in a chunk is by now, on average, or as warm as it was if that isn't known yet.
    pub(crate) fn note_soil(&mut self, pos: ChunkPos) {
        let until = self.soils.get(&pos).and_then(|soils| soils.until());
        if until.is_some_and(|until| !(0.0..DAY).contains(&(self.time - until))) {
            // The time was changed, so it follows from the weather again: see `know_soils`.
            self.soils.remove(&pos);
            return;
        }
        let soil = self.grounds.get(&pos).and_then(|ground| ground.soil());
        let time = self.time;
        let soils = self.soils.entry(pos).or_default();
        if let Some(soil) = soil.or(soils.spans.back().map(|last| last.soil)) {
            soils.pass(time, soil);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made;
    use crate::plants::GRASS;

    #[test]
    fn soil_was_as_warm_as_the_weather_that_there_really_was() {
        let (mut world, pos, start) = (made::world(1, 1), ChunkPos::new(0, 0), 2.0 * DAY);
        world.time = start;
        world.prepare(0, 0);
        let p = world.ground_height(pos);
        world.skies.keep(start).conjure("storm", p.into(), start);
        world.time += 300.0;
        world.keep_up_weather();
        let soils = |world: &mut World| {
            world.soils.remove(&pos);
            world.know_soils(&[pos]);
            world.soils[&pos].spans.back().unwrap().soil
        };
        let real = soils(&mut world);
        world.skies = crate::skies::Skies::Usual(world.seed());
        let usual = soils(&mut world);
        assert!((real - usual).abs() > 0.05, "{real} {usual}");
    }

    #[test]
    fn it_is_known_how_long_it_was_warm_between_any_times() {
        let mut soils = Soils::default();
        (0..=100).for_each(|i| soils.pass(f64::from(i) * 30.0, if i > 50 { 10.0 } else { -4.0 }));
        let seconds = |from: f64, to: f64| soils.warm(from, to, &GRASS) * DAY as f32;
        assert!((seconds(1600.0, 2600.0) - 1000.0).abs() < 1.0, "{}", seconds(1600.0, 2600.0));
        assert!((seconds(0.0, 1400.0) - 700.0).abs() < 1.0, "half as warm as it needs: {}", seconds(0.0, 1400.0));
        assert_eq!(seconds(3000.0, 9000.0), 0.0);
        assert!(soils.spans.len() <= 51, "{}", soils.spans.len());
    }

    #[test]
    fn a_hard_frost_has_to_last_and_is_only_noted_once() {
        let soils = Soils::from_past([5.0, -20.0, 5.0, -20.0, -20.0, 5.0].into_iter(), 60.0, 360.0);
        let froze = |from: f64, to: f64| soils.froze(from, to, &GRASS);
        assert!(!froze(0.0, 180.0), "too short");
        assert!(froze(180.0, 300.0) && froze(0.0, 360.0));
        assert!(!froze(180.0, 250.0) && !froze(300.0, 360.0));
    }

    #[test]
    fn it_is_known_for_the_whole_year_once_a_chunk_is_loaded() {
        let mut world = made::world(1, 1);
        world.time = YEAR;
        world.prepare(0, 0);
        let soils = &world.soils[&ChunkPos::new(0, 0)];
        assert_eq!(soils.until(), Some(YEAR));
        assert!(soils.spans.front().is_some_and(|first| first.ended < 0.01 * YEAR));
    }
}
