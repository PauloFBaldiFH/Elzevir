// SPDX-License-Identifier: GPL-3.0-or-later
//! The choice registry, `data/elzevir/policy-choices.json` (ADR 0021, item 6; evolution
//! roadmap item W1-8a): read and validated here, generated into `elzevir-data` by `codegen`.
//!
//! Validation refuses what would make the registry lie: a key twice, a type or value it does
//! not know, a Koha origin that is not a preference of the pinned inventory, a default other
//! than Koha's, an exception by level before roadmap item `R-03` turns exceptions on, and a
//! Fluent ID that either language lacks.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use serde_json::Value;

/// The committed registry.
pub(crate) const JSON: &str = "data/elzevir/policy-choices.json";

/// The domains that have a settings row (ADR 0021, item 4). Later groups add theirs.
const DOMAINS: [(&str, &str); 5] = [
    ("circulation", "Circulation"),
    ("opac", "Opac"),
    ("staff", "Staff"),
    ("catalog", "Catalog"),
    ("technical", "Technical"),
];

/// The enumerations generated and the domains each holds, so that code which matches every
/// choice of a screen never has to answer for another's: the page of the policy choices
/// shows those of [`ChoiceKey`], whatever row keeps them, and the catalog has its own pages.
///
/// [`ChoiceKey`]: elzevir_data::policy_choice::ChoiceKey
const ENUMS: [(&str, &[&str]); 2] = [
    ("ChoiceKey", &["Circulation", "Opac", "Staff", "Technical"]),
    ("CatalogChoiceKey", &["Catalog"]),
];

/// Moments of application, by their registry name.
const MOMENTS: [(&str, &str); 1] = [("next_operations", "NextOperations")];

/// Sensitivities, by their registry name.
const SENSITIVITIES: [(&str, &str); 3] = [
    ("ordinary", "Ordinary"),
    ("money", "Money"),
    ("patron_block", "PatronBlock"),
];

/// The staff permissions that may change a choice, by their registry name.
const PERMISSIONS: [(&str, &str); 5] = [
    ("circulation_policy", "CirculationPolicy"),
    ("money_policy", "MoneyPolicy"),
    ("privacy_policy", "PrivacyPolicy"),
    ("catalog_policy", "CatalogPolicy"),
    ("system", "System"),
];

/// Channels, by their registry name, in the order the generated lists keep.
const CHANNELS: [(&str, &str); 7] = [
    ("desk", "Desk"),
    ("opac", "Opac"),
    ("api", "Api"),
    ("sip2", "Sip2"),
    ("periodic_run", "PeriodicRun"),
    ("catalog", "Catalog"),
    ("harvest", "Harvest"),
];

/// The levels an exception may be for, in the order `RuleScope` has them.
const LEVELS: [(&str, &str); 2] = [("branch", "Branch"), ("patron_category", "PatronCategory")];

/// One validated choice.
pub(crate) struct Choice {
    key: String,
    variant: String,
    domain: &'static str,
    column: String,
    value: String,
    /// The levels allowed an exception.
    exceptions: Vec<&'static str>,
    koha_origin: Vec<String>,
    /// Fluent ID of the reason why Koha has no preference for it, when `koha_origin` is empty.
    no_koha_origin: Option<String>,
    koha_job: Option<String>,
    effect: String,
    moment: &'static str,
    fluent: [String; 3],
    permission: &'static str,
    sensitivity: &'static str,
    consumers: Vec<&'static str>,
}

impl Choice {
    /// The stable key.
    pub(crate) fn key(&self) -> &str {
        &self.key
    }

    /// The name of the choice in its enumeration.
    pub(crate) fn variant(&self) -> &str {
        &self.variant
    }

    /// The Fluent IDs the choice names: group, question, search words and, for a choice
    /// without a Koha origin, the reason.
    pub(crate) fn fluent_keys(&self) -> impl Iterator<Item = &str> {
        self.fluent
            .iter()
            .chain(&self.no_koha_origin)
            .map(String::as_str)
    }
}

fn text<'a>(value: &'a Value, name: &str, at: &str) -> Result<&'a str, String> {
    value
        .get(name)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .ok_or_else(|| format!("{JSON}: {at}: `{name}` is missing or empty"))
}

