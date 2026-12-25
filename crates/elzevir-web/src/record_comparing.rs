// SPDX-License-Identifier: GPL-3.0-or-later
//! Two Hubs, two Works or two Instances side by side, property by property, before a merge
//! (docs/specs/catalog/record-merge.md, items 27 to 29).

use elzevir_app::entity_image::{HubImage, InstanceImage, WorkImage};
use elzevir_app::record_merge::{Compared, Pair, conflicts, work_conflicts};
use elzevir_data::bibframe;
use elzevir_domain::catalog::NoteKind;
use elzevir_domain::statement::{Description, EntityKind, EntityRef, Statement, Value};
use elzevir_web_templates::{ComparedRow, ComparedValue, FieldValue, I18n};
use serde::Serialize;

use crate::block_deletion::number_text;
use crate::concepts;
use crate::record_fields::{identifier_key, joined, note_key, plain, relation_key, subject_key};

/// What one block says of one property.
#[derive(Debug, Clone)]
struct Line {
    /// The part's name in the command, when it holds one value: two different ones are a
    /// choice of the person.
    part: Option<&'static str>,
    label: String,
    values: Vec<FieldValue>,
}

/// The texts of the screen and the titles of the blocks the two name.
pub(crate) struct Names<'a> {
    pub(crate) t: &'a I18n,
    pub(crate) titles: &'a [(EntityRef, String)],
}

impl Names<'_> {
    /// The title of a block, or its number when it has none.
    fn of(&self, block: EntityRef) -> String {
        self.titles
            .iter()
            .find(|(named, title)| *named == block && !title.is_empty())
            .map_or_else(|| number_text(self.t, block), |(_, title)| title.clone())
    }

    fn line(
        &self,
        part: &'static str,
        key: &str,
        value: impl IntoIterator<Item = FieldValue>,
    ) -> Line {
        Line {
            part: Some(part),
            label: self.t.get(key),
            values: value.into_iter().collect(),
        }
    }

    fn list(&self, key: &str, values: impl IntoIterator<Item = FieldValue>) -> Line {
        Line {
            part: None,
            label: self.t.get(key),
            values: values.into_iter().collect(),
        }
    }

    /// The classes, and one line for each property with a statement, in the order said.
    fn description(&self, classes_key: &str, description: &Description) -> Vec<Line> {
        let classes = description.classes.iter().map(|name| {
            let label = bibframe::class(name).map_or(name.as_str(), |class| class.label);
            plain(&self.t.ontology(name, label))
        });
        let mut lines = vec![self.list(classes_key, classes)];
        for statement in &description.statements {
            let label = self.property(&statement.property);
            let value = self.said(statement);
            match lines.iter_mut().find(|line| line.label == label) {
                Some(line) => line.values.push(value),
                None => lines.push(Line {
                    part: None,
                    label,
                    values: vec![value],
                }),
            }
        }
        lines
    }

    pub(crate) fn property(&self, name: &str) -> String {
        let label = bibframe::property(name).map_or(name, |property| property.label);
        self.t.ontology(name, label)
    }

    /// The value of a statement in one line, with what is said of it after it.
    pub(crate) fn said(&self, statement: &Statement) -> FieldValue {
        match &statement.value {
            Value::Literal { text, language } => FieldValue {
                text: text.clone(),
                qualifier: language.clone(),
            },
            Value::Concept { scheme, code } => plain(
                &concepts::name(self.t, scheme, code)
                    .unwrap_or_else(|| concepts::stored(self.t, &format!("{scheme}/{code}"))),
            ),
            Value::Entity(named) => plain(&self.of(*named)),
            Value::Iri(iri) => plain(iri),
            Value::Resource(resource) => {
                let inner = joined(resource.statements.iter().map(|statement| {
                    let value = self.said(statement);
                    let value = joined([Some(value.text), value.qualifier].into_iter().flatten());
                    format!(
                        "{}: {}",
                        self.property(&statement.property),
                        value.unwrap_or_default()
                    )
                }));
                FieldValue {
                    text: resource.label.clone().unwrap_or_else(|| {
                        let class = &resource.class;
                        let label =
                            bibframe::class(class).map_or(class.as_str(), |class| class.label);
                        self.t.ontology(class, label)
                    }),
                    qualifier: inner,
                }
            }
        }
    }

    fn instance(&self, image: &InstanceImage) -> Vec<Line> {
        let one =
            |part, key, value: &Option<String>| self.line(part, key, value.as_deref().map(plain));
        let hidden = self.t.get(if image.opac_hidden {
            "staff-fields-opac-hidden-yes"
        } else {
            "merge-record-no"
        });
        let mut lines = vec![
            self.line("title", "staff-fields-title", [plain(&image.title)]),
            one("edition", "staff-fields-edition", &image.edition),
            one("place", "staff-fields-place", &image.place),
            one("publisher", "staff-fields-publisher", &image.publisher),
            one("date", "staff-fields-date", &image.date),
            one("extent", "staff-fields-extent", &image.extent),
            one("series", "staff-fields-series", &image.series),
            self.line("opac_hidden", "staff-fields-opac-hidden", [plain(&hidden)]),
            self.list(
                "staff-fields-identifiers",
                image.identifiers.iter().map(|identifier| FieldValue {
                    text: identifier.value.clone(),
                    qualifier: Some(self.t.get(identifier_key(identifier.kind))),
                }),
            ),
        ];
        lines.extend(NoteKind::ALL.iter().map(|kind| {
            let of_kind = image.notes.iter().filter(|note| note.kind == *kind);
            self.list(note_key(*kind), of_kind.map(|note| plain(&note.text)))
        }));
        lines.extend(self.description("staff-fields-instance-classes", &image.description));
        lines
    }

    fn work(&self, image: &WorkImage) -> Vec<Line> {
        let one =
            |part, key, value: &Option<String>| self.line(part, key, value.as_deref().map(plain));
        let main = image.contributions.iter().find(|has| has.primary);
        let mut lines = vec![
            self.line(
                "title",
                "staff-fields-preferred-title",
                [plain(&image.title)],
            ),
            self.line(
                "hub",
                "staff-column-hub",
                // Two Hubs may have one title: the number tells them apart.
                image.hub.map(|hub| {
                    let block = EntityRef {
                        entity: EntityKind::Hub,
                        id: hub.0,
                    };
                    FieldValue {
                        text: self.of(block),
                        qualifier: Some(number_text(self.t, block)),
                    }
                }),
            ),
            self.line(
                "main_contribution",
                "merge-record-main",
                main.map(|has| plain(&has.agent.heading)),
            ),
            self.line(
                "classification",
                "staff-fields-classification",
                image.classification.as_ref().map(|number| FieldValue {
                    text: number.clone(),
                    qualifier: image.classification_scheme.clone(),
                }),
            ),
            one("summary", "staff-fields-summary", &image.summary),
            one("audience", "staff-fields-audience", &image.audience),
            self.list(
                "staff-fields-contributions",
                image.contributions.iter().map(|has| FieldValue {
                    text: has.agent.heading.clone(),
                    qualifier: has
                        .role_term
                        .as_deref()
                        .or(has.role.as_deref())
                        .map(|role| concepts::relator(self.t, role)),
                }),
            ),
            self.list(
                "staff-fields-languages",
                image
                    .languages
                    .iter()
                    .map(|code| plain(&concepts::language(self.t, code))),
            ),
            self.list(
                "staff-fields-subjects",
                image.subjects.iter().map(|subject| FieldValue {
                    text: subject.heading.clone(),
                    qualifier: joined(
                        [
                            Some(self.t.get(subject_key(subject.kind))),
                            subject.thesaurus.clone(),
                        ]
                        .into_iter()
                        .flatten(),
                    ),
                }),
            ),
            self.list(
                "staff-fields-relations",
                image.relations.iter().map(|relation| FieldValue {
                    text: self.of(EntityRef {
                        entity: EntityKind::Work,
                        id: relation.work.0,
                    }),
                    qualifier: Some(self.t.get(relation_key(relation.kind))),
                }),
            ),
        ];
        lines.extend(self.description("staff-fields-work-classes", &image.description));
        lines
    }

    fn hub(&self, image: &HubImage) -> Vec<Line> {
        let mut lines = vec![self.line("title", "staff-fields-title", [plain(&image.title)])];
        lines.extend(self.description("merge-record-hub-classes", &image.description));
        lines
    }
}

