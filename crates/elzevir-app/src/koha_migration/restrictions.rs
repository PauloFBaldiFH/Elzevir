// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's restrictions and their types, `borrower_debarments` and `restriction_types`
//! (docs/specs/migration/koha-patrons.md, items 14 to 15a).

use std::collections::BTreeMap;

use elzevir_domain::suspension::RestrictionKind;
use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;

use super::dump::Row;
use super::{KohaPlan, KohaRestriction, KohaRestrictionKind, date, number, text};
use crate::restrictions::{MAX_REASON_CHARS, MAX_TYPE_CHARS};

/// Koha's type for a restriction the staff placed without choosing another.
const MANUAL: &str = "MANUAL";

/// Koha's type for the one a discharge placed.
const DISCHARGE: &str = "DISCHARGE";

/// Koha's restriction types, by code.
#[derive(Debug, Default)]
pub(super) struct RestrictionTypes {
    names: BTreeMap<String, String>,
    /// The names of the ones the library made, for the register.
    pub(super) made: Vec<String>,
}

impl RestrictionTypes {
    /// Item 14a. `MANUAL` is Koha's own although `is_system` says otherwise, and a
    /// restriction without a type says the same here.
    pub(super) fn read(rows: &[Row]) -> Self {
        let mut types = Self::default();
        for row in rows {
            let Some(code) = text(row, "code").filter(|code| code != MANUAL) else {
                continue;
            };
            let name = text(row, "display_text").unwrap_or_else(|| code.clone());
            let name = cut(name.trim(), MAX_TYPE_CHARS).to_owned();
            if number(text(row, "is_system").as_deref()).unwrap_or_default() == 0 {
                types.made.push(name.clone());
            }
            types.names.insert(code, name);
        }
        types
    }

    /// The name on a restriction of the type `code`; none for a manual one.
    fn name(&self, code: Option<&str>) -> Option<String> {
        let code = code.filter(|code| *code != MANUAL)?;
        Some(self.names.get(code).cloned().unwrap_or_else(|| {
            // A dump without the types still says which one it was.
            cut(code, MAX_TYPE_CHARS).to_owned()
        }))
    }
}

/// `text` within `most` characters.
fn cut(text: &str, most: usize) -> &str {
    text.char_indices()
        .nth(most)
        .map_or(text, |(end, _)| text.get(..end).unwrap_or(text))
}

/// The restrictions still holding on `today`, by patron: one of each rule (item 15), then
/// each one the staff placed, in the order they were created (item 14).
pub(super) fn read(
    rows: &[Row],
    types: &RestrictionTypes,
    today: Date,
    zone: &TimeZone,
    plan: &mut KohaPlan,
) -> BTreeMap<u64, Vec<KohaRestriction>> {
    // Per patron and rule: the end (`None` without one) and the earliest creation.
    let mut rules: BTreeMap<(u64, RestrictionKind), (Option<Date>, DateTime)> = BTreeMap::new();
    let mut placed: Vec<(u64, DateTime, KohaRestriction)> = Vec::new();
    let midnight = today.to_datetime(jiff::civil::Time::midnight());
    let in_zone = |at: DateTime| {
        at.to_zoned(zone.clone())
            .map_or_else(|_| at.to_string(), |at| at.to_string())
    };
    for row in rows {
        let Some(patron) = number(text(row, "borrowernumber").as_deref()) else {
            continue;
        };
        // Koha: `9999-12-31` is a restriction without end.
        let expires = date(text(row, "expiration").as_deref()).filter(|day| day.year() < 9999);
        if expires.is_some_and(|day| day < today) {
            plan.ended_restrictions += 1;
            continue;
        }
        // A `TIMESTAMP`, in UTC in the dump (circulation::zoned_from_utc).
        let created = text(row, "created")
            .and_then(|at| at.parse::<DateTime>().ok())
            .and_then(|at| at.to_zoned(TimeZone::UTC).ok())
            .map_or(midnight, |at| at.with_time_zone(zone.clone()).datetime());
        let code = text(row, "type");
        let Some(rule) = code.as_deref().and_then(RestrictionKind::from_name) else {
            let comment = text(row, "comment");
            let kept = comment
                .as_deref()
                .map(|comment| cut(comment.trim(), MAX_REASON_CHARS))
                .filter(|comment| !comment.is_empty());
            plan.cut_comments += usize::from(
                comment
                    .as_deref()
                    .zip(kept)
                    .is_some_and(|(whole, kept)| whole.trim() != kept),
            );
            placed.push((
                patron,
                created,
                KohaRestriction {
                    kind: KohaRestrictionKind::Manual {
                        type_name: types.name(code.as_deref()),
                        comment: kept.map(str::to_owned),
                    },
                    expires,
                    created_at: in_zone(created),
                    discharge: code.as_deref() == Some(DISCHARGE),
                },
            ));
            continue;
        };
        rules
            .entry((patron, rule))
            .and_modify(|(end, earliest)| {
                // Koha: `UpdateBorrowerDebarmentFlags`; no end wins, else the latest.
                *end = end.zip(expires).map(|(a, b)| a.max(b));
                *earliest = (*earliest).min(created);
            })
            .or_insert((expires, created));
    }
    let mut patrons: BTreeMap<u64, Vec<KohaRestriction>> = BTreeMap::new();
    for ((patron, rule), (expires, created)) in rules {
        patrons.entry(patron).or_default().push(KohaRestriction {
            kind: match rule {
                RestrictionKind::Suspension => KohaRestrictionKind::Suspension,
                RestrictionKind::Overdues => KohaRestrictionKind::Overdues,
                RestrictionKind::FailedNotice => KohaRestrictionKind::FailedNotice,
            },
            expires,
            created_at: in_zone(created),
            discharge: false,
        });
    }
    placed.sort_by_key(|(_, created, _)| *created);
    for (patron, _, restriction) in placed {
        patrons.entry(patron).or_default().push(restriction);
    }
    patrons
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_cut_at_a_character() {
        assert_eq!(cut("ação", 2), "aç");
        assert_eq!(cut("ação", 4), "ação");
        assert_eq!(cut("", 4), "");
    }
}
