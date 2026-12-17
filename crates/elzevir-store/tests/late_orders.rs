// SPDX-License-Identifier: GPL-3.0-or-later
//! Late order lines and their claims through the store
//! (docs/specs/acquisitions/late-orders.md, items 1 to 6, 9, 10, 13 and 14).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;

use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::late_orders::{
    ClaimRecorded, DeliveryChange, LateOrderCommand, LateOrderOutput, LateOrderRefusal, LateOrders,
    LateOrdersError, LateQuery, OrderClaim,
};
use elzevir_app::order_lines::LineId;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::vendors::{VendorCommand, VendorId, VendorOutput, Vendors};
use elzevir_domain::acquisitions::late_order::{Delay, Window};
use elzevir_domain::acquisitions::purchasing::Purchasing;
use elzevir_domain::acquisitions::vendor::Vendor;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::ToSpan;
use jiff::civil::{Date, date};
use rusqlite::Connection;

const TODAY: Date = date(2027, 3, 10);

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

fn days_ago(days: i64) -> String {
    TODAY.checked_sub(days.days()).unwrap().to_string()
}

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    receiver: StaffId,
    buyer: StaffId,
    chief: StaffId,
    alfa: VendorId,
    beta: VendorId,
}

impl Library {
    fn connection(&self) -> Connection {
        let connection = Connection::open(self.dir.path().join("elzevir.db")).unwrap();
        connection
            .execute_batch("PRAGMA foreign_keys = ON;")
            .unwrap();
        connection
    }

    fn vendor(&self, keeper: StaffId, name: &str, delivery_days: Option<u16>) -> VendorId {
        let added = Vendors::change(
            &self.store,
            keeper,
            VendorCommand::Add(Vendor {
                name: name.to_owned(),
                active: true,
                notes: String::new(),
                contacts: Vec::new(),
                purchasing: Purchasing {
                    delivery_days,
                    ..Purchasing::new_vendor()
                },
            }),
        )
        .unwrap();
        let VendorOutput::Saved { id, .. } = added else {
            panic!("expected a vendor, got {added:?}")
        };
        id
    }

    /// A basket of `vendor`, closed `closed` days ago or open.
    fn basket(&self, id: i64, vendor: VendorId, closed: Option<i64>) {
        self.connection()
            .execute(
                "INSERT INTO baskets (id, vendor_id, name, created_on, closed_on)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                rusqlite::params![
                    id,
                    vendor.0,
                    format!("Cesta {id}"),
                    days_ago(30),
                    closed.map(days_ago)
                ],
            )
            .unwrap();
    }

    /// A line of 20.00 in `basket`, with its status, copies and expected day.
    fn line(&self, id: i64, basket: i64, status: &str, copies: (u32, u32), own: Option<i64>) {
        let amount = 20_000_000_i64;
        self.connection()
            .execute(
                "INSERT INTO order_lines (id, basket_id, instance_id, fund_id, quantity,
                     received, rate, list_includes_tax, list_price, discount, tax_rate, retail,
                     replacement, estimated, unit, retail_tax_included, retail_tax_excluded,
                     estimated_tax_included, estimated_tax_excluded, unit_tax_included,
                     unit_tax_excluded, tax_value, delivery_on, status, created_on)
                 VALUES (?1, ?2, 10, 1, ?3, ?4, 100000, 1, ?5, 0, 0, ?5, ?5, ?5, ?5, ?5, ?5,
                     ?5, ?5, ?5, ?5, 0, ?6, ?7, ?8)",
                rusqlite::params![
                    id,
                    basket,
                    copies.0,
                    copies.1,
                    amount,
                    own.map(days_ago),
                    status,
                    days_ago(30)
                ],
            )
            .unwrap();
    }
}

