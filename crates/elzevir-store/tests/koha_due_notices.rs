// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's preferences for the notices before and on the due date through the real store
//! (docs/specs/circulation/due-notices.md, item 16).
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
use elzevir_domain::due_notice::{AdvanceNotice, DueNotice, DueNotices};
use elzevir_domain::patron::PatronId;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use jiff::tz::TimeZone;

const PATRONS: &str = include_str!("../../elzevir-app/tests/data/koha-patrons.sql");
const NOTICES: &str = include_str!("../../elzevir-app/tests/data/koha-due-notices.sql");

fn the_plan() -> KohaPlan {
    let dump = format!("{PATRONS}\n{NOTICES}");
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
        .search(&query)
        .unwrap()
        .into_iter()
        .find(|patron| patron.cardnumber == cardnumber)
        .unwrap()
        .id
}

#[test]
fn preferences_by_e_mail_come_and_replace_the_category_copy() {
    let plan = the_plan();
    assert_eq!(
        plan.due_notices_read,
        DueNoticesRead {
            patrons: 1,
            categories: 2,
            not_by_email: 1,
            patrons_not_by_email: 1,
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
    let adult = DueNotices {
        advance: Some(AdvanceNotice {
            days: 3,
            digest: false,
        }),
        due: Some(DueNotice { digest: true }),
        renewal: None,
    };
    let categories = store.notice_rules().unwrap().due;
    assert_eq!(categories.len(), 2, "{categories:?}");
    assert!(categories.iter().any(|(_, notices)| *notices == adult));
    // Koha's own rows, e-mail among SMS, replace the category's.
    assert_eq!(
        patron_notices(&store, "A0001"),
        DueNotices {
            advance: Some(AdvanceNotice {
                days: 5,
                digest: true,
            }),
            due: None,
            // `Auto_Renewals` by e-mail, as a digest (automatic-renewal.md, item 18).
            renewal: Some(DueNotice { digest: true }),
        }
    );
    // SMS only, or nothing Koha sends: no notice, though the category has some.
    assert_eq!(patron_notices(&store, "A0002"), DueNotices::default());
    assert_eq!(patron_notices(&store, "A0006"), DueNotices::default());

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
        advance: None,
        due: Some(DueNotice { digest: false }),
        renewal: None,
    };
    let patron = patron_id(&store, "A0006");
    store
        .submit(WriteCommand::Patrons(PatronCommand::SetDueNotices {
            patron,
            notices: chosen,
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
