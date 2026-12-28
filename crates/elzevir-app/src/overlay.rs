// SPDX-License-Identifier: GPL-3.0-or-later
//! What a stored record becomes when an arriving one replaces it and the library keeps some
//! fields (docs/specs/catalog/record-matching.md, items 18 to 25).
//!
//! Koha: `Koha::MarcOverlayRules::merge_records`, by groups of fields and not by tags.

use elzevir_domain::overlay::{OTHER, Overlay, OverlayRules, group_of};
use elzevir_domain::statement::Description;

use crate::catalog::{NewContribution, NewIdentifier, NewInstance, NewRecord, NewSubject};
use crate::listing::sort_key;

/// The description to store: `arriving` where a field is replaced, and what `rules` keeps of
/// `stored`. The Items, the source record and what the import carries are always those of
/// `arriving`.
#[must_use]
pub fn overlaid(stored: &NewRecord, arriving: &NewRecord, rules: OverlayRules) -> NewRecord {
    let mut record = NewRecord {
        work_description: described(&stored.work_description, &arriving.work_description, rules),
        summary: rules
            .of("summary")
            .one(stored.summary.as_ref(), arriving.summary.as_ref()),
        audience: rules
            .of("audience")
            .one(stored.audience.as_ref(), arriving.audience.as_ref()),
        languages: rules
            .of("language")
            .many(&stored.languages, &arriving.languages, PartialEq::eq),
        contributions: contributions(stored, arriving, rules),
        subjects: rules
            .of("subject")
            .many(&stored.subjects, &arriving.subjects, same_subject),
        instance: instance(&stored.instance, &arriving.instance, rules),
        ..arriving.clone()
    };
    if keeps_title(rules) {
        record.work_title.clone_from(&stored.work_title);
    }
    // A number means nothing without its scheme, so both go together.
    let kept = |record: &NewRecord| {
        let number = record.classification.clone();
        number.map(|number| (number, record.classification_scheme.clone()))
    };
    let classification = rules
        .of("classification")
        .one(kept(stored).as_ref(), kept(arriving).as_ref());
    let (number, scheme) = classification.unzip();
    record.classification = number;
    record.classification_scheme = scheme.flatten();
    record
}

/// Whether the stored titles stay: a record always has one, so a rule that fills or joins
/// keeps them too.
#[must_use]
pub fn keeps_title(rules: OverlayRules) -> bool {
    rules
        .of("title")
        .one(Some(&true), Some(&false))
        .unwrap_or_default()
}

/// The publication statement and the other fields of the Instance.
fn instance(stored: &NewInstance, arriving: &NewInstance, rules: OverlayRules) -> NewInstance {
    let mut kept = NewInstance {
        description: described(&stored.description, &arriving.description, rules),
        edition: rules
            .of("edition")
            .one(stored.edition.as_ref(), arriving.edition.as_ref()),
        extent: rules
            .of("extent")
            .one(stored.extent.as_ref(), arriving.extent.as_ref()),
        series: rules
            .of("series")
            .one(stored.series.as_ref(), arriving.series.as_ref()),
        identifiers: rules.of("identifiers").many(
            &stored.identifiers,
            &arriving.identifiers,
            same_identifier,
        ),
        notes: rules
            .of("note")
            .many(&stored.notes, &arriving.notes, |there, new| {
                there.kind == new.kind && there.text == new.text
            }),
        ..arriving.clone()
    };
    if keeps_title(rules) {
        kept.title.clone_from(&stored.title);
    }
    // Place, publisher and date are one statement: half of each record would be a
    // publication that never was.
    let publication = |of: &NewInstance| {
        let parts = [&of.place, &of.publisher, &of.date].map(Clone::clone);
        parts.iter().any(Option::is_some).then_some(parts)
    };
    let [place, publisher, date] = rules
        .of("publication")
        .one(publication(stored).as_ref(), publication(arriving).as_ref())
        .unwrap_or_default();
    kept.place = place;
    kept.publisher = publisher;
    kept.date = date;
    kept
}

