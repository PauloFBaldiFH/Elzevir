// SPDX-License-Identifier: GPL-3.0-or-later
//! What the rows of a returned sheet ask for, before anything is written
//! (docs/specs/acquisitions/order-sheets.md, items 12 to 15).

use std::collections::{BTreeMap, BTreeSet};

use elzevir_domain::acquisitions::amount::{Amount, DecimalMark, MAX_AMOUNT, parse_scaled};
use elzevir_domain::acquisitions::currency::CurrencyCode;
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::order_line::LineDraft;
use elzevir_domain::acquisitions::purchasing::Purchasing;
use elzevir_domain::acquisitions::rate::{Discount, MAX_DISCOUNT, MAX_TAX_RATE, TaxRate};
use elzevir_domain::catalog::isbn13;
use elzevir_domain::written_forms::DateForm;
use jiff::civil::Date;

use super::reading::{ReturnedRow, ReturnedSheet};
use super::{SheetColumn, SheetLine};
use crate::order_lines::{LineId, StoredLine};
use crate::order_record::ShortRecord;
use crate::reports::file::FileCell;
use crate::suggestion_cost::FundChoice;

/// The columns that change a line (item 13).
pub const COMING_BACK: [SheetColumn; 12] = [
    SheetColumn::Quantity,
    SheetColumn::Fund,
    SheetColumn::Currency,
    SheetColumn::ListPrice,
    SheetColumn::Discount,
    SheetColumn::TaxRate,
    SheetColumn::Replacement,
    SheetColumn::Unit,
    SheetColumn::Uncertain,
    SheetColumn::Expected,
    SheetColumn::Note,
    SheetColumn::VendorNote,
];

/// How the library writes what the cells say, and what a line may name.
#[derive(Debug, Clone, Copy)]
pub struct Terms<'a> {
    /// The decimal mark.
    pub mark: DecimalMark,
    /// The form of a date, never [`DateForm::Language`].
    pub date: DateForm,
    /// The words for "yes" and for "no", in every language, in lower case.
    pub yes_no: (&'a [String], &'a [String]),
    /// The funds the staff member may order from.
    pub funds: &'a [FundChoice],
    /// The vendor's terms, for new lines.
    pub vendor: &'a Purchasing,
}

/// Why a row makes nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowProblem {
    /// Its number is no line of this basket, or a cancelled one's.
    OtherLine,
    /// Another row has its number.
    RepeatedLine,
    /// It has neither a line number, nor a title, nor an ISBN.
    Nothing,
    /// The cell of this column cannot be read.
    Cell(SheetColumn, String),
    /// The number could be read in two ways.
    TwoWays(SheetColumn, String),
    /// The ISBN lost its digits.
    LostIsbn(String),
    /// No fund offered has this code.
    UnknownFund(String),
    /// Funds of two budgets have this code.
    FundOfTwoBudgets(String),
}

impl RowProblem {
    /// The Fluent key that explains it.
    #[must_use]
    pub const fn message_key(&self) -> &'static str {
        match self {
            Self::OtherLine => "order-sheet-row-other-line",
            Self::RepeatedLine => "order-sheet-row-repeated-line",
            Self::Nothing => "order-sheet-row-nothing",
            Self::Cell(..) => "order-sheet-row-cell",
            Self::TwoWays(..) => "order-sheet-row-two-ways",
            Self::LostIsbn(_) => "order-sheet-row-lost-isbn",
            Self::UnknownFund(_) => "order-sheet-row-unknown-fund",
            Self::FundOfTwoBudgets(_) => "order-sheet-row-two-budgets",
        }
    }

    /// The column and the text it is about, if any.
    #[must_use]
    pub fn about(&self) -> (Option<SheetColumn>, &str) {
        match self {
            Self::Cell(column, text) | Self::TwoWays(column, text) => (Some(*column), text),
            Self::LostIsbn(text) | Self::UnknownFund(text) | Self::FundOfTwoBudgets(text) => {
                (None, text)
            }
            Self::OtherLine | Self::RepeatedLine | Self::Nothing => (None, ""),
        }
    }
}

