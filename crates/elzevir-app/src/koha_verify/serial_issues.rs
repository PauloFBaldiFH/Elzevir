// SPDX-License-Identifier: GPL-3.0-or-later
//! The serial issues, their Items, histories, alerts and the serials permissions, by Koha
//! number (docs/specs/migration/koha-verification.md, items 23 to 27), each compared with
//! what the switch's own reading gives.

use std::collections::{BTreeMap, BTreeSet};

use jiff::civil::Date;

use super::serials::{SerialCause, SerialPart};
use super::{Cause, Footprint, Table, TableCheck, Unexplained, extras, sorted};
use crate::koha_migration::{IssueLeftOut, KohaIssue, KohaIssues, KohaPlan};
use crate::staff::Permission;

/// A serial issue as the Elzevir holds it under a Koha number.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FoundIssue {
    /// Its subscription's Koha number.
    pub subscription: Option<String>,
    /// Its state, as stored.
    pub state: String,
    /// Its number as typed.
    pub number: Option<String>,
    /// Its planned date.
    pub planned: Option<Date>,
    /// Its published date.
    pub published: Option<Date>,
    /// How many times it was claimed.
    pub claims: u32,
    /// The day of its last claim.
    pub claimed_on: Option<Date>,
    /// Its Items: their `itemnumber`, or `#` and the Elzevir id for one without.
    pub items: Vec<String>,
}

/// A subscription's history as the Elzevir holds it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FoundHistory {
    /// The received list.
    pub received: String,
    /// The missing list.
    pub missing: String,
    /// The history's start date.
    pub start: Option<Date>,
    /// The history's end date.
    pub end: Option<Date>,
    /// The staff note.
    pub staff_note: Option<String>,
    /// The note shown in the OPAC.
    pub public_note: Option<String>,
}

/// The permissions the serials sub-permissions of Koha give (item 27).
const SERIAL_PERMISSIONS: [(Permission, &str); 9] = [
    (Permission::SerialSettings, "serials"),
    (Permission::CreateSubscriptions, "create_subscription"),
    (Permission::EditSubscriptions, "edit_subscription"),
    (Permission::DeleteSubscriptions, "delete_subscription"),
    (Permission::ReceiveIssues, "receive_serials"),
    (Permission::ClaimIssues, "claim_serials"),
    (Permission::RenewSubscriptions, "renew_subscription"),
    (Permission::CheckExpiry, "check_expiration"),
    (Permission::RoutingLists, "routing"),
];

/// The issues the switch brings, by `serialid`.
fn kept_issues(batch: &[KohaIssues]) -> BTreeMap<String, (String, &KohaIssue)> {
    batch
        .iter()
        .flat_map(|group| {
            group.issues.iter().map(move |issue| {
                (
                    issue.koha_id.to_string(),
                    (group.subscription.to_string(), issue),
                )
            })
        })
        .collect()
}

/// The Koha columns where a switched issue differs from what the switch brings.
fn issue_columns(stored: &FoundIssue, subscription: &str, koha: &KohaIssue) -> Vec<&'static str> {
    [
        (
            "subscriptionid",
            stored.subscription.as_deref() == Some(subscription),
        ),
        ("status", stored.state == koha.state.as_str()),
        ("serialseq", stored.number == koha.number),
        ("planneddate", stored.planned == koha.planned),
        ("publisheddate", stored.published == koha.published),
        ("claims_count", stored.claims == koha.claims),
        ("claimdate", stored.claimed_on == koha.claimed_on),
    ]
    .into_iter()
    .filter_map(|(column, same)| (!same).then_some(column))
    .collect()
}

