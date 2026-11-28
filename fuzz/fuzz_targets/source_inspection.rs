// SPDX-License-Identifier: GPL-3.0-or-later
#![no_main]
use elzevir_app::import::inspection::{Reader, read};
use libfuzzer_sys::fuzz_target;
use std::io::Cursor;

fuzz_target!(|data: &[u8]| {
    for reader in [Reader::SqlValues, Reader::MarcXmlReport] {
        let _ = read(Cursor::new(data), reader);
    }
});