/// Every property either of the two has a value for, in the order of the form, with whether
/// the person has to choose and what the one that stays gains.
pub(crate) fn rows(names: &Names<'_>, pair: &Pair) -> Vec<ComparedRow> {
    fn of<Image>(
        pair: &Compared<Image>,
        choices: &[String],
        lines: impl Fn(&Image) -> Vec<Line>,
    ) -> Vec<ComparedRow> {
        // More than one record holds cannot be merged: then only what each says shows.
        let merged = pair.merged.as_ref().unwrap_or(&pair.kept);
        let (kept, absorbed) = (lines(&pair.kept), lines(&pair.absorbed));
        compared(choices, kept, absorbed, &lines(merged))
    }
    match pair {
        Pair::Instances(pair) => {
            let choices = parts(&conflicts(&pair.kept, &pair.absorbed));
            of(pair, &choices, |image| names.instance(image))
        }
        Pair::Works(pair) => {
            let choices = parts(&work_conflicts(&pair.kept, &pair.absorbed));
            of(pair, &choices, |image| names.work(image))
        }
        Pair::Hubs(pair) => {
            let differ = pair.kept.title != pair.absorbed.title;
            let choices = differ.then(|| "title".to_owned());
            of(pair, choices.as_slice(), |image| names.hub(image))
        }
    }
}

/// The parts in conflict, by the name the command takes.
pub(crate) fn parts(parts: &[impl Serialize]) -> Vec<String> {
    parts
        .iter()
        .filter_map(|part| match serde_json::to_value(part) {
            Ok(serde_json::Value::String(name)) => Some(name),
            _ => None,
        })
        .collect()
}

fn compared(
    choices: &[String],
    kept: Vec<Line>,
    absorbed: Vec<Line>,
    merged: &[Line],
) -> Vec<ComparedRow> {
    // Each line of the one that stays, with what the other says of the same property.
    let mut rows: Vec<(Line, Vec<FieldValue>)> =
        kept.into_iter().map(|line| (line, Vec::new())).collect();
    for mut line in absorbed {
        if let Some((_, theirs)) = rows.iter_mut().find(|(ours, _)| ours.label == line.label) {
            theirs.extend(line.values);
        } else {
            let theirs = std::mem::take(&mut line.values);
            rows.push((line, theirs));
        }
    }
    rows.into_iter()
        .filter(|(ours, theirs)| !(ours.values.is_empty() && theirs.is_empty()))
        .map(|(ours, theirs)| {
            let after: Vec<&FieldValue> = merged
                .iter()
                .filter(|line| line.label == ours.label)
                .flat_map(|line| &line.values)
                .collect();
            let absorbed = theirs
                .into_iter()
                .map(|value| ComparedValue {
                    added: after.contains(&&value) && !ours.values.contains(&value),
                    value,
                })
                .collect();
            ComparedRow {
                choice: ours
                    .part
                    .filter(|part| choices.iter().any(|choice| choice == part)),
                label: ours.label,
                kept: ours.values,
                absorbed,
            }
        })
        .collect()
}
