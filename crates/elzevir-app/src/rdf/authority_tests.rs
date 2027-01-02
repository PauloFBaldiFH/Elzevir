// SPDX-License-Identifier: GPL-3.0-or-later
//! The MADS/RDF of each case of docs/specs/catalog/authority-export.md, items 18 to 24.
//! Every name is fictional.
use elzevir_domain::authority_relation::AuthorityRelation;
use std::collections::BTreeMap;

use elzevir_domain::catalog::{AgentId, SubjectId, SubjectKind};

use super::*;
use crate::authority_export::{AuthorityLinkOut, AuthorityPosition, Original};
use crate::authority_unlink::LinkedAuthority;
use crate::catalog::NamePart;
use crate::rdf::turtle::turtle_blocks;
use crate::rdf::xml::rdf_xml_blocks;

fn key(agency: &str, number: &str) -> ControlKey {
    ControlKey {
        agency: agency.into(),
        number: number.into(),
    }
}

fn form(kind: SubjectKind, heading: &str, parts: &[(NamePartKind, usize)]) -> NewSubject {
    NewSubject {
        kind,
        heading: heading.into(),
        thesaurus: None,
        subdivisions: Vec::new(),
        uncontrolled: false,
        name_parts: parts
            .iter()
            .map(|(kind, start)| NamePart {
                kind: *kind,
                start: *start,
            })
            .collect(),
        identifiers: Vec::new(),
        authority: None,
    }
}

/// An authority made here, with nothing but its form.
fn made(form: NewSubject) -> StoredAuthority {
    StoredAuthority {
        withdrawn: Vec::new(),
        position: AuthorityPosition::Subject(5),
        entity: LinkedAuthority::Subject(SubjectId(5)),
        key: key("Elzevir", "subject-5"),
        source_key: None,
        form,
        variants: Vec::new(),
        links: Vec::new(),
        local_links: BTreeMap::new(),
        sources: Vec::new(),
        notes: Vec::new(),
        original: Original::Missing,
    }
}

fn turtle(authority: &StoredAuthority) -> String {
    let base = IriBase::new("https://biblioteca.example/bibframe/");
    turtle_blocks(&[authority_graph(authority, &base)])
}

#[test]
fn a_record_says_its_forms_identifiers_links_and_sources() {
    let mut stored = made(form(
        SubjectKind::Person,
        "Sá, Rui, 1960-",
        &[(NamePartKind::Date, 9)],
    ));
    stored.position = AuthorityPosition::Record(1);
    stored.entity = LinkedAuthority::Agent(AgentId(3));
    // Another installation has the same key: the record still says the one it came with.
    stored.key = key("Elzevir", "record-1");
    stored.source_key = Some(key("ORG", "7"));
    stored.variants = vec![form(SubjectKind::Person, "Sá, R.", &[])];
    stored.form.thesaurus = Some("lcsh".into());
    stored.form.identifiers = [
        (AuthorityLinkKind::AuthorityRecord, "(ORG)7"),
        (AuthorityLinkKind::AuthorityRecord, "(VIZ) 88"),
        (AuthorityLinkKind::AuthorityRecord, "avulso"),
        (
            AuthorityLinkKind::AuthorityRecord,
            "https://nomes.example/88",
        ),
        (
            AuthorityLinkKind::RealWorldObject,
            "https://coisas.example/Q1",
        ),
    ]
    .map(|(kind, value)| AuthorityLink {
        kind,
        value: value.into(),
    })
    .to_vec();
    stored.links = vec![AuthorityLinkOut {
        entity: LinkedAuthority::Subject(SubjectId(8)),
        field: 1,
        target: key("ORG", "8"),
        form: form(SubjectKind::Topic, "Poesia", &[]),
        changed: false,
        relation: AuthorityRelation::Related,
    }];
    stored.sources = vec!["Diário fictício, 2020".into()];
    let expected = r#"
<https://biblioteca.example/bibframe/authorities/agents/3>
    a madsrdf:PersonalName, madsrdf:Authority ;
    madsrdf:authoritativeLabel "Sá, Rui, 1960-" ;
    madsrdf:elementList (
        [
            a madsrdf:FullNameElement ;
            madsrdf:elementValue "Sá, Rui, "
        ]
        [
            a madsrdf:DateNameElement ;
            madsrdf:elementValue "1960-"
        ]
    ) ;
    madsrdf:hasVariant [
        a madsrdf:PersonalName, madsrdf:Variant ;
        madsrdf:variantLabel "Sá, R."
    ] ;
    madsrdf:hasIdentifier [
        a madsrdf:Identifier ;
        madsrdf:idScheme "ORG" ;
        madsrdf:idValue "7"
    ] ;
    madsrdf:hasIdentifier [
        a madsrdf:Identifier ;
        madsrdf:idScheme "VIZ" ;
        madsrdf:idValue "88"
    ] ;
    madsrdf:hasIdentifier [
        a madsrdf:Identifier ;
        madsrdf:idValue "avulso"
    ] ;
    madsrdf:hasExactExternalAuthority <https://nomes.example/88> ;
    madsrdf:identifiesRWO <https://coisas.example/Q1> ;
    madsrdf:hasRelatedAuthority <https://biblioteca.example/bibframe/authorities/subjects/8> ;
    madsrdf:isMemberOfMADSScheme [
        a madsrdf:MADSScheme ;
        rdfs:label "lcsh"
    ] ;
    madsrdf:hasSource [
        a madsrdf:Source ;
        madsrdf:citationSource "Diário fictício, 2020"
    ] .
"#;
    assert_eq!(turtle(&stored), expected);
}

