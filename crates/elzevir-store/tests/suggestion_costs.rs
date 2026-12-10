// SPDX-License-Identifier: GPL-3.0-or-later
//! The fund, price and currency of a purchase suggestion through the real store: who may
//! name a fund, which currencies are offered, the total and what deleting a fund or a
//! currency does (docs/specs/acquisitions/budgets.md, item 21).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::currencies::{
    Currencies, CurrenciesError, CurrencyChangeRefusal, CurrencyCommand,
};
use elzevir_app::purchase_suggestions::{
    NewSuggestion, PurchaseSuggestions, SuggestionFields, SuggestionId, SuggestionRefusal,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::suggestion_cost::{CostRead, SuggestionCost, SuggestionPrice};
use elzevir_app::suggestion_record::SuggestionUpdate;
use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::currency::CurrencyCode;
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use rusqlite::Connection;

const SUGGESTION: SuggestionId = SuggestionId(1);
/// A fund anyone with an acquisitions permission may use.
const OPEN: FundId = FundId(1);
/// A fund only its owner may use.
const OWNED: FundId = FundId(2);

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    /// Purchase suggestions and budgets.
    buyer: StaffId,
    /// Purchase suggestions only.
    clerk: StaffId,
    /// Owner of [`OWNED`], with funds.
    owner: StaffId,
}

fn staff(store: &ElzevirStore, login: &str, permissions: &[Permission]) -> StaffId {
    let mut held = vec![Permission::StaffInterface, Permission::PurchaseSuggestions];
    held.extend_from_slice(permissions);
    let output = store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: login.to_owned(),
            password_hash: String::new(),
            permissions: held.into_iter().collect(),
        }))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::StaffCreated(id) = output else {
        panic!("no staff account: {output:?}");
    };
    id
}

impl Library {
    /// A library with a budget of two funds, a suggestion and, when `currencies`, BRL
    /// active, USD offered at 5.4321 and EUR archived.
    fn open(currencies: bool) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = ElzevirStore::open(
            &dir.path().join("elzevir.db"),
            &StoreConfig::default(),
            ElzevirHandler,
        )
        .unwrap();
        let buyer = staff(&store, "compras", &[Permission::Budgets]);
        let clerk = staff(&store, "balcao", &[]);
        let owner = staff(&store, "dona", &[Permission::Funds]);
        let library = Self {
            dir,
            store,
            buyer,
            clerk,
            owner,
        };
        let connection = library.connection();
        connection
            .execute_batch(
                "INSERT INTO budgets (id, description, first_day, last_day, active, locked)
                     VALUES (1, 'Livros 2027', '2027-01-01', '2027-12-31', 1, 0);
                 INSERT INTO suggestions (id, title, suggested_on)
                     VALUES (1, 'Um livro fictício', '2026-12-01');",
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO funds (id, budget_id, code, code_key, name, allocated, access, owner_id)
                 VALUES (1, 1, 'LIV', 'liv', 'Livros', 0, 'anyone', NULL),
                        (2, 1, 'RAR', 'rar', 'Raros', 0, 'owner', ?1)",
                [library.owner.0],
            )
            .unwrap();
        if currencies {
            connection
                .execute_batch(
                    "INSERT INTO currencies VALUES ('BRL', 'R$', 1, 1, 100000, 'active'),
                         ('USD', 'US$', 1, 0, 543210, 'offered'),
                         ('EUR', '€', 1, 0, 600000, 'archived');",
                )
                .unwrap();
        }
        library
    }

    fn connection(&self) -> Connection {
        Connection::open(self.dir.path().join("elzevir.db")).unwrap()
    }

    /// Saves the suggestion as `who` with `quantity` copies and `cost`.
    fn save(
        &self,
        who: StaffId,
        quantity: Option<u16>,
        cost: SuggestionCost,
    ) -> Result<(), SuggestionRefusal> {
        self.update(who, quantity, Some(cost))
    }

    /// Saves the suggestion as `who`; `None` leaves the stored cost alone.
    fn update(
        &self,
        who: StaffId,
        quantity: Option<u16>,
        cost: Option<SuggestionCost>,
    ) -> Result<(), SuggestionRefusal> {
        let fields = SuggestionFields {
            title: "Um livro fictício".to_owned(),
            quantity,
            ..SuggestionFields::default()
        };
        let update =
            SuggestionUpdate::checked(SUGGESTION, fields, None, None, cost, date(2026, 12, 7))
                .unwrap();
        self.store.update(who, update).unwrap()
    }

    fn cost(&self) -> CostRead {
        self.store.record(SUGGESTION).unwrap().unwrap().cost
    }
}