/// What a line becomes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineChange {
    /// The line.
    pub line: LineId,
    /// Its version when it was compared.
    pub row_version: i64,
    /// Its fund.
    pub fund: FundId,
    /// Its currency.
    pub currency: Option<CurrencyCode>,
    /// Its terms.
    pub terms: LineDraft,
    /// The columns whose value changes, never empty.
    pub changed: Vec<SheetColumn>,
}

/// A line the file brings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewLine {
    /// Its record, as the row describes it.
    pub record: ShortRecord,
    /// Its fund; `None` takes the one chosen on the page.
    pub fund: Option<FundId>,
    /// Its currency; `None` takes the vendor's.
    pub currency: Option<CurrencyCode>,
    /// Its terms.
    pub terms: LineDraft,
}

/// What a row asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowAction {
    /// Nothing that comes back changed.
    Same,
    /// A line changes.
    Change(Box<LineChange>),
    /// A line is added.
    New(Box<NewLine>),
    /// Nothing, for this reason.
    Left(RowProblem),
}

/// A row, read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowRead {
    /// Its number in the file.
    pub number: u64,
    /// What it asks for.
    pub action: RowAction,
    /// The columns that say something else and from which nothing is written (item 13).
    pub not_written: Vec<SheetColumn>,
}

/// What the file asks for, row by row, and the lines it no longer has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetRead {
    /// Each row, in the file's order.
    pub rows: Vec<RowRead>,
    /// The lines without a row; empty when the file has no line numbers.
    pub missing: Vec<LineId>,
}

/// Compares `sheet` with the basket's `lines`; `exported` is what the export writes of a
/// line under a column.
pub fn compare(
    sheet: &ReturnedSheet,
    lines: &[SheetLine],
    terms: &Terms<'_>,
    exported: impl Fn(&SheetLine, SheetColumn) -> FileCell,
) -> SheetRead {
    let by_number: BTreeMap<i64, &SheetLine> =
        lines.iter().map(|line| (line.line.id.0, line)).collect();
    let numbers: Vec<LineNumber> = sheet
        .rows
        .iter()
        .map(|row| line_number(sheet, row))
        .collect();
    let mut once = BTreeSet::new();
    let mut twice = BTreeSet::new();
    for number in &numbers {
        if let LineNumber::Written(number) = number
            && !once.insert(*number)
        {
            twice.insert(*number);
        }
    }
    let rows = sheet
        .rows
        .iter()
        .zip(&numbers)
        .map(|(row, number)| {
            let cells: BTreeMap<_, _> = sheet
                .cells(row)
                .map(|(column, cell)| (column.as_str(), (column, cell)))
                .collect();
            let cells = Cells(cells);
            let (action, not_written) = match number {
                LineNumber::Missing => match new_line(&cells, terms) {
                    Ok(line) => (RowAction::New(Box::new(line)), Vec::new()),
                    Err(problem) => (RowAction::Left(problem), Vec::new()),
                },
                LineNumber::Written(number) if twice.contains(number) => {
                    (RowAction::Left(RowProblem::RepeatedLine), Vec::new())
                }
                LineNumber::Written(number) => match by_number.get(number) {
                    None => (RowAction::Left(RowProblem::OtherLine), Vec::new()),
                    Some(line) => changed_line(&cells, line, terms, &exported),
                },
                LineNumber::Unreadable => (RowAction::Left(RowProblem::OtherLine), Vec::new()),
            };
            RowRead {
                number: row.number,
                action,
                not_written,
            }
        })
        .collect();
    let missing = if sheet.has(SheetColumn::Line) {
        lines
            .iter()
            .map(|line| line.line.id)
            .filter(|id| !once.contains(&id.0))
            .collect()
    } else {
        Vec::new()
    };
    SheetRead { rows, missing }
}

/// The cells of a row, by the name of their column.
struct Cells<'a>(BTreeMap<&'static str, (SheetColumn, &'a str)>);

impl<'a> Cells<'a> {
    /// What the row says under `column`; `None` when it is empty or the file lacks it.
    fn get(&self, column: SheetColumn) -> Option<&'a str> {
        self.0
            .get(column.as_str())
            .map(|(_, cell)| *cell)
            .filter(|cell| !cell.is_empty())
    }

    /// Whether the file has `column`.
    fn has(&self, column: SheetColumn) -> bool {
        self.0.contains_key(column.as_str())
    }

    fn text(&self, column: SheetColumn) -> String {
        self.get(column).unwrap_or_default().to_owned()
    }
}

