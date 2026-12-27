// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff profiles and patron categories a library can start from, in
//! `data/elzevir/library-profiles.json` (docs/specs/operations/library-profiles.md, items
//! 22 to 28): read and validated here, generated beside the profiles.
//!
//! Whether a permission exists is the application's to say, in a test of `elzevir-app`,
//! which has the list of permissions.

use serde_json::{Map, Value};

use crate::library_profiles::JSON;

/// What a category may say of guarantors, with its Rust name.
const GUARANTORS: [(&str, &str); 3] = [
    ("never", "Never"),
    ("allowed", "Allowed"),
    ("required", "Required"),
];

/// One entry, as the key a profile names and the Rust value it becomes.
type Entry = (String, String);

/// The staff profiles and categories, validated.
#[derive(Debug)]
pub(crate) struct People {
    staff: Vec<Entry>,
    categories: Vec<Entry>,
    network: Vec<String>,
}

/// Reads and validates both lists.
pub(crate) fn read(json: &Value) -> Result<People, String> {
    let staff = list(json, "staff_profiles", staff)?;
    let categories = list(json, "categories", category)?;
    let mut network = Vec::new();
    for key in names(json.get("network_staff"), "network_staff")? {
        network.push(found(&staff, key, "network_staff")?);
    }
    Ok(People {
        staff,
        categories,
        network,
    })
}

impl People {
    /// The staff profiles for a library with several branches, as Rust values.
    pub(crate) fn network(&self) -> String {
        self.network.join(", ")
    }

    /// The staff profiles and the categories the profile `entry` offers, as Rust values.
    pub(crate) fn offered(&self, entry: &Value, at: &str) -> Result<(String, String), String> {
        let these = |field: &str, among: &[Entry]| {
            names(entry.get(field), at)?
                .into_iter()
                .map(|key| found(among, key, at))
                .collect::<Result<Vec<_>, _>>()
                .map(|values| values.join(", "))
        };
        Ok((
            these("staff", &self.staff)?,
            these("categories", &self.categories)?,
        ))
    }
}

fn list(
    json: &Value,
    field: &str,
    read: impl Fn(&str, &Map<String, Value>) -> Result<String, String>,
) -> Result<Vec<Entry>, String> {
    let entries = json
        .get(field)
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{JSON}: /{field} is missing"))?;
    let mut all: Vec<Entry> = Vec::with_capacity(entries.len());
    for entry in entries {
        let fields = entry
            .as_object()
            .ok_or_else(|| format!("{JSON}: {field}: an entry is not an object"))?;
        let key = fields
            .get("key")
            .and_then(Value::as_str)
            .filter(|key| !key.is_empty() && key.chars().all(|c| c.is_ascii_lowercase()))
            .ok_or_else(|| format!("{JSON}: {field}: an entry lacks its key: {entry}"))?;
        if all.iter().any(|(other, _)| other == key) {
            return Err(format!("{JSON}: {field}: {key} is there twice"));
        }
        all.push((key.to_owned(), read(key, fields)?));
    }
    Ok(all)
}

fn known(key: &str, fields: &Map<String, Value>, known: &[&str]) -> Result<(), String> {
    match fields.keys().find(|field| !known.contains(&field.as_str())) {
        Some(field) => Err(format!("{JSON}: {key}: unknown field {field:?}")),
        None => Ok(()),
    }
}

fn staff(key: &str, fields: &Map<String, Value>) -> Result<String, String> {
    known(key, fields, &["key", "permissions"])?;
    let permissions = match fields.get("permissions") {
        Some(Value::String(all)) if all == "all" => "None".to_owned(),
        permissions => {
            let these = names(permissions, key)?;
            if these.is_empty() {
                return Err(format!("{JSON}: {key}: no permission"));
            }
            format!("Some(&{these:?})")
        }
    };
    Ok(format!(
        "StarterStaff {{ key: {key:?}, permissions: {permissions} }}"
    ))
}

