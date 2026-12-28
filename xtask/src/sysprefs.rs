// SPDX-License-Identifier: GPL-3.0-or-later
//! Every Koha system preference has a destination in Elzevir (task 0.11).
//!
//! Compares the inventory extracted from Koha (`data/koha-<series>/sysprefs.json`) with the
//! triage (`tools/sysprefs-triage.json`). A Koha upgrade that adds a preference fails CI
//! until someone decides where it goes.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;

use serde_json::Value;

pub(crate) const TRIAGE: &str = "tools/sysprefs-triage.json";
/// The page for Koha administrators, written by `cargo xtask codegen`.
pub(crate) const PAGE: &str = "docs/specs/migration/koha-sysprefs.md";
/// Where the roadmap cards that create a planned choice are listed.
const ROADMAP: &str = "docs/architecture/03-reconstruction-strategy.md";
const DESTINATIONS: [&str; 9] = [
    "config",
    "escolha",
    "planejada",
    "regra",
    "fixo",
    "interface",
    "plataforma",
    "fora-v1",
    "revisar",
];

/// The families of roadmap cards the stable version does not require (doc 03, "Stable"):
/// enabler U, waves 6 and 7, the horizon and the conditional items. A choice planned under
/// one of them is deferred with its condition, which is the card.
const AFTER_STABLE: [&str; 5] = ["U-", "W6-", "W7-", "H-", "X-"];

/// The cards of those families that Paulo put before the stable version (doc 03, "Koha
/// modules brought back").
const BEFORE_STABLE: [&str; 3] = ["W7-01", "W6-02", "W7-02"];

/// Whether the stable version requires roadmap card `item`.
fn required_by_stable(item: &str) -> bool {
    BEFORE_STABLE.contains(&item) || !AFTER_STABLE.iter().any(|family| item.starts_with(family))
}

pub(crate) fn run(root: &Path) -> Result<(), String> {
    let lock = read(&root.join("koha-lock.json"))?;
    let (inventory, triage) = sources(root, &lock)?;
    let roadmap = std::fs::read_to_string(root.join(ROADMAP))
        .map_err(|e| format!("cannot read {ROADMAP}: {e}"))?;
    let mut problems = check(&inventory, &triage)?;
    problems.extend(check_fields(&triage, &roadmap)?);
    if problems.is_empty() {
        println!("check-sysprefs: every Koha preference has a destination in {TRIAGE}");
        Ok(())
    } else {
        Err(format!(
            "{TRIAGE} is out of date:\n  {}",
            problems.join("\n  ")
        ))
    }
}

/// The inventory of the locked Koha series and the triage.
fn sources(root: &Path, lock: &Value) -> Result<(Value, Value), String> {
    let series = lock
        .get("series")
        .and_then(Value::as_str)
        .ok_or("koha-lock.json has no series")?;
    let inventory = read(&root.join(format!("data/koha-{series}/sysprefs.json")))?;
    Ok((inventory, read(&root.join(TRIAGE))?))
}

/// Lists preferences without a valid destination and triage entries Koha no longer has.
pub(crate) fn check(inventory: &Value, triage: &Value) -> Result<Vec<String>, String> {
    let known: BTreeSet<&str> = inventory
        .get("sysprefs")
        .and_then(Value::as_array)
        .ok_or("inventory has no sysprefs array")?
        .iter()
        .filter_map(|p| p.get("name").and_then(Value::as_str))
        .collect();
    let entries = triage
        .get("preferencias")
        .and_then(Value::as_object)
        .ok_or("triage has no preferencias object")?;

    let mut problems = Vec::new();
    for name in &known {
        match entries
            .get(*name)
            .and_then(|e| e.get("destino"))
            .and_then(Value::as_str)
        {
            None => problems.push(format!("`{name}` has no destination")),
            Some(d) if !DESTINATIONS.contains(&d) => {
                problems.push(format!("`{name}` has unknown destination `{d}`"));
            }
            Some(_) => {}
        }
    }
    for name in entries.keys() {
        if !known.contains(name.as_str()) {
            problems.push(format!("`{name}` is not a Koha preference any more"));
        }
    }
    Ok(problems)
}

