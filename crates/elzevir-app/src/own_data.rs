// SPDX-License-Identifier: GPL-3.0-or-later
//! What the OPAC's Privacy page reads from the patron's own data export
//! (docs/specs/opac/patron-account.md, items 65 and 67).
//!
//! The page counts what the export holds instead of keeping a list of its own, so a table
//! of patron data that the export starts to carry shows on the page with no change here.

use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde_json::Value;

/// The sections of the export (docs/specs/circulation/lgpd.md, item 9), in the order the
/// page lists them: the record, then what the patron does at the desk and on the OPAC,
/// then what the library keeps around it. A section the export gains and this list does
/// not name is listed after these, so nothing the export holds goes unsaid.
pub const SECTIONS: &[&str] = &[
    "patron",
    "additional_fields",
    "former_cards",
    "loans",
    "loan_notes",
    "returned_loans",
    "last_borrower_of",
    "return_claims",
    "offline_lines",
    "discharges",
    "holds",
    "ended_holds",
    "bookings",
    "ended_bookings",
    "account_lines",
    "account_offsets",
    "restrictions",
    "notices",
    "notice_items",
    "notice_suggestions",
    "notice_serial_issues",
    "notice_cancelled_holds",
    "notice_payments",
    "notice_payment_lines",
    "notice_placed_holds",
    "notice_loan_notes",
    "notice_requests",
    "notice_bookings",
    "notice_works",
    "message_preferences",
    "telegram_links",
    "sign_in_links",
    "system_access",
    "system_requests",
    "sent_works",
    "suggestions",
    "interlibrary_requests",
    "article_copies",
    "home_delivery",
    "home_delivery_visits",
    "home_delivery_helper",
    "record_reports",
    "page_problems",
    "messages",
    "batches",
    "lists",
    "serial_alerts",
    "routing_lists",
    "card_batches",
    "report_results",
    "guarantors",
    "guarantees",
    "detail_request",
    "erasure_request",
    "policy_consent",
    "kept_searches_since",
    "kept_searches",
    "donor",
    "password_recovery",
    "origins",
    "record_access",
];

/// The key of the export that names its shape, not data about the patron.
const FORMAT: &str = "format";

/// A section of the export that holds something about the patron (item 65).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptSection {
    /// The export's key, such as `returned_loans`.
    pub key: String,
    /// How many rows it holds; the record itself counts as one.
    pub rows: usize,
}

/// The rows of one value of the export: a list counts its entries, an object (the record)
/// counts as one, and anything empty as none.
fn rows(value: &Value) -> usize {
    match value {
        Value::Array(entries) => entries.len(),
        Value::Object(fields) => usize::from(!fields.is_empty()),
        Value::Null => 0,
        Value::Bool(_) | Value::Number(_) | Value::String(_) => 1,
    }
}

/// The sections of `document` that hold something, in the order of [`SECTIONS`], then any
/// other key of the document in its own order (item 65).
#[must_use]
pub fn kept(document: &Value) -> Vec<KeptSection> {
    let Value::Object(sections) = document else {
        return Vec::new();
    };
    let known = SECTIONS
        .iter()
        .filter_map(|key| sections.get_key_value(*key));
    let others = sections
        .iter()
        .filter(|(key, _)| key.as_str() != FORMAT && !SECTIONS.contains(&key.as_str()));
    known
        .chain(others)
        .map(|(key, value)| KeptSection {
            key: key.clone(),
            rows: rows(value),
        })
        .filter(|section| section.rows > 0)
        .collect()
}

/// How often staff opened the record in one month (item 67).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonthOpenings {
    /// The year, in the library's time zone.
    pub year: i16,
    /// The month, 1 to 12.
    pub month: i8,
    /// Openings of the record, its History included (`patrons.view`), openings of the reading
    /// history (`patrons.view_reading_history`), and questions to the assistant about the
    /// patron (`patrons.consult`). Contacts shown count with the opening they came in.
    pub opened: usize,
    /// Times the full ID number was shown (`patrons.reveal_cpf`).
    pub id_number_shown: usize,
    /// Times a field of sensitive data was shown (`patrons.reveal_sensitive`).
    pub sensitive_shown: usize,
    /// Copies of the data staff took (`patrons.export`).
    pub copied: usize,
}

