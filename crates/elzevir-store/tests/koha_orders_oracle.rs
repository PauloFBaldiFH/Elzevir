// SPDX-License-Identifier: GPL-3.0-or-later
//! The baskets, basket groups and order lines Koha's own code stored on the oracle
//! (`tools/koha-parity/orders_switch.pl`), switched and compared by `verify-koha`
//! (docs/specs/acquisitions/orders.md, items 27 and 28), with the lines' claims
//! (docs/specs/acquisitions/late-orders.md, items 15 and 16).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeMap;

use elzevir_app::baskets::{BasketCommand, BasketOutput};
use elzevir_app::budgets::BudgetCommand;
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::currencies::CurrencyCommand;
use elzevir_app::koha_migration::{KohaPlan, plan};
use elzevir_app::koha_verify::{basket_groups, baskets, order_claims, order_lines};
use elzevir_app::late_orders::{ClaimsSwitched, LateOrderCommand, LateOrderOutput, LateOrders};
use elzevir_app::order_lines::{LineCommand, LineId, LineOutput, LinesSwitched};
use elzevir_app::vendors::VendorCommand;
use elzevir_domain::acquisitions::currency::CurrencyCode;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use jiff::tz::TimeZone;
use rusqlite::Connection;

const PATRONS: &str = include_str!("../../elzevir-app/tests/data/koha-patrons.sql");
const ORACLE: &str = include_str!("data/koha-orders-oracle.sql");

/// The records and Items the recording names, as the catalog's switch leaves them.
const RECORDS: [&str; 4] = ["22580", "22581", "22582", "22583"];
const ITEMS: [&str; 2] = ["31961", "31962"];

fn the_plan() -> KohaPlan {
    plan(
        format!("{PATRONS}\n{ORACLE}").as_bytes(),
        date(2026, 12, 18),
        &TimeZone::UTC,
    )
    .unwrap()
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

/// What the switch's earlier steps leave: the currencies (REAL, without an ISO code on
/// the copy, as BRL), the vendors with their contract, the budget with its funds, the
/// records and the Items.
fn institution(plan: &KohaPlan) -> (tempfile::TempDir, ElzevirStore, Connection) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let names = BTreeMap::from([("REAL".to_owned(), CurrencyCode::parse("BRL").unwrap())]);
    let (currencies, _) = plan.currencies_batch(&names);
    submit(
        &store,
        WriteCommand::Currencies(CurrencyCommand::MigrateKoha(Box::new(currencies))),
    );
    for vendor in plan.vendors_batch().0.vendors {
        submit(
            &store,
            WriteCommand::Vendors(VendorCommand::MigrateKoha(Box::new(vendor))),
        );
    }
    for budget in plan.budgets_batch().0.budgets {
        submit(
            &store,
            WriteCommand::Budgets(BudgetCommand::MigrateKoha(Box::new(budget))),
        );
    }
    let db = Connection::open(path).unwrap();
    db.execute_batch(
        "INSERT INTO branches (id, name) VALUES (1, 'Central');
         INSERT INTO circulation_policies (id, name) VALUES (1, 'Empréstimo');",
    )
    .unwrap();
    for (at, number) in RECORDS.iter().enumerate() {
        let id = i64::try_from(at).unwrap() + 1;
        db.execute(
            "INSERT INTO works (id, title) VALUES (?1, 'Obra fictícia')",
            [id],
        )
        .unwrap();
        db.execute(
            "INSERT INTO instances (id, work_id, title) VALUES (?1, ?1, 'Obra fictícia')",
            [id],
        )
        .unwrap();
        db.execute(
            "INSERT INTO import_identities (origin, entity, system, external_id, instance_id)
             VALUES ('dump', 'instance', 'koha.biblionumber', ?1, ?2)",
            rusqlite::params![number, id],
        )
        .unwrap();
    }
    for (at, number) in ITEMS.iter().enumerate() {
        let id = i64::try_from(at).unwrap() + 1;
        db.execute(
            "INSERT INTO items (id, instance_id, home_branch, holding_branch, policy_id)
             VALUES (?1, 1, 1, 1, 1)",
            [id],
        )
        .unwrap();
        db.execute(
            "INSERT INTO item_origins (origin, system, external_id, item_id)
             VALUES ('dump', 'koha.itemnumber', ?1, ?2)",
            rusqlite::params![number, id],
        )
        .unwrap();
    }
    (dir, store, db)
}

