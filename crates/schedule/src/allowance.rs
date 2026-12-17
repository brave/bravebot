//! The spend cap of a scheduled entry: how much its runs may spend in a calendar period, and the
//! ledger that keeps what they have (SCHEDULE-13).
//!
//! Every figure here is one of three things: what the person typed at `add` (the cap, the period,
//! the zone), what the host's clock says, or a count the backends reported that the run wrote down
//! as a number. Nothing a run printed, and nothing a planner chose, is read.
//!
//! The functions take the clock as an argument and the ledger as a path, so a boundary, a daylight
//! saving change and a leap day are tested with the instants that matter. The caller holds the
//! entry's lock ([SCHEDULE-4]) for the whole of reserve, run and settle, so two firings of one
//! entry never read the ledger at once.

use bravebot_agent::home;
use bravebot_config::limit::{Limit, Unit};
use jiff::{Span, Timestamp, civil::Date, tz::TimeZone};
use std::path::Path;

/// The calendar period an allowance renews at the start of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Period {
    /// Midnight in the entry's zone.
    Day,
    /// Midnight at the start of Monday in the entry's zone.
    Week,
    /// Midnight on the first of the month in the entry's zone.
    Month,
    /// Midnight on the first of January in the entry's zone.
    Year,
}

impl Period {
    /// The word `add` takes and the entry file stores.
    pub fn word(self) -> &'static str {
        match self {
            Self::Day => "day",
            Self::Week => "week",
            Self::Month => "month",
            Self::Year => "year",
        }
    }

    pub fn named(word: &str) -> Option<Self> {
        [Self::Day, Self::Week, Self::Month, Self::Year]
            .into_iter()
            .find(|period| period.word() == word)
    }
}

/// What a person capped an entry at: a count of one unit for each period, counted in a zone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cap {
    pub limit: Limit,
    pub period: Period,
    /// A name from the IANA time zone database, such as `America/New_York` or `UTC`.
    pub zone: String,
}

impl Cap {
    /// The words the entry file stores the limit as, which [`stored_limit`] reads back.
    pub(crate) fn limit_text(&self) -> String {
        format!("{} {}", self.limit.figure, self.limit.unit.word())
    }
}

/// The limit a stored value names, or `None` where it is not one that [`Cap::limit_text`] wrote.
pub(crate) fn stored_limit(value: &str) -> Option<Limit> {
    let (figure, unit) = value.split_once(' ')?;
    let unit = match unit {
        "tokens" => Unit::Tokens,
        "credits" => Unit::Credits,
        _ => return None,
    };
    let figure: u64 = figure.parse().ok().filter(|figure| *figure > 0)?;
    Some(Limit { unit, figure })
}

/// Whether `name` is shaped like a zone name. Checked when an entry is read, so a value nobody could
/// have typed makes the entry unreadable, and before the database is asked at `add`.
pub(crate) fn well_formed_zone(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'_' | b'-' | b'+'))
}

/// Whether the bundled zone database has a zone of this name.
pub(crate) fn zone_known(name: &str) -> bool {
    well_formed_zone(name) && TimeZone::get(name).is_ok()
}

/// The civil date the period containing the instant `now` (seconds since the epoch) began on in
/// `zone`. A week begins on Monday. The date is the one the zone's own clock shows, so a day that
/// is 23 or 25 hours long where the clocks change, and a February with a 29th, begin and end where
/// the zone's rules put them.
pub(crate) fn period_start(period: Period, zone: &str, now: i64) -> Option<Date> {
    let zone = TimeZone::get(zone).ok()?;
    let today = Timestamp::from_second(now).ok()?.to_zoned(zone).date();
    match period {
        Period::Day => Some(today),
        Period::Week => today
            .checked_sub(Span::new().days(i64::from(today.weekday().to_monday_zero_offset())))
            .ok(),
        Period::Month => Some(today.first_of_month()),
        Period::Year => Some(today.first_of_year()),
    }
}

/// The name of the window `now` is in: the date its period began on.
fn window(cap: &Cap, now: u64) -> Option<String> {
    let now = i64::try_from(now).ok()?;
    Some(period_start(cap.period, &cap.zone, now)?.to_string())
}

