// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use elzevir_domain::authority_relation::AuthorityRelation;
use elzevir_domain::catalog::SubjectKind;

/// A fictional MARC21 authority record with `fields` after its `001` and `003`.
fn xml(number: &str, agency: Option<&str>, fields: &str) -> Vec<u8> {
    let agency = agency.map_or_else(String::new, |code| {
        format!("<controlfield tag=\"003\">{code}</controlfield>")
    });
    format!(
        "<record xmlns=\"http://www.loc.gov/MARC21/slim\"><leader>00000nz  a2200000n  4500</leader>\
         <controlfield tag=\"001\">{number}</controlfield>{agency}{fields}</record>"
    )
    .into_bytes()
}

fn person(name: &str) -> String {
    format!(
        "<datafield tag=\"100\" ind1=\"1\" ind2=\" \"><subfield code=\"a\">{name}</subfield></datafield>"
    )
}

fn row(authid: u64, xml: Vec<u8>) -> KohaAuthorityRow {
    KohaAuthorityRow {
        authid,
        xml: Some(xml),
    }
}

fn key(agency: &str, number: &str) -> ControlKey {
    ControlKey {
        agency: agency.into(),
        number: number.into(),
    }
}

#[test]
fn the_key_is_the_authid_and_the_agency_comes_from_003_then_the_preference() {
    let rows = [
        row(7, xml("999", Some("XX-Own"), &person("Pereira, Lia"))),
        row(3, xml("3", None, &person("Moura, Davi"))),
    ];
    let plan = koha_authorities(&rows, Some("XX-Lib"));
    let keys: Vec<_> = plan
        .units
        .iter()
        .map(|unit| unit.key.clone().unwrap())
        .collect();
    // In `authid` order, and `001` does not decide the number: Koha rewrites it.
    assert_eq!(keys, [key("XX-Lib", "3"), key("XX-Own", "7")]);
    assert_eq!(plan.units[0].authorized.heading, "Moura, Davi");
    assert!(plan.left.is_empty());

    let plan = koha_authorities(&rows[1..], Some(" "));
    assert_eq!(plan.units[0].key, Some(key(FALLBACK_AGENCY, "3")));
}

/// Koha with an empty `MARCOrgCode` writes an empty `003` (recorded on the oracle,
/// authority-export.md, §4).
#[test]
fn an_empty_003_is_no_agency_and_the_record_moves() {
    let rows = [row(3, xml("3", Some(""), &person("Moura, Davi")))];
    for (code, agency) in [(Some("XX-Lib"), "XX-Lib"), (Some(""), FALLBACK_AGENCY)] {
        let plan = koha_authorities(&rows, code);
        assert!(plan.left.is_empty(), "{:?}", plan.left);
        assert_eq!(plan.units[0].key, Some(key(agency, "3")));
    }
}

#[test]
fn see_also_links_follow_9_to_records_that_move() {
    let see_also = |target: &str| {
        format!(
            "<datafield tag=\"550\" ind1=\" \" ind2=\" \"><subfield code=\"a\">Hortas</subfield>\
             <subfield code=\"9\">{target}</subfield></datafield>"
        )
    };
    let topic = |name: &str, extra: &str| {
        format!(
            "<datafield tag=\"150\" ind1=\" \" ind2=\" \"><subfield code=\"a\">{name}</subfield></datafield>{extra}"
        )
    };
    let rows = [
        row(
            1,
            xml(
                "1",
                None,
                &topic(
                    "Jardinagem",
                    &format!("{}{}", see_also("2"), see_also("40")),
                ),
            ),
        ),
        row(2, xml("2", Some("XX-Two"), &topic("Hortas", ""))),
        row(
            3,
            xml(
                "3",
                None,
                &format!("{}{}", person("Lima, Rui"), see_also("2")),
            ),
        ),
    ];
    let plan = koha_authorities(&rows, Some("XX-Lib"));
    assert_eq!(plan.see_also.len(), 2, "40 is not a row");
    let link = &plan.see_also[0];
    assert_eq!(link.source, key("XX-Lib", "1"));
    assert_eq!(link.target, key("XX-Two", "2"));
    assert_eq!(link.field, 3);
    assert_eq!(link.form.as_ref().unwrap().kind, SubjectKind::Topic);
    assert_eq!(plan.see_also_left, 1);
    assert_eq!(plan.units[0].relations.len(), 1);
    assert_eq!(
        plan.units[0].unprojected,
        [4],
        "the field left stays in the original"
    );
    assert_eq!(plan.see_also[1].source, key("XX-Lib", "3"));
}

