// SPDX-License-Identifier: GPL-3.0-or-later
//! The lines still awaited moved to another budget at the year close, through the writer
//! (docs/specs/acquisitions/budgets.md, items 25 and 26; orders.md, item 22).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::budgets::{
    BudgetChangeRefusal, BudgetCommand, BudgetOutput, Budgets, BudgetsError, FundMoved, LineMove,
};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::acquisitions::amount::{AMOUNT_SCALE, Amount};
use elzevir_domain::acquisitions::budget::BudgetId;
use elzevir_domain::acquisitions::fund::{FundCode, FundId};
use elzevir_domain::acquisitions::totals::PriceRounding;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use rusqlite::Connection;

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    admin: StaffId,
}

impl Library {
    fn connection(&self) -> Connection {
        Connection::open(self.dir.path().join("elzevir.db")).unwrap()
    }

    fn fund_of(&self, line: i64) -> i64 {
        self.connection()
            .query_row(
                "SELECT fund_id FROM order_lines WHERE id = ?1",
                [line],
                |row| row.get(0),
            )
            .unwrap()
    }

    fn allocated(&self, fund: i64) -> i64 {
        self.connection()
            .query_row("SELECT allocated FROM funds WHERE id = ?1", [fund], |row| {
                row.get(0)
            })
            .unwrap()
    }
}

/// One line of fund `fund` in basket `basket`, costing `price` units each, estimated and
/// paid alike.
fn line(id: i64, basket: i64, fund: i64, quantity: i64, received: i64, status: &str) -> String {
    let price = 10 * AMOUNT_SCALE;
    format!(
        "INSERT INTO order_lines (id, basket_id, instance_id, fund_id, quantity, received, rate,
             list_includes_tax, list_price, discount, tax_rate, retail, replacement, estimated,
             unit, retail_tax_included, retail_tax_excluded, estimated_tax_included,
             estimated_tax_excluded, unit_tax_included, unit_tax_excluded, tax_value, status,
             created_on)
         VALUES ({id}, {basket}, 10, {fund}, {quantity}, {received}, 100000, 1, {price}, 0, 0,
             {price}, {price}, {price}, {price}, {price}, {price}, {price}, {price}, {price},
             {price}, 0, '{status}', '2026-03-01');"
    )
}

