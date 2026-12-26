//! When a server opens, if it has such a time: whoever joins before that waits at its `Door` until then.

use crate::character::checked_name;
use crate::players::PlayerId;
use serde::{Deserialize, Serialize};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime};

/// The most names that someone who waits is told.
const NAMED: usize = 2;

/// Whoever waits hears this often how long it still is, and it notices as often if they've gone.
const TELLS: Duration = Duration::from_secs(1);

/// When a server opens, as its settings say it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Opening {
    text: String,
    pub at: SystemTime,
}

impl From<Opening> for String {
    fn from(opening: Opening) -> Self {
        opening.text
    }
}

impl TryFrom<String> for Opening {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        Self::parse(&text)
            .ok_or_else(|| format!("{text} isn't a time like 2026-12-31T18:00:00Z, or 2026-12-31T19:00:00+01:00"))
    }
}

impl Opening {
    /// From a time like `2026-12-31T18:00:00Z` or `2026-12-31T19:00+01:00`. It has to say how far from UTC it is, or it would be
    /// another time on the website than on the server. Browsers understand the same.
    pub fn parse(text: &str) -> Option<Self> {
        let (date, time) = text.split_once('T')?;
        let [year, month, day] = numbers(date, '-', [4, 2, 2])?;
        let (time, from_utc) = match time.strip_suffix('Z') {
            Some(time) => (time, 0),
            None => {
                let (time, sign, by) = match time.split_once('+') {
                    Some((time, by)) => (time, 1, by),
                    None => time.split_once('-').map(|(time, by)| (time, -1, by))?,
                };
                let [hours, minutes] = numbers(by, ':', [2, 2])?;
                (time, (hours < 24 && minutes < 60).then_some(sign * (hours * 60 + minutes) * 60)?)
            }
        };
        let [hour, minute, second] = match numbers(time, ':', [2, 2]) {
            Some([hour, minute]) => [hour, minute, 0],
            None => numbers(time, ':', [2, 2, 2])?,
        };
        let is_time = (1970..).contains(&year)
            && (1..=12).contains(&month)
            && (1..=days_in(year, month)).contains(&day)
            && hour < 24
            && minute < 60
            && second < 60;
        let seconds = is_time.then(|| {
            let years: i64 = (1970..year).map(|year| if is_leap(year) { 366 } else { 365 }).sum();
            let months: i64 = (1..month).map(|month| days_in(year, month)).sum();
            (((years + months + day - 1) * 24 + hour) * 60 + minute) * 60 + second - from_utc
        })?;
        let at = SystemTime::UNIX_EPOCH + Duration::from_secs(seconds.try_into().ok()?);
        Some(Self { text: text.into(), at })
    }
}

/// How long it still is until this. None once it's open.
pub fn left(at: SystemTime, now: SystemTime) -> Option<Duration> {
    at.duration_since(now).ok().filter(|left| !left.is_zero())
}

/// Who else waits for a server to open.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Crowd {
    /// What some of them are called.
    pub names: Vec<String>,
    /// How many there are besides those.
    pub more: usize,
}

impl Crowd {
    /// Who's there, in a line. None if nobody is.
    pub fn told(&self) -> Option<String> {
        let more = match (self.names.is_empty(), self.more) {
            (_, 0) => None,
            (true, 1) => Some("1 other".into()),
            (false, 1) => Some("1 more".into()),
            (true, more) => Some(format!("{more} others")),
            (false, more) => Some(format!("{more} more")),
        };
        let mut all: Vec<_> = self.names.iter().cloned().chain(more).collect();
        let is_one = self.names.len() + self.more == 1;
        let last = all.pop()?;
        let who = if all.is_empty() { last } else { format!("{} and {last}", all.join(", ")) };
        Some(format!("{who} {} here", if is_one { "is" } else { "are" }))
    }
}

/// Those who wait, in the order they came, and what they're called. Someone may be there twice, from two games.
#[derive(Default)]
pub(crate) struct Lobby(Mutex<Vec<(u64, PlayerId, String)>>);

/// Someone's place there, until it's dropped.
pub(crate) struct Place<'a> {
    lobby: &'a Lobby,
    ticket: u64,
    player: PlayerId,
}

impl Lobby {
    pub fn enter(&self, player: PlayerId, name: &str) -> Place<'_> {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let ticket = all.last().map_or(0, |last| last.0 + 1);
        all.push((ticket, player, checked_name(name)));
        Place { lobby: self, ticket, player }
    }
}

impl Place<'_> {
    /// Everyone else.
    pub fn crowd(&self) -> Crowd {
        let all = self.lobby.0.lock().unwrap_or_else(PoisonError::into_inner);
        let mut others: Vec<&(u64, PlayerId, String)> = Vec::new();
        for one in all.iter().filter(|one| one.1 != self.player) {
            if others.iter().all(|other| other.1 != one.1) {
                others.push(one);
            }
        }
        let names: Vec<_> = others.iter().filter(|o| !o.2.is_empty()).take(NAMED).map(|o| o.2.clone()).collect();
        Crowd { more: others.len() - names.len(), names }
    }
}