fn category(key: &str, fields: &Map<String, Value>) -> Result<String, String> {
    known(
        key,
        fields,
        &["key", "months", "guarantors", "may_guarantee"],
    )?;
    let months = fields
        .get("months")
        .and_then(Value::as_u64)
        .and_then(|months| u16::try_from(months).ok())
        .filter(|months| *months > 0)
        .ok_or_else(|| format!("{JSON}: {key}: `months` is not a number of months"))?;
    let guarantors = fields
        .get("guarantors")
        .and_then(Value::as_str)
        .and_then(|name| GUARANTORS.iter().find(|(known, _)| *known == name))
        .map(|(_, variant)| variant)
        .ok_or_else(|| format!("{JSON}: {key}: `guarantors` is not one of the three"))?;
    let may_guarantee = fields
        .get("may_guarantee")
        .and_then(Value::as_bool)
        .ok_or_else(|| format!("{JSON}: {key}: `may_guarantee` is not yes or no"))?;
    Ok(format!(
        "StarterCategory {{ key: {key:?}, months: {months}, \
         guarantors: StarterGuarantors::{guarantors}, may_guarantee: {may_guarantee} }}"
    ))
}

/// A list of texts, none of them there twice.
fn names<'a>(value: Option<&'a Value>, at: &str) -> Result<Vec<&'a str>, String> {
    let mut all = Vec::new();
    for name in value
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{JSON}: {at}: a list is missing"))?
    {
        let name = name
            .as_str()
            .ok_or_else(|| format!("{JSON}: {at}: {name} is not a text"))?;
        if all.contains(&name) {
            return Err(format!("{JSON}: {at}: {name} is there twice"));
        }
        all.push(name);
    }
    Ok(all)
}

fn found(among: &[Entry], key: &str, at: &str) -> Result<String, String> {
    among
        .iter()
        .find(|(known, _)| known == key)
        .map(|(_, value)| value.clone())
        .ok_or_else(|| format!("{JSON}: {at}: nothing is named {key:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn lists(staff: &Value, categories: &Value) -> Value {
        json!({ "network_staff": [], "staff_profiles": staff, "categories": categories })
    }

    #[test]
    fn a_profile_offers_what_it_names() {
        let people = read(&lists(
            &json!([{ "key": "all", "permissions": "all" }, { "key": "desk", "permissions": ["holds"] }]),
            &json!([{ "key": "child", "months": 24, "guarantors": "allowed", "may_guarantee": false }]),
        ))
        .unwrap();
        let entry = json!({ "staff": ["desk", "all"], "categories": ["child"] });
        let (staff, categories) = people.offered(&entry, "public").unwrap();
        assert_eq!(
            staff,
            r#"StarterStaff { key: "desk", permissions: Some(&["holds"]) }, StarterStaff { key: "all", permissions: None }"#
        );
        assert!(categories.contains("months: 24, guarantors: StarterGuarantors::Allowed"));
        let unknown = json!({ "staff": ["cook"], "categories": [] });
        let refusal = people.offered(&unknown, "public").unwrap_err();
        assert!(refusal.contains("cook"), "{refusal}");
    }

    #[test]
    fn a_wrong_entry_is_refused_by_what_is_wrong() {
        let refusal =
            |staff: Value, categories: Value| read(&lists(&staff, &categories)).unwrap_err();
        let staff = |permissions: Value| json!([{ "key": "a", "permissions": permissions }]);
        assert!(refusal(staff(json!([])), json!([])).contains("no permission"));
        assert!(refusal(staff(json!("some")), json!([])).contains("list is missing"));
        assert!(refusal(staff(json!(["b", "b"])), json!([])).contains("twice"));
        let category = |months: u32, guarantors: &str| json!([{ "key": "a", "months": months, "guarantors": guarantors, "may_guarantee": true }]);
        assert!(refusal(json!([]), category(0, "never")).contains("months"));
        assert!(refusal(json!([]), category(1, "maybe")).contains("guarantors"));
        assert!(refusal(json!([]), json!([{ "key": "a", "name": "A" }])).contains("name"));
    }
}
