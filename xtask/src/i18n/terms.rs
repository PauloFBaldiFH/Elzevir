// SPDX-License-Identifier: GPL-3.0-or-later
//! `check-terms`: the interface text uses the approved glossary terms
//! (`data/elzevir/glossary.json`, `docs/specs/interface/glossary.md`).
//!
//! Only the text people read is checked: the words of each Fluent message and attribute,
//! not keys, variables, selectors, routes or code. A word the glossary forbids fails unless
//! the message is listed, with its reason, under the concept's exceptions.

use std::collections::BTreeMap;
use std::path::Path;

use fluent_syntax::{ast, parser};
use serde_json::Value;

use super::read;
use crate::glossary::JSON as GLOSSARY;

/// The language packs checked, by glossary language.
const PACKS: [(&str, &[&str]); 2] = [
    (
        "en",
        &[
            "crates/elzevir-web-templates/locales/en/main.ftl",
            "crates/elzevir-panel/locales/en.ftl",
            "desktop/locales/en.ftl",
            "elzevir-mobile/locales/en.ftl",
        ],
    ),
    (
        "pt-BR",
        &[
            "crates/elzevir-web-templates/locales/pt-BR/main.ftl",
            "crates/elzevir-web-templates/locales/pt-BR/ontology.ftl",
            "crates/elzevir-web-templates/locales/pt-BR/vocabularies.ftl",
            "crates/elzevir-panel/locales/pt-BR.ftl",
            "desktop/locales/pt-BR.ftl",
            "elzevir-mobile/locales/pt-BR.ftl",
        ],
    ),
];

/// One word or phrase to avoid, with where it may still appear.
struct Avoided {
    concept: String,
    words: Vec<String>,
    term: String,
    except: BTreeMap<String, String>,
}

pub(crate) fn run(root: &Path) -> Result<(), String> {
    let glossary: Value = serde_json::from_str(&read(&root.join(GLOSSARY))?)
        .map_err(|error| format!("{GLOSSARY}: {error}"))?;
    let mut errors = Vec::new();
    for (language, packs) in PACKS {
        let avoided = avoided(&glossary, language)?;
        let mut used: BTreeMap<(String, String), bool> = BTreeMap::new();
        for rule in &avoided {
            for key in rule.except.keys() {
                used.insert((rule.concept.clone(), key.clone()), false);
            }
        }
        let mut checked = 0;
        for pack in packs {
            let source = read(&root.join(pack))?;
            for (key, text) in texts(&source).map_err(|error| format!("{pack}: {error}"))? {
                checked += 1;
                let words = words(&text);
                for rule in &avoided {
                    if !contains(&words, &rule.words) {
                        continue;
                    }
                    if let Some(seen) = used.get_mut(&(rule.concept.clone(), key.clone())) {
                        *seen = true;
                        continue;
                    }
                    errors.push(format!(
                        "{pack}: {key}: \"{}\" is not a term of the glossary; the concept \"{}\" is \"{}\"",
                        rule.words.join(" "),
                        rule.concept,
                        rule.term
                    ));
                }
            }
        }
        for ((concept, key), seen) in used {
            if !seen {
                errors.push(format!(
                    "{GLOSSARY}: {concept}: exception {key} ({language}) no longer uses the word"
                ));
            }
        }
        println!("check-terms: {language}: {checked} texts checked");
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

/// The words `language` avoids, one entry per word or phrase.
fn avoided(glossary: &Value, language: &str) -> Result<Vec<Avoided>, String> {
    let concepts = glossary
        .get("concepts")
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{GLOSSARY}: no \"concepts\" list"))?;
    let mut rules = Vec::new();
    for concept in concepts {
        let name = text_field(concept, "concept")?;
        let term = text_field(concept, language)?;
        let except: BTreeMap<String, String> = concept
            .get("except")
            .and_then(|except| except.get(language))
            .and_then(Value::as_object)
            .map(|keys| {
                keys.iter()
                    .map(|(key, reason)| (key.clone(), reason.as_str().unwrap_or("").to_owned()))
                    .collect()
            })
            .unwrap_or_default();
        if let Some((key, _)) = except.iter().find(|(_, reason)| reason.trim().is_empty()) {
            return Err(format!(
                "{GLOSSARY}: {name}: exception {key} gives no reason"
            ));
        }
        let avoid = concept
            .get("avoid")
            .and_then(|avoid| avoid.get(language))
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        for word in avoid {
            let word = word
                .as_str()
                .ok_or_else(|| format!("{GLOSSARY}: {name}: a word to avoid is not text"))?;
            rules.push(Avoided {
                concept: name.clone(),
                words: words(word),
                term: term.clone(),
                except: except.clone(),
            });
        }
    }
    Ok(rules)
}