/// The baskets and groups, then the lines.
fn switch(store: &ElzevirStore, plan: &KohaPlan) -> LinesSwitched {
    let (batch, _) = plan.baskets_batch();
    match submit(
        store,
        WriteCommand::Baskets(BasketCommand::MigrateKoha(Box::new(batch))),
    ) {
        WriteOutput::Baskets(BasketOutput::Switched(done)) => {
            assert_eq!((done.groups, done.baskets), (2, 3));
            assert_eq!(done.groups_not_kept, 0);
        }
        other => panic!("expected the switched baskets, got {other:?}"),
    }
    let (lines, read) = plan.order_lines_batch();
    assert_eq!(read.left, []);
    match submit(
        store,
        WriteCommand::OrderLines(LineCommand::MigrateKoha(lines)),
    ) {
        WriteOutput::OrderLines(LineOutput::Switched(done)) => *done,
        other => panic!("expected the switched lines, got {other:?}"),
    }
}

/// The local id of Koha's line `koha`.
fn line(db: &Connection, koha: &str) -> i64 {
    db.query_row(
        "SELECT local_id FROM koha_keys WHERE kind = 28 AND koha_key = ?1",
        [koha],
        |row| row.get(0),
    )
    .unwrap()
}

#[test]
fn what_koha_stored_comes_whole_and_verify_koha_finds_no_difference() {
    let plan = the_plan();
    let (_dir, store, _db) = institution(&plan);
    let done = switch(&store, &plan);
    assert_eq!(done.lines, 6);
    assert_eq!(done.left, []);
    assert_eq!((done.items, done.items_missing), (2, 0));
    assert_eq!((done.transfers, done.transfers_missing), (1, 0));
    let found = store.koha_footprint().unwrap();
    for check in [
        basket_groups(&plan, &found),
        baskets(&plan, &found),
        order_lines(&plan, &found),
    ] {
        assert_eq!(check.in_dump, check.arrived, "{check:?}");
        assert_eq!(check.unexplained, [], "{check:?}");
    }
    // Switching again adds nothing.
    let again = switch_lines_again(&store, &plan);
    assert_eq!((again.lines, again.lines_again), (0, 6));
}

fn switch_lines_again(store: &ElzevirStore, plan: &KohaPlan) -> LinesSwitched {
    match submit(
        store,
        WriteCommand::OrderLines(LineCommand::MigrateKoha(plan.order_lines_batch().0)),
    ) {
        WriteOutput::OrderLines(LineOutput::Switched(done)) => *done,
        other => panic!("expected the switched lines, got {other:?}"),
    }
}

/// Columns of a line, as stored.
type Stored = (String, Option<String>, i64, i64, i64, i64, i64, i64, i64);

