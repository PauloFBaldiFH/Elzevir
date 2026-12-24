// SPDX-License-Identifier: GPL-3.0-or-later
//! The declaration of personal data, `data/elzevir/personal-data.json`
//! (docs/specs/circulation/lgpd.md, items 22 to 27 and 42; evolution roadmap items W2-09 and W2-27): read and
//! validated here, generated into `elzevir-data` by `codegen`.
//!
//! Validation refuses what would make the declaration lie: a table twice, a column in two
//! places, a table without a link or with both a link and a `through`, a treatment that needs
//! a link without one, a table kept or refused at anonymization while it has personal columns,
//! a treatment without its reason, a table with links that does not say which of them are
//! movement, and a table that no key of the export carries. The store
//! test `personal_data` compares the declaration with the migrated schema.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use serde_json::Value;

/// The committed declaration.
pub(crate) const JSON: &str = "data/elzevir/personal-data.json";

/// What anonymizing a patron does to a table's rows, by its declaration name.
const TREATMENTS: [(&str, &str); 6] = [
    ("delete", "Deleted"),
    ("unlink", "Unlinked"),
    ("clear", "Cleared"),
    ("kept", "Kept"),
    ("refused", "Refused"),
    ("custom", "Custom"),
];

/// What stops the deletion of a record, by its declaration name (item 41). The movement of
/// the audit log is the store's own and has no table here.
const MOVEMENTS: [(&str, &str); 11] = [
    ("loans", "Loans"),
    ("holds", "Holds"),
    ("account", "Account"),
    ("restrictions", "Restrictions"),
    ("notices", "Notices"),
    ("messages", "Messages"),
    ("requests", "Requests"),
    ("cards", "Cards"),
    ("lists", "Lists"),
    ("guarantor", "Guarantor"),
    ("donor", "Donor"),
];