fn named(
    value: &Value,
    name: &str,
    at: &str,
    allowed: &[(&str, &'static str)],
) -> Result<&'static str, String> {
    let found = text(value, name, at)?;
    lookup(found, name, at, allowed)
}

fn lookup(
    found: &str,
    name: &str,
    at: &str,
    allowed: &[(&str, &'static str)],
) -> Result<&'static str, String> {
    allowed
        .iter()
        .find(|(registry, _)| *registry == found)
        .map(|(_, variant)| *variant)
        .ok_or_else(|| {
            let names: Vec<&str> = allowed.iter().map(|(registry, _)| *registry).collect();
            format!("{JSON}: {at}: `{name}` is {found:?}, expected one of {names:?}")
        })
}

fn snake_case(text: &str) -> bool {
    text.chars().next().is_some_and(|c| c.is_ascii_lowercase())
        && text
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// `domain.group.name`, each part in `snake_case`, the domain one with a settings row.
fn key_parts<'a>(key: &'a str, at: &str) -> Result<(&'static str, &'a str), String> {
    let parts: Vec<&str> = key.split('.').collect();
    let [domain, group, column] = parts.as_slice() else {
        return Err(format!(
            "{JSON}: {at}: key {key:?} is not `domain.group.name`"
        ));
    };
    if ![domain, group, column].iter().all(|part| snake_case(part)) {
        return Err(format!("{JSON}: {at}: key {key:?} is not in snake_case"));
    }
    Ok((lookup(domain, "key", at, &DOMAINS)?, column))
}

/// A roadmap item, such as `W2-20` or `R-03`.
fn roadmap_item(text: &str) -> bool {
    text.split_once('-').is_some_and(|(wave, number)| {
        wave.chars().next().is_some_and(|c| c.is_ascii_uppercase())
            && wave.chars().all(|c| c.is_ascii_alphanumeric())
            && !number.is_empty()
            && number.chars().all(|c| c.is_ascii_alphanumeric())
    })
}

/// The effect, as the Rust expression of an `elzevir_data::policy_choice::ChoiceEffect`.
fn effect(value: &Value, at: &str) -> Result<String, String> {
    let item = |variant: &str, item: &Value| match item.as_str() {
        Some(item) if roadmap_item(item) => Ok(format!("ChoiceEffect::{variant}({item:?})")),
        _ => Err(format!(
            "{JSON}: {at}: a choice without effect names the roadmap item that gives it one"
        )),
    };
    match value.get("effect") {
        Some(Value::String(effect)) if effect == "decides" => {
            Ok("ChoiceEffect::Decides".to_owned())
        }
        Some(Value::String(effect)) if effect == "annotation" => {
            Ok("ChoiceEffect::Note".to_owned())
        }
        Some(Value::Object(object)) if object.len() == 1 => match object.iter().next() {
            Some((name, roadmap)) if name == "stored_without_effect" => {
                item("StoredWithoutEffect", roadmap)
            }
            Some((name, roadmap)) if name == "hidden" => item("Hidden", roadmap),
            _ => Err(format!("{JSON}: {at}: unknown `effect`")),
        },
        _ => Err(format!(
            "{JSON}: {at}: `effect` is \"decides\", \"annotation\", \
             {{\"stored_without_effect\": item}} or {{\"hidden\": item}}"
        )),
    }
}

/// The type and Koha default, as the Rust expression of a `ChoiceType`, checked against the
/// default of every Koha origin.
fn value_type(value: &Value, at: &str, koha_defaults: &[&str]) -> Result<String, String> {
    match text(value, "type", at)? {
        "boolean" => {
            let default = value
                .get("koha_default")
                .and_then(Value::as_bool)
                .ok_or_else(|| format!("{JSON}: {at}: a boolean needs a boolean `koha_default`"))?;
            let koha = if default { "1" } else { "0" };
            // What Koha's empty preference stands for, when it holds more than a yes or no.
            let empty = value.get("koha_empty").and_then(Value::as_bool);
            let same = |found: &str| found == koha || (found.is_empty() && empty == Some(default));
            // Koha's own value, when it names what the choice answers with yes or no.
            if let Some(each) = value.get("koha_defaults") {
                each_default(value, each, at, koha_defaults)?;
            } else if let Some(other) = koha_defaults.iter().find(|found| !same(found)) {
                return Err(format!(
                    "{JSON}: {at}: `koha_default` is {default}, but Koha installs {other:?}"
                ));
            }
            Ok(format!("ChoiceType::Boolean {{ koha_default: {default} }}"))
        }
        "money_limit" => {
            let default = value
                .get("koha_default")
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    format!("{JSON}: {at}: a money_limit needs Koha's text as `koha_default`")
                })?;
            if let Some(other) = koha_defaults.iter().find(|found| **found != default) {
                return Err(format!(
                    "{JSON}: {at}: `koha_default` is {default:?}, but Koha installs {other:?}"
                ));
            }
            let cents = cents(default).map_err(|error| format!("{JSON}: {at}: {error}"))?;
            Ok(format!(
                "ChoiceType::MoneyLimit {{ koha_default_cents: {cents:?} }}"
            ))
        }
        "options" => options(value, at, koha_defaults),
        "whole_number" => whole_number(value, at, koha_defaults),
        "option_set" => option_set(value, at, koha_defaults),
        "text" => free_text(value, at, koha_defaults),
        other => Err(format!(
            "{JSON}: {at}: type {other:?} is not supported yet; add it to ChoiceType first"
        )),
    }
}

/// A text in a form the server reads, with Koha's own default.
fn free_text(value: &Value, at: &str, koha_defaults: &[&str]) -> Result<String, String> {
    let format = match text(value, "format", at)? {
        "networks" => "Networks",
        "organization_code" => "OrganizationCode",
        "email" => "Email",
        "paragraph" => "Paragraph",
        "lines" => "Lines",
        "marc_field" => "MarcField",
        "term_page" => "TermPage",
        "sites" => "Sites",
        other => {
            return Err(format!(
                "{JSON}: {at}: format {other:?} is not supported yet; add it to TextFormat first"
            ));
        }
    };
    let default = value
        .get("koha_default")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{JSON}: {at}: a text needs Koha's text as `koha_default`"))?;
    if let Some(each) = value.get("koha_defaults") {
        each_default(value, each, at, koha_defaults)?;
    } else if let Some(other) = koha_defaults.iter().find(|found| **found != default) {
        return Err(format!(
            "{JSON}: {at}: `koha_default` is {default:?}, but Koha installs {other:?}"
        ));
    }
    Ok(format!(
        "ChoiceType::Text {{ format: TextFormat::{format}, koha_default: {default:?} }}"
    ))
}

