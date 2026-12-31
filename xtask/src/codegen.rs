// SPDX-License-Identifier: GPL-3.0-or-later
//! Code generation: `koha-lock.json`, `data/koha-<series>/*.json` and the registries of
//! `data/elzevir/` become Rust in `crates/elzevir-data/src/generated/` and
//! `crates/elzevir-web/src/generated/`.
//!
//! `codegen` writes the files; `codegen --check` fails when a committed file differs from
//! what would be generated, so CI catches hand edits and forgotten regenerations.

use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::Value;

/// Where generated Rust goes, relative to the workspace root.
const OUT_DIR: &str = "crates/elzevir-data/src/generated";

/// Write mode or check mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    /// Overwrite the generated files.
    Write,
    /// Compare only; fail on any difference.
    Check,
}

/// MARC-8 code tables from the Library of Congress, which do not depend on the Koha release.
const MARC8_JSON: &str = "data/loc/marc8.json";
/// The BIBFRAME ontology, extracted by `tools/bibframe-extractor/extract.pl`.
const BIBFRAME_JSON: &str = "data/loc/bibframe.json";
/// The LC vocabularies, extracted by `tools/bibframe-extractor/vocabularies.pl`.
const VOCABULARIES_JSON: &str = "data/loc/vocabularies.json";
/// The circulation rule kinds of Elzevir's own (docs/adr/0023-fees-as-circulation-policy.md).
const OWN_RULE_KINDS_JSON: &str = "data/elzevir/rule-kinds.json";

/// Path of an extracted data file, relative to the repository root.
fn data_path(series: &str, name: &str) -> String {
    format!("data/koha-{series}/{name}")
}

/// One generated file: path relative to [`OUT_DIR`] and its unformatted contents.
struct Generated {
    name: String,
    source: String,
}

/// Generates every file and writes or checks it according to `mode`.
/// Every generated file, unformatted.
fn all_files(root: &Path) -> Result<Vec<Generated>, String> {
    let lock = read_json(&root.join("koha-lock.json"))?;
    let series = str_field(&lock, "series")?;
    let data = |name: &str| read_json(&root.join(data_path(series, name)));
    let rule_kinds = data("circulation_rule_kinds.json")?;
    let own_rule_kinds = read_json(&root.join(OWN_RULE_KINDS_JSON))?;
    let framework = data("marc21_framework.json")?;
    let iso5426 = data("iso5426.json")?;
    let search_fields = data("search_fields.json")?;
    let sysprefs = data("sysprefs.json")?;
    let triage = read_json(&root.join(crate::sysprefs::TRIAGE))?;
    let marc8 = read_json(&root.join(MARC8_JSON))?;
    let bibframe = read_json(&root.join(BIBFRAME_JSON))?;
    let vocabularies = read_json(&root.join(VOCABULARIES_JSON))?;
    let currencies = read_json(&root.join(crate::currencies::JSON))?;
    let choices = policy_choices(root, &sysprefs)?;

    let mut files = vec![
        Generated {
            name: "mod.rs".to_owned(),
            source: module_index(),
        },
        Generated {
            name: "koha_version.rs".to_owned(),
            source: koha_version(&lock)?,
        },
        Generated {
            name: "circulation_rule_kinds.rs".to_owned(),
            source: circulation_rule_kinds(&rule_kinds, &own_rule_kinds)?,
        },
        Generated {
            name: "policy_choices.rs".to_owned(),
            source: crate::policy_choices::generate(
                &choices,
                &header(crate::policy_choices::JSON),
            )?,
        },
        Generated {
            name: "iso5426.rs".to_owned(),
            source: crate::charsets::iso5426(
                &iso5426,
                &data_path(series, "iso5426.json"),
                &header(&data_path(series, "iso5426.json")),
            )?,
        },
        Generated {
            name: "search_fields.rs".to_owned(),
            source: crate::search_fields::generate(
                &search_fields,
                &data_path(series, "search_fields.json"),
                &header(&data_path(series, "search_fields.json")),
            )?,
        },
        Generated {
            name: "koha_sysprefs.rs".to_owned(),
            source: crate::sysprefs::generate(
                &sysprefs,
                &triage,
                &header(&format!(
                    "{} and {}",
                    data_path(series, "sysprefs.json"),
                    crate::sysprefs::TRIAGE
                )),
            )?,
        },
        Generated {
            name: "bibframe.rs".to_owned(),
            source: crate::bibframe::generate(&bibframe, BIBFRAME_JSON, &header(BIBFRAME_JSON))?,
        },
        Generated {
            name: "iso4217.rs".to_owned(),
            source: crate::currencies::generate(&currencies, &header(crate::currencies::JSON))?,
        },
    ];
    files.extend([
        personal_data(root)?,
        glossary(root)?,
        modules(root)?,
        marc_coverage(root)?,
        library_profiles(
            root,
            &rule_kind_rows(&rule_kinds, &own_rule_kinds)?,
            &choices,
        )?,
    ]);
    files.extend(reference_files(series, &vocabularies, &marc8, &framework)?);
    Ok(files)
}

