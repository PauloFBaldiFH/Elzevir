// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;

use elzevir_domain::form_template::{TemplateField, TemplateSection, TemplateUse, offered};

use super::*;
use crate::form_sections::{instance_sections, work_sections};
use crate::host_field::edited_instance_sections;
use crate::new_record::blank;

fn of(entity: EntityKind, property: &str) -> TemplateField {
    TemplateField::new(FieldName::new(entity, property).unwrap())
}

fn section(name: &str, fields: Vec<TemplateField>) -> TemplateSection {
    TemplateSection {
        name: name.to_owned(),
        folded: false,
        fields,
    }
}

/// A template of two sections, the second with a field under "More fields".
fn thesis() -> FormTemplate {
    let mut summary = of(EntityKind::Work, "summary");
    summary.demand = Demand::Folded;
    FormTemplate {
        name: "Tese".to_owned(),
        description: String::new(),
        uses: vec![TemplateUse::Content("txt".to_owned())],
        sections: vec![
            section(
                "Identificação",
                vec![
                    of(EntityKind::Work, "title"),
                    of(EntityKind::Instance, "title"),
                    of(EntityKind::Instance, "provisionActivity.date"),
                    of(EntityKind::Work, "contribution"),
                ],
            ),
            section("Conteúdo", vec![of(EntityKind::Work, "partOf"), summary]),
        ],
    }
}

fn kept(id: i64, template: FormTemplate) -> KeptTemplate {
    KeptTemplate {
        id: FormTemplateId(id),
        template,
        on: true,
        row_version: 1,
    }
}

fn changes(section: &FormSection) -> Vec<&'static str> {
    section.fields.iter().map(|field| field.change).collect()
}

/// Every field, by its change and property, with how many times it is there.
fn all(sections: &[FormSection]) -> BTreeMap<(&'static str, &'static str), usize> {
    let mut fields = BTreeMap::new();
    for field in sections.iter().flat_map(|section| &section.fields) {
        *fields.entry((field.change, field.property)).or_default() += 1;
    }
    fields
}

#[test]
fn a_template_shows_its_fields_in_its_order_and_keeps_the_others_out_of_sight() {
    let t = I18n::english().unwrap();
    let before = work_sections(&t, &blank());
    let drawn = arranged(EntityKind::Work, before.clone(), &thesis());
    assert_eq!(all(&drawn), all(&before));

    let shown: Vec<_> = drawn.iter().filter(|section| !section.out).collect();
    let names: Vec<_> = shown.iter().map(|section| section.heading(&t)).collect();
    assert_eq!(names, ["Identificação", "Conteúdo"]);
    // The title brings its variants, and the classes open the block.
    assert_eq!(
        changes(shown[0]),
        ["Classes", "Title", "Statements", "Contributions"]
    );
    assert_eq!(changes(shown[1]), ["Relations", "Summary", "Statements"]);
    let tucked: Vec<_> = shown[1].fields.iter().map(|field| field.tucked).collect();
    assert_eq!(tucked, [false, true, true]);
    // The others are in the sections of today, after those of the template.
    let first_out = drawn.iter().position(|section| section.out).unwrap();
    assert!(drawn[first_out..].iter().all(|section| section.out));
    assert!(
        drawn[first_out..]
            .iter()
            .all(|section| !section.fields.is_empty())
    );
}

#[test]
fn the_date_goes_without_the_place_and_the_opac_choice_is_never_out() {
    let t = I18n::english().unwrap();
    let before = edited_instance_sections(&t, &blank());
    let drawn = arranged(EntityKind::Instance, before.clone(), &thesis());
    assert_eq!(all(&drawn), all(&before));
    // A section without a field of the Instance is not in its block.
    assert_eq!(drawn.iter().filter(|section| !section.out).count(), 1);
    assert_eq!(
        changes(&drawn[0]),
        ["Classes", "Title", "Statements", "Date", "OpacHidden"]
    );
}

