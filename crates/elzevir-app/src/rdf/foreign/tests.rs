// SPDX-License-Identifier: GPL-3.0-or-later
use elzevir_domain::catalog::{AgentKind, IdentifierKind, SubjectKind};
use elzevir_marc::{MarcXmlReader, XmlLimits};

use super::*;
use crate::catalog::NewContribution;
use crate::marc_mapping::marc_to_bibframe;
use crate::rdf::{RdfReadError, read_rdf_xml};

const BOOK: &[u8] = include_bytes!("../../../tests/data/bibframe/book.rdf");
const BOOK_MARC: &[u8] = include_bytes!("../../../tests/data/bibframe/book.xml");

fn read(xml: &str) -> Option<ForeignRecord> {
    foreign_record(&read_rdf_xml(xml.as_bytes()).unwrap())
}

/// A document of `body`, with the prefixes the sources use.
fn document(body: &str) -> String {
    format!(
        r#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"
            xmlns:rdfs="http://www.w3.org/2000/01/rdf-schema#"
            xmlns:bf="http://id.loc.gov/ontologies/bibframe/"
            xmlns:bflc="http://id.loc.gov/ontologies/bflc/"
            xmlns:madsrdf="http://www.loc.gov/mads/rdf/v1#">{body}</rdf:RDF>"#
    )
}

fn title(text: &str) -> String {
    format!("<bf:title><bf:Title><bf:mainTitle>{text}</bf:mainTitle></bf:Title></bf:title>")
}

/// Item 33b: the converter's BIBFRAME of a record says to the model what its MARC says.
#[test]
fn a_converted_record_reads_as_its_marc_does() {
    let found = foreign_record(&read_rdf_xml(BOOK).unwrap()).unwrap();
    let marc = MarcXmlReader::new(BOOK_MARC, XmlLimits::default())
        .next()
        .unwrap()
        .unwrap();
    let (read, mapped) = (found.record, marc_to_bibframe(&marc, None).unwrap());

    assert_eq!(read.work_title, "O rio das águas claras");
    assert_eq!(read.work_title, mapped.work_title);
    assert_eq!(read.instance.title, mapped.instance.title);
    assert_eq!(read.instance.nonsort, mapped.instance.nonsort);
    assert_eq!(read.languages, mapped.languages);
    // The mapping of MARC takes the last full stop away; here the text stays as it came.
    let without_stop = |text: &Option<String>| {
        text.as_deref()
            .map(|text| text.trim_end_matches('.').to_owned())
    };
    assert_eq!(without_stop(&read.summary), mapped.summary);
    assert_eq!(without_stop(&read.audience), mapped.audience);
    assert_eq!(read.classification, mapped.classification);
    assert_eq!(read.classification_scheme, mapped.classification_scheme);
    assert_eq!(read.instance.edition, mapped.instance.edition);
    assert_eq!(read.instance.place, mapped.instance.place);
    assert_eq!(read.instance.publisher, mapped.instance.publisher);
    assert_eq!(read.instance.date, mapped.instance.date);
    assert_eq!(read.instance.extent, mapped.instance.extent);
    assert_eq!(read.instance.series, mapped.instance.series);
    assert_eq!(read.instance.identifiers.len(), 2);
    let numbers = |record: &NewRecord| -> Vec<_> {
        let numbers = record.instance.identifiers.iter();
        numbers
            .map(|n| (n.kind, n.value.trim().to_owned()))
            .collect()
    };
    assert_eq!(numbers(&read), numbers(&mapped));
    let people = |contributions: &[NewContribution]| -> Vec<_> {
        let people = contributions.iter();
        people
            .map(|c| (c.kind, c.heading.clone(), c.primary, c.name_parts.clone()))
            .collect()
    };
    assert_eq!(people(&read.contributions), people(&mapped.contributions));
    let roles: Vec<_> = read
        .contributions
        .iter()
        .map(|c| c.role.as_deref())
        .collect();
    assert_eq!(roles, [Some("author"), Some("translator"), Some("ctb")]);
    let subjects = |record: &NewRecord| -> Vec<_> {
        let subjects = record.subjects.iter();
        subjects
            .map(|s| {
                let kinds = s.subdivisions.clone();
                (s.kind, s.heading.clone(), s.thesaurus.clone(), kinds)
            })
            .collect()
    };
    // The converter also states the literary form of the coded field 008, which the mapping
    // of MARC reads apart, as a term of the list of genres its address names.
    let read_subjects = subjects(&read);
    let (form, rest) = read_subjects.split_first().unwrap();
    assert_eq!(
        (form.0, form.1.as_str()),
        (SubjectKind::GenreForm, "Fiction")
    );
    assert_eq!(form.2.as_deref(), Some("lcgft"));
    assert_eq!(rest, subjects(&mapped));
    // Every note of the MARC record, and the physical details of the extent.
    for note in &mapped.instance.notes {
        assert!(read.instance.notes.contains(note), "{note:?}");
    }
    for statement in &mapped.instance.description.statements {
        if matches!(
            statement.property.as_str(),
            "dimensions" | "media" | "carrier"
        ) {
            let kept = &read.instance.description.statements;
            assert!(kept.contains(statement), "{statement:?} in {kept:#?}");
        }
    }

    assert_eq!(
        found.work.as_deref(),
        Some("http://example.org/90000001#Work")
    );
    assert_eq!(
        found.control,
        Some(("DLC".to_owned(), "90000001".to_owned()))
    );
    assert!(found.says_its_rules);
    assert_eq!(found.left_out, Vec::<String>::new());
}