/// Budget 1 (2026, closed) with funds LIV (100), INF under it (40) and RAR (50); budget 2
/// (2027, active) with `liv` (5) and INF (0); budget 3 active and locked; budget 4
/// inactive. Lines: LIV ordered 2 (1), received 1 (2), cancelled (3), a standing basket's
/// line of no copies (7); INF new (4) and received 1 (5) with a shipping cost of 5; RAR
/// ordered (6). A closed invoice adjusts LIV by 4; an open one adjusts INF by 7, which
/// counts nowhere.
fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let created = store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: "chefia".to_owned(),
            password_hash: String::new(),
            permissions: [Permission::StaffInterface, Permission::Budgets]
                .into_iter()
                .collect(),
        }))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::StaffCreated(admin) = created else {
        panic!("expected an account, got {created:?}")
    };
    let unit = AMOUNT_SCALE;
    let mut sql = format!(
        "INSERT INTO currencies VALUES ('BRL', 'R$', 1, 1, 100000, 'active');
         INSERT INTO works (id, title) VALUES (1, 'Romance fictício');
         INSERT INTO instances (id, work_id, title) VALUES (10, 1, 'Romance fictício');
         INSERT INTO vendors (id, name, active, notes) VALUES (1, 'Livraria Fictícia', 1, '');
         INSERT INTO baskets (id, vendor_id, name, standing, created_on)
             VALUES (1, 1, 'Livros', 0, '2026-03-01'), (2, 1, 'Jornais', 1, '2026-03-01');
         INSERT INTO budgets (id, description, first_day, last_day, active, locked)
             VALUES (1, 'Livros 2026', '2026-01-01', '2026-12-31', 0, 0),
                    (2, 'Livros 2027', '2027-01-01', '2027-12-31', 1, 0),
                    (3, 'Trancado', '2027-01-01', '2027-12-31', 1, 1),
                    (4, 'Inativo', '2027-01-01', '2027-12-31', 0, 0);
         INSERT INTO funds (id, budget_id, parent_id, code, code_key, name, allocated, access)
             VALUES (10, 1, NULL, 'LIV', 'liv', 'Livros', {}, 'anyone'),
                    (11, 1, 10, 'INF', 'inf', 'Infantis', {}, 'anyone'),
                    (12, 1, NULL, 'RAR', 'rar', 'Raros', {}, 'anyone'),
                    (20, 2, NULL, 'liv', 'liv', 'Livros', {}, 'anyone'),
                    (21, 2, NULL, 'INF', 'inf', 'Infantis', 0, 'anyone'),
                    (30, 3, NULL, 'LIV', 'liv', 'Livros', 0, 'anyone');
         INSERT INTO invoices (id, vendor_id, number, number_key, shipping, shipping_fund_id,
                 closed_on)
             VALUES (1, 1, 'NF-1', 'nf-1', {}, 11, NULL),
                    (2, 1, 'NF-2', 'nf-2', NULL, NULL, '2026-06-01'),
                    (3, 1, 'NF-3', 'nf-3', NULL, NULL, NULL);
         INSERT INTO invoice_adjustments (invoice_id, amount, fund_id, encumber_while_open)
             VALUES (2, {}, 10, 0), (3, {}, 11, 0);",
        100 * unit,
        40 * unit,
        50 * unit,
        5 * unit,
        5 * unit,
        4 * unit,
        7 * unit,
    );
    for row in [
        line(1, 1, 10, 2, 0, "ordered"),
        line(2, 1, 10, 1, 1, "complete"),
        line(3, 1, 10, 3, 0, "cancelled"),
        line(4, 1, 11, 1, 0, "new"),
        line(5, 1, 11, 1, 1, "complete"),
        line(6, 1, 12, 1, 0, "ordered"),
        line(7, 2, 10, 0, 0, "ordered"),
    ] {
        sql.push_str(&row);
    }
    Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(&sql)
        .unwrap();
    Library { dir, store, admin }
}

fn moving(from: i64, to: i64, move_unspent: bool) -> BudgetCommand {
    BudgetCommand::MoveLines(LineMove {
        from: BudgetId(from),
        to: BudgetId(to),
        move_unspent,
        include_tax: true,
        rounding: PriceRounding::Exact,
    })
}

fn units(units: i64) -> Amount {
    Amount::from_millionths(units * AMOUNT_SCALE).unwrap()
}