/// Each field that a template may have draws something, and with all of them nothing is
/// left out: the names of the templates and the fields of the form are the same.
#[test]
fn a_template_with_every_field_leaves_none_out() {
    let t = I18n::english().unwrap();
    for (entity, sections) in [
        (EntityKind::Work, work_sections(&t, &blank())),
        (EntityKind::Instance, edited_instance_sections(&t, &blank())),
    ] {
        for name in offered(entity) {
            let mut fields = sections.iter().flat_map(|section| &section.fields);
            assert!(
                fields.any(|field| is_of(entity, field, name)),
                "{name:?} draws nothing"
            );
        }
        let every = FormTemplate {
            sections: vec![section(
                "Tudo",
                offered(entity)
                    .into_iter()
                    .map(TemplateField::new)
                    .collect(),
            )],
            ..thesis()
        };
        let drawn = arranged(entity, sections, &every);
        assert!(drawn.iter().all(|section| !section.out), "{entity:?}");
    }
}

#[test]
fn the_choice_says_what_the_kind_of_record_opens() {
    let t = I18n::english().unwrap();
    let record = blank();
    let kinds = RecordKinds::of(&record.work_description, &record.instance.description);
    let bar = |templates: Vec<KeptTemplate>, choice| {
        Lenses {
            templates,
            choice,
            fresh: None,
        }
        .bar(&t, &kinds, 255, None)
    };
    let chosen = |bar: &FormLensBar| -> Vec<String> {
        let chosen = bar.choices.iter().filter(|choice| choice.chosen);
        chosen.map(|choice| choice.value.clone()).collect()
    };
    assert_eq!(bar(Vec::new(), None), None);

    let one = bar(vec![kept(1, thesis())], None).unwrap();
    let labels: Vec<_> = one
        .choices
        .iter()
        .map(|choice| choice.label.as_str())
        .collect();
    assert_eq!(labels, ["By the kind of record: Tese", "Complete", "Tese"]);
    assert_eq!(chosen(&one), [BY_KIND]);
    assert_eq!(one.show_all.as_deref(), Some("Show all fields (255)"));

    // Two for the same records: every field, and the form says which two.
    let other = FormTemplate {
        name: "Livro".to_owned(),
        ..thesis()
    };
    let two = vec![kept(1, thesis()), kept(2, other)];
    let tied = bar(two.clone(), None).unwrap();
    assert!(
        tied.tied
            .as_ref()
            .is_some_and(|text| text.contains("Tese, Livro"))
    );
    assert_eq!(tied.show_all, None);

    let picked = bar(two.clone(), Some(FormChoice::Template(FormTemplateId(2)))).unwrap();
    assert_eq!((chosen(&picked), picked.tied), (vec!["2".to_owned()], None));
    let complete = bar(two.clone(), Some(FormChoice::Complete)).unwrap();
    assert_eq!(
        (chosen(&complete), complete.tied),
        (vec![COMPLETE.to_owned()], None)
    );
    // One that is gone leaves the record to its kind.
    let gone = bar(two, Some(FormChoice::Template(FormTemplateId(9)))).unwrap();
    assert_eq!(chosen(&gone), [BY_KIND]);
}

#[test]
fn a_new_record_draws_both_blocks_by_one_template() {
    let t = I18n::english().unwrap();
    let start = blank();
    let part = |name, sections| FormPart {
        name,
        heading_key: "new-work-part",
        sections,
    };
    let mut parts = [
        part("work", work_sections(&t, &start)),
        part("instance", instance_sections(&t, &start)),
    ];
    let lenses = Lenses {
        templates: vec![kept(1, thesis())],
        choice: None,
        fresh: None,
    };
    let bar = lenses.draw(
        &t,
        &mut parts,
        &start.work_description,
        &start.instance.description,
    );
    assert!(bar.is_some_and(|bar| bar.remember.is_none()));
    for part in &parts {
        assert_eq!(part.sections[0].name.as_deref(), Some("Identificação"));
        assert!(part.sections.iter().any(|section| section.out));
    }
}
