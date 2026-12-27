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
const FIELDS: [&str; 4] = ["key", "checked", "rules", "choices"];

/// Values by the name of what they answer: a rule kind, or the key of a choice.
type Rules = BTreeMap<String, String>;

/// The Rust names of what the registry names.
pub(crate) struct Names<K, C> {
    /// Of a rule kind, by Koha's name.
    pub(crate) kind: K,
    /// Of a policy choice, by its stable key.
    pub(crate) choice: C,
}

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
    choices: Rules,
}

/// Reads and validates the registry.
pub(crate) fn read<K, C>(json: &Value, names: &Names<K, C>) -> Result<Profiles, String>
where
    K: Fn(&str) -> Option<String>,
    C: Fn(&str) -> Option<String>,
{
    let starting_rules = rules(json.get("starting_rules"), "starting_rules", &names.kind)?;
    let entries = json
        .get("profiles")
        .and_then(Value::as_array)
        .filter(|entries| !entries.is_empty())
        .ok_or_else(|| format!("{JSON}: /profiles is missing or empty"))?;
    let mut profiles: Vec<Profile> = Vec::with_capacity(entries.len());
    for entry in entries {
        let profile = profile(entry, &starting_rules, names)?;
        if profiles.iter().any(|other| other.key == profile.key) {
            return Err(format!("{JSON}: {} is there twice", profile.key));
        }
        // A question one profile answers is one every profile answers, so that going from
        // one to another leaves nothing of the first behind.
        if let Some(first) = profiles.first()
            && !first.choices.keys().eq(profile.choices.keys())
        {
            return Err(format!(
                "{JSON}: {} and {} do not answer the same choices",
                first.key, profile.key
            ));
        }
        profiles.push(profile);
    }
    Ok(Profiles {
        starting_rules,
        profiles,
    })
}

fn profile<K, C>(entry: &Value, starting: &Rules, names: &Names<K, C>) -> Result<Profile, String>
where
    K: Fn(&str) -> Option<String>,
    C: Fn(&str) -> Option<String>,
{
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
    all.extend(rules(fields.get("rules"), key, &names.kind)?);
    Ok(Profile {
        key: key.to_owned(),
        checked,
        rules: all,
        choices: rules(fields.get("choices"), key, &names.choice)?,
    })
}

fn rules(
    value: Option<&Value>,
    at: &str,
    kind: &impl Fn(&str) -> Option<String>,
) -> Result<Rules, String> {
    value
        .and_then(Value::as_object)
        .ok_or_else(|| format!("{JSON}: {at}: the values are missing"))?
        .iter()
        .map(|(name, value)| {
            if kind(name).is_none() {
                return Err(format!("{JSON}: {at}: nothing is named {name:?}"));
            }
            value
                .as_str()
                .map(|value| (name.clone(), value.to_owned()))
                .ok_or_else(|| format!("{JSON}: {at}: the value of {name} is not a text"))
        })
        .collect()
}

/// `library_profiles.rs`: the enumeration, its table and the rules without a profile.
pub(crate) fn generate<K, C>(
    registry: &Profiles,
    names: &Names<K, C>,
    header: &str,
) -> Result<String, String>
where
    K: Fn(&str) -> Option<String>,
    C: Fn(&str) -> Option<String>,
{
    let mut out = header.to_owned();
    writeln!(
        out,
        "//! The profiles a library can start from.\n\n\
         use crate::RuleKind;\nuse crate::library_profile::ProfileInfo;\nuse crate::policy_choice::ChoiceKey;\n\n\
         /// The rules of a new library whose kind was not given, for any branch, category and policy.\n\
         pub const STARTING_RULES: &[(RuleKind, &str)] = &[{}];\n\n\
         /// A profile of the registry.\n\
         #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]\n\
         pub enum LibraryProfile {{",
        listed(&registry.starting_rules, "RuleKind", &names.kind)?
    )
    .map_err(|e| e.to_string())?;
    let (mut all, mut arms) = (String::new(), String::new());
    for profile in &registry.profiles {
        let variant = variant(&profile.key);
        writeln!(out, "    /// `{}`.\n    {variant},", profile.key).map_err(|e| e.to_string())?;
        write!(all, "Self::{variant}, ").map_err(|e| e.to_string())?;
        writeln!(
            arms,
            "Self::{variant} => &ProfileInfo {{ key: {:?}, checked: {}, rules: &[{}], choices: &[{}] }},",
            profile.key,
            profile.checked,
            listed(&profile.rules, "RuleKind", &names.kind)?,
            listed(&profile.choices, "ChoiceKey", &names.choice)?
        )
        .map_err(|e| e.to_string())?;
    }
    writeln!(
        out,
        "}}\n\nimpl LibraryProfile {{\n    /// Every profile, in the order of the registry.\n    \
         pub const ALL: [Self; {}] = [{all}];\n\n    \
         /// What the registry declares of it.\n    #[must_use]\n    \
         pub const fn info(self) -> &'static ProfileInfo {{\n        match self {{\n{arms}        }}\n    }}\n}}",
        registry.profiles.len()
    )
    .map_err(|e| e.to_string())?;
    Ok(out)
}

