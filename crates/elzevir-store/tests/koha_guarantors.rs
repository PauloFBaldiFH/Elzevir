// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's guarantors through the real store (docs/specs/circulation/guarantors.md,
//! item 15).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{KohaGuarantorsMigrated, KohaPlan, LinkLeftover, plan};
use elzevir_app::patrons::{PatronCommand, PatronDesk as _, PatronOutput};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use jiff::tz::TimeZone;
use rusqlite::Connection;

const GUARANTORS: &str = include_str!("../../elzevir-app/tests/data/koha-guarantors.sql");

fn run(store: &ElzevirStore, command: PatronCommand) -> PatronOutput {
    match store
        .submit(WriteCommand::Patrons(command))
        .unwrap()
        .wait()
        .unwrap()
    {
        WriteOutput::Patrons(output) => output,
        other => panic!("unexpected output {other:?}"),
    }
}

fn the_plan() -> KohaPlan {
    plan(
        GUARANTORS.as_bytes(),
        date(2026, 12, 5),
        &TimeZone::get("America/Sao_Paulo").unwrap(),
    )
    .unwrap()
}

fn guarantors(store: &ElzevirStore, plan: &KohaPlan) -> KohaGuarantorsMigrated {
    let mut done = KohaGuarantorsMigrated::default();
    for batch in plan.guarantor_batches() {
        let PatronOutput::KohaGuarantorsMigrated(write) =
            run(store, PatronCommand::MigrateKohaGuarantors(Box::new(batch)))
        else {
            panic!("not a guarantor migration");
        };
        done.add(&write);
    }
    done
}