/// What a row has under the line number.
#[derive(Debug, Clone, Copy)]
enum LineNumber {
    /// Nothing: it brings a line.
    Missing,
    /// Something that is not a number.
    Unreadable,
    /// This number.
    Written(i64),
}

fn line_number(sheet: &ReturnedSheet, row: &ReturnedRow) -> LineNumber {
    let found = sheet
        .cells(row)
        .find(|(column, cell)| *column == SheetColumn::Line && !cell.is_empty());
    let Some((_, cell)) = found else {
        return LineNumber::Missing;
    };
    cell.strip_suffix(".0")
        .unwrap_or(cell)
        .parse()
        .map_or(LineNumber::Unreadable, LineNumber::Written)
}

type Read<T> = Result<T, RowProblem>;

fn unreadable(column: SheetColumn, text: &str) -> RowProblem {
    RowProblem::Cell(column, text.to_owned())
}

/// A row of a line of the basket: what changes, and what it says that is not written.
fn changed_line(
    cells: &Cells<'_>,
    line: &SheetLine,
    terms: &Terms<'_>,
    exported: &impl Fn(&SheetLine, SheetColumn) -> FileCell,
) -> (RowAction, Vec<SheetColumn>) {
    let mut not_written = Vec::new();
    let mut differing = Vec::new();
    for (column, cell) in cells.0.values() {
        // What another language calls the status is not a difference worth telling.
        if matches!(column, SheetColumn::Line | SheetColumn::Status)
            || says(*column, cell, &exported(line, *column))
            || (*column == SheetColumn::Created
                && day(cell, terms.date) == Ok(line.line.created_on))
        {
            continue;
        }
        if COMING_BACK.contains(column) {
            differing.push(*column);
        } else {
            not_written.push(*column);
        }
    }
    let action = match change(cells, &line.line, terms, &differing) {
        Ok(change) if change.changed.is_empty() => RowAction::Same,
        Ok(change) => RowAction::Change(Box::new(change)),
        Err(problem) => RowAction::Left(problem),
    };
    (action, not_written)
}

/// Whether `cell` says what the export wrote, whatever program saved it since.
fn says(column: SheetColumn, cell: &str, exported: &FileCell) -> bool {
    match exported {
        FileCell::Empty => cell.is_empty(),
        FileCell::Text(text) => {
            let words = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
            words(cell) == words(text)
                || (column == SheetColumn::Isbn && isbn(cell).is_ok_and(|read| read == *text))
        }
        FileCell::Number { plain, shown } => {
            let read = |text: &str| scaled(text, 6, DecimalMark::Point, i64::MAX).ok();
            cell == shown || read(cell).is_some_and(|value| read(plain) == Some(value))
        }
    }
}