/// Item 33a: the online version cited by the record is not the record, wherever it is.
#[test]
fn a_related_instance_is_not_the_record() {
    let related = r#"<bf:Instance rdf:about="http://example.org/i/2">"#.to_owned()
        + &title("Outra edição")
        + "</bf:Instance>";
    let xml = document(&format!(
        r#"{related}
        <bf:Instance rdf:about="http://example.org/i/1">{}
          <bf:otherPhysicalFormat rdf:resource="http://example.org/i/2"/>
          <bf:instanceOf><bf:Work rdf:about="http://example.org/w/1">{}</bf:Work></bf:instanceOf>
        </bf:Instance>"#,
        title("Livro"),
        title("Obra"),
    ));
    let found = read(&xml).unwrap();
    assert_eq!(found.record.instance.title, "Livro");
    assert_eq!(found.record.work_title, "Obra");
    assert_eq!(found.work.as_deref(), Some("http://example.org/w/1"));
}

/// Items 33a and 33b: the plain forms of the ontology, with no extension of the converter.
#[test]
fn the_plain_forms_are_read_too() {
    let xml = document(&format!(
        r#"<bf:Work rdf:about="http://example.org/w/1">
          <bf:contribution><bf:Contribution><bf:agent>
            <bf:Agent rdf:about="http://id.loc.gov/authorities/names/n0"><rdfs:label>Prado, Lia</rdfs:label></bf:Agent>
          </bf:agent><bf:role rdf:resource="http://id.loc.gov/vocabulary/relators/aut"/></bf:Contribution></bf:contribution>
          <bf:subject><madsrdf:Geographic rdf:about="http://www.wikidata.org/entity/Q0"><rdfs:label>Recife</rdfs:label></madsrdf:Geographic></bf:subject>
          {}
        </bf:Work>
        <bf:Instance rdf:about="http://example.org/i/1">
          <bf:title><bf:Title><bf:mainTitle xml:lang="pt">Livro</bf:mainTitle><bf:subtitle>contos</bf:subtitle></bf:Title></bf:title>
          <bf:provisionActivity><bf:Publication>
            <bf:place><bf:Place><rdfs:label>Recife</rdfs:label></bf:Place></bf:place>
            <bf:agent><bf:Agent><rdfs:label>Margem</rdfs:label></bf:Agent></bf:agent>
            <bf:date>2021</bf:date></bf:Publication></bf:provisionActivity>
          <bf:identifiedBy><bf:Isbn><rdf:value>9780000000002</rdf:value></bf:Isbn></bf:identifiedBy>
          <bf:identifiedBy><bf:Isbn><rdf:value>9780000000019</rdf:value><bf:status rdf:resource="http://id.loc.gov/vocabulary/mstatus/cancinv"/></bf:Isbn></bf:identifiedBy>
          <bf:notAProperty>x</bf:notAProperty>
          <bf:instanceOf rdf:resource="http://example.org/w/1"/>
        </bf:Instance>"#,
        title("Livro"),
    ));
    let found = read(&xml).unwrap();
    let (record, instance) = (&found.record, &found.record.instance);
    assert_eq!(instance.title, "Livro : contos");
    let publication = [&instance.place, &instance.publisher, &instance.date];
    let publication: Vec<_> = publication.into_iter().flatten().collect();
    assert_eq!(publication, ["Recife", "Margem", "2021"]);
    // The number marked as cancelled is not one of this book.
    let numbers: Vec<_> = instance.identifiers.iter().map(|n| n.kind).collect();
    assert_eq!(numbers, [IdentifierKind::Isbn]);
    let author = record.contributions.first().unwrap();
    assert_eq!(author.kind, AgentKind::Person);
    assert_eq!(author.role.as_deref(), Some("aut"));
    let link = author.identifiers.first().unwrap();
    assert_eq!(link.value, "http://id.loc.gov/authorities/names/n0");
    let place = record.subjects.first().unwrap();
    assert_eq!(
        (place.kind, place.heading.as_str()),
        (SubjectKind::Place, "Recife")
    );
    assert_eq!(found.left_out, ["notAProperty"]);
}

