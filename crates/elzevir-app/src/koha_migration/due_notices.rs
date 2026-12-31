// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's message preferences (`borrower_message_preferences`,
//! `borrower_message_transport_preferences` and `message_attributes`) for the migration
//! (docs/specs/circulation/due-notices.md, item 16; docs/specs/circulation/automatic-renewal.md,
//! item 18; docs/specs/circulation/message-preferences.md, item 9).

use std::collections::{BTreeMap, BTreeSet};

use elzevir_domain::due_notice::{
    AdvanceNotice, DueNotice, DueNotices, MAX_DAYS_BEFORE, Transports,
};
use serde::{Deserialize, Serialize};

use super::dump::{Row, Table};
use super::{KohaPlan, number, text};

/// What reading the preferences left out; counts only.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DueNoticesRead {
    /// Patrons with a preference that came.
    pub patrons: usize,
    /// Categories with a preference that came.
    pub categories: usize,
    /// Preferences only by phone (`phone` or `itiva`), which the Elzevir does not have.
    pub phone_only: usize,
    /// Patrons among them, who get none of these messages after the switch.
    pub patrons_phone_only: usize,
    /// Preferences Koha never sends: no transport, or days before outside 1 to 30.
    pub never_sent: usize,
}

/// Which message a `message_name` is.
#[derive(Clone, Copy)]
enum Message {
    Advance,
    Due,
    Renewal,
    Hold,
    Checkout,
    Checkin,
    Expiry,
    HoldReminder,
    Request,
    Recall,
}

/// The owner of a preference row.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Owner {
    Patron(u64),
    Category(String),
}

/// The message each attribute of Koha is about, by its id.
fn messages(attributes: &[Row]) -> BTreeMap<String, Message> {
    attributes
        .iter()
        .filter_map(|row| {
            let message = match text(row, "message_name")?.as_str() {
                "Advance_Notice" => Message::Advance,
                "Item_Due" => Message::Due,
                "Auto_Renewals" => Message::Renewal,
                "Hold_Filled" => Message::Hold,
                "Item_Checkout" => Message::Checkout,
                "Item_Check_in" => Message::Checkin,
                "Patron_Expiry" => Message::Expiry,
                "Hold_Reminder" => Message::HoldReminder,
                "Ill_ready" | "Ill_unavailable" | "Ill_update" => Message::Request,
                "Recall_Requested" => Message::Recall,
                _ => return None,
            };
            Some((text(row, "message_attribute_id")?, message))
        })
        .collect()
}

/// The one message about requests to other libraries, which stands for the three of Koha: any
/// of them brings it, by each way one of them goes.
fn about_requests(kept: Option<DueNotice>, by: Transports) -> DueNotice {
    let kept = kept.map(|kept| kept.by);
    DueNotice {
        digest: false,
        by: Transports {
            email: by.email || kept.is_some_and(|kept| kept.email),
            sms: by.sms || kept.is_some_and(|kept| kept.sms),
        },
    }
}

