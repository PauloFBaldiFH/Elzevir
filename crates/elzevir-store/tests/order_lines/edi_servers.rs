// SPDX-License-Identifier: GPL-3.0-or-later
//! The server of a vendor and the orders of a group of baskets, through the real store
//! (docs/specs/acquisitions/edifact.md, items 91 to 99). Every address is invented.

use elzevir_app::edi::{
    Alone, ConnectionDetails, Edi, EdiCommand, EdiError, EdiKind, EdiOutput, EdiRefusal, EdiServer,
    SecretKind, ServerDetails, ServerKind, Way,
};

use super::edi_orders::{for_real, make, turn};
use super::edi_quotes::{refused, trading};
use super::*;

/// The library, and the account that keeps its only connection.
fn keeping() -> (Library, StaffId) {
    let (library, _) = trading(EdiKind::Quote, for_real());
    let keeper = account(
        &library.store,
        "servidores",
        &[Permission::EdiConnections, Permission::Orders],
    );
    (library, keeper)
}

fn details() -> ServerDetails {
    ServerDetails {
        host: "sftp.livraria.example".to_owned(),
        user: "biblioteca".to_owned(),
        takes_from: "/entrada".to_owned(),
        ..ServerDetails::default()
    }
}

fn set(
    library: &Library,
    keeper: StaffId,
    details: ServerDetails,
    secret: Option<&str>,
) -> Result<EdiServer, EdiError> {
    let kept = library.store.connections()?.remove(0);
    let command = EdiCommand::SetServer {
        connection: kept.id,
        row_version: kept.row_version,
        details,
        secret: secret.map(str::to_owned),
    };
    library.store.change_edi(keeper, command)?;
    Ok(library.store.edi_server(kept.id)?.unwrap())
}

#[test]
fn a_secret_and_a_key_stay_while_they_are_of_the_same_server() {
    let (library, keeper) = keeping();
    let first = set(&library, keeper, details(), Some("a1")).unwrap();
    assert_eq!(
        (first.details.port, first.secret.as_deref()),
        (22, Some("a1"))
    );
    assert_eq!(first.host_key, None);
    let confirm = |row_version| EdiCommand::ConfirmKey {
        connection: first.connection,
        row_version,
        key: "SHA256:inventada".to_owned(),
    };
    let stale = library.store.change_edi(keeper, confirm(0));
    assert_eq!(stale, refused(EdiRefusal::Stale));
    library
        .store
        .change_edi(keeper, confirm(first.row_version))
        .unwrap();

    let other_directory = ServerDetails {
        puts_in: "/saida".to_owned(),
        ..details()
    };
    let kept = set(&library, keeper, other_directory, None).unwrap();
    assert_eq!(kept.secret.as_deref(), Some("a1"));
    assert_eq!(kept.host_key.as_deref(), Some("SHA256:inventada"));
    assert_eq!(library.store.edi_secret_files().unwrap(), ["a1"]);

    let other_user = ServerDetails {
        user: "outra".to_owned(),
        ..details()
    };
    let kept = set(&library, keeper, other_user, None).unwrap();
    assert_eq!(kept.secret, None, "it was typed for another user");
    assert!(kept.host_key.is_some(), "the server is the same");
    let elsewhere = ServerDetails {
        host: "outro.example".to_owned(),
        ..details()
    };
    let kept = set(&library, keeper, elsewhere, Some("b2")).unwrap();
    assert_eq!(kept.secret.as_deref(), Some("b2"));
    assert_eq!(kept.host_key, None, "nobody saw the key of this one");
}