/// Item 33a: an Instance whose Work is not described.
#[test]
fn an_instance_alone_gives_its_title_to_the_work() {
    let instance = |title: &str| {
        document(&format!(
            r#"<bf:Instance rdf:about="http://example.org/i/1">{title}
            <bf:instanceOf rdf:resource="http://example.org/w/1"/></bf:Instance>"#
        ))
    };
    let found = read(&instance(&title("Livro"))).unwrap();
    assert_eq!(found.record.work_title, "Livro");
    assert_eq!(found.work, None);
    assert_eq!(read(&instance("")), None);
    assert_eq!(read(&document("")), None);
}

/// Resources that cite each other end, and too many of them are refused.
#[test]
fn a_circle_of_resources_ends() {
    let mut body = format!(
        r#"<bf:Instance rdf:about="http://example.org/i/1">{}
        <bf:relatedTo rdf:resource="http://example.org/r/0"/></bf:Instance>"#,
        title("Livro")
    );
    let related = |of: usize, many: usize| -> String {
        let cited = (0..many)
            .map(|to| format!(r#"<bf:relatedTo rdf:resource="http://example.org/r/{to}"/>"#));
        format!(
            r#"<bf:Work rdf:about="http://example.org/r/{of}">{}</bf:Work>"#,
            cited.collect::<String>()
        )
    };
    let small = body.clone() + &related(0, 2) + &related(1, 2);
    assert!(read(&document(&small)).is_some());
    for of in 0..12 {
        body.push_str(&related(of, 12));
    }
    assert_eq!(read(&document(&body)), None);
}

/// Item 32a.
#[test]
fn a_document_over_a_limit_or_with_a_dtd_is_refused() {
    let dtd = format!("<!DOCTYPE rdf:RDF [<!ENTITY a \"b\">]>{}", document(""));
    assert_eq!(read_rdf_xml(dtd.as_bytes()), Err(RdfReadError::Dtd));
    let deep =
        document(&("<bf:Work><bf:relatedTo>".repeat(40) + &"</bf:relatedTo></bf:Work>".repeat(40)));
    assert_eq!(read_rdf_xml(deep.as_bytes()), Err(RdfReadError::TooDeep));
    let many = document(&"<bf:Work/>".repeat(50_001));
    assert_eq!(read_rdf_xml(many.as_bytes()), Err(RdfReadError::TooLarge));
    let large = vec![b' '; crate::rdf::MAX_XML_BYTES + 1];
    assert_eq!(read_rdf_xml(&large), Err(RdfReadError::TooLarge));
    assert!(matches!(
        read_rdf_xml(b"<rdf:RDF"),
        Err(RdfReadError::Syntax(_))
    ));
}
