// SPDX-License-Identifier: GPL-3.0-or-later
use elzevir_domain::catalog::{AgentKind, SubjectKind};
use elzevir_domain::statement::Value;

use super::*;
use crate::catalog::{NewInstance, RecordItems};

fn who(heading: &str, primary: bool) -> NewContribution {
    NewContribution {
        kind: AgentKind::Person,
        heading: heading.to_owned(),
        role: None,
        role_term: None,
        primary,
        name_parts: Vec::new(),
        identifiers: Vec::new(),
        authority: None,
    }
}

fn about(heading: &str) -> NewSubject {
    NewSubject {
        kind: SubjectKind::Topic,
        heading: heading.to_owned(),
        thesaurus: None,
        uncontrolled: false,
        subdivisions: Vec::new(),
        name_parts: Vec::new(),
        identifiers: Vec::new(),
        authority: None,
    }
}

fn isbn(value: &str) -> NewIdentifier {
    NewIdentifier {
        kind: IdentifierKind::Isbn,
        value: value.to_owned(),
        qualifier: None,
    }
}

fn genre(name: &str) -> Statement {
    Statement {
        property: "genreForm".to_owned(),
        value: Value::Iri(format!("http://id.loc.gov/authorities/genreForms/{name}")),
    }
}

fn blank() -> NewRecord {
    NewRecord {
        work_title: String::new(),
        work_description: Description::default(),
        hub: None,
        relations: Vec::new(),
        classification: None,
        classification_scheme: None,
        summary: None,
        audience: None,
        languages: Vec::new(),
        contributions: Vec::new(),
        subjects: Vec::new(),
        instance: NewInstance::default(),
        items: RecordItems::default(),
        source: None,
    }
}

/// The stored book, and the same book as another catalog describes it.
fn two() -> (NewRecord, NewRecord) {
    let mut stored = NewRecord {
        work_title: "Dom Casmurro".to_owned(),
        contributions: vec![who("Assis, Machado de", true)],
        subjects: vec![about("Ficção brasileira")],
        summary: Some("Bentinho recorda Capitu.".to_owned()),
        ..blank()
    };
    stored.instance.title = "Dom Casmurro".to_owned();
    stored.instance.date = Some("1997".to_owned());
    stored.instance.identifiers = vec![isbn("8535910662")];
    let mut found = NewRecord {
        work_title: "DOM CASMURRO /".to_owned(),
        contributions: vec![
            who("Assis, M. de, 1839-1908", true),
            who("Candido, Antonio", true),
        ],
        subjects: vec![about("Ficcao brasileira."), about("Ciúme")],
        summary: Some("Romance.".to_owned()),
        languages: vec!["por".to_owned()],
        ..blank()
    };
    found.work_description.statements = vec![genre("gf1")];
    found.instance.title = "Dom Casmurro".to_owned();
    found.instance.date = Some("1998".to_owned());
    found.instance.extent = Some("256 p.".to_owned());
    found.instance.identifiers = vec![isbn("9788535910667")];
    (stored, found)
}

fn standings(
    block: Block,
    stored: &NewRecord,
    found: &NewRecord,
) -> Vec<(String, Standing, usize)> {
    let compared = compare(block, stored, found).into_iter();
    compared
        .map(|part| (part.part.name(), part.standing, part.adds.len()))
        .collect()
}

/// docs/specs/catalog/copy-cataloging.md, item 25.
#[test]
fn each_part_is_equal_here_there_or_different() {
    use Standing::{Different, Equal, OnlyHere, OnlyThere};
    let (stored, found) = two();
    let said = |parts: &[(&str, Standing, usize)]| {
        let parts = parts.iter();
        parts
            .map(|(name, standing, adds)| ((*name).to_owned(), *standing, *adds))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        standings(Block::Work, &stored, &found),
        said(&[
            // Case, accents and punctuation are not a difference, nor is an abbreviated name.
            ("title", Equal, 0),
            ("contributions", Different, 1),
            ("languages", OnlyThere, 1),
            ("subjects", Different, 1),
            // One text would replace the other.
            ("summary", Different, 0),
            ("property:genreForm", OnlyThere, 1),
        ])
    );
    assert_eq!(
        standings(Block::Instance, &stored, &found),
        said(&[
            ("title", Equal, 0),
            ("date", Different, 0),
            ("extent", OnlyThere, 1),
            // The two forms of one ISBN.
            ("identifiers", Equal, 0),
        ])
    );
    let blank = blank();
    let alone = standings(Block::Instance, &stored, &blank);
    assert!(alone.iter().all(|part| (part.1, part.2) == (OnlyHere, 0)));
}

/// docs/specs/catalog/copy-cataloging.md, item 29.
#[test]
fn completing_adds_only_what_is_marked_and_erases_nothing() {
    let (stored, found) = two();
    let marked = |names: &[&str]| {
        names
            .iter()
            .map(|name| Part::named(name).unwrap())
            .collect()
    };
    let every = marked(&[
        "title",
        "contributions",
        "subjects",
        "languages",
        "summary",
        "property:genreForm",
    ]);
    let changes = work_completion(&stored, &found, &every);
    let expected = [
        // The stored name stays as it is, first, and stays the only main one.
        WorkChange::Contributions(vec![
            who("Assis, Machado de", true),
            who("Candido, Antonio", false),
        ]),
        WorkChange::Languages(vec!["por".to_owned()]),
        WorkChange::Subjects(vec![about("Ficção brasileira"), about("Ciúme")]),
        WorkChange::Statements {
            property: "genreForm".to_owned(),
            statements: vec![genre("gf1")],
        },
    ];
    assert_eq!(changes, expected);
    assert_eq!(
        work_completion(&stored, &found, &marked(&["languages"])),
        [WorkChange::Languages(vec!["por".to_owned()])]
    );
    assert_eq!(
        instance_completion(&stored, &found, &marked(&["date", "extent", "identifiers"])),
        [InstanceChange::Extent(Some("256 p.".to_owned()))]
    );
    assert!(work_completion(&stored, &found, &BTreeSet::new()).is_empty());
}

#[test]
fn a_part_is_found_by_its_name() {
    for (part, name) in &NAMES {
        assert_eq!(part.name(), *name);
        assert_eq!(Part::named(name).as_ref(), Some(part));
    }
    let property = Part::Property("genreForm".to_owned());
    assert_eq!(Part::named(&property.name()), Some(property));
    assert_eq!(Part::named("price"), None);
}
