// SPDX-License-Identifier: GPL-3.0-or-later
//! The hold of the reader who suggested a purchase
//! (docs/specs/acquisitions/suggestions.md, item 24a; receiving.md, item 18a).

use elzevir_app::circulation_settings::CirculationSettingsStore;
use elzevir_app::commands::StaffCommand;
use elzevir_app::invoices::{InvoiceCommand, InvoiceId, InvoiceOutput, Invoices};
use elzevir_app::notices::{NoticeAbout, NoticeQueue, SuggestionHold};
use elzevir_app::order_line_items::{ON_ORDER, OrderItems};
use elzevir_app::order_lines::{
    FromSuggestion, FundCheck, LineCommand, LineId, LineOrder, LineOutput, OrderLines,
};
use elzevir_app::order_receipts::{LineReceipt, ReceiptPrice, SuggestionReceived};
use elzevir_app::purchase_suggestions::SuggestionId;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::acquisitions::amount::{Amount, DecimalMark};
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::order_line::LineDraft;
use elzevir_domain::acquisitions::rate::{Discount, TaxRate};
use elzevir_domain::acquisitions::receipt::ItemStatusChange;
use elzevir_domain::acquisitions::totals::PriceRounding;
use elzevir_domain::suggestion::SuggestionDecision;
use rusqlite::Connection;

use super::*;

/// What a test buys with: the library of the hold rules and a member of staff who orders
/// and receives in basket 1 and invoice 1.
struct Purchase {
    library: Library,
    buyer: StaffId,
}

/// A purchase in a library whose `onshelfholds` is `on_shelf`.
fn purchase(on_shelf: &str) -> Purchase {
    let library = library(Some(on_shelf));
    let created = submit(
        &library.store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "compras".to_owned(),
            password_hash: String::new(),
            permissions: [
                Permission::StaffInterface,
                Permission::Orders,
                Permission::ReceiveOrders,
            ]
            .into_iter()
            .collect(),
        }),
    );
    let Ok(WriteOutput::StaffCreated(buyer)) = created else {
        panic!("{created:?}")
    };
    let purchase = Purchase { library, buyer };
    purchase
        .connection()
        .execute_batch(&format!(
            "INSERT INTO currencies VALUES ('BRL', 'R$', 1, 1, 100000, 'active');
             INSERT INTO vendors (id, name, active, notes) VALUES (1, 'Livraria Fictícia', 1, '');
             INSERT INTO budgets (id, description, first_day, last_day, active, locked)
                 VALUES (1, 'Livros 2026', '2026-01-01', '2026-12-31', 1, 0);
             INSERT INTO funds (id, budget_id, code, code_key, name, allocated, access)
                 VALUES (1, 1, 'LIV', 'liv', 'Livros', 0, 'anyone');
             INSERT INTO baskets (id, vendor_id, name, created_on, standing, creator_id)
                 VALUES (1, 1, 'Cesta 1', '2026-11-02', 0, {});
             INSERT INTO invoices (id, vendor_id, number, number_key)
                 VALUES (1, 1, 'NF 1', 'nf 1');",
            buyer.0
        ))
        .unwrap();
    purchase
}

fn amount(text: &str) -> Amount {
    Amount::parse(text, DecimalMark::Point).unwrap()
}

impl Purchase {
    fn connection(&self) -> Connection {
        Connection::open(self.library.dir.path().join("elzevir.db")).unwrap()
    }

    fn turn_on(&self) {
        self.connection()
            .execute("UPDATE circulation_settings SET hold_for_suggester = 1", [])
            .unwrap();
    }

    /// A reader with an address who asked to hear about suggestions.
    fn reader(&self, card: &str) -> PatronId {
        let patron = self.library.patron(card);
        self.connection()
            .execute_batch(&format!(
                "UPDATE patrons SET email = '{card}@example.org' WHERE id = {id};
                 DELETE FROM due_notice_preferences WHERE patron_id = {id};
                 INSERT INTO due_notice_preferences (patron_id, kind, digest, email)
                     VALUES ({id}, 'SUGGESTION', 0, 1);",
                id = patron.0
            ))
            .unwrap();
        patron
    }

