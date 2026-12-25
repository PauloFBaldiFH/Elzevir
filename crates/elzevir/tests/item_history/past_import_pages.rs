// SPDX-License-Identifier: GPL-3.0-or-later
//! The imports already made, through the server
//! (docs/specs/catalog/undoing-an-import.md, items 28 to 35): the list, what one did, what
//! undoing would do with nothing written, and the record a patron waits for, which stays with its reason.

use std::path::Path;

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::import::register::{ImportSource, ImportWay};
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_domain::catalog::BatchId;
use elzevir_marc::{Field, Limits, MarcReader, Record};

use super::bin_pages::number;
use crate::{assert_status, library, open, request, sign_in, start, submit};

const EXPORT: &[u8] = include_bytes!("../../../elzevir-app/tests/data/koha-staff-bibs-1-200.mrc");
const LIST: &str = "/equipe/acervo/importacoes";

/// The first `count` records of the export, under a number.
fn imported(data: &Path, count: usize) -> BatchId {
    let mut file = Vec::new();
    let mut reader = MarcReader::new(EXPORT, Limits::default());
    for _ in 0..count {
        let mut record = Record::from_ref(&reader.next_record().unwrap().unwrap());
        // Without Items: the library of these tests has other branches.
        record
            .fields
            .retain(|field| !matches!(field, Field::Data { tag, .. } if tag.as_bytes() == b"952"));
        record.write_iso2709(&mut file).unwrap();
    }
    let store = open(data);
    let at = jiff::Timestamp::UNIX_EPOCH;
    let source = ImportSource::new(ImportWay::File, Some("acervo.mrc"), None);
    let numbered = store.open_import(None, source, at).unwrap();
    let report = import_marc21(file.as_slice(), &numbered, &ImportOptions::default()).unwrap();
    assert_eq!(report.imported, count as u64, "{report:?}");
    numbered.close(report.read, at).unwrap().unwrap()
}

fn between<'a>(text: &'a str, start: &str, end: &str) -> &'a str {
    let after = text.split_once(start).unwrap().1;
    after.split_once(end).unwrap().0
}

fn says(page: &str, texts: &[&str]) {
    for said in texts {
        assert!(page.contains(said), "{said}: {page}");
    }
}

/// A patron waits for the last record of the import.
fn hold_one(data: &Path) {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.execute_batch(
        "INSERT INTO holds (patron_id, instance_id, pickup_id, priority, placed_on, created_at)
         SELECT min(p.id), (SELECT max(id) FROM instances), min(p.branch_id), 1,
                '2026-12-01', '2026-12-01' FROM patrons p;",
    )
    .unwrap();
}

#[test]
fn an_import_is_undone_from_its_page_and_what_stays_says_why() {
    let data = tempfile::tempdir().unwrap();
    let data = data.path();
    library(data);
    let instances = |data: &Path| number(data, "SELECT count(*) FROM instances");
    let before = instances(data);
    let BatchId(batch) = imported(data, 6);
    hold_one(data);
    // Who catalogs and may not delete records.
    submit(
        &open(data),
        WriteCommand::Staff(StaffCommand::Create {
            login: "ajudante".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: [Permission::StaffInterface, Permission::Cataloguing].into(),
        }),
    );
    let (server, address) = start(data);
    let cat = sign_in(address, "cat");
    let get = |path: &str| request(address, "GET", path, &cat, "");

    let page = format!("{LIST}/{batch}");
    let undoing = format!("{page}/desfazer");
    says(
        &get(LIST),
        &[
            "1 import",
            "File: acervo.mrc",
            "by a command on the server",
            "6 records entered or changed",
            &format!("href=\"{page}\""),
        ],
    );
    says(
        &get(&page),
        &[
            &format!("Import {batch}"),
            "6 records created",
            "6 records in the file",
            &format!("href=\"{undoing}\""),
        ],
    );

    // The preview says what goes and what stays, and writes nothing.
    let asked = get(&undoing);
    says(
        &asked,
        &[
            "5 records go to the bin",
            "Undo 5 records",
            "Patrons wait for it: 1",
            "Records that will stay as they are",
        ],
    );
    assert_eq!(instances(data), before + 6);

    let token = between(&asked, "name=\"csrf\" value=\"", "\"").to_owned();
    let post = |token: &str| {
        let headers = format!("{cat}Content-Type: application/x-www-form-urlencoded\r\n");
        request(
            address,
            "POST",
            &undoing,
            &headers,
            &format!("csrf={token}"),
        )
    };
    assert_status(&post("outro"), 403);
    assert_eq!(instances(data), before + 6);
    let done = post(&token);
    assert_status(&done, 303);
    says(&done, &[&page]);
    assert_eq!(instances(data), before + 1);
    let after = get(&page);
    says(
        &after,
        &[
            "Undone by cat",
            "5 records were undone",
            "Records that stayed",
            "Patrons wait for it: 1",
        ],
    );
    assert!(!after.contains(&undoing), "{after}");
    // Nothing is left to ask: both addresses lead to the page.
    assert_status(&get(&undoing), 303);
    assert_status(&post(&token), 303);
    says(&get(LIST), &["Undone; 6 records had entered or changed"]);
    assert_status(&get(&format!("{LIST}/99999")), 404);
    assert_status(&get(&format!("{LIST}/99999/desfazer")), 404);

    // Who may not delete records sees the page without the button, and the refusal explained.
    let helper = sign_in(address, "ajudante");
    let seen = request(address, "GET", &page, &helper, "");
    assert_status(&seen, 200);
    assert_status(&request(address, "GET", &undoing, &helper, ""), 403);
    drop(server);
}
