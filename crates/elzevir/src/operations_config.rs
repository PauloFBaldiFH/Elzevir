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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Daily {
    pub hour: u8,
    pub minute: u8,
    pub time_zone: String,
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
        for _ in 0..2 {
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
    pub(crate) fn due(
        &self,
        now: jiff::Timestamp,
        last: Option<jiff::civil::Date>,
    ) -> Option<jiff::civil::Date> {
        let daily = self.daily.as_ref()?;
        // Validation is repeated at the load boundary; unavailable zones suppress work.
        let zone = jiff::tz::TimeZone::get(&daily.time_zone).ok()?;
        let local = now.to_zoned(zone);
        let date = local.date();
        let time = (local.hour(), local.minute());
        (last.is_none_or(|last| date > last)
            && time
                >= (
                    i8::try_from(daily.hour).ok()?,
                    i8::try_from(daily.minute).ok()?,
                ))
            .then_some(date)
    }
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