/// Lists entries whose fields do not fit their destination (doc 06, "Fields of an entry").
fn check_fields(triage: &Value, roadmap: &str) -> Result<Vec<String>, String> {
    let entries = triage
        .get("preferencias")
        .and_then(Value::as_object)
        .ok_or("triage has no preferencias object")?;
    let mut problems = Vec::new();
    for (name, entry) in entries {
        let text = |key: &str| entry.get(key).and_then(Value::as_str);
        let destination = text("destino").unwrap_or_default();
        if text("nota").is_none_or(|note| note.trim().is_empty()) {
            problems.push(format!("`{name}` has no `nota` with its reason"));
        }
        for (field, places) in [
            ("campo", &["config"][..]),
            ("chave", &["config"][..]),
            ("item", &["planejada", "regra"][..]),
            ("retomada", &["fora-v1"][..]),
        ] {
            if text(field).is_some() && !places.contains(&destination) {
                problems.push(format!(
                    "`{name}` has `{field}`, which `{destination}` does not take"
                ));
            }
        }
        if destination == "revisar" {
            problems.push(format!("`{name}` is still to be decided"));
        }
        if destination == "fora-v1" && text("retomada").is_none_or(|when| when.trim().is_empty()) {
            problems.push(format!(
                "`{name}` is deferred with no `retomada` that says when it resumes"
            ));
        }
        if text("campo").is_some() && text("chave").is_some() {
            problems.push(format!("`{name}` has both `campo` and `chave`"));
        }
        match text("item") {
            Some(item) if !roadmap.contains(&format!("| `{item}` |")) => {
                problems.push(format!("`{name}` names `{item}`, not a card in {ROADMAP}"));
            }
            Some(item) if destination == "planejada" && required_by_stable(item) => {
                problems.push(format!(
                    "`{name}` is still planned under `{item}`, which the stable version requires"
                ));
            }
            None if destination == "planejada" => {
                problems.push(format!(
                    "`{name}` is planned with no `item` that creates it"
                ));
            }
            _ => {}
        }
    }
    Ok(problems)
}

/// How many preferences the triage puts in each place (doc 06, "The counting rule").
#[derive(Debug, Default, PartialEq, Eq)]
struct Rate {
    /// The library sets it today: a field, a choice, editable data or a screen.
    offered: usize,
    /// A roadmap card creates it, or its field is still to be written.
    planned: usize,
    /// One declared behavior, with the reason in the note.
    fixed: usize,
    /// Its module resumes under a stated condition.
    deferred: usize,
    /// Still `revisar`.
    undecided: usize,
    /// The platform's: not counted among the applicable ones.
    outside: usize,
}

impl Rate {
    fn of(triage: &Value) -> Result<Self, String> {
        let entries = triage
            .get("preferencias")
            .and_then(Value::as_object)
            .ok_or("triage has no preferencias object")?;
        let mut rate = Self::default();
        for (name, entry) in entries {
            let has = |key: &str| entry.get(key).is_some();
            let place = match entry.get("destino").and_then(Value::as_str) {
                Some("config") if has("campo") || has("chave") => &mut rate.offered,
                Some("regra") if !has("item") => &mut rate.offered,
                Some("escolha" | "interface") => &mut rate.offered,
                Some("config" | "planejada" | "regra") => &mut rate.planned,
                Some("fixo") => &mut rate.fixed,
                Some("fora-v1") => &mut rate.deferred,
                Some("plataforma") => &mut rate.outside,
                Some("revisar") => &mut rate.undecided,
                _ => return Err(format!("`{name}` has no known destination")),
            };
            *place += 1;
        }
        Ok(rate)
    }

    fn applicable(&self) -> usize {
        self.offered + self.planned + self.fixed + self.deferred + self.undecided
    }

    /// `part` over the applicable preferences, in tenths of a percent, rounded down.
    fn share(&self, part: usize) -> String {
        let tenths = (part * 1000).checked_div(self.applicable()).unwrap_or(0);
        format!("{}.{}%", tenths / 10, tenths % 10)
    }
}

/// Prints the rate and the preferences each roadmap card creates.
pub(crate) fn rate(root: &Path) -> Result<(), String> {
    let lock = read(&root.join("koha-lock.json"))?;
    let (inventory, triage) = sources(root, &lock)?;
    let problems = check(&inventory, &triage)?;
    if !problems.is_empty() {
        return Err(format!("run check-sysprefs first: {}", problems.join("; ")));
    }
    let rate = Rate::of(&triage)?;
    let line =
        |label: &str, count: usize| println!("{label:<28} {count:>4} {:>6}", rate.share(count));
    line("Applicable", rate.applicable());
    line("Offered today", rate.offered);
    line("Planned by a card or field", rate.planned);
    line("Offered and planned", rate.offered + rate.planned);
    line("Declared fixed", rate.fixed);
    line("Deferred", rate.deferred);
    line("To be decided", rate.undecided);
    println!("{:<28} {:>4}", "Out by architecture", rate.outside);

    let mut cards: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (name, entry) in triage
        .get("preferencias")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
    {
        if let Some(item) = entry.get("item").and_then(Value::as_str) {
            cards.entry(item).or_default().push(name);
        }
    }
    println!("\nPlanned, by roadmap card:");
    for (card, names) in cards {
        println!("  {card} ({}): {}", names.len(), names.join(", "));
    }
    Ok(())
}