#[test]
fn files_go_by_a_folder_or_by_a_server() {
    let (library, keeper) = keeping();
    set(&library, keeper, details(), Some("a1")).unwrap();
    let kept = library.store.connections().unwrap().remove(0);
    assert!(kept.by_server);
    let by_folder = |kept: elzevir_app::edi::EdiConnection| EdiCommand::Change {
        connection: kept.id,
        row_version: kept.row_version,
        details: ConnectionDetails {
            alone: Alone {
                folder: Some("livraria".to_owned()),
                ..Alone::default()
            },
            ..kept.details
        },
    };
    let both = library.store.change_edi(keeper, by_folder(kept.clone()));
    assert_eq!(both, refused(EdiRefusal::FolderAndServer));

    // An order of it waits for the server.
    saved(add(&library, library.buyer, order(1, 1)));
    turn(&library, true);
    let (order, _) = make(&library, library.buyer, false).unwrap();
    let exchange = library.store.exchanges().unwrap().remove(0);
    assert_eq!(exchange.way, Way::Server);
    assert_eq!(exchange.orders[0].order.0, order);

    let remove = EdiCommand::RemoveServer {
        connection: kept.id,
        row_version: kept.row_version,
    };
    library.store.change_edi(keeper, remove.clone()).unwrap();
    assert_eq!(library.store.edi_server(kept.id).unwrap(), None);
    assert!(library.store.exchanges().unwrap().is_empty());
    let kept = library.store.connections().unwrap().remove(0);
    library.store.change_edi(keeper, by_folder(kept)).unwrap();
    let with_folder = set(&library, keeper, details(), None);
    assert_eq!(with_folder, Err(EdiRefusal::FolderAndServer.into()));
}

#[test]
fn what_is_not_a_server_is_not_kept() {
    let (library, keeper) = keeping();
    let wrong = ServerDetails {
        kind: ServerKind::FtpPassive,
        by: SecretKind::Key,
        ..details()
    };
    let refusal = set(&library, keeper, wrong, None);
    assert_eq!(refusal, Err(EdiRefusal::KeyWithoutSftp.into()));
    assert_eq!(
        set(&library, library.buyer, details(), None),
        Err(EdiError::Denied)
    );
}

/// Closes `basket` into the group.
fn close_into(library: &Library, basket: BasketId, group: i64) {
    let row_version = library.store.basket(basket).unwrap().unwrap().row_version;
    let close = BasketCommand::Close {
        id: basket,
        row_version,
        today: TODAY,
        group: false,
    };
    library.store.change_baskets(library.buyer, close).unwrap();
    library
        .connection()
        .execute(
            "INSERT INTO basket_group_baskets (basket_id, group_id) VALUES (?1, ?2)",
            [basket.0, group],
        )
        .unwrap();
}

#[test]
fn the_orders_of_a_group_are_made_all_or_none() {
    let (library, _) = keeping();
    let buyer = library.buyer;
    let vendor = library.store.connections().unwrap().remove(0);
    let vendor = vendor.details.vendor;
    let second = basket(&library.store, buyer, vendor, false);
    let empty = basket(&library.store, buyer, vendor, false);
    saved(add(&library, buyer, order(1, 1)));
    saved(add_to(&library, second, buyer, order(1, 2)));
    saved(add_to(&library, empty, buyer, order(1, 1)));
    let group = 1;
    let of_the_vendor = "INSERT INTO basket_groups (id, vendor_id, name, closed)
                         VALUES (?1, ?2, 'Fevereiro', 1)";
    library
        .connection()
        .execute(of_the_vendor, [group, vendor.0])
        .unwrap();
    for one in [library.basket, second, empty] {
        close_into(&library, one, group);
    }
    let gone = "DELETE FROM order_lines WHERE basket_id = ?1";
    library.connection().execute(gone, [empty.0]).unwrap();
    let all = || {
        let command = EdiCommand::OrderGroup {
            group: elzevir_app::basket_groups::GroupId(group),
            another: false,
        };
        library.store.change_edi(buyer, command)
    };
    let nothing = Box::new(EdiRefusal::NothingOrdered);
    assert_eq!(all(), refused(EdiRefusal::OfBasket(empty, nothing)));
    let made = |basket| library.store.basket_orders(basket).unwrap().made.len();
    assert_eq!((made(library.basket), made(second)), (0, 0), "none of them");

    let out = "DELETE FROM basket_group_baskets WHERE basket_id = ?1";
    library.connection().execute(out, [empty.0]).unwrap();
    for again in [false, true] {
        let Ok(EdiOutput::GroupOrdered(orders)) = all() else {
            panic!("the orders are made");
        };
        let orders: Vec<_> = orders.iter().map(|one| (one.basket, one.again)).collect();
        assert_eq!(orders, [(library.basket, again), (second, again)]);
        assert_eq!((made(library.basket), made(second)), (1, 1));
    }
    let open = "UPDATE basket_groups SET closed = 0";
    library.connection().execute(open, []).unwrap();
    assert_eq!(all(), refused(EdiRefusal::GroupOpen));
}