/// The openings of `record_access`, per month in `zone`, the latest month first. An entry
/// without a readable time (none is written so since migration 37) is left out, since it
/// belongs to no month.
#[must_use]
pub fn openings(document: &Value, zone: &TimeZone) -> Vec<MonthOpenings> {
    let mut months: Vec<MonthOpenings> = Vec::new();
    let entries = document
        .get("record_access")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    for entry in entries {
        let Some(at) = entry
            .get("at")
            .and_then(Value::as_str)
            .and_then(|at| at.parse::<Timestamp>().ok())
        else {
            continue;
        };
        let day = at.to_zoned(zone.clone()).date();
        let same = |month: &MonthOpenings| month.year == day.year() && month.month == day.month();
        if !months.iter().any(same) {
            months.push(MonthOpenings {
                year: day.year(),
                month: day.month(),
                opened: 0,
                id_number_shown: 0,
                sensitive_shown: 0,
                copied: 0,
            });
        }
        let Some(month) = months.iter_mut().find(|month| same(month)) else {
            continue;
        };
        match entry.get("kind").and_then(Value::as_str) {
            Some(
                "patrons.view"
                | "patrons.view_listed"
                | "patrons.view_reading_history"
                | "patrons.consult"
                | "submissions.open",
            ) => {
                month.opened += 1;
            }
            Some("patrons.reveal_cpf") => month.id_number_shown += 1,
            Some("patrons.reveal_sensitive") => month.sensitive_shown += 1,
            Some("patrons.export") => month.copied += 1,
            _ => {}
        }
    }
    months.sort_by_key(|month| std::cmp::Reverse((month.year, month.month)));
    months
}

/// The fields of `document` with sensitive data, and what the library needs each one for
/// (docs/specs/circulation/patron-attributes.md, item 27).
#[must_use]
pub fn purposes(document: &Value) -> Vec<(String, String)> {
    let values = document
        .get("additional_fields")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    let mut purposes = Vec::new();
    for value in values {
        let text = |key: &str| Some(value.get(key)?.as_str()?.to_owned());
        if let Some(purpose) = text("field").zip(text("purpose"))
            && !purposes.contains(&purpose)
        {
            purposes.push(purpose);
        }
    }
    purposes
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sections_with_something_are_counted_in_the_page_order() {
        let document = json!({
            "format": "elzevir-patron-export/1",
            "loans": [{"id": 1}, {"id": 2}],
            "holds": [],
            "patron": {"surname": "Silva"},
            "a_new_table": [{"id": 9}],
        });
        let kept = kept(&document);
        let shown: Vec<_> = kept
            .iter()
            .map(|section| (section.key.as_str(), section.rows))
            .collect();
        assert_eq!(shown, [("patron", 1), ("loans", 2), ("a_new_table", 1)]);
    }

    #[test]
    fn openings_are_counted_per_month_in_the_library_zone() {
        let zone = TimeZone::get("America/Sao_Paulo").unwrap();
        let document = json!({"record_access": [
            {"at": "2026-11-30T12:00:00Z", "kind": "patrons.view"},
            // Still 30 November in São Paulo.
            {"at": "2026-12-01T02:00:00Z", "kind": "patrons.reveal_cpf"},
            {"at": "2026-12-02T15:00:00Z", "kind": "patrons.view"},
            {"at": "2026-12-03T15:00:00Z", "kind": "patrons.export"},
            {"at": null, "kind": "patrons.view"},
        ]});
        assert_eq!(
            openings(&document, &zone),
            [
                MonthOpenings {
                    year: 2026,
                    month: 12,
                    opened: 1,
                    id_number_shown: 0,
                    sensitive_shown: 0,
                    copied: 1,
                },
                MonthOpenings {
                    year: 2026,
                    month: 11,
                    opened: 1,
                    id_number_shown: 1,
                    sensitive_shown: 0,
                    copied: 0,
                },
            ]
        );
        assert!(openings(&json!({}), &zone).is_empty());
    }
}
