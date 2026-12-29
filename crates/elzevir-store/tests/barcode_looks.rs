// SPDX-License-Identifier: GPL-3.0-or-later
//! Every look for an Item by a barcode somebody scanned or typed reads it through the
//! library's filter (docs/specs/circulation/checkout.md, item 12a): a new query by barcode
//! either passes there or is listed here, with where its barcode comes from.
#![expect(
    clippy::unwrap_used,
    reason = "integration helpers fail the test on error"
)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// The files that look an Item up by a barcode that nobody has just scanned.
const SAVED: [(&str, &str); 11] = [
    ("automatic_barcodes.rs", "a barcode the format gives"),
    (
        "interlibrary/arrivals.rs",
        "interlibrary loan, not finished",
    ),
    ("interlibrary/koha.rs", "the switch from Koha"),
    ("koha_circulation.rs", "the switch from Koha"),
    ("matching.rs", "imported records keep their barcodes"),
    ("native_items.rs", "a file Elzevir itself exported"),
    ("preview.rs", "imported records keep their barcodes"),
    ("recipe_items.rs", "imported records keep their barcodes"),
    ("record_bin/restore.rs", "what the bin kept"),
    ("record_bin/undo.rs", "what the History kept"),
    ("undo_checkout.rs", "the barcode the checkout answered"),
];

fn sources(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, found);
        } else if path.extension().is_some_and(|kind| kind == "rs") {
            found.push(path);
        }
    }
}

/// Whether the file selects an Item by its barcode, which an `UPDATE` that sets one does not.
fn looks(text: &str) -> bool {
    text.split("WHERE")
        .skip(1)
        .any(|rest| rest.split('"').next().unwrap().contains("barcode = ?"))
}

#[test]
fn every_look_by_a_scanned_barcode_passes_the_filter() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    sources(&root, &mut files);
    let mut listed: BTreeSet<&str> = SAVED.iter().map(|(file, _)| *file).collect();
    let mut astray = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        let name = file.strip_prefix(&root).unwrap().to_str().unwrap();
        let name = name.replace('\\', "/");
        if looks(&text) && !listed.remove(name.as_str()) && !text.contains("scanned_barcode") {
            astray.push(name);
        }
    }
    assert!(astray.is_empty(), "read through the filter: {astray:?}");
    assert!(listed.is_empty(), "no longer looks by barcode: {listed:?}");
}