/// One preference as the generated table and page need it.
struct Syspref<'a> {
    name: &'a str,
    default: String,
    tab: &'a str,
    destination: &'a str,
    field: Option<&'a str>,
    /// An `elzevir.toml` key that exists and that the import does not fill.
    key: Option<&'a str>,
    /// The roadmap card that creates the choice or gives the rule its effect.
    item: Option<&'a str>,
    /// What makes a deferred module resume.
    resumes: Option<&'a str>,
    secret: bool,
    note: &'a str,
}

/// The inventory joined to the triage, sorted by name, byte by byte.
fn sysprefs<'a>(inventory: &'a Value, triage: &'a Value) -> Result<Vec<Syspref<'a>>, String> {
    let entries = triage
        .get("preferencias")
        .and_then(Value::as_object)
        .ok_or("triage has no preferencias object")?;
    let mut all = Vec::new();
    for syspref in inventory
        .get("sysprefs")
        .and_then(Value::as_array)
        .ok_or("inventory has no sysprefs array")?
    {
        let text = |key: &str| syspref.get(key).and_then(Value::as_str);
        let name = text("name").ok_or("a syspref has no name")?;
        let entry = entries
            .get(name)
            .ok_or_else(|| format!("`{name}` has no destination"))?;
        let triaged = |key: &str| entry.get(key).and_then(Value::as_str);
        all.push(Syspref {
            name,
            default: unescape(text("default").unwrap_or_default()),
            tab: text("tab").unwrap_or_default(),
            destination: triaged("destino").ok_or_else(|| format!("`{name}` has no destino"))?,
            field: triaged("campo"),
            key: triaged("chave"),
            item: triaged("item"),
            resumes: triaged("retomada"),
            secret: entry
                .get("segredo")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            note: triaged("nota").unwrap_or_default(),
        });
    }
    all.sort_by(|a, b| a.name.cmp(b.name));
    Ok(all)
}

/// The contents of a `MySQL` string literal, as the database keeps them.
///
/// Koha's `sysprefs.sql` writes `\n` for a line break and `''` for a quote.
fn unescape(literal: &str) -> String {
    let mut out = String::with_capacity(literal.len());
    let mut chars = literal.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('0') => out.push('\0'),
                Some('b') => out.push('\u{8}'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('Z') => out.push('\u{1a}'),
                // MySQL keeps the backslash of `\%` and `\_`, the LIKE wildcards.
                Some(wildcard @ ('%' | '_')) => {
                    out.push('\\');
                    out.push(wildcard);
                }
                Some(other) => out.push(other),
                None => out.push('\\'),
            },
            '\'' => {
                out.push('\'');
                // `''` inside the literal is one quote.
                let mut rest = chars.clone();
                if rest.next() == Some('\'') {
                    chars = rest;
                }
            }
            other => out.push(other),
        }
    }
    out
}

/// `koha_sysprefs.rs`: every preference with its default and its field.
pub(crate) fn generate(inventory: &Value, triage: &Value, header: &str) -> Result<String, String> {
    let all = sysprefs(inventory, triage)?;
    let mut out = header.to_owned();
    write!(
        out,
        "//! Koha's system preferences, their defaults and the `elzevir.toml` field of each.\n\n\
         use crate::{{KohaSyspref, SysprefDestination}};\n\n\
         /// Every Koha system preference, sorted by name.\n\
         pub const KOHA_SYSPREFS: &[KohaSyspref] = &[\n"
    )
    .map_err(|e| e.to_string())?;
    for syspref in &all {
        writeln!(
            out,
            "KohaSyspref {{ name: {:?}, default: {:?}, field: {:?}, secret: {}, destination: SysprefDestination::{} }},",
            syspref.name,
            syspref.default,
            syspref.field,
            syspref.secret,
            variant(syspref.destination)
        )
        .map_err(|e| e.to_string())?;
    }
    out.push_str("];\n");
    Ok(out)
}

/// The `SysprefDestination` variant of a triage destination.
///
/// A planned choice is `Config`: the switch keeps its value in `[koha_legacy]` until it has
/// where to go, as it does with a field still to be written.
fn variant(destination: &str) -> &'static str {
    match destination {
        "config" | "planejada" => "Config",
        "escolha" => "Choice",
        "regra" => "Rule",
        "fixo" => "Fixed",
        "interface" => "Interface",
        "plataforma" => "Platform",
        "fora-v1" => "OutsideVersion",
        _ => "ToDecide",
    }
}

