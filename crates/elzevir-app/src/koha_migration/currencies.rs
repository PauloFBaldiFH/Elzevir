// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's currencies for the switch: the `currency` table
//! (docs/specs/acquisitions/budgets.md, item 7).
//!
//! Koha names a currency freely (`currency`, up to 10 characters) and may give its ISO 4217
//! code in `isocode`; the Elzevir names it by the code. The switch keeps Koha's name beside
//! the code so later tasks map vendors, lines and suggestions to it.

use std::collections::BTreeMap;

use elzevir_domain::acquisitions::currency::{Currency, CurrencyCode, CurrencyState, ExchangeRate};
use serde::{Deserialize, Serialize};

use super::dump::{Row, Table};
use super::{KohaPlan, text};

/// A row of `currency` as the dump has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KohaCurrencyRow {
    /// `currency`, Koha's name and key.
    pub name: String,
    /// `symbol`.
    pub symbol: Option<String>,
    /// `isocode`.
    pub isocode: Option<String>,
    /// `rate`, as written (`float(15,5)`).
    pub rate: Option<String>,
    /// `active` and `archived`, as one state.
    pub state: CurrencyState,
    /// `p_sep_by_space`.
    pub symbol_space: bool,
    /// `p_cs_precedes`; Koha's default is 1.
    pub symbol_first: bool,
}

/// A Koha currency, ready for the writer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaCurrency {
    /// Koha's name, kept at the edge.
    pub koha_name: String,
    /// The currency it becomes.
    pub currency: Currency,
}

/// The currencies of one switch, in one write.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaCurrenciesBatch {
    /// The currencies, the active one first.
    pub currencies: Vec<KohaCurrency>,
}

/// What the writer did with the batch.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KohaCurrenciesMigrated {
    /// Currencies added.
    pub added: usize,
    /// Currencies whose code the Elzevir already had, kept as they were.
    pub kept: usize,
    /// Whether Koha's active currency took the place of another one the Elzevir had.
    pub replaced_active: bool,
}

/// Why a Koha currency did not come (item 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CurrencyLeftover {
    /// Neither `isocode` nor `currency` is an ISO 4217 code, and `--currency` names none.
    NoCode,
    /// The rate is empty, zero or not a number, on a currency that is not active.
    NoRate,
    /// Another Koha currency already gave the same code.
    CodeTwice,
    /// No currency of the dump is active, so none can come: the Elzevir needs its own
    /// currency first.
    NoActive,
}

/// What the switch read and changed besides the currencies that came.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CurrenciesRead {
    /// Currencies left out, by reason.
    pub left: BTreeMap<CurrencyLeftover, usize>,
    /// Each Koha name left out and why, for the report and `verify-koha` to name: a
    /// currency's name is the library's setting, not personal data.
    pub left_names: BTreeMap<String, CurrencyLeftover>,
    /// Currencies whose code came from `--currency`.
    pub named: usize,
    /// Currencies without a symbol, given their code as symbol.
    pub no_symbol: usize,
    /// Symbols longer than 5 characters, cut.
    pub symbol_cut: usize,
    /// Active currencies whose Koha rate was not 1.
    pub active_rate: usize,
    /// `--currency` names that are no Koha currency of the dump.
    pub unused_names: Vec<String>,
}

/// Reads `currency` into the plan.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let rows = tables
        .get(&Table::Currencies)
        .map_or(&[][..], Vec::as_slice);
    let flag = |row: &Row, column: &str, default: bool| {
        text(row, column).map_or(default, |value| value != "0")
    };
    plan.currencies = rows
        .iter()
        .filter_map(|row| {
            Some(KohaCurrencyRow {
                name: text(row, "currency")?,
                symbol: text(row, "symbol"),
                isocode: text(row, "isocode"),
                rate: text(row, "rate"),
                state: CurrencyState::from_koha(
                    flag(row, "active", false),
                    flag(row, "archived", false),
                ),
                symbol_space: flag(row, "p_sep_by_space", false),
                symbol_first: flag(row, "p_cs_precedes", true),
            })
        })
        .collect();
}