/// One validated table.
pub(crate) struct Table {
    name: String,
    links: Vec<String>,
    through: Option<String>,
    personal: Vec<String>,
    other: Vec<String>,
    export: Vec<String>,
    treatment: &'static str,
    movement: Vec<(String, &'static str)>,
    why: Option<String>,
}

impl Table {
    /// The statement that anonymizes the table's rows of patron `?1`, when the treatment is
    /// one the declaration alone decides.
    fn statement(&self) -> Option<String> {
        let matches = self
            .links
            .iter()
            .map(|link| format!("{link} = ?1"))
            .collect::<Vec<_>>()
            .join(" OR ");
        match self.treatment {
            "Deleted" => Some(format!("DELETE FROM {} WHERE {matches}", self.name)),
            "Unlinked" | "Cleared" => {
                let unlinked = if self.treatment == "Unlinked" {
                    self.links.as_slice()
                } else {
                    &[]
                };
                let set = unlinked
                    .iter()
                    .chain(&self.personal)
                    .map(|column| format!("{column} = NULL"))
                    .collect::<Vec<_>>()
                    .join(", ");
                Some(format!("UPDATE {} SET {set} WHERE {matches}", self.name))
            }
            _ => None,
        }
    }
}

/// Reads and validates the declaration.
pub(crate) fn read(json: &Value) -> Result<Vec<Table>, String> {
    let tables = json
        .get("tables")
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{JSON}: `tables` must be an array"))?;
    let mut seen = BTreeSet::new();
    let mut read = Vec::with_capacity(tables.len());
    for entry in tables {
        let table = table(entry)?;
        if !seen.insert(table.name.clone()) {
            return Err(format!("{JSON}: table `{}` is declared twice", table.name));
        }
        read.push(table);
    }
    Ok(read)
}

/// A table of what the public does that keeps nobody's data, and why (item 27a).
pub(crate) struct Anonymous {
    name: String,
    columns: Vec<String>,
    why: String,
}

/// Reads and validates the tables declared as without personal data: each with every column
/// and a reason, and none of them also declared with data of a patron.
pub(crate) fn read_anonymous(json: &Value, tables: &[Table]) -> Result<Vec<Anonymous>, String> {
    let entries = json
        .get("without_personal_data")
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{JSON}: `without_personal_data` must be an array"))?;
    let mut seen: BTreeSet<String> = tables.iter().map(|table| table.name.clone()).collect();
    entries
        .iter()
        .map(|entry| {
            let name = identifier(entry, "table")?;
            let columns = identifiers(entry, "columns", &name, false)?;
            if columns.is_empty() {
                return Err(format!("{JSON}: table `{name}`: name its columns"));
            }
            if !seen.insert(name.clone()) {
                return Err(format!("{JSON}: table `{name}` is declared twice"));
            }
            let why = entry
                .get("why")
                .and_then(Value::as_str)
                .filter(|why| !why.trim().is_empty())
                .ok_or_else(|| {
                    format!("{JSON}: table `{name}`: say `why` it holds no personal data")
                })?
                .to_owned();
            Ok(Anonymous { name, columns, why })
        })
        .collect()
}

fn table(entry: &Value) -> Result<Table, String> {
    let name = identifier(entry, "table")?;
    let context = |problem: &str| format!("{JSON}: table `{name}`: {problem}");
    let links = identifiers(entry, "links", &name, true)?;
    let through = match entry.get("through") {
        None => None,
        Some(Value::String(text)) if !text.trim().is_empty() => Some(text.clone()),
        Some(_) => return Err(context("`through` must be a non-empty string")),
    };
    if links.is_empty() == through.is_none() {
        return Err(context("give either `links` or `through`"));
    }
    let personal = identifiers(entry, "personal", &name, false)?;
    let other = identifiers(entry, "other", &name, false)?;
    let mut columns = BTreeSet::new();
    for column in links.iter().chain(&personal).chain(&other) {
        if !columns.insert(column) {
            return Err(context(&format!("column `{column}` is declared twice")));
        }
    }
    let export = identifiers(entry, "export", &name, true)?;
    if export.is_empty() {
        return Err(context("no key of the patron's data export carries it"));
    }
    let given = entry.get("anonymize").and_then(Value::as_str).unwrap_or("");
    let treatment = TREATMENTS
        .iter()
        .find(|(key, _)| *key == given)
        .map(|(_, variant)| *variant)
        .ok_or_else(|| context(&format!("unknown `anonymize` value `{given}`")))?;
    let movement = movement(entry, &name, &links)?;
    let why = entry.get("why").and_then(Value::as_str).map(str::to_owned);
    match treatment {
        "Deleted" | "Unlinked" | "Cleared" if links.is_empty() => {
            return Err(context(
                "only a table with `links` can be deleted, unlinked or cleared",
            ));
        }
        "Cleared" if personal.is_empty() => {
            return Err(context("`clear` needs personal columns"));
        }
        // While a row of a refused table is there the patron is not anonymized, so none of its
        // columns stays behind.
        "Kept" if !personal.is_empty() => {
            return Err(context(
                "a table with personal columns must lose them at anonymization",
            ));
        }
        "Kept" | "Refused" | "Custom" if why.as_deref().is_none_or(str::is_empty) => {
            return Err(context("say `why` its rows are treated this way"));
        }
        _ => {}
    }
    Ok(Table {
        name,
        links,
        through,
        personal,
        other,
        export,
        treatment,
        movement,
        why,
    })
}

/// Which links of the table are movement, and of which kind (item 42): a table with links
/// says it, even when none is, and one that follows another says nothing.
fn movement(
    entry: &Value,
    table: &str,
    links: &[String],
) -> Result<Vec<(String, &'static str)>, String> {
    let context = |problem: &str| format!("{JSON}: table `{table}`: {problem}");
    let kinds = match (entry.get("movement"), links.is_empty()) {
        (None, true) => return Ok(Vec::new()),
        (None, false) => {
            return Err(context(
                "say in `movement` which links stop the deletion of the record",
            ));
        }
        (Some(_), true) => return Err(context("only a table with `links` has `movement`")),
        (Some(value), false) => value
            .as_object()
            .ok_or_else(|| context("`movement` must be an object of link and kind"))?,
    };
    kinds
        .iter()
        .map(|(link, kind)| {
            if !links.contains(link) {
                return Err(context(&format!("`movement` names `{link}`, not a link")));
            }
            MOVEMENTS
                .iter()
                .find(|(key, _)| kind.as_str() == Some(key))
                .map(|(_, variant)| (link.clone(), *variant))
                .ok_or_else(|| context(&format!("unknown `movement` kind {kind}")))
        })
        .collect()
}

fn identifier(entry: &Value, key: &str) -> Result<String, String> {
    let text = entry
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{JSON}: every table needs `{key}`"))?;
    if is_identifier(text) {
        Ok(text.to_owned())
    } else {
        Err(format!(
            "{JSON}: `{text}` is not a lowercase SQL identifier"
        ))
    }
}

/// A list of identifiers; `optional` lets the key be absent, as an empty list.
fn identifiers(
    entry: &Value,
    key: &str,
    table: &str,
    optional: bool,
) -> Result<Vec<String>, String> {
    let Some(value) = entry.get(key) else {
        return if optional {
            Ok(Vec::new())
        } else {
            Err(format!("{JSON}: table `{table}` needs `{key}`"))
        };
    };
    let items = value
        .as_array()
        .ok_or_else(|| format!("{JSON}: table `{table}`: `{key}` must be an array"))?;
    items
        .iter()
        .map(|item| {
            item.as_str()
                .filter(|text| is_identifier(text))
                .map(str::to_owned)
                .ok_or_else(|| {
                    format!("{JSON}: table `{table}`: `{key}` holds {item}, not an identifier")
                })
        })
        .collect()
}

/// Lowercase letters, digits and underscores, not starting with a digit: the names the schema
/// uses, which the generated statements put in SQL as they are.
fn is_identifier(text: &str) -> bool {
    text.chars()
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c == '_')
        && text
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// The generated module.
pub(crate) fn generate(
    tables: &[Table],
    anonymous: &[Anonymous],
    header: &str,
) -> Result<String, String> {
    let fmt = |e: std::fmt::Error| e.to_string();
    let mut out = header.to_owned();
    out.push_str(
        "//! The declaration of personal data (docs/specs/circulation/lgpd.md, items 22 to 27).\n\n\
         use crate::personal_data::{AnonymousTable, Anonymized, Movement, PersonalTable};\n\n\
         /// Every table that keeps data about a patron, in the declaration's order.\n\
         pub const PERSONAL_TABLES: &[PersonalTable] = &[\n",
    );
    for table in tables {
        let movement = table
            .movement
            .iter()
            .map(|(link, kind)| format!("({link:?}, Movement::{kind})"))
            .collect::<Vec<_>>()
            .join(", ");
        writeln!(
            out,
            "PersonalTable {{ table: {:?}, links: &{:?}, through: {:?}, personal: &{:?}, \
             other: &{:?}, export: &{:?}, anonymized: Anonymized::{}, \
             movement: &[{movement}], why: {:?}, \
             statement: {:?} }},",
            table.name,
            table.links,
            table.through,
            table.personal,
            table.other,
            table.export,
            table.treatment,
            table.why,
            table.statement(),
        )
        .map_err(fmt)?;
    }
    out.push_str(
        "];\n\n/// The tables of what the public does that keep nobody's data (item 27a).\n\
         pub const ANONYMOUS_TABLES: &[AnonymousTable] = &[\n",
    );
    for table in anonymous {
        writeln!(
            out,
            "AnonymousTable {{ table: {:?}, columns: &{:?}, why: {:?} }},",
            table.name, table.columns, table.why
        )
        .map_err(fmt)?;
    }
    out.push_str("];\n");
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(entry: &str) -> Result<Vec<Table>, String> {
        read(&serde_json::from_str(&format!(r#"{{"tables":[{entry}]}}"#)).unwrap())
    }

    #[test]
    fn statements_follow_the_treatment() {
        let tables = one(
            r#"{"table":"g","links":["a_id","b_id"],"movement":{},"personal":["name"],"other":["id"],
                "export":["g"],"anonymize":"delete"}"#,
        )
        .unwrap();
        assert_eq!(
            tables[0].statement().unwrap(),
            "DELETE FROM g WHERE a_id = ?1 OR b_id = ?1"
        );
        let tables = one(
            r#"{"table":"s","links":["patron_id"],"movement":{},"personal":["note"],"other":[],
                "export":["s"],"anonymize":"unlink"}"#,
        )
        .unwrap();
        assert_eq!(
            tables[0].statement().unwrap(),
            "UPDATE s SET patron_id = NULL, note = NULL WHERE patron_id = ?1"
        );
        let tables = one(
            r#"{"table":"n","links":["patron_id"],"movement":{},"personal":["to_address"],"other":[],
                "export":["n"],"anonymize":"clear"}"#,
        )
        .unwrap();
        assert_eq!(
            tables[0].statement().unwrap(),
            "UPDATE n SET to_address = NULL WHERE patron_id = ?1"
        );
    }

    #[test]
    fn a_table_without_personal_data_says_its_columns_and_why() {
        let read = |entry: &str| {
            let json: Value =
                serde_json::from_str(&format!(r#"{{"without_personal_data":[{entry}]}}"#)).unwrap();
            read_anonymous(&json, &[]).map(|tables| tables.len())
        };
        let whole = r#"{"table":"m","columns":["day"],"why":"only counts"}"#;
        assert_eq!(read(whole), Ok(1));
        for entry in [
            r#"{"table":"m","columns":[],"why":"only counts"}"#,
            r#"{"table":"m","columns":["day"],"why":" "}"#,
            r#"{"table":"m","why":"only counts"}"#,
            &format!("{whole},{whole}"),
        ] {
            assert!(read(entry).is_err(), "{entry}");
        }
        assert!(read_anonymous(&Value::Null, &[]).is_err());
    }

    #[test]
    fn a_table_with_links_says_which_are_movement() {
        let entry = |movement: &str| {
            one(&format!(
                r#"{{"table":"g","links":["a_id","b_id"],"personal":[],"other":["id"],
                    "export":["g"],{movement}"anonymize":"delete"}}"#
            ))
        };
        let tables = entry(r#""movement":{"b_id":"guarantor"},"#).unwrap();
        assert_eq!(tables[0].movement, [("b_id".to_owned(), "Guarantor")]);
        for (movement, problem) in [
            ("", "say in `movement`"),
            (r#""movement":[],"#, "must be an object"),
            (r#""movement":{"id":"loans"},"#, "not a link"),
            (r#""movement":{"a_id":"walks"},"#, "unknown `movement`"),
        ] {
            let error = entry(movement).err().unwrap();
            assert!(error.contains(problem), "{error}");
        }
        let error = one(
            r#"{"table":"x","through":"y","personal":[],"other":[],"export":["x"],
                "movement":{},"anonymize":"kept","why":"stays"}"#,
        )
        .err()
        .unwrap();
        assert!(error.contains("only a table with `links`"), "{error}");
    }

    #[test]
    fn a_kept_table_with_personal_columns_is_refused() {
        let error = one(
            r#"{"table":"k","links":["patron_id"],"movement":{},"personal":["email"],"other":[],
                "export":["k"],"anonymize":"kept","why":"stays"}"#,
        )
        .err()
        .unwrap();
        assert!(error.contains("must lose them"), "{error}");
        // A row that keeps the patron from being anonymized leaves nothing behind.
        one(
            r#"{"table":"h","links":["patron_id"],"movement":{"patron_id":"holds"},
                "personal":["note"],"other":[],"export":["h"],"anonymize":"refused","why":"open"}"#,
        )
        .unwrap();
    }

    #[test]
    fn a_table_the_export_leaves_out_is_refused() {
        let error = one(
            r#"{"table":"x","links":["patron_id"],"movement":{},"personal":[],"other":[],
                "export":[],"anonymize":"delete"}"#,
        )
        .err()
        .unwrap();
        assert!(error.contains("export"), "{error}");
    }

    #[test]
    fn a_column_twice_and_a_bad_name_are_refused() {
        assert!(
            one(
                r#"{"table":"x","links":["patron_id"],"movement":{},"personal":["a"],"other":["a"],
                "export":["x"],"anonymize":"delete"}"#
            )
            .is_err()
        );
        assert!(
            one(
                r#"{"table":"x; DROP","links":["patron_id"],"movement":{},"personal":[],"other":[],
                "export":["x"],"anonymize":"delete"}"#
            )
            .is_err()
        );
    }

    #[test]
    fn custom_needs_a_reason_and_through_cannot_be_deleted() {
        assert!(
            one(
                r#"{"table":"x","links":["patron_id"],"movement":{},"personal":[],"other":[],
                "export":["x"],"anonymize":"custom"}"#
            )
            .is_err()
        );
        assert!(
            one(r#"{"table":"x","through":"y","personal":[],"other":[],
                "export":["x"],"anonymize":"delete"}"#)
            .is_err()
        );
    }
}