fn text_field(concept: &Value, field: &str) -> Result<String, String> {
    concept
        .get(field)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("{GLOSSARY}: a concept has no \"{field}\": {concept}"))
}

/// The text of every message and attribute, keyed `id` or `id.attribute`.
fn texts(source: &str) -> Result<Vec<(String, String)>, String> {
    let resource = parser::parse(source).map_err(|(_, errors)| format!("{errors:?}"))?;
    let mut texts = Vec::new();
    for entry in resource.body {
        let (id, value, attributes) = match entry {
            ast::Entry::Message(message) => (message.id.name, message.value, message.attributes),
            ast::Entry::Term(term) => (term.id.name, Some(term.value), term.attributes),
            _ => continue,
        };
        if let Some(value) = value {
            let mut text = String::new();
            pattern_text(&value, &mut text);
            texts.push((id.to_owned(), text));
        }
        for attribute in attributes {
            let mut text = String::new();
            pattern_text(&attribute.value, &mut text);
            texts.push((format!("{id}.{}", attribute.id.name), text));
        }
    }
    Ok(texts)
}

/// The literal text of `pattern` and of every variant of its selectors, each piece
/// separated by a line break so words of different variants never join.
fn pattern_text(pattern: &ast::Pattern<&str>, text: &mut String) {
    for element in &pattern.elements {
        match element {
            ast::PatternElement::TextElement { value } => text.push_str(value),
            ast::PatternElement::Placeable {
                expression: ast::Expression::Select { variants, .. },
            } => {
                for variant in variants {
                    text.push('\n');
                    pattern_text(&variant.value, text);
                }
                text.push('\n');
            }
            // A variable or a literal stands for a value, not for interface words.
            ast::PatternElement::Placeable { .. } => text.push(' '),
        }
    }
}

/// The lowercase words of `text`: letters and digits, joined by an inner hyphen.
fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !(c.is_alphanumeric() || c == '-'))
        .map(|word| word.trim_matches('-').to_lowercase())
        .filter(|word| !word.is_empty())
        .collect()
}

fn contains(words: &[String], phrase: &[String]) -> bool {
    !phrase.is_empty() && words.windows(phrase.len()).any(|window| window == phrase)
}

#[cfg(test)]
mod tests {
    use super::{contains, texts, words};

    #[test]
    fn reads_the_words_of_text_and_variants_but_not_variables() {
        let source = "a = Ver { $reader } e { $n ->\n    [one] um leitor\n   *[other] usuários\n}\n    .title = Check-in de hoje\n";
        let found = texts(source).unwrap();
        assert_eq!(found.len(), 2);
        let value = words(&found[0].1);
        assert!(!value.contains(&"reader".to_owned()));
        assert!(value.contains(&"usuários".to_owned()));
        assert_eq!(found[1].0, "a.title");
        assert!(contains(&words(&found[1].1), &words("check-in")));
        assert!(!contains(&words("checking in"), &words("check-in")));
        assert!(contains(&words("Two Readers see it"), &words("readers")));
        assert!(!contains(&words("um leitor"), &words("leitor usuário")));
    }
}