/// What the ledger file of an entry holds.
#[derive(Debug, PartialEq, Eq)]
struct Ledger {
    /// The date the window began on.
    period: String,
    /// What finished runs of the window spent.
    settled: u64,
    /// What a run that has begun and not been settled may spend.
    reserved: u64,
}

/// The ledger could not be read or written, or was not one this program wrote. The firing is
/// recorded as failed rather than run without a ceiling.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Unusable;

fn read_ledger(path: &Path) -> Result<Option<Ledger>, Unusable> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(Unusable),
    };
    let (mut period, mut settled, mut reserved) = (None, None, None);
    for line in text.lines() {
        let (key, value) = line.split_once('=').ok_or(Unusable)?;
        match key {
            "period" => period = Some(value.parse::<Date>().map_err(|_| Unusable)?.to_string()),
            "settled" => settled = Some(value.parse::<u64>().map_err(|_| Unusable)?),
            "reserved" => reserved = Some(value.parse::<u64>().map_err(|_| Unusable)?),
            _ => {}
        }
    }
    Ok(Some(Ledger {
        period: period.ok_or(Unusable)?,
        settled: settled.ok_or(Unusable)?,
        reserved: reserved.ok_or(Unusable)?,
    }))
}

fn write_ledger(path: &Path, ledger: &Ledger) -> Result<(), Unusable> {
    let text = format!(
        "period={}\nsettled={}\nreserved={}\n",
        ledger.period, ledger.settled, ledger.reserved
    );
    home::replace(path, text).map_err(|_| Unusable)
}

/// What a firing was given.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Reserved {
    /// The firing may spend up to this many of the cap's unit.
    Granted(u64),
    /// Nothing is left in the window, so the run is not started.
    Exhausted,
}

/// Reserve what is left of the window `now` is in, for a run that is about to begin.
///
/// A window that differs from the one the ledger holds starts again from nothing. A reservation
/// still in the ledger belongs to a run that was killed before it settled, so it is counted as
/// spent in full: the ledger can only err on the side of spending less than the person allowed.
/// The reservation is the whole of what is left, so a run that spends it leaves nothing for a
/// second one to reserve.
pub(crate) fn reserve(path: &Path, cap: &Cap, now: u64) -> Result<Reserved, Unusable> {
    let key = window(cap, now).ok_or(Unusable)?;
    let mut ledger = match read_ledger(path)? {
        Some(held) if held.period == key => held,
        _ => Ledger {
            period: key,
            settled: 0,
            reserved: 0,
        },
    };
    ledger.settled = ledger.settled.saturating_add(ledger.reserved);
    let left = cap.limit.figure.saturating_sub(ledger.settled);
    ledger.reserved = left;
    write_ledger(path, &ledger)?;
    Ok(if left == 0 {
        Reserved::Exhausted
    } else {
        Reserved::Granted(left)
    })
}

/// Settle the reservation of a run that ended: `used` is the count the run wrote down, or `None`
/// where it wrote none, which settles the whole reservation. A run is charged to the window it
/// began in. Nothing reserved is nothing to settle.
pub(crate) fn settle(path: &Path, used: Option<u64>) -> Result<(), Unusable> {
    let Some(mut ledger) = read_ledger(path)? else {
        return Err(Unusable);
    };
    if ledger.reserved == 0 {
        return Ok(());
    }
    ledger.settled = ledger
        .settled
        .saturating_add(used.unwrap_or(ledger.reserved));
    ledger.reserved = 0;
    write_ledger(path, &ledger)
}

/// What is left of the window `now` is in, for `list`. Reads and writes nothing else.
pub(crate) fn left(path: &Path, cap: &Cap, now: u64) -> Option<u64> {
    let key = window(cap, now)?;
    let spent = match read_ledger(path).ok()? {
        Some(held) if held.period == key => held.settled.saturating_add(held.reserved),
        _ => 0,
    };
    Some(cap.limit.figure.saturating_sub(spent))
}