/// A closed list of values, as Koha's `Choice` preferences name them, with Koha's default
/// among them.
fn options(value: &Value, at: &str, koha_defaults: &[&str]) -> Result<String, String> {
    let values = strings(value, "options", at)?;
    // Koha's own names, which are words of ASCII letters and digits (`noFinesWhenClosed`),
    // a weekday's being its number.
    let named = |name: &&str| {
        let word = name.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
        let number = !name.is_empty() && name.chars().all(|c| c.is_ascii_digit());
        word || number
    };
    let mut unique = values.clone();
    unique.sort_unstable();
    unique.dedup();
    if values.len() < 2 || unique.len() != values.len() || !values.iter().all(named) {
        return Err(format!(
            "{JSON}: {at}: `options` names at least two different values, each a word of ASCII letters and digits"
        ));
    }
    let default = text(value, "koha_default", at)?;
    if !values.contains(&default) {
        return Err(format!(
            "{JSON}: {at}: `koha_default` {default:?} is not one of the `options`"
        ));
    }
    // The option Koha's empty preference stands for, such as a "disabled" with no name.
    let empty = match value.get("koha_empty") {
        Some(_) => Some(text(value, "koha_empty", at)?),
        None => None,
    };
    if let Some(name) = empty.filter(|name| !values.contains(name)) {
        return Err(format!(
            "{JSON}: {at}: `koha_empty` {name:?} is not one of the `options`"
        ));
    }
    // The option Koha's "no" (`0`) stands for, where Elzevir's choice says more than yes or no.
    let off = match value.get("koha_off") {
        Some(_) => Some(text(value, "koha_off", at)?),
        None => None,
    };
    if let Some(name) = off.filter(|name| !values.contains(name)) {
        return Err(format!(
            "{JSON}: {at}: `koha_off` {name:?} is not one of the `options`"
        ));
    }
    let same = |found: &str| {
        found == default
            || (found.is_empty() && empty == Some(default))
            || (found == "0" && off == Some(default))
    };
    if let Some(each) = value.get("koha_defaults") {
        each_default(value, each, at, koha_defaults)?;
    } else if let Some(other) = koha_defaults.iter().find(|found| !same(found)) {
        return Err(format!(
            "{JSON}: {at}: `koha_default` is {default:?}, but Koha installs {other:?}"
        ));
    }
    Ok(format!(
        "ChoiceType::Options {{ values: &{values:?}, koha_default: {default:?} }}"
    ))
}

/// `koha_defaults`, for a choice that answers in words of its own what Koha asks in one
/// preference or more: the text Koha installs in each of them, checked against Koha. The
/// reader of the switch proves that together they give the `koha_default`.
fn each_default(
    value: &Value,
    each: &Value,
    at: &str,
    koha_defaults: &[&str],
) -> Result<(), String> {
    let origin = strings(value, "koha_origin", at)?;
    let named = each.as_object().ok_or_else(|| {
        format!("{JSON}: {at}: `koha_defaults` gives the default of each `koha_origin`")
    })?;
    if named.len() != origin.len() {
        return Err(format!(
            "{JSON}: {at}: `koha_defaults` gives the default of each `koha_origin`, and of nothing else"
        ));
    }
    for (name, koha) in origin.iter().zip(koha_defaults) {
        let written = named.get(*name).and_then(Value::as_str);
        if written != Some(*koha) {
            return Err(format!(
                "{JSON}: {at}: `koha_defaults` has {written:?} for {name}, but Koha installs {koha:?}"
            ));
        }
    }
    Ok(())
}

/// Koha's text of a default, checked against every Koha origin, or against `koha_defaults`
/// when the choice joins preferences that say different things.
fn same_default<'a>(value: &'a Value, at: &str, koha_defaults: &[&str]) -> Result<&'a str, String> {
    let default = value
        .get("koha_default")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{JSON}: {at}: `koha_default` is Koha's text"))?;
    if let Some(each) = value.get("koha_defaults") {
        each_default(value, each, at, koha_defaults)?;
    } else if let Some(other) = koha_defaults.iter().find(|found| **found != default) {
        return Err(format!(
            "{JSON}: {at}: `koha_default` is {default:?}, but Koha installs {other:?}"
        ));
    }
    Ok(default)
}

/// A whole number of something, such as days or holds; Koha's `integer` preferences, where
/// an empty value is read as 0 (`|| 0`). With `"unit": "minutes"` the text is a time.
fn whole_number(value: &Value, at: &str, koha_defaults: &[&str]) -> Result<String, String> {
    let default = same_default(value, at, koha_defaults)?;
    let minutes = match value.get("unit").and_then(Value::as_str) {
        Some("minutes") => true,
        None if value.get("unit").is_none() => false,
        _ => {
            return Err(format!(
                "{JSON}: {at}: `unit` is `minutes`, or is left out for a plain number"
            ));
        }
    };
    let number: u32 = if minutes {
        // Koha writes days as `1d` (`C4::Auth::_timeout_syspref`).
        default
            .strip_suffix('d')
            .and_then(|days| days.parse::<u32>().ok())
            .and_then(|days| days.checked_mul(24 * 60))
            .ok_or_else(|| {
                format!("{JSON}: {at}: `koha_default` {default:?} is not a number of days")
            })?
    } else if default.is_empty() {
        0
    } else {
        default.parse().map_err(|_| {
            format!("{JSON}: {at}: `koha_default` {default:?} is not a whole number")
        })?
    };
    Ok(format!(
        "ChoiceType::WholeNumber {{ koha_default: {number} }}"
    ))
}