    /// Suggestion `id` of `patron`, on day `day` of November.
    fn suggestion(
        &self,
        id: i64,
        patron: Option<PatronId>,
        status: &str,
        (day, isbn, record): (u8, Option<&str>, bool),
    ) {
        self.connection()
            .execute(
                "INSERT INTO suggestions (id, patron_id, title, status, suggested_on, isbn,
                     instance_id)
                 VALUES (?1, ?2, 'Dom Casmurro', ?3, ?4, ?5, ?6)",
                rusqlite::params![
                    id,
                    patron.map(|patron| patron.0),
                    status,
                    format!("2026-11-{day:02}"),
                    isbn,
                    record.then_some(self.library.instance.0),
                ],
            )
            .unwrap();
    }

    /// Orders one copy of the record from suggestion `id`; the line and the holds placed.
    fn order(&self, id: i64) -> (LineId, Vec<HoldId>) {
        let command = LineCommand::Add {
            send: None,
            basket: elzevir_app::baskets::BasketId(1),
            instance: self.library.instance,
            order: LineOrder {
                branches: None,
                fund: FundId(1),
                currency: None,
                fund_check: FundCheck::Confirmed,
                items: OrderItems::Unchecked,
                terms: LineDraft {
                    quantity: 1,
                    list_price: amount("20"),
                    discount: Discount::from_ten_thousandths(0).unwrap(),
                    tax_rate: TaxRate::from_ten_thousandths(0).unwrap(),
                    replacement: None,
                    unit: None,
                    uncertain: false,
                    note: String::new(),
                    vendor_note: String::new(),
                    delivery_on: None,
                },
            },
            rounding: PriceRounding::Exact,
            today: date(2026, 11, 20),
            suggestion: Some(FromSuggestion {
                suggestion: SuggestionId(id),
                at: AT.parse().unwrap(),
            }),
            subscription: None,
        };
        match self.library.store.change_lines(self.buyer, command) {
            Ok(LineOutput::Saved { id, holds, .. }) => (id, holds),
            other => panic!("{other:?}"),
        }
    }

    /// Receives `line` in full, telling the reader `reason`; the holds placed.
    fn receive(&self, line: LineId, reason: &str) -> Vec<HoldId> {
        self.connection()
            .execute(
                "UPDATE baskets SET closed_on = '2026-11-20' WHERE id = 1",
                [],
            )
            .unwrap();
        self.connection()
            .execute(
                "UPDATE order_lines SET status = 'ordered' WHERE id = ?1",
                [line.0],
            )
            .unwrap();
        let version = self
            .connection()
            .query_row(
                "SELECT row_version FROM order_lines WHERE id = ?1",
                [line.0],
                |row| row.get(0),
            )
            .unwrap();
        let receipt = LineReceipt {
            branches: None,
            line,
            line_version: version,
            invoice: InvoiceId(1),
            invoice_version: 1,
            copies: 1,
            received_on: date(2026, 11, 20),
            today: None,
            early: false,
            fund: FundId(1),
            price: ReceiptPrice::Local(amount("20")),
            tax_rate: TaxRate::from_ten_thousandths(0).unwrap(),
            replacement: amount("20"),
            note: String::new(),
            rounding: PriceRounding::Exact,
            items: Vec::new(),
            item_status: ItemStatusChange::Available,
            made: OrderItems::Unchecked,
            suggestion: Some(SuggestionReceived {
                reason: Some(reason.to_owned()),
                at: AT.parse().unwrap(),
            }),
        };
        match self
            .library
            .store
            .change_invoices(self.buyer, InvoiceCommand::Receive(Box::new(receipt)))
        {
            Ok(InvoiceOutput::Received(done)) => done.holds,
            other => panic!("{other:?}"),
        }
    }

    /// Each decision notice waiting: who gets it, the decision, the reason and what it says
    /// about the hold.
    fn told(&self) -> Vec<Told> {
        self.library
            .store
            .pending_emails(50)
            .unwrap()
            .into_iter()
            .filter_map(|notice| match notice.about {
                NoticeAbout::Suggestion(about) => {
                    Some((notice.to.unwrap(), about.decision, about.reason, about.hold))
                }
                _ => None,
            })
            .collect()
    }

    /// The patrons in the queue of the record, in order.
    fn queue(&self) -> Vec<i64> {
        self.connection()
            .prepare("SELECT patron_id FROM holds ORDER BY priority")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    fn status(&self, id: i64) -> String {
        self.connection()
            .query_row(
                "SELECT status FROM suggestions WHERE id = ?1",
                [id],
                |row| row.get(0),
            )
            .unwrap()
    }
}

