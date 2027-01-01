// SPDX-License-Identifier: GPL-3.0-or-later
#![no_main]

use elzevir_app::import::dump_tables::{DumpReader, TableChoice, extract, list};
use elzevir_app::import::isis::IsisFiles;
use libfuzzer_sys::fuzz_target;

// The input is a block of the `.xrf`, one of the `.fdt`, and then the `.mst`.
fuzz_target!(|data: &[u8]| {
    let Some((xrf, rest)) = data.split_at_checked(512) else {
        return;
    };
    let Some((fdt, mst)) = rest.split_at_checked(512) else {
        return;
    };
    let files = IsisFiles {
        name: "BASE",
        xrf,
        fdt: Some(fdt),
    };
    let Ok(listed) = list(mst, DumpReader::Isis, Some(&files)) else {
        return;
    };
    assert!(
        listed
            .tables
            .iter()
            .all(|table| table.columns.len() <= 1024)
    );
    for table in &listed.tables {
        let choice = TableChoice {
            table: table.name.clone(),
            leave_out: Vec::new(),
        };
        let mut output = Vec::new();
        let outputs = vec![&mut output];
        if let Ok(written) = extract(mst, (&listed, Some(&files)), &[choice], outputs, 1 << 24) {
            assert_eq!(written[0].rows, table.rows);
        }
    }
});