/// `koha_each`, for a set each option of which is a yes or no preference of Koha: the
/// preference of each option, in the order of `koha_origin`. The default is what Koha
/// installs on.
fn yes_or_no_default<'a>(
    value: &'a Value,
    each: &Value,
    at: &str,
    koha_defaults: &[&str],
) -> Result<&'a str, String> {
    let options = strings(value, "options", at)?;
    let origin = strings(value, "koha_origin", at)?;
    let named = |option: &str| each.get(option).and_then(Value::as_str);
    if each
        .as_object()
        .is_none_or(|each| each.len() != options.len())
        || !options
            .iter()
            .copied()
            .map(named)
            .eq(origin.iter().copied().map(Some))
    {
        return Err(format!(
            "{JSON}: {at}: `koha_each` names the preference of each option, in the order of `koha_origin`"
        ));
    }
    let on: Vec<&str> = options
        .iter()
        .zip(koha_defaults)
        .filter(|(_, koha)| **koha == "1")
        .map(|(option, _)| *option)
        .collect();
    let default = text(value, "koha_default", at)?;
    if default != on.join(",") {
        return Err(format!(
            "{JSON}: {at}: `koha_default` is {default:?}, but Koha installs {on:?} on"
        ));
    }
    Ok(default)
}

/// Any of a closed list of values; Koha's `multiple` preferences, stored as the names
/// joined by commas, Koha's default among them. Koha joins the columns of its field
/// preferences by bars.
fn option_set(value: &Value, at: &str, koha_defaults: &[&str]) -> Result<String, String> {
    let values = strings(value, "options", at)?;
    let named = |name: &&str| {
        name.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    };
    let mut unique = values.clone();
    unique.sort_unstable();
    unique.dedup();
    // The places of a set are kept in one number.
    if values.is_empty()
        || values.len() > 32
        || unique.len() != values.len()
        || !values.iter().all(named)
    {
        return Err(format!(
            "{JSON}: {at}: `options` names one to 32 different values, each a word of ASCII letters and digits"
        ));
    }
    let default = match value.get("koha_each") {
        Some(each) => yes_or_no_default(value, each, at, koha_defaults)?,
        None => same_default(value, at, koha_defaults)?,
    };
    // Names Koha lists that Elzevir always applies, such as a surname nobody may leave out:
    // no option of the choice, so they do not count in its default. So are the columns that
    // are part of an option's field, such as the city of an address.
    let always = match value.get("koha_always") {
        Some(_) => strings(value, "koha_always", at)?,
        None => Vec::new(),
    };
    if let Some(offered) = always.iter().find(|name| values.contains(name)) {
        return Err(format!(
            "{JSON}: {at}: `koha_always` names {offered:?}, which is one of the `options`"
        ));
    }
    let chosen: Vec<&str> = default
        .split([',', '|'])
        .filter(|name| !name.is_empty() && !always.contains(name))
        .collect();
    if let Some(unknown) = chosen.iter().find(|name| !values.contains(name)) {
        return Err(format!(
            "{JSON}: {at}: `koha_default` names {unknown:?}, which is not one of the `options`"
        ));
    }
    Ok(format!(
        "ChoiceType::OptionSet {{ values: &{values:?}, koha_default: &{chosen:?} }}"
    ))
}

/// A default amount as Koha installs it, in cents: empty and `0`, false in Perl, are no
/// limit (`None`); `0.00` is a limit of zero.
/// Only whole units with up to two decimals are accepted, which is how Koha writes them.
fn cents(text: &str) -> Result<Option<i64>, String> {
    let wrong = || format!("{text:?} is not an amount");
    if text.is_empty() || text == "0" {
        return Ok(None);
    }
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    let digits = |part: &str| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit());
    if !digits(whole)
        || whole.len() > 12
        || fraction.len() > 2
        || !(fraction.is_empty() || digits(fraction))
    {
        return Err(wrong());
    }
    let units: i64 = whole.parse().map_err(|_| wrong())?;
    let fraction: i64 = format!("{fraction:0<2}").parse().map_err(|_| wrong())?;
    Ok(Some(units * 100 + fraction))
}

fn strings<'a>(value: &'a Value, name: &str, at: &str) -> Result<Vec<&'a str>, String> {
    value
        .get(name)
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{JSON}: {at}: `{name}` is not a list"))?
        .iter()
        .map(|item| {
            item.as_str()
                .filter(|item| !item.is_empty())
                .ok_or_else(|| format!("{JSON}: {at}: `{name}` holds a non-text item"))
        })
        .collect()
}

/// The defaults of the Koha preferences named, refusing a name the inventory lacks.
fn koha_defaults<'a>(
    names: &[&str],
    inventory: &'a Value,
    at: &str,
) -> Result<Vec<&'a str>, String> {
    let preferences = inventory
        .get("sysprefs")
        .and_then(Value::as_array)
        .ok_or("the Koha preference inventory has no sysprefs array")?;
    names
        .iter()
        .map(|name| {
            preferences
                .iter()
                .find(|preference| preference.get("name").and_then(Value::as_str) == Some(name))
                .and_then(|preference| preference.get("default").and_then(Value::as_str))
                .ok_or_else(|| {
                    format!("{JSON}: {at}: {name:?} is not a preference of the Koha inventory")
                })
        })
        .collect()
}

/// The Fluent ID of the reason why Koha has nothing for a choice. Each choice says where it
/// comes from in exactly one way: Koha preferences, the option of a Koha job, or this reason
/// (policy-choices.md, items 28 and 32).
fn no_origin(
    value: &Value,
    origin: &[&str],
    job: bool,
    at: &str,
) -> Result<Option<String>, String> {
    let reason = match value.get("no_koha_origin") {
        None => None,
        Some(_) => Some(text(value, "no_koha_origin", at)?.to_owned()),
    };
    if [!origin.is_empty(), job, reason.is_some()]
        .iter()
        .filter(|given| **given)
        .count()
        != 1
    {
        return Err(format!(
            "{JSON}: {at}: a choice gives exactly one of these: `koha_origin` names at least one \
             Koha preference, `koha_job` names the option of a Koha job, or `no_koha_origin` says \
             why there is neither"
        ));
    }
    Ok(reason)
}

