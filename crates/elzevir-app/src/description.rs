// SPDX-License-Identifier: GPL-3.0-or-later
//! Helpers over descriptions (docs/specs/catalog/complete-bibframe.md): the description a
//! new family starts with, and the texts that search and display read from statements.

use elzevir_domain::statement::{Description, Statement, Value};

/// The Work and Instance a new family starts with, as most do: a printed book, that is a
/// monographic text Work with `txt` content and a `bf:Print` Instance. The cataloguer
/// changes what differs (bibframe-completo.md, item 14a).
#[must_use]
pub fn printed_book() -> (Description, Description) {
    (
        Description {
            classes: vec!["Text".to_owned(), "Monograph".to_owned()],
            statements: vec![concept("content", "contentTypes", "txt")],
        },
        Description {
            classes: vec!["Print".to_owned()],
            statements: Vec::new(),
        },
    )
}

/// A statement whose value is a Library of Congress concept.
#[must_use]
pub fn concept(property: &str, scheme: &str, code: &str) -> Statement {
    Statement {
        property: property.to_owned(),
        value: Value::Concept {
            scheme: scheme.to_owned(),
            code: code.to_owned(),
        },
    }
}

/// The other titles of `descriptions`, in order, each as its main title and subtitle joined
/// as on the title page, for search and display (bibframe-completo.md, item 29, part 5a).
#[must_use]
pub fn other_titles(descriptions: &[&Description]) -> Vec<String> {
    descriptions
        .iter()
        .flat_map(|description| &description.statements)
        .filter(|statement| elzevir_domain::statement::is_other_title(statement))
        .filter_map(|statement| match &statement.value {
            Value::Resource(title) => {
                let part = |property: &str| {
                    title.statements.iter().find_map(|s| match &s.value {
                        Value::Literal { text, .. } if s.property == property => {
                            Some(text.as_str())
                        }
                        _ => None,
                    })
                };
                let main = part("mainTitle")?;
                Some(match part("subtitle") {
                    Some(subtitle) => format!("{main} : {subtitle}"),
                    None => main.to_owned(),
                })
            }
            _ => None,
        })
        .collect()
}

/// The titles of the series the Work belongs to, in order, for search
/// (docs/specs/catalog/advanced-search.md, item 21): each `bf:relation` whose
/// `bf:relationship` is `series` gives its associated resource's main title, followed by its
/// part numbers and part names. A relation without a main title gives nothing.
#[must_use]
pub fn series_titles(work: &Description) -> Vec<String> {
    work.statements
        .iter()
        .filter(|statement| statement.property == "relation")
        .filter_map(|statement| match &statement.value {
            Value::Resource(relation) if is_series_relation(relation) => {
                relation.statements.iter().find_map(|s| match &s.value {
                    Value::Resource(series) if s.property == "associatedResource" => {
                        resource_title(series)
                    }
                    _ => None,
                })
            }
            _ => None,
        })
        .collect()
}

fn is_series_relation(relation: &elzevir_domain::statement::Resource) -> bool {
    relation.statements.iter().any(|s| {
        s.property == "relationship"
            && matches!(&s.value, Value::Concept { code, .. } if code == "series")
    })
}

/// A resource's first `bf:title`: its main title, then its part numbers and part names.
fn resource_title(resource: &elzevir_domain::statement::Resource) -> Option<String> {
    whole_title(&resource.statements)
}

/// The first `bf:title` among `statements`, as [`resource_title`] writes it: volumes of a
/// set have one main title, and only this tells them apart.
#[must_use]
pub fn whole_title(statements: &[Statement]) -> Option<String> {
    let title = statements.iter().find_map(|s| match &s.value {
        Value::Resource(title) if s.property == "title" => Some(title),
        _ => None,
    })?;
    let parts = |property: &'static str| {
        title.statements.iter().filter_map(move |s| match &s.value {
            Value::Literal { text, .. } if s.property == property => Some(text.as_str()),
            _ => None,
        })
    };
    let main = parts("mainTitle").next()?;
    let mut whole = main.to_owned();
    for part in parts("partNumber").chain(parts("partName")) {
        whole.push_str(". ");
        whole.push_str(part);
    }
    Some(whole)
}