/// Two vendors: Alfa delivers in two days, Beta has no delivery time. Alfa has an open
/// basket (1) and baskets closed 1, 3 and 5 days ago (2 to 4), as Koha's `filter_by_late`
/// subtest; Beta one closed 4 days ago (5).
fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let keeper = account(&store, "fornecedores", &[Permission::Vendors]);
    let receiver = account(&store, "recebimento", &[Permission::ReceiveOrders]);
    let buyer = account(&store, "compras", &[Permission::Orders]);
    let chief = account(&store, "chefia", &[Permission::AllOrders]);
    Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "INSERT INTO currencies VALUES ('BRL', 'R$', 1, 1, 100000, 'active');
             INSERT INTO works (id, title) VALUES (1, 'Romance fictício');
             INSERT INTO instances (id, work_id, title) VALUES (10, 1, 'Romance fictício');
             INSERT INTO budgets (id, description, first_day, last_day, active, locked)
                 VALUES (1, 'Livros 2027', '2027-01-01', '2027-12-31', 1, 0);
             INSERT INTO funds (id, budget_id, code, code_key, name, allocated, access)
                 VALUES (1, 1, 'LIV', 'liv', 'Livros', 0, 'anyone');",
        )
        .unwrap();
    let mut library = Library {
        dir,
        store,
        receiver,
        buyer,
        chief,
        alfa: VendorId(0),
        beta: VendorId(0),
    };
    library.alfa = library.vendor(keeper, "Agência Alfa", Some(2));
    library.beta = library.vendor(keeper, "Livraria Beta", None);
    library.basket(1, library.alfa, None);
    library.basket(2, library.alfa, Some(1));
    library.basket(3, library.alfa, Some(3));
    library.basket(4, library.alfa, Some(5));
    library.basket(5, library.beta, Some(4));
    library.line(1, 1, "new", (1, 0), None);
    library.line(2, 2, "ordered", (1, 0), None);
    library.line(3, 3, "ordered", (1, 0), None);
    library.line(4, 4, "ordered", (1, 0), None);
    library.line(5, 4, "complete", (1, 1), None);
    library.line(6, 4, "cancelled", (1, 0), None);
    library.line(7, 5, "partial", (3, 1), Some(-2));
    library
}

fn query(delay: u16, window: Window, vendor: Option<VendorId>) -> LateQuery {
    LateQuery {
        delay: Delay::days(delay).unwrap(),
        window,
        vendor,
        today: TODAY,
    }
}

fn late_ids(library: &Library, query: &LateQuery) -> Vec<i64> {
    library
        .store
        .late_lines(query)
        .unwrap()
        .lines
        .iter()
        .map(|line| line.line.0)
        .collect()
}

fn claim(library: &Library, actor: StaffId, vendor: VendorId, lines: &[i64]) -> ClaimResult {
    library.store.change_late_orders(
        actor,
        LateOrderCommand::Claim(OrderClaim {
            vendor,
            lines: lines.iter().copied().map(LineId).collect(),
            today: TODAY,
        }),
    )
}

type ClaimResult = Result<LateOrderOutput, LateOrdersError>;

fn recorded(result: ClaimResult) -> ClaimRecorded {
    match result {
        Ok(LateOrderOutput::Claimed(recorded)) => recorded,
        other => panic!("expected a claim, got {other:?}"),
    }
}

