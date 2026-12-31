// SPDX-License-Identifier: GPL-3.0-or-later
//! Bounded operational policy, atomically changed by the institution owner.

use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Write},
    path::Path,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Policy {
    pub keep: u16,
    pub daily: Option<Daily>,
    /// Days a restore's previous copy is kept before the operator's tools remove it
    /// (backup.md, "The previous copy"). It holds patron data, so it is bounded too.
    pub previous_copy_days: u16,
}
impl Default for Policy {
    fn default() -> Self {
        Self {
            keep: 7,
            daily: None,
            previous_copy_days: 30,
        }
    }
}

/// The hour of the backup that a new library starts with: after closing, for most.
const STARTING_HOUR: u8 = 20;

impl Policy {
    /// What a new library starts with: a backup every day, in the time zone of the computer.
    /// A library that already exists keeps what its file says, or says nothing.
    pub(crate) fn starting(zone: &jiff::tz::TimeZone) -> Self {
        Self {
            daily: Some(Daily {
                hour: STARTING_HOUR,
                minute: 0,
                time_zone: zone.iana_name().unwrap_or("UTC").to_owned(),
                days: elzevir_panel::Weekdays::default(),
            }),
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Daily {
    pub hour: u8,
    pub minute: u8,
    pub time_zone: String,
    /// Left out of the file while it is every day, so an earlier version still reads it.
    #[serde(default, skip_serializing_if = "elzevir_panel::Weekdays::is_every")]
    pub days: elzevir_panel::Weekdays,
}

impl Daily {
    /// The latest scheduled date whose time has already come.
    fn latest(&self, now: &jiff::Zoned) -> Option<jiff::civil::Date> {
        let passed = (now.hour(), now.minute())
            >= (
                i8::try_from(self.hour).ok()?,
                i8::try_from(self.minute).ok()?,
            );
        let mut date = now.date();
        if !passed {
            date = date.yesterday().ok()?;
        }
        while !self.days.contains(date.weekday()) {
            date = date.yesterday().ok()?;
        }
        Some(date)
    }

    /// The first moment of the latest scheduled date in which its run could start.
    pub(crate) fn latest_moment(&self, now: jiff::Timestamp) -> Option<jiff::Timestamp> {
        let zone = jiff::tz::TimeZone::get(&self.time_zone).ok()?;
        let date = self.latest(&now.to_zoned(zone.clone()))?;
        let time = jiff::civil::Time::new(
            i8::try_from(self.hour).ok()?,
            i8::try_from(self.minute).ok()?,
            0,
            0,
        )
        .ok()?;
        // A repeated hour counts from its first pass, and a skipped one from before the gap,
        // because the worker starts as soon as the wall clock is past the time.
        let moment = zone.to_ambiguous_zoned(date.to_datetime(time)).earlier();
        moment.ok().map(|at| at.timestamp())
    }

    /// Whether a claim is further ahead than any time zone can explain: it was taken while
    /// the clock was wrong, and would hold the schedule until that date.
    pub(crate) fn astray(&self, claim: jiff::civil::Date, now: jiff::Timestamp) -> bool {
        jiff::tz::TimeZone::get(&self.time_zone).is_ok_and(|zone| {
            let limit = jiff::civil::Date::checked_add(
                now.to_zoned(zone).date(),
                jiff::Span::new().days(2),
            );
            limit.is_ok_and(|limit| claim > limit)
        })
    }

    /// Yesterday in the schedule's zone: the claim that starts a schedule, so that only
    /// what comes due from today on runs.
    pub(crate) fn start(&self, now: jiff::Timestamp) -> Option<jiff::civil::Date> {
        let zone = jiff::tz::TimeZone::get(&self.time_zone).ok()?;
        now.to_zoned(zone).date().yesterday().ok()
    }
}

impl Policy {
    pub(crate) fn validate(&self) -> Result<(), String> {
        if !(1..=365).contains(&self.keep) {
            return Err("retention must be between 1 and 365".to_owned());
        }
        if !(1..=365).contains(&self.previous_copy_days) {
            return Err("previous copy retention must be between 1 and 365 days".to_owned());
        }
        if let Some(daily) = &self.daily
            && (daily.hour > 23
                || daily.minute > 59
                || daily.time_zone.len() > 100
                || jiff::tz::TimeZone::get(&daily.time_zone).is_err())
        {
            return Err("invalid backup time or IANA time zone".to_owned());
        }
        Ok(())
    }

    /// Predict eligibility without taking a claim or modifying the policy.
    pub(crate) fn next(
        &self,
        now: jiff::Timestamp,
        last: Option<jiff::civil::Date>,
    ) -> Option<elzevir_panel::DailyRun> {
        use elzevir_panel::DailyRun;
        let daily = self.daily.as_ref()?;
        self.validate().ok()?;
        let zone = jiff::tz::TimeZone::get(&daily.time_zone).ok()?;
        if self.due(now, last).is_some() {
            return Some(DailyRun::Due);
        }
        let today = now.to_zoned(zone.clone()).date();
        let mut date = match last {
            Some(claimed) if claimed >= today => claimed.tomorrow().ok()?,
            _ => today,
        };
        let time = jiff::civil::Time::new(
            daily.hour.try_into().ok()?,
            daily.minute.try_into().ok()?,
            0,
            0,
        )
        .ok()?;
        // A zone can skip an entire date. In that case the next day has its own schedule.
        // A week and two days cover the farthest chosen day after such a gap.
        for _ in 0..9 {
            if !daily.days.contains(date.weekday()) {
                date = date.tomorrow().ok()?;
                continue;
            }
            let target = date.to_datetime(time);
            let candidate = zone.to_ambiguous_zoned(target);
            if !matches!(candidate.offset(), jiff::tz::AmbiguousOffset::Gap { .. }) {
                return Some(DailyRun::At(target));
            }
            // The worker compares civil minutes. A 02:30 gap ending at 03:00
            // becomes eligible at 03:00, without adding the gap to 02:30.
            let before = candidate.earlier().ok()?.timestamp();
            let transition = zone.following(before).next()?.timestamp();
            let after = transition.to_zoned(zone.clone()).datetime();
            if after.date() == date {
                return Some(DailyRun::At(after));
            }
            date = after.date();
        }
        None
    }

    /// Returns the civil date to claim, never a duplicate or a backwards date.
    ///
    /// The latest scheduled date counts even when its day is over, so a computer that was
    /// off at that time makes the backup when it is on again. Only one is made, however many
    /// were missed. Without a claim only today counts.
    pub(crate) fn due(
        &self,
        now: jiff::Timestamp,
        last: Option<jiff::civil::Date>,
    ) -> Option<jiff::civil::Date> {
        let daily = self.daily.as_ref()?;
        // Validation is repeated at the load boundary; unavailable zones suppress work.
        let zone = jiff::tz::TimeZone::get(&daily.time_zone).ok()?;
        let local = now.to_zoned(zone);
        let date = daily.latest(&local)?;
        last.map_or(date == local.date(), |last| date > last)
            .then_some(date)
    }
}

/// The days a command names, or every day when it names none.
pub(crate) fn days(names: Vec<String>) -> Result<elzevir_panel::Weekdays, String> {
    if names.is_empty() {
        return Ok(elzevir_panel::Weekdays::default());
    }
    names
        .try_into()
        .map_err(|error: elzevir_panel::InvalidWeekdays| error.to_string())
}

pub(crate) fn load(directory: &Path) -> Result<Policy, String> {
    let path = directory.join("operations.toml");
    let metadata = match std::fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Policy::default()),
        Err(_) => return Err("operational policy unavailable".to_owned()),
    };
    if !metadata.is_file() || metadata.is_symlink() || metadata.len() > 65_536 {
        return Err("invalid operational policy file".to_owned());
    }
    let mut source = String::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(65_537).read_to_string(&mut source))
        .map_err(|_| "operational policy unavailable")?;
    if source.len() > 65_536 {
        return Err("operational policy exceeds limit".to_owned());
    }
    let policy: Policy = toml::from_str(&source).map_err(|_| "invalid operational policy")?;
    policy.validate()?;
    Ok(policy)
}