/// The codes of the concepts of `scheme` that `work` gives as `property`, in order, each
/// once (docs/specs/catalog/advanced-search.md, items 25 and 27).
#[must_use]
pub fn concept_codes(work: &Description, property: &str, scheme: &str) -> Vec<String> {
    let mut codes: Vec<String> = Vec::new();
    for statement in &work.statements {
        if let Value::Concept { scheme: of, code } = &statement.value
            && statement.property == property
            && of == scheme
            && !codes.contains(code)
        {
            codes.push(code.clone());
        }
    }
    codes
}

/// The codes of the languages of the Work's original, in order, each once
/// (docs/specs/catalog/advanced-search.md, item 29): each `bf:language` whose
/// `bf:Language` names the part `original` gives its code.
#[must_use]
pub fn original_languages(work: &Description) -> Vec<String> {
    let mut codes: Vec<String> = Vec::new();
    for statement in &work.statements {
        let Value::Resource(language) = &statement.value else {
            continue;
        };
        if statement.property != "language" {
            continue;
        }
        let literal = |property: &str| {
            language.statements.iter().find_map(|s| match &s.value {
                Value::Literal { text, .. } if s.property == property => Some(text.as_str()),
                _ => None,
            })
        };
        if literal("part") == Some("original")
            && let Some(code) = literal("code")
            && !codes.iter().any(|known| known == code)
        {
            codes.push(code.to_owned());
        }
    }
    codes
}

/// A note with a type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypedNote {
    /// The code of its type in the `mnotetype` list; `None` for a type of its own words.
    pub kind: Option<&'static str>,
    /// What it says.
    pub text: String,
}

/// The content warnings of `descriptions`, in order (docs/specs/catalog/editing.md, item 69).
#[must_use]
pub fn content_warnings(descriptions: &[&Description]) -> Vec<String> {
    descriptions
        .iter()
        .flat_map(|description| &description.statements)
        .filter(|statement| elzevir_domain::statement::is_content_warning(statement))
        .filter_map(|statement| match &statement.value {
            Value::Resource(note) => note.label.clone(),
            _ => None,
        })
        .collect()
}

/// The typed notes of `descriptions` but the content warnings, in order, for search and display
/// (bibframe-completo.md, item 29, part 5b).
#[must_use]
pub fn typed_notes(descriptions: &[&Description]) -> Vec<TypedNote> {
    notes_with_type(descriptions, |_| true)
}

/// The typed notes of `descriptions` that `keep` takes, but the content warnings, in order.
fn notes_with_type(
    descriptions: &[&Description],
    keep: impl Fn(&Statement) -> bool,
) -> Vec<TypedNote> {
    descriptions
        .iter()
        .flat_map(|description| &description.statements)
        .filter(|statement| elzevir_domain::statement::is_typed_note(statement) && keep(statement))
        .filter(|statement| !elzevir_domain::statement::is_content_warning(statement))
        .filter_map(|statement| match &statement.value {
            Value::Resource(note) if !is_physical(note) => Some(TypedNote {
                kind: note_kind(note),
                text: note.label.clone()?,
            }),
            _ => None,
        })
        .collect()
}

/// [`typed_notes`] that the public reads: without the ones typed "internal", which are the
/// staff's (docs/specs/catalog/opac-visibility.md, item 11b).
#[must_use]
pub fn public_typed_notes(descriptions: &[&Description]) -> Vec<TypedNote> {
    notes_with_type(descriptions, |statement| {
        !elzevir_domain::item_note::is_staff_note(statement)
    })
}

/// The code of the type of `note`, by its label or as a term of the list.
fn note_kind(note: &elzevir_domain::statement::Resource) -> Option<&'static str> {
    note.statements
        .iter()
        .filter(|statement| statement.property == "noteType")
        .find_map(|statement| match &statement.value {
            Value::Literal { text, .. } => crate::marc_mapping::kind_of_label(text),
            Value::Concept { scheme, code } => elzevir_data::vocabulary::scheme(scheme)?
                .concept(code)
                .map(|concept| concept.code),
            _ => None,
        })
}

/// The labels of the Work's genres and forms (`bf:genreForm`), in order, for display
/// (bibframe-completo.md, item 17b). An LCGFT term named only by its IRI takes the
/// Library of Congress's label; any other bare IRI has none and is left out.
#[must_use]
pub fn genres(work: &Description) -> Vec<String> {
    labels(work, "genreForm")
}

