// SPDX-License-Identifier: GPL-3.0-or-later
//! Generates the ISO 4217 currency codes in `elzevir-data` from `data/iso/iso4217.json`,
//! which `tools/iso4217/extract.py` writes from the list published by the maintenance
//! agency (docs/specs/acquisitions/budgets.md, item 1).

use std::fmt::Write as _;

use serde_json::Value;

/// The committed extract of ISO 4217 "List one".
pub(crate) const JSON: &str = "data/iso/iso4217.json";

/// `iso4217.rs`: the source, its date and the currencies sorted by code.
pub(crate) fn generate(json: &Value, header: &str) -> Result<String, String> {
    let field = |pointer: &str| {
        json.pointer(pointer)
            .and_then(Value::as_str)
            .ok_or_else(|| format!("{JSON}: {pointer} is missing"))
    };
    let currencies = json
        .pointer("/currencies")
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{JSON}: /currencies is missing"))?;
    let mut out = header.to_owned();
    write!(
        out,
        "//! ISO 4217 currency codes, as published on {published}.\n\n\
         use crate::currency::IsoCurrency;\n\n\
         /// Where the list was downloaded from.\n\
         pub(crate) const SOURCE: &str = {source:?};\n\n\
         /// The publication date of the list.\n\
         pub(crate) const PUBLISHED: &str = {published:?};\n\n\
         /// Every currency, sorted by code.\n\
         #[rustfmt::skip]\n\
         pub(crate) static CURRENCIES: &[IsoCurrency] = &[\n",
        published = field("/published")?,
        source = field("/source")?,
    )
    .map_err(|e| e.to_string())?;
    let mut previous = String::new();
    for currency in currencies {
        let text = |name: &str| {
            currency
                .get(name)
                .and_then(Value::as_str)
                .ok_or_else(|| format!("{JSON}: a currency lacks {name}"))
        };
        let code = text("code")?;
        if code.len() != 3 || !code.bytes().all(|b| b.is_ascii_uppercase()) {
            return Err(format!("{JSON}: odd code {code:?}"));
        }
        if code <= previous.as_str() {
            return Err(format!("{JSON}: {code} is out of order or repeated"));
        }
        let minor_units = currency
            .get("minor_units")
            .and_then(Value::as_u64)
            .filter(|units| *units <= 4)
            .ok_or_else(|| format!("{JSON}: {code} has odd minor units"))?;
        writeln!(
            out,
            "    IsoCurrency {{ code: {code:?}, name: {:?}, number: {:?}, minor_units: {minor_units} }},",
            text("name")?,
            text("number")?,
        )
        .map_err(|e| e.to_string())?;
        code.clone_into(&mut previous);
    }
    out.push_str("];\n");
    Ok(out)
}
