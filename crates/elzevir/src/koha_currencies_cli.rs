// SPDX-License-Identifier: GPL-3.0-or-later
//! The currencies of `migrate-koha` and `switch-from-koha`
//! (docs/specs/acquisitions/budgets.md, item 7).

use std::collections::BTreeMap;
use std::fmt::Write as _;

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::currencies::{CurrencyCommand, CurrencyOutput};
use elzevir_app::koha_migration::{
    CurrenciesRead, CurrencyLeftover, KohaCurrenciesMigrated, KohaPlan,
};
use elzevir_domain::acquisitions::currency::CurrencyCode;
use elzevir_store::ElzevirStore;

/// The codes `--currency NAME=CODE` gives Koha currencies, read before anything is
/// written so a mistyped code stops the switch at once.
pub(crate) fn names(given: &[String]) -> Result<BTreeMap<String, CurrencyCode>, String> {
    let mut names = BTreeMap::new();
    for pair in given {
        let (name, code) = pair
            .split_once('=')
            .ok_or_else(|| format!("--currency {pair}: write it as NAME=CODE, such as REAL=BRL"))?;
        let name = name.trim();
        if name.is_empty() {
            return Err(format!("--currency {pair}: the Koha name is empty"));
        }
        let code = CurrencyCode::parse(&code.trim().to_ascii_uppercase())
            .map_err(|_| format!("--currency {pair}: {code} is not an ISO 4217 currency code"))?;
        if names.insert(name.to_owned(), code).is_some() {
            return Err(format!("--currency {name} is given twice"));
        }
    }
    Ok(names)
}

/// The currencies, in one command, before the suggestions and the acquisitions that name
/// them.
pub(crate) fn migrate(
    store: &ElzevirStore,
    plan: &KohaPlan,
    names: &BTreeMap<String, CurrencyCode>,
) -> Result<(KohaCurrenciesMigrated, CurrenciesRead), String> {
    let (batch, read) = plan.currencies_batch(names);
    if batch.currencies.is_empty() {
        return Ok((KohaCurrenciesMigrated::default(), read));
    }
    let answer = store
        .submit(WriteCommand::Currencies(CurrencyCommand::MigrateKoha(
            Box::new(batch),
        )))
        .map_err(|e| e.to_string())?
        .wait()
        .map_err(|e| e.to_string())?;
    let WriteOutput::Currencies(CurrencyOutput::KohaMigrated(done)) = answer else {
        return Err("unexpected answer from the store".to_owned());
    };
    Ok((done, read))
}

/// Why a currency did not come, in the report's words.
pub(crate) const fn leftover(why: CurrencyLeftover) -> &'static str {
    match why {
        CurrencyLeftover::NoCode => "without an ISO 4217 code (name one with --currency NAME=CODE)",
        CurrencyLeftover::NoRate => "without a rate",
        CurrencyLeftover::CodeTwice => "giving a code another Koha currency already gave",
        CurrencyLeftover::NoActive => {
            "because no active currency came (name its code with --currency NAME=CODE)"
        }
    }
}

/// The report: counts, and the Koha names that need a code, which are the library's
/// settings and not personal data.
pub(crate) fn report(done: &KohaCurrenciesMigrated, read: &CurrenciesRead) -> String {
    let mut text = format!(
        "currencies: {} brought, {} already here\n",
        done.added, done.kept
    );
    // Writing to a String cannot fail.
    if done.replaced_active {
        text.push_str("currencies: Koha's active currency became the library's currency\n");
    }
    let counts = [
        (read.named, "whose code --currency gave"),
        (
            read.no_symbol,
            "without a symbol, given their code as symbol",
        ),
        (read.symbol_cut, "with a symbol cut to 5 characters"),
        (
            read.active_rate,
            "active with a rate other than 1, brought with rate 1",
        ),
    ];
    for (count, what) in counts {
        if count > 0 {
            writeln!(text, "currencies {what}: {count}").unwrap_or_default();
        }
    }
    for (why, count) in &read.left {
        writeln!(text, "currencies left out {}: {count}", leftover(*why)).unwrap_or_default();
    }
    let without_code: Vec<&str> = read
        .left_names
        .iter()
        .filter(|(_, why)| **why == CurrencyLeftover::NoCode)
        .map(|(name, _)| name.as_str())
        .collect();
    if !without_code.is_empty() {
        writeln!(
            text,
            "currencies without a code: {}",
            without_code.join(", ")
        )
        .unwrap_or_default();
    }
    if !read.unused_names.is_empty() {
        writeln!(
            text,
            "--currency names no Koha currency: {}",
            read.unused_names.join(", ")
        )
        .unwrap_or_default();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_take_name_equals_code() {
        let names = names(&["REAL=brl".to_owned(), " Dólar = USD".to_owned()]).unwrap();
        assert_eq!(names["REAL"].as_str(), "BRL");
        assert_eq!(names["Dólar"].as_str(), "USD");
        assert!(super::names(&["REAL".to_owned()]).is_err());
        assert!(super::names(&["REAL=REAL".to_owned()]).is_err());
        assert!(super::names(&["=BRL".to_owned()]).is_err());
        assert!(super::names(&["A=BRL".to_owned(), "A=USD".to_owned()]).is_err());
    }

    #[test]
    fn the_report_counts_and_names_the_currencies_left_without_a_code() {
        let done = KohaCurrenciesMigrated {
            added: 2,
            kept: 1,
            replaced_active: false,
        };
        let read = CurrenciesRead {
            left: [(CurrencyLeftover::NoCode, 1)].into(),
            left_names: [("PESO".to_owned(), CurrencyLeftover::NoCode)].into(),
            named: 1,
            ..CurrenciesRead::default()
        };
        assert_eq!(
            report(&done, &read),
            "currencies: 2 brought, 1 already here\n\
             currencies whose code --currency gave: 1\n\
             currencies left out without an ISO 4217 code (name one with --currency \
             NAME=CODE): 1\n\
             currencies without a code: PESO\n"
        );
    }
}
