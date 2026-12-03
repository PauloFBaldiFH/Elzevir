// SPDX-License-Identifier: GPL-3.0-or-later
//! Exact XML evidence from a mixed text COPY dump.
use elzevir_app::import::{authority, postgres::RecordColumn};
use serde_json::json;

#[test]
fn copy_projection_retains_only_selected_originals_and_checks_the_tail() {
    let xml = br#"<record xmlns="http://www.loc.gov/MARC21/slim"><leader>00000nz  a2200000n  4500</leader><controlfield tag="001">01</controlfield><controlfield tag="003">agency</controlfield><datafield tag="100" ind1="1" ind2=" "><subfield code="a">Name</subfield></datafield></record>"#;
    let prefix =
        b"COPY extra (id) FROM stdin;\nprivate-value\n\\.\nCOPY refs (id,payload) FROM stdin;\n1\t";
    let dump = [prefix.as_slice(), xml, b"\n\\.\n"].concat();
    let binding = RecordColumn::parse(br#"{"table":"refs","column":"payload"}"#).unwrap();
    assert_eq!(
        binding.read(dump.as_slice(), 1).unwrap(),
        vec![xml.to_vec()]
    );
    for bad in [b"\\N".as_slice(), b"", br"bad\q"] {
        let input = [prefix.as_slice(), bad, b"\n\\.\n"].concat();
        assert!(binding.read(input.as_slice(), 1).is_err());
    }
    assert!(
        binding
            .read(
                [dump.as_slice(), b"COPY t (c) FROM stdin;\n"]
                    .concat()
                    .as_slice(),
                1
            )
            .is_err()
    );
    let plan = json!({"version":1,"reader":"copy_marcxml","source_sha256":authority::digest(&dump),"copy":{"table":"refs","column":"payload"}});
    let doc = authority::document(
        dump,
        authority::Plan::parse(plan.to_string().as_bytes()).unwrap(),
    )
    .unwrap();
    assert!(!doc.original().windows(13).any(|v| v == b"private-value"));
    let unit = doc.prepared().units.first().unwrap();
    let offset = usize::try_from(unit.offset).unwrap();
    assert_eq!(
        doc.original().get(offset..offset + xml.len()),
        Some(xml.as_slice())
    );
}

#[test]
fn selected_column_requires_a_complete_layout_and_bounded_rows() {
    let binding =
        RecordColumn::parse(br#"{"table":"public.editions","column":"payload"}"#).unwrap();
    for dump in [
        b"COPY public.editions (other) FROM stdin;\n\\.\n".as_slice(),
        b"COPY editions (payload) FROM stdin;\n\\.\n",
        b"COPY public.editions (payload) FROM stdin;\none\ntwo\n\\.\n",
        b"COPY public.editions (payload) FROM stdin;\none\n\\.\nCOPY public.editions (other) FROM stdin;\n\\.\n",
    ] {
        assert!(binding.read(dump, 1).is_err());
    }
    let dump = b"COPY public.editions (payload) FROM stdin;\na\\tb\\rc\\nd\\\\e\n\\.\n";
    assert_eq!(
        binding.read(dump.as_slice(), 1).unwrap(),
        [b"a\tb\rc\nd\\e".to_vec()]
    );
}

#[test]
fn a_copy_cell_contains_exactly_one_record_of_the_approved_class() {
    use elzevir_app::{import::joint_catalog, koha_types::TypeTranslations};
    let binding = RecordColumn::parse(br#"{"table":"t","column":"x"}"#).unwrap();
    let dump = include_str!("../../elzevir-store/tests/data/import-v4/native-mixed.sql");
    let catalog = dump
        .lines()
        .find_map(|s| s.strip_prefix("1\t<record"))
        .unwrap()
        .split_once('\t')
        .unwrap()
        .1;
    let authority = dump
        .lines()
        .find(|s| s.starts_with("<record"))
        .unwrap()
        .split_once('\t')
        .unwrap()
        .0;
    for (row, expected_catalog, expected_authority) in [
        (catalog.to_owned(), true, false),
        (authority.to_owned(), false, true),
        (
            format!(
                "<collection xmlns=\"http://www.loc.gov/MARC21/slim\">{catalog}{catalog}</collection>"
            ),
            false,
            false,
        ),
        (
            format!(
                "<collection xmlns=\"http://www.loc.gov/MARC21/slim\">{authority}{authority}</collection>"
            ),
            false,
            false,
        ),
        (
            "<collection xmlns=\"http://www.loc.gov/MARC21/slim\"/>".into(),
            false,
            false,
        ),
    ] {
        let input = format!("COPY t (x) FROM stdin;\n{row}\n\\.\n").into_bytes();
        let plan = json!({"version":1,"reader":"copy_marcxml","source_sha256":authority::digest(&input),"copy":{"table":"t","column":"x"}});
        let plan = authority::Plan::parse(plan.to_string().as_bytes()).unwrap();
        assert_eq!(
            joint_catalog::project_member(
                &input,
                Some(&binding),
                "scope",
                TypeTranslations::default()
            )
            .is_ok(),
            expected_catalog
        );
        assert_eq!(authority::document(input, plan).is_ok(), expected_authority);
    }
}