/// Compares each issue the dump brings with the one under its `serialid`: its
/// subscription, state, number, dates and claims (item 23).
#[must_use]
pub fn issues(plan: &KohaPlan, found: &Footprint) -> TableCheck {
    let mut check = TableCheck::new(Table::Issues);
    let (batch, read) = plan.issues_batch();
    let left: BTreeMap<String, IssueLeftOut> = read
        .left_out
        .iter()
        .map(|(id, why)| (id.to_string(), *why))
        .collect();
    let kept = kept_issues(&batch);
    let mut seen = BTreeSet::new();
    for row in &plan.serials {
        let number = row.id.to_string();
        check.in_dump += 1;
        seen.insert(number.clone());
        let stored = found.issues.get(&number);
        if let Some(why) = left.get(&number) {
            match stored {
                Some(_) => check.differ(&number, Unexplained::Extra),
                None => check.explain(Cause::Serial(SerialCause::Issue(*why)), &number),
            }
            continue;
        }
        let Some((subscription, koha)) = kept.get(&number) else {
            continue;
        };
        let Some(stored) = stored else {
            if found.subscriptions.contains_key(subscription) {
                check.differ(&number, Unexplained::Missing);
            } else {
                let cause = SerialCause::Missing(SerialPart::Subscription);
                check.explain(Cause::Serial(cause), &number);
            }
            continue;
        };
        check.arrived += 1;
        for column in issue_columns(stored, subscription, koha) {
            check.differ(&number, Unexplained::Field(column));
        }
    }
    let seen: BTreeSet<&str> = seen.iter().map(String::as_str).collect();
    extras(&mut check, found.issues.iter(), &seen);
    sorted(check)
}

/// Compares each row of `serialitems` with the Items of the issue under its `serialid`
/// (item 24).
#[must_use]
pub fn issue_items(plan: &KohaPlan, found: &Footprint) -> TableCheck {
    let mut check = TableCheck::new(Table::IssueItems);
    let mut linked = BTreeSet::new();
    let mut in_dump: BTreeSet<(String, String)> = BTreeSet::new();
    for row in &plan.serial_items {
        let (item, serial) = (row.item.to_string(), row.serial.to_string());
        check.in_dump += 1;
        in_dump.insert((serial.clone(), item.clone()));
        let one_item = found.items.get(&item).is_some_and(|items| items.len() == 1);
        let cause = match found.issues.get(&serial) {
            None => Some(SerialCause::Missing(SerialPart::Issue)),
            Some(_) if !one_item => Some(SerialCause::Missing(SerialPart::Item)),
            Some(_) if linked.contains(&item) => Some(SerialCause::LinkedBefore),
            Some(_) => None,
        };
        linked.insert(item.clone());
        if let Some(cause) = cause {
            check.explain(Cause::Serial(cause), &item);
        } else if found
            .issues
            .get(&serial)
            .is_some_and(|issue| issue.items.contains(&item))
        {
            check.arrived += 1;
        } else {
            check.differ(&item, Unexplained::Missing);
        }
    }
    for (serial, issue) in &found.issues {
        for item in &issue.items {
            if !in_dump.contains(&(serial.clone(), item.clone())) {
                check.differ(item, Unexplained::Extra);
            }
        }
    }
    sorted(check)
}

/// Compares each history the dump brings with the one of the subscription under its
/// `subscriptionid` (item 25).
#[must_use]
pub fn histories(plan: &KohaPlan, found: &Footprint) -> TableCheck {
    let mut check = TableCheck::new(Table::Histories);
    let (batch, _) = plan.issues_batch();
    let kept: BTreeMap<String, &KohaIssues> = batch
        .iter()
        .map(|group| (group.subscription.to_string(), group))
        .collect();
    let mut seen = BTreeSet::new();
    for row in &plan.subscription_histories {
        let number = row.subscription.to_string();
        check.in_dump += 1;
        seen.insert(number.clone());
        let stored = found.histories.get(&number);
        let expected = kept.get(&number);
        if !found.subscriptions.contains_key(&number) || expected.is_none() {
            let cause = SerialCause::Missing(SerialPart::Subscription);
            match stored {
                Some(_) => check.differ(&number, Unexplained::Extra),
                None => check.explain(Cause::Serial(cause), &number),
            }
            continue;
        }
        let Some(group) = expected else { continue };
        let empty = group.received.is_empty() && group.missing.is_empty();
        let Some(stored) = stored else {
            if empty && group.history.is_empty() {
                check.explain(Cause::Serial(SerialCause::EmptyHistory), &number);
            } else {
                check.differ(&number, Unexplained::Missing);
            }
            continue;
        };
        check.arrived += 1;
        let history = &group.history;
        for (column, same) in [
            ("recievedlist", stored.received == group.received),
            ("missinglist", stored.missing == group.missing),
            ("histstartdate", stored.start == history.start),
            ("histenddate", stored.end == history.end),
            ("librariannote", stored.staff_note == history.staff_note),
            ("opacnote", stored.public_note == history.public_note),
        ] {
            if !same {
                check.differ(&number, Unexplained::Field(column));
            }
        }
    }
    let seen: BTreeSet<&str> = seen.iter().map(String::as_str).collect();
    extras(&mut check, found.histories.iter(), &seen);
    sorted(check)
}