/// What a destination means, for the page.
fn destination(name: &str) -> &'static str {
    match name {
        "config" => "Field in `elzevir.toml`",
        "escolha" => "Policy choice",
        "planejada" => "Planned choice",
        "regra" => "Library data",
        "fixo" => "Fixed behavior",
        "interface" => "Interface",
        "plataforma" => "Platform",
        "fora-v1" => "Deferred",
        _ => "To be decided",
    }
}

/// A table cell: no pipe and no line break.
fn cell(text: &str) -> String {
    text.replace('|', "\\|").replace(['\n', '\r'], " ")
}

/// A default value, shortened.
fn default_cell(value: &str) -> String {
    if value.is_empty() {
        return "(empty)".to_owned();
    }
    let mut short: String = value.chars().take(60).collect();
    if short.len() < value.len() {
        short.push('…');
    }
    let short = cell(&short);
    if short.contains('`') {
        format!("`` {short} ``")
    } else {
        format!("`{short}`")
    }
}

/// The page "For Koha administrators: each system preference and its field".
pub(crate) fn page(inventory: &Value, triage: &Value) -> Result<String, String> {
    let all = sysprefs(inventory, triage)?;
    let mut tabs: BTreeMap<&str, Vec<&Syspref>> = BTreeMap::new();
    for syspref in &all {
        tabs.entry(syspref.tab).or_default().push(syspref);
    }
    let mut out = format!(
        "<!-- Generated by `cargo xtask codegen` from data/koha-<series>/sysprefs.json and {TRIAGE}. Do not edit by hand. -->\n\n\
         # For Koha administrators: each system preference and its field\n\n\
         All {} Koha system preferences and their destinations in Elzevir. Preferences with an \
         `elzevir.toml` field are imported by `elzevir import-koha-prefs` \
         ([koha-preferences.md](koha-preferences.md)). Otherwise, if the library value \
         differs from the Koha default, it goes to `[koha_legacy]` for review.\n\n\
         A **planned choice** names the card of the [roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit) \
         that brings it. The stable version does not require any of those cards: until its card is \
         done, the choice is deferred, and the card is the condition \
         ([doc 06](../../architecture/06-sysprefs-triage.md#planned-choices-and-the-stable-version)).\n",
        all.len()
    );
    for (tab, sysprefs) in tabs {
        let tab = if tab.is_empty() { "(hidden)" } else { tab };
        write!(
            out,
            "\n## {tab}\n\n| Preference | Koha default | In Elzevir |\n|---|---|---|\n"
        )
        .map_err(|e| e.to_string())?;
        for syspref in sysprefs {
            let note = cell(syspref.note);
            let mut place = match (syspref.field, syspref.key, syspref.item) {
                (Some(field), _, _) => format!("**`{field}`**. {note}"),
                (None, Some(key), _) => {
                    format!("**`{key}`**, not filled by the import. {note}")
                }
                (None, None, Some(item)) => {
                    format!("{} (`{item}`): {note}", destination(syspref.destination))
                }
                (None, None, None) => format!("{}: {note}", destination(syspref.destination)),
            };
            if let Some(condition) = syspref.resumes {
                place = format!("{place} Resumes when {}.", cell(condition));
            }
            if syspref.secret {
                place.push_str(" Password or key: not copied.");
            }
            writeln!(
                out,
                "| `{}` | {} | {place} |",
                syspref.name,
                default_cell(&syspref.default)
            )
            .map_err(|e| e.to_string())?;
        }
    }
    Ok(out)
}