/// The labels of the values of `property` in `description`, in order, for display: a
/// literal's text, a resource's label, a concept's label in its Library of Congress
/// list, an LCGFT term's label for its IRI. Anything else has no label and is left out.
#[must_use]
pub fn labels(description: &Description, property: &str) -> Vec<String> {
    description
        .statements
        .iter()
        .filter(|statement| statement.property == property)
        .filter_map(|statement| match &statement.value {
            Value::Literal { text, .. } => Some(text.clone()),
            Value::Resource(resource) => resource.label.clone(),
            Value::Concept { scheme, code } => elzevir_data::vocabulary::scheme(scheme)
                .and_then(|scheme| scheme.concept(code))
                .map(|concept| concept.label.to_owned()),
            Value::Iri(iri) => {
                elzevir_data::vocabulary::genre_form(iri).map(|term| term.label.to_owned())
            }
            Value::Entity(_) => None,
        })
        .collect()
}

/// Whether `note` is part of the physical description (physical details or accompanying
/// material), which is shown with the extent, not with the notes.
fn is_physical(note: &elzevir_domain::statement::Resource) -> bool {
    note.statements.iter().any(|s| {
        s.property == "noteType"
            && matches!(&s.value, Value::Literal { text, .. }
                if text == "physical details" || text == "accompanying material")
    })
}

/// The summaries of a Work after the first, in order (docs/specs/catalog/marc21-mapping.md,
/// section 1.3).
#[must_use]
pub fn other_summaries(work: &Description) -> Vec<String> {
    work.statements
        .iter()
        .filter(|statement| elzevir_domain::statement::is_other_summary(statement))
        .filter_map(|statement| match &statement.value {
            Value::Resource(summary) => summary.label.clone(),
            _ => None,
        })
        .collect()
}

/// The properties under "More details" on the OPAC record, in the order they show
/// (docs/specs/opac/search-and-record.md, item 7b). It is a closed list: a property that is
/// not here stays with the staff.
pub const PUBLIC_DETAILS: [&str; 30] = [
    "dissertation",
    "responsibilityStatement",
    "originDate",
    "originPlace",
    "copyrightDate",
    "frequency",
    "firstIssue",
    "lastIssue",
    "duration",
    "capture",
    "scale",
    "cartographicAttributes",
    "geographicCoverage",
    "temporalCoverage",
    "ensemble",
    "keyMode",
    "tempo",
    "musicFormat",
    "notation",
    "illustrativeContent",
    "colorContent",
    "supplementaryContent",
    "soundCharacteristic",
    "videoCharacteristic",
    "projectionCharacteristic",
    "digitalCharacteristic",
    "systemRequirement",
    "contentAccessibility",
    "awards",
    "credits",
];

/// A property of [`PUBLIC_DETAILS`] with its values, of the Work and then of the Instance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicDetail {
    /// The name of the property.
    pub property: &'static str,
    /// Each value once, in order.
    pub values: Vec<Value>,
}

/// What `descriptions` say of the properties of [`PUBLIC_DETAILS`]; one that has nothing is
/// left out.
#[must_use]
pub fn public_details(descriptions: &[&Description]) -> Vec<PublicDetail> {
    PUBLIC_DETAILS
        .iter()
        .filter_map(|property| {
            let mut values: Vec<Value> = Vec::new();
            for statement in descriptions.iter().flat_map(|of| &of.statements) {
                if statement.property == *property && !values.contains(&statement.value) {
                    values.push(statement.value.clone());
                }
            }
            (!values.is_empty()).then_some(PublicDetail { property, values })
        })
        .collect()
}

/// The words of `details` that the search reads (docs/specs/catalog/search.md, item 2a):
/// every text a value has, at any depth, without the notes that are the staff's. A term of
/// an official list has none here: its name depends on the language of the page.
#[must_use]
pub fn detail_texts(details: &[PublicDetail]) -> Vec<String> {
    let mut texts = Vec::new();
    for value in details.iter().flat_map(|detail| &detail.values) {
        push_texts(value, &mut texts);
    }
    texts
}

