// SPDX-License-Identifier: GPL-3.0-or-later
//! The sheet form and inspection read one header thesaurus (B-09).
#![expect(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "test helpers fail loudly on malformed reports"
)]
use elzevir_app::import::inspection::{self, Reader};
use elzevir_app::import::{sheet::suggested_target, thesaurus};
use serde_json::Value;
use std::io::BufReader;

/// Inspection's suggestion for a single-column table with this header.
fn inspected(header: &str) -> Value {
    let data = format!("\"{header}\"\nsomething\n");
    let source = BufReader::new(data.as_bytes());
    let report = inspection::read(source, Reader::parse("columns-csv").unwrap()).unwrap();
    serde_json::to_value(report).unwrap()["columns"][0]["header_target"].clone()
}

/// Spellings a person might type for one alias.
fn variants(alias: &str) -> [String; 4] {
    let plain: String = thesaurus::normalize(alias);
    [
        alias.to_owned(),
        alias.to_uppercase(),
        plain.replace(' ', "_"),
        format!(" {} ", plain.replace(' ', "-")),
    ]
}

#[test]
fn both_paths_agree_on_every_alias_and_spelling() {
    let sheet_only_lacks = ["Instance.catalog.issn", "Instance.catalog.doi"];
    for entry in thesaurus::entries() {
        if let Some(field) = entry.target.strip_prefix(thesaurus::PATRON) {
            // A patron header suggests nothing for a catalog column.
            for label in variants(entry.alias) {
                assert_eq!(inspected(&label), Value::Null, "inspection of {label:?}");
                assert_eq!(suggested_target(&label), None, "sheet form for {label:?}");
                assert_eq!(thesaurus::patron_lookup(&label), Some(field), "{label:?}");
            }
            continue;
        }
        for label in variants(entry.alias) {
            assert_eq!(inspected(&label), entry.target, "inspection of {label:?}");
            let expected =
                (!sheet_only_lacks.contains(&entry.target)).then(|| entry.target.to_owned());
            assert_eq!(
                suggested_target(&label),
                expected,
                "sheet form for {label:?}"
            );
        }
    }
}

#[test]
fn exact_destinations_still_name_themselves_and_unknown_headers_name_nothing() {
    assert_eq!(
        suggested_target("Work.title").as_deref(),
        Some("Work.title")
    );
    assert_eq!(inspected("Instance.catalog.issn"), "Instance.catalog.issn");
    assert_eq!(inspected("Shelf mark"), Value::Null);
    assert_eq!(suggested_target("Shelf mark"), None);
    assert_eq!(suggested_target(&"t".repeat(129)), None);
}
