// SPDX-License-Identifier: GPL-3.0-or-later
//! A Hub whose Works are volumes of a series turned into a `bf:Series`
//! (docs/specs/catalog/series.md).

use elzevir_domain::catalog::{HubId, WorkId};
use elzevir_domain::statement::{Resource, Statement, Value};
use serde::{Deserialize, Serialize};

use crate::editing::FieldError;
use crate::listing::sort_key;

/// Most characters of a series title (item 8).
pub const MAX_SERIES_TITLE: usize = 2000;

/// Most characters of a number in the series (item 8).
pub const MAX_ENUMERATION: usize = 64;

/// `catalog.hub_to_series`: the Hub, read at `version`, becomes a series of its Works
/// (item 7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HubToSeries {
    /// The Hub.
    pub hub: HubId,
    /// Its `row_version` when the dialog read it.
    pub version: i64,
    /// The series' collective title.
    pub title: String,
    /// Every Work of the Hub, with its number in the series.
    pub volumes: Vec<SeriesVolume>,
}

/// A Work of the Hub and its number in the series.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeriesVolume {
    /// The Work.
    pub work: WorkId,
    /// Its `row_version` when the dialog read it.
    pub version: i64,
    /// Its number in the series (`bf:seriesEnumeration`), if known.
    pub enumeration: Option<String>,
}

/// A Hub as the series dialog shows it (item 5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeriesHub {
    /// The Hub.
    pub hub: HubId,
    /// Its `row_version`.
    pub version: i64,
    /// Its title.
    pub title: String,
    /// Its Works, in the order the family lists them.
    pub works: Vec<SeriesWork>,
}

/// A Work of the Hub in the series dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeriesWork {
    /// The Work.
    pub work: WorkId,
    /// Its `row_version`.
    pub version: i64,
    /// Its preferred title.
    pub title: String,
}

