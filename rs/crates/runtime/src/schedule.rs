//! Times that come back: "every day at 09:00", in the time zone of the person who set them.

use croner::{
    Cron,
    parser::{CronParser, Seconds},
};
use jiff::{Timestamp, tz::TimeZone};

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("{0}")]
pub struct BadSchedule(pub &'static str);

/// Five fields as in cron everywhere (minute, hour, day, month, day of the week), read in a time zone.
#[derive(Clone, Debug)]
pub struct Schedule {
    cron: Cron,
    zone: TimeZone,
}

impl Schedule {
    /// `zone` is a name such as `Asia/Kolkata` or `UTC`.
    pub fn new(cron: &str, zone: &str) -> Result<Self, BadSchedule> {
        let cron = CronParser::builder()
            .seconds(Seconds::Disallowed)
            .build()
            .parse(cron)
            .map_err(|_| {
                BadSchedule("a schedule is five fields: minute, hour, day, month, weekday")
            })?;
        let zone = TimeZone::get(zone).map_err(|_| BadSchedule("the time zone is not known"))?;
        Ok(Self { cron, zone })
    }

    /// The next time after `after_ms`. Counted from now, times that were missed while no server ran are skipped, not made up for.
    pub fn after(&self, after_ms: i64) -> Result<i64, BadSchedule> {
        let after = Timestamp::from_millisecond(after_ms)
            .map_err(|_| BadSchedule("the time is out of range"))?
            .to_zoned_datetime(self.zone.clone());
        self.cron
            .find_next_occurrence(&after, false)
            .map(|next| next.timestamp().as_millisecond())
            .map_err(|_| BadSchedule("the schedule never comes"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(text: &str) -> i64 {
        text.parse::<Timestamp>()
            .map_or(0, Timestamp::as_millisecond)
    }

    #[test]
    fn every_day_at_nine_is_nine_where_the_person_lives() {
        let daily = Schedule::new("0 9 * * *", "Asia/Kolkata");
        assert_eq!(
            daily.and_then(|s| s.after(ms("2026-12-12T04:00:00Z"))),
            Ok(ms("2026-12-13T03:30:00Z"))
        );
    }

    #[test]
    fn nine_stays_nine_when_the_clocks_change() {
        let daily = Schedule::new("0 9 * * *", "Europe/London");
        let next = |from: &str| daily.as_ref().ok().and_then(|s| s.after(ms(from)).ok());
        assert_eq!(
            next("2026-03-28T10:00:00Z"),
            Some(ms("2026-03-29T08:00:00Z"))
        );
        assert_eq!(
            next("2026-03-27T10:00:00Z"),
            Some(ms("2026-03-28T09:00:00Z"))
        );
    }

    #[test]
    fn what_cannot_be_a_schedule_is_refused() {
        for (cron, zone) in [
            ("every day", "UTC"),
            ("* * * * * *", "UTC"),
            ("0 25 * * *", "UTC"),
            ("0 9 * * *", "Mars/Base"),
        ] {
            assert!(Schedule::new(cron, zone).is_err(), "{cron} {zone}");
        }
    }
}