/// `values` as an array of pairs, each name by its variant of `of`.
fn listed(
    values: &Rules,
    of: &str,
    named: &impl Fn(&str) -> Option<String>,
) -> Result<String, String> {
    values
        .iter()
        .map(|(name, value)| {
            named(name)
                .map(|variant| format!("({of}::{variant}, {value:?})"))
                .ok_or_else(|| format!("{JSON}: nothing is named {name:?}"))
        })
        .collect::<Result<Vec<_>, _>>()
        .map(|values| values.join(", "))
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

    type Named = fn(&str) -> Option<String>;

    const NAMES: Names<Named, Named> = Names {
        kind: |name| (name == "issuelength").then(|| "Issuelength".to_owned()),
        choice: |name| (name == "a.b.c").then(|| "C".to_owned()),
    };

    fn refusal(json: &Value) -> String {
        read(json, &NAMES).unwrap_err()
    }

    #[test]
    fn a_profile_replaces_only_the_rules_it_names() {
        let json = json!({
            "starting_rules": { "issuelength": "14" },
            "profiles": [
                { "key": "public", "checked": false, "rules": {}, "choices": { "a.b.c": "1" } },
                { "key": "school", "checked": true, "rules": { "issuelength": "7" }, "choices": { "a.b.c": "0" } },
            ],
        });
        let source = generate(&read(&json, &NAMES).unwrap(), &NAMES, "").unwrap();
        assert!(source.contains(r#"Public => &ProfileInfo { key: "public", checked: false, rules: &[(RuleKind::Issuelength, "14")], choices: &[(ChoiceKey::C, "1")]"#));
        assert!(source.contains(r#"School => &ProfileInfo { key: "school", checked: true, rules: &[(RuleKind::Issuelength, "7")], choices: &[(ChoiceKey::C, "0")]"#));
    }

    #[test]
    fn a_wrong_registry_is_refused_by_what_is_wrong() {
        let with = |profiles: Value| json!({ "starting_rules": {}, "profiles": profiles });
        let named = |key: &str, rules: Value, choices: Value| json!({ "key": key, "checked": false, "rules": rules, "choices": choices });
        let one = |rules: Value| named("a", rules, json!({}));
        assert!(refusal(&with(json!([]))).contains("missing or empty"));
        assert!(refusal(&with(json!([one(json!({})), one(json!({}))]))).contains("twice"));
        assert!(refusal(&with(json!([one(json!({ "invented": "1" }))]))).contains("invented"));
        assert!(refusal(&with(json!([one(json!({ "issuelength": 7 }))]))).contains("not a text"));
        let unknown = named("a", json!({}), json!({ "x.y.z": "1" }));
        assert!(refusal(&with(json!([unknown]))).contains("x.y.z"));
        let answers = named("b", json!({}), json!({ "a.b.c": "1" }));
        assert!(refusal(&with(json!([one(json!({})), answers]))).contains("same choices"));
        assert!(refusal(&with(json!([{ "key": "a", "rules": {} }]))).contains("checked"));
        assert!(refusal(&with(json!([{ "key": "a", "name": "A" }]))).contains("name"));
        assert!(refusal(&with(json!([{ "key": "A b", "checked": true }]))).contains("odd"));
    }
}
