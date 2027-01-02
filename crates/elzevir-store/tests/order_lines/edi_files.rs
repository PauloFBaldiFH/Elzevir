// SPDX-License-Identifier: GPL-3.0-or-later
//! Files that come and go by themselves, and messages applied with nobody at the page,
//! through the real store (docs/specs/acquisitions/edifact.md, items 78 to 90). Every code is
//! invented.

use elzevir_app::edi::{
    Alone, ConnectionDetails, Edi, EdiCommand, EdiConnection, EdiError, EdiKind, EdiOrderId,
    EdiRefusal, Fault, FaultKind, Goes, ToApply,
};

use super::edi_orders::{for_real, make, turn};
use super::edi_quotes::{file, lines, receive, refused, terms, trading};
use super::*;

fn connection(library: &Library) -> EdiConnection {
    library.store.connections().unwrap().remove(0)
}

/// Changes what the only connection does by itself, as `actor`.
fn set(library: &Library, actor: StaffId, alone: Alone) -> Result<EdiConnection, EdiError> {
    let kept = connection(library);
    let change = EdiCommand::Change {
        connection: kept.id,
        row_version: kept.row_version,
        details: ConnectionDetails {
            alone,
            ..kept.details
        },
    };
    library.store.change_edi(actor, change)?;
    Ok(connection(library))
}

fn folder(name: &str) -> Alone {
    Alone {
        folder: Some(name.to_owned()),
        ..Alone::default()
    }
}

/// The account that keeps the connections, and the library.
fn keeping(kind: EdiKind) -> (Library, StaffId, StaffId) {
    let (library, clerk) = trading(kind, for_real());
    let keeper = account(
        &library.store,
        "arquivos",
        &[
            Permission::EdiConnections,
            Permission::EdiMessages,
            Permission::Orders,
        ],
    );
    (library, keeper, clerk)
}

/// The orders that wait to go, by connection.
fn waiting(library: &Library) -> Vec<i64> {
    let all = library.store.exchanges().unwrap();
    (all.iter())
        .flat_map(|one| &one.orders)
        .map(|order| order.order.0)
        .collect()
}

#[test]
fn an_order_waits_for_the_folder_and_only_the_last_one_goes() {
    let (library, keeper, _) = keeping(EdiKind::Quote);
    let buyer = library.buyer;
    saved(add(&library, buyer, order(1, 1)));
    turn(&library, true);
    let by_hand = make(&library, buyer, false).unwrap().0;
    set(&library, keeper, folder("livraria-1")).unwrap();
    assert!(waiting(&library).is_empty(), "it was made by hand");

    let (first, _) = make(&library, buyer, true).unwrap();
    assert_eq!(first, by_hand, "nothing changed");
    turn(&library, false);
    saved(add(&library, buyer, order(1, 2)));
    turn(&library, true);
    let second = make(&library, buyer, true).unwrap().0;
    assert_eq!(waiting(&library), [second]);
    turn(&library, false);
    saved(add(&library, buyer, order(1, 3)));
    turn(&library, true);
    let third = make(&library, buyer, true).unwrap().0;
    assert_eq!(
        waiting(&library),
        [third],
        "the one before is not true any more"
    );

    let id = connection(&library).id;
    let went = EdiCommand::Exchanged {
        connection: id,
        sent: vec![EdiOrderId(third)],
        faults: vec![Fault {
            file: "a.CEQ".to_owned(),
            kind: FaultKind::Unreadable,
        }],
    };
    assert_eq!(
        library.store.change_edi(keeper, went.clone()),
        Err(EdiError::Denied),
        "only the server says it"
    );
    library.store.change_edi_by_itself(went).unwrap();
    assert!(waiting(&library).is_empty());
    assert_eq!(connection(&library).faults.len(), 1);
    let made = library.store.basket_orders(library.basket).unwrap().made;
    let goes: Vec<bool> = (made.iter())
        .map(|order| matches!(order.goes, Goes::Went(_)))
        .collect();
    assert_eq!(goes, [true, false, false]);
    assert_eq!(made[1].goes, Goes::ByHand, "it never goes");

    let nothing = EdiCommand::Exchanged {
        connection: id,
        sent: Vec::new(),
        faults: Vec::new(),
    };
    library.store.change_edi_by_itself(nothing).unwrap();
    assert!(connection(&library).faults.is_empty());
}

