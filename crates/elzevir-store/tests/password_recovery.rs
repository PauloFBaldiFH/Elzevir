// SPDX-License-Identifier: GPL-3.0-or-later
//! A patron's link to choose a new password through the real store
//! (docs/specs/opac/patron-account.md, items 28 to 34).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, CatalogReader};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::password_recovery::{
    PasswordRecoveries, RecoveryCommand, RecoveryKey, RecoveryOutput, key_hash,
};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_domain::patron::{Cpf, Enrolment, PatronId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use jiff::{SignedDuration, Timestamp};
use rusqlite::Connection;

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

fn library() -> (tempfile::TempDir, ElzevirStore, Vec<PatronId>) {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::NameCodes(vec![NamedCode {
            table: CodeTable::Branch,
            code: "B1".to_owned(),
            name: "Central".to_owned(),
        }])),
    );
    let central = store.codes().unwrap().branches.first().unwrap().id;
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Adulto".to_owned(),
            enrolment: Enrolment::Months(12),
        })),
    ) else {
        panic!("no category");
    };
    let mut patrons = Vec::new();
    for (cardnumber, email) in [
        ("0042", Some("Ana@Example.org")),
        ("0043", Some("familia@example.org")),
        ("0044", Some("familia@example.org")),
        ("0045", None),
    ] {
        let WriteOutput::Patrons(PatronOutput::Added(patron)) = submit(
            &store,
            WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
                cardnumber: cardnumber.to_owned(),
                surname: "Silva".to_owned(),
                first_name: Some("Ana".to_owned()),
                preferred_name: None,
                second_email: None,
                external_id: None,
                cpf: (cardnumber == "0042").then(|| Cpf::parse("52998224725").unwrap()),
                date_of_birth: None,
                email: email.map(str::to_owned),
                phone: None,
                mobile_number: None,
                address: None,
                branch: central,
                category,
                enrolled: date(2026, 1, 31),
                expires: None,
                staff_note: None,
                reading_history: ReadingHistory::NotKept,
                extra: Vec::new(),
            }))),
        ) else {
            panic!("no patron");
        };
        patrons.push(patron);
    }
    (dir, store, patrons)
}

fn hash_of(dir: &tempfile::TempDir, patron: PatronId) -> Option<String> {
    Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT password_hash FROM patrons WHERE id = ?1",
            [patron.0],
            |row| row.get(0),
        )
        .unwrap()
}

#[test]
fn a_link_matches_one_patron_works_two_days_and_only_once() {
    let (dir, store, patrons) = library();
    let ana = *patrons.first().unwrap();
    let card = store
        .targets(&RecoveryKey::Card("0042".to_owned()))
        .unwrap();
    assert_eq!(card.len(), 1);
    let by_email = RecoveryKey::parse("ana@EXAMPLE.org ").unwrap();
    assert_eq!(store.targets(&by_email).unwrap(), card);
    let shared = RecoveryKey::parse("familia@example.org").unwrap();
    assert_eq!(store.targets(&shared).unwrap().len(), 2);

    let asked: Timestamp = "2026-12-05T12:00:00Z".parse().unwrap();
    let first = key_hash("first");
    let start = |key_hash: &str| {
        store
            .apply(RecoveryCommand::Start {
                patron: ana,
                key_hash: key_hash.to_owned(),
                at: asked,
            })
            .unwrap()
    };
    assert_eq!(start(&first), RecoveryOutput::Started);
    let target = store
        .targets(&RecoveryKey::Card("0042".to_owned()))
        .unwrap();
    assert_eq!(target.first().unwrap().asked_at, Some(asked));
    let link = store.link(&first, asked).unwrap().unwrap();
    assert_eq!((link.patron, link.cardnumber.as_str()), (ana, "0042"));
    assert!(link.cpf.is_some());

    // A new request replaces the earlier link.
    let second = key_hash("second");
    start(&second);
    assert!(store.link(&first, asked).unwrap().is_none());
    let two_days = asked + SignedDuration::from_hours(48);
    assert!(
        store
            .link(&second, two_days - SignedDuration::from_secs(1))
            .unwrap()
            .is_some()
    );
    assert!(store.link(&second, two_days).unwrap().is_none());

    let finish = |key_hash: &str, at: Timestamp| {
        store
            .apply(RecoveryCommand::Finish {
                key_hash: key_hash.to_owned(),
                password_hash: "$argon2id$new".to_owned(),
                at,
            })
            .unwrap()
    };
    assert_eq!(finish(&first, asked), RecoveryOutput::Finished(None));
    assert_eq!(hash_of(&dir, ana), None);
    assert_eq!(finish(&second, asked), RecoveryOutput::Finished(Some(ana)));
    assert_eq!(hash_of(&dir, ana).as_deref(), Some("$argon2id$new"));
    // Used once, the key works no more.
    assert_eq!(finish(&second, asked), RecoveryOutput::Finished(None));
    let audit: Vec<String> = Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .prepare("SELECT command FROM audit_log WHERE kind LIKE '%password_recovery' OR kind = 'patrons.recover_password'")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(audit.len(), 5, "two requests and three tries");
    assert!(
        audit
            .iter()
            .all(|line| !line.contains(&second) && !line.contains("argon2"))
    );
}

#[test]
fn a_late_or_withdrawn_link_does_nothing_and_anonymizing_removes_it() {
    let (dir, store, patrons) = library();
    let ana = *patrons.first().unwrap();
    let asked: Timestamp = "2026-12-05T12:00:00Z".parse().unwrap();
    let key = key_hash("late");
    store
        .apply(RecoveryCommand::Start {
            patron: ana,
            key_hash: key.clone(),
            at: asked,
        })
        .unwrap();
    let late = asked + SignedDuration::from_hours(49);
    assert_eq!(
        store
            .apply(RecoveryCommand::Finish {
                key_hash: key.clone(),
                password_hash: "$argon2id$late".to_owned(),
                at: late,
            })
            .unwrap(),
        RecoveryOutput::Finished(None)
    );
    assert_eq!(hash_of(&dir, ana), None);

    let withdrawn = key_hash("withdrawn");
    store
        .apply(RecoveryCommand::Start {
            patron: ana,
            key_hash: withdrawn.clone(),
            at: asked,
        })
        .unwrap();
    store
        .apply(RecoveryCommand::Withdraw {
            key_hash: withdrawn.clone(),
        })
        .unwrap();
    assert!(store.link(&withdrawn, asked).unwrap().is_none());

    let kept = key_hash("kept");
    store
        .apply(RecoveryCommand::Start {
            patron: ana,
            key_hash: kept.clone(),
            at: asked,
        })
        .unwrap();
    submit(&store, WriteCommand::Patrons(PatronCommand::Anonymize(ana)));
    assert!(store.link(&kept, asked).unwrap().is_none());
    let rows: i64 = Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .query_row("SELECT count(*) FROM patron_password_recovery", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(rows, 0);
    assert!(
        store
            .targets(&RecoveryKey::Card("0042".to_owned()))
            .unwrap()
            .is_empty()
    );
    assert!(
        store
            .apply(RecoveryCommand::Start {
                patron: ana,
                key_hash: key_hash("again"),
                at: asked,
            })
            .is_err()
    );
}