/// The files that come many from one source: vocabularies, MARC-8 and the MARC 21 framework.
fn reference_files(
    series: &str,
    vocabularies: &Value,
    marc8: &Value,
    framework: &Value,
) -> Result<Vec<Generated>, String> {
    let mut files = Vec::new();
    files.extend(
        crate::vocabularies::files(vocabularies, VOCABULARIES_JSON, &header)?
            .into_iter()
            .map(|file| Generated {
                name: file.name,
                source: file.source,
            }),
    );
    files.extend(
        crate::charsets::marc8(marc8, MARC8_JSON, &header(MARC8_JSON))?
            .into_iter()
            .map(|(name, source)| Generated { name, source }),
    );
    files.extend(
        crate::marc_framework::files(
            framework,
            &data_path(series, "marc21_framework.json"),
            &header,
        )?
        .into_iter()
        .map(|file| Generated {
            name: file.name,
            source: file.source,
        }),
    );
    Ok(files)
}

/// The declaration of personal data, validated and generated.
fn personal_data(root: &Path) -> Result<Generated, String> {
    let json = read_json(&root.join(crate::personal_data::JSON))?;
    let tables = crate::personal_data::read(&json)?;
    let anonymous = crate::personal_data::read_anonymous(&json, &tables)?;
    Ok(Generated {
        name: "personal_data.rs".to_owned(),
        source: crate::personal_data::generate(
            &tables,
            &anonymous,
            &header(crate::personal_data::JSON),
        )?,
    })
}

fn glossary(root: &Path) -> Result<Generated, String> {
    let terms = read_json(&root.join(crate::glossary::JSON))?;
    Ok(Generated {
        name: "glossary.rs".to_owned(),
        source: crate::glossary::generate(&terms, &header(crate::glossary::JSON))?,
    })
}

/// The profiles a library can start from, validated against the rule kinds and the
/// choice registry.
fn library_profiles(
    root: &Path,
    kinds: &[RuleKindRow],
    choices: &[crate::policy_choices::Choice],
) -> Result<Generated, String> {
    let names = crate::library_profiles::Names {
        kind: |name: &str| {
            let row = kinds.iter().find(|row| row.name == name);
            row.map(|row| row.variant.clone())
        },
        choice: |key: &str| {
            let choice = choices.iter().find(|choice| choice.key() == key);
            choice.map(|choice| choice.variant().to_owned())
        },
    };
    let json = read_json(&root.join(crate::library_profiles::JSON))?;
    let profiles = crate::library_profiles::read(&json, &names)?;
    Ok(Generated {
        name: "library_profiles.rs".to_owned(),
        source: crate::library_profiles::generate(
            &profiles,
            &names,
            &header(crate::library_profiles::JSON),
        )?,
    })
}

