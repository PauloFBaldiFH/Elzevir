// SPDX-License-Identifier: GPL-3.0-or-later
//! The profiles a library can start from, `data/elzevir/library-profiles.json`
//! (docs/specs/operations/library-profiles.md): read and validated here, generated into
//! `elzevir-data` by `codegen`.
//!
//! Validation refuses a field, a key or a rule kind it does not know, and a key that is
//! there twice. Whether a value fits its rule kind is the domain's to say, in a test of
//! `elzevir-domain`, which has the checks the rules screen uses.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde_json::Value;

/// The registry.
pub(crate) const JSON: &str = "data/elzevir/library-profiles.json";

/// The fields of a profile, all required.
const FIELDS: [&str; 3] = ["key", "checked", "rules"];

/// Rules by the name of their kind.
type Rules = BTreeMap<String, String>;

/// The registry, validated.
#[derive(Debug)]
pub(crate) struct Profiles {
    /// The rules of a new library whose kind was not given.
    starting_rules: Rules,
    profiles: Vec<Profile>,
}

/// One profile, with its rules laid over the starting ones.
#[derive(Debug)]
struct Profile {
    key: String,
    checked: bool,
    rules: Rules,
}

/// Reads and validates the registry; `kind` gives the Rust name of a rule kind.
pub(crate) fn read(
    json: &Value,
    kind: &impl Fn(&str) -> Option<String>,
) -> Result<Profiles, String> {
    let starting_rules = rules(json.get("starting_rules"), "starting_rules", kind)?;
    let entries = json
        .get("profiles")
        .and_then(Value::as_array)
        .filter(|entries| !entries.is_empty())
        .ok_or_else(|| format!("{JSON}: /profiles is missing or empty"))?;
    let mut profiles: Vec<Profile> = Vec::with_capacity(entries.len());
    for entry in entries {
        let profile = profile(entry, &starting_rules, kind)?;
        if profiles.iter().any(|other| other.key == profile.key) {
            return Err(format!("{JSON}: {} is there twice", profile.key));
        }
        profiles.push(profile);
    }
    Ok(Profiles {
        starting_rules,
        profiles,
    })
}

fn profile(
    entry: &Value,
    starting: &Rules,
    kind: &impl Fn(&str) -> Option<String>,
) -> Result<Profile, String> {
    let fields = entry
        .as_object()
        .ok_or_else(|| format!("{JSON}: a profile is not an object"))?;
    if let Some(unknown) = fields.keys().find(|key| !FIELDS.contains(&key.as_str())) {
        return Err(format!("{JSON}: unknown field {unknown:?}"));
    }
    let key = fields
        .get("key")
        .and_then(Value::as_str)
        .filter(|key| !key.is_empty() && key.chars().all(|c| c.is_ascii_lowercase()))
        .ok_or_else(|| format!("{JSON}: a profile lacks its key, or it is odd: {entry}"))?;
    let checked = fields
        .get("checked")
        .and_then(Value::as_bool)
        .ok_or_else(|| format!("{JSON}: {key}: `checked` is not yes or no"))?;
    let mut all = starting.clone();
    all.extend(rules(fields.get("rules"), key, kind)?);
    Ok(Profile {
        key: key.to_owned(),
        checked,
        rules: all,
    })
}

fn rules(
    value: Option<&Value>,
    at: &str,
    kind: &impl Fn(&str) -> Option<String>,
) -> Result<Rules, String> {
    value
        .and_then(Value::as_object)
        .ok_or_else(|| format!("{JSON}: {at}: the rules are missing"))?
        .iter()
        .map(|(name, value)| {
            if kind(name).is_none() {
                return Err(format!("{JSON}: {at}: no rule kind is named {name:?}"));
            }
            value
                .as_str()
                .map(|value| (name.clone(), value.to_owned()))
                .ok_or_else(|| format!("{JSON}: {at}: the value of {name} is not a text"))
        })
        .collect()
}

