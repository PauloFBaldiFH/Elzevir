// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's message preferences through the real store
//! (docs/specs/circulation/due-notices.md, item 16; message-preferences.md, item 9).
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::circulation_rules::DueNoticeOwner;
use elzevir_app::circulation_rules::RuleBook;
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{DueNoticesRead, KohaPlan, plan};
use elzevir_app::koha_verify::{Table, Unexplained, verify};
use elzevir_app::patrons::{PatronCommand, PatronDesk, PatronQuery};
use elzevir_domain::due_notice::{AdvanceNotice, DueNotice, DueNotices, Transports};
use elzevir_domain::patron::PatronId;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use jiff::tz::TimeZone;

const PATRONS: &str = include_str!("../../elzevir-app/tests/data/koha-patrons.sql");
const NOTICES: &str = include_str!("../../elzevir-app/tests/data/koha-due-notices.sql");

fn the_plan() -> KohaPlan {
    // The adults' category requires the notice of the enrolment that ends
    // (expiry-notices.md, item 9).
    let patrons = PATRONS
        .replace(
            "  PRIMARY KEY (`categorycode`)",
            "  `enforce_expiry_notice` tinyint(1) NOT NULL DEFAULT 0,\n  PRIMARY KEY (`categorycode`)",
        )
        .replace("'A','default'),", "'A','default',1),")
        .replace("'C','never'),", "'C','never',0),")
        .replace("'I','default');", "'I','default',0);");
    let dump = format!("{patrons}\n{NOTICES}");
    plan(
        dump.as_bytes(),
        date(2026, 12, 3),
        &TimeZone::get("America/Sao_Paulo").unwrap(),
    )
    .unwrap()
}

fn migrate(store: &ElzevirStore, plan: &KohaPlan) {
    for batch in plan.batches() {
        let answer = store
            .submit(WriteCommand::Patrons(PatronCommand::MigrateKoha(Box::new(
                batch,
            ))))
            .unwrap()
            .wait()
            .unwrap();
        assert!(matches!(answer, WriteOutput::Patrons(_)), "{answer:?}");
    }
}

fn patron_notices(store: &ElzevirStore, cardnumber: &str) -> DueNotices {
    let patron = patron_id(store, cardnumber);
    store.due_notices(DueNoticeOwner::Patron(patron)).unwrap()
}

fn patron_id(store: &ElzevirStore, cardnumber: &str) -> PatronId {
    let query = PatronQuery::parse(cardnumber).unwrap();
    store
        .search(elzevir_app::staff::StaffId(0), &query)
        .unwrap()
        .into_iter()
        .find(|patron| patron.cardnumber == cardnumber)
        .unwrap()
        .id
}

const BOTH: Transports = Transports {
    email: true,
    sms: true,
};
/// A message with no digest.
const fn once(by: Transports) -> DueNotice {
    DueNotice { digest: false, by }
}

const SMS: Transports = Transports {
    email: false,
    sms: true,
};

/// Every category came with the suggestion and serial messages, and one of them is
/// `adult`.
fn every_category_has(store: &ElzevirStore, adult: DueNotices) {
    let categories = store.notice_rules().unwrap().due;
    assert_eq!(categories.len(), 3, "{categories:?}");
    assert!(categories.iter().all(
        |(_, notices)| notices.suggestion == adult.suggestion && notices.serial == adult.serial
    ));
    assert!(categories.iter().any(|(_, notices)| *notices == adult));
}

/// Koha e-mails the suggestion letters and the serial alerts to all (suggestions.md,
/// item 24, and history-and-alerts.md, item 28).
fn sent_to_all() -> DueNotices {
    DueNotices {
        suggestion: Some(DueNotice::email(false)),
        serial: Some(DueNotice::email(false)),
        // Nobody there chose a message about requests to other libraries or books asked back
        // (interlibrary-loan.md, item 60; recall.md, item 29).
        request: Some(DueNotice::email(false)),
        recall: Some(DueNotice::email(false)),
        ..DueNotices::default()
    }
}

#[test]
fn preferences_by_e_mail_and_sms_come_and_replace_the_category_copy() {
    let plan = the_plan();
    assert_eq!(
        plan.due_notices_read,
        DueNoticesRead {
            patrons: 2,
            categories: 2,
            phone_only: 1,
            patrons_phone_only: 1,
            never_sent: 3,
        }
    );
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    migrate(&store, &plan);
    let for_all = sent_to_all();
    let adult = DueNotices {
        advance: Some(AdvanceNotice::email(3, false)),
        due: Some(DueNotice::email(true)),
        renewal: None,
        expiry: Some(DueNotice::email(false)),
        hold_reminder: Some(DueNotice::email(false)),
        ..for_all
    };
    every_category_has(&store, adult);
    // Koha's own rows, with their transports, replace the category's.
    assert_eq!(
        patron_notices(&store, "A0001"),
        DueNotices {
            advance: Some(AdvanceNotice {
                days: 5,
                digest: true,
                by: BOTH,
            }),
            due: None,
            // `Auto_Renewals` by e-mail, as a digest (automatic-renewal.md, item 18).
            renewal: Some(DueNotice::email(true)),
            hold: Some(DueNotice::email(false)),
            // The check-in has no digest in Koha, whatever the row says.
            checkin: Some(DueNotice {
                digest: false,
                by: BOTH,
            }),
            ..for_all
        }
    );
    assert_eq!(
        patron_notices(&store, "A0002"),
        DueNotices {
            advance: Some(AdvanceNotice {
                days: 2,
                digest: false,
                by: SMS,
            }),
            checkout: Some(DueNotice {
                digest: false,
                by: SMS
            }),
            // Neither the expiry nor the hold reminder has a digest in Koha, whatever the
            // row says (hold-reminder.md, item 11).
            expiry: Some(once(SMS)),
            hold_reminder: Some(once(BOTH)),
            ..for_all
        }
    );
    // By phone only, or nothing Koha sends: only the suggestion and serial messages.
    assert_eq!(patron_notices(&store, "A0006"), for_all);

    let patrons = |store: &ElzevirStore| {
        verify(&plan, &[], &store.koha_footprint().unwrap())
            .into_iter()
            .find(|check| check.table == Table::Patrons)
            .unwrap()
            .unexplained
    };
    assert!(patrons(&store).is_empty(), "{:?}", patrons(&store));

    // A second run leaves the patrons it already migrated as they are.
    let chosen = DueNotices {
        due: Some(DueNotice::email(false)),
        ..DueNotices::default()
    };
    let patron = patron_id(&store, "A0006");
    store
        .submit(WriteCommand::Patrons(PatronCommand::SetDueNotices {
            patron,
            notices: chosen,
            read: None,
        }))
        .unwrap()
        .wait()
        .unwrap();
    migrate(&store, &plan);
    assert_eq!(patron_notices(&store, "A0006"), chosen);
    // `verify-koha` names the change.
    assert_eq!(
        patrons(&store),
        [(
            "6".to_owned(),
            Unexplained::Field("borrower_message_preferences")
        )]
    );
}

