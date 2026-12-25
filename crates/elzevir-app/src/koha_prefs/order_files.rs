// SPDX-License-Identifier: GPL-3.0-or-later
//! The acquisitions sections of `elzevir.toml`, with what Koha takes from a file of records
//! into an order (docs/specs/migration/koha-preferences.md; orders.md, item 15).

use super::{Section, Setting, Values, acquisitions};

/// `[acquisitions]` and its MARC file mappings, each when it has something.
pub(super) fn acquisition_sections(values: &mut Values) -> Vec<Section> {
    let order = marc_order(values, "MarcFieldsToOrder", MARC_ORDER_NAMES);
    let items = marc_order(values, "MarcItemFieldsToOrder", MARC_ITEM_NAMES);
    [
        ("acquisitions", acquisitions(values)),
        ("acquisitions.marc_order", order),
        ("acquisitions.marc_order.items", items),
    ]
    .into_iter()
    .filter(|(_, settings)| !settings.is_empty())
    .map(|(name, settings)| Section::new(name, settings))
    .collect()
}

/// What Koha's `MarcFieldsToOrder` names that `[acquisitions.marc_order]` keeps, and the
/// names it leaves (orders.md, item 15).
const MARC_ORDER_NAMES: &[(&str, Option<&str>)] = &[
    ("price", Some("price")),
    ("replacementprice", Some("replacement_price")),
    ("quantity", Some("quantity")),
    ("budget_code", Some("fund")),
    ("discount", Some("discount")),
    ("sort1", None),
    ("sort2", None),
];

/// The same for `MarcItemFieldsToOrder` and `[acquisitions.marc_order.items]`; Koha
/// reads `loc` and `location` alike.
const MARC_ITEM_NAMES: &[(&str, Option<&str>)] = &[
    ("homebranch", Some("home_branch")),
    ("holdingbranch", Some("holding_branch")),
    ("itype", Some("policy")),
    ("loc", Some("location")),
    ("location", Some("location")),
    ("ccode", Some("collection")),
    ("itemcallnumber", Some("call_number")),
    ("barcode", Some("barcode")),
    ("copyno", Some("copy_number")),
    ("price", Some("price")),
    ("quantity", Some("quantity")),
    ("budget_code", Some("fund")),
    ("nonpublic_note", None),
    ("public_note", None),
    ("notforloan", None),
    ("uri", None),
    ("replacementprice", None),
    ("coded_location_qualifier", None),
    ("enumchron", None),
];

/// The mapped places of Koha's `name` (a YAML mapping of names to `tag$code|...`), as
/// settings named by `names`. The preference is placed only when every name it maps is
/// kept and readable; otherwise it also stays in `[koha_legacy]` for review.
fn marc_order(
    values: &mut Values,
    name: &str,
    names: &[(&str, Option<&'static str>)],
) -> Vec<(&'static str, Setting)> {
    let Some(pairs) = simple_yaml(values.get(name)) else {
        return Vec::new();
    };
    let mut settings: Vec<(&'static str, Setting)> = Vec::new();
    let mut whole = !pairs.is_empty();
    for (koha, text) in pairs {
        let kept = names
            .iter()
            .find(|(known, _)| *known == koha)
            .and_then(|(_, ours)| *ours);
        let places = text.parse::<crate::order_file::Places>().ok();
        match (kept, places) {
            (Some(ours), Some(places)) if !settings.iter().any(|(set, _)| *set == ours) => {
                settings.push((ours, Setting::Text(places.to_string())));
            }
            _ => whole = false,
        }
    }
    if whole {
        values.place(name);
    }
    settings
}

/// The `name: value` lines of a flat YAML mapping, blank lines and comments skipped;
/// `None` when a line is anything else.
fn simple_yaml(text: &str) -> Option<Vec<(&str, &str)>> {
    let mut pairs = Vec::new();
    for line in text.lines() {
        let line = line.trim_end();
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let (name, value) = line.split_once(':')?;
        let named = !name.is_empty()
            && name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_');
        if !named {
            return None;
        }
        let value = value.trim();
        let value = ['"', '\'']
            .iter()
            .find_map(|quote| {
                value
                    .strip_prefix(*quote)
                    .and_then(|rest| rest.strip_suffix(*quote))
            })
            .unwrap_or(value);
        pairs.push((name, value));
    }
    Some(pairs)
}