fn stored(db: &Connection, koha: &str) -> Stored {
    db.query_row(
        "SELECT status, currency, list_price, discount, tax_rate, retail_tax_included,
                estimated_tax_excluded, unit, tax_value
         FROM order_lines WHERE id = ?1",
        [line(db, koha)],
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
fn each_line_keeps_koha_s_prices_status_and_history() {
    let plan = the_plan();
    let (_dir, store, db) = institution(&plan);
    switch(&store, &plan);
    // Dollars, 10% off and 5% tax added to the list price: Koha's stored figures.
    assert_eq!(
        stored(&db, "1"),
        (
            "ordered".to_owned(),
            Some("USD".to_owned()),
            20_000_000,
            100_000,
            500,
            56_700_000,
            48_600_000,
            48_600_000,
            7_290_000
        )
    );
    // A typed unit price below the estimated cost, which Koha keeps to four places.
    assert_eq!(
        stored(&db, "2"),
        (
            "ordered".to_owned(),
            None,
            59_900_000,
            125_000,
            1_200,
            67_088_000,
            52_412_500,
            31_000_000,
            3_720_000
        )
    );
    let (note, vendor_note, delivery, uncertain): (String, String, String, bool) = db
        .query_row(
            "SELECT note, vendor_note, delivery_on, uncertain FROM order_lines WHERE id = ?1",
            [line(&db, "2")],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .unwrap();
    assert_eq!(
        (
            note.as_str(),
            vendor_note.as_str(),
            delivery.as_str(),
            uncertain
        ),
        ("Conferir edicao", "Capa dura", "2027-03-15", true)
    );
    // Cancelled with a reason; cancelled by the move, without one.
    let cancellations: Vec<(String, Option<String>)> = db
        .prepare(
            "SELECT k.koha_key, c.reason FROM order_line_cancellations c
             JOIN koha_keys k ON k.kind = 28 AND k.local_id = c.line_id ORDER BY k.koha_key",
        )
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(
        cancellations,
        [
            ("3".to_owned(), Some("Esgotado na editora".to_owned())),
            ("4".to_owned(), None)
        ]
    );
    let moved_to: i64 = db
        .query_row(
            "SELECT to_line_id FROM order_line_transfers WHERE from_line_id = ?1",
            [line(&db, "4")],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(moved_to, line(&db, "6"));
    // The closed basket is in the closed group.
    let grouped: (String, String, bool) = db
        .query_row(
            "SELECT b.name, g.name, g.closed FROM basket_group_baskets gb
             JOIN baskets b ON b.id = gb.basket_id JOIN basket_groups g ON g.id = gb.group_id",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!(
        grouped,
        (
            "Livros 2027".to_owned(),
            "Remessa de marco".to_owned(),
            true
        )
    );
}

/// The claims, after the lines, as the switch sends them.
fn switch_claims(store: &ElzevirStore, plan: &KohaPlan) -> ClaimsSwitched {
    match submit(
        store,
        WriteCommand::LateOrders(LateOrderCommand::MigrateKoha(
            plan.order_claims.lines.clone(),
        )),
    ) {
        WriteOutput::LateOrders(LateOrderOutput::Switched(done)) => done,
        other => panic!("expected the switched claims, got {other:?}"),
    }
}

#[test]
fn each_line_keeps_koha_s_claims_and_verify_koha_finds_no_difference() {
    let plan = the_plan();
    assert_eq!(plan.order_claims.unreadable, 0);
    let (_dir, store, db) = institution(&plan);
    switch(&store, &plan);
    let done = switch_claims(&store, &plan);
    assert_eq!((done.claims, done.lines, done.lines_again), (4, 3, 0));
    assert!(done.missing.is_empty(), "{:?}", done.missing);
    // Recorded on 2026-12-18: the dollar line twice, the uncertain one once, and the
    // moved one, whose claim stays on the cancelled line it left.
    let day = date(2026, 12, 18);
    for (koha, claims) in [
        ("1", vec![day, day]),
        ("2", vec![day]),
        ("3", Vec::new()),
        ("4", vec![day]),
        ("5", Vec::new()),
        ("6", Vec::new()),
    ] {
        assert_eq!(
            store.claims_of(LineId(line(&db, koha))).unwrap(),
            claims,
            "line {koha}"
        );
    }
    let check = order_claims(&plan, &store.koha_footprint().unwrap());
    assert_eq!(check.in_dump, check.arrived, "{check:?}");
    assert_eq!(check.unexplained, [], "{check:?}");
    // Switching again adds no claim twice.
    let again = switch_claims(&store, &plan);
    assert_eq!((again.claims, again.lines, again.lines_again), (0, 0, 3));
}