type Told = (
    String,
    SuggestionDecision,
    Option<String>,
    Option<SuggestionHold>,
);

fn to(card: &str) -> String {
    format!("{card}@example.org")
}

#[test]
fn an_arrival_offers_the_hold_only_to_a_reader_who_may_place_it() {
    let offered = |on_shelf: &str, before: &dyn Fn(&Purchase, PatronId)| {
        let purchase = purchase(on_shelf);
        let ana = purchase.reader("000901");
        purchase.suggestion(1, Some(ana), "accepted", (3, None, false));
        let (line, holds) = purchase.order(1);
        assert_eq!(holds, [], "the choice is off");
        purchase.library.item("000A", ItemStatus::default());
        before(&purchase, ana);
        assert_eq!(purchase.receive(line, ""), []);
        assert_eq!(purchase.queue(), [] as [i64; 0]);
        let told = purchase.told();
        let [
            (_, ordered, _, None),
            (_, SuggestionDecision::Available, _, hold),
        ] = &told[..]
        else {
            panic!("{told:?}")
        };
        assert_eq!(*ordered, SuggestionDecision::Ordered);
        *hold
    };
    let nothing = |_: &Purchase, _: PatronId| {};
    assert_eq!(offered("1", &nothing), Some(SuggestionHold::Offered));
    // The library keeps Items on the shelf from being held.
    assert_eq!(offered("0", &nothing), None);
    // A restricted reader, a record the OPAC hides, a record without Items.
    let sql = |text: &'static str| {
        move |purchase: &Purchase, _: PatronId| {
            purchase.connection().execute_batch(text).unwrap();
        }
    };
    let restricted = |purchase: &Purchase, ana: PatronId| {
        purchase
            .connection()
            .execute(
                "INSERT INTO patron_restrictions (patron_id, kind, created_at)
                 VALUES (?1, 'SUSPENSION', '2026-11-19T10:00:00-03:00')",
                [ana.0],
            )
            .unwrap();
    };
    assert_eq!(offered("1", &restricted), None);
    assert_eq!(
        offered("1", &sql("UPDATE instances SET opac_hidden = 1")),
        None
    );
    // Hidden by a rule of the library, not by its own flag (opac-visibility.md).
    let by_rule = "INSERT INTO opac_item_rules (criterion, value) VALUES ('home_branch', 1)";
    assert_eq!(offered("1", &sql(by_rule)), None);
    assert_eq!(offered("1", &sql("DELETE FROM items")), None);
}