/// `library_profiles.rs`: the enumeration, its table and the rules without a profile.
pub(crate) fn generate(
    registry: &Profiles,
    kind: &impl Fn(&str) -> Option<String>,
    header: &str,
) -> Result<String, String> {
    let listed = |rules: &Rules| -> Result<String, String> {
        rules
            .iter()
            .map(|(name, value)| {
                kind(name)
                    .map(|variant| format!("(RuleKind::{variant}, {value:?})"))
                    .ok_or_else(|| format!("{JSON}: no rule kind is named {name:?}"))
            })
            .collect::<Result<Vec<_>, _>>()
            .map(|rules| rules.join(", "))
    };
    let mut out = header.to_owned();
    writeln!(
        out,
        "//! The profiles a library can start from.\n\n\
         use crate::RuleKind;\nuse crate::library_profile::ProfileInfo;\n\n\
         /// The rules of a new library whose kind was not given, for any branch, category and policy.\n\
         pub const STARTING_RULES: &[(RuleKind, &str)] = &[{}];\n\n\
         /// A profile of the registry.\n\
         #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]\n\
         pub enum LibraryProfile {{",
        listed(&registry.starting_rules)?
    )
    .map_err(|e| e.to_string())?;
    let (mut names, mut arms) = (String::new(), String::new());
    for profile in &registry.profiles {
        let variant = variant(&profile.key);
        writeln!(out, "    /// `{}`.\n    {variant},", profile.key).map_err(|e| e.to_string())?;
        write!(names, "Self::{variant}, ").map_err(|e| e.to_string())?;
        writeln!(
            arms,
            "Self::{variant} => &ProfileInfo {{ key: {:?}, checked: {}, rules: &[{}] }},",
            profile.key,
            profile.checked,
            listed(&profile.rules)?
        )
        .map_err(|e| e.to_string())?;
    }
    writeln!(
        out,
        "}}\n\nimpl LibraryProfile {{\n    /// Every profile, in the order of the registry.\n    \
         pub const ALL: [Self; {}] = [{names}];\n\n    \
         /// What the registry declares of it.\n    #[must_use]\n    \
         pub const fn info(self) -> &'static ProfileInfo {{\n        match self {{\n{arms}        }}\n    }}\n}}",
        registry.profiles.len()
    )
    .map_err(|e| e.to_string())?;
    Ok(out)
}

fn variant(key: &str) -> String {
    let mut letters = key.chars();
    letters
        .next()
        .map(|first| first.to_ascii_uppercase())
        .into_iter()
        .chain(letters)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn kind(name: &str) -> Option<String> {
        (name == "issuelength").then(|| "Issuelength".to_owned())
    }

    fn refusal(json: &Value) -> String {
        read(json, &kind).unwrap_err()
    }

    #[test]
    fn a_profile_replaces_only_the_rules_it_names() {
        let json = json!({
            "starting_rules": { "issuelength": "14" },
            "profiles": [
                { "key": "public", "checked": false, "rules": {} },
                { "key": "school", "checked": true, "rules": { "issuelength": "7" } },
            ],
        });
        let source = generate(&read(&json, &kind).unwrap(), &kind, "").unwrap();
        assert!(source.contains(r#"Public => &ProfileInfo { key: "public", checked: false, rules: &[(RuleKind::Issuelength, "14")]"#));
        assert!(source.contains(r#"School => &ProfileInfo { key: "school", checked: true, rules: &[(RuleKind::Issuelength, "7")]"#));
    }

    #[test]
    fn a_wrong_registry_is_refused_by_what_is_wrong() {
        let with = |profiles: Value| json!({ "starting_rules": {}, "profiles": profiles });
        let one = |rules: Value| json!({ "key": "a", "checked": false, "rules": rules });
        assert!(refusal(&with(json!([]))).contains("missing or empty"));
        assert!(refusal(&with(json!([one(json!({})), one(json!({}))]))).contains("twice"));
        assert!(refusal(&with(json!([one(json!({ "invented": "1" }))]))).contains("invented"));
        assert!(refusal(&with(json!([one(json!({ "issuelength": 7 }))]))).contains("not a text"));
        assert!(refusal(&with(json!([{ "key": "a", "rules": {} }]))).contains("checked"));
        assert!(refusal(&with(json!([{ "key": "a", "name": "A" }]))).contains("name"));
        assert!(refusal(&with(json!([{ "key": "A b", "checked": true }]))).contains("odd"));
    }
}
