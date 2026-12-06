// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's purchase suggestions written by the switch and checked afterwards
//! (docs/specs/acquisitions/suggestions.md, item 29), with fictional patrons and
//! suggestions.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::CatalogCommand;
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{KohaPlan, KohaSuggestionsMigrated, SuggestionLeftover, plan};
use elzevir_app::koha_types::parse;
use elzevir_app::koha_verify::{Cause, Table, Unexplained, verify};
use elzevir_app::patrons::PatronCommand;
use elzevir_app::purchase_suggestions::{SuggestionCommand, SuggestionOutput};
use elzevir_domain::catalog::MatchRule;
use elzevir_domain::suggestion::SuggestionStatus;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use jiff::tz::TimeZone;
use rusqlite::Connection;

const PATRONS: &str = include_str!("../../elzevir-app/tests/data/koha-patrons.sql");

/// Borrower 1 suggests and the staff member 2 (`escola`) manages; borrower 99 is not in the dump; record 501
/// came, 999 did not; branch `ZZZ` and type `DVD` are unknown to the library.
const SUGGESTIONS: &str = "
CREATE TABLE `authorised_values` (`id` int, `category` varchar(32),
  `authorised_value` varchar(80), `lib` varchar(200), `lib_opac` varchar(200));
INSERT INTO `authorised_values` VALUES (1,'OPAC_SUG','lazer','Leitura de lazer',NULL),
  (2,'SUGGEST','BSELL','Mais vendido',NULL);
CREATE TABLE `suggestions` (`suggestionid` int, `suggestedby` int, `suggesteddate` date,
  `managedby` int, `manageddate` date, `acceptedby` int, `accepteddate` date,
  `rejectedby` int, `rejecteddate` date, `lastmodificationby` int,
  `lastmodificationdate` date, `STATUS` varchar(10), `archived` tinyint(1), `note` longtext,
  `staff_note` longtext, `author` varchar(80), `title` varchar(255),
  `publishercode` varchar(255), `biblionumber` int, `reason` mediumtext,
  `patronreason` mediumtext, `branchcode` varchar(10), `itemtype` varchar(30),
  `quantity` smallint);
INSERT INTO `suggestions` VALUES
  (3,1,'2026-11-02',2,'2026-11-05',2,'2026-11-05',NULL,NULL,2,'2026-11-06','ACCEPTED',1,
   'Para o clube','Comprar em dezembro','Clara Mendes','Rios do interior','Editora Serra',
   501,'Mais vendido','Leitura de lazer','CTR','LIVRO',2),
  (4,99,'2026-10-03',NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,'ASKED',0,NULL,NULL,NULL,
   'Atlas escolar',NULL,999,NULL,NULL,'ZZZ','DVD',NULL),
  (5,NULL,'2026-10-04',NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,'REJECTED',0,NULL,NULL,
   NULL,'Contos do rio',NULL,NULL,NULL,NULL,NULL,NULL,NULL),
  (6,1,'2026-10-04',NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,'ASKED',0,NULL,NULL,NULL,
   '   ',NULL,NULL,NULL,NULL,NULL,NULL,NULL);
";

fn the_plan() -> KohaPlan {
    plan(
        format!("{PATRONS}\n{SUGGESTIONS}").as_bytes(),
        date(2026, 12, 6),
        &TimeZone::get("America/Sao_Paulo").unwrap(),
    )
    .unwrap()
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

/// A library with Koha's patrons and branches, a staff account `escola`, the record of
/// Koha's 501, and a translation of the type `LIVRO`.
fn institution(plan: &KohaPlan) -> (tempfile::TempDir, ElzevirStore, Connection) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    for batch in plan.batches() {
        submit(
            &store,
            WriteCommand::Patrons(PatronCommand::MigrateKoha(Box::new(batch))),
        );
    }
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::SetTypeTranslations(
            parse("LIVRO\twork\tclass\tText\n").unwrap(),
        )),
    );
    let db = Connection::open(path).unwrap();
    db.execute_batch(
        "INSERT OR IGNORE INTO staff_accounts (login, password_hash) VALUES ('escola', 'fixture');
         INSERT INTO works (id, title) VALUES (1, 'Rios do interior');
         INSERT INTO instances (id, work_id, title) VALUES (10, 1, 'Rios do interior');",
    )
    .unwrap();
    db.execute(
        "INSERT INTO match_keys (rule, key, instance_id) VALUES (?1, '501', 10)",
        [MatchRule::KohaBiblionumber.code()],
    )
    .unwrap();
    (dir, store, db)
}

fn switch(store: &ElzevirStore, plan: &KohaPlan) -> KohaSuggestionsMigrated {
    let (batch, _) = plan.suggestions_batch();
    match submit(
        store,
        WriteCommand::PurchaseSuggestions(SuggestionCommand::MigrateKoha(Box::new(batch))),
    ) {
        WriteOutput::PurchaseSuggestions(SuggestionOutput::KohaMigrated(done)) => done,
        other => panic!("the switch answers what it did, not {other:?}"),
    }
}

