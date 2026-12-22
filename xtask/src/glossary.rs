// SPDX-License-Identifier: GPL-3.0-or-later
//! Generates the glossary in `elzevir-data`, which the assistant explains terms from
//! (docs/specs/interface/assistant.md, section 5.5). `check-terms` reads the same file.

use std::fmt::Write as _;

use serde_json::Value;

/// The glossary of the interface.
pub(crate) const JSON: &str = "data/elzevir/glossary.json";

/// `glossary.rs`: every concept, in the order of the file.
pub(crate) fn generate(json: &Value, header: &str) -> Result<String, String> {
    let concepts = json
        .pointer("/concepts")
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{JSON}: /concepts is missing"))?;
    let mut out = header.to_owned();
    out.push_str(
        "//! The terms of the interface.\n\n\
         use crate::Term;\n\n\
         /// Every term, in the order of the glossary.\n\
         #[rustfmt::skip]\n\
         pub static TERMS: &[Term] = &[\n",
    );
    for concept in concepts {
        let text = |name: &str| {
            concept
                .get(name)
                .and_then(Value::as_str)
                .ok_or_else(|| format!("{JSON}: a concept lacks {name}: {concept}"))
        };
        let avoided: Vec<&str> = concept
            .get("avoid")
            .and_then(Value::as_object)
            .into_iter()
            .flat_map(|languages| languages.values())
            .filter_map(Value::as_array)
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        writeln!(
            out,
            "    Term {{\n        en: {:?},\n        pt_br: {:?},\n        definition: {:?},\n        \
             avoided: &{avoided:?},\n    }},",
            text("en")?,
            text("pt-BR")?,
            text("definition")?,
        )
        .map_err(|e| e.to_string())?;
    }
    out.push_str("];\n");
    Ok(out)
}