impl KohaPlan {
    /// The currencies that come, with `names` giving the code of Koha names that carry
    /// none (`--currency NAME=CODE`), and what was left out (item 7).
    #[must_use]
    pub fn currencies_batch(
        &self,
        names: &BTreeMap<String, CurrencyCode>,
    ) -> (KohaCurrenciesBatch, CurrenciesRead) {
        let mut read = CurrenciesRead {
            unused_names: names
                .keys()
                .filter(|name| !self.currencies.iter().any(|row| &row.name == *name))
                .cloned()
                .collect(),
            ..CurrenciesRead::default()
        };
        let mut batch = KohaCurrenciesBatch::default();
        // The active one first, so the writer has the library's currency before the rest.
        let mut rows: Vec<&KohaCurrencyRow> = self.currencies.iter().collect();
        rows.sort_by_key(|row| row.state != CurrencyState::Active);
        for row in rows {
            match currency(row, names, &mut read) {
                Ok(currency)
                    if batch
                        .currencies
                        .iter()
                        .any(|kept| kept.currency.code == currency.code) =>
                {
                    *read.left.entry(CurrencyLeftover::CodeTwice).or_default() += 1;
                    read.left_names
                        .insert(row.name.clone(), CurrencyLeftover::CodeTwice);
                }
                Ok(currency) => batch.currencies.push(KohaCurrency {
                    koha_name: row.name.clone(),
                    currency,
                }),
                Err(why) => {
                    *read.left.entry(why).or_default() += 1;
                    read.left_names.insert(row.name.clone(), why);
                }
            }
        }
        if !batch.currencies.is_empty()
            && !batch
                .currencies
                .iter()
                .any(|kept| kept.currency.state == CurrencyState::Active)
        {
            *read.left.entry(CurrencyLeftover::NoActive).or_default() += batch.currencies.len();
            for kept in batch.currencies.drain(..) {
                read.left_names
                    .insert(kept.koha_name, CurrencyLeftover::NoActive);
            }
        }
        (batch, read)
    }
}

/// The code of a Koha currency: the one `--currency` names, else `isocode`, else the
/// name, when it is an ISO 4217 code.
fn code(
    row: &KohaCurrencyRow,
    names: &BTreeMap<String, CurrencyCode>,
    read: &mut CurrenciesRead,
) -> Option<CurrencyCode> {
    if let Some(code) = names.get(&row.name) {
        read.named += 1;
        return Some(*code);
    }
    [row.isocode.as_deref(), Some(row.name.as_str())]
        .into_iter()
        .flatten()
        .find_map(|candidate| CurrencyCode::parse(&candidate.to_ascii_uppercase()).ok())
}

