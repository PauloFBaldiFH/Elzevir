// SPDX-License-Identifier: GPL-3.0-or-later
//! Order lines through the writer (docs/specs/acquisitions/orders.md, items 10, 11, 13
//! and 16).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;

use elzevir_app::accounts::SendId;
use elzevir_app::basket_groups::{BasketGroups, GroupCommand};
use elzevir_app::basket_mail::prepare_order;
use elzevir_app::baskets::{
    BasketChangeRefusal, BasketCommand, BasketDeletion, BasketHeader, BasketId, BasketOutput,
    Baskets, BasketsError, OrderMailed,
};
use elzevir_app::budgets::{BudgetChangeRefusal, BudgetCommand, Budgets, BudgetsError};
use elzevir_app::catalog::CatalogReader;
use elzevir_app::codes::CodeTable;
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::currencies::{
    Currencies, CurrenciesError, CurrencyChangeRefusal, CurrencyCommand,
};
use elzevir_app::history::{Change, HistoryReader, entry};
use elzevir_app::item_deletion::{DeleteRefusal, DeletedResult};
use elzevir_app::items::{ItemColumn, ItemFields, RowProblem};
use elzevir_app::material::ContentKind;
use elzevir_app::order_cancellations::{
    CancelReasonId, Cancellation, CancelledRecord, LineCancel, RecordKept,
};
use elzevir_app::order_duplicates::LineDuplication;
use elzevir_app::order_line_items::{
    FileCopies, FileCopy, ItemsRefusal, LineCopies, ON_ORDER, OrderItems,
};
use elzevir_app::order_lines::{
    FromSuggestion, FundCheck, FundWarned, LineChangeRefusal, LineCommand, LineId, LineOrder,
    LineOutput, LinesError, OrderLines, StoredLine,
};
use elzevir_app::order_record::ShortRecord;
use elzevir_app::order_transfers::{LineTransfer, TransferEnd, Transferred};
use elzevir_app::purchase_suggestions::SuggestionId;
use elzevir_app::serial_items::ItemsProblem;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::subscriptions::SubscriptionId;
use elzevir_app::vendors::{VendorCommand, VendorId, VendorOutput, Vendors};
use elzevir_domain::acquisitions::amount::{Amount, DecimalMark};
use elzevir_domain::acquisitions::basket::{BasketDraft, ItemsMade};
use elzevir_domain::acquisitions::basket_group::Delivery;
use elzevir_domain::acquisitions::budget::BudgetId;
use elzevir_domain::acquisitions::currency::CurrencyCode;
use elzevir_domain::acquisitions::distribution::{BranchCopies, DistributionRefusal};
use elzevir_domain::acquisitions::fund::{FundId, Percent};
use elzevir_domain::acquisitions::order_line::{LineDraft, LineRefusal, LineStatus};
use elzevir_domain::acquisitions::purchasing::Purchasing;
use elzevir_domain::acquisitions::rate::{Discount, TaxRate};
use elzevir_domain::acquisitions::totals::{Balance, FundWarning, LineState, PriceRounding};
use elzevir_domain::acquisitions::vendor::{Contact, Vendor};
use elzevir_domain::barcode::AutoBarcode;
use elzevir_domain::catalog::{BranchId, InstanceId, Money, PolicyId};
use elzevir_domain::notice_text::NoticeText;
use elzevir_domain::statement::{EntityKind, EntityRef};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::{Date, date};
use rusqlite::Connection;

#[path = "order_lines/edi_files.rs"]
mod edi_files;
#[path = "order_lines/edi_invoices.rs"]
mod edi_invoices;
#[path = "order_lines/edi_marc.rs"]
mod edi_marc;
#[path = "order_lines/edi_orders.rs"]
mod edi_orders;
#[path = "order_lines/edi_purchases_oracle.rs"]
mod edi_purchases_oracle;
#[path = "order_lines/edi_quotes.rs"]
mod edi_quotes;
#[path = "order_lines/edi_responses.rs"]
mod edi_responses;
#[path = "order_lines/edi_servers.rs"]
mod edi_servers;

const TODAY: Date = date(2027, 3, 10);
const NOVEL: InstanceId = InstanceId(10);

fn noon() -> jiff::Zoned {
    TODAY.at(12, 0, 0, 0).in_tz("America/Sao_Paulo").unwrap()
}

fn account(store: &ElzevirStore, login: &str, permissions: &[Permission]) -> StaffId {
    let created = store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: login.to_owned(),
            password_hash: String::new(),
            permissions: permissions
                .iter()
                .copied()
                .chain([Permission::StaffInterface])
                .collect::<BTreeSet<_>>(),
        }))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::StaffCreated(staff) = created else {
        panic!("expected an account, got {created:?}")
    };
    staff
}

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    buyer: StaffId,
    colleague: StaffId,
    basket: BasketId,
}

impl Library {
    fn connection(&self) -> Connection {
        Connection::open(self.dir.path().join("elzevir.db")).unwrap()
    }
}

fn amount(text: &str) -> Amount {
    Amount::parse(text, DecimalMark::Point).unwrap()
}

/// A vendor whose list prices leave tax out and are in US dollars, a basket of the
/// buyer's, a record, three funds (open, owner-only and in a locked budget) and three
/// currencies.
fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let keeper = account(&store, "fornecedores", &[Permission::Vendors]);
    let buyer = account(&store, "compras", &[Permission::Orders]);
    let colleague = account(&store, "colega", &[Permission::Orders]);
    let owner = account(&store, "dona", &[Permission::Orders]);
    Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(&format!(
            "INSERT INTO currencies VALUES ('BRL', 'R$', 1, 1, 100000, 'active'),
                 ('USD', 'US$', 1, 0, 512345, 'offered'), ('EUR', '€', 1, 0, 600000, 'archived');
             INSERT INTO works (id, title) VALUES (1, 'Romance fictício');
             INSERT INTO instances (id, work_id, title) VALUES (10, 1, 'Romance fictício');
             INSERT INTO budgets (id, description, first_day, last_day, active, locked)
                 VALUES (1, 'Livros 2027', '2027-01-01', '2027-12-31', 1, 0),
                        (2, 'Livros 2026', '2026-01-01', '2026-12-31', 1, 1);
             INSERT INTO funds (id, budget_id, code, code_key, name, allocated, access, owner_id)
                 VALUES (1, 1, 'LIV', 'liv', 'Livros', 0, 'anyone', NULL),
                        (2, 1, 'RAR', 'rar', 'Raros', 0, 'owner', {}),
                        (3, 2, 'LIV', 'liv', 'Livros', 0, 'anyone', NULL);",
            owner.0
        ))
        .unwrap();
    let purchasing = Purchasing {
        list_currency: Some(CurrencyCode::parse("USD").unwrap()),
        list_includes_tax: false,
        ..Purchasing::new_vendor()
    };
    let added = Vendors::change(
        &store,
        keeper,
        VendorCommand::Add(Vendor {
            name: "Livraria Fictícia".to_owned(),
            active: true,
            notes: String::new(),
            contacts: Vec::new(),
            purchasing,
        }),
    )
    .unwrap();
    let VendorOutput::Saved { id: vendor, .. } = added else {
        panic!("expected a vendor, got {added:?}")
    };
    let basket = basket(&store, buyer, vendor, false);
    Library {
        dir,
        store,
        buyer,
        colleague,
        basket,
    }
}

fn basket(store: &ElzevirStore, buyer: StaffId, vendor: VendorId, standing: bool) -> BasketId {
    let saved = store
        .change_baskets(
            buyer,
            BasketCommand::Add {
                send: None,
                vendor,
                header: BasketHeader {
                    basket: BasketDraft {
                        name: "Livros 2027".to_owned(),
                        standing,
                        ..BasketDraft::default()
                    },
                    contract: None,
                },
                today: TODAY,
            },
        )
        .unwrap();
    let BasketOutput::Saved { id, .. } = saved else {
        panic!("expected a basket, got {saved:?}")
    };
    id
}

fn order(fund: i64, quantity: u16) -> LineOrder {
    LineOrder {
        branches: None,
        fund: FundId(fund),
        currency: None,
        fund_check: FundCheck::Confirmed,
        items: OrderItems::Unchecked,
        terms: LineDraft {
            quantity,
            list_price: amount("20"),
            discount: Discount::from_ten_thousandths(150_000).unwrap(),
            tax_rate: TaxRate::from_ten_thousandths(500).unwrap(),
            replacement: None,
            unit: None,
            uncertain: false,
            note: " Para a sala infantil ".to_owned(),
            vendor_note: String::new(),
            delivery_on: Some(date(2027, 4, 1)),
        },
    }
}

fn add(library: &Library, actor: StaffId, order: LineOrder) -> Result<LineOutput, LinesError> {
    add_to(library, library.basket, actor, order)
}

fn add_to(
    library: &Library,
    basket: BasketId,
    actor: StaffId,
    order: LineOrder,
) -> Result<LineOutput, LinesError> {
    library.store.change_lines(
        actor,
        LineCommand::Add {
            send: None,
            basket,
            instance: NOVEL,
            order,
            rounding: PriceRounding::Exact,
            today: TODAY,
            suggestion: None,
            subscription: None,
        },
    )
}

