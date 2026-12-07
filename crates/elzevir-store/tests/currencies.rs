// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's currencies through the writer (docs/specs/acquisitions/budgets.md,
//! items 1 to 6 and edge cases 4 and 5).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;

use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::currencies::{
    Currencies, CurrenciesError, CurrencyChangeRefusal, CurrencyCommand, CurrencyOutput,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::acquisitions::currency::{
    Currency, CurrencyCode, CurrencyRefusal, CurrencyState, ExchangeRate,
};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

fn open(dir: &tempfile::TempDir) -> (ElzevirStore, StaffId) {
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let created = store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: "compras".to_owned(),
            password_hash: String::new(),
            permissions: BTreeSet::from([Permission::StaffInterface, Permission::Currencies]),
        }))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::StaffCreated(staff) = created else {
        panic!("expected an account, got {created:?}")
    };
    (store, staff)
}

fn code(text: &str) -> CurrencyCode {
    CurrencyCode::parse(text).unwrap()
}

fn currency(text: &str, symbol: &str, rate: &str, state: CurrencyState) -> Currency {
    Currency {
        code: code(text),
        symbol: symbol.to_owned(),
        symbol_first: true,
        symbol_space: text != "BRL",
        rate: ExchangeRate::parse(rate).unwrap(),
        state,
    }
}

fn refusal(result: Result<CurrencyOutput, CurrenciesError>) -> CurrencyChangeRefusal {
    match result {
        Err(CurrenciesError::Refused(refusal)) => refusal,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

/// Codes and states, in the order the port lists them.
fn listed(store: &ElzevirStore) -> Vec<(String, CurrencyState, i64)> {
    store
        .currencies()
        .unwrap()
        .into_iter()
        .map(|currency| {
            (
                currency.code.to_string(),
                currency.state,
                currency.rate.scaled(),
            )
        })
        .collect()
}

#[test]
fn the_first_currency_is_the_library_s_own_and_has_rate_one() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    assert!(store.currencies().unwrap().is_empty());
    let offered = currency("USD", "US$", "5.43", CurrencyState::Offered);
    assert_eq!(
        refusal(store.change(staff, CurrencyCommand::Add(offered))),
        CurrencyChangeRefusal::NoActive
    );
    let real = currency("BRL", " R$ ", "3", CurrencyState::Active);
    assert_eq!(
        store.change(staff, CurrencyCommand::Add(real)).unwrap(),
        CurrencyOutput::Saved {
            code: code("BRL"),
            former_active: None
        }
    );
    let stored = store.currencies().unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].symbol, "R$", "trimmed");
    assert_eq!(stored[0].rate, ExchangeRate::ONE, "the active rate is 1");
}

#[test]
fn making_another_currency_active_takes_the_flag_from_the_old_one() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    for added in [
        currency("BRL", "R$", "1", CurrencyState::Active),
        currency("USD", "US$", "5.43", CurrencyState::Offered),
        currency("EUR", "€", "6.1", CurrencyState::Archived),
    ] {
        store.change(staff, CurrencyCommand::Add(added)).unwrap();
    }
    assert_eq!(
        listed(&store),
        [
            ("BRL".to_owned(), CurrencyState::Active, 100_000),
            ("EUR".to_owned(), CurrencyState::Archived, 610_000),
            ("USD".to_owned(), CurrencyState::Offered, 543_000),
        ]
    );
    // Edge case 4: EUR becomes active; BRL loses the flag and keeps its rate.
    let euro = currency("EUR", "€", "6.1", CurrencyState::Active);
    assert_eq!(
        store.change(staff, CurrencyCommand::Edit(euro)).unwrap(),
        CurrencyOutput::Saved {
            code: code("EUR"),
            former_active: Some(code("BRL"))
        }
    );
    assert_eq!(
        listed(&store),
        [
            ("EUR".to_owned(), CurrencyState::Active, 100_000),
            ("BRL".to_owned(), CurrencyState::Offered, 100_000),
            ("USD".to_owned(), CurrencyState::Offered, 543_000),
        ]
    );
    // A new currency can take the place too.
    let pound = currency("GBP", "£", "7", CurrencyState::Active);
    assert_eq!(
        store.change(staff, CurrencyCommand::Add(pound)).unwrap(),
        CurrencyOutput::Saved {
            code: code("GBP"),
            former_active: Some(code("EUR"))
        }
    );
    // Saving the active one again changes nothing else.
    let pound = currency("GBP", "GB£", "1", CurrencyState::Active);
    assert_eq!(
        store.change(staff, CurrencyCommand::Edit(pound)).unwrap(),
        CurrencyOutput::Saved {
            code: code("GBP"),
            former_active: None
        }
    );
    assert_eq!(store.currencies().unwrap()[0].symbol, "GB£");
}

#[test]
fn the_active_currency_stays_until_another_takes_its_place() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    let real = currency("BRL", "R$", "1", CurrencyState::Active);
    store.change(staff, CurrencyCommand::Add(real)).unwrap();
    store
        .change(
            staff,
            CurrencyCommand::Add(currency("USD", "US$", "5.43", CurrencyState::Offered)),
        )
        .unwrap();
    for state in [CurrencyState::Offered, CurrencyState::Archived] {
        let demoted = currency("BRL", "R$", "1", state);
        assert_eq!(
            refusal(store.change(staff, CurrencyCommand::Edit(demoted))),
            CurrencyChangeRefusal::NoActive
        );
    }
    // Edge case 5: the active currency cannot be deleted; another one can.
    assert_eq!(
        refusal(store.change(staff, CurrencyCommand::Delete(code("BRL")))),
        CurrencyChangeRefusal::ActiveDeleted
    );
    assert_eq!(
        store
            .change(staff, CurrencyCommand::Delete(code("USD")))
            .unwrap(),
        CurrencyOutput::Deleted(code("USD"))
    );
    assert_eq!(
        refusal(store.change(staff, CurrencyCommand::Delete(code("USD")))),
        CurrencyChangeRefusal::Unknown(code("USD"))
    );
}

#[test]
fn codes_are_used_once_and_edits_name_an_existing_one() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    let real = currency("BRL", "R$", "1", CurrencyState::Active);
    store
        .change(staff, CurrencyCommand::Add(real.clone()))
        .unwrap();
    assert_eq!(
        refusal(store.change(staff, CurrencyCommand::Add(real))),
        CurrencyChangeRefusal::Taken(code("BRL"))
    );
    let dollar = currency("USD", "US$", "5.43", CurrencyState::Offered);
    assert_eq!(
        refusal(store.change(staff, CurrencyCommand::Edit(dollar))),
        CurrencyChangeRefusal::Unknown(code("USD"))
    );
    let long = currency("USD", "US dollar", "5.43", CurrencyState::Offered);
    assert_eq!(
        refusal(store.change(staff, CurrencyCommand::Add(long))),
        CurrencyChangeRefusal::Invalid(CurrencyRefusal::SymbolLength { length: 9 })
    );
    assert_eq!(store.currencies().unwrap().len(), 1);
}

#[test]
fn the_audit_log_names_the_change() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    let real = currency("BRL", "R$", "1", CurrencyState::Active);
    store.change(staff, CurrencyCommand::Add(real)).unwrap();
    drop(store);
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let kind: String = connection
        .query_row(
            "SELECT kind FROM audit_log ORDER BY seq DESC LIMIT 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(kind, "acquisitions.add_currency");
}
