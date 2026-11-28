//! A time as people say it: "12 min ago", "yesterday". The page has no script and the server
//! does not know the viewer's time zone, so the words are made from the distance between two
//! instants (the time shown and the time of the request, which the edge's clock gives), and the
//! exact time rides in the `<time>` element's `datetime` and `title` (decision 0260).

use std::fmt;

use jiff::Timestamp;
use jiff::tz::Offset;
use unspliced::{Halt, Render, Sink, html};

use crate::style::look;

/// How far a time is from now, in the unit people say it in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Elapsed {
    /// Under a minute.
    Moments,
    /// Whole minutes, 1 to 59.
    Minutes(i64),
    /// Whole hours, 1 to 23.
    Hours(i64),
    /// 24 to 47 hours.
    Yesterday,
    /// Whole days, 2 to 13.
    Days(i64),
    /// Fourteen days or more, or a time ahead of now: the date is said instead.
    Dated(Timestamp),
}

impl Elapsed {
    const MINUTE: i64 = 60;
    const HOUR: i64 = 60 * Self::MINUTE;
    const DAY: i64 = 24 * Self::HOUR;
    const TWO_DAYS: i64 = 2 * Self::DAY;
    /// Days after which the date is said.
    const RECENT: i64 = 14;

    /// How far `at` is before `now`.
    pub fn of(at: Timestamp, now: Timestamp) -> Self {
        let gone = now.as_second().saturating_sub(at.as_second());
        match gone {
            ..0 => Self::Dated(at),
            0..Self::MINUTE => Self::Moments,
            Self::MINUTE..Self::HOUR => Self::Minutes(gone / Self::MINUTE),
            Self::HOUR..Self::DAY => Self::Hours(gone / Self::HOUR),
            Self::DAY..Self::TWO_DAYS => Self::Yesterday,
            _ if gone / Self::DAY < Self::RECENT => Self::Days(gone / Self::DAY),
            _ => Self::Dated(at),
        }
    }
}

/// A date as people write it: `3 Dec`, with the year when it is not the current one.
#[derive(Clone, Copy, Debug)]
struct Day {
    at: Timestamp,
    now: Timestamp,
}

impl Day {
    const MONTHS: [&'static str; 12] =
        ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
}

impl fmt::Display for Day {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let date = Offset::UTC.to_datetime(self.at).date();
        let month = usize::try_from(date.month().saturating_sub(1)).ok().and_then(|at| Self::MONTHS.get(at));
        write!(out, "{} {}", date.day(), month.copied().unwrap_or("?"))?;
        if date.year() != Offset::UTC.to_datetime(self.now).date().year() {
            write!(out, " {}", date.year())?;
        }
        Ok(())
    }
}

/// A time said relative to a `now` the caller read from its clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ago {
    /// The time to say.
    pub at: Timestamp,
    /// What time it is.
    pub now: Timestamp,
}

impl fmt::Display for Ago {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match Elapsed::of(self.at, self.now) {
            Elapsed::Moments => out.write_str("just now"),
            Elapsed::Minutes(count) => write!(out, "{count} min ago"),
            Elapsed::Hours(count) => write!(out, "{count} h ago"),
            Elapsed::Yesterday => out.write_str("yesterday"),
            Elapsed::Days(count) => write!(out, "{count} days ago"),
            Elapsed::Dated(at) => Day { at, now: self.now }.fmt(out),
        }
    }
}

impl Render for Ago {
    fn render(&self, out: &mut dyn Sink) -> Result<(), Halt> {
        let (text, exact) = (self.to_string(), self.at.to_string());
        html! { time.look::STAMP datetime=(&exact) title=(&exact) { (&text) } }.render(out)
    }
}

/// A span of time as a short duration: `3.2 s`, `410 ms`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Took(pub std::time::Duration);

impl fmt::Display for Took {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let millis = self.0.as_millis();
        if millis < 1000 {
            write!(out, "{millis} ms")
        } else {
            let tenths = millis / 100;
            write!(out, "{}.{} s", tenths / 10, tenths % 10)
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    fn said(then: &str, now: &str) -> String {
        Ago { at: at(then), now: at(now) }.to_string()
    }

    #[test]
    fn it_says_minutes_hours_yesterday_and_days_at_each_boundary() {
        let now = "2026-11-28T12:00:00Z";
        assert_eq!(said("2026-11-28T11:59:30Z", now), "just now");
        assert_eq!(said("2026-11-28T11:59:00Z", now), "1 min ago");
        assert_eq!(said("2026-11-28T11:48:00Z", now), "12 min ago");
        assert_eq!(said("2026-11-28T11:00:01Z", now), "59 min ago");
        assert_eq!(said("2026-11-28T11:00:00Z", now), "1 h ago");
        assert_eq!(said("2026-11-27T12:00:01Z", now), "23 h ago");
        assert_eq!(said("2026-11-27T12:00:00Z", now), "yesterday");
        assert_eq!(said("2026-11-26T12:00:01Z", now), "yesterday");
        assert_eq!(said("2026-11-26T12:00:00Z", now), "2 days ago");
        assert_eq!(said("2026-11-16T12:00:01Z", now), "11 days ago");
        assert_eq!(said("2026-11-14T12:00:01Z", now), "13 days ago");
    }

    #[test]
    fn it_says_the_date_after_two_weeks_and_for_a_time_ahead() {
        let now = "2026-11-28T12:00:00Z";
        assert_eq!(said("2026-11-14T12:00:00Z", now), "14 Nov");
        assert_eq!(said("2026-12-03T09:00:00Z", now), "3 Dec");
        assert_eq!(said("2025-12-03T09:00:00Z", now), "3 Dec 2025");
        assert_eq!(said("2026-11-28T12:00:01Z", now), "28 Nov");
    }

    #[test]
    fn it_keeps_the_exact_time_in_the_element() {
        let mut page = String::new();
        let ago = Ago { at: at("2026-11-28T11:48:00Z"), now: at("2026-11-28T12:00:00Z") };
        ago.render(&mut page).unwrap();
        assert!(page.contains(r#"datetime="2026-11-28T11:48:00Z""#), "{page}");
        assert!(page.contains(r#"title="2026-11-28T11:48:00Z""#), "{page}");
        assert!(page.contains(">12 min ago<"), "{page}");
    }

    #[test]
    fn a_duration_is_said_in_milliseconds_then_tenths_of_a_second() {
        let took = |millis| Took(std::time::Duration::from_millis(millis)).to_string();
        assert_eq!(took(410), "410 ms");
        assert_eq!(took(3_240), "3.2 s");
        assert_eq!(took(61_000), "61.0 s");
    }
}
