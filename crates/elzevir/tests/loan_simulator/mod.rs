// SPDX-License-Identifier: GPL-3.0-or-later
//! The pages of the loan simulator (docs/specs/circulation/loan-simulator.md, items 1 to 9).

use super::several_items::three_items;
use super::*;

/// Three Items lent for `length` of `unit`, up to `most` at a time.
fn lending(data: &Path, (length, unit): (&str, &str), most: &str) -> i64 {
    let ana = three_items(data, false);
    let store = open(data);
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: [
                ("issuelength", length),
                ("lengthunit", unit),
                ("maxissueqty", most),
                ("finedays", "2"),
            ]
            .map(|(rule, value)| (rule.to_owned(), Some(value.to_owned())))
            .into(),
        })),
    );
    store.shutdown().unwrap();
    ana
}

fn loans(data: &Path) -> i64 {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row("SELECT count(*) FROM loans", [], |row| row.get(0))
        .unwrap()
}

/// From the record the desk simulates the patron: the answer, the date and the rules, and
/// nothing is lent.
#[test]
fn the_desk_simulates_a_loan_from_the_patrons_record() {
    let data = tempfile::tempdir().unwrap();
    let ana = lending(data.path(), ("14", "days"), "5");
    let (_server, address) = start(data.path());
    let staff = sign_in(address, "cir");
    let get = |path: &str| request(address, "GET", path, &staff, "");
    let page = format!("/equipe/leitores/{ana}/simular");
    let record = get(&format!("/equipe/leitores/{ana}"));
    assert!(record.contains(&format!("href=\"{page}\"")), "{record}");
    // Nothing is simulated before it is asked.
    let empty = get(&page);
    assert_status(&empty, 200);
    assert!(!empty.contains("What the loan would give"), "{empty}");

    let told = get(&format!("{page}?codigo=0001&data=2026-06-01"));
    assert_status(&told, 200);
    for text in ["What the loan would give", "<strong>14</strong>", "2026"] {
        assert!(told.contains(text), "{text}: {told}");
    }
    assert!(!told.contains("never suspends the patron"), "{told}");
    assert_eq!(loans(data.path()), 0);

    let unknown = get(&format!("{page}?codigo=9999"));
    assert_status(&unknown, 404);
    assert!(unknown.contains("No item has this barcode"), "{unknown}");
    let bad = get(&format!("{page}?codigo=0001&data=soon"));
    assert_status(&bad, 422);
    assert!(bad.contains("Type the day of the loan as a date"), "{bad}");
    assert_status(&get("/equipe/leitores/99999/simular"), 404);
}

/// On the rules page a category and a policy are simulated by who changes the rules alone,
/// and the page never takes a patron.
#[test]
fn who_changes_the_rules_simulates_a_category() {
    let data = tempfile::tempdir().unwrap();
    lending(data.path(), ("14", "hours"), "0");
    let page = "/equipe/admin/regras/simular";
    {
        let (_server, address) = start(data.path());
        let staff = sign_in(address, "cir");
        assert_status(&request(address, "GET", page, &staff, ""), 403);
    }
    let connection = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    connection
        .execute(
            "INSERT INTO staff_permissions (staff_id, permission)
             SELECT id, 'circulation_policy' FROM staff_accounts WHERE login = 'cir'",
            [],
        )
        .unwrap();
    let id = |table: &str| -> i64 {
        connection
            .query_row(&format!("SELECT min(id) FROM {table}"), [], |row| {
                row.get(0)
            })
            .unwrap()
    };
    let query = format!(
        "?category={}&policy={}",
        id("patron_categories"),
        id("circulation_policies")
    );
    let (_server, address) = start(data.path());
    let staff = sign_in(address, "cir");
    let rules = request(address, "GET", "/equipe/admin/regras", &staff, "");
    assert!(rules.contains(&format!("href=\"{page}\"")), "{rules}");
    let told = request(address, "GET", &format!("{page}{query}"), &staff, "");
    assert_status(&told, 200);
    assert!(
        told.contains("No: the rule allows no loan in this case"),
        "{told}"
    );
    // Beside the two days of suspension, that a loan by the hour never gets them.
    assert!(
        told.contains("a loan by the hour never suspends the patron"),
        "{told}"
    );
    assert!(!told.contains("name=\"leitor\""), "{told}");
}

/// checkout.md, item 34a: a hard due date that has passed is asked about, and both the
/// simulator and the rules page say it beside the rule.
#[test]
fn a_hard_due_date_that_has_passed_is_said_and_asked() {
    let data = tempfile::tempdir().unwrap();
    let ana = lending(data.path(), ("14", "days"), "5");
    let store = open(data.path());
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: [("hardduedate".to_owned(), Some("2026-06-30".to_owned()))].into(),
        })),
    );
    store.shutdown().unwrap();
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute(
            "INSERT INTO staff_permissions (staff_id, permission)
             SELECT id, 'circulation_policy' FROM staff_accounts WHERE login = 'cir'",
            [],
        )
        .unwrap();
    let (_server, address) = start(data.path());
    let staff = sign_in(address, "cir");
    let get = |path: &str| request(address, "GET", path, &staff, "");
    let said = "every loan these rules shorten to it starts overdue";
    let page = format!("/equipe/leitores/{ana}/simular?codigo=0001&data=");
    let after = get(&format!("{page}2026-07-01"));
    for text in ["before today, so it starts overdue", "hard due date", said] {
        assert!(after.contains(text), "{text}: {after}");
    }
    let before = get(&format!("{page}2026-06-10"));
    assert!(!before.contains(said), "{before}");
    let rules = get("/equipe/admin/regras");
    assert!(rules.contains(said), "{rules}");
    assert_eq!(loans(data.path()), 0);
}
