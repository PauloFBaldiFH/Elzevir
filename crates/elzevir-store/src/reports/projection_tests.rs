// SPDX-License-Identifier: GPL-3.0-or-later
//! No Studio projection reads a personal column it does not declare
//! (docs/specs/circulation/lgpd.md, item 33).

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::{Arc, Mutex};

use elzevir_app::reports::catalog::{BlockSource, BranchSource, CirculationGrouping};
use elzevir_app::reports::{BranchScope, Period};
use elzevir_app::staff::StaffId;
use elzevir_data::personal_data::PERSONAL_TABLES;
use elzevir_domain::acquisitions::budget::BudgetId;
use elzevir_domain::acquisitions::totals::FundValues;
use elzevir_domain::catalog::BranchId;
use jiff::civil::date;
use rusqlite::Connection;
use rusqlite::hooks::{AuthAction, Authorization};

use super::{circulation, fund_orders, studio};

const OPERATOR: StaffId = StaffId(7);

type Reads = Arc<Mutex<BTreeSet<(String, String)>>>;

/// A migrated database where the operator may open every projection: one branch
/// assigned for reports and one budget with one fund.
fn database(dir: &Path) -> std::path::PathBuf {
    let path = dir.join("projections.db");
    let db = crate::schema::open_writer(&path).unwrap();
    db.execute_batch(
        "INSERT INTO staff_accounts (id, login, password_hash) VALUES (7, 'studio', 'x');
         INSERT INTO staff_permissions (staff_id, permission) VALUES
            (7, 'staff_interface'), (7, 'report_studio'), (7, 'operate_desk'), (7, 'all_funds');
         INSERT INTO branches (id, name) VALUES (1, 'East');
         INSERT INTO report_branch_grants (staff_id, branch_id) VALUES (7, 1);
         INSERT INTO budgets (id, description, first_day, last_day, active, locked)
            VALUES (3, 'Year', '2024-01-01', '2024-12-31', 1, 0);
         INSERT INTO funds (id, budget_id, code, code_key, name, allocated, access)
            VALUES (4, 3, 'BOOKS', 'books', 'Books', 1000000, 'anyone');",
    )
    .unwrap();
    path
}

/// A reader connection that records every column it is asked to read.
fn recording(path: &Path) -> (Connection, Reads) {
    let mut db = crate::schema::open_reader(path).unwrap();
    let reads = Reads::default();
    let log = Arc::clone(&reads);
    db.authorizer(Some(move |context: rusqlite::hooks::AuthContext<'_>| {
        if let AuthAction::Read {
            table_name,
            column_name,
        } = context.action
        {
            log.lock()
                .unwrap()
                .insert((table_name.to_owned(), column_name.to_owned()));
        }
        Authorization::Allow
    }))
    .unwrap();
    (db, reads)
}

/// Runs everything the source's reader prepares for the Studio.
fn run(db: &mut Connection, source: BlockSource) {
    let period = Period::new(date(2024, 3, 1), date(2024, 3, 31)).unwrap();
    match source {
        BlockSource::Inventory(inventory) => {
            studio::sample_after(db, inventory, None).unwrap();
        }
        BlockSource::Assigned(BranchSource::Patrons) => {
            let rows =
                circulation::patron_totals(db, OPERATOR, BranchScope::Assigned, date(2024, 1, 1));
            assert!(
                rows.unwrap().is_some(),
                "the operator may read patron totals"
            );
        }
        BlockSource::Assigned(BranchSource::Circulation) => {
            assert!(
                circulation::comparison(db, OPERATOR, period)
                    .unwrap()
                    .is_some()
            );
            for grouping in [CirculationGrouping::Day, CirculationGrouping::Category] {
                let rows = circulation::totals(db, OPERATOR, BranchId(1), period, grouping);
                assert!(rows.unwrap().is_some(), "{grouping:?}");
            }
        }
        BlockSource::FundOrders => {
            let rows = fund_orders::read(db, OPERATOR, BudgetId(3), "", FundValues::default(), Ok);
            assert!(rows.unwrap().is_some(), "the operator may read the funds");
        }
    }
}

#[test]
fn no_projection_reads_a_personal_column_it_does_not_declare() {
    let dir = tempfile::tempdir().unwrap();
    let path = database(dir.path());
    let personal: BTreeSet<(&str, &str)> = PERSONAL_TABLES
        .iter()
        .flat_map(|table| table.personal.iter().map(|column| (table.table, *column)))
        .collect();
    for source in BlockSource::all() {
        let projection = source.projection();
        let declared: BTreeSet<(&str, &str)> = projection
            .personal
            .iter()
            .map(|field| (field.table, field.column))
            .collect();
        for origin in &declared {
            assert!(
                personal.contains(origin),
                "{}: {origin:?} is not a declared personal column",
                source.name()
            );
        }
        let (mut db, reads) = recording(&path);
        run(&mut db, source);
        let reads = reads.lock().unwrap();
        assert!(!reads.is_empty(), "{} read nothing", source.name());
        for (table, column) in reads.iter() {
            let read = (table.as_str(), column.as_str());
            assert!(
                !personal.contains(&read) || declared.contains(&read),
                "{} reads the personal column {table}.{column} without declaring it",
                source.name()
            );
        }
    }
}

#[test]
fn the_recorder_sees_a_personal_column_when_one_is_read() {
    // The proof above is only as good as the recorder: a read of the patron's name must
    // reach it, or every projection would pass by recording nothing personal.
    let dir = tempfile::tempdir().unwrap();
    let path = database(dir.path());
    let (db, reads) = recording(&path);
    db.prepare("SELECT surname FROM patrons").unwrap();
    assert!(
        reads
            .lock()
            .unwrap()
            .contains(&("patrons".to_owned(), "surname".to_owned()))
    );
}
