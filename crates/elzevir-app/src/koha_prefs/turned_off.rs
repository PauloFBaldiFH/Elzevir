// SPDX-License-Identifier: GPL-3.0-or-later
//! The two runs that erase patrons or charge for Items by themselves, which come from Koha
//! turned off (docs/specs/migration/koha-preferences.md, item 4a).

use super::{Off, Section, Setting, Values};

/// The runs Koha had a period for that come turned off, because the first day of the server
/// would already erase patrons or charge for Items (koha-preferences.md, item 4a).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TurnedOff {
    /// The anonymization of expired patrons.
    pub anonymization: Option<ExpiredPatrons>,
    /// The days past due after which an Item is declared lost
    /// (`DefaultLongOverdueDays`).
    pub long_overdue: Option<u32>,
}

/// When Koha anonymized the patrons whose enrolment ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExpiredPatrons {
    /// `PatronAnonymizeDelay`.
    pub after: u32,
    /// `LockExpiredDelay`, which locks the account first; `None` when it is empty, and then
    /// Koha locks, and so anonymizes, nobody for being expired.
    pub locked_after: Option<u32>,
}

impl ExpiredPatrons {
    /// The days after the end of the enrolment at which Koha has both locked and may
    /// anonymize a patron.
    ///
    /// Koha: `Koha::Patrons::search_anonymize_candidates` with `locked`, and
    /// `cleanup_database.pl`.
    #[must_use]
    pub fn days(self) -> u32 {
        self.after.max(self.locked_after.unwrap_or(0))
    }
}

/// Why the loss of long overdue Items comes turned off.
const LONG_OVERDUE_OFF: &str = "Koha had these values, and this copy does not say whether \
     longoverdue.pl was on a schedule there. While this is off, no Item becomes lost by \
     itself. On, the run declares lost, and charges, every Item already that late within an \
     hour of the server's start. To turn it on, take the # off each line below.";

/// Why the anonymization of expired patrons comes turned off.
const ANONYMIZATION_OFF: &str = "Koha anonymized expired patrons, but only the ones it had \
     locked, and Elzevir looks only at the days. While this is off, nobody is anonymized for \
     being expired. On, the run erases the name and the contacts of every patron already past \
     the period within a minute of the server's start, and nothing brings them back. To turn \
     it on, take the # off the line below.";

/// `[circulation.long_overdue]`, turned off, when Koha's cron job would run without `--lost`
/// (item 4a).
///
/// Koha: `misc/cronjobs/longoverdue.pl`, which charges only when the charge value equals
/// the lost value.
pub(super) fn long_overdue(values: &mut Values) -> Option<(u32, Section)> {
    let days = values.get("DefaultLongOverdueDays").trim();
    let lost = values.get("DefaultLongOverdueLostValue");
    let days: u32 = days.parse().ok()?;
    let lost_status: i64 = lost.trim().parse().ok().filter(|status| *status > 0)?;
    let charge = values.get("DefaultLongOverdueChargeValue") == lost;
    values.turn_off("DefaultLongOverdueDays");
    values.turn_off("DefaultLongOverdueLostValue");
    values.turn_off("DefaultLongOverdueChargeValue");
    let mut settings = vec![
        ("days", Setting::Integer(i64::from(days))),
        ("lost_status", Setting::Integer(lost_status)),
        ("charge", Setting::Boolean(charge)),
    ];
    let skipped: Result<Vec<i64>, _> = values
        .get("DefaultLongOverdueSkipLostStatuses")
        .split(',')
        .map(str::trim)
        .filter(|status| !status.is_empty())
        .map(str::parse)
        .collect();
    // A status that is no number is left for review with the other preferences.
    if let Ok(skipped) = skipped {
        values.turn_off("DefaultLongOverdueSkipLostStatuses");
        if !skipped.is_empty() {
            settings.push(("skip_lost_statuses", Setting::Integers(skipped)));
        }
    }
    let mut section = Section::new("circulation.long_overdue", Vec::new());
    section.off = Some(Off {
        why: LONG_OVERDUE_OFF,
        settings,
    });
    Some((days, section))
}

