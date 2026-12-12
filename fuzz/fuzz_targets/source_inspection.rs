// SPDX-License-Identifier: GPL-3.0-or-later
#![no_main]
use elzevir_app::import::independent::source_digest;
use elzevir_app::import::inspection::{Reader, read};
use elzevir_app::import::postgres::RecordColumn;
use elzevir_app::import::{movements, patron};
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
    for reader in [Reader::SqlValues, Reader::MarcXmlReport] {
        let _ = read(Cursor::new(data), reader);
    }
});