/// Why an alert of the dump is not in the Elzevir, if it has a cause.
fn alert_cause(
    row: &crate::koha_migration::KohaAlertRow,
    subscription: Option<&String>,
    asked: &BTreeSet<(String, String)>,
    found: &Footprint,
) -> Option<SerialCause> {
    if !matches!(row.kind.as_deref(), None | Some("issue")) {
        return Some(SerialCause::AlertType);
    }
    let Some(patron) = row.borrowernumber.map(|number| number.to_string()) else {
        return Some(SerialCause::AlertWithoutPatron);
    };
    let Some(subscription) = subscription.filter(|id| found.subscriptions.contains_key(*id)) else {
        return Some(SerialCause::Missing(SerialPart::Subscription));
    };
    if asked.contains(&(subscription.clone(), patron.clone())) {
        return Some(SerialCause::RepeatedAlert);
    }
    match found.patrons.get(&patron) {
        None => Some(SerialCause::Missing(SerialPart::Patron)),
        Some(stored) if stored.anonymized => Some(SerialCause::PatronAnonymized),
        Some(_) => None,
    }
}

/// Compares each alert of the dump with the requests of its subscription (item 26).
#[must_use]
pub fn alerts(plan: &KohaPlan, found: &Footprint) -> TableCheck {
    let mut check = TableCheck::new(Table::Alerts);
    let mut rows: Vec<_> = plan.serial_alerts.iter().collect();
    rows.sort_by_key(|row| row.id);
    let mut asked: BTreeSet<(String, String)> = BTreeSet::new();
    for row in rows {
        let number = row.id.to_string();
        check.in_dump += 1;
        let subscription = row
            .external
            .clone()
            .filter(|_| matches!(row.kind.as_deref(), None | Some("issue")));
        if let Some(cause) = alert_cause(row, subscription.as_ref(), &asked, found) {
            check.explain(Cause::Serial(cause), &number);
            continue;
        }
        let (Some(subscription), Some(patron)) = (subscription, row.borrowernumber) else {
            continue;
        };
        let patron = patron.to_string();
        let held = found
            .alerts
            .get(&subscription)
            .is_some_and(|patrons| patrons.contains(&patron));
        asked.insert((subscription, patron));
        if held {
            check.arrived += 1;
        } else {
            check.differ(&number, Unexplained::Missing);
        }
    }
    for (subscription, patrons) in &found.alerts {
        for patron in patrons {
            if !asked.contains(&(subscription.clone(), patron.clone())) {
                check.differ(subscription, Unexplained::ExtraBy("subscriptionid"));
            }
        }
    }
    sorted(check)
}

/// Compares the serials permissions of each staff account the switch brings with the
/// account of the same login, by the Koha patron's `borrowernumber` (item 27).
#[must_use]
pub fn serial_permissions(plan: &KohaPlan, found: &Footprint) -> TableCheck {
    let mut check = TableCheck::new(Table::SerialPermissions);
    for account in &plan.staff_accounts.accounts {
        let number = account.borrowernumber.to_string();
        check.in_dump += 1;
        let Some(stored) = found.staff_permissions.get(&account.login) else {
            check.differ(&number, Unexplained::Missing);
            continue;
        };
        check.arrived += 1;
        for (permission, code) in SERIAL_PERMISSIONS {
            if stored.contains(&permission) != account.permissions.contains(&permission) {
                check.differ(&number, Unexplained::Field(code));
            }
        }
    }
    sorted(check)
}