/// `[privacy]`: when expired patrons are anonymized, turned off (item 4a), and the public
/// page with the library's policy (docs/specs/opac/privacy-policy-consent.md, item 12). A
/// value the field does not take stays for review.
pub(super) fn privacy(values: &mut Values) -> (Option<ExpiredPatrons>, Option<Section>) {
    let mut settings = Vec::new();
    let days = |values: &Values, name| values.get(name).trim().parse::<u32>().ok();
    let expired = days(values, "PatronAnonymizeDelay").map(|after| ExpiredPatrons {
        after,
        locked_after: days(values, "LockExpiredDelay"),
    });
    let off = expired.map(|expired| {
        values.turn_off("PatronAnonymizeDelay");
        let days = Setting::Integer(i64::from(expired.days()));
        Off {
            why: ANONYMIZATION_OFF,
            settings: vec![("anonymize_expired_days", days)],
        }
    });
    let url = values.get("PrivacyPolicyURL").trim().to_owned();
    if crate::policy_answers::is_policy_url(&url) {
        values.place("PrivacyPolicyURL");
        settings.push(("policy_url", Setting::Text(url)));
    }
    let section = (!settings.is_empty() || off.is_some()).then(|| Section {
        off,
        ..Section::new("privacy", settings)
    });
    (expired, section)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{preferences, table};
    use super::*;
    use crate::koha_prefs::{PreferenceFate, PrefsConfig, prefs_config};

    /// What the configuration says once the library takes the `#` off the settings that came
    /// turned off.
    fn turned_on(config: &PrefsConfig) -> toml::Table {
        let on: Vec<&str> = config
            .toml
            .lines()
            .map(|line| {
                line.strip_prefix("# ")
                    .filter(|rest| rest.starts_with('[') || rest.contains(" = "))
                    .unwrap_or(line)
            })
            .collect();
        table(&on.join("\n"))
    }

    #[test]
    fn the_runs_that_erase_patrons_or_charge_for_items_come_turned_off() {
        for (anonymize, lock, days) in [
            ("365", "", Some(365)),
            // Koha waits for the lock, which comes later.
            ("0", "1095", Some(1095)),
            ("730", "365", Some(730)),
            ("0", "", Some(0)),
            ("", "365", None),
        ] {
            let config = prefs_config(&preferences(&[
                ("PatronAnonymizeDelay", anonymize),
                ("LockExpiredDelay", lock),
                ("PrivacyPolicyURL", "https://example.org/privacy"),
            ]));
            let privacy = &table(&config.toml)["privacy"];
            assert_eq!(privacy["policy_url"], "https://example.org/privacy".into());
            assert!(privacy.get("anonymize_expired_days").is_none());
            let on = turned_on(&config);
            let written = on["privacy"].get("anonymize_expired_days");
            assert_eq!(written.cloned(), days.map(|days: i64| days.into()));
            assert_eq!(
                config
                    .report
                    .turned_off
                    .anonymization
                    .map(ExpiredPatrons::days),
                days.map(|days| u32::try_from(days).unwrap())
            );
        }
        let config = prefs_config(&preferences(&[
            ("DefaultLongOverdueDays", "30"),
            ("DefaultLongOverdueLostValue", "2"),
            ("DefaultLongOverdueSkipLostStatuses", "3, 4"),
            ("DefaultLongOverdueChargeValue", "2"),
        ]));
        assert!(table(&config.toml).is_empty(), "{}", config.toml);
        assert_eq!(
            turned_on(&config)["circulation"]["long_overdue"],
            table("days = 30\nlost_status = 2\ncharge = true\nskip_lost_statuses = [3, 4]").into()
        );
        assert_eq!(config.report.turned_off.long_overdue, Some(30));
        // Each is told apart from what has its effect.
        assert!(config.report.placed.is_empty());
        assert!(config.report.legacy.is_empty());
        assert_eq!(config.report.lines.len(), 4);
        assert!(config.report.lines.iter().all(|line| {
            matches!(&line.fate, PreferenceFate::TurnedOff(field)
                     if field.starts_with("[circulation.long_overdue]"))
        }));
    }

    #[test]
    fn koha_charges_only_at_the_same_lost_value() {
        let config = prefs_config(&preferences(&[
            ("DefaultLongOverdueDays", "30"),
            ("DefaultLongOverdueLostValue", "1"),
            ("DefaultLongOverdueChargeValue", "2"),
        ]));
        assert_eq!(
            turned_on(&config)["circulation"]["long_overdue"]["charge"],
            false.into()
        );
    }
}
