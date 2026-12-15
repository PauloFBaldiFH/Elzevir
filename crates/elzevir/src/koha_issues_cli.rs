// SPDX-License-Identifier: GPL-3.0-or-later
//! The serial issues, their Items and the received and missing lists of `migrate-koha` and
//! `switch-from-koha` (docs/specs/serials/receiving.md, item 24).

use std::fmt::Write as _;

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::koha_migration::{IssueLeftOut, IssuesRead, KohaPlan};
use elzevir_app::serial_issues::{IssueCommand, IssueOutput, IssueRefusal};
use elzevir_store::{CommandFailed, ElzevirStore};

/// What the writer did with Koha's issues.
#[derive(Debug, Default)]
pub(crate) struct IssuesMigrated {
    /// Issues written.
    written: usize,
    /// Subscriptions whose issues an earlier switch brought, left as they are.
    again: usize,
    /// Items linked to their issue.
    linked: usize,
    /// Items the switch did not bring, by `itemnumber`.
    unlinked: Vec<u64>,
    /// Subscriptions whose issues did not come, by Koha number, with why.
    refused: Vec<(u64, String)>,
}

/// The issues, one command per subscription, after the subscriptions and the Items
/// (item 24.5).
pub(crate) fn migrate(
    store: &ElzevirStore,
    plan: &KohaPlan,
) -> Result<(IssuesMigrated, IssuesRead), String> {
    let (batch, read) = plan.issues_batch();
    let mut done = IssuesMigrated::default();
    for issues in batch {
        let koha_id = issues.subscription;
        let answer = store
            .submit(WriteCommand::Issues(IssueCommand::MigrateKoha(Box::new(
                issues,
            ))))
            .map_err(|e| e.to_string())?
            .wait();
        match answer {
            Ok(WriteOutput::Issues(IssueOutput::Switched(switched))) => {
                if switched.again {
                    done.again += 1;
                }
                done.written += switched.written;
                done.linked += switched.linked;
                done.unlinked.extend(switched.unlinked);
            }
            Err(CommandFailed::Rejected(WriteRefusal::Issues(
                IssueRefusal::UnknownSubscription,
            ))) => {
                done.refused
                    .push((koha_id, "the subscription did not come".to_owned()));
            }
            Err(CommandFailed::Rejected(WriteRefusal::Issues(why))) => {
                done.refused.push((koha_id, why.to_string()));
            }
            Ok(_) => return Err("unexpected answer from the store".to_owned()),
            Err(e) => return Err(e.to_string()),
        }
    }
    done.unlinked.sort_unstable();
    Ok((done, read))
}

/// Why a Koha issue does not come, as the report says it (item 24.2).
pub(crate) fn left_out(why: IssueLeftOut) -> String {
    match why {
        IssueLeftOut::NoSubscription => "its subscription is not in the dump".to_owned(),
        IssueLeftOut::Deleted => "Koha marked it deleted (state 6)".to_owned(),
        IssueLeftOut::UnknownState(state) => format!("state {state} is not one of Koha's"),
        IssueLeftOut::ExtraExpected => {
            "another expected issue of its subscription is newer".to_owned()
        }
    }
}

/// Koha numbers joined by commas.
fn numbers(numbers: &[u64]) -> String {
    numbers
        .iter()
        .map(u64::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

/// The report on issues: Koha numbers, column names and counts, never notes, texts or
/// patron data (item 24.6).
pub(crate) fn report(done: &IssuesMigrated, read: &IssuesRead) -> String {
    let mut text = format!(
        "serial issues: {} written, {} subscriptions found again from an earlier switch, \
         {} left out; {} Items linked\n",
        done.written,
        done.again,
        read.left_out.len(),
        done.linked,
    );
    // Writing to a String cannot fail.
    for (koha_id, why) in &read.left_out {
        writeln!(text, "serial issue {koha_id} left out: {}", left_out(*why)).unwrap_or_default();
    }
    for (koha_id, why) in &done.refused {
        writeln!(
            text,
            "serial subscription {koha_id}: issues left out: {why}"
        )
        .unwrap_or_default();
    }
    let mut unlinked = read.unlinked_items.clone();
    unlinked.extend(&done.unlinked);
    unlinked.sort_unstable();
    if !unlinked.is_empty() {
        writeln!(
            text,
            "serial issues: Items not linked, as they or their issue did not come: {}",
            numbers(&unlinked)
        )
        .unwrap_or_default();
    }
    for (count, what) in [
        (
            read.odd_counters,
            "with a counter that is not a whole number, read as 0",
        ),
        (read.shortened, "with a number, text or note cut to fit"),
        (read.unnumbered, "without a number, numbered by the pattern"),
    ] {
        if count > 0 {
            writeln!(text, "serial issues: {count} {what}").unwrap_or_default();
        }
    }
    if !read.routing_notes.is_empty() {
        writeln!(
            text,
            "serial issues: routing notes not kept yet (task 10.7): {}",
            numbers(&read.routing_notes)
        )
        .unwrap_or_default();
    }
    if read.shortened_notes > 0 {
        writeln!(
            text,
            "serial subscriptions: {} histories with a note cut to fit",
            read.shortened_notes
        )
        .unwrap_or_default();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_report_lists_by_koha_number_and_counts() {
        let done = IssuesMigrated {
            written: 3,
            linked: 2,
            unlinked: vec![9],
            refused: vec![(4, "the subscription did not come".to_owned())],
            ..IssuesMigrated::default()
        };
        let read = IssuesRead {
            left_out: vec![(7, IssueLeftOut::Deleted)],
            unlinked_items: vec![3],
            odd_counters: 1,
            shortened_notes: 2,
            ..IssuesRead::default()
        };
        let report = report(&done, &read);
        let lines: Vec<&str> = report.lines().collect();
        assert_eq!(
            lines,
            [
                "serial issues: 3 written, 0 subscriptions found again from an earlier switch, \
                 1 left out; 2 Items linked",
                "serial issue 7 left out: Koha marked it deleted (state 6)",
                "serial subscription 4: issues left out: the subscription did not come",
                "serial issues: Items not linked, as they or their issue did not come: 3, 9",
                "serial issues: 1 with a counter that is not a whole number, read as 0",
                "serial subscriptions: 2 histories with a note cut to fit",
            ]
        );
    }
}
