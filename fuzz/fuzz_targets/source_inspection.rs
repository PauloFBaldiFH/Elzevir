// SPDX-License-Identifier: GPL-3.0-or-later
#![no_main]
use elzevir_app::import::dump_tables::{DumpReader, TableChoice, extract, list};
use elzevir_app::import::independent::{CatalogMember, source_digest};
use elzevir_app::import::inspection::{Reader, read};
use elzevir_app::import::postgres::{RecordColumn, inventory};
use elzevir_app::import::{joint_catalog::Binding, movements, patron};
use libfuzzer_sys::fuzz_target;
use std::io::{BufReader, Cursor, Read};

fuzz_target!(|data: &[u8]| {
    if let Ok(binding) = RecordColumn::parse(br#"{"table":"records","column":"payload"}"#) {
        let raw = b"COPY records (payload) FROM stdin;\n"
            .as_slice()
            .chain(data)
            .chain(b"\n\\.\n".as_slice());
        let _ = binding.read(BufReader::new(raw), 1024);
    }
    // A valid archive header, stored and compressed, before the fuzzed contents.
    for compression in [0, 1] {
        let header = [b'P', b'G', b'D', b'M', b'P', 1, 16, 0, 4, 8, 1, compression];
        let _ = inventory(BufReader::new(header.as_slice().chain(data)));
    }
    // The signature of a Biblioteca Fácil backup before the fuzzed contents.
    let backup = [
        b"\x8a\xbe\x8e\x59\x23\x64\xcb\x40\x3d\x71\xd2\xe3\xbc\x64\xd0\x01".as_slice(),
        data,
    ]
    .concat();
    let _ = list(backup.as_slice(), DumpReader::of(&backup));
    let sql = [
        b"INSERT INTO rows_ (k, card, name, omitted) VALUES (".as_slice(),
        data,
        b");",
    ]
    .concat();
    let recipe = r#"{"version":1,"agency":"fuzz","source_sha256":"HASH","branch":1,"category":1,
        "enrolled":"2026-01-01","mariadb":{"table":"rows_","columns":["name","card","omitted","k"]},
        "columns":["surname","cardnumber","omit","external_id"]}"#
        .replace("HASH", &source_digest(&sql));
    let plan = patron::Plan::parse(recipe.as_bytes()).expect("valid fixed mapping");
    let _ = patron::prepare(sql.as_slice(), &plan);
    let digest = source_digest(data);
    let mapping =
        br#"{"copy":{"page_size":1,"descriptions":{"table":"editions","key":"eid","xml":"payload"},
        "items":{"table":"copies","key":"cid","parent":"edition","barcode":"label",
        "home":"owner","holding":"location","policy":"kind"}}}"#;
    let catalog = CatalogMember::select(Some(digest.clone()), Some(mapping))
        .expect("valid fixed catalog mapping")
        .expect("selected catalog");
    if let Binding::Relational(tables) = catalog.binding() {
        let _ = tables.read_page(|| Ok(data), 0);
    }
    for reader in ["copy", "mariadb"] {
        let recipe = r#"{"version":1,"source_sha256":"HASH","loan_agency":"desk","patron_agency":"readers",
            "item_system":"copies","branch":1,"return_branch":1,"open_status":"lent","returned_status":"back",
            "READER":{"table":"loans_archive","columns":["event","reader","copy","state","checkout",
                "due","checkin","renewals","renewed","on_site","private_note"]},
            "columns":["loan","patron","item","status","issued","due","returned","renewals","renewed","on_site","omit"]}"#
            .replace("HASH", &digest)
            .replace("READER", reader);
        let plan = movements::Plan::parse(recipe.as_bytes()).expect("valid fixed movement plan");
        let _ = movements::prepare(data, plan);
    }
    if let Ok(listed) = list(data, DumpReader::of(data)) {
        let choices: Vec<_> = listed
            .tables
            .iter()
            .take(4)
            .map(|table| TableChoice {
                table: table.name.clone(),
                leave_out: Vec::new(),
            })
            .collect();
        let outputs = choices.iter().map(|_| std::io::sink()).collect();
        let _ = extract(data, &listed, &choices, outputs, 1 << 20);
    }
    for reader in [Reader::SqlValues, Reader::MarcXmlReport] {
        let _ = read(Cursor::new(data), reader);
    }
});