/// `line` with the `differing` columns as the row has them.
fn change(
    cells: &Cells<'_>,
    line: &StoredLine,
    terms: &Terms<'_>,
    differing: &[SheetColumn],
) -> Read<LineChange> {
    use SheetColumn as C;
    let kept = &line.terms;
    let mut made = LineChange {
        line: line.id,
        row_version: line.row_version,
        fund: line.fund,
        currency: line.currency,
        terms: LineDraft {
            quantity: kept.quantity,
            list_price: kept.list_price,
            discount: kept.discount,
            tax_rate: kept.tax_rate,
            replacement: kept.replacement,
            unit: kept.unit,
            uncertain: kept.uncertain,
            note: kept.note.clone(),
            vendor_note: kept.vendor_note.clone(),
            delivery_on: kept.delivery_on,
        },
        changed: Vec::new(),
    };
    for column in COMING_BACK {
        if !differing.contains(&column) {
            continue;
        }
        let cell = cells.get(column);
        let to = &mut made.terms;
        let differs = match (column, cell) {
            (C::Note, _) => replaced(&mut to.note, cells.text(column)),
            (C::VendorNote, _) => replaced(&mut to.vendor_note, cells.text(column)),
            (C::Replacement, _) => {
                let price = cell.map(|text| amount(column, text, terms)).transpose()?;
                replaced(&mut to.replacement, price)
            }
            (C::Unit, _) => {
                let price = cell.map(|text| amount(column, text, terms)).transpose()?;
                replaced(&mut to.unit, price)
            }
            (C::Expected, _) => {
                let day = cell.map(|text| day(text, terms.date)).transpose()?;
                replaced(&mut to.delivery_on, day)
            }
            (C::Quantity, Some(text)) => replaced(&mut to.quantity, copies(text)?),
            (C::Fund, Some(text)) => {
                if text.to_lowercase() == line.fund_code.to_lowercase() {
                    false
                } else {
                    replaced(&mut made.fund, fund(cells, text, terms)?)
                }
            }
            (C::Currency, Some(text)) => replaced(&mut made.currency, Some(currency(text)?)),
            (C::ListPrice, Some(text)) => {
                replaced(&mut to.list_price, amount(column, text, terms)?)
            }
            (C::Discount, Some(text)) => replaced(&mut to.discount, discount(text, terms)?),
            (C::TaxRate, Some(text)) => replaced(&mut to.tax_rate, tax_rate(text, terms)?),
            (C::Uncertain, Some(text)) => replaced(&mut to.uncertain, yes_no(text, terms)?),
            // An empty cell keeps what the line has (item 13).
            _ => false,
        };
        if differs {
            made.changed.push(column);
        }
    }
    Ok(made)
}

/// Puts `with` in `place`; whether it was something else.
fn replaced<T: PartialEq>(place: &mut T, with: T) -> bool {
    let differs = *place != with;
    *place = with;
    differs
}

/// The line a row without a number brings (item 15).
fn new_line(cells: &Cells<'_>, terms: &Terms<'_>) -> Read<NewLine> {
    use SheetColumn as C;
    let typed = cells.get(C::Isbn).map(isbn).transpose()?;
    if typed.is_none() && cells.get(C::Title).is_none() {
        return Err(RowProblem::Nothing);
    }
    let price = cells
        .get(C::ListPrice)
        .map(|text| amount(C::ListPrice, text, terms))
        .transpose()?;
    let optional = |column: SheetColumn| {
        cells
            .get(column)
            .map(|text| amount(column, text, terms))
            .transpose()
    };
    let uncertain = cells
        .get(C::Uncertain)
        .map(|text| yes_no(text, terms))
        .transpose()?;
    Ok(NewLine {
        record: ShortRecord {
            title: cells.text(C::Title),
            author: cells.text(C::Author),
            isbn: typed.unwrap_or_default(),
            ean: String::new(),
            publisher: cells.text(C::Publisher),
            year: cells.text(C::Published),
            edition: cells.text(C::Edition),
            series: cells.text(C::Series),
            content: None,
        },
        fund: cells
            .get(C::Fund)
            .map(|code| fund(cells, code, terms))
            .transpose()?,
        currency: cells.get(C::Currency).map(currency).transpose()?,
        terms: LineDraft {
            quantity: cells.get(C::Quantity).map_or(Ok(1), copies)?,
            list_price: price.unwrap_or(Amount::ZERO),
            discount: match cells.get(C::Discount) {
                Some(text) => discount(text, terms)?,
                None => terms.vendor.discount.unwrap_or(Discount::ZERO),
            },
            tax_rate: match cells.get(C::TaxRate) {
                Some(text) => tax_rate(text, terms)?,
                None => terms.vendor.tax_rate.unwrap_or(TaxRate::ZERO),
            },
            replacement: optional(C::Replacement)?,
            unit: optional(C::Unit)?,
            uncertain: uncertain.unwrap_or(false) || price.is_none(),
            note: cells.text(C::Note),
            vendor_note: cells.text(C::VendorNote),
            delivery_on: cells
                .get(C::Expected)
                .map(|text| day(text, terms.date))
                .transpose()?,
        },
    })
}

/// Why a number is not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NotANumber {
    Malformed,
    TwoWays,
}