#[test]
fn the_way_of_a_see_also_is_read_and_does_not_change_the_record_s_first_reading() {
    let see_also = |control: &str| {
        format!(
            "<datafield tag=\"550\" ind1=\" \" ind2=\" \">{control}<subfield code=\"a\">Hortas</subfield>\
             <subfield code=\"9\">2</subfield></datafield>"
        )
    };
    let w = |value: &str| format!("<subfield code=\"w\">{value}</subfield>");
    let topic = "<datafield tag=\"150\" ind1=\" \" ind2=\" \"><subfield code=\"a\">Plantas</subfield></datafield>";
    for (control, expected) in [
        (String::new(), Some(AuthorityRelation::Related)),
        (w("g"), Some(AuthorityRelation::Broader)),
        (w("h"), Some(AuthorityRelation::Narrower)),
        (w("gnnn"), Some(AuthorityRelation::Broader)),
        // An earlier heading, a note printed instead, and two of them.
        (w("a"), None),
        (w("gnna"), None),
        (w("g") + &w("h"), None),
    ] {
        let rows = [
            row(1, xml("1", None, &format!("{topic}{}", see_also(&control)))),
            row(2, xml("2", None, topic)),
        ];
        let plan = koha_authorities(&rows, Some("XX-Lib"));
        let read = plan.see_also.first().map(|link| link.relation);
        assert_eq!(read, expected, "{control}");
        assert_eq!(plan.see_also_left, usize::from(expected.is_none()));
        let Some(reference) = plan.units[0].relations.first() else {
            continue;
        };
        let first = serde_json::to_string(&reference.as_first_read()).unwrap();
        assert!(!first.contains("elation"), "{first}");
    }
}

#[test]
fn rows_that_cannot_move_are_named_with_their_reason() {
    let bibliographic = format!(
        "<record xmlns=\"http://www.loc.gov/MARC21/slim\"><leader>00000nam a2200000 a 4500</leader>{}</record>",
        person("Lima, Rui")
    );
    let rows = [
        KohaAuthorityRow {
            authid: 1,
            xml: None,
        },
        row(2, b"  ".to_vec()),
        row(3, vec![b'x'; MAX_ROW_BYTES + 1]),
        row(4, b"<record>".to_vec()),
        row(5, bibliographic.into_bytes()),
        row(6, xml("6", None, "")),
        row(7, xml("7", None, &person("Lima, Rui"))),
        row(7, xml("7", None, &person("Lima, Rui"))),
    ];
    let plan = koha_authorities(&rows, None);
    assert_eq!(plan.units.len(), 1);
    let reasons: Vec<_> = plan
        .left
        .iter()
        .map(|(authid, why)| (*authid, std::mem::discriminant(why)))
        .collect();
    let discriminant = std::mem::discriminant;
    assert_eq!(
        reasons,
        [
            (1, discriminant(&LeftOut::Empty)),
            (2, discriminant(&LeftOut::Empty)),
            (3, discriminant(&LeftOut::TooLarge)),
            (4, discriminant(&LeftOut::Unreadable)),
            (5, discriminant(&LeftOut::NotAuthority(""))),
            (6, discriminant(&LeftOut::NotAuthority(""))),
            (7, discriminant(&LeftOut::Repeated)),
        ]
    );
    assert_eq!(
        format!("{:?}", rows[6]),
        "KohaAuthorityRow { authid: 7, bytes: Some(227) }"
    );
}

#[test]
fn an_identifier_names_one_record() {
    let linked = |name: &str| {
        format!(
            "<datafield tag=\"100\" ind1=\"1\" ind2=\" \"><subfield code=\"a\">{name}</subfield>\
             <subfield code=\"0\">(XX-Ext)n1</subfield></datafield>"
        )
    };
    let rows = [
        row(1, xml("1", None, &linked("Lima, Rui"))),
        row(2, xml("2", None, &linked("Lima, R."))),
    ];
    let plan = koha_authorities(&rows, None);
    assert_eq!(plan.units[0].authorized.identifiers.len(), 1);
    assert!(plan.units[1].authorized.identifiers.is_empty());
    assert_eq!(plan.identifiers_left, 1);
    assert_eq!(plan.keys().keys().copied().collect::<Vec<_>>(), [1, 2]);
}

#[test]
fn a_leader_koha_left_without_lengths_is_read() {
    // As Koha's AddAuthority writes a record without a leader, and the copy's one row has.
    let stored = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<record\n    xmlns=\"http://www.loc.gov/MARC21/slim\">\n\
        <leader>     nz  a22     o  4500</leader>\n  <controlfield tag=\"001\">4</controlfield>\n\
        <datafield tag=\"100\" ind1=\"1\" ind2=\" \"><subfield code=\"a\">Valente, Ana,</subfield></datafield>\n</record>\n";
    let plan = koha_authorities(&[row(4, stored.as_bytes().to_vec())], None);
    assert!(plan.left.is_empty(), "{:?}", plan.left);
    // The evidence keeps the row as Koha stored it.
    assert_eq!(plan.units[0].original, stored.as_bytes());
}