#[test]
fn broader_and_narrower_terms_have_their_own_properties() {
    for (relation, property) in [
        (AuthorityRelation::Broader, "hasBroaderAuthority"),
        (AuthorityRelation::Narrower, "hasNarrowerAuthority"),
    ] {
        let mut stored = made(form(SubjectKind::Topic, "Aves", &[]));
        stored.links = vec![AuthorityLinkOut {
            entity: LinkedAuthority::Subject(SubjectId(8)),
            field: 1,
            target: key("ORG", "8"),
            form: form(SubjectKind::Topic, "Animais", &[]),
            changed: false,
            relation,
        }];
        let line = format!(
            "madsrdf:{property} <https://biblioteca.example/bibframe/authorities/subjects/8>"
        );
        let text = turtle(&stored);
        assert!(text.contains(&line), "{text}");
    }
}

#[test]
fn an_authority_with_only_a_heading_says_only_that() {
    let place = turtle(&made(form(SubjectKind::Place, "Vila \"Nova\"", &[])));
    assert_eq!(
        place,
        r#"
<https://biblioteca.example/bibframe/authorities/subjects/5>
    a madsrdf:Geographic, madsrdf:Authority ;
    madsrdf:authoritativeLabel "Vila \"Nova\"" .
"#
    );
}

#[test]
fn a_name_with_a_title_is_a_name_title_of_two_components() {
    let heading = "Sá, Rui, 1960-. Cartas do sul";
    let parts = [(NamePartKind::Date, 9), (NamePartKind::Title, 16)];
    let text = turtle(&made(form(SubjectKind::Person, heading, &parts)));
    let expected = r#"
<https://biblioteca.example/bibframe/authorities/subjects/5>
    a madsrdf:NameTitle, madsrdf:Authority ;
    madsrdf:authoritativeLabel "Sá, Rui, 1960-. Cartas do sul" ;
    madsrdf:componentList (
        [
            a madsrdf:PersonalName ;
            madsrdf:authoritativeLabel "Sá, Rui, 1960-." ;
            madsrdf:elementList (
                [
                    a madsrdf:FullNameElement ;
                    madsrdf:elementValue "Sá, Rui, "
                ]
                [
                    a madsrdf:DateNameElement ;
                    madsrdf:elementValue "1960-."
                ]
            )
        ]
        [
            a madsrdf:Title ;
            madsrdf:authoritativeLabel "Cartas do sul"
        ]
    ) .
"#;
    assert_eq!(text, expected);
    // A title that starts the heading, or past its end, has no name before it.
    for start in [0, 99] {
        let odd = form(
            SubjectKind::Person,
            heading,
            &[(NamePartKind::Title, start)],
        );
        assert!(turtle(&made(odd)).contains("a madsrdf:PersonalName, madsrdf:Authority"));
    }
}

#[test]
fn a_subject_with_subdivisions_is_a_complex_subject_in_both_syntaxes() {
    let mut complex = form(SubjectKind::Topic, "Poesia -- Bahia", &[]);
    complex.subdivisions = vec![SubjectKind::Place];
    let stored = made(complex);
    let text = turtle(&stored);
    assert!(text.contains("a madsrdf:ComplexSubject, madsrdf:Authority ;"));
    assert!(
        text.contains("a madsrdf:Geographic ;\n            madsrdf:authoritativeLabel \"Bahia\"")
    );
    let base = IriBase::new("https://biblioteca.example/bibframe");
    let xml = rdf_xml_blocks(&[authority_graph(&stored, &base)]);
    let opening = "  <madsrdf:ComplexSubject rdf:about=\
                   \"https://biblioteca.example/bibframe/authorities/subjects/5\">\n    \
                   <rdf:type rdf:resource=\"http://www.loc.gov/mads/rdf/v1#Authority\"/>\n    \
                   <madsrdf:authoritativeLabel>Poesia -- Bahia</madsrdf:authoritativeLabel>\n";
    assert!(xml.starts_with(opening), "{xml}");
}
