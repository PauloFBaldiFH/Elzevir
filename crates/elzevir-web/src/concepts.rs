// SPDX-License-Identifier: GPL-3.0-or-later
//! The values of the Library of Congress vocabularies as the screens show them
//! (docs/specs/catalog/complete-bibframe.md, items 13 and 27e): the name in the interface's
//! language and, where a value is chosen, its code.

use elzevir_app::listing::sort_key;
use elzevir_app::relators::{self, Abbreviated};
use elzevir_app::statement_rows::concept_choices;
use elzevir_data::vocabulary;
use elzevir_web_templates::{FormOption, I18n};

/// The vocabulary of the languages.
const LANGUAGES: &str = "languages";

/// The name of the concept `code` of `scheme`; `None` for a code the list does not have.
pub(crate) fn name(t: &I18n, scheme: &str, code: &str) -> Option<String> {
    vocabulary::scheme(scheme)
        .and_then(|scheme| scheme.concept(code))
        .map(|concept| t.concept(scheme, concept.code, concept.label))
}

/// The name of a language by its code, or the code when the list does not have it.
pub(crate) fn language(t: &I18n, code: &str) -> String {
    name(t, LANGUAGES, code).unwrap_or_else(|| code.to_owned())
}

/// A role as a record gives it, a term or a code of the relators, in the interface's
/// language; a term the list does not have stays as the record wrote it. It goes in the
/// middle of a line, so it keeps the small first letter of the term. One that ends in a
/// period is an abbreviation, whose meaning is not the code it looks like: `org.` is
/// "organizador", and the code `org` is "originator".
pub(crate) fn relator(t: &I18n, role: &str) -> String {
    const RELATORS: &str = "relators";
    let abbreviation = if role.ends_with('.') || role.chars().count() > 3 {
        relators::abbreviated(role)
    } else {
        None
    };
    let role = match abbreviation {
        Some(Abbreviated::Code(code)) => code,
        Some(Abbreviated::Word(word)) => return word.to_owned(),
        None => role,
    };
    let known = vocabulary::scheme(RELATORS).and_then(|scheme| {
        scheme
            .concepts
            .iter()
            .find(|concept| concept.label.eq_ignore_ascii_case(role) || concept.code == role)
    });
    let Some(concept) = known else {
        return role.to_owned();
    };
    let name = t.concept(RELATORS, concept.code, concept.label);
    let mut letters = name.chars();
    match letters.next() {
        Some(first) if role.starts_with(char::is_lowercase) => {
            first.to_lowercase().chain(letters).collect()
        }
        _ => name,
    }
}

/// The role of a contribution as the screens show it: its term, read as an abbreviation when
/// it has three letters, as a code does, else its code.
pub(crate) fn role_of(t: &I18n, role: Option<&str>, term: Option<&str>) -> Option<String> {
    match term {
        Some(term) if term.chars().count() == 3 => Some(relator(t, &format!("{term}."))),
        Some(term) => Some(relator(t, term)),
        None => role.map(|role| relator(t, role)),
    }
}

/// "Português (por)": the name and the code, or the name alone when they are the same.
fn choice(name: String, code: &str) -> String {
    if name.eq_ignore_ascii_case(code) {
        name
    } else {
        format!("{name} ({code})")
    }
}

/// The name and the code of a concept, or the code alone when the list does not have it.
pub(crate) fn name_and_code(t: &I18n, scheme: &str, code: &str) -> String {
    name(t, scheme, code).map_or_else(|| code.to_owned(), |name| choice(name, code))
}

/// The languages of `codes`, each by its name and code.
pub(crate) fn language_names(t: &I18n, codes: &[String]) -> Vec<String> {
    codes
        .iter()
        .map(|code| name_and_code(t, LANGUAGES, code))
        .collect()
}

/// The languages a Work can have, by name; the `stored` ones the list does not offer stay
/// choosable.
pub(crate) fn languages(t: &I18n, stored: &[String]) -> Vec<FormOption> {
    let offered = vocabulary::scheme(LANGUAGES)
        .into_iter()
        .flat_map(vocabulary::Scheme::offered)
        .map(|concept| {
            let name = t.concept(LANGUAGES, concept.code, concept.label);
            (concept.code.to_owned(), choice(name, concept.code))
        });
    let mut options = by_name(offered);
    for code in stored {
        if !options.iter().any(|option| option.value == *code) {
            options.push(option(code.clone(), name_and_code(t, LANGUAGES, code)));
        }
    }
    options
}