#[test]
fn the_choice_holds_the_title_on_ordering_and_the_arrival_repeats_nothing() {
    // An Item on order may be held even where the shelf's may not.
    let purchase = purchase("0");
    purchase.turn_on();
    purchase.library.item(
        "000A",
        ItemStatus {
            not_for_loan: ON_ORDER,
            ..ItemStatus::default()
        },
    );
    let ana = purchase.reader("000901");
    purchase.suggestion(1, Some(ana), "accepted", (3, None, false));
    let (line, holds) = purchase.order(1);
    assert_eq!(holds.len(), 1);
    assert_eq!(purchase.queue(), [ana.0]);
    // The hold's History names the order that placed it.
    let kinds: Vec<String> = purchase
        .connection()
        .prepare(
            "SELECT a.kind FROM audit_entities e JOIN audit_log a ON a.seq = e.audit_seq
             WHERE e.entity_kind = 6 AND e.entity_id = ?1",
        )
        .unwrap()
        .query_map([holds[0].0], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(kinds, ["acquisitions.add_order_line"]);
    // And the hold says that a suggestion, not a person at the desk, placed it.
    let channel: u8 = purchase
        .connection()
        .query_row("SELECT channel FROM holds", [], |row| row.get(0))
        .unwrap();
    assert_eq!(channel, elzevir_app::holds::HoldChannel::Suggestion.code());

    assert_eq!(purchase.receive(line, "Chegou"), []);
    assert_eq!(purchase.queue(), [ana.0]);
    assert_eq!(
        purchase.told(),
        [
            (
                to("000901"),
                SuggestionDecision::Ordered,
                None,
                Some(SuggestionHold::Placed)
            ),
            (
                to("000901"),
                SuggestionDecision::Available,
                Some("Chegou".to_owned()),
                Some(SuggestionHold::Placed)
            ),
        ]
    );
}

#[test]
fn every_suggestion_of_the_book_arrives_and_the_first_reader_is_first_in_the_queue() {
    let purchase = purchase("1");
    purchase.turn_on();
    purchase
        .connection()
        .execute(
            "INSERT INTO instance_identifiers (instance_id, position, kind, value)
             VALUES (?1, 0, 1, '9788535914849')",
            [purchase.library.instance.0],
        )
        .unwrap();
    let readers = ["000901", "000902", "000903", "000904", "000905"].map(|c| purchase.reader(c));
    let [line_reader, first, by_isbn, pending, by_title] = readers;
    purchase.suggestion(1, Some(line_reader), "accepted", (5, None, true));
    purchase.suggestion(2, Some(first), "accepted", (2, None, true));
    purchase.suggestion(
        3,
        Some(by_isbn),
        "accepted",
        (9, Some("85-359-1484-6"), false),
    );
    purchase.suggestion(4, Some(pending), "pending", (1, None, true));
    purchase.suggestion(
        5,
        Some(by_title),
        "accepted",
        (1, Some("9788535902778"), false),
    );
    purchase.suggestion(6, None, "accepted", (1, None, true));
    // Nothing to hold yet: the order goes on without the hold.
    let (line, holds) = purchase.order(1);
    assert_eq!(holds, []);
    purchase.library.item("000A", ItemStatus::default());
    assert_eq!(purchase.receive(line, "Chegou para você").len(), 3);
    assert_eq!(purchase.queue(), [first.0, line_reader.0, by_isbn.0]);
    assert_eq!(
        [1, 2, 3, 4, 5, 6].map(|id| purchase.status(id)),
        [
            "available",
            "available",
            "available",
            "pending",
            "accepted",
            "available"
        ]
    );
    let told: Vec<_> = purchase
        .told()
        .into_iter()
        .filter(|(_, decision, ..)| *decision == SuggestionDecision::Available)
        .map(|(to, _, reason, hold)| (to, reason, hold))
        .collect();
    let placed = Some(SuggestionHold::Placed);
    assert_eq!(
        told,
        [
            (to("000902"), None, placed),
            (to("000901"), Some("Chegou para você".to_owned()), placed),
            (to("000903"), None, placed),
        ]
    );
}

#[test]
fn a_reader_the_rules_refuse_gets_no_hold_and_one_without_the_message_still_does() {
    let purchase = purchase("1");
    purchase.turn_on();
    purchase.library.item("000A", ItemStatus::default());
    let [restricted, silent] = ["000901", "000902"].map(|card| purchase.reader(card));
    purchase
        .connection()
        .execute_batch(&format!(
            "INSERT INTO patron_restrictions (patron_id, kind, created_at)
                 VALUES ({}, 'SUSPENSION', '2026-11-19T10:00:00-03:00');
             DELETE FROM due_notice_preferences WHERE patron_id = {};",
            restricted.0, silent.0
        ))
        .unwrap();
    purchase.suggestion(1, Some(restricted), "accepted", (3, None, true));
    purchase.suggestion(2, Some(silent), "accepted", (4, None, true));
    let (line, holds) = purchase.order(1);
    assert_eq!(holds, []);
    assert_eq!(purchase.receive(line, "").len(), 1);
    assert_eq!(purchase.queue(), [silent.0]);
    let told: Vec<_> = purchase
        .told()
        .into_iter()
        .map(|(to, _, _, hold)| (to, hold))
        .collect();
    assert_eq!(told, [(to("000901"), None), (to("000901"), None)]);
}

#[test]
fn the_migration_runs_again_on_a_schema_that_has_its_columns() {
    let Library { dir, store, .. } = library(None);
    store.shutdown().unwrap();
    let path = dir.path().join("elzevir.db");
    let connection = Connection::open(&path).unwrap();
    let rewind = |sql: &str| {
        connection.execute_batch(sql).unwrap();
        let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
        assert!(!store.policy_in_force().unwrap().hold_for_suggester().value);
        store.shutdown().unwrap();
    };
    rewind("PRAGMA user_version = 292;");
    rewind(
        "ALTER TABLE circulation_settings DROP COLUMN hold_for_suggester;
         ALTER TABLE notice_suggestions DROP COLUMN hold;
         PRAGMA user_version = 292;",
    );
}