/// What the MARC21 reader does with each field, validated.
fn marc_coverage(root: &Path) -> Result<Generated, String> {
    let lines = crate::marc_coverage::read(&read_json(&root.join(crate::marc_coverage::JSON))?)?;
    Ok(Generated {
        name: "marc_coverage.rs".to_owned(),
        source: crate::marc_coverage::generate(&lines, &header(crate::marc_coverage::JSON))?,
    })
}

/// The registry of modules, validated.
fn modules(root: &Path) -> Result<Generated, String> {
    let modules = crate::modules::read(&read_json(&root.join(crate::modules::JSON))?)?;
    Ok(Generated {
        name: "modules.rs".to_owned(),
        source: crate::modules::generate(&modules, &header(crate::modules::JSON))?,
    })
}

/// The choice registry, validated against the Koha preference inventory and the Fluent files.
fn policy_choices(
    root: &Path,
    inventory: &Value,
) -> Result<Vec<crate::policy_choices::Choice>, String> {
    let choices = crate::policy_choices::read(
        &read_json(&root.join(crate::policy_choices::JSON))?,
        inventory,
    )?;
    let fluent = crate::entries::FLUENT
        .iter()
        .map(|path| {
            std::fs::read_to_string(root.join(path))
                .map(|source| (*path, source))
                .map_err(|e| format!("cannot read {path}: {e}"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    crate::policy_choices::check_fluent(&choices, &fluent)?;
    Ok(choices)
}

/// The Markdown pages generated with the code, and the factory values, relative to the workspace root.
fn pages(root: &Path) -> Result<Vec<(PathBuf, String)>, String> {
    let lock = read_json(&root.join("koha-lock.json"))?;
    let series = str_field(&lock, "series")?;
    let inventory = read_json(&root.join(data_path(series, "sysprefs.json")))?;
    let triage = read_json(&root.join(crate::sysprefs::TRIAGE))?;
    let factory = root.join(crate::factory_values::JSON);
    // The first run of all finds no file; `--check` then reports it as stale.
    let kept = if factory.exists() {
        read_json(&factory)?
    } else {
        Value::Null
    };
    let choices = read_json(&root.join(crate::policy_choices::JSON))?;
    Ok(vec![
        (
            root.join(crate::sysprefs::PAGE),
            crate::sysprefs::page(&inventory, &triage)?,
        ),
        (factory, crate::factory_values::with_new(&choices, &kept)?),
    ])
}

pub(crate) fn run(root: &Path, mode: Mode) -> Result<(), String> {
    let files = all_files(root)?;
    let out_dir = root.join(OUT_DIR);
    let mut outputs = Vec::with_capacity(files.len() + 3);
    for file in &files {
        outputs.push((out_dir.join(&file.name), rustfmt(&file.source)?));
    }
    let web_dir = root.join(crate::screens::OUT_DIR);
    for (name, source) in web_files(root)? {
        outputs.push((web_dir.join(name), rustfmt(&source)?));
    }
    outputs.extend(pages(root)?);
    let mut stale = Vec::new();
    for (path, text) in &outputs {
        match mode {
            Mode::Write => {
                if let Some(directory) = path.parent() {
                    std::fs::create_dir_all(directory)
                        .map_err(|e| format!("cannot create {}: {e}", directory.display()))?;
                }
                std::fs::write(path, text)
                    .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
            }
            Mode::Check => {
                let current = std::fs::read_to_string(path).unwrap_or_default();
                if current != *text {
                    stale.push(display(root, path));
                }
            }
        }
    }
    if stale.is_empty() {
        println!(
            "codegen: {} files {} in {OUT_DIR}, the screen registry in {}, and {}",
            files.len(),
            if mode == Mode::Write {
                "written"
            } else {
                "up to date"
            },
            crate::screens::OUT_DIR,
            crate::sysprefs::PAGE
        );
        Ok(())
    } else {
        Err(format!(
            "generated files are stale (run `cargo xtask codegen`):\n  {}",
            stale.join("\n  ")
        ))
    }
}

/// The files generated into the web crate: the registry of staff screens.
fn web_files(root: &Path) -> Result<Vec<(String, String)>, String> {
    let json = read_json(&root.join(crate::screens::JSON))?;
    let registry = crate::screens::read(&json)?;
    crate::screens::generate(&registry, &header(crate::screens::JSON))
}

/// Header placed on every generated file.
fn header(from: &str) -> String {
    format!(
        "// SPDX-License-Identifier: GPL-3.0-or-later\n\
         // @generated by `cargo xtask codegen` from {from}. Do not edit by hand.\n\n"
    )
}

fn module_index() -> String {
    let mut out = header("xtask/src/codegen.rs");
    out.push_str(
        "//! Tables generated from the pinned Koha reference, Library of Congress sources, ISO 4217 and Elzevir's registries.\n\n\
         pub(crate) mod bibframe;\n\
         #[expect(clippy::too_many_lines, reason = \"one match arm per Koha rule kind\")]\n\
         pub(crate) mod circulation_rule_kinds;\n\
         pub(crate) mod glossary;\n\
         pub(crate) mod iso4217;\n\
         pub(crate) mod iso5426;\n\
         pub(crate) mod koha_sysprefs;\n\
         pub(crate) mod koha_version;\n\
         pub(crate) mod marc21_framework_0xx;\n\
         pub(crate) mod marc21_framework_1xx;\n\
         pub(crate) mod marc21_framework_2xx;\n\
         pub(crate) mod marc21_framework_3xx;\n\
         pub(crate) mod marc21_framework_4xx;\n\
         pub(crate) mod marc21_framework_5xx;\n\
         pub(crate) mod marc21_framework_6xx;\n\
         pub(crate) mod marc21_framework_7xx;\n\
         pub(crate) mod marc21_framework_8xx;\n\
         pub(crate) mod marc21_framework_9xx;\n\
         pub(crate) mod marc8;\n\
         pub(crate) mod marc8_eacc;\n\
         pub(crate) mod library_profiles;\n\
         pub(crate) mod marc_coverage;\n\
         pub(crate) mod modules;\n\
         pub(crate) mod personal_data;\n\
         pub(crate) mod policy_choices;\n\
         pub(crate) mod search_fields;\n\
         pub(crate) mod vocabularies;\n\
         pub(crate) mod vocabulary_cataloging;\n\
         pub(crate) mod vocabulary_countries;\n\
         pub(crate) mod vocabulary_genreforms;\n\
         pub(crate) mod vocabulary_languages;\n",
    );
    out
}

fn koha_version(lock: &Value) -> Result<String, String> {
    let mut out = header("koha-lock.json");
    write!(
        out,
        "//! The pinned Koha reference release.\n\n\
         use crate::KohaReference;\n\n\
         /// The Koha release Elzevir is checked against (`koha-lock.json`).\n\
         pub const KOHA_REFERENCE: KohaReference = KohaReference {{\n\
             version: {:?},\n\
             tag: {:?},\n\
             commit: {:?},\n\
         }};\n",
        str_field(lock, "version")?,
        str_field(lock, "tag")?,
        str_field(lock, "commit")?,
    )
    .map_err(fmt_error)?;
    Ok(out)
}

/// A circulation rule kind as read from the extractor output.
struct RuleKindRow {
    name: String,
    /// Where Koha keeps the value of a kind that is Elzevir's own.
    koha: Option<String>,
    variant: String,
    scope: Vec<&'static str>,
    can_be_blank: bool,
    is_monetary: bool,
}

fn circulation_rule_kinds(json: &Value, own: &Value) -> Result<String, String> {
    let rows = rule_kind_rows(json, own)?;
    let source_file = json
        .pointer("/source/file")
        .and_then(Value::as_str)
        .ok_or("circulation_rule_kinds.json has no source.file")?;
    let count = rows.len();

    let mut out = header(&format!(
        "data/koha-<series>/circulation_rule_kinds.json and {OWN_RULE_KINDS_JSON}"
    ));
    write!(
        out,
        "//! Kinds of circulation rule.\n//!\n\
         //! Koha: `Koha::CirculationRules::$RULE_KINDS` in `{source_file}`.\n\n\
         use crate::{{RuleKindInfo, RuleScope}};\n\n\
         /// A kind of circulation rule: one per entry of Koha's `$RULE_KINDS`, and the \
         ones of Elzevir's own.\n\
         #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]\n\
         pub enum RuleKind {{\n"
    )
    .map_err(fmt_error)?;
    for row in &rows {
        let about = row.koha.as_ref().map_or_else(
            || format!("Koha rule `{}`.", row.name),
            |koha| format!("Rule `{}`; Koha: `{koha}`.", row.name),
        );
        writeln!(out, "    /// {about}\n    {},", row.variant).map_err(fmt_error)?;
    }
    write!(
        out,
        "}}\n\nimpl RuleKind {{\n\
         /// Every rule kind, sorted by name.\n\
         pub const ALL: [Self; {count}] = [\n"
    )
    .map_err(fmt_error)?;
    for row in &rows {
        writeln!(out, "Self::{},", row.variant).map_err(fmt_error)?;
    }
    out.push_str(
        "];\n\n\
         /// Static facts about this rule kind.\n\
         #[must_use]\n\
         pub const fn info(self) -> &'static RuleKindInfo {\n\
         match self {\n",
    );
    for row in &rows {
        let scope = row
            .scope
            .iter()
            .map(|s| format!("RuleScope::{s}"))
            .collect::<Vec<_>>()
            .join(", ");
        writeln!(
            out,
            "Self::{} => &RuleKindInfo {{ koha_name: {:?}, scope: &[{scope}], \
             can_be_blank: {}, is_monetary: {} }},",
            row.variant, row.name, row.can_be_blank, row.is_monetary
        )
        .map_err(fmt_error)?;
    }
    out.push_str(
        "}\n}\n\n\
         /// Looks a rule kind up by the name Koha stores in `circulation_rules.rule_name`.\n\
         #[must_use]\n\
         pub fn from_koha_name(name: &str) -> Option<Self> {\n\
         match name {\n",
    );
    for row in &rows {
        writeln!(out, "{:?} => Some(Self::{}),", row.name, row.variant).map_err(fmt_error)?;
    }
    out.push_str("_ => None,\n}\n}\n}\n");
    Ok(out)
}

fn rule_kind_rows(json: &Value, own: &Value) -> Result<Vec<RuleKindRow>, String> {
    let array = |json: &Value| {
        let kinds = json.get("rule_kinds").and_then(Value::as_array).cloned();
        kinds.ok_or("a file of rule kinds has no rule_kinds array")
    };
    let mut kinds = array(json)?;
    kinds.extend(array(own)?);
    let mut rows = Vec::with_capacity(kinds.len());
    for kind in &kinds {
        let name = str_field(kind, "name")?.to_owned();
        let scope = kind
            .get("scope")
            .and_then(Value::as_array)
            .ok_or(format!("rule `{name}` has no scope array"))?
            .iter()
            .map(|s| scope_variant(s.as_str().unwrap_or_default(), &name))
            .collect::<Result<Vec<_>, _>>()?;
        rows.push(RuleKindRow {
            variant: camel_case(&name),
            koha: kind.get("koha").and_then(Value::as_str).map(str::to_owned),
            scope,
            can_be_blank: bool_field(kind, "can_be_blank", &name)?,
            is_monetary: bool_field(kind, "is_monetary", &name)?,
            name,
        });
    }
    rows.sort_by(|a, b| a.name.cmp(&b.name));
    let mut variants: Vec<&str> = rows.iter().map(|r| r.variant.as_str()).collect();
    variants.sort_unstable();
    if variants.windows(2).any(|pair| pair.first() == pair.last()) {
        return Err("two rule kinds map to the same Rust variant name".to_owned());
    }
    Ok(rows)
}

/// Maps Koha's scope column names to [`elzevir_data::RuleScope`] variants.
fn scope_variant(koha: &str, rule: &str) -> Result<&'static str, String> {
    match koha {
        "branchcode" => Ok("Branch"),
        "categorycode" => Ok("PatronCategory"),
        "itemtype" => Ok("ItemType"),
        other => Err(format!("rule `{rule}` has unknown scope `{other}`")),
    }
}

/// `max_holds` → `MaxHolds`.
pub(crate) fn camel_case(snake: &str) -> String {
    snake
        .split('_')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_ascii_uppercase().to_string() + chars.as_str()
            })
        })
        .collect()
}