impl NotANumber {
    fn problem(self, column: SheetColumn, text: &str) -> RowProblem {
        match self {
            Self::Malformed => unreadable(column, text),
            Self::TwoWays => RowProblem::TwoWays(column, text.to_owned()),
        }
    }
}

/// Reads `text` with `places` decimal places, whichever mark it was written with (item 14).
fn scaled(text: &str, places: u32, mark: DecimalMark, max: i64) -> Result<i64, NotANumber> {
    let marks: Vec<char> = text.chars().filter(|c| matches!(c, '.' | ',')).collect();
    let of = |mark: char| {
        if mark == ',' {
            DecimalMark::Comma
        } else {
            DecimalMark::Point
        }
    };
    let used = match marks.as_slice() {
        [] => mark,
        [only] => {
            let used = of(*only);
            let after = text.rsplit(*only).next().unwrap_or_default();
            if used != mark && after.len() == 3 && !text.starts_with('0') {
                return Err(NotANumber::TwoWays);
            }
            used
        }
        // Marks that repeat stand between thousands; the last of two kinds is the decimal's.
        [first, .., last] if first == last => match of(*first) {
            DecimalMark::Comma => DecimalMark::Point,
            DecimalMark::Point => DecimalMark::Comma,
        },
        [.., last] => of(*last),
    };
    let read =
        |text: &str| parse_scaled(text, places, used, max).map_err(|_| NotANumber::Malformed);
    let decimal = match used {
        DecimalMark::Comma => ',',
        DecimalMark::Point => '.',
    };
    let Some((whole, fraction)) = text.split_once(decimal) else {
        return read(text);
    };
    let kept: String = fraction.chars().take(places as usize).collect();
    let more = fraction.chars().nth(places as usize);
    // The arithmetic of a spreadsheet leaves places no price has.
    if !fraction.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(NotANumber::Malformed);
    }
    let value = read(&format!("{whole}{decimal}{kept}"))?;
    Ok(value + i64::from(more.is_some_and(|digit| digit >= '5')))
}

fn amount(column: SheetColumn, text: &str, terms: &Terms<'_>) -> Read<Amount> {
    // A currency's sign or code before the number says nothing the currency column does not.
    let bare = text
        .trim_start_matches(|c: char| c.is_alphabetic() || c.is_whitespace() || "$€£¥".contains(c));
    let read = scaled(bare, 6, terms.mark, MAX_AMOUNT).map_err(|why| why.problem(column, text))?;
    Amount::from_millionths(read).map_err(|_| unreadable(column, text))
}

/// `text` without the sign of a percentage.
fn percentage(text: &str) -> &str {
    text.strip_suffix('%').unwrap_or(text).trim_end()
}

fn discount(text: &str, terms: &Terms<'_>) -> Read<Discount> {
    let column = SheetColumn::Discount;
    let read = scaled(percentage(text), 4, terms.mark, MAX_DISCOUNT);
    Discount::from_ten_thousandths(read.map_err(|why| why.problem(column, text))?)
        .map_err(|_| unreadable(column, text))
}

fn tax_rate(text: &str, terms: &Terms<'_>) -> Read<TaxRate> {
    let column = SheetColumn::TaxRate;
    let read = scaled(percentage(text), 2, terms.mark, MAX_TAX_RATE);
    TaxRate::from_ten_thousandths(read.map_err(|why| why.problem(column, text))?)
        .map_err(|_| unreadable(column, text))
}

fn copies(text: &str) -> Read<u16> {
    let whole = text
        .split_once(['.', ','])
        .filter(|(_, rest)| !rest.is_empty() && rest.len() < 3 && rest.bytes().all(|b| b == b'0'))
        .map_or(text, |(whole, _)| whole);
    whole
        .parse()
        .map_err(|_| unreadable(SheetColumn::Quantity, text))
}

fn currency(text: &str) -> Read<CurrencyCode> {
    CurrencyCode::parse(text).map_err(|_| unreadable(SheetColumn::Currency, text))
}