/// The contributions. One that joins a Work with a main entry is not another main entry.
fn contributions(
    stored: &NewRecord,
    arriving: &NewRecord,
    rules: OverlayRules,
) -> Vec<NewContribution> {
    let mut joined = rules.of("contribution").many(
        &stored.contributions,
        &arriving.contributions,
        |there, new| {
            there.kind == new.kind
                && there.role == new.role
                && sort_key(&there.heading) == sort_key(&new.heading)
        },
    );
    if rules.of("contribution") != Overlay::Join {
        return joined;
    }
    let mut primary = false;
    for contribution in &mut joined {
        contribution.primary &= !primary;
        primary |= contribution.primary;
    }
    joined
}

fn same_subject(there: &NewSubject, new: &NewSubject) -> bool {
    there.kind == new.kind
        && there.thesaurus == new.thesaurus
        && sort_key(&there.heading) == sort_key(&new.heading)
}

/// The same number, whatever its hyphens and spaces.
fn same_identifier(there: &NewIdentifier, new: &NewIdentifier) -> bool {
    let bare = |value: &str| -> String {
        value
            .chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_uppercase)
            .collect()
    };
    there.kind == new.kind && bare(&there.value) == bare(&new.value)
}

/// The statements, property by property in the order the stored record has them and then the
/// arriving one, and the classes, which are of the last group and are not mixed: a record
/// that is of one form does not become of two.
fn described(stored: &Description, arriving: &Description, rules: OverlayRules) -> Description {
    if rules.replaces_all() {
        return arriving.clone();
    }
    let classes = |of: &Description| (!of.classes.is_empty()).then(|| of.classes.clone());
    let mut properties: Vec<&str> = Vec::new();
    for statement in stored.statements.iter().chain(&arriving.statements) {
        if !properties.contains(&statement.property.as_str()) {
            properties.push(&statement.property);
        }
    }
    let of = |description: &Description, property: &str| -> Vec<_> {
        let statements = description.statements.iter();
        statements
            .filter(|statement| statement.property == property)
            .cloned()
            .collect()
    };
    Description {
        classes: rules
            .of(OTHER)
            .one(classes(stored).as_ref(), classes(arriving).as_ref())
            .unwrap_or_default(),
        statements: properties
            .into_iter()
            .flat_map(|property| {
                rules.of(group_of(property)).many(
                    &of(stored, property),
                    &of(arriving, property),
                    PartialEq::eq,
                )
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use elzevir_domain::catalog::{AgentKind, IdentifierKind};
    use elzevir_domain::overlay::FieldGroups;
    use elzevir_domain::statement::{Statement, Value};

    use super::*;

    fn statement(property: &str, text: &str) -> Statement {
        Statement {
            property: property.to_owned(),
            value: Value::Literal {
                text: text.to_owned(),
                language: None,
            },
        }
    }

    fn author(heading: &str, primary: bool) -> NewContribution {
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

    fn isbn(value: &str) -> NewIdentifier {
        NewIdentifier {
            kind: IdentifierKind::Isbn,
            value: value.to_owned(),
            qualifier: None,
        }
    }

    fn stored() -> NewRecord {
        let mut record = NewRecord {
            work_title: "Ours".to_owned(),
            classification: Some("869.93".to_owned()),
            summary: Some("Our summary".to_owned()),
            languages: vec!["por".to_owned()],
            contributions: vec![author("Assis, Machado de", true)],
            ..NewRecord::default()
        };
        record.instance.title = "Ours, printed".to_owned();
        record.instance.place = Some("Rio de Janeiro".to_owned());
        record.instance.identifiers = vec![isbn("978-85-0000-000-1")];
        record.instance.description.classes = vec!["Print".to_owned()];
        record.instance.description.statements = vec![
            statement("genreForm", "Novel"),
            statement("dimensions", "21 cm"),
        ];
        record
    }

    fn arriving() -> NewRecord {
        let mut record = NewRecord {
            work_title: "Theirs".to_owned(),
            classification: Some("B869".to_owned()),
            classification_scheme: Some("ddc".to_owned()),
            contributions: vec![
                author("ASSIS, Machado de.", true),
                author("Silva, Ana", true),
            ],
            ..NewRecord::default()
        };
        record.instance.title = "Theirs, printed".to_owned();
        record.instance.publisher = Some("Garnier".to_owned());
        record.instance.date = Some("1899".to_owned());
        record.instance.identifiers = vec![isbn("9788500000001"), isbn("9788500000018")];
        record.instance.description.classes = vec!["Electronic".to_owned()];
        record.instance.description.statements = vec![
            statement("genreForm", "Fiction"),
            statement("issuance", "mono"),
        ];
        record
    }

    fn all(groups: impl Fn(&mut OverlayRules, FieldGroups)) -> OverlayRules {
        let mut rules = OverlayRules::default();
        groups(&mut rules, FieldGroups::pick(|_| true));
        rules
    }

    #[test]
    fn without_a_rule_the_arriving_record_is_taken_whole() {
        let record = overlaid(&stored(), &arriving(), OverlayRules::default());
        assert_eq!(record, arriving());
    }

    #[test]
    fn a_protected_record_does_not_change() {
        let rules = all(|rules, groups| rules.protected = groups);
        assert_eq!(overlaid(&stored(), &arriving(), rules), stored());
    }

    #[test]
    fn what_is_missing_is_filled_and_nothing_else() {
        let rules = all(|rules, groups| rules.fills = groups);
        let mut ours = stored();
        ours.classification = None;
        ours.instance.edition = None;
        let mut theirs = arriving();
        theirs.instance.edition = Some("2nd ed.".to_owned());
        let record = overlaid(&ours, &theirs, rules);
        assert_eq!(record.work_title, "Ours");
        assert_eq!(record.classification.as_deref(), Some("B869"));
        assert_eq!(record.classification_scheme.as_deref(), Some("ddc"));
        assert_eq!(record.instance.edition.as_deref(), Some("2nd ed."));
        assert_eq!(record.summary.as_deref(), Some("Our summary"));
        // The publication has a place, so it is not mended with a publisher from elsewhere.
        assert_eq!(record.instance.place.as_deref(), Some("Rio de Janeiro"));
        assert_eq!(record.instance.publisher, None);
        assert_eq!(record.contributions, ours.contributions);
    }

    #[test]
    fn what_joins_is_not_repeated() {
        let rules = all(|rules, groups| rules.joins = groups);
        let record = overlaid(&stored(), &arriving(), rules);
        // The same person written otherwise is not a second one, and a Work has one main entry.
        assert_eq!(
            record.contributions,
            [
                author("Assis, Machado de", true),
                author("Silva, Ana", false)
            ]
        );
        assert_eq!(
            record.instance.identifiers,
            [isbn("978-85-0000-000-1"), isbn("9788500000018")]
        );
        assert_eq!(record.instance.description.classes, ["Print"]);
        assert_eq!(
            record.instance.description.statements,
            [
                statement("genreForm", "Novel"),
                statement("genreForm", "Fiction"),
                statement("dimensions", "21 cm"),
                statement("issuance", "mono"),
            ]
        );
    }

    #[test]
    fn a_field_is_replaced_and_never_emptied() {
        let rules = all(|rules, groups| rules.keeps_missing = groups);
        let record = overlaid(&stored(), &arriving(), rules);
        assert_eq!(record.work_title, "Theirs");
        assert_eq!(record.summary.as_deref(), Some("Our summary"));
        assert_eq!(record.languages, ["por"]);
        assert_eq!(record.contributions, arriving().contributions);
        assert_eq!(record.instance.place, None);
        assert_eq!(record.instance.publisher.as_deref(), Some("Garnier"));
        assert_eq!(
            record.instance.description.statements,
            [
                statement("genreForm", "Fiction"),
                statement("dimensions", "21 cm"),
                statement("issuance", "mono"),
            ]
        );
    }
}
