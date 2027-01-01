// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::statement::Statement;

fn field(entity: EntityKind, property: &str) -> TemplateField {
    TemplateField::new(FieldName::new(entity, property).unwrap())
}

fn section(name: &str, fields: Vec<TemplateField>) -> TemplateSection {
    TemplateSection {
        name: name.to_owned(),
        folded: false,
        fields,
    }
}

/// The least a template has.
fn thesis() -> FormTemplate {
    FormTemplate {
        name: "Tese".to_owned(),
        description: String::new(),
        uses: Vec::new(),
        sections: vec![section(
            "Título",
            vec![
                field(EntityKind::Work, "title"),
                field(EntityKind::Instance, "title"),
            ],
        )],
    }
}

#[test]
fn every_property_the_form_edits_is_a_field() {
    for entity in [EntityKind::Work, EntityKind::Instance, EntityKind::Item] {
        let fields = offered(entity);
        for property in bibframe::properties_of(entity.bibframe()) {
            let structure = STRUCTURE.contains(&(entity, property.name));
            let is_field = fields.iter().any(|field| field.property == property.name);
            assert_eq!(is_field, !structure, "{entity:?} {}", property.name);
        }
    }
    for part in PUBLICATION_PARTS {
        let field = FieldName::new(EntityKind::Instance, part).unwrap();
        assert_eq!(field.ontology_property(), "provisionActivity");
    }
    assert!(offered(EntityKind::Hub).is_empty());
    assert!(FieldName::new(EntityKind::Work, "extent").is_err());
    assert!(FieldName::new(EntityKind::Work, "245").is_err());
}

#[test]
fn a_field_written_is_read_back_and_an_unknown_one_refused() {
    for entity in EntityKind::ALL {
        for field in offered(entity) {
            let written = serde_json::to_string(&field).unwrap();
            assert_eq!(serde_json::from_str::<FieldName>(&written).unwrap(), field);
        }
    }
    let unknown = r#"{"entity":"Work","property":"numberOfPages"}"#;
    assert!(serde_json::from_str::<FieldName>(unknown).is_err());
}

#[test]
fn a_template_keeps_its_texts_clean() {
    let mut written = thesis();
    written.name = "  Tese  ".to_owned();
    let mut note = field(EntityKind::Instance, "note");
    note.label = Some("  ".to_owned());
    note.help = Some(" Copie da folha de rosto. ".to_owned());
    written.sections.push(section(" Notas ", vec![note]));
    let text = TemplateUse::Content("txt".to_owned());
    written.uses = vec![text.clone(), text.clone()];
    let kept = written.checked().unwrap();
    assert_eq!(kept.name, "Tese");
    assert_eq!(kept.uses, [text]);
    let notes = kept.sections.last().unwrap();
    assert_eq!(notes.name, "Notas");
    let note = notes.fields.first().unwrap();
    assert_eq!(note.label, None);
    assert_eq!(note.help.as_deref(), Some("Copie da folha de rosto."));
}

#[test]
fn a_template_without_the_titles_is_refused() {
    let title = FieldName::new(EntityKind::Instance, "title").unwrap();
    let mut without = thesis();
    without.sections.first_mut().unwrap().fields.pop();
    assert_eq!(without.checked(), Err(TemplateProblem::TitleMissing(title)));
    let mut folded = thesis();
    let fields = &mut folded.sections.first_mut().unwrap().fields;
    fields.last_mut().unwrap().demand = Demand::Folded;
    assert_eq!(folded.checked(), Err(TemplateProblem::TitleMissing(title)));
}

#[test]
fn what_cannot_be_kept_says_why() {
    let refused = |change: &dyn Fn(&mut FormTemplate)| {
        let mut template = thesis();
        change(&mut template);
        template.checked().unwrap_err()
    };
    assert_eq!(
        refused(&|template| template.name = " ".to_owned()),
        TemplateProblem::Unnamed
    );
    assert!(matches!(
        refused(&|template| template.name = "a".repeat(MAX_NAME + 1)),
        TemplateProblem::TooLong {
            limit: MAX_NAME,
            ..
        }
    ));
    assert_eq!(
        refused(&|template| template.sections.push(section(" ", Vec::new()))),
        TemplateProblem::UnnamedSection(2)
    );
    assert_eq!(
        refused(&|template| template.sections.push(section("título", Vec::new()))),
        TemplateProblem::SectionTwice("título".to_owned())
    );
    let title = field(EntityKind::Work, "title");
    assert_eq!(
        refused(&|template| template
            .sections
            .push(section("Outra", vec![title.clone()]))),
        TemplateProblem::FieldTwice(title.field)
    );
    let unknown = TemplateUse::Class("Livro".to_owned());
    assert_eq!(
        refused(&|template| template.uses.push(unknown.clone())),
        TemplateProblem::UnknownUse(unknown.clone())
    );
    let many: Vec<_> = (0..MAX_SECTIONS)
        .map(|number| section(&number.to_string(), Vec::new()))
        .collect();
    assert_eq!(
        refused(&|template| template.sections.extend(many.clone())),
        TemplateProblem::TooMany(MAX_SECTIONS)
    );
}

#[test]
fn a_template_fits_by_class_content_and_issuance_each_once() {
    let concept = |property: &str, scheme: &str, code: &str| Statement {
        property: property.to_owned(),
        value: Value::Concept {
            scheme: scheme.to_owned(),
            code: code.to_owned(),
        },
    };
    let work = Description {
        classes: vec!["Text".to_owned(), "Serial".to_owned()],
        statements: vec![concept("content", CONTENT_TYPES, "txt")],
    };
    let instance = Description {
        classes: Vec::new(),
        statements: vec![concept("issuance", ISSUANCE, "serl")],
    };
    let kinds = RecordKinds::of(&work, &instance);
    let class = |name: &str| TemplateUse::Class(name.to_owned());
    let content = |code: &str| TemplateUse::Content(code.to_owned());
    let issuance = |code: &str| TemplateUse::Issuance(code.to_owned());
    let fits = |uses: &[TemplateUse]| {
        FormTemplate {
            uses: uses.to_vec(),
            ..thesis()
        }
        .fits(&kinds)
    };
    assert_eq!(fits(&[]), 0);
    assert_eq!(fits(&[content("prm"), issuance("mono")]), 0);
    // Two classes are one kind.
    assert_eq!(fits(&[class("Text"), class("Serial")]), 1);
    assert_eq!(fits(&[class("Serial"), issuance("serl")]), 2);
    assert_eq!(fits(&[class("Text"), content("txt"), issuance("serl")]), 3);
}

#[test]
fn a_field_takes_only_the_authorities_it_names() {
    use SubjectKind::{Family, Meeting, Organization, Person, Topic};
    let limited = |property: &str, kinds: &[SubjectKind]| {
        let name = FieldName::new(EntityKind::Work, property).unwrap();
        authorities(name, kinds.to_vec())
    };
    assert_eq!(
        limited("contribution", &[Organization, Person, Person]),
        limited("contribution", &[Person, Organization]),
    );
    assert!(limited("subject", &[Topic]).unwrap().is_some());
    // None marked, or all of them, limits nothing.
    assert_eq!(limited("contribution", &[]), Ok(None));
    let every = [Person, Organization, Meeting, Family];
    assert_eq!(limited("contribution", &every), Ok(None));
    for (property, kind) in [("contribution", Topic), ("summary", Person)] {
        assert!(matches!(
            limited(property, &[kind]),
            Err(TemplateProblem::WrongAuthorities(_))
        ));
    }
}