/// Trims the title and the numbers, drops empty numbers, and checks the limits of item 8;
/// every error at once.
///
/// # Errors
///
/// The fields that cannot be stored.
pub fn validate(change: &mut HubToSeries) -> Result<(), Vec<FieldError>> {
    let mut errors = Vec::new();
    change.title = change.title.trim().to_owned();
    if change.title.is_empty() {
        errors.push(FieldError {
            field: "title",
            message_key: "series-error-title",
        });
    } else if change.title.chars().count() > MAX_SERIES_TITLE {
        errors.push(FieldError {
            field: "title",
            message_key: "series-error-title-long",
        });
    }
    for volume in &mut change.volumes {
        volume.enumeration = volume
            .enumeration
            .as_deref()
            .map(str::trim)
            .filter(|number| !number.is_empty())
            .map(str::to_owned);
        if volume
            .enumeration
            .as_deref()
            .is_some_and(|number| number.chars().count() > MAX_ENUMERATION)
            && errors.iter().all(|error| error.field != "volumes")
        {
            errors.push(FieldError {
                field: "volumes",
                message_key: "series-error-number",
            });
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// The Work's relation to the series (item 2): a `bf:Relation` of relationship `series`
/// to a `bf:Series` with the title, and the number as `bf:seriesEnumeration`.
#[must_use]
pub fn series_relation(title: &str, enumeration: Option<&str>) -> Statement {
    let series = Resource {
        class: "Series".to_owned(),
        label: None,
        statements: vec![resource(
            "title",
            Resource {
                class: "Title".to_owned(),
                label: None,
                statements: vec![literal("mainTitle", title)],
            },
        )],
    };
    let mut statements = vec![
        Statement {
            property: "relationship".to_owned(),
            value: Value::Concept {
                scheme: "relationship".to_owned(),
                code: "series".to_owned(),
            },
        },
        resource("associatedResource", series),
    ];
    statements.extend(enumeration.map(|number| literal("seriesEnumeration", number)));
    resource(
        "relation",
        Resource {
            class: "Relation".to_owned(),
            label: None,
            statements,
        },
    )
}

fn resource(property: &str, value: Resource) -> Statement {
    Statement {
        property: property.to_owned(),
        value: Value::Resource(value),
    }
}

fn literal(property: &str, text: &str) -> Statement {
    Statement {
        property: property.to_owned(),
        value: Value::Literal {
            text: text.to_owned(),
            language: None,
        },
    }
}

/// The series title the dialog suggests (item 5): the part before ` : ` that every title
/// shares, if they all have the same one.
#[must_use]
pub fn suggested_title<'a>(titles: impl IntoIterator<Item = &'a str>) -> Option<String> {
    let mut shared: Option<&str> = None;
    for title in titles {
        let (head, _) = title.split_once(" : ")?;
        let head = head.trim();
        match shared {
            None => shared = Some(head),
            Some(seen) if sort_key(seen) == sort_key(head) => {}
            Some(_) => return None,
        }
    }
    shared.filter(|head| !head.is_empty()).map(str::to_owned)
}

/// Whether two Works of a Hub share a language and have different titles (item 4): then
/// they are not expressions of one Work.
#[must_use]
pub fn looks_like_series<'a>(works: impl IntoIterator<Item = (&'a str, &'a [String])>) -> bool {
    let works: Vec<(String, &[String])> = works
        .into_iter()
        .map(|(title, languages)| (sort_key(title), languages))
        .collect();
    works.iter().enumerate().any(|(index, (title, languages))| {
        works.iter().skip(index + 1).any(|(other, others)| {
            other != title && languages.iter().any(|language| others.contains(language))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn languages(codes: &[&str]) -> Vec<String> {
        codes.iter().map(|code| (*code).to_owned()).collect()
    }

    #[test]
    fn volumes_in_one_language_look_like_a_series_and_translations_do_not() {
        let por = languages(&["por"]);
        let eng = languages(&["eng"]);
        let none = languages(&[]);
        assert!(looks_like_series([
            ("Diário de um banana : dias de cão", por.as_slice()),
            ("Diário de um banana : Rodrick é o cara", por.as_slice()),
        ]));
        assert!(!looks_like_series([
            ("Rodrick rules", eng.as_slice()),
            ("Diário de um banana : Rodrick é o cara", por.as_slice()),
        ]));
        // The same title twice is one expression catalogued twice, not a series.
        assert!(!looks_like_series([
            ("Dom Casmurro.", por.as_slice()),
            ("dom casmurro", por.as_slice()),
        ]));
        assert!(!looks_like_series([
            ("A", none.as_slice()),
            ("B", none.as_slice()),
        ]));
    }

    #[test]
    fn the_suggested_title_is_the_shared_part_before_the_colon() {
        assert_eq!(
            suggested_title([
                "Diário de um banana : dias de cão",
                "Diário de um banana : Rodrick é o cara",
            ]),
            Some("Diário de um banana".to_owned())
        );
        assert_eq!(suggested_title(["A : b", "C : d"]), None);
        assert_eq!(suggested_title(["A : b", "A"]), None);
    }

    #[test]
    fn the_title_and_the_numbers_are_trimmed_and_checked() {
        let mut change = HubToSeries {
            hub: HubId(1),
            version: 1,
            title: "  Diário de um banana ".to_owned(),
            volumes: vec![
                SeriesVolume {
                    work: WorkId(1),
                    version: 1,
                    enumeration: Some(" 2 ".to_owned()),
                },
                SeriesVolume {
                    work: WorkId(2),
                    version: 1,
                    enumeration: Some("  ".to_owned()),
                },
            ],
        };
        validate(&mut change).unwrap();
        assert_eq!(change.title, "Diário de um banana");
        assert_eq!(change.volumes[0].enumeration.as_deref(), Some("2"));
        assert_eq!(change.volumes[1].enumeration, None);

        change.title = " ".to_owned();
        change.volumes[0].enumeration = Some("9".repeat(65));
        let errors = validate(&mut change).unwrap_err();
        assert_eq!(
            errors.iter().map(|e| e.message_key).collect::<Vec<_>>(),
            vec!["series-error-title", "series-error-number"]
        );
    }

    #[test]
    fn the_relation_names_a_series_and_its_number() {
        let relation = series_relation("Diário de um banana", Some("2"));
        assert_eq!(relation.property, "relation");
        let Value::Resource(relation) = relation.value else {
            panic!("a resource");
        };
        assert_eq!(relation.class, "Relation");
        assert!(relation.statements.iter().any(|s| matches!(&s.value,
            Value::Resource(series) if s.property == "associatedResource" && series.class == "Series")));
        assert!(
            relation
                .statements
                .iter()
                .any(|s| s.property == "seriesEnumeration")
        );
    }
}