pub(crate) fn save(directory: &Path, policy: &Policy) -> Result<(), String> {
    policy.validate()?;
    // Reject links and preserve ownership when an elevated operator edits a policy.
    let path = directory.join("operations.toml");
    if std::fs::symlink_metadata(&path).is_ok() {
        crate::backup_archive::regular(&path)?;
    }
    let source = toml::to_string_pretty(policy).map_err(|_| "cannot encode operational policy")?;
    let mut file = tempfile::NamedTempFile::new_in(directory)
        .map_err(|_| "cannot prepare operational policy")?;
    file.write_all(source.as_bytes())
        .and_then(|()| file.as_file().sync_all())
        .map_err(|_| "cannot write operational policy")?;
    crate::file_owner::configuration(file.path(), if path.exists() { &path } else { directory })?;
    file.persist(&path)
        .map_err(|_| "cannot publish operational policy")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn schedule_forecast_handles_missed_runs_clock_changes_and_dst() {
        use elzevir_panel::DailyRun;
        let mut policy = Policy {
            daily: Some(Daily {
                hour: 2,
                minute: 30,
                time_zone: "America/New_York".into(),
                days: elzevir_panel::Weekdays::default(),
            }),
            ..Policy::default()
        };
        let at = |s: &str| s.parse::<jiff::Timestamp>().unwrap();
        let date = |s: &str| Some(s.parse::<jiff::civil::Date>().unwrap());
        let expected = |s: &str| Some(DailyRun::At(s.parse().unwrap()));
        let morning = at("2026-03-08T06:59:00Z");
        assert_eq!(policy.next(morning, None), expected("2026-03-08T03:00"));
        let late = at("2026-03-08T07:12:00Z");
        assert_eq!(policy.next(late, date("2026-03-01")), Some(DailyRun::Due));
        assert_eq!(
            policy.next(late, date("2026-03-08")),
            expected("2026-03-09T02:30")
        );
        assert_eq!(
            policy.next(late, date("2026-03-10")),
            expected("2026-03-11T02:30")
        );
        policy.daily.as_mut().unwrap().hour = 1;
        let second = at("2026-11-01T06:10:00Z");
        assert_eq!(policy.next(second, None), expected("2026-11-01T01:30"));
        assert_eq!(
            policy.next(second, date("2026-11-01")),
            expected("2026-11-02T01:30")
        );
        assert_eq!(Policy::default().next(second, None), None);
        policy.daily.as_mut().unwrap().time_zone = "Pacific/Apia".into();
        assert_eq!(
            policy.next(at("2011-12-29T22:00:00Z"), date("2011-12-29")),
            expected("2011-12-31T01:30")
        );
        policy.daily.as_mut().unwrap().minute = 60;
        assert_eq!(policy.next(second, None), None);
        policy.daily.as_mut().unwrap().minute = 30;
        policy.daily.as_mut().unwrap().time_zone = "Invalid/Zone".into();
        assert_eq!(policy.next(second, None), None);
    }

    #[test]
    fn scheduling_survives_late_start_dst_fallback_and_clock_reversal() {
        let policy = Policy {
            keep: 7,
            daily: Some(Daily {
                hour: 1,
                minute: 30,
                time_zone: "America/New_York".to_owned(),
                days: elzevir_panel::Weekdays::default(),
            }),
            ..Policy::default()
        };
        policy.validate().unwrap();
        let first: jiff::Timestamp = "2026-11-01T05:30:00Z".parse().unwrap();
        let date = policy.due(first, None).unwrap();
        assert!(
            policy
                .due("2026-11-01T06:30:00Z".parse().unwrap(), Some(date))
                .is_none()
        );
        assert!(
            policy
                .due("2026-10-31T18:00:00Z".parse().unwrap(), Some(date))
                .is_none()
        );
        assert!(
            policy
                .due("2026-11-02T18:00:00Z".parse().unwrap(), Some(date))
                .is_some()
        );
        assert!(Policy::default().due(first, None).is_none());
    }
    fn weekly(days: &[&str]) -> Policy {
        Policy {
            daily: Some(Daily {
                hour: 22,
                minute: 0,
                time_zone: "America/Bahia".into(),
                days: super::days(days.iter().map(ToString::to_string).collect()).unwrap(),
            }),
            ..Policy::default()
        }
    }

    /// 2026-12-21 is a Monday. Bahia is three hours behind UTC all year.
    #[test]
    fn only_the_chosen_days_run_and_the_forecast_names_the_next_one() {
        use elzevir_panel::DailyRun;
        let at = |s: &str| s.parse::<jiff::Timestamp>().unwrap();
        let date = |s: &str| s.parse::<jiff::civil::Date>().unwrap();
        let next = |s: &str| Some(DailyRun::At(s.parse().unwrap()));
        let policy = weekly(&["monday", "wednesday", "friday"]);
        let monday = date("2026-12-21");
        // Monday 22:00 has come, Tuesday has nothing, Wednesday is next.
        assert_eq!(
            policy.due(at("2026-12-22T01:00:00Z"), Some(date("2026-12-20"))),
            Some(monday)
        );
        let tuesday_night = at("2026-12-23T02:00:00Z");
        assert_eq!(policy.due(tuesday_night, Some(monday)), None);
        assert_eq!(
            policy.next(tuesday_night, Some(monday)),
            next("2026-12-23T22:00")
        );
        // From Friday night the forecast crosses the weekend.
        let friday_night = at("2026-12-26T02:00:00Z");
        assert_eq!(
            policy.next(friday_night, Some(date("2026-12-25"))),
            next("2026-12-28T22:00")
        );
        assert_eq!(
            weekly(&["friday"]).next(friday_night, Some(date("2026-12-25"))),
            next("2027-01-01T22:00")
        );
    }

    #[test]
    fn a_computer_that_was_off_makes_one_backup_when_it_is_on_again() {
        use elzevir_panel::DailyRun;
        let at = |s: &str| s.parse::<jiff::Timestamp>().unwrap();
        let date = |s: &str| s.parse::<jiff::civil::Date>().unwrap();
        let every = weekly(&[]);
        // The desk closes at 18:00 and the computer is off at 22:00.
        let morning = at("2026-12-22T11:00:00Z");
        let claim = every.due(morning, Some(date("2026-12-20")));
        assert_eq!(claim, Some(date("2026-12-21")));
        assert_eq!(
            every.next(morning, Some(date("2026-12-20"))),
            Some(DailyRun::Due)
        );
        assert_eq!(every.due(morning, claim), None);
        // A closed month still gives one backup, for the latest missed day.
        assert_eq!(
            every.due(morning, Some(date("2026-11-20"))),
            Some(date("2026-12-21"))
        );
        // Friday was missed and Monday finds it.
        assert_eq!(
            weekly(&["friday"]).due(at("2026-12-21T11:00:00Z"), Some(date("2026-12-11"))),
            Some(date("2026-12-18"))
        );
        // A schedule that never ran starts today and makes up for nothing.
        assert_eq!(every.due(morning, None), None);
        let start = every.daily.as_ref().unwrap().start(morning);
        assert_eq!(start, Some(date("2026-12-21")));
        assert_eq!(every.due(morning, start), None);
        assert!(every.due(at("2026-12-23T01:00:00Z"), start).is_some());
    }

    #[test]
    fn days_are_written_only_when_chosen_and_an_empty_or_unknown_list_is_refused() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("operations.toml");
        save(directory.path(), &weekly(&[])).unwrap();
        assert!(!std::fs::read_to_string(&path).unwrap().contains("\ndays ="));
        assert!(
            load(directory.path())
                .unwrap()
                .daily
                .unwrap()
                .days
                .is_every()
        );
        let chosen = weekly(&["monday", "friday"]);
        save(directory.path(), &chosen).unwrap();
        assert_eq!(load(directory.path()).unwrap().daily, chosen.daily);
        for days in [
            "[]",
            "[\"sexta\"]",
            "[\"friday\", \"friday\"]",
            "\"friday\"",
        ] {
            let source =
                format!("[daily]\nhour = 22\nminute = 0\ntime_zone = \"UTC\"\ndays = {days}\n");
            std::fs::write(&path, source).unwrap();
            assert!(load(directory.path()).is_err(), "{days}");
        }
    }

    #[test]
    fn invalid_policy_does_not_replace_the_previous_file() {
        let directory = tempfile::tempdir().unwrap();
        save(directory.path(), &Policy::default()).unwrap();
        assert!(
            save(
                directory.path(),
                &Policy {
                    keep: 0,
                    daily: None,
                    ..Policy::default()
                }
            )
            .is_err()
        );
        assert_eq!(load(directory.path()).unwrap().keep, 7);
    }

    #[test]
    fn previous_copy_retention_is_typed_bounded_and_defaults_for_older_files() {
        let directory = tempfile::tempdir().unwrap();
        // A file written before the key existed keeps the default of 30 days.
        std::fs::write(directory.path().join("operations.toml"), "keep = 5\n").unwrap();
        let policy = load(directory.path()).unwrap();
        assert_eq!((policy.keep, policy.previous_copy_days), (5, 30));
        for days in [0, 366] {
            let refused = Policy {
                previous_copy_days: days,
                ..Policy::default()
            };
            assert_eq!(
                save(directory.path(), &refused).unwrap_err(),
                "previous copy retention must be between 1 and 365 days"
            );
        }
        let chosen = Policy {
            previous_copy_days: 90,
            ..Policy::default()
        };
        save(directory.path(), &chosen).unwrap();
        assert_eq!(load(directory.path()).unwrap().previous_copy_days, 90);
        std::fs::write(
            directory.path().join("operations.toml"),
            "previous_copy_days = \"thirty\"\n",
        )
        .unwrap();
        assert!(load(directory.path()).is_err());
    }
}
