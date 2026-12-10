// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's currencies written by the switch (docs/specs/acquisitions/budgets.md, item 7).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::currencies::{Currencies, CurrencyCommand, CurrencyOutput};
use elzevir_app::koha_migration::{KohaCurrenciesBatch, KohaCurrenciesMigrated, KohaCurrency};
use elzevir_domain::acquisitions::currency::{Currency, CurrencyCode, CurrencyState, ExchangeRate};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

fn open(dir: &tempfile::TempDir) -> ElzevirStore {
    ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn koha(name: &str, code: &str, rate: &str, state: CurrencyState) -> KohaCurrency {
    KohaCurrency {
        koha_name: name.to_owned(),
        currency: Currency {
            code: CurrencyCode::parse(code).unwrap(),
            symbol: "$".to_owned(),
            symbol_first: true,
            symbol_space: false,
            rate: ExchangeRate::parse(rate).unwrap(),
            state,
        },
    }
}

fn migrate(store: &ElzevirStore, currencies: Vec<KohaCurrency>) -> KohaCurrenciesMigrated {
    let answer = store
        .submit(WriteCommand::Currencies(CurrencyCommand::MigrateKoha(
            Box::new(KohaCurrenciesBatch { currencies }),
        )))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::Currencies(CurrencyOutput::KohaMigrated(done)) = answer else {
        panic!("expected the switch's answer, got {answer:?}")
    };
    done
}

fn names(dir: &tempfile::TempDir) -> Vec<(String, String)> {
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let mut statement = connection
        .prepare("SELECT koha_name, code FROM koha_currencies ORDER BY koha_name")
        .unwrap();
    statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn batch() -> Vec<KohaCurrency> {
    vec![
        koha("REAL", "BRL", "1", CurrencyState::Active),
        koha("USD", "USD", "5.43", CurrencyState::Offered),
        koha("EURO", "EUR", "6.1", CurrencyState::Archived),
    ]
}

#[test]
fn the_switch_brings_the_currencies_and_keeps_koha_s_names() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let done = migrate(&store, batch());
    assert_eq!(
        done,
        KohaCurrenciesMigrated {
            added: 3,
            kept: 0,
            replaced_active: false
        }
    );
    let stored: Vec<_> = store
        .currencies()
        .unwrap()
        .into_iter()
        .map(|currency| (currency.code.to_string(), currency.state))
        .collect();
    assert_eq!(
        stored,
        [
            ("BRL".to_owned(), CurrencyState::Active),
            ("EUR".to_owned(), CurrencyState::Archived),
            ("USD".to_owned(), CurrencyState::Offered),
        ]
    );
    // Running it again adds nothing and keeps the names.
    let again = migrate(&store, batch());
    assert_eq!((again.added, again.kept), (0, 3));
    store.shutdown().unwrap();
    assert_eq!(
        names(&dir),
        [
            ("EURO".to_owned(), "EUR".to_owned()),
            ("REAL".to_owned(), "BRL".to_owned()),
            ("USD".to_owned(), "USD".to_owned()),
        ]
    );
}

#[test]
fn koha_s_new_active_currency_takes_the_place_of_the_elzevir_s() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    migrate(
        &store,
        vec![koha("Dolar", "USD", "1", CurrencyState::Active)],
    );
    let done = migrate(&store, batch());
    assert!(done.replaced_active);
    assert_eq!((done.added, done.kept), (2, 1));
    let active = store.currencies().unwrap();
    assert_eq!(active[0].code.as_str(), "BRL");
    assert_eq!(active[0].state, CurrencyState::Active);
    let dollar = active.iter().find(|c| c.code.as_str() == "USD").unwrap();
    assert_eq!(dollar.state, CurrencyState::Offered);
    assert_eq!(
        dollar.rate,
        ExchangeRate::ONE,
        "a code already here stays as it is"
    );
}
