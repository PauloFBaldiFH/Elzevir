// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's `patron_consent`: what each patron answered to the library's privacy policy
//! (docs/specs/opac/privacy-policy-consent.md, item 13).

use std::collections::BTreeMap;

use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

use super::{Row, number, text};

/// The type of the answer to the privacy policy; a plugin may add others, which stay.
pub(crate) const PRIVACY_POLICY: &str = "GDPR_PROCESSING";

/// The answer of a migrated patron.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaPolicyAnswer {
    /// Whether the patron accepted (`given_on`) or refused (`refused_on`).
    pub accepted: bool,
    /// When they answered.
    pub answered_at: Timestamp,
}

/// The answers by `borrowernumber`, the latest of each patron. A row without a day is a
/// question nobody answered.
///
/// Koha: `opac/opac-patron-consent.pl` (one day filled, the other emptied, both in the
/// library's time)
pub(super) fn read(rows: &[Row], zone: &TimeZone) -> BTreeMap<u64, KohaPolicyAnswer> {
    let moment = |row: &Row, column| {
        let at: DateTime = text(row, column)?.parse().ok()?;
        Some(at.to_zoned(zone.clone()).ok()?.timestamp())
    };
    let mut answers: BTreeMap<u64, KohaPolicyAnswer> = BTreeMap::new();
    for row in rows {
        if text(row, "type").as_deref() != Some(PRIVACY_POLICY) {
            continue;
        }
        let Some(patron) = number(text(row, "borrowernumber").as_deref()) else {
            continue;
        };
        for (column, accepted) in [("given_on", true), ("refused_on", false)] {
            let Some(answered_at) = moment(row, column) else {
                continue;
            };
            let answer = KohaPolicyAnswer {
                accepted,
                answered_at,
            };
            answers
                .entry(patron)
                .and_modify(|known| {
                    if answered_at >= known.answered_at {
                        *known = answer;
                    }
                })
                .or_insert(answer);
        }
    }
    answers
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(patron: &str, kind: &str, given: Option<&str>, refused: Option<&str>) -> Row {
        let cell = |value: &str| Some(value.as_bytes().to_vec());
        vec![
            ("borrowernumber", cell(patron)),
            ("type", cell(kind)),
            ("given_on", given.and_then(cell)),
            ("refused_on", refused.and_then(cell)),
        ]
    }

    #[test]
    fn the_latest_answer_to_the_privacy_policy_is_read_in_the_librarys_time() {
        let zone = TimeZone::get("America/Bahia").unwrap();
        let answers = read(
            &[
                row("1", PRIVACY_POLICY, Some("2026-03-01 10:00:00"), None),
                row("2", PRIVACY_POLICY, None, Some("2026-03-02 09:30:00")),
                // Twice the same patron: the later row stands.
                row("3", PRIVACY_POLICY, None, Some("2026-05-01 08:00:00")),
                row("3", PRIVACY_POLICY, Some("2026-04-01 08:00:00"), None),
                // Never answered, of a plugin, and a day that is none.
                row("4", PRIVACY_POLICY, None, None),
                row("5", "NEWSLETTER", Some("2026-03-01 10:00:00"), None),
                row("6", PRIVACY_POLICY, Some("0000-00-00 00:00:00"), None),
            ],
            &zone,
        );
        let answer = |accepted, at: &str| KohaPolicyAnswer {
            accepted,
            answered_at: at.parse().unwrap(),
        };
        assert_eq!(
            answers,
            BTreeMap::from([
                (1, answer(true, "2026-03-01T13:00:00Z")),
                (2, answer(false, "2026-03-02T12:30:00Z")),
                (3, answer(false, "2026-05-01T11:00:00Z")),
            ])
        );
    }
}
