// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's subscriptions read from a dump (subscriptions.md, items 25 to 27), with
//! fictional rows.

use std::io::Cursor;

use elzevir_domain::serial::prediction::Length;
use jiff::civil::date as day;
use jiff::tz::TimeZone;

use super::*;
use crate::koha_migration::plan;

/// The columns of the fictional `subscription` table, and a monthly subscription of
/// record 10 for 12 issues from 15 January 2026, numbered from 7.
const COLUMNS: [(&str, &str); 30] = [
    ("subscriptionid", "1"),
    ("biblionumber", "10"),
    ("librarian", "'bibliotecaria'"),
    ("branchcode", "'CEN'"),
    ("location", "'PER'"),
    ("ccode", "NULL"),
    ("serialsadditems", "1"),
    ("callnumber", "'050 R454'"),
    ("notes", "'Na hemeroteca.'"),
    ("internalnotes", "NULL"),
    ("periodicity", "7"),
    ("numberpattern", "1"),
    ("locale", "'pt-BR'"),
    ("lastvalue1", "7"),
    ("lastvalue2", "NULL"),
    ("lastvalue3", "NULL"),
    ("innerloop1", "0"),
    ("innerloop2", "0"),
    ("innerloop3", "0"),
    ("countissuesperunit", "1"),
    ("firstacquidate", "'2026-01-15'"),
    ("startdate", "'2026-01-15'"),
    ("numberlength", "12"),
    ("weeklength", "0"),
    ("monthlength", "0"),
    ("enddate", "'2027-01-15'"),
    ("graceperiod", "5"),
    ("irregularity", "''"),
    ("skip_serialseq", "0"),
    ("closed", "0"),
];

/// Columns of other parts and ones Elzevir does not keep, at Koha's defaults.
const LEFT_OUT_DEFAULTS: [(&str, &str); 7] = [
    ("aqbooksellerid", "NULL"),
    ("cost", "0"),
    ("reneweddate", "NULL"),
    ("letter", "NULL"),
    ("manualhistory", "0"),
    ("staffdisplaycount", "NULL"),
    ("opacdisplaycount", "NULL"),
];

/// A row of the fictional table: the monthly subscription with `changes`.
fn row(changes: &[(&str, &str)]) -> String {
    let cells: Vec<&str> = COLUMNS
        .iter()
        .chain(LEFT_OUT_DEFAULTS.iter())
        .map(|(column, value)| {
            changes
                .iter()
                .find(|(changed, _)| changed == column)
                .map_or(*value, |(_, value)| *value)
        })
        .collect();
    format!("({})", cells.join(","))
}

fn read(rows: &[String]) -> (Vec<KohaSubscription>, SubscriptionsRead) {
    read_with(rows, "")
}

/// [`read`], with more of the dump after `subscription`.
fn read_with(rows: &[String], more: &str) -> (Vec<KohaSubscription>, SubscriptionsRead) {
    let columns: Vec<String> = COLUMNS
        .iter()
        .chain(LEFT_OUT_DEFAULTS.iter())
        .map(|(column, _)| format!("`{column}` text"))
        .collect();
    let sql = format!(
        "CREATE TABLE `borrowers` (`borrowernumber` int, `surname` text);
INSERT INTO `borrowers` VALUES (1,'Ficticia');
CREATE TABLE `subscription_frequencies` (`id` int, `description` mediumtext,
  `displayorder` int, `unit` enum('day','week','month','year'), `unitsperissue` int,
  `issuesperunit` int);
INSERT INTO `subscription_frequencies` VALUES (7,'1/month',7,'month',1,1),
  (8,'Fora de uso',8,'month',0,1),(13,'Irregular',13,NULL,1,1);
CREATE TABLE `subscription_numberpatterns` (`id` int, `label` varchar(255),
  `displayorder` int, `description` mediumtext, `numberingmethod` varchar(255),
  `label1` varchar(255), `add1` int, `every1` int, `whenmorethan1` int, `setto1` int,
  `numbering1` varchar(255), `label2` varchar(255), `add2` int, `every2` int,
  `whenmorethan2` int, `setto2` int, `numbering2` varchar(255), `label3` varchar(255),
  `add3` int, `every3` int, `whenmorethan3` int, `setto3` int, `numbering3` varchar(255));
INSERT INTO `subscription_numberpatterns` VALUES (1,'Number',1,'','No. {{X}}','Number',1,1,
  99999,1,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL);
CREATE TABLE `subscription` ({});
INSERT INTO `subscription` VALUES {};
{more}
",
        columns.join(", "),
        rows.join(",")
    );
    plan(
        Cursor::new(sql.into_bytes()),
        day(2026, 12, 7),
        &TimeZone::UTC,
    )
    .unwrap()
    .subscriptions_batch()
}