fn read(path: &Path) -> Result<Value, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{} is not JSON: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn json(text: &str) -> Value {
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn sql_escapes_are_decoded() {
        assert_eq!(unescape(r"a\nb\\c\'d''e\%"), "a\nb\\c'd'e\\%");
    }

    #[test]
    fn missing_unknown_and_stale_entries_are_reported() {
        let inventory =
            json(r#"{ "sysprefs": [ { "name": "A" }, { "name": "B" }, { "name": "C" } ] }"#);
        let triage = json(
            r#"{ "preferencias": {
                "A": { "destino": "config" },
                "B": { "destino": "maybe" },
                "Old": { "destino": "fixo" }
            } }"#,
        );
        let problems = check(&inventory, &triage).unwrap();
        assert_eq!(
            problems,
            [
                "`B` has unknown destination `maybe`",
                "`C` has no destination",
                "`Old` is not a Koha preference any more"
            ]
        );
    }
    #[test]
    fn fields_must_fit_the_destination() {
        let triage = json(
            r#"{ "preferencias": {
                "A": { "destino": "planejada", "item": "H-02", "nota": "Why." },
                "B": { "destino": "planejada", "nota": "Why." },
                "C": { "destino": "planejada", "item": "W9-99", "nota": "Why." },
                "D": { "destino": "fixo", "retomada": "never", "nota": "Why." },
                "E": { "destino": "config", "campo": "[a] b", "chave": "[a] b", "nota": "Why." },
                "F": { "destino": "fixo", "nota": " " },
                "G": { "destino": "fora-v1", "nota": "Why." },
                "H": { "destino": "revisar", "nota": "Why." }
            } }"#,
        );
        assert_eq!(
            check_fields(&triage, "| `H-02` | 6 |").unwrap(),
            [
                "`B` is planned with no `item` that creates it".to_owned(),
                format!("`C` names `W9-99`, not a card in {ROADMAP}"),
                "`D` has `retomada`, which `fixo` does not take".to_owned(),
                "`E` has both `campo` and `chave`".to_owned(),
                "`F` has no `nota` with its reason".to_owned(),
                "`G` is deferred with no `retomada` that says when it resumes".to_owned(),
                "`H` is still to be decided".to_owned(),
            ]
        );
    }

    #[test]
    fn a_choice_stays_planned_only_under_a_card_after_the_stable_version() {
        let cards = [
            "W1-3", "W2-28", "W3-01", "W4-18", "R-04", "Q-01", "T-E10", "W6-02", "W7-02", "U-01",
            "W6-03", "W7-11", "H-02", "X-03",
        ];
        let refused: Vec<&str> = cards
            .into_iter()
            .filter(|card| {
                let triage = json(&format!(
                    r#"{{ "preferencias": {{
                        "A": {{ "destino": "planejada", "item": "{card}", "nota": "Why." }},
                        "B": {{ "destino": "regra", "item": "{card}", "nota": "Why." }}
                    }} }}"#
                ));
                let problems = check_fields(&triage, &format!("| `{card}` | 1 |")).unwrap();
                assert!(problems.len() <= 1, "{problems:?}");
                problems.first().is_some_and(|problem| {
                    problem.contains("`A` is still planned") && problem.contains(card)
                })
            })
            .collect();
        assert_eq!(
            refused,
            [
                "W1-3", "W2-28", "W3-01", "W4-18", "R-04", "Q-01", "T-E10", "W6-02", "W7-02"
            ]
        );
    }

    #[test]
    fn the_rate_leaves_the_platform_out_of_the_applicable_ones() {
        let triage = json(
            r#"{ "preferencias": {
                "A": { "destino": "config", "campo": "[a] b" },
                "B": { "destino": "config", "chave": "[a] c" },
                "C": { "destino": "config" },
                "D": { "destino": "regra" },
                "E": { "destino": "regra", "item": "W2-28" },
                "F": { "destino": "escolha" },
                "G": { "destino": "planejada", "item": "W2-28" },
                "H": { "destino": "interface" },
                "I": { "destino": "fixo" },
                "J": { "destino": "fora-v1" },
                "K": { "destino": "revisar" },
                "L": { "destino": "plataforma" }
            } }"#,
        );
        let rate = Rate::of(&triage).unwrap();
        assert_eq!(
            rate,
            Rate {
                offered: 5,
                planned: 3,
                fixed: 1,
                deferred: 1,
                undecided: 1,
                outside: 1,
            }
        );
        assert_eq!(rate.applicable(), 11);
        assert_eq!(rate.share(rate.offered), "45.4%");
    }

    #[test]
    fn the_page_names_the_card_the_key_and_the_condition() {
        let inventory =
            json(r#"{ "sysprefs": [ { "name": "A" }, { "name": "B" }, { "name": "C" } ] }"#);
        let triage = json(
            r#"{ "preferencias": {
                "A": { "destino": "planejada", "item": "W2-28", "nota": "One." },
                "B": { "destino": "config", "chave": "[a] b", "nota": "Two." },
                "C": { "destino": "fora-v1", "retomada": "a vendor asks", "nota": "Three." }
            } }"#,
        );
        let page = page(&inventory, &triage).unwrap();
        assert!(page.contains("Planned choice (`W2-28`): One."));
        assert!(page.contains("**`[a] b`**, not filled by the import. Two."));
        assert!(page.contains("Deferred: Three. Resumes when a vendor asks."));
    }
}
