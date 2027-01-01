// SPDX-License-Identifier: GPL-3.0-or-later

use elzevir_app::catalog::NewRecord;
use elzevir_domain::form_template::{TemplateField, TemplateSection, offered};

use super::*;
use crate::form_sections::{instance_sections, work_sections};
use crate::new_record::blank;

fn template(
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

/// The field `change` of the form of `record` as `template` draws it.
fn drawn(record: &NewRecord, template: &FormTemplate, change: &str) -> FormField {
    let t = I18n::english().unwrap();
    let entity = template.fields().next().unwrap().field.entity();
    let mut sections = match entity {
        EntityKind::Work => work_sections(&t, record),
        _ => instance_sections(&t, record),
    };
    let lists = [KeptList {
        id: ValueListId(1),
        list: ValueList {
            name: "Editoras".to_owned(),
            values: vec!["Cais".to_owned(), "Aurora".to_owned()],
        },
        row_version: 1,
    }];
    draw(&t, entity, &mut sections, template, &lists);
    let mut fields = sections.into_iter().flat_map(|section| section.fields);
    fields.find(|field| field.change == change).unwrap()
}

fn labels(options: &[FormOption]) -> Vec<&str> {
    options.iter().map(|option| option.label.as_str()).collect()
}

#[test]
fn a_text_is_chosen_from_the_list_and_one_from_outside_says_so() {
    let source = Some(ValueSource::List(ValueListId(1)));
    let template = template(
        EntityKind::Instance,
        "provisionActivity.agent",
        source,
        false,
    );
    let mut record = blank();
    let field = drawn(&record, &template, "Publisher");
    let FormInput::Select { value, options } = &field.input else {
        panic!("a choice")
    };
    assert_eq!(
        (value.as_str(), labels(options)),
        ("", vec!["Cais", "Aurora"])
    );
    assert_eq!(field.asked.source.as_deref(), Some("list:1"));

    record.instance.publisher = Some("Outra".to_owned());
    let field = drawn(&record, &template, "Publisher");
    let FormInput::Select { value, options } = &field.input else {
        panic!("a choice")
    };
    assert_eq!(value, "Outra");
    let expected = ["", "Cais", "Aurora", "Outra (not on the list)"];
    assert_eq!(labels(options), expected);
}

#[test]
fn a_contributor_is_of_the_kinds_chosen() {
    let source = Some(ValueSource::Authorities(vec![SubjectKind::Organization]));
    let template = template(EntityKind::Work, "contribution", source, true);
    let field = drawn(&blank(), &template, "Contributions");
    assert!(field.asked.single);
    let FormInput::Rows { blank, .. } = &field.input else {
        panic!("rows")
    };
    let kind = blank
        .iter()
        .find(|cell| cell.column.name == "kind")
        .unwrap();
    assert_eq!(kind.value, "organization");
    let ColumnKind::Select(options) = &kind.column.kind else {
        panic!("a choice")
    };
    assert_eq!(options.len(), 1);
}

#[test]
fn each_field_takes_the_source_its_values_can_have() {
    let t = I18n::english().unwrap();
    let blank = Blank::new(&t);
    let of = |entity, property: &str| takes(&blank, FieldName::new(entity, property).unwrap());
    assert_eq!(of(EntityKind::Work, "content"), Takes::Official);
    assert_eq!(of(EntityKind::Work, "title"), Takes::Nothing);
    assert_eq!(of(EntityKind::Work, "language"), Takes::Nothing);
    assert_eq!(of(EntityKind::Instance, "extent"), Takes::Lists);
    assert_eq!(
        of(EntityKind::Instance, "provisionActivity"),
        Takes::Nothing
    );
    assert!(matches!(of(EntityKind::Work, "subject"), Takes::Kinds(kinds) if kinds.len() == 9));

    let list = ValueSource::List(ValueListId(1));
    let wrong = template(EntityKind::Work, "content", Some(list), false);
    assert_eq!(
        misplaced(&t, &wrong),
        FieldName::new(EntityKind::Work, "content").ok()
    );
    let right = template(
        EntityKind::Work,
        "content",
        Some(ValueSource::Official),
        false,
    );
    assert_eq!(misplaced(&t, &right), None);
}

/// Every field that takes a list turns into a choice of it.
#[test]
fn a_field_that_takes_a_list_becomes_a_choice() {
    let t = I18n::english().unwrap();
    let list = ValueList {
        name: "Lista".to_owned(),
        values: vec!["A".to_owned()],
    };
    let blank = Blank::new(&t);
    let mut taking = 0;
    for entity in [EntityKind::Work, EntityKind::Instance] {
        for named in offered(entity) {
            if takes(&blank, named) == Takes::Lists {
                let mut field = blank.field(named).unwrap().clone();
                assert!(listed(&mut field, &list, ""), "{named:?}");
                taking += 1;
            }
        }
    }
    assert!(taking > 20, "{taking}");
}
