//! When a server opens, if it has such a time: whoever joins before that waits at its `Door` until then.

use serde::{Deserialize, Serialize};
use std::time::{Duration, SystemTime};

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
    fn whoever_waits_hears_of_it_every_second_and_right_when_it_opens() {
        let ms = Duration::from_millis;
        assert_eq!((pause(ms(5000)), pause(ms(300))), (ms(1000), ms(300)));
    }
}
