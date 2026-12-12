// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's serial issues, their Items and lists read from a dump (receiving.md, item 24),
//! with fictional rows.

use std::fmt::Write as _;
use std::io::Cursor;

use elzevir_domain::serial::receiving::Missing;
use jiff::civil::date as day;
use jiff::tz::TimeZone;

use super::*;
use crate::koha_migration::plan;

/// The columns of the fictional `serial` table, and an arrived issue 7 of subscription 1.
const COLUMNS: [(&str, &str); 14] = [
    ("serialid", "1"),
    ("subscriptionid", "1"),
    ("serialseq", "'No. 7'"),
    ("serialseq_x", "'7'"),
    ("serialseq_y", "NULL"),
    ("serialseq_z", "NULL"),
    ("status", "2"),
    ("planneddate", "'2026-01-15'"),
    ("publisheddate", "'2026-01-10'"),
    ("publisheddatetext", "NULL"),
    ("notes", "NULL"),
    ("claimdate", "NULL"),
    ("claims_count", "0"),
    ("routingnotes", "NULL"),
];

/// A row of the fictional table: the arrived issue with `changes`.
fn serial(changes: &[(&str, &str)]) -> String {
    let cells: Vec<&str> = COLUMNS
        .iter()
        .map(|(column, value)| {
            changes
                .iter()
                .find(|(changed, _)| changed == column)
                .map_or(*value, |(_, value)| *value)
        })
        .collect();
    format!("({})", cells.join(","))
}

/// A dump with subscriptions 1 and 2, the `serials`, and the other two tables' rows.
fn read(serials: &[String], items: &str, histories: &str) -> (Vec<KohaIssues>, IssuesRead) {
    let columns: Vec<String> = COLUMNS
        .iter()
        .map(|(column, _)| format!("`{column}` text"))
        .collect();
    let mut sql = format!(
        "CREATE TABLE `borrowers` (`borrowernumber` int, `surname` text);
INSERT INTO `borrowers` VALUES (1,'Ficticia');
CREATE TABLE `subscription` (`subscriptionid` int, `biblionumber` int);
INSERT INTO `subscription` VALUES (1,10),(2,11);
CREATE TABLE `serial` ({});
INSERT INTO `serial` VALUES {};
CREATE TABLE `serialitems` (`itemnumber` int, `serialid` int);
CREATE TABLE `subscriptionhistory` (`subscriptionid` int, `histstartdate` date,
  `histenddate` date, `missinglist` longtext, `recievedlist` longtext, `opacnote` text,
  `librariannote` text);
",
        columns.join(", "),
        serials.join(",")
    );
    for (table, values) in [("serialitems", items), ("subscriptionhistory", histories)] {
        if !values.is_empty() {
            writeln!(sql, "INSERT INTO `{table}` VALUES {values};").unwrap();
        }
    }
    plan(
        Cursor::new(sql.into_bytes()),
        day(2026, 12, 7),
        &TimeZone::UTC,
    )
    .unwrap()
    .issues_batch()
}

#[test]
fn an_issue_keeps_its_state_dates_texts_and_claims() {
    let (batch, read) = read(
        &[
            serial(&[]),
            serial(&[
                ("serialid", "2"),
                ("serialseq", "'No. 8'"),
                ("serialseq_x", "'8'"),
                ("status", "7"),
                ("planneddate", "'2026-02-15'"),
                ("publisheddate", "'2026-02-15'"),
                ("publisheddatetext", "' fevereiro de 2026 '"),
                ("notes", "'Pedida ao fornecedor.'"),
                ("claimdate", "'2026-03-01'"),
                ("claims_count", "2"),
            ]),
            serial(&[
                ("serialid", "3"),
                ("serialseq", "'No. 9'"),
                ("serialseq_x", "'9'"),
                ("status", "43"),
            ]),
        ],
        "",
        "",
    );
    assert_eq!(read, IssuesRead::default());
    let [group] = batch.as_slice() else {
        panic!("one subscription: {batch:?}")
    };
    assert_eq!(group.subscription, 1);
    let states: Vec<IssueState> = group.issues.iter().map(|issue| issue.state).collect();
    assert_eq!(
        states,
        [
            IssueState::Arrived,
            IssueState::Claimed,
            IssueState::Missing(Missing::Damaged)
        ]
    );
    assert_eq!(
        group.issues[1],
        KohaIssue {
            koha_id: 2,
            state: IssueState::Claimed,
            number: Some("No. 8".into()),
            values: [8, 0, 0],
            planned: Some(day(2026, 2, 15)),
            published: Some(day(2026, 2, 15)),
            published_on: Some("fevereiro de 2026".into()),
            note: Some("Pedida ao fornecedor.".into()),
            claims: 2,
            claimed_on: Some(day(2026, 3, 1)),
            items: Vec::new(),
        }
    );
}