fn refusal(library: &Library, command: BudgetCommand) -> BudgetChangeRefusal {
    match library.store.change_budgets(library.admin, command) {
        Err(BudgetsError::Refused(refusal)) => refusal,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn awaited_lines_move_to_the_funds_with_the_same_code_and_take_what_was_left() {
    let library = library();
    let moved = library
        .store
        .change_budgets(library.admin, moving(1, 2, true))
        .unwrap();
    let report = |fund: i64, code: &str, to: Option<i64>, lines: usize, unspent: i64| FundMoved {
        fund: FundId(fund),
        code: FundCode::parse(code).unwrap(),
        to: to.map(FundId),
        lines,
        unspent_moved: units(unspent),
        carried_on: None,
    };
    // LIV spent 10 itself, 4 adjusted, 10 under INF and 5 of shipping: 100 - 29 is left;
    // INF spent 15, its open invoice's adjustment not counted.
    assert_eq!(
        moved,
        BudgetOutput::LinesMoved(vec![
            report(11, "INF", Some(21), 1, 25),
            report(10, "LIV", Some(20), 2, 71),
            report(12, "RAR", None, 0, 0),
        ])
    );
    // The awaited lines, the standing basket's too, moved; received, cancelled and
    // unmatched ones stayed.
    let funds: Vec<i64> = (1..=7).map(|line| library.fund_of(line)).collect();
    assert_eq!(funds, [20, 10, 10, 21, 11, 12, 20]);
    assert_eq!(library.allocated(20), 76 * AMOUNT_SCALE);
    assert_eq!(library.allocated(21), 25 * AMOUNT_SCALE);
    assert_eq!(library.allocated(10), 100 * AMOUNT_SCALE);
    let version: i64 = library
        .connection()
        .query_row(
            "SELECT row_version FROM order_lines WHERE id = 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(version, 2);
}

/// Koha adds the same money again at every run (docs/specs/acquisitions/budgets.md, item 25;
/// audit of rules, ACQ-3).
#[test]
fn what_a_fund_left_is_carried_once() {
    let library = library();
    let close = |unspent: bool| {
        let moved = library
            .store
            .change_budgets(library.admin, moving(1, 2, unspent))
            .unwrap();
        let BudgetOutput::LinesMoved(funds) = moved else {
            panic!("expected a move, got {moved:?}")
        };
        funds
            .into_iter()
            .map(|fund| {
                (
                    fund.code.as_str().to_owned(),
                    fund.unspent_moved,
                    fund.carried_on.is_some(),
                )
            })
            .collect::<Vec<_>>()
    };
    let row = |code: &str, unspent: i64, carried: bool| (code.to_owned(), units(unspent), carried);
    // Moving the lines alone carries nothing, so the money still goes with the next one.
    close(false);
    assert_eq!(
        close(true),
        [
            row("INF", 25, false),
            row("LIV", 71, false),
            row("RAR", 0, false)
        ]
    );
    // The page sent again, or the close done again another day.
    assert_eq!(
        close(true),
        [
            row("INF", 0, true),
            row("LIV", 0, true),
            row("RAR", 0, false)
        ]
    );
    assert_eq!(library.allocated(20), 76 * AMOUNT_SCALE);
    assert_eq!(library.allocated(21), 25 * AMOUNT_SCALE);
    // A fund whose match was made since takes what it was still owed.
    library
        .connection()
        .execute_batch(
            "INSERT INTO funds (id, budget_id, code, code_key, name, allocated, access)
                 VALUES (22, 2, 'RAR', 'rar', 'Raros', 0, 'anyone');",
        )
        .unwrap();
    assert_eq!(
        close(true),
        [
            row("INF", 0, true),
            row("LIV", 0, true),
            row("RAR", 50, false)
        ]
    );
    assert_eq!(library.allocated(22), 50 * AMOUNT_SCALE);
}

#[test]
fn without_asking_the_amounts_stay_and_a_second_move_finds_nothing() {
    let library = library();
    let moved = library
        .store
        .change_budgets(library.admin, moving(1, 2, false))
        .unwrap();
    let BudgetOutput::LinesMoved(funds) = moved else {
        panic!("expected a move, got {moved:?}")
    };
    assert!(funds.iter().all(|fund| fund.unspent_moved == Amount::ZERO));
    assert_eq!(library.allocated(20), 5 * AMOUNT_SCALE);
    let again = library
        .store
        .change_budgets(library.admin, moving(1, 2, false))
        .unwrap();
    let BudgetOutput::LinesMoved(funds) = again else {
        panic!("expected a move, got {again:?}")
    };
    assert!(funds.iter().all(|fund| fund.lines == 0));
}

#[test]
fn the_same_an_unknown_an_inactive_or_a_locked_budget_is_refused_and_nothing_moves() {
    let library = library();
    assert_eq!(
        refusal(&library, moving(1, 1, true)),
        BudgetChangeRefusal::SameBudget
    );
    assert_eq!(
        refusal(&library, moving(9, 2, true)),
        BudgetChangeRefusal::UnknownBudget(BudgetId(9))
    );
    assert_eq!(
        refusal(&library, moving(1, 9, true)),
        BudgetChangeRefusal::UnknownBudget(BudgetId(9))
    );
    assert_eq!(
        refusal(&library, moving(1, 4, true)),
        BudgetChangeRefusal::Inactive
    );
    assert_eq!(
        refusal(&library, moving(1, 3, true)),
        BudgetChangeRefusal::Locked
    );
    assert_eq!(library.fund_of(1), 10);
    assert_eq!(library.allocated(30), 0);
}

/// What Koha's `MoveOrders` did with the same budgets, funds and lines, recorded on the
/// oracle by `tools/koha-parity/orders_move.pl` (orders.md, items 22 and 28).
const MOVE_ORACLE: &str = include_str!("data/koha-order-move-oracle.tsv");

/// Millionths as Koha's amounts print, with two places.
fn two_places(millionths: i64) -> String {
    format!(
        "{}.{:02}",
        millionths / AMOUNT_SCALE,
        millionths % AMOUNT_SCALE / (AMOUNT_SCALE / 100)
    )
}

/// The recorder's name of fund `fund`: its budget and code.
fn fund_name(library: &Library, fund: i64) -> String {
    library
        .connection()
        .query_row(
            "SELECT budget_id || ':' || code FROM funds WHERE id = ?1",
            [fund],
            |row| row.get(0),
        )
        .unwrap()
}

/// Where each line is and each fund's amount, as the recorder prints them.
fn state(library: &Library, scenario: &str) -> Vec<String> {
    let mut rows: Vec<String> = (1..=7)
        .map(|line| {
            let name = fund_name(library, library.fund_of(line));
            format!("{scenario}\tline {line}\t{}", name.replacen(':', " ", 1))
        })
        .collect();
    let mut funds: Vec<(String, i64)> = [10, 11, 12, 20, 21, 30]
        .into_iter()
        .map(|fund| (fund_name(library, fund), library.allocated(fund)))
        .collect();
    funds.sort();
    rows.extend(
        funds
            .into_iter()
            .map(|(name, amount)| format!("{scenario}\tamount {name}\t{}", two_places(amount))),
    );
    rows
}

/// The recorder's report of a move: each fund by the code of its match, or by its own
/// code when it has none.
fn report(library: &Library, scenario: &str, moved: &BudgetOutput) -> Vec<String> {
    let BudgetOutput::LinesMoved(funds) = moved else {
        panic!("expected a move, got {moved:?}")
    };
    let mut rows: Vec<(String, String)> = funds
        .iter()
        .map(|fund| match fund.to {
            Some(to) => {
                let name = fund_name(library, to.0);
                let code = name.split_once(':').unwrap().1.to_owned();
                let unspent = two_places(fund.unspent_moved.millionths());
                (code, format!("lines {}, unspent {unspent}", fund.lines))
            }
            None => (
                fund.code.as_str().to_owned(),
                "budget_code_not_exists".to_owned(),
            ),
        })
        .collect();
    rows.sort();
    rows.into_iter()
        .map(|(code, text)| format!("{scenario}\tfund {code}\t{text}"))
        .collect()
}

fn moved(library: &Library, scenario: &str, unspent: bool) -> Vec<String> {
    let done = library
        .store
        .change_budgets(library.admin, moving(1, 2, unspent))
        .unwrap();
    let mut rows = report(library, scenario, &done);
    rows.extend(state(library, scenario));
    rows
}

#[test]
fn moving_lines_does_what_koha_s_move_orders_did_on_the_oracle() {
    let mut recorded = moved(&library(), "unspent", true);
    let library_kept = library();
    recorded.extend(moved(&library_kept, "kept", false));
    recorded.extend(moved(&library_kept, "again", false));
    // Where Koha does nothing, Elzevir refuses with a reason and nothing changes.
    let refused = library();
    for (scenario, to, why) in [
        ("same", 1, BudgetChangeRefusal::SameBudget),
        (
            "unknown",
            9,
            BudgetChangeRefusal::UnknownBudget(BudgetId(9)),
        ),
        ("inactive", 4, BudgetChangeRefusal::Inactive),
    ] {
        assert_eq!(refusal(&refused, moving(1, to, true)), why);
        recorded.push(format!("{scenario}\treport\tnothing"));
        recorded.extend(state(&refused, scenario));
    }
    let (locked, koha): (Vec<&str>, Vec<&str>) = MOVE_ORACLE
        .lines()
        .partition(|row| row.starts_with("locked\t"));
    assert_eq!(recorded, koha);
    // Koha moves the lines and the unspent amount into a locked budget too; Elzevir
    // refuses it (budgets.md, item 26).
    assert!(locked.contains(&"locked\tline 1\t3 LIV"));
    assert!(locked.contains(&"locked\tamount 3:LIV\t71.00"));
    assert_eq!(
        refusal(&refused, moving(1, 3, true)),
        BudgetChangeRefusal::Locked
    );
    assert_eq!(refused.fund_of(1), 10);
}
