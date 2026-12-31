// SPDX-License-Identifier: GPL-3.0-or-later
//! The coverage register of MARC21 (docs/specs/catalog/marc-coverage.md): read and validated
//! here, generated into `elzevir-data` by `codegen`. That it says what the reader does is
//! checked by the test `marc_coverage` of `elzevir-app`.

use std::fmt::Write as _;

use serde_json::Value;

/// The register.
pub(crate) const JSON: &str = "data/elzevir/marc-coverage.json";

/// The fields a line can have.
const FIELDS: [&str; 6] = ["tag", "status", "left", "quiet", "occurrences", "place"];

/// Each status and its variant in Rust.
const STATUSES: [(&str, &str); 4] = [
    ("read", "Read"),
    ("source_only", "SourceOnly"),
    ("not_converted", "NotConverted"),
    ("system", "System"),
];

/// One validated line.
#[derive(Debug)]
pub(crate) struct Line {
    tag: String,
    status: &'static str,
    left: String,
    quiet: String,
    occurrences: String,
    place: Option<String>,
}

/// Reads and validates the register: tags of three digits in order, known statuses, and
/// subfields that are in one list only.
pub(crate) fn read(json: &Value) -> Result<Vec<Line>, String> {
    let lines = json
        .get("fields")
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{JSON}: /fields is missing"))?
        .iter()
        .map(line)
        .collect::<Result<Vec<_>, _>>()?;
    if let Some(pair) = lines.windows(2).find(|pair| match pair {
        [before, after] => before.tag >= after.tag,
        _ => false,
    }) {
        return Err(format!("{JSON}: tags out of order or twice: {pair:?}"));
    }
    Ok(lines)
}

fn line(entry: &Value) -> Result<Line, String> {
    let wrong = |what: &str| format!("{JSON}: {what}: {entry}");
    let fields = entry.as_object().ok_or_else(|| wrong("not an object"))?;
    if fields.keys().any(|key| !FIELDS.contains(&key.as_str())) {
        return Err(wrong("unknown field"));
    }
    let text = |name: &str| match fields.get(name) {
        None => Ok(None),
        Some(Value::String(text)) if !text.is_empty() => Ok(Some(text.clone())),
        Some(_) => Err(wrong(name)),
    };
    let tag = text("tag")?.ok_or_else(|| wrong("no tag"))?;
    if tag.len() != 3 || !tag.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(wrong("the tag is not three digits"));
    }
    let name = text("status")?.ok_or_else(|| wrong("no status"))?;
    let status = STATUSES
        .iter()
        .find_map(|(key, variant)| (*key == name).then_some(*variant))
        .ok_or_else(|| wrong("unknown status"))?;
    let (left, quiet) = (
        text("left")?.unwrap_or_default(),
        text("quiet")?.unwrap_or_default(),
    );
    let codes = format!("{left}{quiet}");
    let twice = codes
        .char_indices()
        .any(|(at, code)| codes.chars().skip(at + 1).any(|other| other == code));
    if twice || !codes.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
        return Err(wrong("a subfield is wrong or there twice"));
    }
    if status != "Read" && !codes.is_empty() {
        return Err(wrong("only a field that is read has subfields left"));
    }
    let place = text("place")?;
    if (status == "SourceOnly") != place.is_some() {
        return Err(wrong("a place is for a field with one in BIBFRAME, always"));
    }
    Ok(Line {
        tag,
        status,
        left,
        quiet,
        occurrences: occurrences(text("occurrences")?.as_deref())
            .ok_or_else(|| wrong("unknown occurrences"))?,
        place,
    })
}

/// `first`, `first_with_second=1` or `first_without_first=4`; all when it is not said.
fn occurrences(written: Option<&str>) -> Option<String> {
    let Some(written) = written else {
        return Some("All".to_owned());
    };
    if written == "first" {
        return Some("First".to_owned());
    }
    let (rule, indicator) = written.split_once('=')?;
    let variant = match rule {
        "first_with_second" => "FirstWithSecond",
        "first_without_first" => "FirstWithoutFirst",
        _ => return None,
    };
    let digit = indicator.len() == 1 && indicator.bytes().all(|byte| byte.is_ascii_digit());
    digit.then(|| format!("{variant}(b'{indicator}')"))
}

/// The table in Rust.
pub(crate) fn generate(lines: &[Line], header: &str) -> Result<String, String> {
    let mut out = format!(
        "{header}use crate::marc_coverage::{{Coverage, FieldCoverage, Occurrences}};\n\n\
         /// Every line of the register, by tag.\n\
         pub static MARC_COVERAGE: [FieldCoverage; {}] = [\n",
        lines.len()
    );
    for line in lines {
        writeln!(
            out,
            "FieldCoverage {{ tag: {:?}, coverage: Coverage::{}, left: {:?}, quiet: {:?}, \
             occurrences: Occurrences::{}, place: {:?} }},",
            line.tag, line.status, line.left, line.quiet, line.occurrences, line.place
        )
        .map_err(|error| error.to_string())?;
    }
    out.push_str("];\n");
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_wrong_line_is_refused() {
        let read = |line: Value| read(&json!({ "fields": [line] })).map(|lines| lines.len());
        assert_eq!(
            read(json!({"tag": "245", "status": "read", "left": "h"})),
            Ok(1)
        );
        assert_eq!(
            read(json!({"tag": "502", "status": "source_only", "place": "Work/dissertation"})),
            Ok(1)
        );
        for wrong in [
            json!({"tag": "24", "status": "read"}),
            json!({"tag": "245", "status": "lida"}),
            json!({"tag": "245", "status": "read", "left": "hh"}),
            json!({"tag": "245", "status": "read", "left": "h", "quiet": "h"}),
            json!({"tag": "502", "status": "source_only"}),
            json!({"tag": "853", "status": "not_converted", "left": "a"}),
            json!({"tag": "520", "status": "read", "occurrences": "second"}),
            json!({"tag": "245", "status": "read", "note": "x"}),
        ] {
            assert!(read(wrong.clone()).is_err(), "{wrong}");
        }
    }

    #[test]
    fn tags_are_in_order_and_once() {
        let line = |tag: &str| json!({"tag": tag, "status": "system"});
        assert!(read(&json!({ "fields": [line("942"), line("999")] })).is_ok());
        assert!(read(&json!({ "fields": [line("999"), line("942")] })).is_err());
        assert!(read(&json!({ "fields": [line("999"), line("999")] })).is_err());
    }
}