fn choice(value: &Value, index: usize, inventory: &Value) -> Result<Choice, String> {
    let at = format!("choices[{index}]");
    let key = text(value, "key", &at)?;
    let (domain, column) = key_parts(key, &at)?;
    let origin = strings(value, "koha_origin", &at)?;
    // Some of Koha's institutional choices are options of a scheduled job, not preferences.
    let job = match value.get("koha_job") {
        None => None,
        Some(_) => Some(text(value, "koha_job", &at)?.to_owned()),
    };
    let no_koha_origin = no_origin(value, &origin, job.is_some(), &at)?;
    let defaults = koha_defaults(&origin, inventory, &at)?;
    let exceptions = levels(value, domain, &at)?;
    let mut consumers = strings(value, "consumers", &at)?
        .into_iter()
        .map(|channel| lookup(channel, "consumers", &at, &CHANNELS))
        .collect::<Result<Vec<_>, _>>()?;
    let count = consumers.len();
    consumers.sort_by_key(|variant| CHANNELS.iter().position(|(_, known)| known == variant));
    consumers.dedup();
    if consumers.is_empty() || consumers.len() != count {
        return Err(format!(
            "{JSON}: {at}: `consumers` names each channel once, at least one"
        ));
    }
    Ok(Choice {
        key: key.to_owned(),
        variant: crate::codegen::camel_case(column),
        domain,
        column: column.to_owned(),
        value: value_type(value, &at, &defaults)?,
        exceptions,
        koha_origin: origin.into_iter().map(str::to_owned).collect(),
        koha_job: job,
        no_koha_origin,
        effect: effect(value, &at)?,
        moment: named(value, "moment", &at, &MOMENTS)?,
        fluent: [
            text(value, "group", &at)?.to_owned(),
            text(value, "question", &at)?.to_owned(),
            text(value, "search_words", &at)?.to_owned(),
        ],
        permission: named(value, "permission", &at, &PERMISSIONS)?,
        sensitivity: named(value, "sensitivity", &at, &SENSITIVITIES)?,
        consumers,
    })
}

/// The levels allowed an exception (ADR 0021, item 5), in the order of the levels. Only the
/// circulation choices have a table of them.
fn levels(value: &Value, domain: &str, at: &str) -> Result<Vec<&'static str>, String> {
    let mut levels = strings(value, "exceptions", at)?
        .into_iter()
        .map(|level| lookup(level, "exceptions", at, &LEVELS))
        .collect::<Result<Vec<_>, _>>()?;
    let count = levels.len();
    levels.sort_unstable();
    levels.dedup();
    if levels.len() != count {
        return Err(format!("{JSON}: {at}: `exceptions` names each level once"));
    }
    if !levels.is_empty() && domain != "Circulation" {
        return Err(format!(
            "{JSON}: {at}: only a circulation choice may have exceptions by level"
        ));
    }
    Ok(levels)
}

/// Reads and validates the registry; the choices come back sorted by key.
pub(crate) fn read(json: &Value, inventory: &Value) -> Result<Vec<Choice>, String> {
    let mut choices = json
        .get("choices")
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{JSON}: `choices` is missing"))?
        .iter()
        .enumerate()
        .map(|(index, value)| choice(value, index, inventory))
        .collect::<Result<Vec<_>, _>>()?;
    choices.sort_by(|a, b| a.key.cmp(&b.key));
    let mut seen = BTreeSet::new();
    for choice in &choices {
        // Two keys of different domains may end alike, but the Rust variant must be unique.
        if !seen.insert(choice.variant.as_str()) {
            return Err(format!(
                "{JSON}: two choices end in `{}`; a choice's last part is unique",
                choice.column
            ));
        }
    }
    Ok(choices)
}