#[test]
fn a_subscription_keeps_its_place_terms_and_counters() {
    let (batch, read) = read(&[row(&[
        ("irregularity", "'3;5; x ;'"),
        ("skip_serialseq", "1"),
        ("innerloop1", "2"),
        ("countissuesperunit", "3"),
    ])]);
    assert_eq!(read.refused, []);
    assert_eq!(read.odd_irregularity, [(1, vec!["x".to_owned()])]);
    assert_eq!(read.typed_ends, 0);
    let [subscription] = batch.as_slice() else {
        panic!("one subscription, got {batch:?}");
    };
    assert_eq!(subscription.koha_id, 1);
    assert_eq!(subscription.biblionumber, 10);
    assert_eq!(subscription.branch.as_deref(), Some("CEN"));
    assert_eq!(subscription.location.as_deref(), Some("PER"));
    assert_eq!(subscription.collection, None);
    assert!(subscription.adds_items);
    assert_eq!((subscription.frequency, subscription.pattern), (7, 1));
    assert_eq!(
        subscription.language,
        Some(SubscriptionLanguage::Portuguese)
    );
    assert_eq!(subscription.in_unit, Count::new(3).unwrap());
    assert!(!subscription.closed);
    let terms = &subscription.terms;
    assert_eq!(terms.first_issue, day(2026, 1, 15));
    assert_eq!(terms.length, Some(Length::Issues(12.try_into().unwrap())));
    // Koha's end date is the one the length gives, so it is not kept as typed.
    assert_eq!(terms.typed_end, None);
    assert_eq!(
        terms.end_date(FrequencyRule::from_koha(Some("month"), 1, 1).unwrap()),
        Some(day(2027, 1, 15))
    );
    assert_eq!(terms.grace_days, 5);
    assert_eq!(terms.irregular, BTreeSet::from([3, 5]));
    assert!(terms.skip_numbers);
    assert_eq!(terms.values, [7, 0, 0]);
    assert_eq!(terms.inner, [2, 0, 0]);
    assert_eq!(terms.call_number.as_deref(), Some("050 R454"));
    assert_eq!(terms.note.as_deref(), Some("Na hemeroteca."));
    assert_eq!(terms.staff_note, None);
}

#[test]
fn an_end_date_the_length_does_not_give_is_kept_as_typed() {
    let (batch, read) = read(&[
        // Renewed: Koha moved the end date a year on.
        row(&[("enddate", "'2028-01-15'")]),
        // No length at all, only an end date.
        row(&[("subscriptionid", "2"), ("numberlength", "0")]),
        // Weeks, the second length Koha reads.
        row(&[
            ("subscriptionid", "3"),
            ("numberlength", "0"),
            ("weeklength", "6"),
            ("monthlength", "4"),
            ("enddate", "'2026-02-26'"),
        ]),
    ]);
    assert_eq!(read.refused, []);
    assert_eq!(read.typed_ends, 1);
    let ends: Vec<_> = batch
        .iter()
        .map(|subscription| (subscription.terms.length, subscription.terms.typed_end))
        .collect();
    assert_eq!(
        ends,
        [
            (
                Some(Length::Issues(12.try_into().unwrap())),
                Some(day(2028, 1, 15))
            ),
            (None, Some(day(2027, 1, 15))),
            (Some(Length::Weeks(6.try_into().unwrap())), None),
        ]
    );
}

#[test]
fn a_subscription_that_cannot_come_is_listed_with_why() {
    let (batch, read) = read(&[
        row(&[("periodicity", "NULL")]),
        row(&[("subscriptionid", "2"), ("periodicity", "8")]),
        row(&[("subscriptionid", "3"), ("numberpattern", "9")]),
        row(&[("subscriptionid", "4"), ("graceperiod", "400")]),
        row(&[("subscriptionid", "5"), ("countissuesperunit", "0")]),
        row(&[("subscriptionid", "6"), ("firstacquidate", "'0000-00-00'")]),
        row(&[
            ("subscriptionid", "7"),
            ("periodicity", "13"),
            ("numberlength", "0"),
            ("monthlength", "4"),
        ]),
        row(&[("subscriptionid", "8"), ("biblionumber", "0")]),
        row(&[
            ("subscriptionid", "9"),
            ("numberlength", "0"),
            ("enddate", "NULL"),
        ]),
    ]);
    assert_eq!(batch, []);
    assert_eq!(
        read.refused,
        [
            (1, SubscriptionLeftOut::NoFrequency),
            (2, SubscriptionLeftOut::NoFrequency),
            (3, SubscriptionLeftOut::NoPattern),
            (
                4,
                SubscriptionLeftOut::Rules(vec![TermsRefusal::BadGracePeriod])
            ),
            (5, SubscriptionLeftOut::BadIssueOfUnit(0)),
            (
                6,
                SubscriptionLeftOut::Rules(vec![TermsRefusal::NoFirstIssue])
            ),
            (
                7,
                SubscriptionLeftOut::Rules(vec![TermsRefusal::IrregularNeedsIssues])
            ),
            (8, SubscriptionLeftOut::NoRecord),
            (
                9,
                SubscriptionLeftOut::Rules(vec![TermsRefusal::NoLengthOrEnd])
            ),
        ]
    );
}