fn local(db: &Connection, koha_id: &str) -> i64 {
    db.query_row(
        "SELECT local_id FROM koha_keys WHERE kind = 11 AND koha_key = ?1",
        [koha_id],
        |row| row.get(0),
    )
    .unwrap()
}

fn reasons(db: &Connection) -> Vec<(String, String)> {
    let mut statement = db
        .prepare("SELECT list, name FROM suggestion_reasons ORDER BY list, name")
        .unwrap();
    statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn one(db: &Connection, sql: &str) -> i64 {
    db.query_row(sql, [], |row| row.get(0)).unwrap()
}

/// Patron, branch, Instance, format, status, managed by, manager, accepted on, archived.
type Stored = (
    Option<i64>,
    Option<i64>,
    Option<i64>,
    Option<String>,
    String,
    Option<i64>,
    Option<i64>,
    Option<String>,
    bool,
);

fn stored(db: &Connection, koha_id: &str) -> Stored {
    db.query_row(
        "SELECT patron_id, branch_id, instance_id, format, status, managed_by, manager_id,
                accepted_on, archived
         FROM suggestions WHERE id = ?1",
        [local(db, koha_id)],
        |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
                row.get(6)?,
                row.get(7)?,
                row.get(8)?,
            ))
        },
    )
    .unwrap()
}

#[test]
fn suggestions_come_with_their_links_and_marks_and_only_once() {
    let plan = the_plan();
    let (_dir, store, db) = institution(&plan);
    let done = switch(&store, &plan);
    assert_eq!(
        done,
        KohaSuggestionsMigrated {
            suggestions: 3,
            again: 0,
            reasons: 2,
            patron_missing: 1,
            branch_missing: 1,
            record_missing: 1,
            format_missing: 1,
        }
    );
    assert_eq!(
        reasons(&db),
        [
            ("reader".to_owned(), "Leitura de lazer".to_owned()),
            ("staff".to_owned(), "Mais vendido".to_owned()),
        ]
    );

    let staff = one(&db, "SELECT id FROM staff_accounts WHERE login = 'escola'");
    let patron = one(
        &db,
        "SELECT local_id FROM koha_keys WHERE kind = 2 AND koha_key = '1'",
    );
    let branch = one(
        &db,
        "SELECT local_id FROM koha_codes WHERE kind = 1 AND code = 'CTR'",
    );
    let row = |koha_id| stored(&db, koha_id);
    assert_eq!(
        row("3"),
        (
            Some(patron),
            Some(branch),
            Some(10),
            Some("text".to_owned()),
            "accepted".to_owned(),
            Some(staff),
            // Koha's `managedby` is the one who managed it and the one who manages it.
            Some(staff),
            Some("2026-11-05".to_owned()),
            true,
        )
    );
    assert_eq!(
        row("4"),
        (
            None,
            None,
            None,
            None,
            "pending".to_owned(),
            None,
            None,
            None,
            false
        )
    );
    assert_eq!(row("5").4, "rejected");

    // A second switch finds them by their Koha number and adds nothing.
    let again = switch(&store, &plan);
    assert_eq!((again.suggestions, again.again, again.reasons), (0, 3, 0));
    assert_eq!(one(&db, "SELECT count(*) FROM suggestions"), 3);

    // One deleted since comes back.
    db.execute("DELETE FROM suggestions WHERE id = ?1", [local(&db, "5")])
        .unwrap();
    let back = switch(&store, &plan);
    assert_eq!((back.suggestions, back.again), (1, 2));
}

#[test]
fn the_check_finds_the_suggestions_and_their_differences() {
    let plan = the_plan();
    let (_dir, store, db) = institution(&plan);
    switch(&store, &plan);
    let found = store.koha_footprint().unwrap();
    assert_eq!(found.suggestions.len(), 3);
    assert_eq!(found.suggestions["3"].patron.as_deref(), Some("1"));
    assert_eq!(found.suggestions["3"].status, SuggestionStatus::Accepted);
    let checks = verify(&plan, &[], &found);
    let check = checks
        .iter()
        .find(|check| check.table == Table::Suggestions)
        .unwrap();
    assert_eq!((check.in_dump, check.arrived), (4, 3));
    assert_eq!(
        check
            .explained
            .get(&Cause::Suggestion(SuggestionLeftover::NoTitle)),
        Some(&vec!["6".to_owned()])
    );
    assert!(check.unexplained.is_empty(), "{check:?}");

    // A title changed afterwards, and a suggestion added by hand under a Koha number,
    // are differences without a cause.
    db.execute(
        "UPDATE suggestions SET title = 'Outro' WHERE id = ?1",
        [local(&db, "3")],
    )
    .unwrap();
    db.execute(
        "INSERT INTO koha_keys (kind, koha_key, local_id) VALUES (11, '77', ?1)",
        [local(&db, "5")],
    )
    .unwrap();
    let checks = verify(&plan, &[], &store.koha_footprint().unwrap());
    let check = checks
        .iter()
        .find(|check| check.table == Table::Suggestions)
        .unwrap();
    assert_eq!(
        check.unexplained,
        [
            ("3".to_owned(), Unexplained::Field("title")),
            ("77".to_owned(), Unexplained::Extra),
        ]
    );
}
