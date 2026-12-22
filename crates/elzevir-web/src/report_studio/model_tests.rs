// SPDX-License-Identifier: GPL-3.0-or-later
//! Every name the report model shows exists, and tells its field from the others, in both
//! languages (docs/specs/operations/reports.md, "Report model").

use std::collections::BTreeSet;

use elzevir_app::reports::model::EntityId;
use elzevir_web_templates::I18n;

#[test]
fn every_name_of_the_model_is_written_and_distinct_in_both_languages() {
    for texts in [I18n::english().unwrap(), I18n::portuguese().unwrap()] {
        let mut entities = BTreeSet::new();
        for id in EntityId::ALL {
            let entity = id.entity();
            assert!(texts.has(entity.label), "{}", entity.label);
            assert!(entities.insert(texts.get(entity.label)), "{}", entity.label);
            let mut names = BTreeSet::new();
            let labels = (entity.fields.iter().map(|field| field.label))
                .chain(entity.relations.iter().map(|relation| relation.label))
                .chain(entity.many.iter().map(|many| many.label));
            for label in labels {
                assert!(texts.has(label), "{}: {label}", entity.name);
                let name = texts.get(label);
                assert!(
                    names.insert(name.clone()),
                    "{}: {name} names two fields",
                    entity.name
                );
            }
        }
    }
}