#[test]
fn counters_that_are_empty_or_not_whole_numbers_read_as_zero() {
    let (batch, read) = read(
        &[
            serial(&[("serialseq_x", "''"), ("serialseq_y", "'3'")]),
            serial(&[("serialid", "2"), ("serialseq_x", "'7a'")]),
            serial(&[("serialid", "3"), ("serialseq", "''")]),
        ],
        "",
        "",
    );
    let values: Vec<[i64; 3]> = batch[0].issues.iter().map(|issue| issue.values).collect();
    // Koha leaves the counters a pattern does not use empty: they read as 0, uncounted.
    assert_eq!(values, [[0, 3, 0], [0, 0, 0], [7, 0, 0]]);
    assert_eq!(read.odd_counters, 1);
    assert_eq!(read.unnumbered, 1);
    assert_eq!(batch[0].issues[2].number, None);
}

#[test]
fn issues_that_cannot_come_are_listed_with_why() {
    let (batch, read) = read(
        &[
            serial(&[]),
            serial(&[("serialid", "2"), ("subscriptionid", "9")]),
            serial(&[("serialid", "3"), ("subscriptionid", "NULL")]),
            serial(&[("serialid", "4"), ("status", "6")]),
            serial(&[("serialid", "5"), ("status", "9")]),
            serial(&[("serialid", "6"), ("status", "NULL")]),
            serial(&[("serialid", "7"), ("status", "1")]),
            serial(&[("serialid", "8"), ("status", "1")]),
            serial(&[("serialid", "9"), ("subscriptionid", "2"), ("status", "1")]),
        ],
        "",
        "",
    );
    assert_eq!(
        read.left_out,
        [
            (2, IssueLeftOut::NoSubscription),
            (3, IssueLeftOut::NoSubscription),
            (4, IssueLeftOut::Deleted),
            (5, IssueLeftOut::UnknownState(9)),
            (6, IssueLeftOut::UnknownState(0)),
            (7, IssueLeftOut::ExtraExpected),
        ]
    );
    let kept: Vec<(u64, Vec<u64>)> = batch
        .iter()
        .map(|group| {
            let ids = group.issues.iter().map(|issue| issue.koha_id).collect();
            (group.subscription, ids)
        })
        .collect();
    // The expected issue Koha made last stays: one per subscription.
    assert_eq!(kept, [(1, vec![1, 8]), (2, vec![9])]);
}

#[test]
fn texts_longer_than_elzevir_keeps_are_cut_and_counted() {
    let long_number = format!("'{}'", "n".repeat(MAX_NUMBER_CHARS + 5));
    let long_note = format!("'{}'", "x".repeat(MAX_NOTE_CHARS + 1));
    let (batch, read) = read(
        &[
            serial(&[("serialseq", &long_number), ("notes", &long_note)]),
            serial(&[("serialid", "2")]),
        ],
        "",
        "",
    );
    let issue = &batch[0].issues[0];
    assert_eq!(
        issue.number.as_ref().map(|n| n.chars().count()),
        Some(MAX_NUMBER_CHARS)
    );
    assert_eq!(
        issue.note.as_ref().map(|n| n.chars().count()),
        Some(MAX_NOTE_CHARS)
    );
    assert_eq!(read.shortened, 1);
}

#[test]
fn items_follow_their_issue_and_the_rest_are_listed() {
    let (batch, read) = read(
        &[serial(&[]), serial(&[("serialid", "2"), ("status", "6")])],
        "(501,1),(502,1),(503,2),(504,99)",
        "",
    );
    assert_eq!(batch[0].issues[0].items, [501, 502]);
    assert_eq!(read.unlinked_items, [503, 504]);
}

#[test]
fn lists_dates_and_notes_come_as_written_and_long_notes_are_cut() {
    let long = "n".repeat(2_001);
    let (batch, read) = read(
        &[
            serial(&[]),
            serial(&[("serialid", "2"), ("routingnotes", "'Circular'")]),
        ],
        "",
        &format!(
            "(1,'2026-01-15',NULL,' No. 3; No. 5 ','No. 7; No. 8',NULL,''),\
             (2,'2026-01-15','2026-12-31','','',' Doação ','{long}'),\
             (9,NULL,NULL,'No. 1','',NULL,NULL)"
        ),
    );
    let lists: Vec<(u64, &str, &str, usize)> = batch
        .iter()
        .map(|group| {
            let issues = group.issues.len();
            (
                group.subscription,
                group.received.as_str(),
                group.missing.as_str(),
                issues,
            )
        })
        .collect();
    // Subscription 2 has no issue but still brings its (empty) lists; 9 is not in the dump.
    assert_eq!(
        lists,
        [(1, "No. 7; No. 8", "No. 3; No. 5", 2), (2, "", "", 0)]
    );
    let january = Some(day(2026, 1, 15));
    assert_eq!(
        batch[0].history,
        KohaHistoryExtras {
            start: january,
            ..KohaHistoryExtras::default()
        }
    );
    assert_eq!(
        batch[1].history,
        KohaHistoryExtras {
            start: january,
            end: Some(day(2026, 12, 31)),
            public_note: Some("Doação".to_owned()),
            staff_note: Some("n".repeat(2_000)),
        }
    );
    assert_eq!(read.shortened_notes, 1);
    assert_eq!(read.routing_notes, [2]);
}