fn price(millionths: i64, currency: Option<&str>) -> SuggestionPrice {
    SuggestionPrice {
        amount: Amount::from_millionths(millionths).unwrap(),
        currency: currency.map(|code| CurrencyCode::parse(code).unwrap()),
    }
}

fn priced(millionths: i64, currency: Option<&str>) -> SuggestionCost {
    SuggestionCost {
        fund: None,
        price: Some(price(millionths, currency)),
    }
}

fn total(millionths: i64) -> Amount {
    Amount::from_millionths(millionths).unwrap()
}

#[test]
fn the_total_is_the_price_times_the_copies_times_the_rate_when_saved() {
    let library = Library::open(true);
    let cost = SuggestionCost {
        fund: Some(OPEN),
        price: Some(price(10_500_000, Some("USD"))),
    };
    library.save(library.buyer, Some(3), cost).unwrap();
    // 10.50 * 3 * 5.4321 = 171.11115.
    assert_eq!(
        library.cost(),
        CostRead {
            cost,
            total: Some(total(171_111_150))
        }
    );
    // A later rate leaves the total as it was until the suggestion is saved again.
    library
        .connection()
        .execute("UPDATE currencies SET rate = 500000 WHERE code = 'USD'", [])
        .unwrap();
    assert_eq!(library.cost().total, Some(total(171_111_150)));
    library.save(library.buyer, Some(3), cost).unwrap();
    assert_eq!(library.cost().total, Some(total(157_500_000)));
    // A save without cost fields leaves the stored cost and total as they are.
    library.update(library.clerk, Some(5), None).unwrap();
    assert_eq!(library.cost().total, Some(total(157_500_000)));
    // Without a currency the price is in the active one, and without a quantity it is
    // one copy.
    library
        .save(library.buyer, None, priced(10_500_000, None))
        .unwrap();
    assert_eq!(
        library.cost(),
        CostRead {
            cost: priced(10_500_000, Some("BRL")),
            total: Some(total(10_500_000))
        }
    );
    library
        .save(library.buyer, Some(2), SuggestionCost::default())
        .unwrap();
    assert_eq!(library.cost(), CostRead::default());
    let rows: i64 = library
        .connection()
        .query_row("SELECT count(*) FROM suggestion_costs", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(rows, 0, "a suggestion without fund or price keeps no row");
}

#[test]
fn a_library_without_currencies_keeps_the_price_at_rate_one() {
    let library = Library::open(false);
    library
        .save(library.buyer, Some(4), priced(2_500_000, None))
        .unwrap();
    assert_eq!(
        library.cost(),
        CostRead {
            cost: priced(2_500_000, None),
            total: Some(total(10_000_000))
        }
    );
    assert_eq!(
        library.save(library.buyer, Some(4), priced(2_500_000, Some("USD"))),
        Err(SuggestionRefusal::UnknownCurrency)
    );
}

#[test]
fn a_fund_is_named_only_by_staff_who_may_use_it() {
    let library = Library::open(true);
    let fund = |fund| SuggestionCost {
        fund: Some(fund),
        price: None,
    };
    assert_eq!(
        library.save(library.clerk, None, fund(OPEN)),
        Err(SuggestionRefusal::FundNotYours),
        "no acquisitions permission, no fund"
    );
    assert_eq!(
        library.save(library.buyer, None, fund(OWNED)),
        Err(SuggestionRefusal::FundNotYours),
        "only the owner uses it"
    );
    assert_eq!(
        library.save(library.buyer, None, fund(FundId(99))),
        Err(SuggestionRefusal::UnknownFund)
    );
    library.save(library.owner, None, fund(OWNED)).unwrap();
    // A fund the suggestion already names stays when someone else saves it.
    library.save(library.clerk, Some(2), fund(OWNED)).unwrap();
    assert_eq!(library.cost().cost, fund(OWNED));
    library.save(library.buyer, None, fund(OPEN)).unwrap();
    assert_eq!(library.cost().cost, fund(OPEN));
    // Deleting the fund takes it off the suggestion.
    library
        .connection()
        .execute("DELETE FROM funds WHERE id = 1", [])
        .unwrap();
    assert_eq!(library.cost(), CostRead::default());
}

#[test]
fn an_archived_currency_is_kept_only_where_it_was_named() {
    let library = Library::open(true);
    let archived = priced(1_000_000, Some("EUR"));
    assert_eq!(
        library.save(library.buyer, None, archived),
        Err(SuggestionRefusal::UnknownCurrency)
    );
    assert_eq!(
        library.save(library.buyer, None, priced(1_000_000, Some("JPY"))),
        Err(SuggestionRefusal::UnknownCurrency),
        "a code the library does not have"
    );
    library
        .connection()
        .execute(
            "UPDATE currencies SET state = 'offered' WHERE code = 'EUR'",
            [],
        )
        .unwrap();
    library.save(library.buyer, None, archived).unwrap();
    library
        .connection()
        .execute(
            "UPDATE currencies SET state = 'archived' WHERE code = 'EUR'",
            [],
        )
        .unwrap();
    library.save(library.clerk, Some(2), archived).unwrap();
    assert_eq!(library.cost().total, Some(total(12_000_000)));
}

#[test]
fn a_total_beyond_the_largest_amount_refuses_the_price() {
    let library = Library::open(true);
    let largest = priced(999_999_999_999_000_000, Some("BRL"));
    library.save(library.buyer, Some(1), largest).unwrap();
    assert_eq!(
        library.save(library.buyer, Some(2), largest),
        Err(SuggestionRefusal::TotalTooLarge)
    );
}

#[test]
fn a_currency_a_suggestion_names_cannot_be_deleted() {
    let library = Library::open(true);
    let usd = CurrencyCode::parse("USD").unwrap();
    let admin = staff(&library.store, "admin", &[Permission::Currencies]);
    library
        .save(library.buyer, None, priced(1_000_000, Some("USD")))
        .unwrap();
    match library.store.change(admin, CurrencyCommand::Delete(usd)) {
        Err(CurrenciesError::Refused(refusal)) => {
            assert_eq!(refusal, CurrencyChangeRefusal::InUse(usd));
        }
        other => panic!("expected a refusal, got {other:?}"),
    }
    library
        .save(library.buyer, None, SuggestionCost::default())
        .unwrap();
    library
        .store
        .change(admin, CurrencyCommand::Delete(usd))
        .unwrap();
}

#[test]
fn a_new_suggestion_takes_the_cost_staff_give_it() {
    let library = Library::open(true);
    let new = |title: &str, cost| NewSuggestion {
        patron: None,
        fields: SuggestionFields {
            title: title.to_owned(),
            quantity: Some(3),
            ..SuggestionFields::default()
        },
        instance: None,
        today: date(2026, 12, 10),
        limits: None,
        cost,
    };
    let cost = SuggestionCost {
        fund: Some(OPEN),
        price: Some(price(12_500_000, Some("USD"))),
    };
    let theirs = SuggestionCost {
        fund: Some(OWNED),
        ..cost
    };
    assert_eq!(
        library
            .store
            .create(Some(library.buyer), new("Outro livro", theirs))
            .unwrap(),
        Err(SuggestionRefusal::FundNotYours),
        "the same fund rule as on the suggestion's page"
    );
    let id = library
        .store
        .create(Some(library.buyer), new("Outro livro", cost))
        .unwrap()
        .unwrap();
    // 12.50 * 3 * 5.4321 = 203.70375.
    assert_eq!(
        library.store.record(id).unwrap().unwrap().cost,
        CostRead {
            cost,
            total: Some(total(203_703_750)),
        }
    );
    let read = library
        .store
        .create(None, new("Livro de leitor", cost))
        .unwrap()
        .unwrap();
    assert_eq!(
        library.store.record(read).unwrap().unwrap().cost,
        CostRead::default(),
        "a reader's suggestion carries no cost"
    );
}