fn yes_no(text: &str, terms: &Terms<'_>) -> Read<bool> {
    let said = text.to_lowercase();
    let (yes, no) = terms.yes_no;
    if yes.contains(&said) || matches!(said.as_str(), "1" | "true" | "x") {
        Ok(true)
    } else if no.contains(&said) || matches!(said.as_str(), "0" | "false") {
        Ok(false)
    } else {
        Err(unreadable(SheetColumn::Uncertain, text))
    }
}

/// The fund offered with `code`; the row's budget tells two of them apart.
fn fund(cells: &Cells<'_>, code: &str, terms: &Terms<'_>) -> Read<FundId> {
    let wanted = code.to_lowercase();
    let mut found: Vec<&FundChoice> = terms
        .funds
        .iter()
        .filter(|fund| fund.active && fund.code.to_lowercase() == wanted)
        .collect();
    if found.len() > 1
        && cells.has(SheetColumn::Budget)
        && let Some(budget) = cells.get(SheetColumn::Budget)
    {
        found.retain(|fund| fund.budget == budget);
    }
    match found.as_slice() {
        [only] => Ok(only.id),
        [] => Err(RowProblem::UnknownFund(code.to_owned())),
        _ => Err(RowProblem::FundOfTwoBudgets(code.to_owned())),
    }
}

/// The day of a cell: as the library writes it, `2027-04-01`, or the day number of a
/// spreadsheet, which counts from 1899-12-30.
fn day(text: &str, form: DateForm) -> Read<Date> {
    let refused = || unreadable(SheetColumn::Expected, text);
    // A spreadsheet adds the time to the day.
    let given = text.split(['T', ' ']).next().unwrap_or(text);
    if let Ok(serial) = given.strip_suffix(".0").unwrap_or(given).parse::<i32>() {
        // From 1954 to 2119: the years a year typed alone cannot be mistaken for.
        if !(20_000..=80_000).contains(&serial) {
            return Err(refused());
        }
        return jiff::civil::date(1899, 12, 30)
            .checked_add(jiff::Span::new().days(serial))
            .map_err(|_| refused());
    }
    let parts: Vec<i16> = given
        .split(['/', '.', '-'])
        .map(str::parse)
        .collect::<Result<_, _>>()
        .map_err(|_| refused())?;
    let (year, month, day) = match (parts.as_slice(), form) {
        ([year, month, day], _) if *year > 31 => (*year, *month, *day),
        ([month, day, year], DateForm::MonthDayYear) => (*year, *month, *day),
        ([day, month, year], DateForm::DayMonthYear | DateForm::DayMonthYearDots) => {
            (*year, *month, *day)
        }
        // The library writes the year first: only a day past 12 says which is which.
        ([day, month, year], _) if *day > 12 => (*year, *month, *day),
        ([month, day, year], _) if *day > 12 => (*year, *month, *day),
        ([..], _) => return Err(refused()),
    };
    let (Ok(month), Ok(day)) = (i8::try_from(month), i8::try_from(day)) else {
        return Err(refused());
    };
    // A year of two digits would be read as one of the first century.
    if year < 1000 {
        return Err(refused());
    }
    Date::new(year, month, day).map_err(|_| refused())
}

/// The ISBN of a cell, with the zeros a spreadsheet took from its start (item 14). One that
/// is not valid stays as written: the record's own check says so.
fn isbn(text: &str) -> Read<String> {
    let text = text.strip_suffix(".0").unwrap_or(text);
    let symbols: String = text.chars().filter(|c| !matches!(c, '-' | ' ')).collect();
    let exponent = symbols
        .to_ascii_uppercase()
        .split_once('E')
        .is_some_and(|(number, power)| {
            number.starts_with(|c: char| c.is_ascii_digit())
                && power.trim_start_matches('+').parse::<u8>().is_ok()
        });
    if exponent {
        return Err(RowProblem::LostIsbn(text.to_owned()));
    }
    let lost_zeros = (6..10).contains(&symbols.len()) && isbn13(&symbols).is_none();
    let restored = format!("{symbols:0>10}");
    if lost_zeros && isbn13(&restored).is_some() {
        return Ok(restored);
    }
    Ok(text.to_owned())
}

#[cfg(test)]
mod tests;