fn currency(
    row: &KohaCurrencyRow,
    names: &BTreeMap<String, CurrencyCode>,
    read: &mut CurrenciesRead,
) -> Result<Currency, CurrencyLeftover> {
    let code = code(row, names, read).ok_or(CurrencyLeftover::NoCode)?;
    let state = row.state;
    let rate = row
        .rate
        .as_deref()
        .and_then(|rate| ExchangeRate::parse(rate).ok());
    let rate = if state == CurrencyState::Active {
        // Koha's form forces 1.0 for the active currency; an older row may say otherwise.
        read.active_rate += usize::from(rate != Some(ExchangeRate::ONE));
        ExchangeRate::ONE
    } else {
        rate.ok_or(CurrencyLeftover::NoRate)?
    };
    let symbol = match &row.symbol {
        None => {
            read.no_symbol += 1;
            code.as_str().to_owned()
        }
        Some(symbol) if symbol.chars().count() > 5 => {
            read.symbol_cut += 1;
            symbol.chars().take(5).collect()
        }
        Some(symbol) => symbol.clone(),
    };
    Ok(Currency {
        code,
        symbol,
        symbol_first: row.symbol_first,
        symbol_space: row.symbol_space,
        rate,
        state,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(name: &str, isocode: Option<&str>, rate: Option<&str>, active: bool) -> KohaCurrencyRow {
        KohaCurrencyRow {
            name: name.to_owned(),
            symbol: Some("$".to_owned()),
            isocode: isocode.map(str::to_owned),
            rate: rate.map(str::to_owned),
            state: CurrencyState::from_koha(active, false),
            symbol_first: true,
            symbol_space: false,
        }
    }

    fn plan(rows: Vec<KohaCurrencyRow>) -> KohaPlan {
        KohaPlan {
            currencies: rows,
            ..KohaPlan::default()
        }
    }

    fn codes(batch: &KohaCurrenciesBatch) -> Vec<(&str, &str, i64, CurrencyState)> {
        batch
            .currencies
            .iter()
            .map(|kept| {
                (
                    kept.koha_name.as_str(),
                    kept.currency.code.as_str(),
                    kept.currency.rate.scaled(),
                    kept.currency.state,
                )
            })
            .collect()
    }

    #[test]
    fn the_code_comes_from_the_flag_then_isocode_then_the_name() {
        let plan = plan(vec![
            row("USD", None, Some("5.43000"), false),
            row("REAL", None, Some("1.00000"), true),
            row("Euro", Some("eur"), Some("6.12000"), false),
            row("Peso", Some("ARSX"), Some("0.00580"), false),
        ]);
        // Edge case 6: without `--currency`, REAL has no code and nothing can come.
        let (batch, read) = plan.currencies_batch(&BTreeMap::new());
        assert!(batch.currencies.is_empty());
        assert_eq!(read.left_names["REAL"], CurrencyLeftover::NoCode);
        assert_eq!(read.left_names["Peso"], CurrencyLeftover::NoCode);
        assert_eq!(read.left_names["USD"], CurrencyLeftover::NoActive);
        assert_eq!(read.left[&CurrencyLeftover::NoActive], 2);
        assert_eq!(read.left[&CurrencyLeftover::NoCode], 2);
        let names = BTreeMap::from([
            ("REAL".to_owned(), CurrencyCode::parse("BRL").unwrap()),
            ("Nada".to_owned(), CurrencyCode::parse("JPY").unwrap()),
        ]);
        let (batch, read) = plan.currencies_batch(&names);
        assert_eq!(
            codes(&batch),
            [
                ("REAL", "BRL", 100_000, CurrencyState::Active),
                ("USD", "USD", 543_000, CurrencyState::Offered),
                ("Euro", "EUR", 612_000, CurrencyState::Offered),
            ]
        );
        assert_eq!(read.named, 1);
        assert_eq!(read.unused_names, ["Nada"]);
        assert_eq!(
            read.left_names,
            BTreeMap::from([("Peso".to_owned(), CurrencyLeftover::NoCode)])
        );
    }

    #[test]
    fn rates_symbols_and_repeated_codes() {
        let mut long = row("GBP", None, Some("7.00000"), false);
        long.symbol = Some("Pounds".to_owned());
        let mut bare = row("CHF", None, Some("6.5"), false);
        bare.symbol = None;
        bare.state = CurrencyState::Archived;
        let plan = plan(vec![
            row("BRL", None, Some("3.00000"), true),
            row("USD", None, Some("0.00000"), false),
            row("Dolar", Some("USD"), Some("5.00000"), false),
            row("Dollar", Some("USD"), Some("5.10000"), false),
            long,
            bare,
        ]);
        let (batch, read) = plan.currencies_batch(&BTreeMap::new());
        assert_eq!(
            codes(&batch),
            [
                ("BRL", "BRL", 100_000, CurrencyState::Active),
                ("Dolar", "USD", 500_000, CurrencyState::Offered),
                ("GBP", "GBP", 700_000, CurrencyState::Offered),
                ("CHF", "CHF", 650_000, CurrencyState::Archived),
            ]
        );
        assert_eq!(read.active_rate, 1, "the active BRL had rate 3");
        assert_eq!(read.left[&CurrencyLeftover::NoRate], 1);
        assert_eq!(read.left[&CurrencyLeftover::CodeTwice], 1);
        assert_eq!(read.left_names["Dollar"], CurrencyLeftover::CodeTwice);
        assert_eq!(read.left_names["USD"], CurrencyLeftover::NoRate);
        assert_eq!((read.symbol_cut, read.no_symbol), (1, 1));
        assert_eq!(batch.currencies[2].currency.symbol, "Pound");
        assert_eq!(batch.currencies[3].currency.symbol, "CHF");
    }

    #[test]
    fn an_empty_dump_brings_nothing_and_reports_nothing() {
        let (batch, read) = plan(Vec::new()).currencies_batch(&BTreeMap::new());
        assert!(batch.currencies.is_empty());
        assert_eq!(read, CurrenciesRead::default());
    }
}
