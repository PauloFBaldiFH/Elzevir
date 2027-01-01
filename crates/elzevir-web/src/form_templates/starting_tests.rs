// SPDX-License-Identifier: GPL-3.0-or-later

use elzevir_domain::form_template::{TemplateField, TemplateSection};
use jiff::civil::date;

use super::*;

const YEAR: StartingValue = StartingValue::Year;

fn text(text: &str) -> StartingValue {
    StartingValue::Text(text.to_owned())
}

fn template(starting: &[(EntityKind, &str, StartingValue)]) -> FormTemplate {
    let fields = starting.iter().map(|(entity, property, value)| {
        let mut field = TemplateField::new(FieldName::new(*entity, property).unwrap());
        field.starting = Some(value.clone());
        field
    });
    FormTemplate {
        sections: vec![TemplateSection {
            name: "Tudo".to_owned(),
            folded: false,
            fields: fields.collect(),
        }],
        ..FormTemplate::default()
    }
}

fn held(sections: &[FormSection], change: &str, property: &str) -> String {
    let mut fields = sections.iter().flat_map(|section| &section.fields);
    let field = fields
        .find(|field| field.change == change && field.property == property)
        .unwrap();
    match &field.input {
        FormInput::Text { value, .. }
        | FormInput::LongText { value }
        | FormInput::Select { value, .. } => value.clone(),
        FormInput::Values { values, .. } | FormInput::Texts { values, .. } => values.join("|"),
        FormInput::Rows { rows, .. } => rows
            .iter()
            .flatten()
            .filter(|cell| !cell.value.is_empty())
            .map(|cell| cell.value.clone())
            .collect::<Vec<_>>()
            .join("|"),
        other => format!("{other:?}"),
    }
}

#[test]
fn an_empty_field_starts_with_the_value_of_the_template() {
    let t = I18n::english().unwrap();
    let day = date(2027, 1, 5);
    let template = template(&[
        (EntityKind::Instance, "provisionActivity.date", YEAR),
        (
            EntityKind::Instance,
            "provisionActivity.place",
            text("Itabira"),
        ),
        (EntityKind::Instance, "copyrightDate", StartingValue::Today),
        (EntityKind::Instance, "carrier", text("carriers/cr")),
        (EntityKind::Work, "language", text("por")),
    ]);
    let mut record = blank();
    record.instance.place = Some("Ouro Preto".to_owned());
    let mut sections = instance_sections(&t, &record);
    fill(&t, EntityKind::Instance, &mut sections, &template, day);
    assert_eq!(held(&sections, "Date", ""), "2027");
    assert_eq!(held(&sections, "Statements", "copyrightDate"), "2027-01-05");
    // What the printed book of every blank form says gives way; what is the record's stays.
    assert_eq!(held(&sections, "Statements", "carrier"), "carriers/cr");
    assert_eq!(held(&sections, "Place", ""), "Ouro Preto");
    let mut fields = sections.iter().flat_map(|section| &section.fields);
    let started = fields.by_ref().filter(|field| field.asked.started);
    assert!(started.map(|field| field.inherited).eq([Some(DEFAULT); 3]));

    let mut work = work_sections(&t, &blank());
    fill(&t, EntityKind::Work, &mut work, &template, day);
    assert_eq!(held(&work, "Languages", ""), "por");
}

#[test]
fn the_value_of_the_sets_gives_way_and_the_one_carried_over_stays() {
    let t = I18n::english().unwrap();
    let template = template(&[(
        EntityKind::Instance,
        "provisionActivity.place",
        text("Itabira"),
    )]);
    for (mark, place) in [("edit-default", "Itabira"), ("edit-inherited", "Mariana")] {
        let mut record = blank();
        record.instance.place = Some("Mariana".to_owned());
        let mut sections = instance_sections(&t, &record);
        for field in sections.iter_mut().flat_map(|section| &mut section.fields) {
            if field.change == "Place" {
                field.inherited = Some(mark);
            }
        }
        let day = date(2027, 1, 5);
        fill(&t, EntityKind::Instance, &mut sections, &template, day);
        assert_eq!(held(&sections, "Place", ""), place);
    }
}

#[test]
fn a_value_out_of_the_list_and_a_field_of_several_parts_are_refused() {
    let t = I18n::english().unwrap();
    let refused = |entity, property: &str, value| {
        refused(&t, &template(&[(entity, property, value)]), &[]).is_some()
    };
    assert!(!refused(
        EntityKind::Instance,
        "carrier",
        text("carriers/cr")
    ));
    assert!(refused(
        EntityKind::Instance,
        "carrier",
        text("carriers/zz")
    ));
    assert!(refused(EntityKind::Instance, "carrier", YEAR));
    assert!(!refused(EntityKind::Instance, "extent", text("1 v.")));
    assert!(refused(EntityKind::Work, "contribution", text("Ana")));
    assert!(refused(EntityKind::Work, "title", text("Tese")));
    assert!(refused(EntityKind::Item, "note", text("Doação")));
}
