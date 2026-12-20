//! How warm the soil in loaded chunks was over the last year, so that what grows there can catch up at any time. Before a
//! chunk was loaded, that follows from the weather then.

use crate::chunk::ChunkPos;
use crate::climate::YEAR;
use crate::plants::{Growth, Needs};
use crate::snow::Past;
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

    /// When something that began to grow at some time was full-grown, if it's by now. Frost doesn't matter.
    pub fn done(&self, from: f64, needs: &Needs, sky: Option<f32>) -> Option<f64> {
        let mut left = needs.days * DAY as f32;
        let first = self.spans.partition_point(|span| span.ended <= from);
        self.spans.range(first..).find_map(|span| {
            let seconds = span.seconds.min((span.ended - from) as f32);
            let speed = needs.speed(span.soil, sky, 1.0);
            let more = speed * seconds;
            if more < left || speed <= 0.0 {
                left -= more;
                return None;
            }
            Some(span.ended - f64::from(seconds - left / speed))
        })
    }

    /// What becomes of a plant that was this far along at some time.
    pub fn grow(&self, mut growth: Growth, from: f64, needs: &Needs, sky: Option<f32>, fit: f32) -> Growth {
        let first = self.spans.partition_point(|span| span.ended <= from);
        for span in self.spans.range(first..) {
            let seconds = span.seconds.min((span.ended - from) as f32);
            growth.pass(needs, span.soil, sky, fit, seconds);
        }
        growth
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
            let past = past.get_or_insert_with(|| Past::new(self.seed(), self.time));
            let soils = past.ground(self.ground_height(pos), false).soils(self.time);
            self.soils.insert(pos, soils);
        }
    }

    /// Have there be a hard frost just now for what grows on loaded land, and nothing else.
    #[cfg(test)]
    pub(crate) fn let_freeze(&mut self) {
        let span = Span { ended: self.time, seconds: 2.0 * crate::plants::FREEZES, soil: -30.0 };
        self.soils.values_mut().for_each(|soils| soils.spans.push_back(span));
    }

    /// Have so many warm days pass for what grows on loaded land, and nothing else. For tests and screenshots.
    pub fn let_grow(&mut self, days: f32) {
        let seconds = f64::from(days) * DAY;
        for soils in self.soils.values_mut() {
            soils.spans.iter_mut().for_each(|span| span.ended -= seconds);
            soils.spans.push_back(Span { ended: self.time, seconds: seconds as f32, soil: 10.0 });
            soils.began -= seconds;
        }
        let chunks: Vec<_> = self.cut_grass.keys().copied().collect();
        for pos in chunks {
            self.cut_grass.or_default(pos).values_mut().for_each(|cut| cut.at -= seconds);
        }
        self.forage.bitten.values_mut().for_each(|b| b.1 -= seconds);
        self.grown.values_mut().for_each(|last| *last = f64::NEG_INFINITY);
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
    use crate::plants::{BERRIES, REEDS};

    #[test]
    fn plants_grow_only_since_they_began() {
        let mut soils = Soils::default();
        (0..=100).for_each(|i| soils.pass(f64::from(i) * 30.0, 10.0));
        let grown = |from: f64| soils.grow(Growth::default(), from, &REEDS, Some(1.0), 1.0).grown;
        let seconds = REEDS.days * DAY as f32;
        assert!((grown(0.0) * seconds - 3000.0).abs() < 1.0, "{}", grown(0.0) * seconds);
        assert!((grown(2000.0) * seconds - 1000.0).abs() < 1.0, "{}", grown(2000.0) * seconds);
        assert_eq!(grown(3000.0), 0.0);
        let short = Needs { days: 500.0 / DAY as f32, ..REEDS };
        let done = |from: f64| soils.done(from, &short, Some(1.0));
        assert!(done(1010.0).is_some_and(|t| (t - 1510.0).abs() < 1.0), "{:?}", done(1010.0));
        assert_eq!(done(2600.0), None);
        assert!(soils.spans.len() <= 51, "{}", soils.spans.len());
    }

    #[test]
    fn what_froze_while_away_starts_over() {
        let soil: Vec<f32> = [-20.0, 5.0].into_iter().flat_map(|t| [t; 24]).collect();
        let soils = Soils::from_past(soil.into_iter(), 60.0, 48.0 * 60.0);
        let ripe = Growth { grown: 1.0, chill: 0.0 };
        let berries = soils.grow(ripe, 0.0, &BERRIES, Some(1.0), 1.0).grown;
        assert!((berries - 0.5).abs() < 0.01, "a day and a half of three: {berries}");
        assert_eq!(soils.grow(ripe, 0.0, &REEDS, Some(1.0), 1.0).grown, 1.0);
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