fn rows<T: rusqlite::types::FromSql>(connection: &Connection, sql: &str) -> Vec<Vec<T>> {
    let mut statement = connection.prepare(sql).unwrap();
    let width = statement.column_count();
    statement
        .query_map([], |row| (0..width).map(|at| row.get(at)).collect())
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

#[test]
fn the_plan_reads_rules_links_and_choices() {
    let plan = the_plan();
    let read = &plan.guarantors_read;
    assert_eq!(plan.relationships, ["pai", "mãe", "avó"]);
    assert_eq!(read.relationships_left, 1, "a repeated name");
    // `ChildNeedsGuarantor` makes every category that `can_be_guarantee` require one.
    assert_eq!((read.categories_allowed, read.categories_required), (0, 2));
    assert_eq!(
        read.categories_limited, 4,
        "the preference reaches every category"
    );
    assert_eq!((read.outside, read.outside_left, read.views), (1, 1, 2));
    let left = |why| read.links_left.get(&why).copied().unwrap_or(0);
    assert_eq!(left(LinkLeftover::Patron), 2);
    assert_eq!(left(LinkLeftover::Itself), 1);
    assert_eq!(left(LinkLeftover::Category), 1);
    assert_eq!(left(LinkLeftover::TooMany), 0);
    assert_eq!(plan.links.len(), 3);
}

/// Koha's two lists of the long overdue run become a mark on each category (account.md,
/// item 25a): the list to skip wins, and codes are compared in capital letters.
#[test]
fn the_categories_the_long_overdue_run_leaves_alone_are_marked() {
    let spared = |only: &str, skipped: &str| {
        let with = format!(
            "('DefaultLongOverduePatronCategories','{only}'),\
             ('DefaultLongOverdueSkipPatronCategories','{skipped}'),('OpacUserCSS','')"
        );
        let dump = GUARANTORS.replace("('OpacUserCSS','')", &with);
        assert_ne!(dump, GUARANTORS);
        let zone = TimeZone::get("America/Sao_Paulo").unwrap();
        let plan = plan(dump.as_bytes(), date(2026, 12, 5), &zone).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("elzevir.db");
        let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
        for batch in plan.batches() {
            run(&store, PatronCommand::MigrateKoha(Box::new(batch)));
        }
        let mut names: Vec<String> = store
            .categories()
            .unwrap()
            .into_iter()
            .filter(|category| category.long_overdue_spared)
            .map(|category| category.name)
            .collect();
        names.sort();
        names
    };
    assert!(spared("", "").is_empty());
    assert_eq!(spared("ADU,vis", ""), ["Estudante", "Infantil"]);
    assert_eq!(spared("ADU,VIS", "est"), ["Estudante"]);
}

#[test]
fn the_switch_brings_the_guarantors_once() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("elzevir.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let plan = the_plan();
    for batch in plan.batches() {
        run(&store, PatronCommand::MigrateKoha(Box::new(batch)));
    }
    let done = guarantors(&store, &plan);
    assert_eq!(
        (done.relationships, done.links, done.already, done.missing),
        (3, 3, 0, 0)
    );

    let connection = Connection::open(&path).unwrap();
    let categories: Vec<Vec<Option<String>>> = rows(
        &connection,
        "SELECT name, CAST(guarantee AS TEXT), CAST(may_guarantee AS TEXT),
                CAST(guarantees_limit AS TEXT), CAST(family_limit AS TEXT)
         FROM patron_categories ORDER BY name",
    );
    let some = |text: &str| Some(text.to_owned());
    assert_eq!(
        categories,
        [
            vec![
                some("Adulto"),
                some("0"),
                some("1"),
                some("1000"),
                some("2000")
            ],
            vec![some("Estudante"), some("2"), some("1"), None, some("2000")],
            vec![some("Infantil"), some("2"), some("0"), None, some("2000")],
            vec![some("Visitante"), some("0"), some("1"), None, some("2000")],
        ]
    );
    let links: Vec<Vec<Option<String>>> = rows(
        &connection,
        "SELECT e.cardnumber, o.cardnumber, g.name, g.relationship
         FROM patron_guarantors g JOIN patrons e ON e.id = g.guarantee_id
         LEFT JOIN patrons o ON o.id = g.guarantor_id
         ORDER BY e.cardnumber, o.cardnumber",
    );
    assert_eq!(
        links,
        [
            vec![some("G0003"), None, some("Maria Souza"), some("avó")],
            vec![some("G0003"), some("G0001"), None, some("mãe")],
            vec![some("G0003"), some("G0002"), None, some("pai")],
            vec![some("G0004"), some("G0001"), None, some("mãe")],
        ]
    );
    let views: Vec<Vec<i64>> = rows(
        &connection,
        "SELECT guarantor_sees_checkouts, guarantor_sees_fines FROM patrons
         ORDER BY cardnumber",
    );
    assert_eq!(views, [[0, 0], [0, 0], [1, 0], [0, 1], [0, 0]]);

    // A second run adds nothing.
    for batch in plan.batches() {
        run(&store, PatronCommand::MigrateKoha(Box::new(batch)));
    }
    let again = guarantors(&store, &plan);
    assert_eq!((again.relationships, again.links, again.already), (0, 0, 3));
    let count: Vec<Vec<i64>> = rows(&connection, "SELECT count(*) FROM patron_guarantors");
    assert_eq!(count, [[4]]);
}

#[test]
fn the_library_s_own_relationships_stay_first() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("elzevir.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    run(
        &store,
        PatronCommand::SetRelationships {
            names: vec!["tutor".to_owned(), "mãe".to_owned()],
            read: None,
        },
    );
    let plan = the_plan();
    for batch in plan.batches() {
        run(&store, PatronCommand::MigrateKoha(Box::new(batch)));
    }
    let done = guarantors(&store, &plan);
    assert_eq!(done.relationships, 2);
    let connection = Connection::open(&path).unwrap();
    let names: Vec<Vec<String>> = rows(
        &connection,
        "SELECT name FROM patron_relationships ORDER BY position",
    );
    assert_eq!(names, [["tutor"], ["mãe"], ["pai"], ["avó"]]);
}
