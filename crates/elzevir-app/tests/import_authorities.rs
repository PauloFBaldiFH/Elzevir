// SPDX-License-Identifier: GPL-3.0-or-later
//! Independent authority transport, reconciliation and privacy.
use elzevir_app::import::authority::{Transport, read};
use elzevir_domain::catalog::{AuthorityLinkKind, SubjectKind};

const XML: &[u8] = include_bytes!("../../elzevir-store/tests/data/import-v4/authorities.xml");

#[test]
fn two_homonyms_keep_their_components_variants_reciprocal_links_and_private_source() {
    let batch = read(XML, Transport::Xml).unwrap();
    assert_eq!(batch.units.len(), 2);
    let (first, second) = (&batch.units[0], &batch.units[1]);
    assert_ne!(first.key, second.key);
    assert_eq!(first.authorized.kind, SubjectKind::Person);
    assert!(!first.authorized.name_parts.is_empty());
    assert_eq!(first.variants[0].heading, "Variante de teste");
    assert_eq!(second.authorized.identifiers.len(), 1);
    assert_eq!(batch.inventory().resolved, 2);
    assert_eq!(first.sources, ["Fonte sintética"]);
    let report = serde_json::to_string(&batch.inventory()).unwrap();
    for private in ["Nome de teste", "Fonte sintética", "example", "A1"] {
        assert!(!report.contains(private));
    }
}

#[test]
fn a_long_variant_list_survives_and_a_duplicate_key_invalidates_both_claims() {
    let source = std::str::from_utf8(XML)
        .unwrap()
        .replace("tag=\"001\">A2", "tag=\"001\">A1");
    let variant = source
        .lines()
        .find(|line| line.contains("tag=\"400\""))
        .unwrap();
    let source = source.replace(variant, &variant.repeat(6));
    let batch = read(source.as_bytes(), Transport::Xml).unwrap();
    assert_eq!(batch.units[0].variants.len(), 6);
    let inventory = batch.inventory();
    assert_eq!(inventory.conflicting_records, 2);
    assert_eq!(inventory.resolved, 0);
}

#[test]
fn wrong_class_and_unqualified_families_cannot_enter_as_marc21_authorities() {
    for xml in [
        std::str::from_utf8(XML)
            .unwrap()
            .replace("00000nz", "00000na"),
        std::str::from_utf8(XML)
            .unwrap()
            .replace("tag=\"100\"", "tag=\"200\""),
    ] {
        let error = read(xml.as_bytes(), Transport::Xml).err().unwrap();
        assert!(!error.contains("Nome de teste"));
    }
}

#[test]
fn all_three_transports_bind_the_semantics_to_the_exact_private_original() {
    use elzevir_marc::{MarcXmlReader, XmlLimits};
    let mut records = MarcXmlReader::new(
        XML,
        XmlLimits {
            authorities: true,
            ..XmlLimits::default()
        },
    );
    let record = records.next().unwrap().unwrap();
    let mut iso = Vec::new();
    record.write_iso2709(&mut iso).unwrap();
    let iso = read(&iso[..], Transport::Iso).unwrap();
    let mrk = b"=LDR  00000nz  a2200000n  4500\r\n=001  A1\r\n=003  example\r\n=100  1\\$aNome de teste$d1900-1950\r\n";
    let mnemonic = read(&mrk[..], Transport::Mnemonic).unwrap();
    let xml = read(XML, Transport::Xml).unwrap();
    assert_eq!(iso.units[0].authorized, xml.units[0].authorized);
    assert_eq!(mnemonic.units[0].authorized, xml.units[0].authorized);
    assert_eq!(mnemonic.units[0].original, mrk);
    for unit in xml.units {
        let start = usize::try_from(unit.offset).unwrap();
        assert_eq!(unit.original, XML[start..start + unit.original.len()]);
    }
}

#[test]
fn unsupported_fields_and_qualified_relationships_keep_their_positions_and_bytes() {
    let xml = std::str::from_utf8(XML)
        .unwrap()
        .replace(
            "code=\"0\">(example)A2",
            "code=\"w\">a</subfield><subfield code=\"0\">(example)A2",
        )
        // The catalog has no place for a source that said nothing (`675`).
        .replace("tag=\"670\"", "tag=\"675\"");
    let batch = read(xml.as_bytes(), Transport::Xml).unwrap();
    let report = batch.inventory();
    assert_eq!(
        (report.resolved, report.pending, report.unprojected_fields),
        (1, 1, 2)
    );
    assert_eq!(batch.units[0].unprojected, [5, 6]);
    assert!(String::from_utf8_lossy(&batch.units[0].original).contains("Fonte sintética"));
}

#[test]
fn explicitly_mapped_authority_table_keeps_order_exact_source_and_unprojected_cells() {
    use elzevir_app::import::authority::{Plan, digest, document};
    let input=b"x,x,x,x,x,x,x,x\r\ncorp,01,person,Same,Alias 1,Alias 2,(corp)02,private\r\ncorp,02,person,Same,,,(corp)01,\r\n";
    let plan=serde_json::json!({"version":1,"source_sha256":digest(input),"reader":"table","encoding":"utf8","delimiter":"comma",
        "columns":["agency","external_id","kind","preferred","variant","variant","related_control","omit"]}).to_string();
    let doc = document(input.to_vec(), Plan::parse(plan.as_bytes()).unwrap()).unwrap();
    assert_eq!(doc.original(), input);
    assert_eq!(doc.prepared().inventory().resolved, 2);
    assert_eq!(doc.prepared().inventory().unprojected_fields, 1);
    let one = &doc.prepared().units[0];
    assert_eq!(
        one.variants
            .iter()
            .map(|v| v.heading.as_str())
            .collect::<Vec<_>>(),
        ["Alias 1", "Alias 2"]
    );
    assert_eq!(
        &input[usize::try_from(one.offset).unwrap()..][..one.original.len()],
        one.original
    );
    let invalid = plan.replace("related_control", "made_up");
    assert!(Plan::parse(invalid.as_bytes()).is_err());
}