/// Formats generated source with the workspace's rustfmt settings.
fn rustfmt(source: &str) -> Result<String, String> {
    let mut child = Command::new("rustfmt")
        .args(["--edition", "2024", "--emit", "stdout"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot run rustfmt: {e}"))?;
    child
        .stdin
        .take()
        .ok_or("rustfmt has no stdin")?
        .write_all(source.as_bytes())
        .map_err(|e| format!("cannot write to rustfmt: {e}"))?;
    let output = child
        .wait_with_output()
        .map_err(|e| format!("rustfmt failed: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "rustfmt rejected generated code:\n{}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    String::from_utf8(output.stdout).map_err(|e| format!("rustfmt output is not UTF-8: {e}"))
}

fn read_json(path: &PathBuf) -> Result<Value, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{} is not JSON: {e}", path.display()))
}

fn str_field<'a>(json: &'a Value, key: &str) -> Result<&'a str, String> {
    json.get(key)
        .and_then(Value::as_str)
        .ok_or(format!("missing string field `{key}`"))
}

fn bool_field(json: &Value, key: &str, rule: &str) -> Result<bool, String> {
    json.get(key)
        .and_then(Value::as_bool)
        .ok_or(format!("rule `{rule}` has no boolean `{key}`"))
}

/// Writing to a `String` cannot fail, but the error is still propagated, not dropped.
fn fmt_error(e: std::fmt::Error) -> String {
    format!("formatting generated code failed: {e}")
}

fn display(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .display()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camel_case_joins_snake_case_words() {
        assert_eq!(camel_case("max_holds"), "MaxHolds");
        assert_eq!(camel_case("lostreturn"), "Lostreturn");
        assert_eq!(camel_case("patron_maxissueqty"), "PatronMaxissueqty");
    }

    /// No rule kind of our own.
    fn none() -> Value {
        serde_json::json!({ "rule_kinds": [] })
    }

    #[test]
    fn a_kind_of_our_own_stands_beside_kohas_and_says_where_koha_keeps_it() {
        let json = serde_json::json!({ "source": { "file": "x" }, "rule_kinds": [
            { "name": "z", "scope": [], "can_be_blank": true, "is_monetary": false }
        ] });
        let own = serde_json::json!({ "rule_kinds": [
            { "name": "a", "koha": "t.c", "scope": [], "can_be_blank": false, "is_monetary": true }
        ] });
        let source = circulation_rule_kinds(&json, &own).unwrap();
        let place = |text: &str| {
            source
                .find(text)
                .unwrap_or_else(|| panic!("{text}: {source}"))
        };
        assert!(place("Rule `a`; Koha: `t.c`.") < place("Koha rule `z`."));
    }

    #[test]
    fn unknown_scope_is_an_error() {
        let json: Value = serde_json::from_str(
            r#"{ "source": { "file": "x" }, "rule_kinds": [
                { "name": "r", "scope": ["shelf"], "can_be_blank": true, "is_monetary": false }
            ] }"#,
        )
        .unwrap();
        let err = circulation_rule_kinds(&json, &none()).unwrap_err();
        assert!(err.contains("unknown scope `shelf`"), "{err}");
    }

    #[test]
    fn colliding_variant_names_are_an_error() {
        let json: Value = serde_json::from_str(
            r#"{ "source": { "file": "x" }, "rule_kinds": [
                { "name": "a_b", "scope": [], "can_be_blank": true, "is_monetary": false },
                { "name": "a__b", "scope": [], "can_be_blank": true, "is_monetary": false }
            ] }"#,
        )
        .unwrap();
        assert!(circulation_rule_kinds(&json, &none()).is_err());
    }
}
