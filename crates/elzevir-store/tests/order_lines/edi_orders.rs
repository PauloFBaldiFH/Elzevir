// SPDX-License-Identifier: GPL-3.0-or-later
//! The order of a basket as an EDIFACT file, through the real store
//! (docs/specs/acquisitions/edifact.md, items 37 to 48). Every code is invented.

use elzevir_app::edi::{
    Alone, ConnectionDetails, CopyPlace, Edi, EdiCommand, EdiError, EdiOrderId, EdiOutput,
    EdiRefusal, GivenBy, OrderNumber, OrdersBy, OrdersGo,
};
use elzevir_app::modules::{ModuleCommand, ModuleSettings};
use elzevir_data::module::Module;

use super::*;

const CODE: &str = "7890000000017";

/// A library whose vendor takes orders as `by` says, and the account that keeps connections.
pub(super) fn taking(by: OrdersBy) -> (Library, StaffId, VendorId) {
    let library = library();
    let keeper = account(
        &library.store,
        "conexoes",
        &[Permission::EdiConnections, Permission::System],
    );
    let module = ModuleCommand::Switch {
        module: Module::Edi,
        on: true,
        row_version: 0,
    };
    library.store.change_module(keeper, module).unwrap();
    library
        .connection()
        .execute_batch(
            "INSERT INTO branches (id, name) VALUES (1, 'Central'), (2, 'Norte');
             INSERT INTO koha_codes (kind, local_id, code) VALUES (1, 2, 'NTE');
             INSERT INTO edi_own_codes (code, given_by, branch_id)
                 VALUES ('7890000000024', '14', NULL), ('7890000000031', '14', 2);
             INSERT INTO instance_identifiers (instance_id, position, kind, value)
                 VALUES (10, 1, 1, '9780000000026');",
        )
        .unwrap();
    let vendor: i64 = library
        .connection()
        .query_row("SELECT id FROM vendors", [], |row| row.get(0))
        .unwrap();
    let vendor = VendorId(vendor);
    connect(&library, keeper, details(vendor, CODE, by)).unwrap();
    (library, keeper, vendor)
}

fn details(vendor: VendorId, code: &str, orders: OrdersBy) -> ConnectionDetails {
    ConnectionDetails {
        description: format!("Pedidos {code}"),
        vendor,
        code: code.to_owned(),
        given_by: GivenBy::Ean,
        kinds: Vec::new(),
        on: true,
        orders,
        delivery_fund: None,
        alone: Alone::default(),
    }
}

fn connect(
    library: &Library,
    keeper: StaffId,
    details: ConnectionDetails,
) -> Result<EdiOutput, EdiError> {
    library
        .store
        .change_edi(keeper, EdiCommand::Connect(details))
}

pub(super) fn for_real() -> OrdersBy {
    OrdersBy {
        go: OrdersGo::ForReal,
        sequence: Some(CopyPlace::Sublocation),
        ..OrdersBy::default()
    }
}

/// Opens or closes the basket.
pub(super) fn turn(library: &Library, close: bool) {
    let id = library.basket;
    let row_version = library.store.basket(id).unwrap().unwrap().row_version;
    let command = if close {
        BasketCommand::Close {
            id,
            row_version,
            today: TODAY,
            group: false,
        }
    } else {
        BasketCommand::Reopen { id, row_version }
    };
    library
        .store
        .change_baskets(library.buyer, command)
        .unwrap();
}

pub(super) fn make(
    library: &Library,
    actor: StaffId,
    another: bool,
) -> Result<(i64, bool), EdiError> {
    let basket = library.basket;
    let command = EdiCommand::Order { basket, another };
    match library.store.change_edi(actor, command)? {
        EdiOutput::Ordered { order, again, .. } => Ok((order.0, again)),
        other => panic!("{other:?}"),
    }
}

fn why(result: Result<(i64, bool), EdiError>) -> EdiRefusal {
    match result {
        Err(EdiError::Refused(refusal)) => refusal,
        other => panic!("{other:?}"),
    }
}

/// The file of an order, which is in Latin-1.
pub(super) fn text(library: &Library, order: i64) -> String {
    let file = library.store.order_file(library.basket, EdiOrderId(order));
    let bytes = file.unwrap().unwrap().1;
    bytes.into_iter().map(char::from).collect()
}