#[test]
fn values_elzevir_does_not_keep_and_other_locales_are_listed() {
    let long_note = format!("'{}'", "n".repeat(MAX_NOTE_CHARS + 10));
    let (batch, read) = read(&[
        row(&[
            ("aqbooksellerid", "3"),
            ("cost", "'12.50'"),
            ("reneweddate", "'2026-03-01'"),
            ("letter", "'SERIAL_ALERT'"),
            ("locale", "'fr-FR'"),
            ("internalnotes", &long_note),
        ]),
        row(&[
            ("subscriptionid", "2"),
            ("locale", "'en-GB'"),
            ("closed", "1"),
        ]),
    ]);
    // The vendor comes with the subscription (vendors.md, item 13), and so does the
    // letter, as the box of alerts (history-and-alerts.md, item 30), and the day of the
    // last renewal (renewal-and-expiry.md, item 20); the cost does not.
    assert_eq!(read.left_out, [(1, vec!["cost"])]);
    assert_eq!(batch[0].renewed_on, Some(jiff::civil::date(2026, 3, 1)));
    assert_eq!(batch[1].renewed_on, None);
    assert!(batch[0].history.offers_alerts);
    assert!(!batch[1].history.offers_alerts);
    assert_eq!(read.other_letters, []);
    assert_eq!(batch[0].vendor, Some(3));
    assert_eq!(batch[1].vendor, None);
    assert_eq!(read.other_locales, [(1, "fr-FR".to_owned())]);
    assert_eq!(read.shortened, 1);
    assert_eq!(batch[0].language, None);
    assert_eq!(
        batch[0]
            .terms
            .staff_note
            .as_ref()
            .map(|note| note.chars().count()),
        Some(MAX_NOTE_CHARS)
    );
    assert_eq!(batch[1].language, Some(SubscriptionLanguage::English));
    assert!(batch[1].closed);
}

#[test]
fn the_manual_history_and_the_counts_come_within_one_to_one_hundred() {
    let (batch, read) = read(&[
        row(&[
            ("manualhistory", "1"),
            ("staffdisplaycount", "'5'"),
            ("opacdisplaycount", "'0'"),
        ]),
        row(&[
            ("subscriptionid", "2"),
            ("staffdisplaycount", "'250'"),
            ("opacdisplaycount", "'100'"),
        ]),
        row(&[("subscriptionid", "3"), ("opacdisplaycount", "'três'")]),
        row(&[("subscriptionid", "4"), ("staffdisplaycount", "''")]),
    ]);
    let settings: Vec<HistorySettings> = batch.iter().map(|koha| koha.history).collect();
    let setting = |manual, staff_count, opac_count| HistorySettings {
        manual,
        staff_count,
        opac_count,
        offers_alerts: false,
    };
    assert_eq!(
        settings,
        [
            setting(true, Some(5), None),
            setting(false, Some(100), Some(100)),
            setting(false, None, None),
            setting(false, None, None),
        ]
    );
    // 250 became 100 and "três" became the setting; 0, 100 and empty are Koha's own.
    assert_eq!(read.changed_counts, 2);
    assert_eq!(read.left_out, []);
}

#[test]
fn irregular_positions_and_languages_are_read_as_koha_writes_them() {
    assert_eq!(
        irregular_positions(Some("12;4;;0;-2;abc")),
        (
            BTreeSet::from([4, 12]),
            vec!["0".to_owned(), "-2".to_owned(), "abc".to_owned()]
        )
    );
    assert_eq!(irregular_positions(None), (BTreeSet::new(), Vec::new()));
    assert_eq!(language("EN"), Some(SubscriptionLanguage::English));
    assert_eq!(language("pt-PT"), None);
    assert_eq!(length([0, 0, 3]), Some((LengthUnit::Months, 3)));
    assert_eq!(length([0, -1, 0]), None);
}

