// SPDX-License-Identifier: GPL-3.0-or-later
//! No column the declaration of personal data marks enters the catalog's search index
//! (docs/specs/circulation/lgpd.md, item 27; evolution roadmap item W2-09, rule 3), with a
//! fictitious patron who has a loan, a hold and a purchase suggestion.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

mod common;

use std::num::NonZeroUsize;

use elzevir_app::catalog::CatalogReader;
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::parallelism::Parallelism;
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::search::{IndexOptions, SearchIndex, SearchQuery, SearchScope, index_pending};
use elzevir_data::personal_data::PERSONAL_TABLES;
use elzevir_domain::patron::{Cpf, Enrolment, PatronId};
use elzevir_search::TantivyIndex;
use elzevir_store::ElzevirStore;
use jiff::civil::date;
use rusqlite::Connection;

use common::imported;

/// A patron with every personal column of the record filled, who borrows an Item, holds
/// another record and suggests a purchase.
fn patron_who_borrowed(store: &ElzevirStore, connection: &Connection) -> PatronId {
    let submit = |command| store.submit(command).unwrap().wait().unwrap();
    let branch = store.codes().unwrap().branches.first().unwrap().id;
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Adulto".to_owned(),
            enrolment: Enrolment::Months(12),
        })),
    ) else {
        panic!("no category");
    };
    let WriteOutput::Patrons(PatronOutput::Added(patron)) = submit(WriteCommand::Patrons(
        PatronCommand::Add(Box::new(PatronFields {
            cardnumber: "Z0042".to_owned(),
            surname: "Quintanilha".to_owned(),
            first_name: Some("Zebedeu".to_owned()),
            preferred_name: None,
            second_email: None,
            external_id: None,
            cpf: Some(Cpf::parse("52998224725").unwrap()),
            date_of_birth: Some(date(1990, 5, 1)),
            email: Some("zebedeu@example.org".to_owned()),
            phone: Some("1133334444".to_owned()),
            mobile_number: None,
            address: Some("Rua Pirapitingui".to_owned()),
            branch,
            category,
            enrolled: date(2026, 1, 31),
            expires: None,
            staff_note: Some("Xilografista".to_owned()),
            reading_history: ReadingHistory::Kept,
            extra: Vec::new(),
        })),
    )) else {
        panic!("no patron");
    };
    // The loan, the hold and the suggestion are written beside the writer as a fixture,
    // before the index reads the catalog.
    connection
        .execute_batch(&format!(
            "INSERT INTO loans (item_id, patron_id, branch_id, issued_at, due, on_site)
                 SELECT id, {id}, {branch}, '2026-12-01T10:00:00-03:00[America/Sao_Paulo]', '2026-12-15T23:59:00-03:00[America/Sao_Paulo]', 0
                 FROM items ORDER BY id LIMIT 1;
             INSERT INTO holds (patron_id, instance_id, pickup_id, priority, placed_on,
                                created_at)
                 SELECT {id}, instance_id, {branch}, 1, '2026-12-01', '2026-12-01T10:00:00-03:00[America/Sao_Paulo]'
                 FROM items ORDER BY id LIMIT 1 OFFSET 1;
             INSERT INTO suggestions (patron_id, title, note, status, suggested_on)
                 VALUES ({id}, 'Um título', 'Pirapitingui', 'pending', '2026-12-01');",
            id = patron.0,
            branch = branch.0,
        ))
        .unwrap();
    patron
}

/// Every personal value the declaration marks in the patron's own rows.
fn personal_values(connection: &Connection, patron: PatronId) -> Vec<String> {
    let mut values = Vec::new();
    for table in PERSONAL_TABLES
        .iter()
        .filter(|table| !table.links.is_empty())
    {
        let matches = table
            .links
            .iter()
            .map(|link| format!("{link} = {}", patron.0))
            .collect::<Vec<_>>()
            .join(" OR ");
        for column in table.personal {
            let mut statement = connection
                .prepare(&format!(
                    "SELECT CAST({column} AS TEXT) FROM {} WHERE ({matches})
                         AND {column} IS NOT NULL",
                    table.table
                ))
                .unwrap();
            let found = statement
                .query_map([], |row| row.get::<_, String>(0))
                .unwrap()
                .collect::<rusqlite::Result<Vec<_>>>()
                .unwrap();
            values.extend(found);
        }
    }
    values
}

#[test]
fn no_personal_value_is_found_in_the_catalog_index() {
    let (dir, store) = imported();
    let connection = Connection::open(dir.path().join("elzevir.db")).unwrap();
    let patron = patron_who_borrowed(&store, &connection);
    let index = TantivyIndex::in_memory(Parallelism::Serial).unwrap();
    index_pending(
        &store,
        &store,
        &index,
        &IndexOptions {
            parallelism: Parallelism::Serial,
            batch: NonZeroUsize::new(1024).unwrap(),
        },
    )
    .unwrap();
    // The index holds the catalog, so a search that finds nothing below says something.
    assert!(
        index
            .search(
                &SearchQuery::words("anuario estatistico"),
                SearchScope::Staff,
                0,
                10
            )
            .unwrap()
            .total
            > 0
    );
    let values = personal_values(&connection, patron);
    for expected in [
        "Quintanilha",
        "Zebedeu",
        "52998224725",
        "Z0042",
        "Pirapitingui",
    ] {
        assert!(
            values.iter().any(|value| value.contains(expected)),
            "{expected}"
        );
    }
    for value in values {
        for scope in [SearchScope::Staff, SearchScope::Public] {
            let page = index
                .search(&SearchQuery::words(&value), scope, 0, 10)
                .unwrap();
            assert_eq!(page.total, 0, "`{value}` is found in the catalog index");
        }
    }
}