impl Drop for Place<'_> {
    fn drop(&mut self) {
        let mut all = self.lobby.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.retain(|one| one.0 != self.ticket);
    }
}

/// How long it still is, as it's shown. It's only 00:00 once it's open.
pub fn countdown(left: Duration) -> String {
    let seconds = left.as_secs() + u64::from(left.subsec_nanos() > 0);
    let [days, hours, minutes] = [86_400, 3600, 60].map(|unit| seconds / unit);
    let (hours, minutes, seconds) = (hours % 24, minutes % 60, seconds % 60);
    match (days, hours) {
        (0, 0) => format!("{minutes:02}:{seconds:02}"),
        (0, _) => format!("{hours}:{minutes:02}:{seconds:02}"),
        (1, _) => format!("1 day {hours}:{minutes:02}:{seconds:02}"),
        _ => format!("{days} days {hours}:{minutes:02}:{seconds:02}"),
    }
}

/// How long to wait until whoever's early hears again how long it still is, or is let in.
pub(crate) fn pause(left: Duration) -> Duration {
    left.min(TELLS)
}

fn is_leap(year: i64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

fn days_in(year: i64, month: i64) -> i64 {
    match month {
        2 if is_leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Numbers with this between them, and of so many digits each.
fn numbers<const N: usize>(text: &str, between: char, digits: [usize; N]) -> Option<[i64; N]> {
    let parts: Vec<_> = text.split(between).collect();
    let fits = |(part, digits): (&&str, usize)| part.len() == digits && part.bytes().all(|b| b.is_ascii_digit());
    if parts.len() != N || !parts.iter().zip(digits).all(fits) {
        return None;
    }
    let numbers: Option<Vec<_>> = parts.iter().map(|part| part.parse().ok()).collect();
    numbers?.try_into().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_understood_if_they_say_how_far_from_utc_they_are() {
        let at = |text: &str| {
            Opening::parse(text).map(|opening| opening.at.duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs())
        };
        assert_eq!(at("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(at("2024-02-29T12:30:15Z"), Some(1_709_209_815));
        assert_eq!(at("2026-12-31T18:00:00Z"), Some(1_798_740_000));
        for same in
            ["2026-12-31T18:00Z", "2026-12-31T19:00+01:00", "2027-01-01T00:00:00+06:00", "2026-12-31T12:30-05:30"]
        {
            assert_eq!(at(same), Some(1_798_740_000), "{same}");
        }
        for wrong in [
            "",
            "tomorrow",
            "2026-12-31",
            "2026-12-31T18:00:00",
            "2026-12-31 18:00Z",
            "2026-02-29T18:00Z",
            "2026-13-01T18:00Z",
            "2026-12-31T24:00Z",
            "2026-12-31T18Z",
            "2026-12-31T18:00+1",
            "1969-12-31T18:00Z",
            "2026-1é-31T18:00Z",
        ] {
            assert_eq!(at(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn it_opens_at_its_time_and_stays_open() {
        let at = |text: &str| Opening::parse(text).unwrap().at;
        let left = |now: &str| left(at("2026-12-31T18:00Z"), at(now));
        assert_eq!(left("2026-12-31T17:59:58Z"), Some(Duration::from_secs(2)));
        assert_eq!([left("2026-12-31T18:00Z"), left("2027-01-01T18:00Z")], [None; 2]);
    }

    #[test]
    fn the_countdown_says_only_what_it_takes() {
        let shown = |ms| countdown(Duration::from_millis(ms));
        assert_eq!([0, 1, 59_001, 3_599_000].map(shown), ["00:00", "00:01", "01:00", "59:59"]);
        assert_eq!([3_600_000, 86_400_000, 180_305_000].map(shown), ["1:00:00", "1 day 0:00:00", "2 days 2:05:05"]);
    }

    #[test]
    fn those_who_wait_are_told_who_else_does() {
        let lobby = Lobby::default();
        let told = |place: &Place| place.crowd().told();
        let me = lobby.enter(PlayerId(1), "Me");
        // In a second game, too.
        let _also_me = lobby.enter(PlayerId(1), "Me");
        assert_eq!(told(&me), None);
        let unnamed = lobby.enter(PlayerId(2), " ");
        assert_eq!(told(&me).unwrap(), "1 other is here");
        let zoe = lobby.enter(PlayerId(3), "Zoë\n");
        assert_eq!(told(&me).unwrap(), "Zoë and 1 more are here");
        assert_eq!(told(&zoe).unwrap(), "Me and 1 more are here");
        drop(unnamed);
        assert_eq!(told(&me).unwrap(), "Zoë is here");
        let _max = lobby.enter(PlayerId(4), "Max");
        assert_eq!(told(&me).unwrap(), "Zoë and Max are here");
        let _three = [5, 6, 7].map(|n| lobby.enter(PlayerId(n), "Ada"));
        assert_eq!(told(&me).unwrap(), "Zoë, Max and 3 more are here");
    }

    #[test]
    fn whoever_waits_hears_of_it_every_second_and_right_when_it_opens() {
        let ms = Duration::from_millis;
        assert_eq!((pause(ms(5000)), pause(ms(300))), (ms(1000), ms(300)));
    }
}