#[test]
fn a_folder_is_of_one_connection_and_the_module_stops_it() {
    let (library, keeper, _) = keeping(EdiKind::Quote);
    let first = set(&library, keeper, folder("Livraria")).unwrap();
    let other = ConnectionDetails {
        code: "7890000000048".to_owned(),
        alone: folder("livraria"),
        orders: elzevir_app::edi::OrdersBy::default(),
        ..first.details.clone()
    };
    assert_eq!(
        library
            .store
            .change_edi(keeper, EdiCommand::Connect(other.clone())),
        refused(EdiRefusal::FolderTaken(first.details.description))
    );
    assert_eq!(
        set(&library, keeper, folder("../etc")).unwrap_err(),
        EdiError::Refused(EdiRefusal::BadFolder)
    );
    assert_eq!(library.store.exchanges().unwrap().len(), 1);
    library
        .store
        .module_switches()
        .set(elzevir_app::modules::Module::Edi, false);
    assert!(library.store.exchanges().unwrap().is_empty());
    assert!(library.store.to_apply().unwrap().is_empty());
}

/// A line of a quote where everything is said.
const CLEAR: &str = "LIN+1++9780000000026:EN'QTY+1:1'\
    GIR+001+LIV:LFN+NTE:LLO+Livro:LST'PRI+AAE:20.5'";

#[test]
fn what_is_applied_by_itself_is_in_the_name_of_who_chose_it() {
    let (library, keeper, clerk) = keeping(EdiKind::Quote);
    let quote = |number: &str, test| file(("QUOTES", "31C"), (number, test), CLEAR);
    let message = receive(&library, clerk, quote("Q1", false));
    assert!(library.store.to_apply().unwrap().is_empty());
    let alone = Alone {
        applies: vec![EdiKind::Quote, EdiKind::Invoice],
        orders: true,
        ..Alone::default()
    };
    let kept = set(&library, keeper, alone.clone()).unwrap();
    assert_eq!(kept.in_name_of.as_deref(), Some("arquivos"));
    assert_eq!(
        kept.details.alone.applies,
        [EdiKind::Quote],
        "no invoice comes from it"
    );
    receive(&library, clerk, quote("Q2", true));
    let one = ToApply {
        message,
        row_version: 1,
        kind: EdiKind::Quote,
        connection: kept.id,
        in_name_of: keeper,
        orders: true,
    };
    assert_eq!(library.store.to_apply().unwrap(), [one], "a test is not");

    let seen = (library.store)
        .quote(message, keeper, &lines(&[]), &terms(ItemsMade::Ordering))
        .unwrap()
        .unwrap();
    assert!(seen.is_clear(), "{seen:?}");
    let command = EdiCommand::MakeBasket {
        message,
        row_version: 1,
        picked: lines(&[0]),
        terms: terms(ItemsMade::Ordering),
    }
    .alone();
    let db = library.connection();
    let permission = "staff_permissions WHERE permission = 'orders' AND staff_id";
    db.execute(&format!("DELETE FROM {permission} = ?1"), [keeper.0])
        .unwrap();
    assert_eq!(
        library.store.change_edi(keeper, command.clone()),
        Err(EdiError::Denied)
    );
    db.execute(
        "INSERT INTO staff_permissions (staff_id, permission) VALUES (?1, 'orders')",
        [keeper.0],
    )
    .unwrap();
    library.store.change_edi(keeper, command).unwrap();
    assert!(library.store.to_apply().unwrap().is_empty());
    let creator: i64 = db
        .query_row(
            "SELECT creator_id FROM baskets ORDER BY id DESC",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(creator, keeper.0);

    // Who saves it after takes the place, and nobody has it once nothing is applied.
    let second = account(&library.store, "outra", &[Permission::EdiConnections]);
    let kept = set(&library, second, alone).unwrap();
    assert_eq!(kept.in_name_of.as_deref(), Some("outra"));
    let kept = set(&library, second, Alone::default()).unwrap();
    assert_eq!(kept.in_name_of, None);
}
