// SPDX-License-Identifier: GPL-3.0-or-later
//! The Portuguese labels of the BIBFRAME ontology
//! (docs/specs/catalog/complete-bibframe.md, items 27b to 27d): each names a term of the
//! pinned ontology, every term has one, and the list of the ones no librarian has reviewed
//! is in order and holds only labels that exist.

use std::collections::BTreeSet;
use std::path::Path;

use fluent_syntax::{ast, parser};
use serde_json::Value;

use super::read;

const ONTOLOGY: &str = "data/loc/bibframe.json";
const LABELS: &str = "crates/elzevir-web-templates/locales/pt-BR/ontology.ftl";
const PENDING: &str = "tools/i18n/ontology-labels-pending.txt";

pub(crate) fn run(root: &Path) -> Result<(), String> {
    let terms = terms(&read(&root.join(ONTOLOGY))?).map_err(|e| format!("{ONTOLOGY}: {e}"))?;
    let labelled = labelled(&read(&root.join(LABELS))?).map_err(|e| format!("{LABELS}: {e}"))?;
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
    Ok(())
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

fn labelled(source: &str) -> Result<BTreeSet<String>, String> {
    let resource = parser::parse(source).map_err(|(_, errors)| format!("{errors:?}"))?;
    let mut found = BTreeSet::new();
    for entry in &resource.body {
        let ast::Entry::Message(message) = entry else {
            continue;
        };
        let key = message.id.name;
        let term = key
            .strip_prefix("bf-")
            .ok_or_else(|| format!("`{key}` does not start with `bf-`"))?;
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
        assert_eq!(labelled("bf-Work = Obra\n").unwrap(), set(&["Work"]));
        assert!(labelled("title = Título\n").is_err());
    }
}
