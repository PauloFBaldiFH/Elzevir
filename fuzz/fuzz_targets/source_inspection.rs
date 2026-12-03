// SPDX-License-Identifier: GPL-3.0-or-later
#![no_main]
use elzevir_app::import::inspection::{Reader, read};
use elzevir_app::import::postgres::RecordColumn;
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
    for reader in [Reader::SqlValues, Reader::MarcXmlReport] {
        let _ = read(Cursor::new(data), reader);
    }
});