/// Refuses a Fluent ID of the registry that a language file lacks.
pub(crate) fn check_fluent(choices: &[Choice], files: &[(&str, String)]) -> Result<(), String> {
    let mut errors = Vec::new();
    for (path, source) in files {
        let keys = crate::entries::fluent_keys(source);
        for key in choices.iter().flat_map(Choice::fluent_keys) {
            if !keys.contains(key) {
                errors.push(format!("{path}: no message {key:?} for {JSON}"));
            }
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

/// The generated `policy_choices.rs`.
pub(crate) fn generate(choices: &[Choice], header: &str) -> Result<String, String> {
    let error = |e: std::fmt::Error| e.to_string();
    let mut out = header.to_owned();
    write!(
        out,
        "//! The choice registry (ADR 0021, item 6), from `{JSON}`.\n\n\
         use crate::RuleScope;\n\
         use crate::policy_choice::{{\n\
             Channel, ChoiceDomain, ChoiceEffect, ChoiceInfo, ChoicePermission, ChoiceType, Moment, Sensitivity, TextFormat,\n\
         }};\n\n\
         /// The levels of a choice without exceptions, most of them.\n\
         const NO_EXCEPTION: &[RuleScope] = &[];\n"
    )
    .map_err(error)?;
    // One constant per choice keeps `info` one line per choice, however many there are.
    for choice in choices {
        constant(&mut out, choice).map_err(error)?;
    }
    for (name, domains) in ENUMS {
        let own: Vec<&Choice> = choices
            .iter()
            .filter(|choice| domains.contains(&choice.domain))
            .collect();
        if !own.is_empty() {
            enumeration(&mut out, name, domains, &own).map_err(error)?;
        }
    }
    Ok(out)
}

/// The constant that holds what the registry declares about `choice`.
fn constant(out: &mut String, choice: &Choice) -> std::fmt::Result {
    let consumers = choice
        .consumers
        .iter()
        .map(|channel| format!("Channel::{channel}"))
        .collect::<Vec<_>>()
        .join(", ");
    let exceptions = if choice.exceptions.is_empty() {
        "NO_EXCEPTION".to_owned()
    } else {
        let levels: Vec<String> = choice
            .exceptions
            .iter()
            .map(|level| format!("RuleScope::{level}"))
            .collect();
        format!("&[{}]", levels.join(", "))
    };
    let [group, question, search_words] = &choice.fluent;
    writeln!(
        out,
        "\n/// `{}`.\nconst {}: ChoiceInfo = ChoiceInfo {{ key: {:?}, \
         domain: ChoiceDomain::{}, column: {:?}, \
         value: {}, exceptions: {exceptions}, koha_origin: &{:?}, koha_job: {:?}, no_koha_origin: {:?}, effect: {}, \
         moment: Moment::{}, group: {group:?}, question: {question:?}, \
         search_words: {search_words:?}, permission: ChoicePermission::{}, \
         sensitivity: Sensitivity::{}, consumers: &[{consumers}] }};",
        choice.key,
        choice.column.to_uppercase(),
        choice.key,
        choice.domain,
        choice.column,
        choice.value,
        choice.koha_origin,
        choice.koha_job,
        choice.no_koha_origin,
        choice.effect,
        choice.moment,
        choice.permission,
        choice.sensitivity,
    )
}

/// The enumeration `name` of the choices of one domain, with its table.
fn enumeration(
    out: &mut String,
    name: &str,
    domains: &[&str],
    choices: &[&Choice],
) -> std::fmt::Result {
    write!(
        out,
        "\n/// A policy choice of {}, one per entry of the registry.\n\
         #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]\n\
         pub enum {name} {{\n",
        domains
            .iter()
            .map(|domain| format!("`{}`", domain.to_lowercase()))
            .collect::<Vec<_>>()
            .join(" or ")
    )?;
    for choice in choices {
        writeln!(out, "    /// `{}`.\n    {},", choice.key, choice.variant)?;
    }
    write!(
        out,
        "}}\n\nimpl {name} {{\n\
         /// Every choice, sorted by key.\n\
         pub const ALL: [Self; {}] = [\n",
        choices.len()
    )?;
    for choice in choices {
        writeln!(out, "Self::{},", choice.variant)?;
    }
    // Clippy counts the `match` and its closing brace besides each choice, which takes three
    // lines when it is wider than rustfmt lets a line be.
    let lines: usize = choices
        .iter()
        .map(|choice| {
            let width =
                "            Self:: => &,".len() + choice.variant.len() + choice.column.len();
            if width > 100 { 3 } else { 1 }
        })
        .sum();
    let long = if lines + 2 > 100 {
        "#[expect(clippy::too_many_lines, reason = \"one line for each choice\")]\n"
    } else {
        ""
    };
    write!(
        out,
        "];\n\n\
         /// What the registry declares about this choice.\n\
         #[must_use]\n{long}\
         pub const fn info(self) -> &'static ChoiceInfo {{\n\
         match self {{\n",
    )?;
    for choice in choices {
        writeln!(
            out,
            "Self::{} => &{},",
            choice.variant,
            choice.column.to_uppercase()
        )?;
    }
    out.push_str(
        "}\n}\n\n\
         /// Looks a choice up by its stable key.\n\
         #[must_use]\n\
         pub fn from_key(key: &str) -> Option<Self> {\n\
         Self::ALL.iter().copied().find(|choice| choice.key() == key)\n}\n}\n",
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn inventory() -> Value {
        json!({ "sysprefs": [
            { "name": "ReturnBeforeExpiry", "default": "0" },
            { "name": "AllowFineOverride", "default": "0" }
        ] })
    }

    fn entry() -> Value {
        json!({
            "key": "circulation.due_date.return_before_expiry",
            "type": "boolean",
            "koha_default": false,
            "exceptions": [],
            "koha_origin": ["ReturnBeforeExpiry"],
            "effect": "decides",
            "moment": "next_operations",
            "group": "g",
            "question": "q",
            "search_words": "s",
            "permission": "circulation_policy",
            "sensitivity": "ordinary",
            "consumers": ["sip2", "desk"]
        })
    }

    /// A choice Koha keeps as an option of a job names it, and has an enumeration of its
    /// domain.
    #[test]
    fn a_choice_of_another_domain_has_its_own_enumeration() {
        let mut other = entry();
        other["key"] = json!("catalog.bin.bin_days");
        other["type"] = json!("whole_number");
        other["koha_default"] = json!("0");
        other["koha_origin"] = json!([]);
        other["koha_job"] = json!("cleanup_database.pl --deleted-catalog");
        other["consumers"] = json!(["catalog"]);
        let choices = read(&json!({ "choices": [entry(), other] }), &inventory()).unwrap();
        let source = generate(&choices, "").unwrap();
        assert!(source.contains("pub enum ChoiceKey {\n    /// `circulation."));
        assert!(source.contains("pub enum CatalogChoiceKey {\n    /// `catalog.bin.bin_days`."));
        assert!(source.contains(r#"koha_job: Some("cleanup_database.pl --deleted-catalog")"#));
        assert!(source.contains("consumers: &[Channel::Catalog]"));
    }

    fn refusal(change: impl FnOnce(&mut Value)) -> String {
        let mut value = entry();
        change(&mut value);
        match read(&json!({ "choices": [value] }), &inventory()) {
            Ok(_) => panic!("accepted"),
            Err(error) => error,
        }
    }

    #[test]
    fn a_valid_entry_generates_its_variant_and_ordered_channels() {
        let choices = read(&json!({ "choices": [entry()] }), &inventory()).unwrap();
        let source = generate(&choices, "").unwrap();
        assert!(source.contains("ReturnBeforeExpiry,"));
        assert!(source.contains("consumers: &[Channel::Desk, Channel::Sip2]"));
        assert!(source.contains("ChoiceType::Boolean { koha_default: false }"));
    }

    #[test]
    fn a_choice_names_the_levels_that_may_have_an_exception() {
        let mut value = entry();
        value["exceptions"] = json!(["patron_category", "branch"]);
        let choices = read(&json!({ "choices": [value] }), &inventory()).unwrap();
        let source = generate(&choices, "").unwrap();
        assert!(
            source.contains("exceptions: &[RuleScope::Branch, RuleScope::PatronCategory],"),
            "{source}"
        );
    }

    /// A choice Koha keeps as an option of a script, with no preference to compare.
    #[test]
    fn a_choice_may_come_from_an_option_of_a_koha_job() {
        let mut value = entry();
        value["koha_origin"] = json!([]);
        value["koha_job"] = json!("misc/cronjobs/holds/holds_reminder.pl");
        let choices = read(&json!({ "choices": [value] }), &inventory()).unwrap();
        let source = generate(&choices, "").unwrap();
        assert!(source.contains("koha_job: Some(\"misc/cronjobs/holds/holds_reminder.pl\")"));
    }

    #[test]
    fn refuses_what_would_make_the_registry_lie() {
        assert!(
            refusal(|v| v["key"] = json!("circulation.return_before_expiry"))
                .contains("domain.group.name")
        );
        assert!(refusal(|v| v["key"] = json!("reports.due_date.x")).contains("expected one of"));
        assert!(
            refusal(|v| v["koha_origin"] = json!(["NoSuchPreference"]))
                .contains("not a preference")
        );
        assert!(refusal(|v| v["koha_origin"] = json!([])).contains("at least one"));
        assert!(refusal(|v| v["koha_job"] = json!("job.pl --days")).contains("koha_job"));
        assert!(refusal(|v| v["no_koha_origin"] = json!("why")).contains("exactly one"));
        assert!(refusal(|v| v["koha_default"] = json!(true)).contains("Koha installs"));
        assert!(refusal(|v| v["type"] = json!("money")).contains("not supported yet"));
        assert!(
            refusal(|v| {
                v["type"] = json!("money_limit");
                v["koha_default"] = json!("5");
            })
            .contains("Koha installs")
        );
        assert!(refusal(|v| v["exceptions"] = json!(["policy"])).contains("expected one of"));
        assert!(refusal(|v| v["exceptions"] = json!(["branch", "branch"])).contains("once"));
        assert!(
            refusal(|v| {
                v["key"] = json!("catalog.due_date.return_before_expiry");
                v["exceptions"] = json!(["branch"]);
            })
            .contains("only a circulation choice")
        );
        assert!(refusal(|v| v["effect"] = json!({ "hidden": "later" })).contains("roadmap item"));
        assert!(refusal(|v| v["consumers"] = json!(["desk", "desk"])).contains("once"));
        assert!(refusal(|v| v["consumers"] = json!([])).contains("once"));
        assert!(refusal(|v| v["permission"] = json!("nobody")).contains("expected one of"));
        assert!(refusal(|v| v["moment"] = json!("now")).contains("expected one of"));
    }

    #[test]
    fn one_choice_for_two_preferences_gives_the_default_of_each() {
        let with = |defaults: Value| {
            let mut value = entry();
            value["type"] = json!("options");
            value["options"] = json!(["neither", "either"]);
            value["koha_default"] = json!("neither");
            value["koha_origin"] = json!(["ReturnBeforeExpiry", "AllowFineOverride"]);
            value["koha_defaults"] = defaults;
            read(&json!({ "choices": [value] }), &inventory())
                .err()
                .unwrap_or_default()
        };
        let both = json!({ "ReturnBeforeExpiry": "0", "AllowFineOverride": "0" });
        assert_eq!(with(both), "");
        let wrong = json!({ "ReturnBeforeExpiry": "0", "AllowFineOverride": "1" });
        assert!(with(wrong).contains("Koha installs"));
        assert!(with(json!({ "ReturnBeforeExpiry": "0" })).contains("of each"));
    }

    #[test]
    fn a_money_limit_is_generated_in_cents() {
        let mut value = entry();
        value["type"] = json!("money_limit");
        value["koha_default"] = json!("5");
        value["koha_origin"] = json!(["maxoutstanding"]);
        let mut inventory = inventory();
        inventory["sysprefs"]
            .as_array_mut()
            .unwrap()
            .push(json!({ "name": "maxoutstanding", "default": "5" }));
        let choices = read(&json!({ "choices": [value] }), &inventory).unwrap();
        assert!(
            generate(&choices, "")
                .unwrap()
                .contains("ChoiceType::MoneyLimit { koha_default_cents: Some(500) }")
        );
        assert_eq!(cents(""), Ok(None));
        assert_eq!(cents("0"), Ok(None));
        assert_eq!(cents("0.00"), Ok(Some(0)));
        assert_eq!(cents("2.5"), Ok(Some(250)));
        assert_eq!(cents("100"), Ok(Some(10_000)));
        assert!(cents("-1").is_err());
        assert!(cents("1.234").is_err());
    }

    #[test]
    fn options_are_generated_with_kohas_default_among_them() {
        let with = |options: Value, default: &str| {
            let mut value = entry();
            value["type"] = json!("options");
            value["options"] = options;
            value["koha_default"] = json!(default);
            value["koha_origin"] = json!(["OverduesBlockRenewing"]);
            let mut inventory = inventory();
            inventory["sysprefs"]
                .as_array_mut()
                .unwrap()
                .push(json!({ "name": "OverduesBlockRenewing", "default": "allow" }));
            read(&json!({ "choices": [value] }), &inventory)
        };
        let choices = with(json!(["allow", "block", "blockitem"]), "allow").unwrap();
        assert!(generate(&choices, "").unwrap().contains(
            r#"ChoiceType::Options { values: &["allow", "block", "blockitem"], koha_default: "allow" }"#
        ));
        assert!(with(json!(["allow"]), "allow").is_err());
        assert!(with(json!(["allow", "allow"]), "allow").is_err());
        // Koha's own names, such as `noFinesWhenClosed`, are words of letters and digits.
        assert!(with(json!(["allow", "block it"]), "allow").is_err());
        assert!(with(json!(["allow", "2block"]), "allow").is_err());
        // A whole number is a name too, as Koha's of each weekday.
        assert!(with(json!(["allow", "0", "1"]), "allow").is_ok());
        assert!(with(json!(["block", "blockitem"]), "allow").is_err());
        assert!(matches!(
            with(json!(["allow", "block"]), "block"),
            Err(error) if error.contains("Koha installs")
        ));
    }

    fn with_preference(value: &mut Value, name: &str, default: &str) -> Value {
        value["koha_origin"] = json!([name]);
        let mut inventory = inventory();
        inventory["sysprefs"]
            .as_array_mut()
            .unwrap()
            .push(json!({ "name": name, "default": default }));
        inventory
    }

    #[test]
    fn a_whole_number_reads_kohas_empty_default_as_zero() {
        let mut value = entry();
        value["type"] = json!("whole_number");
        value["koha_default"] = json!("");
        let inventory = with_preference(&mut value, "decreaseLoanHighHoldsValue", "");
        let choices = read(&json!({ "choices": [value.clone()] }), &inventory).unwrap();
        assert!(
            generate(&choices, "")
                .unwrap()
                .contains("ChoiceType::WholeNumber { koha_default: 0 }")
        );
        value["koha_default"] = json!("7");
        let Err(error) = read(&json!({ "choices": [value] }), &inventory) else {
            panic!("a default other than Koha's is refused");
        };
        assert!(error.contains("Koha installs"), "{error}");
    }

    #[test]
    fn kohas_empty_value_may_have_a_name_among_the_options() {
        let with = |empty: Option<&str>| {
            let mut value = entry();
            value["type"] = json!("options");
            value["options"] = json!(["not_asked", "Permissive", "Enforced"]);
            value["koha_default"] = json!("not_asked");
            if let Some(empty) = empty {
                value["koha_empty"] = json!(empty);
            }
            let inventory = with_preference(&mut value, "PrivacyPolicyConsent", "");
            read(&json!({ "choices": [value] }), &inventory)
        };
        assert!(with(Some("not_asked")).is_ok());
        for wrong in [None, Some("Permissive"), Some("off")] {
            assert!(with(wrong).is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn an_option_set_keeps_kohas_names_and_default() {
        let with = |options: Value, default: &str| {
            let mut value = entry();
            value["type"] = json!("option_set");
            value["options"] = options;
            value["koha_default"] = json!(default);
            let inventory =
                with_preference(&mut value, "decreaseLoanHighHoldsIgnoreStatuses", default);
            read(&json!({ "choices": [value] }), &inventory)
        };
        let choices = with(json!(["damaged", "itemlost"]), "").unwrap();
        assert!(generate(&choices, "").unwrap().contains(
            r#"ChoiceType::OptionSet { values: &["damaged", "itemlost"], koha_default: &[] }"#
        ));
        assert!(with(json!(["damaged", "itemlost"]), "itemlost").is_ok());
        assert!(with(json!(["damaged", "itemlost"]), "withdrawn").is_err());
        assert!(with(json!([]), "").is_err());
        assert!(with(json!(["damaged", "damaged"]), "").is_err());
    }

    /// Koha's field preferences join columns by bars and name some that Elzevir always
    /// asks, which `koha_always` sets apart from the options.
    #[test]
    fn an_option_set_leaves_out_what_koha_always_names() {
        let with = |always: Value| {
            let mut value = entry();
            value["type"] = json!("option_set");
            value["options"] = json!(["email", "phone"]);
            value["koha_default"] = json!("surname|email");
            value["koha_always"] = always;
            let inventory = with_preference(&mut value, "BorrowerMandatoryField", "surname|email");
            read(&json!({ "choices": [value] }), &inventory)
        };
        let choices = with(json!(["surname"])).unwrap();
        assert!(generate(&choices, "").unwrap().contains(
            r#"ChoiceType::OptionSet { values: &["email", "phone"], koha_default: &["email"] }"#
        ));
        assert!(with(json!(["cardnumber"])).is_err());
        assert!(with(json!(["surname", "email"])).is_err());
    }

    #[test]
    fn effects_without_effect_name_their_roadmap_item() {
        let mut value = entry();
        value["effect"] = json!({ "stored_without_effect": "W2-20" });
        let choices = read(&json!({ "choices": [value] }), &inventory()).unwrap();
        assert!(
            generate(&choices, "")
                .unwrap()
                .contains("ChoiceEffect::StoredWithoutEffect(\"W2-20\")")
        );
    }

    #[test]
    fn a_column_name_is_unique() {
        let mut other = entry();
        other["key"] = json!("circulation.renewal.return_before_expiry");
        let error = read(&json!({ "choices": [entry(), other] }), &inventory())
            .err()
            .unwrap();
        assert!(error.contains("unique"));
    }

    #[test]
    fn a_missing_fluent_message_is_refused() {
        let choices = read(&json!({ "choices": [entry()] }), &inventory()).unwrap();
        let files = [("en.ftl", "g = G\nq = Q\n".to_owned())];
        assert!(
            check_fluent(&choices, &files)
                .unwrap_err()
                .contains("no message \"s\"")
        );
    }
}