/// The one message about requests to other libraries stands for Koha's three: any of them
/// brings it, by each way one of them goes, and who chose none of them, where somebody did,
/// has none (interlibrary-loan.md, item 60).
#[test]
fn any_of_the_three_messages_about_requests_brings_the_one() {
    let dump = format!(
        "{PATRONS}\n{NOTICES}
INSERT INTO `message_attributes` VALUES (12,'Ill_ready',0),(13,'Ill_unavailable',0),(14,'Ill_update',0);
INSERT INTO `borrower_message_preferences` VALUES (18,1,NULL,12,NULL,1),(19,1,NULL,14,NULL,0),(20,2,NULL,13,NULL,0),(21,NULL,'ADU',13,NULL,0);
INSERT INTO `borrower_message_transport_preferences` VALUES (18,'email'),(19,'sms'),(20,'sms'),(21,'email');
"
    );
    let zone = TimeZone::get("America/Sao_Paulo").unwrap();
    let plan = plan(dump.as_bytes(), date(2026, 12, 3), &zone).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("elzevir.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    migrate(&store, &plan);
    let of = |card: &str| patron_notices(&store, card).request;
    assert_eq!(of("A0001"), Some(once(BOTH)));
    assert_eq!(of("A0002"), Some(once(SMS)));
    assert_eq!(of("A0006"), None);
    let categories = store.notice_rules().unwrap().due;
    let mut kept: Vec<_> = categories.iter().map(|(_, one)| one.request).collect();
    kept.sort_by_key(Option::is_some);
    assert_eq!(kept, [None, None, Some(DueNotice::email(false))]);
}

/// The message of a book asked back comes as each one chose it, and who did not choose it,
/// where somebody did, has none (recall.md, item 29).
#[test]
fn the_message_of_a_book_asked_back_comes_as_it_was_chosen() {
    let dump = format!(
        "{PATRONS}\n{NOTICES}
INSERT INTO `message_attributes` VALUES (13,'Recall_Requested',0);
INSERT INTO `borrower_message_preferences` VALUES (18,1,NULL,13,NULL,1),(19,NULL,'ADU',13,NULL,0);
INSERT INTO `borrower_message_transport_preferences` VALUES (18,'email'),(18,'sms'),(19,'email');
"
    );
    let zone = TimeZone::get("America/Sao_Paulo").unwrap();
    let plan = plan(dump.as_bytes(), date(2026, 12, 3), &zone).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("elzevir.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    migrate(&store, &plan);
    let of = |card: &str| patron_notices(&store, card).recall;
    assert_eq!(of("A0001"), Some(once(BOTH)));
    assert_eq!(of("A0002"), None);
    let categories = store.notice_rules().unwrap().due;
    let mut kept: Vec<_> = categories.iter().map(|(_, one)| one.recall).collect();
    kept.sort_by_key(Option::is_some);
    assert_eq!(kept, [None, None, Some(DueNotice::email(false))]);
}

/// `enforce_expiry_notice` comes with the category (expiry-notices.md, item 9).
#[test]
fn a_category_that_requires_the_expiry_notice_still_does() {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    migrate(&store, &the_plan());
    let required: Vec<String> = store
        .categories()
        .unwrap()
        .into_iter()
        .filter(|category| category.expiry_notice)
        .map(|category| category.name)
        .collect();
    assert_eq!(required, ["Adulto"]);
}

/// Koha's `smsalertnumber` comes complete, goes out in the export and goes away with
/// anonymizing (message-preferences.md, item 14, edge case 15).
#[test]
fn the_mobile_number_comes_and_leaves_with_anonymizing() {
    let plan = the_plan();
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    migrate(&store, &plan);
    let school = patron_id(&store, "A0002");
    let number = |store: &ElzevirStore| {
        store
            .patron(school)
            .unwrap()
            .and_then(|patron| patron.fields.mobile_number)
            .map(String::from)
    };
    assert_eq!(number(&store).as_deref(), Some("+554430000002"));
    let export = store.export(school).unwrap().unwrap();
    assert_eq!(export["patron"]["mobile_number"], "+554430000002");
    store
        .submit(WriteCommand::Patrons(PatronCommand::Anonymize(school)))
        .unwrap()
        .wait()
        .unwrap();
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let left: Option<String> = connection
        .query_row(
            "SELECT mobile_number FROM patrons WHERE id = ?1",
            [school.0],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(left, None);
}