fn refusal(result: Result<LineOutput, LinesError>) -> LineChangeRefusal {
    match result {
        Err(LinesError::Refused(refusal)) => refusal,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

fn saved(result: Result<LineOutput, LinesError>) -> LineId {
    match result {
        Ok(LineOutput::Saved { id, .. }) => id,
        other => panic!("expected a saved line, got {other:?}"),
    }
}

#[test]
fn a_line_is_priced_in_the_vendor_s_currency_and_kept() {
    let library = library();
    let id = saved(add(&library, library.buyer, order(1, 2)));
    let line = library.store.line(id).unwrap().unwrap();
    assert_eq!(line.title, "Romance fictício");
    assert_eq!(line.instance, Some(NOVEL));
    assert_eq!(line.currency, Some(CurrencyCode::parse("USD").unwrap()));
    assert_eq!(line.status, LineStatus::New);
    assert_eq!(line.terms.note, "Para a sala infantil");
    assert_eq!(line.creator, Some(library.buyer));
    // As Koha stored the same line on the oracle (input 4 of the price recording).
    assert_eq!(line.prices.form.retail, amount("102.47"));
    assert_eq!(line.prices.unit, amount("87.09"));
    assert_eq!(line.prices.stored.estimated.included, amount("91.454475"));
    assert_eq!(line.prices.stored.tax_value, amount("8.709"));
    assert_eq!(library.store.lines(library.basket).unwrap(), vec![line]);

    // A new rate changes no stored line (edge case 4).
    library
        .connection()
        .execute("UPDATE currencies SET rate = 600000 WHERE code = 'USD'", [])
        .unwrap();
    let kept = library.store.line(id).unwrap().unwrap();
    assert_eq!(kept.rate.scaled(), 512_345);
    // Editing prices it again at the rate now.
    library
        .store
        .change_lines(
            library.buyer,
            LineCommand::Edit {
                id,
                row_version: 1,
                order: order(1, 3),
                rounding: PriceRounding::Exact,
            },
        )
        .unwrap();
    let edited = library.store.line(id).unwrap().unwrap();
    assert_eq!((edited.row_version, edited.terms.quantity), (2, 3));
    assert_eq!(edited.prices.form.retail, amount("120"));
}

#[test]
fn lines_are_refused_for_their_reasons() {
    let library = library();
    let bad = |fund, quantity| refusal(add(&library, library.buyer, order(fund, quantity)));
    assert_eq!(
        bad(1, 0),
        LineChangeRefusal::Invalid(LineRefusal::QuantityOutOfRange)
    );
    assert_eq!(bad(9, 1), LineChangeRefusal::UnknownFund(FundId(9)));
    assert_eq!(bad(3, 1), LineChangeRefusal::FundClosed);
    assert_eq!(bad(2, 1), LineChangeRefusal::FundNotYours);
    let archived = LineOrder {
        currency: Some(CurrencyCode::parse("EUR").unwrap()),
        ..order(1, 1)
    };
    assert_eq!(
        refusal(add(&library, library.buyer, archived)),
        LineChangeRefusal::UnknownCurrency
    );
    assert_eq!(
        refusal(add(&library, library.colleague, order(1, 1))),
        LineChangeRefusal::NotYours
    );
    assert_eq!(
        refusal(add_to(&library, BasketId(99), library.buyer, order(1, 1))),
        LineChangeRefusal::UnknownBasket(BasketId(99))
    );
    let unknown_record = library.store.change_lines(
        library.buyer,
        LineCommand::Add {
            send: None,
            basket: library.basket,
            instance: InstanceId(77),
            order: order(1, 1),
            rounding: PriceRounding::Exact,
            today: TODAY,
            suggestion: None,
            subscription: None,
        },
    );
    assert_eq!(
        refusal(unknown_record),
        LineChangeRefusal::UnknownInstance(InstanceId(77))
    );
}

#[test]
fn changes_need_the_version_read_an_open_basket_and_a_new_line() {
    let library = library();
    let id = saved(add(&library, library.buyer, order(1, 2)));
    let edit = |row_version| {
        library.store.change_lines(
            library.buyer,
            LineCommand::Edit {
                id,
                row_version,
                order: order(1, 2),
                rounding: PriceRounding::Exact,
            },
        )
    };
    assert_eq!(refusal(edit(7)), LineChangeRefusal::Stale);
    library
        .connection()
        .execute("UPDATE baskets SET closed_on = '2027-03-11'", [])
        .unwrap();
    assert_eq!(refusal(edit(1)), LineChangeRefusal::BasketClosed);
    assert_eq!(
        refusal(add(&library, library.buyer, order(1, 1))),
        LineChangeRefusal::BasketClosed
    );
    library
        .connection()
        .execute_batch(
            "UPDATE baskets SET closed_on = NULL; UPDATE order_lines SET status = 'ordered';",
        )
        .unwrap();
    assert_eq!(refusal(edit(1)), LineChangeRefusal::NotNew);
    library
        .connection()
        .execute("UPDATE order_lines SET status = 'new'", [])
        .unwrap();
    let removed = library
        .store
        .change_lines(
            library.buyer,
            LineCommand::Remove {
                id,
                row_version: 1,
                at: noon(),
            },
        )
        .unwrap();
    assert_eq!(removed, LineOutput::Removed(id));
    assert!(library.store.lines(library.basket).unwrap().is_empty());
}

#[test]
fn a_kept_fund_stays_and_a_standing_basket_orders_one_copy() {
    let library = library();
    let id = saved(add(&library, library.buyer, order(1, 2)));
    // The budget is locked after the line was saved: the line keeps its fund.
    library
        .connection()
        .execute("UPDATE budgets SET locked = 1 WHERE id = 1", [])
        .unwrap();
    let kept = library.store.change_lines(
        library.buyer,
        LineCommand::Edit {
            id,
            row_version: 1,
            order: order(1, 4),
            rounding: PriceRounding::Exact,
        },
    );
    assert!(matches!(kept, Ok(LineOutput::Saved { .. })), "{kept:?}");
    let vendor = VendorId(1);
    let standing = basket(&library.store, library.buyer, vendor, true);
    library
        .connection()
        .execute("UPDATE budgets SET locked = 0 WHERE id = 1", [])
        .unwrap();
    let line = saved(add_to(&library, standing, library.buyer, order(1, 5)));
    assert_eq!(library.store.line(line).unwrap().unwrap().terms.quantity, 1);
}

#[test]
fn a_fund_a_currency_and_a_record_that_lines_name_stay() {
    let library = library();
    let id = saved(add(&library, library.buyer, order(1, 2)));
    let admin = account(
        &library.store,
        "chefia",
        &[Permission::AllFunds, Permission::Currencies],
    );
    let fund = library.store.change_budgets(
        admin,
        BudgetCommand::DeleteFund {
            id: FundId(1),
            desk: None,
        },
    );
    assert!(
        matches!(
            fund,
            Err(BudgetsError::Refused(BudgetChangeRefusal::FundHasLines {
                lines: 1
            }))
        ),
        "{fund:?}"
    );
    let currency = Currencies::change(
        &library.store,
        admin,
        CurrencyCommand::Delete(CurrencyCode::parse("USD").unwrap()),
    );
    assert!(
        matches!(
            currency,
            Err(CurrenciesError::Refused(CurrencyChangeRefusal::InUse(_)))
        ),
        "{currency:?}"
    );
    // A cancelled line reads back as cancelled (the record it no longer keeps is in
    // tests/instance_deletion.rs).
    library
        .connection()
        .execute("UPDATE order_lines SET status = 'cancelled'", [])
        .unwrap();
    let line = library.store.line(id).unwrap().unwrap();
    assert_eq!(line.status, LineStatus::Cancelled);
}

#[test]
fn a_budget_reads_its_lines_as_ordered_spent_or_cancelled() {
    let library = library();
    let ids: Vec<LineId> = (1..=4)
        .map(|quantity| saved(add(&library, library.buyer, order(1, quantity))))
        .collect();
    let connection = library.connection();
    connection
        .execute_batch(&format!(
            "UPDATE order_lines SET status = 'cancelled' WHERE id = {};
             UPDATE order_lines SET status = 'partial', received = 1 WHERE id = {};
             UPDATE order_lines SET fund_id = 3 WHERE id = {};",
            ids[1].0, ids[2].0, ids[3].0
        ))
        .unwrap();
    let lines = library.store.budget_lines(BudgetId(1)).unwrap();
    let read: Vec<(LineId, LineState, i64)> = lines
        .iter()
        .map(|line| (line.line, line.cost.state, line.cost.quantity))
        .collect();
    assert_eq!(
        read,
        [
            (ids[0], LineState::Ordered, 1),
            (ids[1], LineState::Cancelled, 2),
            (ids[2], LineState::Received, 3),
        ]
    );
    let first = &lines[0];
    assert_eq!(first.title, "Romance fictício");
    assert_eq!(first.cost.fund, FundId(1));
    assert_eq!(first.cost.estimated.tax_included, Some(91_454_475));
    assert_eq!(first.cost.unit.tax_excluded, Some(87_090_000));
    // The line moved to the locked budget's fund is that budget's.
    let other = library.store.budget_lines(BudgetId(2)).unwrap();
    assert_eq!(
        other.iter().map(|line| line.line).collect::<Vec<_>>(),
        [ids[3]]
    );
    assert!(library.store.budget_lines(BudgetId(9)).unwrap().is_empty());
}

#[test]
fn a_line_brings_its_new_record_in_the_same_write() {
    let library = library();
    let short = ShortRecord {
        title: "Atlas fictício das marés".to_owned(),
        author: "Souza, Bia Fictícia".to_owned(),
        isbn: "978-85-359-0277-8".to_owned(),
        content: Some(ContentKind::Cartography),
        ..ShortRecord::default()
    };
    let with_record = |fund: i64| LineCommand::AddWithRecord {
        send: None,
        basket: library.basket,
        record: Box::new(short.record().unwrap()),
        order: order(fund, 1),
        rounding: PriceRounding::Exact,
        today: TODAY,
        suggestion: None,
    };
    let instances = || -> i64 {
        library
            .connection()
            .query_row("SELECT count(*) FROM instances", [], |row| row.get(0))
            .unwrap()
    };

    // A refused line stores no record.
    let before = instances();
    assert_eq!(
        refusal(library.store.change_lines(library.buyer, with_record(3))),
        LineChangeRefusal::FundClosed
    );
    assert_eq!(instances(), before);

    let id = saved(library.store.change_lines(library.buyer, with_record(1)));
    assert_eq!(instances(), before + 1);
    let line = library.store.line(id).unwrap().unwrap();
    assert_eq!(line.title, "Atlas fictício das marés");
    let instance = line.instance.unwrap();
    let view = library.store.instance(instance).unwrap().unwrap();
    assert_eq!(
        view.contributors.first().map(|agent| agent.name.as_str()),
        Some("Souza, Bia Fictícia")
    );
    // Its history says it was created, by the buyer.
    let history = library
        .store
        .history(
            EntityRef {
                entity: EntityKind::Instance,
                id: instance.0,
            },
            10,
        )
        .unwrap();
    let [created] = history.as_slice() else {
        panic!("one entry: {history:?}")
    };
    assert_eq!(entry(created.clone()).change, Change::Created);
}

#[test]
fn a_line_orders_an_accepted_suggestion_and_its_removal_accepts_it_again() {
    let library = library();
    library
        .connection()
        .execute_batch(
            "INSERT INTO suggestions (id, title, author, quantity, status, suggested_on)
                 VALUES (5, 'Atlas fictício', 'Souza, Bia Fictícia', 2, 'accepted', '2027-03-01'),
                        (6, 'Guia fictício', NULL, NULL, 'pending', '2027-03-02'),
                        (7, 'Mapa fictício', NULL, NULL, 'accepted', '2027-03-03');
             INSERT INTO suggestion_costs (suggestion_id, fund_id, price, currency, total)
                 VALUES (5, 1, 30000000, 'BRL', 60000000);",
        )
        .unwrap();
    let accepted = library.store.accepted_suggestions(10).unwrap();
    let ids: Vec<i64> = accepted.iter().map(|found| found.suggestion.id.0).collect();
    assert_eq!(ids, [7, 5], "newest first, accepted only");
    assert_eq!(accepted[1].cost.fund, Some(FundId(1)));

    let from = |id: i64| {
        Some(FromSuggestion {
            suggestion: SuggestionId(id),
            at: noon(),
        })
    };
    let for_suggestion = |id: i64| LineCommand::Add {
        send: None,
        basket: library.basket,
        instance: NOVEL,
        order: order(1, 2),
        rounding: PriceRounding::Exact,
        today: TODAY,
        suggestion: from(id),
        subscription: None,
    };
    assert_eq!(
        refusal(
            library
                .store
                .change_lines(library.buyer, for_suggestion(99))
        ),
        LineChangeRefusal::UnknownSuggestion(SuggestionId(99))
    );
    assert_eq!(
        refusal(library.store.change_lines(library.buyer, for_suggestion(6))),
        LineChangeRefusal::SuggestionNotAccepted
    );
    let status = |id: i64| -> (String, Option<i64>) {
        library
            .connection()
            .query_row(
                "SELECT status, instance_id FROM suggestions WHERE id = ?1",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap()
    };
    let id = saved(library.store.change_lines(library.buyer, for_suggestion(5)));
    assert_eq!(status(5), ("ordered".to_owned(), Some(NOVEL.0)));
    let found = library
        .store
        .suggestion_to_order(SuggestionId(5))
        .unwrap()
        .unwrap();
    assert_eq!(found.suggestion.instance, Some(NOVEL));
    // An ordered suggestion is not ordered twice.
    assert_eq!(
        refusal(library.store.change_lines(library.buyer, for_suggestion(5))),
        LineChangeRefusal::SuggestionNotAccepted
    );

    // A typed record is the suggestion's record too.
    let short = ShortRecord {
        title: "Mapa fictício".to_owned(),
        ..ShortRecord::default()
    };
    let typed = saved(library.store.change_lines(
        library.buyer,
        LineCommand::AddWithRecord {
            send: None,
            basket: library.basket,
            record: Box::new(short.record().unwrap()),
            order: order(1, 1),
            rounding: PriceRounding::Exact,
            today: TODAY,
            suggestion: from(7),
        },
    ));
    let typed_record = library.store.line(typed).unwrap().unwrap().instance;
    assert_eq!(status(7), ("ordered".to_owned(), typed_record.map(|i| i.0)));

    library
        .store
        .change_lines(
            library.buyer,
            LineCommand::Remove {
                id,
                row_version: 1,
                at: noon(),
            },
        )
        .unwrap();
    assert_eq!(status(5), ("accepted".to_owned(), Some(NOVEL.0)));
    assert_eq!(status(7).0, "ordered");
}

#[test]
fn a_line_past_its_fund_s_limits_waits_for_confirmation() {
    let library = library();
    library
        .connection()
        .execute(
            "UPDATE funds SET allocated = 300000000, warn_amount = 180000000 WHERE id = 1",
            [],
        )
        .unwrap();
    let warned = |include_tax: bool, quantity: u16| LineOrder {
        fund_check: FundCheck::Warn { include_tax },
        ..order(1, quantity)
    };
    let amount_warning = FundWarning::OverAmount {
        amount: amount("180"),
    };
    // Two copies cost 182.90895 with tax and 174.199 without.
    assert_eq!(
        refusal(add(&library, library.buyer, warned(true, 2))),
        LineChangeRefusal::FundWarned(FundWarned {
            first: amount_warning,
            second: None,
        })
    );
    let first = saved(add(&library, library.buyer, warned(false, 2)));
    // More than is left gives that warning alone.
    assert_eq!(
        refusal(add(&library, library.buyer, warned(false, 2))),
        LineChangeRefusal::FundWarned(FundWarned {
            first: FundWarning::OverAvailable {
                available: Balance::from(amount("125.801")),
            },
            second: None,
        })
    );
    let second = saved(add(&library, library.buyer, order(1, 2)));
    assert_eq!(library.store.lines(library.basket).unwrap().len(), 2);

    // An edited line's old cost counts as free: 174.199 of the other line plus 87.0995.
    library
        .connection()
        .execute("UPDATE funds SET warn_percent = 5000 WHERE id = 1", [])
        .unwrap();
    let percent_warning = FundWarning::OverPercent {
        percent: Percent::from_hundredths(5000).unwrap(),
    };
    let edit = |order: LineOrder| {
        library.store.change_lines(
            library.buyer,
            LineCommand::Edit {
                id: first,
                row_version: 1,
                order,
                rounding: PriceRounding::Exact,
            },
        )
    };
    assert_eq!(
        refusal(edit(warned(false, 1))),
        LineChangeRefusal::FundWarned(FundWarned {
            first: percent_warning,
            second: Some(amount_warning),
        })
    );
    // A cancelled line counts nowhere: the same edit then passes no limit.
    library
        .connection()
        .execute(
            "UPDATE order_lines SET status = 'cancelled' WHERE id = ?1",
            [second.0],
        )
        .unwrap();
    saved(edit(warned(false, 1)));
}

/// Copies of branch 1 under policy 1, numbered from `barcode` when one is typed.
fn copies(barcode: Option<&str>) -> LineCopies {
    LineCopies {
        fields: ItemFields {
            barcode: barcode.map(str::to_owned),
            inventory_number: None,
            home_branch: BranchId(1),
            holding_branch: BranchId(1),
            policy: PolicyId(1),
            call_number: Some("869.3 R766".to_owned()),
            location: None,
            collection: None,
            copy_number: None,
            price: None,
        },
        auto_barcode: AutoBarcode::Off,
        acquired_on: TODAY,
    }
}

fn with_items(quantity: u16, library: ItemsMade, copies: Option<LineCopies>) -> LineOrder {
    LineOrder {
        items: OrderItems::Checked { library, copies },
        ..order(1, quantity)
    }
}

/// The barcode, status and acquisition day of line `line`'s Items.
fn line_items(library: &Library, line: LineId) -> Vec<(Option<String>, i64, String)> {
    let connection = library.connection();
    let mut statement = connection
        .prepare(
            "SELECT i.barcode, i.not_for_loan, i.acquired_on FROM order_line_items o
             JOIN items i ON i.id = o.item_id WHERE o.line_id = ?1 ORDER BY i.id",
        )
        .unwrap();
    statement
        .query_map([line.0], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

/// A library with a branch and a policy for Items.
fn library_with_places() -> Library {
    let library = library();
    library
        .connection()
        .execute_batch(
            "INSERT INTO branches (id, name) VALUES (1, 'Central');
             INSERT INTO circulation_policies (id, name) VALUES (1, 'Empréstimo');",
        )
        .unwrap();
    library
}

fn on_order(barcode: Option<&str>) -> (Option<String>, i64, String) {
    (
        barcode.map(str::to_owned),
        ON_ORDER,
        "2027-03-10".to_owned(),
    )
}

#[test]
fn a_line_ordered_makes_its_items_on_order() {
    let library = library_with_places();
    // The basket names no moment: the library's, on ordering, asks for the fields.
    assert_eq!(
        refusal(add(
            &library,
            library.buyer,
            with_items(2, ItemsMade::Ordering, None)
        )),
        LineChangeRefusal::Items(ItemsRefusal::Missing)
    );
    let line = saved(add(
        &library,
        library.buyer,
        with_items(2, ItemsMade::Ordering, Some(copies(Some("A100")))),
    ));
    assert_eq!(
        line_items(&library, line),
        [on_order(Some("A100")), on_order(Some("A101"))]
    );
    // They say they were bought (gifts.md, item 24).
    let bought: i64 = library
        .connection()
        .query_row(
            "SELECT count(*) FROM item_sources WHERE source = 'purchase' AND title_id IS NULL",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(bought, 2);
    // A barcode another Item has refuses the whole line.
    assert_eq!(
        refusal(add(
            &library,
            library.buyer,
            with_items(1, ItemsMade::Ordering, Some(copies(Some("a101")))),
        )),
        LineChangeRefusal::Items(ItemsRefusal::BarcodeTaken)
    );
    // A place the catalog does not have is the grid's refusal.
    let mut nowhere = copies(None);
    nowhere.fields.home_branch = BranchId(9);
    assert!(matches!(
        refusal(add(
            &library,
            library.buyer,
            with_items(1, ItemsMade::Ordering, Some(nowhere)),
        )),
        LineChangeRefusal::Items(ItemsRefusal::Copies(ItemsProblem::Place { .. }))
    ));

    // On receiving, a line makes none and refuses fields for them.
    assert_eq!(
        refusal(add(
            &library,
            library.buyer,
            with_items(1, ItemsMade::Receiving, Some(copies(None))),
        )),
        LineChangeRefusal::Items(ItemsRefusal::NotNow)
    );
    let later = saved(add(
        &library,
        library.buyer,
        with_items(1, ItemsMade::Receiving, None),
    ));
    assert!(line_items(&library, later).is_empty());
}

/// Turns on the choice of one inventory number for one Item.
fn give_each_number_to_one_item(library: &Library) {
    library
        .connection()
        .execute_batch("UPDATE technical_settings SET unique_inventory_number = 1")
        .unwrap();
}

fn numbered(number: &str) -> LineCopies {
    let mut numbered = copies(None);
    numbered.fields.inventory_number = Some(number.to_owned());
    numbered
}

/// The inventory number of each Item of line `line`.
fn numbers(library: &Library, line: LineId) -> Vec<Option<String>> {
    let connection = library.connection();
    let mut statement = connection
        .prepare(
            "SELECT i.inventory_number FROM order_line_items o
             JOIN items i ON i.id = o.item_id WHERE o.line_id = ?1 ORDER BY i.id",
        )
        .unwrap();
    statement
        .query_map([line.0], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

/// quality-rules.md, item 35.
#[test]
fn an_order_gives_an_inventory_number_to_one_item() {
    let library = library_with_places();
    let ordered = |quantity, number| {
        let items = with_items(quantity, ItemsMade::Ordering, Some(numbered(number)));
        add(&library, library.buyer, items)
    };
    let problem = |result| match refusal(result) {
        LineChangeRefusal::Items(ItemsRefusal::Copies(ItemsProblem::Place {
            column: ItemColumn::InventoryNumber,
            problem,
        })) => problem,
        other => panic!("expected a refused number, got {other:?}"),
    };
    // Off, as in a library that exists: numbers repeat, and a copied line repeats them.
    let first = saved(ordered(2, "700"));
    saved(ordered(1, "700"));
    let other = other_vendor(&library, "Distribuidora Fictícia");
    let copied = |line| match duplicate(&library, library.buyer, &[line], other, None) {
        Ok(LineOutput::Duplicated(copies)) => numbers(&library, copies[0]),
        other => panic!("expected a copy, got {other:?}"),
    };
    assert_eq!(copied(first), vec![Some("700".to_owned()); 2]);

    give_each_number_to_one_item(&library);
    assert_eq!(problem(ordered(1, "700")), RowProblem::InventoryNumberTaken);
    assert_eq!(
        problem(ordered(2, "701")),
        RowProblem::InventoryNumberShared
    );
    let free = saved(ordered(1, "701"));
    assert_eq!(numbers(&library, free), [Some("701".to_owned())]);
    // A copied line leaves the number with the Item that has it.
    assert_eq!(copied(free), [None]);
}

#[test]
fn an_edit_adds_items_and_a_removal_deletes_them() {
    let library = library_with_places();
    let line = saved(add(
        &library,
        library.buyer,
        with_items(2, ItemsMade::Ordering, Some(copies(Some("A100")))),
    ));
    // An edit makes the copies added, never orders fewer than the Items made.
    let edit = |order: LineOrder| {
        library.store.change_lines(
            library.buyer,
            LineCommand::Edit {
                id: line,
                row_version: 1,
                order,
                rounding: PriceRounding::Exact,
            },
        )
    };
    assert_eq!(
        refusal(edit(with_items(1, ItemsMade::Ordering, None))),
        LineChangeRefusal::Items(ItemsRefusal::BelowItems { items: 2 })
    );
    saved(edit(with_items(3, ItemsMade::Ordering, Some(copies(None)))));
    assert_eq!(
        line_items(&library, line),
        [
            on_order(Some("A100")),
            on_order(Some("A101")),
            on_order(None)
        ]
    );

    // Removing the line deletes its Items, unless the catalog keeps one.
    library
        .connection()
        .execute_batch(
            "INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Leitores', 12);
             INSERT INTO patrons (id, cardnumber, surname, branch_id, category_id, enrolled, expires)
                 VALUES (5, 'L-5', 'Fictícia', 1, 1, '2027-01-01', '2028-01-01');
             INSERT INTO holds (patron_id, instance_id, item_id, pickup_id, priority, placed_on,
                                created_at, item_level)
                 SELECT 5, instance_id, id, 1, 1, '2027-03-10', '2027-03-10', 1
                 FROM items WHERE barcode = 'A101';",
        )
        .unwrap();
    let remove = || {
        library.store.change_lines(
            library.buyer,
            LineCommand::Remove {
                id: line,
                row_version: 2,
                at: noon(),
            },
        )
    };
    assert_eq!(
        refusal(remove()),
        LineChangeRefusal::Items(ItemsRefusal::Kept(DeleteRefusal::HasHolds))
    );
    assert_eq!(line_items(&library, line).len(), 3);
    library
        .connection()
        .execute("DELETE FROM holds", [])
        .unwrap();
    assert!(matches!(remove(), Ok(LineOutput::Removed(_))));
    let left: i64 = library
        .connection()
        .query_row("SELECT count(*) FROM items", [], |row| row.get(0))
        .unwrap();
    assert_eq!(left, 0);
}

/// A copy from a file, of branch `CEN` under policy `LIVRO`.
fn file_copy(barcode: Option<&str>) -> FileCopy {
    FileCopy {
        home_branch: "CEN".to_owned(),
        holding_branch: None,
        policy: "LIVRO".to_owned(),
        location: Some("EST".to_owned()),
        collection: None,
        call_number: Some("869.3 R766".to_owned()),
        barcode: barcode.map(str::to_owned),
        copy_number: None,
        price: Some(Money(3_990)),
    }
}

fn from_file(quantity: u16, library: ItemsMade, copies: Vec<FileCopy>) -> LineOrder {
    LineOrder {
        items: OrderItems::File {
            library,
            copies: FileCopies {
                copies,
                auto_barcode: AutoBarcode::Off,
                acquired_on: TODAY,
            },
        },
        ..order(1, quantity)
    }
}

#[test]
fn copies_from_a_file_take_their_own_codes_and_barcodes() {
    let library = library_with_places();
    library
        .connection()
        .execute_batch(
            "INSERT INTO branches (id, name) VALUES (2, 'Norte');
             INSERT INTO koha_codes (kind, code, local_id) VALUES (1, 'CEN', 1), (1, 'NOR', 2),
                 (4, 'LIVRO', 1);",
        )
        .unwrap();
    let mut north = file_copy(Some("F-9"));
    north.home_branch = "NOR".to_owned();
    north.holding_branch = Some("CEN".to_owned());
    let line = saved(add(
        &library,
        library.buyer,
        from_file(
            2,
            ItemsMade::Ordering,
            vec![file_copy(None), north, file_copy(Some("unused"))],
        ),
    ));
    assert_eq!(
        line_items(&library, line),
        [on_order(None), on_order(Some("F-9"))]
    );
    let places: Vec<(i64, i64, Option<i64>, Option<i64>)> = library
        .connection()
        .prepare(
            "SELECT i.home_branch, i.holding_branch, i.sublocation_id, i.price_cents
             FROM order_line_items o JOIN items i ON i.id = o.item_id ORDER BY i.id",
        )
        .unwrap()
        .query_map([], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(places[0].0, 1);
    assert_eq!(places[1], (2, 1, places[1].2, Some(3_990)));
    // The location code is created in each home branch, as an import does.
    assert!(places[0].2.is_some() && places[1].2.is_some() && places[0].2 != places[1].2);

    // Codes the library lacks, too few copies and a taken barcode refuse the line.
    let mut stranger = file_copy(None);
    stranger.home_branch = "XYZ".to_owned();
    let mut odd_policy = file_copy(None);
    odd_policy.policy = "DVD".to_owned();
    for (copies, refused) in [
        (vec![stranger], ItemsRefusal::UnknownCode(CodeTable::Branch)),
        (
            vec![odd_policy],
            ItemsRefusal::UnknownCode(CodeTable::ItemType),
        ),
        (vec![], ItemsRefusal::Missing),
        (vec![file_copy(Some("f-9"))], ItemsRefusal::BarcodeTaken),
    ] {
        assert_eq!(
            refusal(add(
                &library,
                library.buyer,
                from_file(1, ItemsMade::Ordering, copies)
            )),
            LineChangeRefusal::Items(refused)
        );
    }
    // On receiving, the file's copies are refused like typed ones.
    assert_eq!(
        refusal(add(
            &library,
            library.buyer,
            from_file(1, ItemsMade::Receiving, vec![file_copy(None)])
        )),
        LineChangeRefusal::Items(ItemsRefusal::NotNow)
    );
    let count: i64 = library
        .connection()
        .query_row("SELECT count(*) FROM items", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 2);
}

#[test]
fn copies_without_a_location_start_at_their_branch_s_place() {
    let library = library_with_places();
    library
        .connection()
        .execute_batch(
            "INSERT INTO koha_codes (kind, code, local_id) VALUES (1, 'CEN', 1), (4, 'LIVRO', 1);
             INSERT INTO sublocations (id, branch_id, name) VALUES (7, 1, 'Em processamento');
             INSERT INTO branch_new_item_places (branch_id, sublocation_id) VALUES (1, 7);",
        )
        .unwrap();
    let places = |line: LineId| -> Vec<Option<i64>> {
        library
            .connection()
            .prepare(
                "SELECT i.sublocation_id FROM order_line_items o JOIN items i ON i.id = o.item_id
                 WHERE o.line_id = ?1 ORDER BY i.id",
            )
            .unwrap()
            .query_map([line.0], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    // Typed for the line, and copied with it (items.md, item 45).
    let typed = saved(add(
        &library,
        library.buyer,
        with_items(2, ItemsMade::Ordering, Some(copies(None))),
    ));
    assert_eq!(places(typed), [Some(7), Some(7)]);
    library
        .connection()
        .execute("UPDATE items SET sublocation_id = NULL", [])
        .unwrap();
    let other = other_vendor(&library, "Distribuidora Fictícia");
    let done = duplicate(&library, library.buyer, &[typed], other, None);
    let Ok(LineOutput::Duplicated(lines)) = done else {
        panic!("expected copies, got {done:?}")
    };
    assert_eq!(places(lines[0]), [Some(7), Some(7)]);
    // From the vendor's file: the one that names a location keeps it.
    let mut silent = file_copy(None);
    silent.location = None;
    let filed = saved(add(
        &library,
        library.buyer,
        from_file(2, ItemsMade::Ordering, vec![silent, file_copy(None)]),
    ));
    let filed = places(filed);
    assert_eq!(filed[0], Some(7));
    assert!(filed[1].is_some_and(|place| place != 7));
}

#[test]
fn closing_orders_the_lines_and_reopening_makes_them_new_again() {
    let library = library();
    let version = || {
        library
            .store
            .basket(library.basket)
            .unwrap()
            .unwrap()
            .row_version
    };
    let close = |actor: StaffId, row_version: i64| {
        library.store.change_baskets(
            actor,
            BasketCommand::Close {
                id: library.basket,
                row_version,
                today: TODAY,
                group: false,
            },
        )
    };
    let reopen = |row_version: i64| {
        library.store.change_baskets(
            library.buyer,
            BasketCommand::Reopen {
                id: library.basket,
                row_version,
            },
        )
    };
    let refused = |result: Result<BasketOutput, BasketsError>| match result {
        Err(BasketsError::Refused(refusal)) => refusal,
        other => panic!("expected a refusal, got {other:?}"),
    };
    assert_eq!(
        refused(close(library.buyer, 1)),
        BasketChangeRefusal::NoLines
    );
    let certain = saved(add(&library, library.buyer, order(1, 2)));
    let mut unsure = order(1, 1);
    unsure.terms.uncertain = true;
    let unsure = saved(add(&library, library.buyer, unsure));
    assert_eq!(
        refused(close(library.colleague, 1)),
        BasketChangeRefusal::NotYours
    );
    assert_eq!(
        refused(close(library.buyer, 1)),
        BasketChangeRefusal::UncertainPrice
    );
    // A cancelled line keeps its uncertain price without holding the basket open.
    library
        .connection()
        .execute(
            "UPDATE order_lines SET status = 'cancelled' WHERE id = ?1",
            [unsure.0],
        )
        .unwrap();
    assert_eq!(refused(close(library.buyer, 7)), BasketChangeRefusal::Stale);
    assert!(matches!(
        close(library.buyer, 1),
        Ok(BasketOutput::Saved { row_version: 2, .. })
    ));
    let status = |id: LineId| library.store.line(id).unwrap().unwrap().status;
    assert_eq!(status(certain), LineStatus::Ordered);
    assert_eq!(status(unsure), LineStatus::Cancelled);
    let stored = library.store.basket(library.basket).unwrap().unwrap();
    assert_eq!(stored.closed_on, Some(TODAY));
    assert_eq!(
        refused(close(library.buyer, version())),
        BasketChangeRefusal::AlreadyClosed
    );
    // Reopening makes a partly received line new again, as Koha's `ReopenBasket` does.
    library
        .connection()
        .execute(
            "UPDATE order_lines SET status = 'partial', received = 1 WHERE id = ?1",
            [certain.0],
        )
        .unwrap();
    assert!(matches!(
        reopen(version()),
        Ok(BasketOutput::Saved { row_version: 3, .. })
    ));
    assert_eq!(status(certain), LineStatus::New);
    assert_eq!(status(unsure), LineStatus::Cancelled);
    assert_eq!(
        library
            .store
            .basket(library.basket)
            .unwrap()
            .unwrap()
            .closed_on,
        None
    );
    assert_eq!(refused(reopen(version())), BasketChangeRefusal::NotClosed);
}

#[test]
fn a_standing_basket_is_never_closed() {
    let library = library();
    let standing = basket(&library.store, library.buyer, VendorId(1), true);
    saved(add_to(&library, standing, library.buyer, order(1, 1)));
    let refusal = library.store.change_baskets(
        library.buyer,
        BasketCommand::Close {
            id: standing,
            row_version: 1,
            today: TODAY,
            group: false,
        },
    );
    assert!(
        matches!(
            refusal,
            Err(BasketsError::Refused(BasketChangeRefusal::Standing))
        ),
        "{refusal:?}"
    );
}

#[test]
fn closing_into_a_group_makes_a_closed_group_and_a_grouped_basket_is_not_reopened() {
    let library = library();
    library
        .connection()
        .execute_batch(
            "INSERT INTO branches (id, name) VALUES (1, 'Central'), (2, 'Anexo');
             UPDATE baskets SET billing_branch_id = 1, delivery_branch_id = 2;",
        )
        .unwrap();
    saved(add(&library, library.buyer, order(1, 2)));
    let version = || {
        library
            .store
            .basket(library.basket)
            .unwrap()
            .unwrap()
            .row_version
    };
    let close_into_group = |row_version: i64| {
        library
            .store
            .submit_as(
                library.buyer.0,
                WriteCommand::Baskets(BasketCommand::Close {
                    id: library.basket,
                    row_version,
                    today: TODAY,
                    group: true,
                }),
            )
            .unwrap()
            .wait()
    };
    // The box needs `basket_groups` too.
    assert_eq!(
        close_into_group(version()),
        Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(
            Permission::BasketGroups
        )))
    );
    library
        .connection()
        .execute(
            "INSERT INTO staff_permissions (staff_id, permission) VALUES (?1, 'basket_groups')",
            [library.buyer.0],
        )
        .unwrap();
    close_into_group(version()).unwrap();
    let stored = library.store.basket(library.basket).unwrap().unwrap();
    assert_eq!(stored.closed_on, Some(TODAY));
    let group = stored.group.unwrap();
    assert!(group.closed);
    assert_eq!(group.name, stored.basket.name);
    let kept = library.store.group(group.id).unwrap().unwrap();
    assert_eq!(kept.baskets, [library.basket]);
    assert_eq!(kept.group.billing_branch, Some(BranchId(1)));
    assert_eq!(kept.group.delivery, Delivery::Branch(BranchId(2)));

    // A basket in a group, open or closed, is not reopened (Koha disables the button).
    let reopen = || {
        library.store.change_baskets(
            library.buyer,
            BasketCommand::Reopen {
                id: library.basket,
                row_version: version(),
            },
        )
    };
    assert!(
        matches!(
            reopen(),
            Err(BasketsError::Refused(BasketChangeRefusal::Grouped))
        ),
        "{:?}",
        reopen()
    );
    library
        .store
        .change_groups(
            library.buyer,
            GroupCommand::Delete {
                id: group.id,
                row_version: kept.row_version,
            },
        )
        .unwrap();
    assert!(reopen().is_ok());
    assert_eq!(
        library.store.basket(library.basket).unwrap().unwrap().group,
        None
    );
}

#[test]
fn an_order_lists_new_and_ordered_lines_and_its_mail_is_recorded() {
    let library = library();
    let stored_basket = || library.store.basket(library.basket).unwrap().unwrap();
    let mut vendor = Vendors::vendor(&library.store, VendorId(1))
        .unwrap()
        .unwrap();
    let no_lines = Vec::new();
    assert_eq!(
        prepare_order(&vendor, &stored_basket(), &no_lines),
        Err(BasketChangeRefusal::NothingToOrder)
    );
    let ordered = saved(add(&library, library.buyer, order(1, 2)));
    let cancelled = saved(add(&library, library.buyer, order(1, 1)));
    library
        .connection()
        .execute(
            "UPDATE order_lines SET status = 'cancelled' WHERE id = ?1",
            [cancelled.0],
        )
        .unwrap();
    let lines = library.store.lines(library.basket).unwrap();
    assert_eq!(
        prepare_order(&vendor, &stored_basket(), &lines),
        Err(BasketChangeRefusal::NoOrdersContact)
    );
    vendor.vendor.contacts = vec![
        Contact {
            name: "Vendas".to_owned(),
            email: "vendas@example.org".to_owned(),
            orders: true,
            ..Contact::default()
        },
        Contact {
            name: "Compras".to_owned(),
            email: "compras@example.org".to_owned(),
            orders: true,
            acquisitions_primary: true,
            ..Contact::default()
        },
    ];
    let prepared = prepare_order(&vendor, &stored_basket(), &lines).unwrap();
    assert_eq!(prepared.to.email, "compras@example.org");
    assert_eq!(prepared.copies.len(), 1);
    let listed: Vec<LineId> = prepared.lines.iter().map(|line| line.id).collect();
    assert_eq!(listed, [ordered]);
    let message = prepared.message(
        &NoticeText {
            subject: "Pedido {basket}".to_owned(),
            body: "{contact}, {vendor}:\n{lines}".to_owned(),
        },
        &["Romance {fictício} x 2".to_owned()],
    );
    assert_eq!(message.subject, "Pedido Livros 2027");
    assert_eq!(
        message.body,
        "Compras, Livraria Fictícia:\nRomance {fictício} x 2"
    );

    assert_eq!(stored_basket().order_mail, None);
    let sent_at: jiff::Timestamp = "2027-03-10T15:00:00Z".parse().unwrap();
    let record = |actor: StaffId, to: &str| {
        library.store.change_baskets(
            actor,
            BasketCommand::RecordOrderMail {
                id: library.basket,
                sent_at,
                to: to.to_owned(),
            },
        )
    };
    assert!(matches!(
        record(library.colleague, "compras@example.org"),
        Err(BasketsError::Refused(BasketChangeRefusal::NotYours))
    ));
    assert!(matches!(
        record(library.buyer, " "),
        Err(BasketsError::Refused(BasketChangeRefusal::MailAddress))
    ));
    assert_eq!(
        record(library.buyer, "compras@example.org").unwrap(),
        BasketOutput::OrderMailed(library.basket)
    );
    let stored = stored_basket();
    assert_eq!(
        stored.order_mail,
        Some(OrderMailed {
            sent_at,
            to: "compras@example.org".to_owned()
        })
    );
    // Recording checks no version and changes none.
    assert_eq!(stored.row_version, 1);
}

/// Line `id` cancelled at noon, with `reason` and, when asked, its record.
fn cancel(
    library: &Library,
    actor: StaffId,
    (id, row_version): (LineId, i64),
    reason: Option<CancelReasonId>,
    delete_record: bool,
) -> Result<LineOutput, LinesError> {
    library.store.change_lines(
        actor,
        LineCommand::Cancel(LineCancel {
            id,
            row_version,
            reason,
            delete_record,
            at: noon(),
        }),
    )
}

fn cancelled(result: Result<LineOutput, LinesError>) -> Cancellation {
    match result {
        Ok(LineOutput::Cancelled(cancellation)) => *cancellation,
        other => panic!("expected a cancellation, got {other:?}"),
    }
}

/// The status of line `id`, and its cancellation day and reason.
fn cancel_row(library: &Library, id: LineId) -> (String, Option<String>, Option<String>) {
    library
        .connection()
        .query_row(
            "SELECT l.status, c.cancelled_on, c.reason FROM order_lines l
             LEFT JOIN order_line_cancellations c ON c.line_id = l.id WHERE l.id = ?1",
            [id.0],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap()
}

#[test]
fn cancelling_deletes_the_items_nothing_keeps_and_records_the_reason() {
    let library = library_with_places();
    let line = saved(add(
        &library,
        library.buyer,
        with_items(2, ItemsMade::Ordering, Some(copies(Some("A100")))),
    ));
    library
        .connection()
        .execute_batch(
            "INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Leitores', 12);
             INSERT INTO patrons (id, cardnumber, surname, branch_id, category_id, enrolled, expires)
                 VALUES (5, 'L-5', 'Fictícia', 1, 1, '2027-01-01', '2028-01-01');
             INSERT INTO holds (patron_id, instance_id, item_id, pickup_id, priority, placed_on,
                                created_at, item_level)
                 SELECT 5, instance_id, id, 1, 1, '2027-03-10', '2027-03-10', 1
                 FROM items WHERE barcode = 'A101';
             INSERT INTO order_cancel_reasons (id, name) VALUES (4, 'Esgotado');
             UPDATE baskets SET closed_on = '2027-03-10';
             UPDATE order_lines SET status = 'ordered';",
        )
        .unwrap();
    assert_eq!(
        refusal(cancel(
            &library,
            library.buyer,
            (line, 1),
            Some(CancelReasonId(9)),
            false
        )),
        LineChangeRefusal::UnknownCancelReason
    );
    assert_eq!(
        refusal(cancel(&library, library.buyer, (line, 7), None, false)),
        LineChangeRefusal::Stale
    );
    assert_eq!(
        refusal(cancel(&library, library.colleague, (line, 1), None, false)),
        LineChangeRefusal::NotYours
    );
    assert_eq!(
        cancel_row(&library, line),
        ("ordered".to_owned(), None, None)
    );

    // A closed basket's line is cancelled; the Item a hold asks for stays, and so does
    // the record that still has it.
    let done = cancelled(cancel(
        &library,
        library.buyer,
        (line, 1),
        Some(CancelReasonId(4)),
        true,
    ));
    let results: Vec<(String, DeletedResult)> = done
        .items
        .iter()
        .map(|outcome| (outcome.label.clone(), outcome.result))
        .collect();
    assert_eq!(
        results,
        [
            ("A100".to_owned(), DeletedResult::Deleted),
            (
                "A101".to_owned(),
                DeletedResult::Refused(DeleteRefusal::HasHolds)
            ),
        ]
    );
    assert_eq!(done.items_kept(), 1);
    assert_eq!(
        done.record,
        CancelledRecord::Kept {
            instance: NOVEL,
            reason: RecordKept::Items
        }
    );
    assert_eq!(done.row_version, 2);
    assert_eq!(
        cancel_row(&library, line),
        (
            "cancelled".to_owned(),
            Some("2027-03-10".to_owned()),
            Some("Esgotado".to_owned())
        )
    );
    assert_eq!(
        line_items(&library, line).len(),
        1,
        "the kept Item stays linked"
    );
    // Renaming or removing the reason changes no line.
    library
        .connection()
        .execute("DELETE FROM order_cancel_reasons", [])
        .unwrap();
    assert_eq!(cancel_row(&library, line).2.as_deref(), Some("Esgotado"));
    assert_eq!(
        refusal(cancel(&library, library.buyer, (line, 2), None, false)),
        LineChangeRefusal::AlreadyCancelled
    );
}

#[test]
fn cancelling_deletes_the_record_only_when_nothing_else_uses_it() {
    let library = library();
    library
        .connection()
        .execute_batch(
            "INSERT INTO suggestions (id, title, author, quantity, status, suggested_on)
                 VALUES (5, 'Atlas fictício', NULL, NULL, 'accepted', '2027-03-01');",
        )
        .unwrap();
    let first = saved(add(&library, library.buyer, order(1, 1)));
    let second = saved(add(&library, library.buyer, order(1, 1)));
    let typed = saved(
        library.store.change_lines(
            library.buyer,
            LineCommand::AddWithRecord {
                send: None,
                basket: library.basket,
                record: Box::new(
                    ShortRecord {
                        title: "Atlas fictício".to_owned(),
                        ..ShortRecord::default()
                    }
                    .record()
                    .unwrap(),
                ),
                order: order(1, 1),
                rounding: PriceRounding::Exact,
                today: TODAY,
                suggestion: Some(FromSuggestion {
                    suggestion: SuggestionId(5),
                    at: noon(),
                }),
            },
        ),
    );
    let atlas = library
        .store
        .line(typed)
        .unwrap()
        .unwrap()
        .instance
        .unwrap();

    // Another line still buys the record.
    let kept = cancelled(cancel(&library, library.buyer, (first, 1), None, true));
    assert_eq!(
        kept.record,
        CancelledRecord::Kept {
            instance: NOVEL,
            reason: RecordKept::OtherLines
        }
    );
    assert_eq!(cancel_row(&library, first).2, None, "no reason given");
    // Not asked: the record stays.
    let untouched = cancelled(cancel(&library, library.buyer, (second, 1), None, false));
    assert_eq!(untouched.record, CancelledRecord::Untouched);

    // The suggestion is accepted again and the record goes, with its Work.
    let gone = cancelled(cancel(&library, library.buyer, (typed, 1), None, true));
    let CancelledRecord::Deleted { instance, work } = gone.record else {
        panic!("expected the record deleted, got {:?}", gone.record)
    };
    assert_eq!(instance, atlas);
    assert!(work.is_some());
    let (status, line_instance, deleted): (String, Option<i64>, Option<i64>) = library
        .connection()
        .query_row(
            "SELECT s.status, l.instance_id, l.deleted_instance_id FROM suggestions s, order_lines l
             WHERE s.id = 5 AND l.id = ?1",
            [typed.0],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!(
        (status.as_str(), line_instance, deleted),
        ("accepted", None, Some(atlas.0))
    );
    let left: i64 = library
        .connection()
        .query_row(
            "SELECT count(*) FROM deleted_instances WHERE id = ?1",
            [atlas.0],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(left, 1);
}

#[test]
fn deleting_a_basket_cancels_its_lines_then_deletes_them_with_it() {
    let library = library_with_places();
    let with_copies = saved(add(
        &library,
        library.buyer,
        with_items(2, ItemsMade::Ordering, Some(copies(Some("B100")))),
    ));
    let plain = saved(add(&library, library.buyer, order(1, 1)));
    let gone = saved(add(&library, library.buyer, order(1, 1)));
    cancelled(cancel(&library, library.buyer, (gone, 1), None, false));
    library
        .connection()
        .execute_batch(
            "INSERT INTO staff_permissions (staff_id, permission)
                 SELECT staff_id, 'delete_baskets' FROM staff_permissions
                 WHERE permission = 'orders';
             UPDATE baskets SET closed_on = '2027-03-10';",
        )
        .unwrap();
    let delete = |actor: StaffId, row_version: i64| {
        library.store.change_baskets(
            actor,
            BasketCommand::Delete(BasketDeletion {
                id: library.basket,
                row_version,
                delete_records: true,
                at: noon(),
            }),
        )
    };
    let basket_refusal = |result: Result<BasketOutput, BasketsError>| match result {
        Err(BasketsError::Refused(refusal)) => refusal,
        other => panic!("expected a refusal, got {other:?}"),
    };
    assert_eq!(
        basket_refusal(delete(library.buyer, 9)),
        BasketChangeRefusal::Stale
    );
    assert_eq!(
        basket_refusal(delete(library.colleague, 1)),
        BasketChangeRefusal::NotYours
    );

    // A closed basket goes too; the line already cancelled is not cancelled again.
    let deleted = match delete(library.buyer, 1).unwrap() {
        BasketOutput::Deleted(deleted) => deleted,
        other => panic!("expected a deletion, got {other:?}"),
    };
    let ids: Vec<LineId> = deleted.lines.iter().map(|line| line.id).collect();
    assert_eq!(ids, [with_copies, plain]);
    assert_eq!(deleted.lines[0].items.len(), 2);
    // The record still bought by the next line stays; the last line's goes.
    assert_eq!(
        deleted.lines[0].record,
        CancelledRecord::Kept {
            instance: NOVEL,
            reason: RecordKept::OtherLines
        }
    );
    assert!(matches!(
        deleted.lines[1].record,
        CancelledRecord::Deleted {
            instance: NOVEL,
            ..
        }
    ));
    let count = |sql: &str| -> i64 {
        library
            .connection()
            .query_row(sql, [], |row| row.get(0))
            .unwrap()
    };
    assert_eq!(count("SELECT count(*) FROM baskets"), 0);
    assert_eq!(count("SELECT count(*) FROM order_lines"), 0);
    assert_eq!(count("SELECT count(*) FROM order_line_cancellations"), 0);
    assert_eq!(count("SELECT count(*) FROM items"), 0);
    assert_eq!(
        basket_refusal(delete(library.buyer, 1)),
        BasketChangeRefusal::Unknown(library.basket)
    );
}

/// Line `id` at `row_version` moved to `basket` by `actor` today.
fn transfer(
    library: &Library,
    actor: StaffId,
    (id, row_version): (LineId, i64),
    basket: BasketId,
) -> Result<LineOutput, LinesError> {
    library.store.change_lines(
        actor,
        LineCommand::Transfer(LineTransfer {
            id,
            row_version,
            basket,
            at: noon(),
        }),
    )
}

/// Another vendor of `library` named `name`, with an open basket of the buyer's.
fn other_vendor(library: &Library, name: &str) -> BasketId {
    let keeper = account(&library.store, name, &[Permission::Vendors]);
    let added = Vendors::change(
        &library.store,
        keeper,
        VendorCommand::Add(Vendor {
            name: name.to_owned(),
            active: true,
            notes: String::new(),
            contacts: Vec::new(),
            purchasing: Purchasing::new_vendor(),
        }),
    )
    .unwrap();
    let VendorOutput::Saved { id: vendor, .. } = added else {
        panic!("expected a vendor, got {added:?}")
    };
    basket(&library.store, library.buyer, vendor, false)
}

/// A line of two Items on order for a suggestion, in the buyer's basket now closed, so
/// it waits to be received (Koha moves such lines).
fn ordered_line(library: &Library) -> StoredLine {
    let line = saved(add(
        library,
        library.buyer,
        with_items(2, ItemsMade::Ordering, Some(copies(Some("A100")))),
    ));
    // The line was ordered for a suggestion.
    library
        .connection()
        .execute_batch(&format!(
            "INSERT INTO suggestions (id, title, quantity, status, suggested_on)
                 VALUES (5, 'Atlas fictício', 2, 'ordered', '2027-03-01');
             INSERT INTO order_line_suggestions (line_id, suggestion_id) VALUES ({}, 5);",
            line.0
        ))
        .unwrap();
    let row_version = library
        .store
        .basket(library.basket)
        .unwrap()
        .unwrap()
        .row_version;
    library
        .store
        .change_baskets(
            library.buyer,
            BasketCommand::Close {
                id: library.basket,
                row_version,
                today: TODAY,
                group: false,
            },
        )
        .unwrap();
    let before = library.store.line(line).unwrap().unwrap();
    assert_eq!(before.status, LineStatus::Ordered);
    before
}

#[test]
fn a_line_moves_only_to_another_open_basket_its_buyer_manages() {
    let library = library_with_places();
    let other = other_vendor(&library, "Distribuidora Fictícia");
    let before = ordered_line(&library);
    let line = before.id;
    let current = (line, before.row_version);

    assert_eq!(
        refusal(transfer(&library, library.buyer, current, library.basket)),
        LineChangeRefusal::SameBasket
    );
    assert_eq!(
        refusal(transfer(&library, library.buyer, (line, 0), other)),
        LineChangeRefusal::Stale
    );
    assert_eq!(
        refusal(transfer(&library, library.colleague, current, other)),
        LineChangeRefusal::NotYours
    );
    assert_eq!(
        refusal(transfer(&library, library.buyer, current, BasketId(99))),
        LineChangeRefusal::UnknownBasket(BasketId(99))
    );
    library
        .connection()
        .execute(
            "UPDATE baskets SET closed_on = '2027-03-09' WHERE id = ?1",
            [other.0],
        )
        .unwrap();
    assert_eq!(
        refusal(transfer(&library, library.buyer, current, other)),
        LineChangeRefusal::BasketClosed
    );
    library
        .connection()
        .execute(
            "UPDATE baskets SET closed_on = NULL WHERE id = ?1",
            [other.0],
        )
        .unwrap();
    // A line with copies received and a cancelled line stay.
    library
        .connection()
        .execute(
            "UPDATE order_lines SET received = 1 WHERE id = ?1",
            [line.0],
        )
        .unwrap();
    assert_eq!(
        refusal(transfer(&library, library.buyer, current, other)),
        LineChangeRefusal::Received
    );
    library
        .connection()
        .execute(
            "UPDATE order_lines SET received = 0, status = 'cancelled' WHERE id = ?1",
            [line.0],
        )
        .unwrap();
    assert_eq!(
        refusal(transfer(&library, library.buyer, current, other)),
        LineChangeRefusal::AlreadyCancelled
    );
}

#[test]
fn a_line_moves_to_another_vendor_s_open_basket_with_its_items() {
    let library = library_with_places();
    let other = other_vendor(&library, "Distribuidora Fictícia");
    let before = ordered_line(&library);
    let line = before.id;
    let current = (line, before.row_version);
    let moved = transfer(&library, library.buyer, current, other).unwrap();
    let LineOutput::Transferred(Transferred { from, to }) = moved else {
        panic!("expected a move, got {moved:?}")
    };
    assert_eq!(from, line);
    // The old line is cancelled with no reason and keeps nothing.
    assert_eq!(
        cancel_row(&library, line),
        ("cancelled".to_owned(), Some("2027-03-10".to_owned()), None)
    );
    assert!(line_items(&library, line).is_empty());
    // The copy is new in the other basket, with the same record, fund, terms and prices,
    // and the Items.
    let copy = library.store.line(to).unwrap().unwrap();
    assert_eq!(copy.basket, other);
    assert_eq!(copy.status, LineStatus::New);
    assert_eq!(copy.instance, before.instance);
    assert_eq!(copy.fund, before.fund);
    assert_eq!(copy.terms, before.terms);
    assert_eq!(copy.prices, before.prices);
    assert_eq!(copy.created_on, before.created_on);
    assert_eq!(
        line_items(&library, to),
        [on_order(Some("A100")), on_order(Some("A101"))]
    );
    // The suggestion stays ordered, now by the copy.
    let ordered_by: (i64, String) = library
        .connection()
        .query_row(
            "SELECT o.line_id, s.status FROM order_line_suggestions o
             JOIN suggestions s ON s.id = o.suggestion_id WHERE s.id = 5",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(ordered_by, (to.0, "ordered".to_owned()));
    // Both lines name the move.
    let end = |line: LineId, basket: BasketId, vendor: &str| TransferEnd {
        line,
        basket,
        basket_name: "Livros 2027".to_owned(),
        vendor_name: vendor.to_owned(),
        on: TODAY,
    };
    let away = library.store.transfers(line).unwrap();
    assert_eq!(away.to, Some(end(to, other, "Distribuidora Fictícia")));
    assert_eq!(away.from, None);
    let arrived = library.store.transfers(to).unwrap();
    assert_eq!(
        arrived.from,
        Some(end(line, library.basket, "Livraria Fictícia"))
    );
    assert_eq!(arrived.to, None);
}

/// Lines `lines` copied into `basket` by `actor`, paid by `fund` when one is given.
fn duplicate(
    library: &Library,
    actor: StaffId,
    lines: &[LineId],
    basket: BasketId,
    fund: Option<i64>,
) -> Result<LineOutput, LinesError> {
    library.store.change_lines(
        actor,
        LineCommand::Duplicate(LineDuplication {
            lines: lines.to_vec(),
            basket,
            fund: fund.map(FundId),
            note: Some(" Cópia para a filial ".to_owned()),
            vendor_note: None,
            today: date(2027, 3, 12),
        }),
    )
}

#[test]
fn a_line_is_copied_only_into_an_open_basket_its_buyer_manages() {
    let library = library_with_places();
    let line = saved(add(&library, library.buyer, order(1, 2)));
    let other = other_vendor(&library, "Distribuidora Fictícia");
    for (actor, lines, basket, fund, expected) in [
        (
            library.buyer,
            vec![],
            other,
            None,
            LineChangeRefusal::NoLinesChosen,
        ),
        (
            library.colleague,
            vec![line],
            other,
            None,
            LineChangeRefusal::NotYours,
        ),
        (
            library.buyer,
            vec![line, LineId(99)],
            other,
            None,
            LineChangeRefusal::Unknown(LineId(99)),
        ),
        (
            library.buyer,
            vec![line],
            other,
            Some(3),
            LineChangeRefusal::FundClosed,
        ),
        (
            library.buyer,
            vec![line],
            other,
            Some(2),
            LineChangeRefusal::FundNotYours,
        ),
        (
            library.buyer,
            vec![line],
            BasketId(99),
            None,
            LineChangeRefusal::UnknownBasket(BasketId(99)),
        ),
    ] {
        assert_eq!(
            refusal(duplicate(&library, actor, &lines, basket, fund)),
            expected
        );
    }
    library
        .connection()
        .execute(
            "UPDATE baskets SET closed_on = '2027-03-11' WHERE id = ?1",
            [other.0],
        )
        .unwrap();
    assert_eq!(
        refusal(duplicate(&library, library.buyer, &[line], other, None)),
        LineChangeRefusal::BasketClosed
    );
    // Nothing was copied by the refused attempts, the one with a good first line too.
    let count: i64 = library
        .connection()
        .query_row("SELECT count(*) FROM order_lines", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 1);
}

#[test]
fn chosen_lines_are_copied_with_their_items_unnumbered() {
    let library = library_with_places();
    let with_copies = saved(add(
        &library,
        library.buyer,
        with_items(2, ItemsMade::Ordering, Some(copies(Some("A100")))),
    ));
    let plain = saved(add(&library, library.buyer, order(1, 3)));
    let other = other_vendor(&library, "Distribuidora Fictícia");
    let done = duplicate(
        &library,
        library.buyer,
        &[plain, with_copies, plain],
        other,
        None,
    );
    let Ok(LineOutput::Duplicated(copies)) = done else {
        panic!("expected copies, got {done:?}")
    };
    // Each line once, in the order given.
    let [plain_copy, items_copy] = copies[..] else {
        panic!("expected two copies, got {copies:?}")
    };
    let source = library.store.line(plain).unwrap().unwrap();
    let copy = library.store.line(plain_copy).unwrap().unwrap();
    assert_eq!(copy.basket, other);
    assert_eq!(copy.status, LineStatus::New);
    assert_eq!(copy.instance, source.instance);
    assert_eq!(copy.fund, source.fund);
    assert_eq!(copy.prices, source.prices);
    assert_eq!(copy.terms.quantity, 3);
    assert_eq!(copy.terms.note, "Cópia para a filial");
    assert_eq!(copy.terms.vendor_note, source.terms.vendor_note);
    assert_eq!(copy.created_on, date(2027, 3, 12));
    assert_eq!(copy.creator, Some(library.buyer));
    assert_eq!(source.basket, library.basket);
    assert_eq!(source.terms.note, "Para a sala infantil");
    // The Items are copied without barcodes, on order; the line's own stay.
    let unnumbered = (None, ON_ORDER, "2027-03-12".to_owned());
    assert_eq!(
        line_items(&library, items_copy),
        [unnumbered.clone(), unnumbered]
    );
    assert_eq!(
        line_items(&library, with_copies),
        [on_order(Some("A100")), on_order(Some("A101"))]
    );
    assert!(line_items(&library, plain_copy).is_empty());
}

/// Adds a line for subscription `subscription` of the record `instance`.
fn add_for_subscription(
    library: &Library,
    instance: InstanceId,
    subscription: i64,
    order: LineOrder,
) -> Result<LineOutput, LinesError> {
    library.store.change_lines(
        library.buyer,
        LineCommand::Add {
            send: None,
            basket: library.basket,
            instance,
            order,
            rounding: PriceRounding::Exact,
            today: TODAY,
            suggestion: None,
            subscription: Some(SubscriptionId(subscription)),
        },
    )
}

/// The library with subscription 1 of `NOVEL`, 2 of another record and 3 of `NOVEL`
/// bought through another vendor.
fn library_with_subscriptions() -> Library {
    let library = library_with_places();
    library
        .connection()
        .execute_batch(
            "INSERT INTO works (id, title) VALUES (2, 'Revista fictícia');
             INSERT INTO instances (id, work_id, title) VALUES (20, 2, 'Revista fictícia');
             INSERT INTO subscriptions (id, instance_id, branch_id, frequency_id, pattern_id,
                 value_x, value_y, value_z, inner_x, inner_y, inner_z, first_issue, start_date)
                 VALUES (1, 10, 1, 7, 1, 1, 0, 0, 0, 0, 0, '2027-01-15', '2027-01-15'),
                        (2, 20, 1, 7, 1, 1, 0, 0, 0, 0, 0, '2027-01-15', '2027-01-15'),
                        (3, 10, 1, 7, 1, 1, 0, 0, 0, 0, 0, '2027-01-15', '2027-01-15');
             INSERT INTO vendors (id, name, active, notes) VALUES (90, 'Outra Fictícia', 1, '');
             INSERT INTO subscription_vendors (subscription_id, vendor_id) VALUES (3, 90);",
        )
        .unwrap();
    library
}

#[test]
fn a_subscription_of_another_record_or_vendor_is_refused() {
    let library = library_with_subscriptions();
    let ordering = || with_items(1, ItemsMade::Ordering, None);
    assert_eq!(
        refusal(add_for_subscription(&library, NOVEL, 99, ordering())),
        LineChangeRefusal::UnknownSubscription(SubscriptionId(99))
    );
    assert_eq!(
        refusal(add_for_subscription(&library, NOVEL, 2, ordering())),
        LineChangeRefusal::SubscriptionOtherRecord
    );
    // Koha offers no "Order" for a subscription bought through another vendor.
    assert_eq!(
        refusal(add_for_subscription(&library, NOVEL, 3, ordering())),
        LineChangeRefusal::SubscriptionOtherVendor
    );
}

#[test]
fn a_subscription_line_makes_no_items_and_is_the_only_one_on_order() {
    let library = library_with_subscriptions();
    let ordering = || with_items(1, ItemsMade::Ordering, None);
    // Copies typed for the line are refused: the issues make the Items.
    let typed = with_items(1, ItemsMade::Ordering, Some(copies(None)));
    assert_eq!(
        refusal(add_for_subscription(&library, NOVEL, 1, typed)),
        LineChangeRefusal::Items(ItemsRefusal::NotNow)
    );
    let fresh = library.store.subscription_order(SubscriptionId(1)).unwrap();
    assert_eq!(
        fresh.map(|order| (order.instance, order.on_order, order.last_received)),
        Some((NOVEL, false, None))
    );
    assert_eq!(
        library
            .store
            .subscription_order(SubscriptionId(99))
            .unwrap(),
        None
    );

    let first = saved(add_for_subscription(&library, NOVEL, 1, ordering()));
    let stored = library.store.line(first).unwrap().unwrap();
    assert_eq!(stored.subscription, Some(SubscriptionId(1)));
    assert_eq!((stored.items, line_items(&library, first).len()), (0, 0));
    // An edit makes no Items either.
    let edited = library.store.change_lines(
        library.buyer,
        LineCommand::Edit {
            id: first,
            row_version: 1,
            order: with_items(2, ItemsMade::Ordering, None),
            rounding: PriceRounding::Exact,
        },
    );
    assert!(matches!(edited, Ok(LineOutput::Saved { .. })), "{edited:?}");
    assert!(line_items(&library, first).is_empty());
    assert_eq!(
        refusal(add_for_subscription(&library, NOVEL, 1, ordering())),
        LineChangeRefusal::SubscriptionOnOrder
    );
    let waiting = library.store.subscription_order(SubscriptionId(1)).unwrap();
    assert_eq!(
        waiting.map(|order| (order.on_order, order.last_received)),
        Some((true, None))
    );

    // Once its copies arrive, the next line starts from it.
    library
        .connection()
        .execute(
            "UPDATE order_lines SET received = quantity, status = 'complete' WHERE id = ?1",
            [first.0],
        )
        .unwrap();
    let after = library
        .store
        .subscription_order(SubscriptionId(1))
        .unwrap()
        .unwrap();
    assert!(!after.on_order);
    let last = after.last_received.unwrap();
    assert_eq!((last.id, last.terms.quantity), (first, 2));
    let second = saved(add_for_subscription(&library, NOVEL, 1, ordering()));

    // A copy pays for the same subscription and makes no Items (Koha: `duplicate_to`).
    let duplicated = duplicate(&library, library.buyer, &[second], library.basket, None);
    let Ok(LineOutput::Duplicated(made)) = duplicated else {
        panic!("expected copies, got {duplicated:?}")
    };
    let copy = library.store.line(made[0]).unwrap().unwrap();
    assert_eq!(
        (copy.subscription, copy.items),
        (Some(SubscriptionId(1)), 0)
    );
    // So does the line that takes its place in another basket (Koha: `TransferOrder`).
    let elsewhere = other_vendor(&library, "Distribuidora Fictícia");
    let moved = transfer(&library, library.buyer, (copy.id, 1), elsewhere);
    let Ok(LineOutput::Transferred(Transferred { to, .. })) = moved else {
        panic!("expected a move, got {moved:?}")
    };
    let arrived = library.store.line(to).unwrap().unwrap();
    assert_eq!(arrived.subscription, Some(SubscriptionId(1)));

    // Deleting the subscription keeps its lines (Koha: `ON DELETE SET NULL`).
    let connection = library.connection();
    connection
        .execute_batch("PRAGMA foreign_keys = ON; DELETE FROM subscriptions WHERE id = 1;")
        .unwrap();
    let kept = library.store.line(first).unwrap().unwrap();
    assert_eq!(kept.subscription, None);
}

#[test]
fn a_subscription_lists_its_lines_newest_first() {
    let library = library_with_subscriptions();
    let ordering = || with_items(1, ItemsMade::Ordering, None);
    let first = saved(add_for_subscription(&library, NOVEL, 1, ordering()));
    library
        .connection()
        .execute(
            "UPDATE order_lines SET received = quantity, status = 'complete' WHERE id = ?1",
            [first.0],
        )
        .unwrap();
    let second = saved(add_for_subscription(&library, NOVEL, 1, ordering()));
    let paid = library.store.subscription_lines(SubscriptionId(1)).unwrap();
    assert_eq!(
        paid.iter()
            .map(|paid| (paid.line.id, paid.basket_name.as_str()))
            .collect::<Vec<_>>(),
        [(second, "Livros 2027"), (first, "Livros 2027")]
    );
    // Neither was received on an invoice.
    assert!(paid.iter().all(|paid| paid.invoice.is_none()));
    assert!(
        library
            .store
            .subscription_lines(SubscriptionId(2))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn a_subscription_starts_from_the_line_received_last() {
    let library = library_with_subscriptions();
    let ordering = |copies| with_items(copies, ItemsMade::Ordering, None);
    let receive = |line: LineId| {
        library
            .connection()
            .execute(
                "UPDATE order_lines SET received = quantity, status = 'complete' WHERE id = ?1",
                [line.0],
            )
            .unwrap();
    };
    let first = saved(add_for_subscription(&library, NOVEL, 1, ordering(2)));
    receive(first);
    let second = saved(add_for_subscription(&library, NOVEL, 1, ordering(3)));
    receive(second);
    let third = saved(add_for_subscription(&library, NOVEL, 1, ordering(4)));
    receive(third);
    let last_received = || {
        let order = library.store.subscription_order(SubscriptionId(1));
        order.unwrap().unwrap().last_received.map(|line| line.id)
    };
    // With no day received, as for lines brought from Koha without an invoice, the highest
    // number comes first (Koha: `ordernumber`).
    assert_eq!(last_received(), Some(third));

    // The first line was received on a later day than the second, so it comes first
    // (Koha: `datereceived`); the third keeps no day and comes after both.
    library
        .connection()
        .execute_batch(&format!(
            "INSERT INTO invoices (id, vendor_id, number, number_key)
                 SELECT 1, vendor_id, 'NF-1', 'nf-1' FROM baskets WHERE id = {basket};
             INSERT INTO order_line_receipts (line_id, received_on, invoice_id)
                 VALUES ({first}, '2027-03-10', 1), ({second}, '2027-02-01', 1),
                        ({third}, NULL, NULL);",
            basket = library.basket.0,
            first = first.0,
            second = second.0,
            third = third.0,
        ))
        .unwrap();
    assert_eq!(last_received(), Some(first));

    // On the same day, the highest number comes first.
    library
        .connection()
        .execute(
            "UPDATE order_line_receipts SET received_on = '2027-03-10' WHERE line_id = ?1",
            [second.0],
        )
        .unwrap();
    assert_eq!(last_received(), Some(second));
}

/// What Koha's `cancel` left, per scenario and field, recorded on the oracle by
/// `tools/koha-parity/orders_cancel.pl` (orders.md, items 19 and 28).
const CANCEL_ORACLE: &str = include_str!("data/koha-order-cancel-oracle.tsv");

/// Koha's name of what kept an Item or a record, as `cancel` leaves it in its messages.
fn koha_messages(done: &Cancellation) -> String {
    let mut messages: Vec<String> = done
        .items
        .iter()
        .filter_map(|outcome| match outcome.result {
            DeletedResult::Refused(why) => Some(format!(
                "error_delitem:{}",
                match why {
                    DeleteRefusal::OnLoan => "book_on_loan",
                    DeleteRefusal::OtherBranch => "not_same_branch",
                    DeleteRefusal::FillsHold => "book_reserved",
                    DeleteRefusal::HasHolds => "item_has_holds",
                    DeleteRefusal::Linked => "linked_analytics",
                    DeleteRefusal::LastItemForHold => "last_item_for_hold",
                    DeleteRefusal::InTransit => "in_transit",
                    DeleteRefusal::Booked => "booked",
                    DeleteRefusal::OfPartner => "of_partner",
                    DeleteRefusal::InKit => "in_kit",
                }
            )),
            DeletedResult::Deleted | DeletedResult::Gone => None,
        })
        .collect();
    if let CancelledRecord::Kept { reason, .. } = done.record {
        messages.push(
            match reason {
                RecordKept::OtherLines => "error_delbiblio_uncancelled_orders",
                RecordKept::Subscription => "error_delbiblio_subscriptions",
                RecordKept::Items => "error_delbiblio_items",
                RecordKept::Catalog(_) => "catalog",
            }
            .to_owned(),
        );
    }
    messages.sort();
    if messages.is_empty() {
        "-".to_owned()
    } else {
        messages.join(",")
    }
}

/// The fields the recorder prints for line `line`, cancelled as `done` says.
fn cancel_fields(library: &Library, scenario: &str, line: LineId, done: &Cancellation) -> String {
    let (status, on, reason) = cancel_row(library, line);
    let connection = library.connection();
    let items: i64 = connection
        .query_row(
            "SELECT count(*) FROM order_line_items WHERE line_id = ?1",
            [line.0],
            |row| row.get(0),
        )
        .unwrap();
    let record = match done.record {
        CancelledRecord::Deleted { .. } => "deleted",
        CancelledRecord::Kept { .. } | CancelledRecord::Untouched => "kept",
    };
    let today = u8::from(on.as_deref() == Some("2027-03-10"));
    [
        ("status", status),
        ("today", today.to_string()),
        ("reason", reason.unwrap_or_else(|| "-".to_owned())),
        ("messages", koha_messages(done)),
        ("items", items.to_string()),
        ("record", record.to_owned()),
    ]
    .iter()
    .map(|(field, value)| format!("{scenario}\t{field}\t{value}\n"))
    .collect::<Vec<_>>()
    .concat()
}

/// A line of `instance` with `quantity` copies, Items made with `barcode` when given.
fn line_of(
    library: &Library,
    instance: i64,
    barcode: Option<&str>,
    suggestion: Option<i64>,
) -> LineId {
    let order = match barcode {
        Some(barcode) => with_items(2, ItemsMade::Ordering, Some(copies(Some(barcode)))),
        None => order(1, 2),
    };
    saved(library.store.change_lines(
        library.buyer,
        LineCommand::Add {
            send: None,
            basket: library.basket,
            instance: InstanceId(instance),
            order,
            rounding: PriceRounding::Exact,
            today: TODAY,
            suggestion: suggestion.map(|id| FromSuggestion {
                suggestion: SuggestionId(id),
                at: noon(),
            }),
            subscription: None,
        },
    ))
}

#[test]
fn cancelling_does_what_koha_s_cancel_did_on_the_oracle() {
    let library = library_with_places();
    library
        .connection()
        .execute_batch(
            "INSERT INTO works (id, title) VALUES (11, 'Atlas fictício'), (12, 'Guia fictício'),
                 (13, 'Revista fictícia');
             INSERT INTO instances (id, work_id, title) VALUES (11, 11, 'Atlas fictício'),
                 (12, 12, 'Guia fictício'), (13, 13, 'Revista fictícia');
             INSERT INTO suggestions (id, title, author, quantity, status, suggested_on)
                 VALUES (5, 'Guia fictício', NULL, NULL, 'accepted', '2027-03-01');
             INSERT INTO order_cancel_reasons (id, name) VALUES (4, 'Esgotado');",
        )
        .unwrap();
    let mut recorded = String::new();
    let run = |scenario: &str, line: LineId, reason, delete_record| -> String {
        let done = cancelled(cancel(
            &library,
            library.buyer,
            (line, 1),
            reason,
            delete_record,
        ));
        cancel_fields(&library, scenario, line, &done)
    };
    let plain = line_of(&library, 10, Some("P100"), None);
    recorded.push_str(&run("plain", plain, Some(CancelReasonId(4)), false));
    assert_eq!(
        refusal(cancel(&library, library.buyer, (plain, 2), None, false)),
        LineChangeRefusal::AlreadyCancelled
    );
    recorded.push_str("again\trefused\terror_order_already_cancelled\n");

    let lent = line_of(&library, 11, Some("L100"), None);
    library
        .connection()
        .execute_batch(
            "INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Leitores', 12);
             INSERT INTO patrons (id, cardnumber, surname, branch_id, category_id, enrolled, expires)
                 VALUES (5, 'L-5', 'Fictícia', 1, 1, '2027-01-01', '2028-01-01');
             INSERT INTO loans (item_id, patron_id, branch_id, issued_at, due, on_site)
                 SELECT id, 5, 1, '2027-03-01T10:00:00Z', '2027-03-20T23:59:00Z', 0
                 FROM items WHERE barcode = 'L100';",
        )
        .unwrap();
    recorded.push_str(&run("loan", lent, None, true));

    let first = line_of(&library, 12, None, None);
    let second = line_of(&library, 12, None, Some(5));
    recorded.push_str(&run("other_line", first, None, true));
    recorded.push_str(&run("last_line", second, None, true));
    let status: String = library
        .connection()
        .query_row("SELECT status FROM suggestions WHERE id = 5", [], |row| {
            row.get(0)
        })
        .unwrap();
    recorded.push_str("last_line\tsuggestion\t");
    recorded.push_str(&status.to_uppercase());
    recorded.push('\n');

    library
        .connection()
        .execute_batch(
            "INSERT INTO subscriptions (id, instance_id, branch_id, frequency_id, pattern_id,
                 value_x, value_y, value_z, inner_x, inner_y, inner_z, first_issue, start_date)
                 VALUES (1, 13, 1, 7, 1, 1, 0, 0, 0, 0, 0, '2027-01-15', '2027-01-15');",
        )
        .unwrap();
    let subscribed = line_of(&library, 13, None, None);
    recorded.push_str(&run("subscription", subscribed, None, true));
    assert_eq!(recorded, CANCEL_ORACLE);
}

fn shared(quantity: u16, shares: &[(i64, u16)], copies: Option<LineCopies>) -> LineOrder {
    let branches = shares.iter().map(|&(branch, copies)| BranchCopies {
        branch: BranchId(branch),
        copies,
    });
    LineOrder {
        branches: Some(branches.collect()),
        ..with_items(quantity, ItemsMade::Ordering, copies)
    }
}

/// How many Items line `line` has in each branch.
fn items_by_branch(library: &Library, line: LineId) -> Vec<(i64, i64)> {
    library
        .connection()
        .prepare(
            "SELECT i.home_branch, count(*) FROM order_line_items o
             JOIN items i ON i.id = o.item_id WHERE o.line_id = ?1 GROUP BY 1 ORDER BY 1",
        )
        .unwrap()
        .query_map([line.0], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

#[test]
fn a_line_shared_out_among_branches_orders_items_for_each() {
    let library = library_with_places();
    library
        .connection()
        .execute_batch("INSERT INTO branches (id, name) VALUES (2, 'Anexo'), (3, 'Zona Sul');")
        .unwrap();
    let copy = || Some(copies(None));
    // Fewer copies than branches, and a branch that is not there.
    let three = [(1, 1), (2, 1), (3, 1)];
    assert_eq!(
        refusal(add(&library, library.buyer, shared(2, &three, copy()))),
        LineChangeRefusal::Items(ItemsRefusal::Shares(DistributionRefusal::TooMany {
            shared: 3,
            copies: 2
        }))
    );
    assert!(matches!(
        refusal(add(&library, library.buyer, shared(2, &[(9, 1)], copy()))),
        LineChangeRefusal::Items(ItemsRefusal::UnknownCode(_))
    ));
    // Four copies: one for each of three branches, and one still to be decided, which
    // waits in the branch of the fields.
    let line = saved(add(&library, library.buyer, shared(4, &three, copy())));
    assert_eq!(items_by_branch(&library, line), [(1, 2), (2, 1), (3, 1)]);

    // Two more for the annex.
    let edit = |version: i64, order: LineOrder| {
        library.store.change_lines(
            library.buyer,
            LineCommand::Edit {
                id: line,
                row_version: version,
                order,
                rounding: PriceRounding::Exact,
            },
        )
    };
    edit(1, shared(6, &[(1, 1), (2, 3), (3, 1)], copy())).unwrap();
    assert_eq!(items_by_branch(&library, line), [(1, 2), (2, 3), (3, 1)]);
    // The third branch already has an Item: it cannot get none, with every copy decided.
    assert_eq!(
        refusal(edit(2, shared(6, &[(1, 2), (2, 4)], None))),
        LineChangeRefusal::Items(ItemsRefusal::MadeElsewhere)
    );
    // A form without the branches keeps them, and lowering the copies below them is refused.
    let kept = library.store.line(line).unwrap().unwrap().branches;
    assert_eq!(kept.len(), 3);
}

/// A double click on "Save" of a new line (orders.md, item 29; audit of rules, ACQ-6).
#[test]
fn a_new_line_sent_twice_is_one_line() {
    let library = library();
    let send = |basket: BasketId| {
        library.store.change_lines(
            library.buyer,
            LineCommand::Add {
                send: Some(SendId::of_terminal(&["form"])),
                basket,
                instance: NOVEL,
                order: order(1, 2),
                rounding: PriceRounding::Exact,
                today: TODAY,
                suggestion: None,
                subscription: None,
            },
        )
    };
    let id = saved(send(library.basket));
    assert_eq!(
        refusal(send(library.basket)),
        LineChangeRefusal::AlreadySent(id)
    );
    // A form refused writes nothing, so its word is free for when it is corrected.
    assert_ne!(saved(add(&library, library.buyer, order(1, 2))), id);
}

/// The same with a record made with the line: neither is made twice.
#[test]
fn a_new_record_and_its_line_sent_twice_are_one() {
    let library = library();
    let short = ShortRecord {
        title: "Mapa fictício das ilhas".to_owned(),
        ..ShortRecord::default()
    };
    let send = |copies| {
        library.store.change_lines(
            library.buyer,
            LineCommand::AddWithRecord {
                send: Some(SendId::of_terminal(&["form"])),
                basket: library.basket,
                record: Box::new(short.record().unwrap()),
                order: order(1, copies),
                rounding: PriceRounding::Exact,
                today: TODAY,
                suggestion: None,
            },
        )
    };
    let id = saved(send(2));
    assert_eq!(refusal(send(2)), LineChangeRefusal::AlreadySent(id));
}