/// Gives each migrated patron and category Koha's preferences, by e-mail and SMS: a
/// preference by phone only is counted, not brought.
///
/// Koha: `C4::Members::Messaging::GetMessagingPreferences`, as `advance_notices.pl` reads it.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let rows = |table| tables.get(&table).map_or(&[][..], Vec::as_slice);
    let messages = messages(rows(Table::MessageAttributes));
    let mut transports: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for row in rows(Table::MessageTransports) {
        if let (Some(id), Some(transport)) = (
            text(row, "borrower_message_preference_id"),
            text(row, "message_transport_type"),
        ) {
            transports.entry(id).or_default().insert(transport);
        }
    }
    let mut wanted: BTreeMap<Owner, DueNotices> = BTreeMap::new();
    let mut phone_only = BTreeSet::new();
    let mut asked_requests = false;
    let mut asked_recalls = false;
    for row in rows(Table::MessagePreferences) {
        let Some(message) = text(row, "message_attribute_id").and_then(|id| messages.get(&id))
        else {
            continue;
        };
        let owner = match (
            number(text(row, "borrowernumber").as_deref()),
            text(row, "categorycode"),
        ) {
            (Some(patron), _) => Owner::Patron(patron),
            (None, Some(category)) => Owner::Category(category),
            (None, None) => continue,
        };
        let by = text(row, "borrower_message_preference_id")
            .and_then(|id| transports.get(&id))
            .cloned()
            .unwrap_or_default();
        let digest = text(row, "wants_digest").as_deref() == Some("1");
        let days = text(row, "days_in_advance")
            .and_then(|days| days.parse::<u8>().ok())
            .filter(|days| (1..=MAX_DAYS_BEFORE).contains(days));
        // Koha sends nothing without a transport, and `advance_notices.pl -m 30` reaches
        // no further than 30 days; day 0 is the due notice's.
        if by.is_empty() || matches!((message, days), (Message::Advance, None)) {
            plan.due_notices_read.never_sent += 1;
            continue;
        }
        let by = Transports {
            email: by.contains("email"),
            sms: by.contains("sms"),
        };
        if !by.any() {
            plan.due_notices_read.phone_only += 1;
            phone_only.insert(owner);
            continue;
        }
        // Koha has no digest of the checkout, the check-in, the expiry or the reminder
        // (`message_transports`).
        let notice = |digest| Some(DueNotice { digest, by });
        let notices = wanted.entry(owner).or_default();
        match (message, days) {
            (Message::Advance, Some(days)) => {
                notices.advance = Some(AdvanceNotice { days, digest, by });
            }
            (Message::Due, _) => notices.due = notice(digest),
            (Message::Renewal, _) => notices.renewal = notice(digest),
            (Message::Hold, _) => notices.hold = notice(digest),
            (Message::Checkout, _) => notices.checkout = notice(false),
            (Message::Checkin, _) => notices.checkin = notice(false),
            (Message::Expiry, _) => notices.expiry = notice(false),
            (Message::HoldReminder, _) => notices.hold_reminder = notice(false),
            (Message::Request, _) => {
                asked_requests = true;
                notices.request = Some(about_requests(notices.request, by));
            }
            (Message::Recall, _) => {
                asked_recalls = true;
                notices.recall = notice(false);
            }
            (Message::Advance, None) => {}
        }
    }
    // Koha sends the suggestion letters by e-mail to every reader, with no preference
    // (`C4::Suggestions::ModSuggestion`), so everyone gets that message by e-mail
    // (docs/specs/acquisitions/suggestions.md, item 24).
    let suggestion = Some(DueNotice::email(false));
    // So does it send the new-issue alerts to whoever asked (`C4::Letters::SendAlerts`;
    // docs/specs/serials/history-and-alerts.md, item 28).
    let serial = Some(DueNotice::email(false));
    // A Koha where nobody chose the messages of a request to another library never used them,
    // so everyone starts with them, as in a new library
    // (docs/specs/circulation/interlibrary-loan.md, item 60).
    let request = (!asked_requests).then(|| DueNotice::email(false));
    // The same of the message that a loan was asked back (docs/specs/circulation/recall.md,
    // item 28).
    let recall = (!asked_recalls).then(|| DueNotice::email(false));
    for category in &mut plan.categories {
        if let Some(notices) = wanted.get(&Owner::Category(category.code.clone())) {
            category.due_notices = *notices;
            plan.due_notices_read.categories += 1;
        }
        category.due_notices.suggestion = suggestion;
        category.due_notices.serial = serial;
        category.due_notices.request = category.due_notices.request.or(request);
        category.due_notices.recall = category.due_notices.recall.or(recall);
    }
    for patron in &mut plan.patrons {
        let owner = Owner::Patron(patron.borrowernumber);
        if let Some(notices) = wanted.get(&owner) {
            patron.due_notices = *notices;
            plan.due_notices_read.patrons += 1;
        } else if phone_only.contains(&owner) {
            plan.due_notices_read.patrons_phone_only += 1;
        }
        patron.due_notices.suggestion = suggestion;
        patron.due_notices.serial = serial;
        patron.due_notices.request = patron.due_notices.request.or(request);
        patron.due_notices.recall = patron.due_notices.recall.or(recall);
    }
}
