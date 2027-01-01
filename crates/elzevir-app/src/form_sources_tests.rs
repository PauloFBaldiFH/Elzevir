// SPDX-License-Identifier: GPL-3.0-or-later

use elzevir_domain::catalog::AgentKind;
use elzevir_domain::form_template::TemplateSection;
use elzevir_domain::statement::{Description, Statement};
use elzevir_domain::value_list::{ValueList, ValueListId};

use super::*;
use crate::catalog::{NewContribution, NewInstance, NewSubject, RecordItems};

fn bare() -> NewRecord {
    NewRecord {
        work_title: "O farol de vidro".to_owned(),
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
        items: RecordItems::default(),
        source: None,
        instance: NewInstance::default(),
    }
}

fn taking(
    entity: EntityKind,
    property: &str,
    source: Option<ValueSource>,
    single: bool,
) -> FormTemplate {
    let field = TemplateField {
        source,
        single,
        ..TemplateField::new(FieldName::new(entity, property).unwrap())
    };
    FormTemplate {
        sections: vec![TemplateSection {
            name: "Tudo".to_owned(),
            folded: false,
            fields: vec![field],
        }],
        ..FormTemplate::default()
    }
}

/// What `after`, which was `before`, is refused for.
fn told(template: &FormTemplate, before: Option<&NewRecord>, after: &NewRecord) -> Option<Strayed> {
    let lists = [KeptList {
        id: ValueListId(1),
        list: ValueList {
            name: "Editoras".to_owned(),
            values: vec!["Cais".to_owned(), "Aurora".to_owned()],
        },
        row_version: 1,
    }];
    let entity = template.fields().next().unwrap().field.entity();
    let before = before.map(Left::stored);
    let mut found = strayed(template, entity, &lists, before, Left::stored(after));
    assert!(found.len() < 2);
    found.pop().map(|(_, why)| why)
}

fn published_by(publisher: &str) -> NewRecord {
    let mut record = bare();
    record.instance.publisher = Some(publisher.to_owned());
    record
}

#[test]
fn a_text_comes_from_the_list_unless_the_record_had_it() {
    let list = Some(ValueSource::List(ValueListId(1)));
    let template = taking(EntityKind::Instance, "provisionActivity.agent", list, false);
    let (cais, other) = (published_by("Cais"), published_by("Outra"));
    assert_eq!(told(&template, None, &cais), None);
    assert_eq!(told(&template, None, &bare()), None);
    let outside = Some(Strayed::NotListed("Outra".to_owned()));
    assert_eq!(told(&template, None, &other), outside);
    assert_eq!(told(&template, Some(&cais), &other), outside);
    assert_eq!(told(&template, Some(&other), &other), None);
    // A list that is gone refuses nothing.
    let gone = Some(ValueSource::List(ValueListId(9)));
    let template = taking(EntityKind::Instance, "provisionActivity.agent", gone, false);
    assert_eq!(told(&template, None, &other), None);
}

fn stating(values: &[Value]) -> NewRecord {
    let statements = values.iter().map(|value| Statement {
        property: "content".to_owned(),
        value: value.clone(),
    });
    let mut record = bare();
    record.work_description.statements = statements.collect();
    record
}

#[test]
fn only_the_official_list_leaves_out_texts_and_addresses() {
    let concept = Value::Concept {
        scheme: "contentTypes".to_owned(),
        code: "txt".to_owned(),
    };
    let address = Value::Iri("https://example.org/texto".to_owned());
    let template = taking(
        EntityKind::Work,
        "content",
        Some(ValueSource::Official),
        false,
    );
    let listed = stating(std::slice::from_ref(&concept));
    let both = stating(&[concept, address]);
    assert_eq!(told(&template, None, &listed), None);
    assert_eq!(
        told(&template, Some(&listed), &both),
        Some(Strayed::NotOfficial)
    );
    assert_eq!(told(&template, Some(&both), &both), None);

    let one = taking(EntityKind::Work, "content", None, true);
    assert_eq!(told(&one, None, &listed), None);
    assert_eq!(told(&one, None, &both), Some(Strayed::Several));
    // A record that had two keeps them, and may lose one.
    assert_eq!(told(&one, Some(&both), &both), None);
    assert_eq!(told(&one, Some(&both), &listed), None);
}

#[test]
fn an_authority_is_of_a_kind_the_field_takes() {
    let by = |kind, heading: &str| NewContribution {
        kind,
        heading: heading.to_owned(),
        role: None,
        role_term: None,
        primary: false,
        name_parts: Vec::new(),
        identifiers: Vec::new(),
        authority: None,
    };
    let people = Some(ValueSource::Authorities(vec![SubjectKind::Person]));
    let template = taking(EntityKind::Work, "contribution", people, false);
    let mut record = bare();
    record.contributions = vec![by(AgentKind::Person, "Lima, Ana")];
    assert_eq!(told(&template, None, &record), None);
    let before = record.clone();
    record
        .contributions
        .push(by(AgentKind::Organization, "Cais"));
    assert_eq!(
        told(&template, Some(&before), &record),
        Some(Strayed::WrongKind("Cais".to_owned()))
    );
    assert_eq!(told(&template, Some(&record), &record), None);

    let about = |uncontrolled| NewSubject {
        kind: SubjectKind::Topic,
        heading: "Faróis".to_owned(),
        thesaurus: None,
        uncontrolled,
        subdivisions: Vec::new(),
        name_parts: Vec::new(),
        identifiers: Vec::new(),
        authority: None,
    };
    let topics = Some(ValueSource::Authorities(vec![SubjectKind::Topic]));
    let template = taking(EntityKind::Work, "subject", topics, false);
    for (free, refused) in [(false, false), (true, true)] {
        let mut record = bare();
        record.subjects = vec![about(free)];
        assert_eq!(told(&template, None, &record).is_some(), refused);
    }
}