/// history-and-alerts.md, item 30: requests of type `issue` or none (Koha 26.05 writes
/// none) go to the subscription they name, in Koha's order; others are listed by
/// `alertid`. A letter turns alerts on, and
/// one that is not `SERIAL_ALERT` is listed.
#[test]
fn alert_requests_and_letters_come_with_their_subscription() {
    let alerts = "CREATE TABLE `alert` (`alertid` int, `borrowernumber` int,
  `type` varchar(10), `externalid` varchar(20));
INSERT INTO `alert` VALUES (3,1,'','1'),(1,2,'issue','1'),(2,1,'issue','2'),
  (4,1,'virtual','1'),(5,1,'issue','77'),(6,1,'issue','9'),(7,1,'issue',''),(8,0,'issue','1');";
    let (batch, read) = read_with(
        &[
            row(&[("letter", "'SERIAL_ALERT'")]),
            row(&[("subscriptionid", "2"), ("letter", "'MEU_AVISO'")]),
            row(&[("subscriptionid", "3"), ("letter", "''")]),
            row(&[("subscriptionid", "9"), ("periodicity", "NULL")]),
        ],
        alerts,
    );
    let offers: Vec<bool> = batch
        .iter()
        .map(|koha| koha.history.offers_alerts)
        .collect();
    assert_eq!(offers, [true, true, false]);
    assert_eq!(read.other_letters, [(2, "MEU_AVISO".to_owned())]);
    let asked = |koha: &KohaSubscription| -> Vec<(u64, u64)> {
        koha.alerts
            .iter()
            .map(|alert| (alert.koha_id, alert.borrowernumber))
            .collect()
    };
    assert_eq!(asked(&batch[0]), [(1, 2), (3, 1)]);
    assert_eq!(asked(&batch[1]), [(2, 1)]);
    assert_eq!(asked(&batch[2]), []);
    assert_eq!(read.alerts, 3);
    // Another type, a subscription Koha does not have, one that does not come (9 has no
    // frequency), no subscription, and no patron.
    assert_eq!(read.alerts_left, [4, 5, 6, 7, 8]);
}

/// routing-lists.md, item 20: places come in Koha's order (an empty ranking first, then by
/// ranking, then by `routingid`) with the note Koha's page reads; the rest is listed by
/// `routingid`.
#[test]
fn routing_lists_come_in_koha_s_order_with_the_note_of_the_first_issue() {
    let more = "CREATE TABLE `subscriptionroutinglist` (`routingid` int, `borrowernumber` int,
  `ranking` int, `subscriptionid` int);
INSERT INTO `subscriptionroutinglist` VALUES (10,3,2,1),(11,4,1,1),(12,5,NULL,1),(13,6,2,1),
  (14,7,1,2),(15,8,1,9),(16,NULL,3,1),(17,9,1,77);
CREATE TABLE `serial` (`serialid` int, `subscriptionid` int, `status` int,
  `planneddate` date, `publisheddate` date, `routingnotes` text);
INSERT INTO `serial` VALUES (1,1,2,'2026-01-15','2026-01-15',' Older note '),
  (2,1,1,'2026-02-15',NULL,'  Pass it on  '),(3,1,1,'2026-01-15',NULL,'Not this one'),
  (4,2,2,'2026-03-15','2026-03-15',''),(5,3,2,NULL,NULL,'Undated'),
  (6,3,NULL,'2026-05-15','2026-05-15','No status');";
    let (batch, read) = read_with(
        &[
            row(&[]),
            row(&[("subscriptionid", "2")]),
            row(&[("subscriptionid", "3")]),
            row(&[("subscriptionid", "9"), ("periodicity", "NULL")]),
        ],
        more,
    );
    let places = |koha: &KohaSubscription| -> Vec<(u64, u64)> {
        koha.routing
            .places
            .iter()
            .map(|place| (place.koha_id, place.borrowernumber))
            .collect()
    };
    assert_eq!(places(&batch[0]), [(12, 5), (11, 4), (10, 3), (13, 6)]);
    // The expected issue of February comes before the arrived ones, newest first.
    assert_eq!(batch[0].routing.note.as_deref(), Some("Pass it on"));
    assert_eq!(places(&batch[1]), [(14, 7)]);
    assert_eq!(batch[1].routing.note, None);
    // A list with a note and no patron still comes; an issue without a status is not read.
    assert_eq!(places(&batch[2]), []);
    assert_eq!(batch[2].routing.note.as_deref(), Some("Undated"));
    assert_eq!(read.routing_places, 5);
    // A subscription that does not come (9 has no frequency), one Koha does not have, and
    // no patron.
    assert_eq!(read.routing_left, [15, 16, 17]);
}