fn push_texts(value: &Value, texts: &mut Vec<String>) {
    match value {
        Value::Literal { text, .. } => texts.push(text.clone()),
        Value::Resource(resource) => {
            texts.extend(resource.label.clone());
            for statement in &resource.statements {
                if !elzevir_domain::item_note::is_staff_note(statement) {
                    push_texts(&statement.value, texts);
                }
            }
        }
        Value::Concept { .. } | Value::Iri(_) | Value::Entity(_) => {}
    }
}

/// The words of an edition statement or of a physical description worth searching: those of
/// three letters or more, without digits. "2. ed." and "23 cm" are in most records, and a
/// search for a volume by its number would find them all.
#[must_use]
pub fn descriptive_words(text: &str) -> Option<String> {
    let words: Vec<&str> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| word.chars().count() > 2 && word.chars().all(char::is_alphabetic))
        .collect();
    (!words.is_empty()).then(|| words.join(" "))
}

/// The physical description of an Instance as ISBD writes it: the extent, then ` : ` and
/// the physical details, ` ; ` and the dimensions, ` + ` and the accompanying material
/// (bibframe-completo.md, item 29, part 5e).
#[must_use]
pub fn physical_description(extent: Option<&str>, instance: &Description) -> Option<String> {
    let mut text = extent.unwrap_or_default().to_owned();
    let mut add = |separator: &str, part: &str| {
        if !text.is_empty() {
            text.push_str(separator);
        }
        text.push_str(part);
    };
    for part in notes_of(instance, "physical details") {
        add(" : ", part);
    }
    for statement in &instance.statements {
        if let Value::Literal { text: part, .. } = &statement.value
            && statement.property == "dimensions"
        {
            add(" ; ", part);
        }
    }
    for part in notes_of(instance, "accompanying material") {
        add(" + ", part);
    }
    (!text.is_empty()).then_some(text)
}

/// The texts of the notes of `instance` whose type is `kind`.
fn notes_of<'a>(instance: &'a Description, kind: &'a str) -> impl Iterator<Item = &'a str> {
    instance
        .statements
        .iter()
        .filter_map(move |s| match &s.value {
            Value::Resource(note)
                if s.property == "note"
                    && note.statements.iter().any(|t| {
                        t.property == "noteType"
                            && matches!(&t.value, Value::Literal { text, .. } if text == kind)
                    }) =>
            {
                note.label.as_deref()
            }
            _ => None,
        })
}

/// The longest address that becomes a link (docs/specs/opac/search-and-record.md, item
/// 23): browsers and servers commonly refuse longer ones.
pub const MAX_LINK_ADDRESS: usize = 2_048;

/// What an electronic location of an Instance points to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocationKind {
    /// The resource itself (`bf:electronicLocator` of the Instance).
    Resource,
    /// A related resource, such as a table of contents (`bf:supplementaryContent`), with
    /// its notes in order.
    Related {
        /// The texts of its notes.
        notes: Vec<String>,
    },
}

/// An electronic location of an Instance, as the OPAC shows it
/// (docs/specs/opac/search-and-record.md, item 22).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElectronicLocation {
    /// The address, as kept.
    pub address: String,
    /// What it points to.
    pub kind: LocationKind,
}

impl ElectronicLocation {
    /// Whether the address may become a link ([`is_link_address`]).
    #[must_use]
    pub fn is_link(&self) -> bool {
        is_link_address(&self.address)
    }

    /// Whether it gives online access to the resource: the resource itself, at an address
    /// that may become a link (item 24). A related resource never does.
    #[must_use]
    pub fn gives_online_access(&self) -> bool {
        self.kind == LocationKind::Resource && self.is_link()
    }
}

