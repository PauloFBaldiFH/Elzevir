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

#[test]
fn relational_copy_projects_only_reviewed_cells_and_preserves_opaque_keys() {
    use elzevir_app::{
        import::{independent::CatalogMember, joint_catalog},
        koha_types::TypeTranslations,
    };
    let sql = include_str!("../../elzevir-store/tests/data/import-v4/native-relational-copy.sql");
    let plan = json!({"copy":{"descriptions":{"table":"editions","key":"eid","xml":"payload"},
        "items":{"table":"copies","key":"cid","parent":"edition","barcode":"label","home":"owner","holding":"location","policy":"kind"}}});
    let read = |sql: &str, plan: &serde_json::Value| {
        let member = CatalogMember::select(
            Some(authority::digest(sql.as_bytes())),
            Some(plan.to_string().as_bytes()),
        )?
        .unwrap();
        joint_catalog::project_units(
            sql.as_bytes(),
            member.binding(),
            "matrix",
            TypeTranslations::default(),
        )
    };
    let units = read(sql, &plan).unwrap();
    assert_eq!(units.len(), 1);
    let unit = units.first().unwrap();
    let expected = include_str!("../../elzevir-store/tests/data/import-v4/native-values.sql")
        .split_once("VALUES ('0007','")
        .unwrap()
        .1
        .split_once("');")
        .unwrap()
        .0;
    assert_eq!(
        unit.record.instance.original.as_ref().unwrap().bytes,
        expected.as_bytes()
    );
    let keys = unit.keys.as_ref().unwrap();
    assert_eq!(keys.description, "0007");
    assert_eq!(keys.items, ["01", "02"]);
    let mut optional = plan.clone();
    optional["copy"]["items"]["preserve_null_barcodes"] = json!(true);
    let absent = sql.replace("copy2", r"\N");
    assert_eq!(
        read(&absent, &plan).err().unwrap(),
        "PostgreSQL inventory: line 8: missing mapped item barcode"
    );
    assert!(read(&absent, &optional).is_ok());
    assert!(read(&sql.replace("copy2", ""), &optional).is_err());
    for bad in [
        sql.replace("\t01\t", "\t02\t"),
        sql.replace("\t0007\t", "\t7\t"),
        sql.replace("\tcopy1\t", "\tbad\\q\t"),
        sql.replace("payload,eid", "payload,other"),
        format!("{sql}COPY extra (id) FROM stdin;\n"),
        format!("{sql}COPY copies (cid) FROM stdin;\n\\.\n"),
    ] {
        let error = read(&bad, &plan).err().unwrap();
        assert!(!error.contains("PrivateSurname") && !error.contains("bad\\q"));
    }
    let empty = format!(
        "COPY copies (location,cid,label,owner,edition,kind) FROM stdin;\n\\.\nCOPY editions {}",
        sql.split_once("COPY editions ").unwrap().1
    );
    assert!(read(&empty, &plan).is_ok());
    assert!(read(&empty.replace("kind", "missing"), &plan).is_err());
    assert!(read(&empty.replace("copies", "other"), &plan).is_err());
    for (field, name) in [("table", "editions"), ("holding", "owner")] {
        let mut duplicate = plan.clone();
        duplicate["copy"]["items"][field] = json!(name);
        assert!(read(&empty, &duplicate).is_err());
    }
}

#[test]
fn table_readers_have_distinct_cursors_and_preserve_existing_mariadb_approvals() {
    use elzevir_app::import::{
        independent::{CatalogMember, source_digest},
        joint_catalog::Binding,
    };
    let description = r#"{"table":"books","key":"id","xml":"xml"}"#;
    let items = r#"{"table":"stock","key":"id","parent":"parent","barcode":"bc","home":"a","holding":"b","policy":"p"}"#;
    let mapping = format!(r#"{{"page_size":1,"descriptions":{description},"items":{items}}}"#);
    let member = |reader| {
        let plan = format!(r#"{{"{reader}":{mapping}}}"#);
        CatalogMember::select(Some("sha".into()), Some(plan.as_bytes()))
            .unwrap()
            .unwrap()
    };
    let values = member("mariadb");
    assert_eq!(
        serde_json::to_string(&values).unwrap(),
        format!(r#"{{"source_sha256":"sha","mariadb":{mapping}}}"#)
    );
    let Binding::Relational(legacy) = values.binding() else {
        panic!()
    };
    let digest = source_digest(format!("[{description},{items}]").as_bytes());
    assert_eq!(legacy.bindings_digest().unwrap(), digest);
    let copy = member("copy");
    let Binding::Relational(tables) = copy.binding() else {
        panic!()
    };
    assert_ne!(tables.bindings_digest().unwrap(), digest);
    let ambiguous = format!(r#"{{"copy":{mapping},"mariadb":{mapping}}}"#);
    assert!(CatalogMember::select(Some("sha".into()), Some(ambiguous.as_bytes())).is_err());
    let sql = "COPY books (id,xml) FROM stdin;\nA\tone\nB\ttwo\n\\.\nCOPY stock (id,parent,bc,a,b,p) FROM stdin;\ni\tA\tfirst\ta\tb\tp\nj\tB\tsecond\ta\tb\tp\n\\.\n";
    let read = |s: &str| tables.read_page(|| Ok(s.as_bytes()), 0);
    let (page, _) = read(sql).unwrap();
    assert_eq!((page.committed, page.end, page.total), (0, 1, 2));
    for invalid in [
        sql.replace("second", "first"),
        sql.replace("j\tB", "i\tB"),
        sql.replace("j\tB", "j\tC"),
        sql.replace("B\ttwo", "A\ttwo"),
    ] {
        assert!(read(&invalid).is_err());
    }
}