#[test]
fn unimarc_authorities_preserve_their_original_and_reconcile_to_native_semantic_forms() {
    use elzevir_app::import::authority::{Plan, digest, document};
    let xml = r#"<collection xmlns="http://www.loc.gov/MARC21/slim"><record><leader>00000nx  a2200000n  4500</leader><controlfield tag="001">A1</controlfield>
    <datafield tag="200" ind1=" " ind2="1"><subfield code="a">Nome de teste</subfield><subfield code="f">1900-1950</subfield></datafield>
    <datafield tag="400" ind1=" " ind2="1"><subfield code="a">Variante de teste</subfield></datafield>
    <datafield tag="500" ind1=" " ind2="1"><subfield code="a">Nome de teste</subfield><subfield code="3">A2</subfield></datafield>
    <datafield tag="810" ind1=" " ind2=" "><subfield code="a">Fonte sintética</subfield></datafield>
    <datafield tag="830" ind1=" " ind2=" "><subfield code="a">Internal</subfield></datafield>
    </record><record><leader>00000nx  a2200000n  4500</leader><controlfield tag="001">A2</controlfield>
    <datafield tag="200" ind1=" " ind2="1"><subfield code="a">Nome de teste</subfield><subfield code="f">1960-</subfield></datafield>
    <datafield tag="500" ind1=" " ind2="1"><subfield code="a">Nome de teste</subfield><subfield code="3">A1</subfield></datafield>
    </record></collection>"#;
    let plan = |b: &[u8]| {
        Plan::parse(&serde_json::to_vec(&serde_json::json!({"version":1,"reader":"unimarc","agency":"example","transport":"xml","source_sha256":digest(b)})).unwrap()).unwrap()
    };
    let doc = document(xml.as_bytes().to_vec(), plan(xml.as_bytes())).unwrap();
    let native = read(XML, Transport::Xml).unwrap();
    let first = &doc.prepared().units[0];
    assert_eq!(first.authorized, native.units[0].authorized);
    assert_eq!(first.variants, native.units[0].variants);
    assert_eq!(first.sources, native.units[0].sources);
    assert_eq!(doc.prepared().inventory().resolved, 2);
    assert!(!first.unprojected.is_empty());
    assert_eq!(doc.original(), xml.as_bytes());
    assert!(document(XML.to_vec(), plan(XML)).is_err());
}

#[test]
fn the_024_and_035_of_a_record_identify_its_authority() {
    let field = |tag: &str, ind1: &str, subfields: &[(&str, &str)]| {
        let inside: Vec<String> = subfields
            .iter()
            .map(|(code, value)| format!("<subfield code=\"{code}\">{value}</subfield>"))
            .collect();
        let inside = inside.concat();
        format!("<datafield tag=\"{tag}\" ind1=\"{ind1}\" ind2=\" \">{inside}</datafield>")
    };
    let fields = [
        field("024", "7", &[("a", "49225309"), ("2", "viaf")]),
        field(
            "024",
            "7",
            &[
                ("a", "https://www.viaf.org/viaf/49225309/"),
                ("1", "x"),
                ("2", "uri"),
            ],
        ),
        field(
            "024",
            "7",
            &[
                ("a", "http://id.example.org/names/7"),
                ("0", "x"),
                ("2", "uri"),
            ],
        ),
        field("035", " ", &[("a", "(DLC)n 79021164")]),
        // The record's own key says nothing new.
        field("035", " ", &[("a", "(example)A1")]),
        // From here on, each stays in the original only.
        field("024", "7", &[("a", "0000 0001 2103 2684"), ("2", "isni")]),
        field("024", "7", &[("a", "77"), ("2", "unknown")]),
        field("024", "8", &[("a", "77")]),
        field(
            "024",
            "7",
            &[("a", "1"), ("2", "viaf"), ("q", "of the works")],
        ),
        field("035", " ", &[("a", "79021164")]),
        field("035", " ", &[("a", "(DLC)1"), ("z", "(DLC)2")]),
        field("100", "1", &[("a", "Nome de teste")]),
    ];
    let xml = format!(
        "<collection xmlns=\"http://www.loc.gov/MARC21/slim\"><record>\
         <leader>00000nz  a2200000n  4500</leader>\
         <controlfield tag=\"001\">A1</controlfield><controlfield tag=\"003\">example</controlfield>\
         {}</record></collection>",
        fields.concat()
    );
    let batch = read(xml.as_bytes(), Transport::Xml).unwrap();
    let unit = &batch.units[0];
    let links: Vec<(AuthorityLinkKind, &str)> = unit
        .further_identifiers()
        .into_iter()
        .map(|link| (link.kind, link.value.as_str()))
        .collect();
    assert_eq!(
        links,
        [
            (
                AuthorityLinkKind::RealWorldObject,
                "http://viaf.org/viaf/49225309"
            ),
            (
                AuthorityLinkKind::AuthorityRecord,
                "http://id.example.org/names/7"
            ),
            (AuthorityLinkKind::AuthorityRecord, "(DLC)n 79021164"),
        ]
    );
    assert_eq!(unit.unprojected, [8, 9, 10, 11, 12, 13]);
    assert!(unit.authorized.identifiers.is_empty());
}