#[test]
fn an_order_is_kept_and_given_again_until_the_basket_changes() {
    let (library, ..) = taking(for_real());
    let shared = LineOrder {
        branches: Some(vec![BranchCopies {
            branch: BranchId(2),
            copies: 1,
        }]),
        ..order(1, 2)
    };
    let line = saved(add(&library, library.buyer, shared));
    assert_eq!(
        why(make(&library, library.buyer, false)),
        EdiRefusal::BasketOpen
    );
    library
        .connection()
        .execute(
            "UPDATE baskets SET delivery_branch_id = 1, billing_branch_id = 1",
            [],
        )
        .unwrap();
    turn(&library, true);
    assert_eq!(
        why(make(&library, library.colleague, false)),
        EdiRefusal::NotYours
    );

    assert_eq!(make(&library, library.buyer, false).unwrap(), (1, false));
    let first = text(&library, 1);
    for part in [
        "UNB+UNOC:3+7890000000024:14+7890000000017:14+",
        "+00000000000001++ORDERS'UNH+ME000000000001+ORDERS:D:96A:UN:EAN008'",
        "BGM+220+00000000001+9'",
        "CUX+2:USD:9'LIN+1++9780000000026:EN'PIA+5+",
        "IMD+L+050+:::Romance fictício'QTY+21:2'",
        // The one that is shared goes by its code in Koha, the other by the name.
        "GIR+001+LIV:LFN+NTE:LLO'GIR+002+LIV:LFN+Central:LLO'",
        &format!("PRI+AAE:20.00:CA'RFF+LI:{}'UNS+S'CNT+2:1'", line.0),
    ] {
        assert!(first.contains(part), "{part}\n{first}");
    }
    assert_eq!(make(&library, library.buyer, false).unwrap(), (1, true));
    let orders = library.store.basket_orders(library.basket).unwrap();
    assert!(!orders.changed && orders.made.len() == 1, "{orders:?}");

    // Opened and closed with nothing changed, it is the same order.
    turn(&library, false);
    turn(&library, true);
    assert_eq!(make(&library, library.buyer, false).unwrap(), (1, true));
    turn(&library, false);
    saved(add(&library, library.buyer, order(1, 1)));
    turn(&library, true);
    assert!(library.store.basket_orders(library.basket).unwrap().changed);
    assert_eq!(
        why(make(&library, library.buyer, false)),
        EdiRefusal::OrderChanged
    );
    assert_eq!(make(&library, library.buyer, true).unwrap(), (2, false));
    assert_eq!(make(&library, library.buyer, true).unwrap(), (2, true));
    assert_eq!(text(&library, 1), first, "what was made stays as it was");
    assert!(text(&library, 2).contains("CNT+2:2'"));
}

#[test]
fn one_connection_takes_the_orders_of_a_vendor_and_stays_with_them() {
    let (library, keeper, vendor) = taking(for_real());
    let second = connect(&library, keeper, details(vendor, "OUTRA", for_real()));
    assert_eq!(
        second,
        Err(EdiError::Refused(EdiRefusal::OrdersTaken(format!(
            "Pedidos {CODE}"
        ))))
    );
    let nothing = connect(
        &library,
        keeper,
        details(vendor, "OUTRA", OrdersBy::default()),
    );
    assert_eq!(nothing, Err(EdiError::Refused(EdiRefusal::NoKind)));

    saved(add(&library, library.buyer, order(1, 1)));
    turn(&library, true);
    make(&library, library.buyer, false).unwrap();
    let kept = library.store.connections().unwrap().remove(0);
    assert_eq!((kept.messages, kept.details.orders), (1, for_real()));
    let remove = EdiCommand::Remove {
        connection: kept.id,
        row_version: 1,
    };
    assert_eq!(
        library.store.change_edi(keeper, remove),
        Err(EdiError::Refused(EdiRefusal::HasMessages(1)))
    );

    // Switched off, it takes no more, and the order made is still there.
    let off = EdiCommand::Change {
        connection: kept.id,
        row_version: 1,
        details: ConnectionDetails {
            on: false,
            ..kept.details
        },
    };
    library.store.change_edi(keeper, off).unwrap();
    assert_eq!(
        why(make(&library, library.buyer, false)),
        EdiRefusal::NoOrdersConnection
    );
    let orders = library.store.basket_orders(library.basket).unwrap();
    assert_eq!((orders.by, orders.made.len()), (None, 1));
}

#[test]
fn an_order_with_what_a_vendor_cannot_tell_apart_is_refused_and_leaves_nothing() {
    let by_name = OrdersBy {
        go: OrdersGo::AsTest,
        number: OrderNumber::Name,
        ..OrdersBy::default()
    };
    let (library, _, vendor) = taking(by_name);
    saved(add(&library, library.buyer, order(1, 1)));
    let other = basket(&library.store, library.buyer, vendor, false);
    turn(&library, true);
    assert_eq!(
        why(make(&library, library.buyer, false)),
        EdiRefusal::NameTaken(other)
    );
    let db = library.connection();
    db.execute("UPDATE baskets SET name = 'Outra' WHERE id = ?1", [other.0])
        .unwrap();
    db.execute_batch(
        "CREATE TEMP TABLE kept AS SELECT * FROM edi_own_codes; DELETE FROM edi_own_codes;",
    )
    .unwrap();
    assert_eq!(
        why(make(&library, library.buyer, false)),
        EdiRefusal::NoOwnCode
    );
    let made: i64 = db
        .query_row("SELECT count(*) FROM edi_orders", [], |row| row.get(0))
        .unwrap();
    assert_eq!(made, 0);
    db.execute_batch("INSERT INTO edi_own_codes SELECT * FROM kept;")
        .unwrap();
    make(&library, library.buyer, false).unwrap();
    let orders = library.store.basket_orders(library.basket).unwrap();
    let made = orders.made.first().unwrap();
    assert!(made.test && made.number == "Livros 2027", "{made:?}");
}
