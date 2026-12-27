// SPDX-License-Identifier: GPL-3.0-or-later
//! The choices about acquisitions (docs/specs/operations/policy-choices.md, item 129).

use super::*;

#[test]
fn the_previews_count_the_open_baskets_and_the_funds_in_use() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "INSERT INTO vendors (id, name, active, notes) VALUES (1, 'Harbour Books', 1, '');
             INSERT INTO budgets (id, description, first_day, last_day, active, locked)
                 VALUES (1, 'Books 2027', '2027-01-01', '2027-12-31', 1, 0),
                        (2, 'Books 2026', '2026-01-01', '2026-12-31', 0, 1);
             INSERT INTO funds (id, budget_id, code, code_key, name, allocated, access)
                 VALUES (1, 1, 'GEN', 'gen', 'General', 0, 'anyone'),
                        (2, 2, 'GEN', 'gen', 'General', 0, 'anyone');
             INSERT INTO baskets (id, vendor_id, name, created_on, closed_on, items_made)
                 VALUES (1, 1, 'Open', '2027-03-01', NULL, NULL),
                        (2, 1, 'Says its own', '2027-03-01', NULL, 'ordering'),
                        (3, 1, 'Closed', '2027-03-01', '2027-03-02', NULL);",
        )
        .unwrap();
    let impact = |choice, value| {
        library
            .store
            .impact(choice, value, &previewed())
            .unwrap()
            .unwrap()
    };
    assert_eq!(
        impact(
            ChoiceKey::CreateItems,
            ChoiceValue::Option(OptionName("receiving"))
        ),
        Impact::BasketsWithoutMoment { baskets: 1 }
    );
    assert_eq!(
        impact(ChoiceKey::FundValuesIncludeTax, ChoiceValue::Boolean(false)),
        Impact::FundsInUse { funds: 1 }
    );
}
