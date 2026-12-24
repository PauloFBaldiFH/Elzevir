// SPDX-License-Identifier: GPL-3.0-or-later
//! The factory value each policy choice was born with, `data/elzevir/factory-values.json`
//! (docs/specs/operations/what-changed.md, item 9). A library that never answered a choice
//! follows its factory value, so changing one would change what that library does without
//! anyone deciding it. `cargo xtask codegen` adds the new choices to the file and refuses a
//! value other than the one written there. What leaves the registry stays in the file.

use serde_json::{Map, Value, json};

/// The committed file.
pub(crate) const JSON: &str = "data/elzevir/factory-values.json";

const COMMENT: &str = "The factory value each policy choice was born with. Written by `cargo xtask codegen`, which only adds. A library that never answered a choice follows this value, so changing one changes that library without its decision: it needs a migration that first stores the value in force, and only then an edit here by hand (docs/specs/operations/what-changed.md, item 9).";

/// The file with the choices of `registry` that `kept` lacks.
///
/// # Errors
/// When a choice has another factory value than the one it was born with.
pub(crate) fn with_new(registry: &Value, kept: &Value) -> Result<String, String> {
    let mut values: Map<String, Value> = kept
        .get("values")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let choices = registry
        .get("choices")
        .and_then(Value::as_array)
        .ok_or("the choice registry has no `choices`")?;
    for choice in choices {
        let (Some(key), Some(factory)) = (
            choice.get("key").and_then(Value::as_str),
            choice.get("koha_default"),
        ) else {
            return Err("a policy choice has no `key` or no `koha_default`".to_owned());
        };
        let born = values
            .entry(key.to_owned())
            .or_insert_with(|| factory.clone());
        if born != factory {
            return Err(format!(
                "{key}: the factory value is now {factory}, but the choice was born with {born} \
                 ({JSON}). Libraries that never answered it would change without deciding: \
                 store the value in force for them in a migration first"
            ));
        }
    }
    values.sort_keys();
    let text = serde_json::to_string_pretty(&json!({ "_comment": COMMENT, "values": values }))
        .map_err(|e| e.to_string())?;
    Ok(text + "\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn registry(choices: &[(&str, Value)]) -> Value {
        let choices: Vec<Value> = choices
            .iter()
            .map(|(key, factory)| json!({ "key": key, "koha_default": factory }))
            .collect();
        json!({ "choices": choices })
    }

    #[test]
    fn a_new_choice_enters_and_one_that_left_stays() {
        let first = with_new(&registry(&[("a.b.old", json!(true))]), &Value::Null).unwrap();
        let kept: Value = serde_json::from_str(&first).unwrap();
        let next = with_new(&registry(&[("a.b.new", json!("0"))]), &kept).unwrap();
        let next: Value = serde_json::from_str(&next).unwrap();
        assert_eq!(
            next.get("values"),
            Some(&json!({ "a.b.new": "0", "a.b.old": true }))
        );
    }

    #[test]
    fn a_factory_value_never_changes() {
        let kept = json!({ "values": { "a.b.c": false } });
        let error = with_new(&registry(&[("a.b.c", json!(true))]), &kept).unwrap_err();
        assert!(error.contains("a.b.c"), "{error}");
    }
}
