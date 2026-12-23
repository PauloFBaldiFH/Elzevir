// SPDX-License-Identifier: GPL-3.0-or-later
//! Merging two records and undoing it through the server (docs/specs/catalog/record-merge.md,
//! section 9): the offer that goes with the merge, the "Undo…" of the History, the page, and
//! what it says when something stands in the way.

use std::path::Path;

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, ItemData, NewIdentifier, NewInstance, NewItem, NewRecord,
    RecordItems,
};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_domain::catalog::{IdentifierKind, InstanceId};
use elzevir_domain::statement::Description;

use super::bin_pages::{number, restore};
use super::undo_pages::offered;
use crate::{assert_status, library, open, request, sign_in, start, stock, submit};

/// Another record of the same book, with this Item.
pub(super) fn repeated(data: &Path, barcode: &str) -> InstanceId {
    numbered(data, barcode, &[])
}

/// Another record of the same book, with this Item and these ISBNs.
pub(super) fn numbered(data: &Path, barcode: &str, isbns: &[&str]) -> InstanceId {
    let store = open(data);
    let WriteOutput::Catalog(CatalogOutput::Record { instance, .. }) = submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(NewRecord {
            work_title: "Dom Casmurro".to_owned(),
            work_description: Description::default(),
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
                title: "Dom Casmurro".to_owned(),
                publisher: Some("Garnier".to_owned()),
                identifiers: isbns
                    .iter()
                    .map(|isbn| NewIdentifier {
                        kind: IdentifierKind::Isbn,
                        value: (*isbn).to_owned(),
                        qualifier: None,
                    })
                    .collect(),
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
            item: ItemData {
                barcode: Some(barcode.to_owned()),
                ..ItemData::new("B2", "P1")
            },
        }))),
    );
    store.shutdown().unwrap();
    instance
}

/// Who may merge records, and see what else the catalog shows.
pub(super) fn merger(data: &Path) {
    let store = open(data);
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "une".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: [
                Permission::StaffInterface,
                Permission::Cataloguing,
                Permission::MergeRecords,
            ]
            .into(),
        }),
    );
    store.shutdown().unwrap();
}

#[test]
fn a_merge_is_undone_from_its_page_once_nothing_stands_in_the_way() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    stock(data.path());
    let absorbed = repeated(data.path(), "0002").0;
    let third = repeated(data.path(), "0003").0;
    merger(data.path());
    let kept = number(
        data.path(),
        "SELECT instance_id FROM items WHERE barcode = '0001'",
    );
    let (server, address) = start(data.path());
    let une = sign_in(address, "une");
    let canvas = request(address, "GET", "/equipe/acervo", &une, "");
    let token = canvas
        .split_once("data-csrf=\"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0;
    let headers = format!("{une}Content-Type: application/json\r\nX-Elzevir-Csrf: {token}\r\n");
    let version = |id: i64| {
        let sql = format!("SELECT row_version FROM instances WHERE id = {id}");
        number(data.path(), &sql)
    };
    let body = format!(
        r#"{{"into":{kept},"from_version":{},"into_version":{},"emptied":"Work"}}"#,
        version(absorbed),
        version(kept)
    );
    let merge = format!("/equipe/acervo/instancia/{absorbed}/fundir");
    let merged = request(address, "POST", &merge, &headers, &body);
    assert_status(&merged, 200);
    let page = offered(&merged).expect("the merge is offered").to_owned();

    // The History of the one that stayed leads there, for whoever may merge.
    let history = format!("/equipe/acervo/instancia/{kept}/historico");
    let link = format!("href=\"{page}\"");
    let lines = request(address, "GET", &history, &une, "");
    assert!(lines.contains(&link), "{lines}");
    let cat = sign_in(address, "cat");
    let lines = request(address, "GET", &history, &cat, "");
    assert!(!lines.contains(&link), "{lines}");
    let html = format!("{cat}Accept: text/html\r\n");
    let refused = request(address, "GET", &page, &html, "");
    assert_status(&refused, 403);

    let shown = request(address, "GET", &page, &une, "");
    assert_status(&shown, 200);
    let comes_back = format!("Instance {absorbed} · Dom Casmurro comes back to the catalog");
    for said in [comes_back.as_str(), "<li>1 Item</li>", "Undo</button>"] {
        assert!(shown.contains(said), "{said}: {shown}");
    }

    // Its Item is with a third record now: the answer names it, and nothing goes back.
    let place = |record: i64| {
        rusqlite::Connection::open(data.path().join("elzevir.db"))
            .unwrap()
            .execute(
                "UPDATE items SET instance_id = ?1 WHERE barcode = '0002'",
                [record],
            )
            .unwrap();
    };
    place(third);
    let late = restore(address, &une, &page, "");
    assert_status(&late, 409);
    for said in [
        "The merge was not undone.",
        "Item 0002 is in another record now. Move it back first.",
    ] {
        assert!(late.contains(said), "{said}: {late}");
    }
    place(kept);
    let undone = restore(address, &une, &page, "");
    assert_status(&undone, 200);
    for said in ["Merge undone. Instance ", "Back with it: 1 Item."] {
        assert!(undone.contains(said), "{said}: {undone}");
    }

    // Once only: the page has nothing to undo, and the History offers nothing.
    let twice = request(address, "GET", &page, &une, "");
    assert!(twice.contains("There is nothing to undo here"), "{twice}");
    let lines = request(address, "GET", &history, &une, "");
    assert!(!lines.contains(&link), "{lines}");
    drop(server);
    let sql = format!("SELECT count(*) FROM items WHERE instance_id = {absorbed}");
    assert_eq!(number(data.path(), &sql), 1);
}