/// The values `property` offers, `scheme/code`, each vocabulary by name.
pub(crate) fn options(t: &I18n, property: &str) -> Vec<FormOption> {
    let mut schemes: Vec<(String, Vec<(String, String)>)> = Vec::new();
    for (value, label) in concept_choices(property) {
        let Some((scheme, code)) = value.split_once('/') else {
            continue;
        };
        let shown = choice(t.concept(scheme, code, label), code);
        match schemes.iter_mut().find(|(known, _)| known == scheme) {
            Some((_, values)) => values.push((value.clone(), shown)),
            None => schemes.push((scheme.to_owned(), vec![(value.clone(), shown)])),
        }
    }
    schemes
        .into_iter()
        .flat_map(|(_, values)| by_name(values))
        .collect()
}

/// What a stored `scheme/code` that is no longer offered shows.
pub(crate) fn stored(t: &I18n, value: &str) -> String {
    value
        .split_once('/')
        .and_then(|(scheme, code)| name(t, scheme, code).map(|name| choice(name, code)))
        .unwrap_or_else(|| value.to_owned())
}

fn by_name(values: impl IntoIterator<Item = (String, String)>) -> Vec<FormOption> {
    let mut values: Vec<_> = values.into_iter().collect();
    values.sort_by_cached_key(|(_, label)| sort_key(label));
    values
        .into_iter()
        .map(|(value, label)| option(value, label))
        .collect()
}

const fn option(value: String, label: String) -> FormOption {
    FormOption {
        value,
        label,
        icon: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_has_its_name_in_the_language_and_its_code() {
        let pt = I18n::portuguese().unwrap();
        let en = I18n::english().unwrap();
        assert_eq!(name_and_code(&pt, "languages", "por"), "Português (por)");
        assert_eq!(name_and_code(&en, "languages", "por"), "Portuguese (por)");
        assert_eq!(name_and_code(&pt, "contentTypes", "txt"), "Texto (txt)");
        assert_eq!(name_and_code(&pt, "bookformat", "8vo"), "8vo");
        assert_eq!(name_and_code(&pt, "languages", "qqq"), "qqq");
        assert_eq!(language(&pt, "ger"), "Alemão");
        assert_eq!(stored(&pt, "nothing/at-all"), "nothing/at-all");
    }

    #[test]
    fn a_role_is_said_in_the_language_and_a_term_of_the_record_stays() {
        let pt = I18n::portuguese().unwrap();
        let en = I18n::english().unwrap();
        assert_eq!(relator(&pt, "author"), "autor");
        assert_eq!(relator(&pt, "ill"), "ilustrador");
        assert_eq!(relator(&en, "illustrator"), "illustrator");
        assert_eq!(relator(&en, "ill"), "illustrator");
        assert_eq!(relator(&pt, "organizadora"), "organizadora");
        assert_eq!(relator(&pt, "Posfácio de"), "Posfácio de");
    }

    /// An abbreviation is not the code of three letters it looks like (audit of rules, BIB-8).
    #[test]
    fn a_portuguese_abbreviation_is_said_in_full() {
        let pt = I18n::portuguese().unwrap();
        assert_eq!(relator(&pt, "org."), "organizador");
        assert_eq!(relator(&pt, "rev."), "revisor");
        assert_eq!(relator(&pt, "trad"), "tradutor");
        assert_eq!(relator(&pt, "dir."), "diretor");
        assert_eq!(relator(&pt, "xyz."), "xyz.");
        // The code keeps its own meaning, and a field may give both.
        assert_eq!(
            relator(&pt, "org"),
            name(&pt, "relators", "org").unwrap().to_lowercase()
        );
        assert_eq!(
            role_of(&pt, Some("org"), Some("org")).as_deref(),
            Some("organizador")
        );
        assert_eq!(role_of(&pt, Some("rev"), None), Some(relator(&pt, "rev")));
        assert_eq!(role_of(&pt, None, None), None);
    }

    #[test]
    fn the_choices_are_by_name_and_keep_a_stored_code_out_of_the_list() {
        let pt = I18n::portuguese().unwrap();
        let options = languages(&pt, &["qqq".to_owned(), "por".to_owned()]);
        let at = |code: &str| options.iter().position(|option| option.value == code);
        assert!(at("ger") < at("ara") && at("ara") < at("por"));
        assert_eq!(at("qqq"), Some(options.len() - 1));
        assert_eq!(options.iter().filter(|o| o.value == "por").count(), 1);
    }

    /// No value a property offers is left in English, except the titles of the cataloging
    /// rules, which are names.
    #[test]
    fn every_value_offered_has_a_name_in_portuguese() {
        let pt = I18n::portuguese().unwrap();
        for property in elzevir_data::bibframe::properties() {
            for (value, _) in concept_choices(property.name) {
                let (scheme, code) = value.split_once('/').unwrap();
                if !["descriptionConventions", "mnotetype", "vartitletype"].contains(&scheme) {
                    assert_ne!(pt.concept(scheme, code, ""), "", "{value}");
                }
            }
        }
    }
}