fn refusal(result: ClaimResult) -> LateOrderRefusal {
    match result {
        Err(LateOrdersError::Refused(refusal)) => refusal,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

fn claims(library: &Library) -> Vec<(i64, Vec<Date>)> {
    library
        .store
        .waiting_lines()
        .unwrap()
        .into_iter()
        .filter(|line| !line.claims.is_empty())
        .map(|line| (line.line.0, line.claims))
        .collect()
}

#[test]
fn late_lines_follow_koha_s_rule_and_offer_their_vendors() {
    let library = library();
    let waiting: Vec<i64> = library
        .store
        .waiting_lines()
        .unwrap()
        .iter()
        .map(|line| line.line.0)
        .collect();
    assert_eq!(
        waiting,
        [2, 3, 4, 7],
        "open, complete and cancelled lines wait for nothing"
    );

    // Expected: line 2 tomorrow, 3 yesterday, 4 three days ago, 7 two days from now (its
    // own date, over Beta's closing day).
    let all = query(0, Window::default(), None);
    assert_eq!(late_ids(&library, &all), [4, 3, 2, 7]);
    for (delay, expected) in [
        (1, vec![4, 3, 2, 7]),
        (3, vec![4, 3, 7]),
        (4, vec![4, 7]),
        (5, vec![4]),
        (6, vec![]),
    ] {
        assert_eq!(
            late_ids(&library, &query(delay, Window::default(), None)),
            expected,
            "delay {delay}"
        );
    }
    let first = TODAY.checked_sub(6.days()).unwrap();
    let from = Window::new(Some(first), None).unwrap();
    assert_eq!(
        late_ids(&library, &query(0, from, None)),
        [4, 3],
        "a first day alone ends today"
    );

    let list = library
        .store
        .late_lines(&query(0, Window::default(), Some(library.beta)))
        .unwrap();
    let names: Vec<&str> = list
        .vendors
        .iter()
        .map(|vendor| vendor.name.as_str())
        .collect();
    assert_eq!(names, ["Agência Alfa", "Livraria Beta"]);
    assert_eq!(list.lines.len(), 1);
    let partly = &list.lines[0];
    assert_eq!(partly.title.as_deref(), Some("Romance fictício"));
    assert_eq!(partly.basket_name, "Cesta 5");
    assert_eq!(partly.wait.days_since_closed(TODAY), Some(4));
    let details = &partly.details;
    assert_eq!(
        (details.budget.as_str(), details.fund.as_str()),
        ("Livros 2027", "Livros")
    );
    assert_eq!(details.retail.millionths(), 20_000_000);
    assert_eq!(details.basket_created_on.to_string(), days_ago(30));
    assert_eq!(details.isbn, None);
}

#[test]
fn a_claim_is_recorded_per_line_and_counted() {
    let library = library();
    let got = recorded(claim(&library, library.receiver, library.alfa, &[3, 2]));
    assert_eq!(got.claimed, [LineId(3), LineId(2)]);
    assert!(got.kept.is_empty());
    recorded(claim(&library, library.receiver, library.alfa, &[3]));
    assert_eq!(
        claims(&library),
        [(2, vec![TODAY]), (3, vec![TODAY, TODAY])],
        "claiming twice on one day records two claims"
    );

    // A line received between the list and the claim gets none and is named.
    library
        .connection()
        .execute(
            "UPDATE order_lines SET status = 'complete', received = 1 WHERE id = 4",
            [],
        )
        .unwrap();
    let got = recorded(claim(&library, library.receiver, library.alfa, &[4, 2]));
    assert_eq!(got.claimed, [LineId(2)]);
    assert_eq!(got.kept, [LineId(4)]);
    let stored: i64 = library
        .connection()
        .query_row(
            "SELECT count(*) FROM order_line_claims WHERE line_id = 4",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(stored, 0);
}

#[test]
fn a_claim_is_refused_whole_for_its_reasons() {
    let library = library();
    let refused =
        |vendor: VendorId, lines: &[i64]| refusal(claim(&library, library.receiver, vendor, lines));
    assert_eq!(refused(library.alfa, &[]), LateOrderRefusal::Empty);
    assert_eq!(
        refused(library.alfa, &[2, 2]),
        LateOrderRefusal::Repeated(LineId(2))
    );
    assert_eq!(
        refused(library.alfa, &[2, 99]),
        LateOrderRefusal::UnknownLine(LineId(99))
    );
    assert_eq!(
        refused(library.alfa, &[2, 7]),
        LateOrderRefusal::OtherVendor(LineId(7))
    );
    assert_eq!(refused(VendorId(99), &[2]), LateOrderRefusal::UnknownVendor);
    assert!(
        matches!(
            claim(&library, library.buyer, library.alfa, &[2]),
            Err(LateOrdersError::Unavailable(_))
        ),
        "ordering alone does not claim"
    );
    assert!(claims(&library).is_empty(), "nothing was recorded");
}

#[test]
fn claims_go_with_their_line() {
    let library = library();
    recorded(claim(&library, library.receiver, library.beta, &[7]));
    let connection = library.connection();
    connection
        .execute("DELETE FROM order_lines WHERE id = 7", [])
        .unwrap();
    let left: i64 = connection
        .query_row("SELECT count(*) FROM order_line_claims", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(left, 0);
}

fn change(
    library: &Library,
    actor: StaffId,
    line: i64,
    version: i64,
    day: Option<Date>,
) -> ClaimResult {
    library.store.change_late_orders(
        actor,
        LateOrderCommand::ChangeDelivery(DeliveryChange {
            line: LineId(line),
            row_version: version,
            delivery_on: day,
        }),
    )
}

fn expected(library: &Library, line: i64) -> (i64, Option<Date>) {
    let found = library
        .store
        .waiting_lines()
        .unwrap()
        .into_iter()
        .find(|waiting| waiting.line.0 == line)
        .unwrap();
    (found.row_version, found.expected_on())
}

#[test]
fn the_expected_date_is_saved_cleared_and_audited() {
    let library = library();
    library
        .connection()
        .execute(
            "UPDATE baskets SET creator_id = ?1 WHERE id = 2",
            [library.buyer.0],
        )
        .unwrap();
    let later = TODAY.checked_add(20.days()).unwrap();
    assert_eq!(
        change(&library, library.buyer, 2, 1, Some(later)).unwrap(),
        LateOrderOutput::DeliveryChanged {
            line: LineId(2),
            row_version: 2
        }
    );
    assert_eq!(expected(&library, 2), (2, Some(later)));
    assert_eq!(
        refusal(change(&library, library.buyer, 2, 1, None)),
        LateOrderRefusal::Stale(LineId(2)),
        "a form read before the change is stale"
    );
    change(&library, library.buyer, 2, 2, None).unwrap();
    assert_eq!(
        expected(&library, 2),
        (3, TODAY.checked_add(1.days()).ok()),
        "cleared, the line takes the closing day plus the vendor's delivery time"
    );
    let audited: i64 = library
        .connection()
        .query_row(
            "SELECT count(*) FROM audit_log WHERE kind = 'acquisitions.change_delivery_date'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(audited, 2);
    let claims_left: i64 = library
        .connection()
        .query_row("SELECT count(*) FROM order_line_claims", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(claims_left, 0, "only the expected date changes");
}

#[test]
fn the_expected_date_is_refused_for_its_reasons() {
    let library = library();
    let refused = |actor: StaffId, line: i64| refusal(change(&library, actor, line, 1, None));
    for line in [1, 5, 6] {
        assert_eq!(
            refused(library.chief, line),
            LateOrderRefusal::NotWaiting(LineId(line)),
            "line {line}: open basket, received or cancelled"
        );
    }
    assert_eq!(
        refused(library.chief, 99),
        LateOrderRefusal::UnknownLine(LineId(99))
    );
    assert_eq!(
        refused(library.buyer, 3),
        LateOrderRefusal::NotYours(LineId(3)),
        "ordering alone manages only one's own baskets"
    );
    assert!(
        matches!(
            change(&library, library.receiver, 3, 1, None),
            Err(LateOrdersError::Unavailable(_))
        ),
        "receiving alone does not change the expected date"
    );
    change(&library, library.chief, 3, 1, None).unwrap();
    assert_eq!(
        expected(&library, 3).0,
        2,
        "all orders manages every basket"
    );
}
