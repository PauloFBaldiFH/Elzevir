// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's card batches read from a dump (patron-cards.md, item 47), with fictional rows.

use jiff::civil::date;
use jiff::tz::TimeZone;

use super::*;
use crate::koha_migration::plan;

const TABLES: &str = "
CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), `surname` text,
  `branchcode` varchar(10), `categorycode` varchar(10));
CREATE TABLE `creator_batches` (`label_id` int, `batch_id` int, `description` mediumtext,
  `item_number` int, `borrower_number` int, `timestamp` timestamp, `branch_code` varchar(10),
  `creator` char(15));
";

fn read(rows: &str) -> KohaPlan {
    plan(
        format!("{TABLES}{rows}").as_bytes(),
        date(2026, 12, 14),
        &TimeZone::get("America/Sao_Paulo").unwrap(),
    )
    .unwrap()
}

fn at(text: &str) -> i64 {
    text.parse::<jiff::Timestamp>().unwrap().as_second()
}

#[test]
fn card_rows_come_grouped_by_batch_in_label_order_with_their_patrons() {
    let plan = read(
        "INSERT INTO `creator_batches` VALUES
  (22,9,'Turma B',NULL,52,'2026-04-02 10:00:00','CENTRAL','Patroncards'),
  (20,9,'Turma',NULL,51,'2026-04-01 09:00:00','CENTRAL','Patroncards'),
  (21,9,NULL,NULL,51,'2026-04-05 18:30:00','NORTE','Patroncards'),
  (15,3,'',NULL,60,'2026-02-10 08:00:00','CENTRAL','Patroncards'),
  (16,3,'',300,NULL,'2026-02-10 08:00:00','CENTRAL','Labels');",
    );
    assert_eq!(
        plan.card_batches,
        vec![
            KohaCardBatch {
                koha_id: 3,
                description: None,
                created_at: Some(at("2026-02-10T08:00:00Z")),
                changed_at: Some(at("2026-02-10T08:00:00Z")),
                patrons: vec![60],
                numberless: 0,
            },
            KohaCardBatch {
                koha_id: 9,
                description: Some("Turma B".into()),
                created_at: Some(at("2026-04-01T09:00:00Z")),
                changed_at: Some(at("2026-04-05T18:30:00Z")),
                patrons: vec![51, 51, 52],
                numberless: 0,
            },
        ]
    );
    assert_eq!(
        plan.card_batches_read,
        CardBatchesRead {
            batches: 2,
            entries: 4,
            ..CardBatchesRead::default()
        }
    );
    // The label row stays the label batches', and they count the card rows.
    assert_eq!(plan.label_batches.len(), 1);
    assert_eq!(plan.label_batches_read.card_rows, 4);
}

#[test]
fn numberless_entries_and_broken_rows_are_counted() {
    let plan = read(
        "INSERT INTO `creator_batches` VALUES
  (1,4,NULL,NULL,NULL,'2026-03-01 09:00:00','CENTRAL','Patroncards'),
  (2,4,NULL,300,51,'2026-03-01 09:00:00','CENTRAL','Patroncards'),
  (NULL,4,NULL,NULL,52,'2026-03-01 09:00:00','CENTRAL','Patroncards'),
  (5,6,NULL,NULL,NULL,NULL,'CENTRAL','Patroncards'),
  (6,7,NULL,NULL,53,'2026-03-01 09:00:00','CENTRAL',NULL);",
    );
    let batches = &plan.card_batches;
    assert_eq!(batches.len(), 2);
    // A row's `item_number` is not a card entry's: the patron is.
    assert_eq!((batches[0].koha_id, &batches[0].patrons), (4, &vec![51]));
    assert_eq!(batches[0].numberless, 1);
    // A batch with no patron at all still comes to the writer, which reports it.
    assert_eq!((batches[1].koha_id, batches[1].patrons.len()), (6, 0));
    let read = &plan.card_batches_read;
    assert_eq!(
        (read.batches, read.entries, read.numberless, read.rows_left),
        (2, 3, 2, 1),
        "{read:?}"
    );
    // A row with no `creator` is Koha's default, a label batch's.
    assert_eq!(plan.label_batches.len(), 1);
}

#[test]
fn a_long_card_batch_description_is_cut_to_the_batch_limit() {
    let long = format!(
        "{} fim",
        "é".repeat(crate::label_batches::MAX_DESCRIPTION - 1)
    );
    let plan = read(&format!(
        "INSERT INTO `creator_batches` VALUES
  (1,8,'{long}',NULL,51,'2026-03-01 09:00:00','CENTRAL','Patroncards');"
    ));
    assert_eq!(plan.card_batches_read.descriptions_cut, 1);
    assert_eq!(plan.label_batches_read.descriptions_cut, 0);
}

#[test]
fn renumbered_names_only_a_number_that_is_not_kohas() {
    let written = |outcome| KohaCardBatchWritten {
        koha_id: 7,
        outcome,
        entries: 1,
        left_out: 0,
        cut: 0,
    };
    let moved = written(KohaCardBatchOutcome::Added(CardBatchId(15)));
    assert_eq!(moved.renumbered(), Some(CardBatchId(15)));
    let kept = written(KohaCardBatchOutcome::Unchanged(CardBatchId(7)));
    assert_eq!(kept.renumbered(), None);
    assert_eq!(written(KohaCardBatchOutcome::Empty).renumbered(), None);
}
