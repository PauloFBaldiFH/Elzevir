// SPDX-License-Identifier: GPL-3.0-or-later

use elzevir_domain::form_template::TemplateUse;
use elzevir_domain::statement::{Description, Statement, Value};

use super::*;

fn kept(id: i64, uses: &[TemplateUse], on: bool) -> KeptTemplate {
    KeptTemplate {
        id: FormTemplateId(id),
        template: FormTemplate {
            name: id.to_string(),
            description: String::new(),
            uses: uses.to_vec(),
            sections: Vec::new(),
        },
        on,
        row_version: 1,
    }
}

/// A printed text.
fn text() -> RecordKinds {
    let coded = |property: &str, scheme: &str, code: &str| Statement {
        property: property.to_owned(),
        value: Value::Concept {
            scheme: scheme.to_owned(),
            code: code.to_owned(),
        },
    };
    let work = Description {
        classes: vec!["Text".to_owned()],
        statements: vec![coded("content", "contentTypes", "txt")],
    };
    let instance = Description {
        classes: Vec::new(),
        statements: vec![coded("issuance", "issuance", "mono")],
    };
    RecordKinds::of(&work, &instance)
}

/// The templates that draw the form, by number; empty for every field.
fn drawn(lens: &FormLens<'_>) -> Vec<i64> {
    match lens {
        FormLens::Complete => Vec::new(),
        FormLens::Template(kept) => vec![kept.id.0],
        FormLens::Tied(tied) => tied.iter().map(|kept| kept.id.0).collect(),
    }
}

#[test]
fn the_template_that_fits_by_more_kinds_opens() {
    let class = || TemplateUse::Class("Text".to_owned());
    let content = || TemplateUse::Content("txt".to_owned());
    let single = || TemplateUse::Issuance("mono".to_owned());
    let by_kind = |templates: &[KeptTemplate]| drawn(&lens_by_kind(templates, &text()));
    assert_eq!(by_kind(&[]), [0; 0]);
    // One for no kind opens only by hand, and one that is off does not open.
    assert_eq!(
        by_kind(&[kept(1, &[], true), kept(2, &[class()], false)]),
        [0; 0]
    );
    assert_eq!(
        by_kind(&[
            kept(1, &[class()], true),
            kept(2, &[content(), single()], true),
        ]),
        [2]
    );
    // Equal: every field, and which they are.
    let equal = [
        kept(1, &[class()], true),
        kept(2, &[single()], true),
        kept(3, &[content()], false),
    ];
    assert!(matches!(lens_by_kind(&equal, &text()), FormLens::Tied(_)));
    assert_eq!(by_kind(&equal), [1, 2]);
}

#[test]
fn what_was_chosen_goes_before_the_kind_while_it_is_on() {
    let class = TemplateUse::Class("Text".to_owned());
    let templates = [
        kept(1, &[class], true),
        kept(2, &[], true),
        kept(3, &[], false),
    ];
    let chosen = |choice| drawn(&lens(&templates, choice, &text()));
    let template = |id| Some(FormChoice::Template(FormTemplateId(id)));
    assert_eq!(chosen(None), [1]);
    assert_eq!(chosen(template(2)), [2]);
    assert_eq!(chosen(Some(FormChoice::Complete)), [0; 0]);
    // Off, or gone: by the kind again.
    assert_eq!(chosen(template(3)), [1]);
    assert_eq!(chosen(template(9)), [1]);
}

/// The boundary (item 12): what maps MARC and writes RDF does not know the templates.
#[test]
fn marc_and_rdf_do_not_depend_on_the_templates() {
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut left = vec![source.join("marc_mapping"), source.join("rdf")];
    let mut read = 0;
    while let Some(folder) = left.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                left.push(path);
            } else if path.extension().is_some_and(|kind| kind == "rs") {
                let text = std::fs::read_to_string(&path).unwrap();
                assert!(!text.contains("form_template"), "{}", path.display());
                read += 1;
            }
        }
    }
    assert!(read > 20, "{read} files");
}
