// SPDX-License-Identifier: GPL-3.0-or-later
//! Losing an Item that has no replacement price, at the desk
//! (docs/specs/circulation/lost-items.md, item 4b).

use elzevir_app::catalog::{CatalogCommand, ItemData, NewItem};
use elzevir_domain::catalog::{InstanceId, Money};

use crate::*;

const STATUS: &str = "/equipe/circulacao/exemplar";

/// N-1 of the operation audit: the desk was told "Saved." and nobody was charged.
#[test]
fn the_desk_confirms_what_a_lost_item_is_worth_or_reads_why_nothing_was_charged() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    let store = open(data.path());
    let instance = store
        .readers()
        .read(|c| c.query_row("SELECT max(id) FROM instances", [], |row| row.get(0)))
        .unwrap();
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(NewItem {
            instance: InstanceId(instance),
            item: ItemData {
                barcode: Some("0002".to_owned()),
                price: Some(Money(4550)),
                ..ItemData::new("B2", "P1")
            },
        }))),
    );
    store.shutdown().unwrap();
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let record = format!("/equipe/leitores/{ana}");
    let page = request(address, "GET", &record, &cir, "");
    let (token, desk) = (csrf(&page).to_owned(), selected_desk(&page).to_owned());
    let form = format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n");
    let look = |barcode: &str| {
        let path = format!("{STATUS}?codigo={barcode}");
        request(address, "GET", &path, &cir, "")
    };
    let lose = |barcode: &str, price: &str| {
        let body = format!("csrf={token}&codigo={barcode}&kind=lost&from=0&to=1&price={price}");
        request(address, "POST", STATUS, &form, &body)
    };
    // On the shelf there is nobody to charge, so nothing is asked.
    assert!(!look("0002").contains(r#"name="price""#));
    for barcode in ["0001", "0002"] {
        request(
            address,
            "POST",
            &format!("{record}/circulacao"),
            &form,
            &format!("csrf={token}&op=lend&barcode={barcode}&desk={desk}"),
        );
    }
    // What it cost is suggested, and an amount that is none changes nothing.
    let asked = look("0002");
    assert!(
        asked.contains(r#"value="45.50""#) || asked.contains(r#"value="45,50""#),
        "{asked}"
    );
    assert!(asked.contains("The amount suggested is what it cost"));
    let wrong = lose("0002", "abc");
    assert_status(&wrong, 422);
    assert!(
        wrong.contains("Type the amount to charge") && wrong.contains("On loan, due"),
        "{wrong}"
    );
    let charged = lose("0002", "50%2C00");
    assert_status(&charged, 200);
    assert!(
        charged.contains("The patron was charged") && charged.contains("50.00"),
        "{charged}"
    );
    assert!(!charged.contains("was not charged"));
    // Nothing known and nothing typed: the reason, and where to charge it.
    assert!(look("0001").contains("Type what the patron owes for it"));
    let free = lose("0001", "");
    assert_status(&free, 200);
    assert!(
        free.contains("The replacement was not charged") && free.contains("add a manual charge"),
        "{free}"
    );
    drop(server);
}