/// The electronic locations of an Instance's description, in order: each
/// `bf:electronicLocator`, and each `bf:supplementaryContent` that has one
/// (bibframe-completo.md, item 29, part 5e). A supplementary content without an address
/// is a coded content type, not a location, and is left out.
#[must_use]
pub fn electronic_locations(instance: &Description) -> Vec<ElectronicLocation> {
    instance
        .statements
        .iter()
        .filter_map(|statement| match (&*statement.property, &statement.value) {
            ("electronicLocator", Value::Iri(address)) => Some(ElectronicLocation {
                address: address.clone(),
                kind: LocationKind::Resource,
            }),
            ("supplementaryContent", Value::Resource(related)) => {
                let address = related.statements.iter().find_map(|inner| {
                    match (&*inner.property, &inner.value) {
                        ("electronicLocator", Value::Iri(address)) => Some(address.clone()),
                        _ => None,
                    }
                })?;
                let notes = related
                    .statements
                    .iter()
                    .filter(|inner| inner.property == "note")
                    .filter_map(|inner| match &inner.value {
                        Value::Resource(note) => note.label.clone(),
                        Value::Literal { text, .. } => Some(text.clone()),
                        _ => None,
                    })
                    .collect();
                Some(ElectronicLocation {
                    address,
                    kind: LocationKind::Related { notes },
                })
            }
            _ => None,
        })
        .collect()
}

/// Whether any of `locations` gives online access (item 24).
#[must_use]
pub fn has_online_access(locations: &[ElectronicLocation]) -> bool {
    locations
        .iter()
        .any(ElectronicLocation::gives_online_access)
}

