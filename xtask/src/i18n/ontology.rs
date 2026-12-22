// SPDX-License-Identifier: GPL-3.0-or-later
//! The Portuguese labels of the BIBFRAME ontology and of the values of its vocabularies
//! (docs/specs/catalog/complete-bibframe.md, items 27b to 27e): each names a term of the
//! pinned ontology or a value of a pinned vocabulary, every term has one, and the list of
//! the ones no librarian has reviewed is in order and holds only labels that exist. That
//! every value a property offers has one is a test of `elzevir-web` (`concepts.rs`).

use std::collections::BTreeSet;
use std::path::Path;

use fluent_syntax::{ast, parser};
use serde_json::Value;

use super::read;

const ONTOLOGY: &str = "data/loc/bibframe.json";
const LABELS: &str = "crates/elzevir-web-templates/locales/pt-BR/ontology.ftl";
const PENDING: &str = "tools/i18n/ontology-labels-pending.txt";
const VOCABULARIES: &str = "data/loc/vocabularies.json";
const VALUES: &str = "crates/elzevir-web-templates/locales/pt-BR/vocabularies.ftl";
const VALUES_PENDING: &str = "tools/i18n/vocabulary-labels-pending.txt";

pub(crate) fn run(root: &Path) -> Result<(), String> {
    let terms = terms(&read(&root.join(ONTOLOGY))?).map_err(|e| format!("{ONTOLOGY}: {e}"))?;
    let labelled =
        labelled("bf-", &read(&root.join(LABELS))?).map_err(|e| format!("{LABELS}: {e}"))?;
    let pending = pending(&read(&root.join(PENDING))?).map_err(|e| format!("{PENDING}: {e}"))?;
    let errors = compare(&terms, &labelled, &pending);
    if !errors.is_empty() {
        return Err(errors.join("\n"));
    }
    println!(
        "check-ontology-labels: {} terms labelled in pt-BR, {} waiting for a librarian's review",
        labelled.len(),
        pending.len()
    );
    values(root)
}

/// The names of the values of the vocabularies.
fn values(root: &Path) -> Result<(), String> {
    let codes =
        codes(&read(&root.join(VOCABULARIES))?).map_err(|e| format!("{VOCABULARIES}: {e}"))?;
    let named = labelled("v-", &read(&root.join(VALUES))?).map_err(|e| format!("{VALUES}: {e}"))?;
    let pending = pending(&read(&root.join(VALUES_PENDING))?)
        .map_err(|e| format!("{VALUES_PENDING}: {e}"))?;
    let unknown = named
        .difference(&codes)
        .map(|value| format!("{VALUES}: `{value}` is not a value of a vocabulary"));
    let unnamed = pending
        .difference(&named)
        .map(|value| format!("{VALUES_PENDING}: `{value}` has no name to review"));
    let errors: Vec<String> = unknown.chain(unnamed).collect();
    if !errors.is_empty() {
        return Err(errors.join("\n"));
    }
    println!(
        "check-ontology-labels: {} vocabulary values named in pt-BR, {} waiting for a librarian's review",
        named.len(),
        pending.len()
    );
    Ok(())
}

/// Every value of every vocabulary, as `vocabulary-code`.
fn codes(source: &str) -> Result<BTreeSet<String>, String> {
    let data: Value = serde_json::from_str(source).map_err(|e| e.to_string())?;
    let text = |value: &Value, key: &str| value.get(key).and_then(Value::as_str).map(str::to_owned);
    let mut found = BTreeSet::new();
    for scheme in data
        .get("schemes")
        .and_then(Value::as_array)
        .ok_or("no schemes")?
    {
        let name = text(scheme, "name").ok_or("a vocabulary without a name")?;
        for concept in scheme
            .get("concepts")
            .and_then(Value::as_array)
            .ok_or("no concepts")?
        {
            let code = text(concept, "code").ok_or("a value without a code")?;
            found.insert(format!("{name}-{code}"));
        }
    }
    Ok(found)
}

fn compare(
    terms: &BTreeSet<String>,
    labelled: &BTreeSet<String>,
    pending: &BTreeSet<String>,
) -> Vec<String> {
    let missing = terms
        .difference(labelled)
        .map(|term| format!("{LABELS}: no label for `{term}`; add `bf-{term}`"));
    let unknown = labelled
        .difference(terms)
        .map(|term| format!("{LABELS}: `{term}` is not a term of the ontology"));
    let unlabelled = pending
        .difference(labelled)
        .map(|term| format!("{PENDING}: `{term}` has no label to review"));
    missing.chain(unknown).chain(unlabelled).collect()
}

fn terms(source: &str) -> Result<BTreeSet<String>, String> {
    let ontology: Value = serde_json::from_str(source).map_err(|e| e.to_string())?;
    ["classes", "properties"]
        .into_iter()
        .map(|kind| ontology.get(kind).and_then(Value::as_array).ok_or(kind))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|kind| format!("no {kind}"))?
        .into_iter()
        .flatten()
        .map(|term| {
            term.get("name")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| "a term without a name".to_owned())
        })
        .collect()
}

fn labelled(prefix: &str, source: &str) -> Result<BTreeSet<String>, String> {
    let resource = parser::parse(source).map_err(|(_, errors)| format!("{errors:?}"))?;
    let mut found = BTreeSet::new();
    for entry in &resource.body {
        let ast::Entry::Message(message) = entry else {
            continue;
        };
        let key = message.id.name;
        let term = key
            .strip_prefix(prefix)
            .ok_or_else(|| format!("`{key}` does not start with `{prefix}`"))?;
        if !found.insert(term.to_owned()) {
            return Err(format!("duplicate key {key}"));
        }
    }
    Ok(found)
}

fn pending(source: &str) -> Result<BTreeSet<String>, String> {
    let lines: Vec<&str> = source
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect();
    if lines.is_sorted_by(|a, b| a < b) {
        Ok(lines.into_iter().map(str::to_owned).collect())
    } else {
        Err("the terms are not in order, each once".to_owned())
    }
}

#[cfg(all(test, feature = "i18n-gate-tests"))]
mod tests {
    use super::*;

    fn set(terms: &[&str]) -> BTreeSet<String> {
        terms.iter().map(|term| (*term).to_owned()).collect()
    }

    #[test]
    fn a_term_without_a_label_and_a_label_without_a_term_are_said() {
        let errors = compare(
            &set(&["Work", "title"]),
            &set(&["Work", "titel"]),
            &set(&["Work", "title"]),
        );
        assert_eq!(errors.len(), 3, "{errors:?}");
        assert!(compare(&set(&["Work"]), &set(&["Work"]), &set(&[])).is_empty());
    }

    #[test]
    fn the_pending_list_is_in_order_and_the_keys_are_terms() {
        assert_eq!(pending("# why\nWork\ntitle\n").unwrap().len(), 2);
        assert!(pending("title\nWork\n").is_err());
        assert!(pending("Work\nWork\n").is_err());
        assert_eq!(labelled("bf-", "bf-Work = Obra\n").unwrap(), set(&["Work"]));
        assert!(labelled("bf-", "title = Título\n").is_err());
    }
    #[test]
    fn a_value_is_named_by_its_vocabulary_and_code() {
        let source = r#"{"schemes":[{"name":"languages","concepts":[{"code":"por"}]}]}"#;
        assert_eq!(codes(source).unwrap(), set(&["languages-por"]));
        assert_eq!(
            labelled("v-", "v-languages-por = Português\n").unwrap(),
            set(&["languages-por"])
        );
        assert!(codes("{}").is_err());
    }
}
