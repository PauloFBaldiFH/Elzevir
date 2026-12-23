// SPDX-License-Identifier: GPL-3.0-or-later
//! A text no Item has as its barcode, typed at the checkout: refused and nothing else while
//! the choice is off, and looked for in the catalog once the library chooses so
//! (docs/specs/circulation/desk-search.md; W2-10 PR 3).

use super::*;

const UNKNOWN: &str = "No item has this barcode.";
const FOUND: &str = "Items found in the catalog for";

/// The library of [`library`], with the choice saved as `on` and a third Item without a
/// barcode of another record, "Quincas Borba".
fn choosing(data: &Path, on: bool) -> i64 {
    let patron = library(data);
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    submit(
        &store,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
            choice: Choice(ChoiceKey::ItemBarcodeFallbackSearch),
            value: ChoiceValue::Boolean(on),
            row_version: 1,
            reason: None,
        }),
    );
    let WriteOutput::Catalog(CatalogOutput::Record { instance, .. }) = submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(NewRecord {
            work_title: "Quincas Borba".to_owned(),
            work_description: elzevir_domain::statement::Description::default(),
            hub: None,
            relations: Vec::new(),
            classification: None,
            classification_scheme: None,
            summary: None,
            audience: None,
            languages: Vec::new(),
            contributions: Vec::new(),
            subjects: Vec::new(),
            items: RecordItems::default(),
            source: None,
            instance: NewInstance {
                title: "Quincas Borba".to_owned(),
                ..NewInstance::default()
            },
        }))),
    ) else {
        panic!("no record");
    };
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(NewItem {
            instance,
            item: ItemData::new("B1", "P1"),
        }))),
    );
    store.shutdown().unwrap();
    patron
}

/// Waits until the staff's search finds the last record added.
fn indexed(address: SocketAddr) {
    let cookie = sign_in(address, "adm");
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let page = request(address, "GET", "/equipe/acervo?q=quincas", &cookie, "");
        if page.contains("Quincas Borba") {
            return;
        }
        assert!(Instant::now() < deadline, "{page}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn an_unknown_code_is_only_refused_while_the_library_did_not_choose_the_search() {
    let data = tempfile::tempdir().unwrap();
    let patron = choosing(data.path(), false);
    let (server, address) = start(data.path());
    indexed(address);
    let answer = desk(address, patron, "cir")("lend", "casmurro");
    assert!(answer.starts_with("HTTP/1.0 422 "), "{answer}");
    assert!(answer.contains(UNKNOWN), "{answer}");
    assert!(!answer.contains("desk-found"), "{answer}");
    assert!(answer.contains("Scan or type the item barcode to lend"));
    drop(server);
}

#[test]
fn words_typed_at_the_checkout_offer_the_items_of_the_catalog() {
    let data = tempfile::tempdir().unwrap();
    let patron = choosing(data.path(), true);
    let (server, address) = start(data.path());
    indexed(address);
    let at_desk = desk(address, patron, "cir");

    // The refusal stays, and below it the two Items, each with its button. The words do
    // not go back to the field, which takes the next scan.
    let answer = at_desk("lend", "casmurro");
    assert!(answer.starts_with("HTTP/1.0 422 "), "{answer}");
    assert!(answer.contains(UNKNOWN), "{answer}");
    assert!(answer.contains(&format!("{FOUND} “casmurro”")), "{answer}");
    for barcode in ["0001", "0002"] {
        assert!(
            answer.contains(&format!(
                "value=\"lend:{barcode}\" aria-label=\"Lend {barcode}, Dom Casmurro\""
            )),
            "{answer}"
        );
    }
    assert!(answer.contains("or type words of the title"), "{answer}");
    assert!(!answer.contains("/equipe/acervo?q=casmurro"), "{answer}");

    // The button lends its Item, whatever the field holds.
    let lent = at_desk("lend%3A0001", "something");
    assert!(lent.contains("Lent until"), "{lent}");
    assert!(!lent.contains("desk-found"), "{lent}");

    // An Item on loan is offered with its state, and the checkout decides about the other:
    // its refusal is the checkout's own, with no new search.
    let again = at_desk("lend", "casmurro");
    assert!(again.contains("<strong>On loan</strong>"), "{again}");
    let over = at_desk("lend%3A0002", "");
    assert!(over.contains("The loan limit is reached"), "{over}");
    assert!(over.contains("value=\"confirm:0002\""), "{over}");
    assert!(!over.contains("desk-found"), "{over}");

    // A record without a barcode to lend leads to the catalog; a text nothing has says so;
    // an empty field is only refused.
    let bare = at_desk("lend", "quincas");
    assert!(
        bare.contains("The catalog has “quincas”, but the records found have no item"),
        "{bare}"
    );
    assert!(bare.contains("href=\"/equipe/acervo?q=quincas\""), "{bare}");
    let nothing = at_desk("lend", "%3Cb%3Exyzzy");
    assert!(
        nothing.contains("Nothing in the catalog has “&#60;b&#62;xyzzy” either."),
        "{nothing}"
    );
    let empty = at_desk("lend", "%20");
    assert!(empty.contains(UNKNOWN), "{empty}");
    assert!(!empty.contains("desk-found"), "{empty}");
    drop(server);
}