/// Whether `address` may become a link on a public page (item 23): a web address (`http`
/// or `https`, in any case) that names a host, within [`MAX_LINK_ADDRESS`] characters,
/// without spaces, control characters or the characters that no address holds unescaped.
/// Anything else, such as a `javascript:` address typed in the staff form, stays text.
#[must_use]
pub fn is_link_address(address: &str) -> bool {
    if address.len() > MAX_LINK_ADDRESS {
        return false;
    }
    let rest = ["http://", "https://"].iter().find_map(|scheme| {
        let head = address.get(..scheme.len())?;
        head.eq_ignore_ascii_case(scheme)
            .then(|| address.get(scheme.len()..))
            .flatten()
    });
    let Some(rest) = rest else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    !host.is_empty()
        && !host.starts_with(['@', ':'])
        && !address.chars().any(|c| {
            c.is_whitespace() || c.is_control() || matches!(c, '"' | '<' | '>' | '\\' | '`' | '^')
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use elzevir_domain::statement::{EntityKind, check_description};

    /// Text at any depth is searched; a note of the staff and a term of an official list,
    /// whose name depends on the language, are not.
    #[test]
    fn the_details_give_the_search_their_texts() {
        let said = |property: &str, value: Value| Statement {
            property: property.to_owned(),
            value,
        };
        let text = |text: &str| Value::Literal {
            text: text.to_owned(),
            language: None,
        };
        let resource = |class: &str, label: Option<&str>, statements| {
            Value::Resource(elzevir_domain::statement::Resource {
                class: class.to_owned(),
                label: label.map(str::to_owned),
                statements,
            })
        };
        let internal = resource(
            "Note",
            Some("Só da equipe"),
            vec![said("noteType", text("internal"))],
        );
        let thesis = resource(
            "Dissertation",
            Some("Tese apresentada em 2009"),
            vec![
                said("degree", text("Doutorado")),
                said(
                    "grantingInstitution",
                    resource("Agent", Some("Universidade Fictícia"), Vec::new()),
                ),
                said("note", internal),
            ],
        );
        let work = Description {
            classes: vec!["Text".to_owned()],
            statements: vec![
                said("dissertation", thesis),
                said(
                    "colorContent",
                    Value::Concept {
                        scheme: "mcolor".to_owned(),
                        code: "mul".to_owned(),
                    },
                ),
                said("custodialHistory", text("Doação")),
            ],
        };
        assert_eq!(
            detail_texts(&public_details(&[&work])),
            [
                "Tese apresentada em 2009",
                "Doutorado",
                "Universidade Fictícia"
            ]
        );
        assert_eq!(
            descriptive_words("2. ed. comemorativa").as_deref(),
            Some("comemorativa")
        );
        assert_eq!(descriptive_words("2. ed., 220 p. ; 23 cm"), None);
    }

    #[test]
    fn original_languages_are_the_language_parts_named_original() {
        let part = |code: &str, part: &str| Statement {
            property: "language".to_owned(),
            value: Value::Resource(elzevir_domain::statement::Resource {
                class: "Language".to_owned(),
                label: None,
                statements: [("code", code), ("part", part)]
                    .into_iter()
                    .map(|(property, text)| Statement {
                        property: property.to_owned(),
                        value: Value::Literal {
                            text: text.to_owned(),
                            language: None,
                        },
                    })
                    .collect(),
            }),
        };
        let work = Description {
            classes: vec!["Text".to_owned()],
            statements: vec![
                part("eng", "original"),
                part("fre", "summary"),
                part("eng", "original"),
                part("ger", "original"),
            ],
        };
        assert_eq!(original_languages(&work), ["eng", "ger"]);
    }

    #[test]
    fn concept_codes_keep_one_scheme_and_property_each_once() {
        let work = Description {
            classes: vec!["Text".to_owned()],
            statements: vec![
                concept("intendedAudience", "maudience", "juv"),
                concept("supplementaryContent", "msupplcont", "index"),
                concept("intendedAudience", "maudience", "juv"),
                concept("intendedAudience", "other", "adu"),
                concept("intendedAudience", "maudience", "adu"),
            ],
        };
        assert_eq!(
            concept_codes(&work, "intendedAudience", "maudience"),
            ["juv", "adu"]
        );
        assert_eq!(
            concept_codes(&work, "supplementaryContent", "msupplcont"),
            ["index"]
        );
    }

    #[test]
    fn series_titles_come_from_series_relations_only() {
        let literal = |property: &str, text: &str| Statement {
            property: property.to_owned(),
            value: Value::Literal {
                text: text.to_owned(),
                language: None,
            },
        };
        let resource = |property: &str, class: &str, statements| Statement {
            property: property.to_owned(),
            value: Value::Resource(elzevir_domain::statement::Resource {
                class: class.to_owned(),
                label: None,
                statements,
            }),
        };
        let relation = |relationship: &str, title| {
            resource(
                "relation",
                "Relation",
                vec![
                    concept("relationship", "relationship", relationship),
                    resource(
                        "associatedResource",
                        "Series",
                        vec![resource("title", "Title", title)],
                    ),
                ],
            )
        };
        let work = Description {
            classes: vec!["Text".to_owned()],
            statements: vec![
                crate::hub_series::series_relation("Coleção Farol", Some("2")),
                relation("relatedwork", vec![literal("mainTitle", "Outra obra")]),
                relation(
                    "series",
                    vec![
                        literal("mainTitle", "Cadernos do Mar"),
                        literal("partNumber", "Série 2"),
                        literal("partName", "Ilhas"),
                    ],
                ),
                relation("series", vec![literal("partName", "Sem título")]),
            ],
        };
        assert_eq!(
            series_titles(&work),
            ["Coleção Farol", "Cadernos do Mar. Série 2. Ilhas"]
        );
    }

    #[test]
    fn the_physical_description_reads_as_isbd() {
        let note = |kind: &str, text: &str| Statement {
            property: "note".to_owned(),
            value: Value::Resource(elzevir_domain::statement::Resource {
                class: "Note".to_owned(),
                label: Some(text.to_owned()),
                statements: vec![Statement {
                    property: "noteType".to_owned(),
                    value: Value::Literal {
                        text: kind.to_owned(),
                        language: None,
                    },
                }],
            }),
        };
        let instance = Description {
            classes: Vec::new(),
            statements: vec![
                note("accompanying material", "1 CD-ROM"),
                Statement {
                    property: "dimensions".to_owned(),
                    value: Value::Literal {
                        text: "19 cm".to_owned(),
                        language: None,
                    },
                },
                note("physical details", "il."),
                note("bibliography", "Inclui bibliografia."),
            ],
        };
        assert_eq!(
            physical_description(Some("195 p."), &instance).as_deref(),
            Some("195 p. : il. ; 19 cm + 1 CD-ROM")
        );
        assert_eq!(
            typed_notes(&[&instance]),
            [TypedNote {
                kind: Some("biblio"),
                text: "Inclui bibliografia.".to_owned(),
            }]
        );
        assert_eq!(physical_description(None, &Description::default()), None);
    }

    #[test]
    fn the_genres_are_their_labels_and_an_unlabelled_iri_is_left_out() {
        let genre = |value: Value| Statement {
            property: "genreForm".to_owned(),
            value,
        };
        let work = Description {
            classes: Vec::new(),
            statements: vec![
                genre(Value::Resource(elzevir_domain::statement::Resource {
                    class: "GenreForm".to_owned(),
                    label: Some("Romances".to_owned()),
                    statements: Vec::new(),
                })),
                genre(Value::Iri(
                    "http://id.loc.gov/authorities/genreForms/gf2014026339".to_owned(),
                )),
                genre(Value::Literal {
                    text: "Contos".to_owned(),
                    language: None,
                }),
                genre(Value::Iri("https://example.org/genres/1".to_owned())),
            ],
        };
        assert_eq!(genres(&work), ["Romances", "Fiction", "Contos"]);
    }

    #[test]
    fn a_new_family_starts_as_a_valid_printed_book() {
        let (work, instance) = printed_book();
        check_description(EntityKind::Work, &work).unwrap();
        check_description(EntityKind::Instance, &instance).unwrap();
    }

    fn iri(property: &str, address: &str) -> Statement {
        Statement {
            property: property.to_owned(),
            value: Value::Iri(address.to_owned()),
        }
    }

    fn note(text: &str) -> Statement {
        Statement {
            property: "note".to_owned(),
            value: Value::Resource(elzevir_domain::statement::Resource {
                class: "Note".to_owned(),
                label: Some(text.to_owned()),
                statements: Vec::new(),
            }),
        }
    }

    fn related(statements: Vec<Statement>) -> Statement {
        Statement {
            property: "supplementaryContent".to_owned(),
            value: Value::Resource(elzevir_domain::statement::Resource {
                class: "SupplementaryContent".to_owned(),
                label: None,
                statements,
            }),
        }
    }

    #[test]
    fn every_location_and_related_resource_is_read_in_order() {
        let instance = Description {
            classes: vec!["Electronic".to_owned()],
            statements: vec![
                iri("electronicLocator", "https://a.example/one"),
                related(vec![
                    iri("electronicLocator", "http://a.example/contents"),
                    note("Table of contents"),
                ]),
                concept("supplementaryContent", "msupplcont", "index"),
                iri("electronicLocator", "https://b.example/two"),
            ],
        };
        let locations = electronic_locations(&instance);
        assert_eq!(
            locations,
            [
                ElectronicLocation {
                    address: "https://a.example/one".to_owned(),
                    kind: LocationKind::Resource,
                },
                ElectronicLocation {
                    address: "http://a.example/contents".to_owned(),
                    kind: LocationKind::Related {
                        notes: vec!["Table of contents".to_owned()],
                    },
                },
                ElectronicLocation {
                    address: "https://b.example/two".to_owned(),
                    kind: LocationKind::Resource,
                },
            ]
        );
        assert!(has_online_access(&locations));
    }

    #[test]
    fn a_related_resource_or_an_unsafe_address_gives_no_online_access() {
        let only_related = electronic_locations(&Description {
            classes: Vec::new(),
            statements: vec![related(vec![iri("electronicLocator", "https://x.example")])],
        });
        assert!(!has_online_access(&only_related));
        let unsafe_only = electronic_locations(&Description {
            classes: Vec::new(),
            statements: vec![iri("electronicLocator", "javascript:alert(1)")],
        });
        assert_eq!(unsafe_only.len(), 1);
        assert!(!has_online_access(&unsafe_only));
        assert!(!has_online_access(&[]));
    }

    #[test]
    fn only_a_web_address_with_a_host_becomes_a_link() {
        for good in [
            "http://example.org",
            "https://example.org/a/b?c=d#e",
            "HTTPS://Example.org/",
            "https://user@example.org:8080/x",
            "https://exemplo.br/obra%20completa",
        ] {
            assert!(is_link_address(good), "{good}");
        }
        let long = format!("https://example.org/{}", "a".repeat(MAX_LINK_ADDRESS));
        for bad in [
            "",
            "javascript:alert(1)",
            "JaVaScRiPt://example.org/%0aalert(1)",
            "file:///etc/passwd",
            "ftp://example.org/x",
            "/local/path",
            "example.org",
            "http://",
            "https:///path",
            "https://?q",
            "https://@example.org",
            "https://example.org/a b",
            "https://example.org/\"><script>",
            "https://example.org/\u{7}",
            "https://example.org/`x`",
            long.as_str(),
        ] {
            assert!(!is_link_address(bad), "{bad}");
        }
    }
}