/// The count of `unit` a run wrote down, or `None` where the file is absent or holds none. Only
/// whole digits are a count.
pub(crate) fn used_by_a_run(path: &Path, unit: Unit) -> Option<u64> {
    let text = std::fs::read_to_string(path).ok()?;
    let wanted = unit.word();
    text.lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        (key == wanted).then(|| value.parse::<u64>().ok()).flatten()
    })
}

/// The limit the run was handed in `BRAVEBOT_SCHEDULE_ALLOWANCE`: the unit word, a space and a
/// whole figure above zero, as the driver wrote them. Anything else is no allowance, so a run
/// started by hand with a malformed variable is held to nothing it was not told (SCHEDULE-14).
pub fn granted(value: &str) -> Option<Limit> {
    let (unit, figure) = value.split_once(' ')?;
    stored_limit(&format!("{figure} {unit}"))
}

/// The text a run writes down for the driver: what it spent, in each unit, as numbers.
pub fn usage_text(tokens: u64, credits: u64) -> String {
    format!("tokens={tokens}\ncredits={credits}\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> i64 {
        text.parse::<Timestamp>().unwrap().as_second()
    }

    fn start(period: Period, zone: &str, instant: &str) -> String {
        period_start(period, zone, at(instant)).unwrap().to_string()
    }

    fn cap(figure: u64, period: Period, zone: &str) -> Cap {
        Cap {
            limit: Limit::tokens(figure),
            period,
            zone: zone.to_string(),
        }
    }

    fn secs(instant: &str) -> u64 {
        u64::try_from(at(instant)).unwrap()
    }

    /// Rejects a period that counts in UTC whatever zone the person named.
    #[test]
    fn a_day_begins_at_midnight_in_the_zone_the_person_named() {
        let instant = "2026-06-15T02:00:00Z";
        assert_eq!(start(Period::Day, "UTC", instant), "2026-06-15");
        assert_eq!(start(Period::Day, "Asia/Tokyo", instant), "2026-06-15");
        assert_eq!(
            start(Period::Day, "America/Los_Angeles", instant),
            "2026-06-14"
        );
        // Midnight itself belongs to the new day, one second before it to the old one.
        assert_eq!(
            start(Period::Day, "UTC", "2026-06-15T00:00:00Z"),
            "2026-06-15"
        );
        assert_eq!(
            start(Period::Day, "UTC", "2026-06-14T23:59:59Z"),
            "2026-06-14"
        );
    }

    /// Rejects a zone held at one fixed offset: the boundary of a day moves an hour when the
    /// clocks change, in both directions.
    #[test]
    fn a_day_boundary_follows_the_daylight_saving_change_of_the_zone() {
        let new_york = "America/New_York";
        // The clocks went forward on 2026-03-08, so midnight on the 9th is 04:00Z, not 05:00Z.
        assert_eq!(
            start(Period::Day, new_york, "2026-03-09T03:59:59Z"),
            "2026-03-08"
        );
        assert_eq!(
            start(Period::Day, new_york, "2026-03-09T04:00:00Z"),
            "2026-03-09"
        );
        // The clocks went back on 2026-11-01, so 04:30Z on the 2nd is 23:30 on the 1st.
        assert_eq!(
            start(Period::Day, new_york, "2026-11-02T04:30:00Z"),
            "2026-11-01"
        );
        assert_eq!(
            start(Period::Day, new_york, "2026-11-02T05:00:00Z"),
            "2026-11-02"
        );
    }

    /// Rejects a week that begins on Sunday, or on the day the entry was added.
    #[test]
    fn a_week_begins_on_monday() {
        // 2026-12-14 is a Monday.
        for (instant, expected) in [
            ("2026-12-14T00:00:00Z", "2026-12-14"),
            ("2026-12-20T23:59:59Z", "2026-12-14"),
            ("2026-12-21T00:00:00Z", "2026-12-21"),
            ("2026-12-13T12:00:00Z", "2026-12-07"),
        ] {
            assert_eq!(start(Period::Week, "UTC", instant), expected, "{instant}");
        }
    }

    /// Rejects a month counted as thirty days and a year counted as 365.
    #[test]
    fn a_month_and_a_year_begin_on_the_first_across_leap_days() {
        assert_eq!(
            start(Period::Month, "UTC", "2028-02-29T12:00:00Z"),
            "2028-02-01"
        );
        assert_eq!(
            start(Period::Month, "UTC", "2028-02-29T23:59:59Z"),
            "2028-02-01"
        );
        assert_eq!(
            start(Period::Month, "UTC", "2028-03-01T00:00:00Z"),
            "2028-03-01"
        );
        assert_eq!(
            start(Period::Month, "UTC", "2027-02-28T23:59:59Z"),
            "2027-02-01"
        );
        // The last second of a leap year is still in it.
        assert_eq!(
            start(Period::Year, "UTC", "2028-12-31T23:59:59Z"),
            "2028-01-01"
        );
        assert_eq!(
            start(Period::Year, "UTC", "2029-01-01T00:00:00Z"),
            "2029-01-01"
        );
        assert_eq!(
            start(Period::Year, "UTC", "2028-02-29T00:00:00Z"),
            "2028-01-01"
        );
        // The year of the zone: New Year in Tokyo is nine hours before it is in UTC.
        assert_eq!(
            start(Period::Year, "Asia/Tokyo", "2026-12-31T15:00:00Z"),
            "2027-01-01"
        );
        assert_eq!(
            start(Period::Year, "UTC", "2026-12-31T15:00:00Z"),
            "2026-01-01"
        );
    }

    #[test]
    fn a_zone_name_is_checked_against_the_database() {
        assert!(zone_known("UTC"));
        assert!(zone_known("America/New_York"));
        for refused in ["", "Mars/Olympus", "../etc/passwd", "UTC\nx", "A B"] {
            assert!(!zone_known(refused), "{refused:?}");
        }
        assert_eq!(period_start(Period::Day, "Mars/Olympus", 0), None);
    }

    #[test]
    fn a_stored_limit_reads_back_what_the_entry_wrote() {
        for limit in [Limit::tokens(500_000), Limit::credits(40)] {
            let capped = Cap {
                limit,
                period: Period::Day,
                zone: "UTC".to_string(),
            };
            assert_eq!(stored_limit(&capped.limit_text()), Some(limit));
        }
        for refused in [
            "",
            "0 tokens",
            "5",
            "5 dollars",
            "-5 tokens",
            "5k tokens",
            "5  tokens",
        ] {
            assert_eq!(stored_limit(refused), None, "{refused:?}");
        }
    }

    /// Rejects a ledger that lets a run spend more than the cap leaves, and one that forgets what
    /// finished runs spent.
    #[test]
    fn a_run_is_given_what_is_left_and_settles_what_it_used() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("1.spent");
        let cap = cap(1_000, Period::Day, "UTC");
        let now = secs("2026-06-15T10:00:00Z");
        assert_eq!(reserve(&path, &cap, now), Ok(Reserved::Granted(1_000)));
        assert_eq!(settle(&path, Some(300)), Ok(()));
        assert_eq!(reserve(&path, &cap, now), Ok(Reserved::Granted(700)));
        assert_eq!(settle(&path, Some(700)), Ok(()));
        assert_eq!(reserve(&path, &cap, now), Ok(Reserved::Exhausted));
        assert_eq!(left(&path, &cap, now), Some(0));
    }

    /// Rejects a ledger that gives the last of the allowance to two runs: a second reservation
    /// made before the first settles finds the first counted in full.
    #[test]
    fn a_second_reservation_cannot_have_what_the_first_holds() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("1.spent");
        let cap = cap(1_000, Period::Day, "UTC");
        let now = secs("2026-06-15T10:00:00Z");
        assert_eq!(reserve(&path, &cap, now), Ok(Reserved::Granted(1_000)));
        assert_eq!(reserve(&path, &cap, now), Ok(Reserved::Exhausted));
    }

    /// Rejects a run that was killed before it wrote its count being settled as nothing.
    #[test]
    fn a_run_that_wrote_no_count_is_settled_as_its_whole_reservation() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("1.spent");
        let cap = cap(1_000, Period::Day, "UTC");
        let now = secs("2026-06-15T10:00:00Z");
        assert_eq!(reserve(&path, &cap, now), Ok(Reserved::Granted(1_000)));
        assert_eq!(settle(&path, None), Ok(()));
        assert_eq!(reserve(&path, &cap, now), Ok(Reserved::Exhausted));
    }

    /// Rejects a window that is not renewed at the boundary, and one renewed before it.
    #[test]
    fn the_allowance_renews_at_the_boundary_and_not_before() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("1.spent");
        let cap = cap(100, Period::Day, "America/New_York");
        // The 8th in New York ends at 04:00Z on the 9th (the clocks went forward that night).
        let before = secs("2026-03-09T03:59:59Z");
        let after = secs("2026-03-09T04:00:00Z");
        assert_eq!(reserve(&path, &cap, before), Ok(Reserved::Granted(100)));
        assert_eq!(settle(&path, Some(100)), Ok(()));
        assert_eq!(reserve(&path, &cap, before), Ok(Reserved::Exhausted));
        assert_eq!(left(&path, &cap, before), Some(0));
        assert_eq!(left(&path, &cap, after), Some(100));
        assert_eq!(reserve(&path, &cap, after), Ok(Reserved::Granted(100)));
    }

    /// Rejects a settled sum that wraps: a run that writes down the top of the range after part of
    /// the cap is already settled leaves nothing, and does not wrap round to a window with room
    /// left (300 settled plus `u64::MAX` wraps to 299, which would grant 701 more).
    #[test]
    fn the_sums_saturate_instead_of_wrapping() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("1.spent");
        let cap = cap(1_000, Period::Year, "UTC");
        let now = secs("2026-06-15T10:00:00Z");
        assert_eq!(reserve(&path, &cap, now), Ok(Reserved::Granted(1_000)));
        assert_eq!(settle(&path, Some(300)), Ok(()));
        assert_eq!(reserve(&path, &cap, now), Ok(Reserved::Granted(700)));
        assert_eq!(settle(&path, Some(u64::MAX)), Ok(()));
        assert_eq!(left(&path, &cap, now), Some(0));
        assert_eq!(reserve(&path, &cap, now), Ok(Reserved::Exhausted));
    }

    /// Rejects a ledger a person edited into something this program did not write being read as
    /// an empty one.
    #[test]
    fn a_ledger_this_program_did_not_write_is_not_read_as_empty() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("1.spent");
        let cap = cap(100, Period::Day, "UTC");
        let now = secs("2026-06-15T10:00:00Z");
        for text in [
            "period=2026-06-15\nsettled=x\nreserved=0\n",
            "period=soon\nsettled=1\nreserved=0\n",
            "period=2026-06-15\nsettled=1\n",
            "nonsense\n",
        ] {
            std::fs::write(&path, text).unwrap();
            assert_eq!(reserve(&path, &cap, now), Err(Unusable), "{text:?}");
        }
    }

    #[test]
    fn the_allowance_variable_is_a_unit_word_and_a_whole_figure_or_nothing() {
        assert_eq!(granted("tokens 1200"), Some(Limit::tokens(1200)));
        assert_eq!(granted("credits 3"), Some(Limit::credits(3)));
        for malformed in [
            "",
            "tokens",
            "tokens 0",
            "tokens 12k",
            "tokens -1",
            "dollars 3",
            "1200 tokens",
            "tokens 1 2",
        ] {
            assert_eq!(granted(malformed), None, "{malformed:?}");
        }
    }

    #[test]
    fn a_count_is_read_only_as_whole_digits_in_the_unit_asked_for() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("1.usage");
        std::fs::write(&path, usage_text(120, 3)).unwrap();
        assert_eq!(used_by_a_run(&path, Unit::Tokens), Some(120));
        assert_eq!(used_by_a_run(&path, Unit::Credits), Some(3));
        std::fs::write(&path, "tokens=12x\ncredits=-1\n").unwrap();
        assert_eq!(used_by_a_run(&path, Unit::Tokens), None);
        assert_eq!(used_by_a_run(&path, Unit::Credits), None);
        assert_eq!(
            used_by_a_run(&directory.path().join("none"), Unit::Tokens),
            None
        );
    }
}
