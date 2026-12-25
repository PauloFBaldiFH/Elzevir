// SPDX-License-Identifier: GPL-3.0-or-later
//! Patron import from a Koha spreadsheet: a CSV whose header names Koha's `borrowers`
//! columns (docs/specs/circulation/patron-sheet.md).

use std::collections::BTreeMap;
use std::io::{BufRead, Read};

use elzevir_domain::mobile_number::{MobileNumber, NumberDefaults};
use elzevir_domain::patron::{Cpf, Enrolment};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::import::table::{Delimiter, Encoding, TableError, TableReader};
use crate::patrons::{PatronField, PatronFields, ReadingHistory};

/// Most patrons in one file (item 1).
pub const MAX_SHEET_LINES: usize = 10_000;
/// Most bytes of one file (item 1).
pub const MAX_SHEET_BYTES: u64 = 8 * 1024 * 1024;

/// The columns the Elzevir reads (item 2).
pub const READ_COLUMNS: &[&str] = &[
    "cardnumber",
    "surname",
    "firstname",
    "preferred_name",
    "dateofbirth",
    "email",
    "emailpro",
    "phone",
    "mobile",
    "phonepro",
    "smsalertnumber",
    "streettype",
    "address",
    "streetnumber",
    "address2",
    "city",
    "state",
    "zipcode",
    "country",
    "branchcode",
    "categorycode",
    "dateenrolled",
    "dateexpiry",
    "borrowernotes",
    "privacy",
    "autorenew_checkouts",
    "password",
    "contactname",
    "contactfirstname",
    "relationship",
    "privacy_guarantor_checkouts",
    "privacy_guarantor_fines",
    "debarred",
    "debarredcomment",
    "patron_attributes",
    "guarantor_id",
    "guarantor_relationship",
    // The Elzevir's own, which Koha's file does not have.
    "cpf",
    EXTERNAL_ID,
];

/// The column of the external identifier, which is also a match point (items 2 and 6).
pub const EXTERNAL_ID: &str = "external_id";

/// The columns of the address, in the order the switch joins them.
pub(crate) const ADDRESS: &[&str] = &[
    "streettype",
    "address",
    "streetnumber",
    "address2",
    "city",
    "state",
    "zipcode",
    "country",
];

/// The date columns (item 4).
const DATES: &[&str] = &["dateofbirth", "dateenrolled", "dateexpiry", "debarred"];

/// How a line finds the patron it is (item 6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Matchpoint {
    /// By card number.
    Cardnumber,
    /// By the external identifier, when it is [`EXTERNAL_ID`] or the Koha type that became it,
    /// else by the value of a unique additional field, by its Koha code or name.
    Field(String),
}

/// Where the expiry is counted from (item 9).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExpiryUpdate {
    /// The file's `dateexpiry`, else the category from the enrolment for a new patron.
    #[default]
    Kept,
    /// The category, from the enrolment (Koha: `--update-expiration`).
    FromEnrolment,
    /// The category, from today (Koha: `--expiration-from-today`).
    FromToday,
    /// The category, from the matched patron's expiry (Koha: `--expiration-from-existing`).
    FromExisting,
}

/// The choices of one import (items 6 to 9).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SheetOptions {
    /// How a line finds its patron.
    pub matchpoint: Matchpoint,
    /// Whether a line that matches replaces the patron's columns (Koha: `--overwrite`).
    pub overwrite: bool,
    /// Whether the password of a matched patron changes (Koha: `--overwrite_passwords`).
    pub overwrite_passwords: bool,
    /// Koha columns a matched patron keeps (Koha: `--preserve-field`).
    pub preserve: Vec<String>,
    /// Whether the file's additional fields replace only the fields it names (Koha:
    /// `--preserve-extended-attributes`).
    pub preserve_fields: bool,
    /// Where the expiry is counted from.
    pub expiry: ExpiryUpdate,
}

/// One line that passed the checks of the file: its filled columns, dates in ISO, the
/// mobile number complete and the password hashed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SheetLine {
    /// Its number in the file, the header being 1.
    pub number: u64,
    /// Each column read with a value, from the cell or the default.
    pub cells: BTreeMap<String, String>,
    /// The additional fields, as code (or name) and value, sorted as Koha sorts them.
    pub attributes: Vec<(String, String)>,
    /// The OPAC password's hash, set by [`SheetLine::hash_password`].
    pub password_hash: Option<String>,
}

/// Why a line was refused, by Koha's key (item 5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LineRefusal {
    /// The line does not parse as CSV.
    BadParse,
    /// No surname.
    Surname,
    /// No branch, or one the library does not have.
    Branch,
    /// No category, or one the library does not have.
    Category,
    /// A date that does not read, in this column.
    BadDate(String),
    /// No card number, or another patron has it.
    Cardnumber,
    /// A field the library requires has no value (docs/specs/circulation/patron-form.md).
    Required(PatronField),
    /// A value breaks a rule of the patron record.
    Field(PatronField),
    /// An additional field the library does not have.
    AttributeType,
    /// A value of an additional field that is not of its kind or list.
    AttributeValue,
    /// More values than an additional field takes.
    AttributeRepeated,
    /// A unique value another patron holds.
    AttributeTaken,
    /// The line, or the patron it matches, is of a branch whose patrons the account does not
    /// see (staff-profiles.md, item 42c).
    OtherBranch,
}

impl LineRefusal {
    /// Koha's key of the refusal, and the column it names.
    #[must_use]
    pub fn key(&self) -> (&'static str, &str) {
        match self {
            Self::BadParse => ("badparse", ""),
            Self::Surname => ("missing_criticals", "surname"),
            Self::Branch => ("missing_criticals", "branchcode"),
            Self::Category => ("missing_criticals", "categorycode"),
            Self::BadDate(column) => ("bad_date", column),
            Self::Cardnumber => ("invalid_cardnumber", "cardnumber"),
            Self::Required(field) => ("missing_criticals", field_column(*field)),
            Self::Field(field) => ("invalid_field", field_column(*field)),
            Self::AttributeType => ("patron_attribute_invalid_type", "patron_attributes"),
            Self::AttributeValue => ("patron_attribute_invalid_value", "patron_attributes"),
            Self::AttributeRepeated => ("patron_attribute_non_repeatable", "patron_attributes"),
            Self::AttributeTaken => ("patron_attribute_unique_id_constraint", "patron_attributes"),
            Self::OtherBranch => ("other_branch", "branchcode"),
        }
    }
}

/// The Koha column of a patron field.
const fn field_column(field: PatronField) -> &'static str {
    match field {
        PatronField::Cardnumber => "cardnumber",
        PatronField::Surname => "surname",
        PatronField::FirstName => "firstname",
        PatronField::PreferredName => "preferred_name",
        PatronField::Cpf => "cpf",
        PatronField::ExternalId => EXTERNAL_ID,
        PatronField::DateOfBirth => "dateofbirth",
        PatronField::Email => "email",
        PatronField::SecondEmail => "emailpro",
        PatronField::Phone => "phone",
        PatronField::MobileNumber => "smsalertnumber",
        PatronField::Address => "address",
        PatronField::Expires => "dateexpiry",
        PatronField::StaffNote => "borrowernotes",
    }
}

/// What a line did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LineOutcome {
    /// A new patron.
    Imported,
    /// A patron the line matched, changed (Koha: `overwritten`).
    Overwritten,
    /// A patron the line matched, left as it was (Koha: `already_in_db`).
    AlreadyThere,
    /// Nothing written.
    Refused(LineRefusal),
}

/// Why a guarantor of a line was left out (item 11).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GuarantorLeft {
    /// No patron has the number.
    Unknown,
    /// The rules of guarantors refuse the link.
    Refused,
}

/// What the import did, line by line; values never, only numbers and keys (item 14).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SheetReport {
    /// Each line's outcome, by its number.
    pub lines: Vec<(u64, LineOutcome)>,
    /// Lines whose guarantor was left out.
    pub guarantors_left: Vec<(u64, GuarantorLeft)>,
    /// Restrictions added.
    pub restrictions: usize,
    /// Whether it was written; a preview writes nothing.
    pub written: bool,
}

impl SheetReport {
    /// How many lines had each outcome: imported, overwritten, already there, invalid.
    #[must_use]
    pub fn totals(&self) -> (usize, usize, usize, usize) {
        let count = |wanted: fn(&LineOutcome) -> bool| {
            self.lines
                .iter()
                .filter(|(_, outcome)| wanted(outcome))
                .count()
        };
        (
            count(|outcome| *outcome == LineOutcome::Imported),
            count(|outcome| *outcome == LineOutcome::Overwritten),
            count(|outcome| *outcome == LineOutcome::AlreadyThere),
            count(|outcome| matches!(outcome, LineOutcome::Refused(_))),
        )
    }
}

/// One import for the writer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SheetImport {
    /// The choices.
    pub options: SheetOptions,
    /// The lines that passed the file's checks.
    pub lines: Vec<SheetLine>,
    /// The lines the file's checks refused, kept for the report.
    pub refused: Vec<(u64, LineRefusal)>,
    /// The library's moment, for enrolments, expiries and restrictions.
    pub at: jiff::Zoned,
    /// Whether to write; otherwise the writer checks and reports only (item 13).
    pub confirm: bool,
}

/// What reading the file gave.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SheetRead {
    /// The lines that passed the file's checks.
    pub lines: Vec<SheetLine>,
    /// The lines refused, by number.
    pub refused: Vec<(u64, LineRefusal)>,
    /// Header columns the Elzevir does not read, with how many lines had them filled.
    pub not_kept: BTreeMap<String, usize>,
}

/// Why the file could not be read at all.
#[derive(Debug, thiserror::Error)]
pub enum SheetError {
    /// The CSV does not parse, or a limit of a cell or line was passed.
    #[error(transparent)]
    Table(#[from] TableError),
    /// The file is not UTF-8 text.
    #[error("the file is not UTF-8 text")]
    NotText,
    /// More than [`MAX_SHEET_LINES`] patrons or [`MAX_SHEET_BYTES`] bytes.
    #[error("the file has more than {MAX_SHEET_LINES} patrons or {MAX_SHEET_BYTES} bytes")]
    TooLarge,
    /// A default names a column the Elzevir does not read.
    #[error("the default names a column that is not read: {0}")]
    UnknownDefault(String),
}

/// Reads the file: header, cells, defaults, dates and the mobile number (items 1 to 5).
///
/// Koha: `Koha::Patrons::Import::import_patrons`, up to the patron's store.
///
/// # Errors
/// The file does not parse, is too large, or a default names an unknown column.
pub fn read(
    input: impl BufRead,
    defaults: &BTreeMap<String, String>,
    numbers: &NumberDefaults,
) -> Result<SheetRead, SheetError> {
    if let Some(column) = defaults
        .keys()
        .find(|column| !READ_COLUMNS.contains(&column.as_str()))
    {
        return Err(SheetError::UnknownDefault(column.clone()));
    }
    let mut limited = input.take(MAX_SHEET_BYTES + 1);
    let mut bytes = Vec::new();
    limited
        .read_to_end(&mut bytes)
        .map_err(|error| TableError {
            row: 1,
            column: 1,
            offset: 0,
            kind: error.into(),
        })?;
    if bytes.len() as u64 > MAX_SHEET_BYTES {
        return Err(SheetError::TooLarge);
    }
    // A file that is not text, such as a workbook, is not a sheet.
    let text = std::str::from_utf8(&bytes).map_err(|_| SheetError::NotText)?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    // Koha reads one physical line at a time, so a line that does not parse is refused
    // on its own and keeps its number in the file.
    let mut physical = text
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line));
    let Some(header) = physical.next().filter(|line| !line.trim().is_empty()) else {
        return Ok(SheetRead::default());
    };
    let Some(header) = cells_of(header).transpose()? else {
        return Ok(SheetRead::default());
    };
    // Koha: `prepare_columns` takes the spaces out of the column names.
    let header: Vec<String> = header.iter().map(|name| name.replace(' ', "")).collect();
    let mut read = SheetRead::default();
    let mut number: u64 = 1;
    for raw in physical {
        number += 1;
        if raw.trim().is_empty() {
            continue;
        }
        if read.lines.len() + read.refused.len() == MAX_SHEET_LINES {
            return Err(SheetError::TooLarge);
        }
        let Some(Ok(row)) = cells_of(raw) else {
            read.refused.push((number, LineRefusal::BadParse));
            continue;
        };
        if row.iter().all(|cell| cell.trim().is_empty()) {
            continue;
        }
        let mut cells = BTreeMap::new();
        for (name, value) in header.iter().zip(&row) {
            let value = value.trim();
            if value.is_empty() {
                continue;
            }
            if READ_COLUMNS.contains(&name.as_str()) {
                cells.insert(name.clone(), value.to_owned());
            } else {
                *read.not_kept.entry(name.clone()).or_default() += 1;
            }
        }
        for (column, value) in defaults {
            cells.entry(column.clone()).or_insert_with(|| value.clone());
        }
        match line(number, cells, numbers) {
            Ok(line) => read.lines.push(line),
            Err(why) => read.refused.push((number, why)),
        }
    }
    Ok(read)
}

/// The cells of one physical line, as Koha's `Text::CSV` parses it; `None` for a blank
/// line.
fn cells_of(line: &str) -> Option<Result<Vec<String>, TableError>> {
    let reader = TableReader::new(line.as_bytes(), Delimiter::Comma, Encoding::Utf8);
    match reader {
        Ok(mut reader) => reader.next().map(|row| row.map(|row| row.cells)),
        Err(error) => Some(Err(error)),
    }
}

/// The checks of one line that need no store (item 5).
fn line(
    number: u64,
    mut cells: BTreeMap<String, String>,
    numbers: &NumberDefaults,
) -> Result<SheetLine, LineRefusal> {
    if !cells.contains_key("surname") {
        return Err(LineRefusal::Surname);
    }
    if !cells.contains_key("categorycode") {
        return Err(LineRefusal::Category);
    }
    if !cells.contains_key("branchcode") {
        return Err(LineRefusal::Branch);
    }
    for column in DATES {
        if let Some(value) = cells.get_mut(*column) {
            let day = date(value).ok_or_else(|| LineRefusal::BadDate((*column).to_owned()))?;
            *value = day.to_string();
        }
    }
    if let Some(value) = cells.get_mut("smsalertnumber") {
        let (mobile, _) = MobileNumber::read(value, numbers)
            .map_err(|_| LineRefusal::Field(PatronField::MobileNumber))?;
        mobile.as_str().clone_into(value);
    }
    if let Some(value) = cells.get_mut("cpf") {
        let cpf = Cpf::parse(value).map_err(|_| LineRefusal::Field(PatronField::Cpf))?;
        cpf.digits().clone_into(value);
    }
    let attributes = cells
        .remove("patron_attributes")
        .map(|text| attributes(&text))
        .unwrap_or_default();
    Ok(SheetLine {
        number,
        cells,
        attributes,
        password_hash: None,
    })
}

/// A date as `YYYY-MM-DD` or `DD/MM/YYYY`, zero padded (item 4).
fn date(text: &str) -> Option<Date> {
    // Koha: `dt_from_string` wants two digits for the day and month and four for the
    // year, and refuses a year of zeros; a time after the date is left out.
    let text = text.get(..10)?;
    let (year, month, day) = if let Some((day, rest)) = text.split_once('/') {
        let (month, year) = rest.split_once('/')?;
        (year, month, day)
    } else {
        let mut parts = text.splitn(3, '-');
        (parts.next()?, parts.next()?, parts.next()?)
    };
    let digits = |part: &str, length: usize| {
        part.len() == length && part.bytes().all(|byte| byte.is_ascii_digit())
    };
    if !(digits(year, 4) && digits(month, 2) && digits(day, 2)) || year == "0000" {
        return None;
    }
    Date::new(year.parse().ok()?, month.parse().ok()?, day.parse().ok()?).ok()
}

/// The pairs of `patron_attributes`: `CODE:value`, separated by commas and quoted as CSV,
/// sorted by code and value.
///
/// Koha: `Koha::Patrons::Import::generate_patron_attributes`.
fn attributes(text: &str) -> Vec<(String, String)> {
    // Typographic quotes from spreadsheet tools count as straight ones.
    let text = text.replace(['\u{201c}', '\u{201d}'], "\"");
    let Some(Ok(row)) = TableReader::new(text.as_bytes(), Delimiter::Comma, Encoding::Utf8)
        .ok()
        .and_then(|mut reader| reader.next())
    else {
        return Vec::new();
    };
    let mut pairs: Vec<(String, String)> = row
        .cells
        .iter()
        .filter_map(|pair| {
            let (code, value) = pair.split_once(':')?;
            Some((code.trim().to_owned(), value.trim().to_owned()))
        })
        .filter(|(code, value)| !code.is_empty() && !value.is_empty())
        .collect();
    pairs.sort();
    pairs
}

impl SheetLine {
    /// Hashes the `password` column with `hash`, and drops the plain one.
    ///
    /// # Errors
    /// What `hash` gives.
    pub fn hash_password<E>(
        &mut self,
        hash: impl FnOnce(&str) -> Result<String, E>,
    ) -> Result<(), E> {
        if let Some(password) = self.cells.remove("password") {
            self.password_hash = Some(hash(&password)?);
        }
        Ok(())
    }

    /// The value of `column`, when the line has it.
    #[must_use]
    pub fn get(&self, column: &str) -> Option<&str> {
        self.cells.get(column).map(String::as_str)
    }

    /// Whether `column` is 1.
    #[must_use]
    pub fn is_on(&self, column: &str) -> bool {
        self.get(column) == Some("1")
    }

    /// Puts the line's columns on `fields`, except those `keep` names (items 7 and 8);
    /// the branch, category and expiry are the writer's.
    pub fn overlay(&self, fields: &mut PatronFields, keep: &[String]) {
        let has =
            |column: &str| self.cells.contains_key(column) && !keep.iter().any(|k| k == column);
        let text = |column: &str| self.get(column).map(str::to_owned);
        if has("cardnumber") {
            fields.cardnumber = text("cardnumber").unwrap_or_default();
        }
        if has("surname") {
            fields.surname = text("surname").unwrap_or_default();
        }
        if has("firstname") {
            fields.first_name = text("firstname");
        }
        if has("preferred_name") {
            fields.preferred_name = text("preferred_name");
        }
        if has("cpf") {
            fields.cpf = self.get("cpf").and_then(|cpf| Cpf::parse(cpf).ok());
        }
        if has(EXTERNAL_ID) {
            fields.external_id = text(EXTERNAL_ID);
        }
        if has("dateofbirth") {
            fields.date_of_birth = self.get("dateofbirth").and_then(|day| day.parse().ok());
        }
        if has("email") {
            fields.email = text("email");
        }
        if has("emailpro") {
            fields.second_email = text("emailpro");
        }
        if has("phone") || has("mobile") || has("phonepro") {
            fields.phone = text("phone")
                .or_else(|| text("mobile"))
                .or_else(|| text("phonepro"));
        }
        if has("smsalertnumber") {
            fields.mobile_number = self
                .get("smsalertnumber")
                .and_then(|number| MobileNumber::try_from(number.to_owned()).ok());
        }
        if ADDRESS.iter().any(|column| has(column)) {
            fields.address = self.address();
        }
        if has("dateenrolled")
            && let Some(day) = self.get("dateenrolled").and_then(|day| day.parse().ok())
        {
            fields.enrolled = day;
        }
        if has("borrowernotes") {
            fields.staff_note = text("borrowernotes");
        }
        if has("privacy") {
            // Koha: 0 is "forever", the patron's own choice to keep the history.
            fields.reading_history = if self.get("privacy") == Some("0") {
                ReadingHistory::Kept
            } else {
                ReadingHistory::NotKept
            };
        }
    }

    /// The address, joined as the switch joins it.
    fn address(&self) -> Option<String> {
        let street = [self.get("streettype"), self.get("address")]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ");
        let parts: Vec<&str> = std::iter::once(street.as_str())
            .chain(ADDRESS.iter().skip(2).filter_map(|column| self.get(column)))
            .filter(|part| !part.is_empty())
            .collect();
        (!parts.is_empty()).then(|| parts.join(", "))
    }

    /// The expiry the line sets, given the category's `enrolment`, the patron's current
    /// expiry for a match, and `today` (items 8 and 9); `None` takes it from the category.
    #[must_use]
    pub fn expiry(
        &self,
        update: ExpiryUpdate,
        (enrolment, enrolled, today): (Enrolment, Date, Date),
        existing: Option<Date>,
    ) -> Option<Date> {
        let from_file = self.get("dateexpiry").and_then(|day| day.parse().ok());
        match (update, existing) {
            (ExpiryUpdate::Kept, _) => from_file.or(existing),
            (ExpiryUpdate::FromEnrolment, _) | (ExpiryUpdate::FromExisting, None) => {
                enrolment.expiry(enrolled)
            }
            (ExpiryUpdate::FromToday, _) => enrolment.expiry(today),
            (ExpiryUpdate::FromExisting, Some(current)) => enrolment.expiry(current),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn the(text: &str) -> SheetRead {
        read(
            text.as_bytes(),
            &BTreeMap::new(),
            &NumberDefaults::default(),
        )
        .unwrap()
    }

    #[test]
    fn the_header_loses_its_spaces_and_unknown_columns_are_counted() {
        let read = the(
            "\u{feff}card number,surname,branchcode,categorycode,sort1\n\
             A1,Lima,CTR,ADU,x\n\
             ,,,,\n",
        );
        assert_eq!(read.lines.len(), 1);
        let line = read.lines.first().unwrap();
        assert_eq!(line.get("cardnumber"), Some("A1"));
        assert_eq!(read.not_kept.get("sort1"), Some(&1));
    }

    #[test]
    fn lines_without_a_surname_branch_or_category_or_with_a_bad_date_are_refused() {
        let read = the("cardnumber,surname,branchcode,categorycode,dateofbirth\n\
             A1,,CTR,ADU,\n\
             A2,Lima,,ADU,\n\
             A3,Lima,CTR,,\n\
             A4,Lima,CTR,ADU,31/02/2000\n\
             A5,Lima,CTR,ADU,5/3/2001\n\
             A6,Lima,CTR,ADU,05/03/2001 10:00\n");
        assert_eq!(
            read.refused,
            [
                (2, LineRefusal::Surname),
                (3, LineRefusal::Branch),
                (4, LineRefusal::Category),
                (5, LineRefusal::BadDate("dateofbirth".to_owned())),
                (6, LineRefusal::BadDate("dateofbirth".to_owned())),
            ]
        );
        assert_eq!(
            read.lines.first().unwrap().get("dateofbirth"),
            Some("2001-03-05")
        );
    }

    #[test]
    fn a_line_that_does_not_parse_is_refused_alone_and_lines_keep_their_number() {
        let read = the("cardnumber,surname,branchcode,categorycode\r\n\
             A1,Li\"ma,CTR,ADU\r\n\
             \r\n\
             A2,\"Lima,CTR,ADU\n\
             A3,Lima,CTR,ADU\n");
        assert_eq!(
            read.refused,
            [(2, LineRefusal::BadParse), (4, LineRefusal::BadParse)]
        );
        assert_eq!(
            read.lines
                .iter()
                .map(|line| line.number)
                .collect::<Vec<_>>(),
            [5]
        );
        assert!(matches!(
            read_with_defaults(b"PK\x03\x04\xff\xfe"),
            Err(SheetError::NotText)
        ));
    }

    fn read_with_defaults(bytes: &[u8]) -> Result<SheetRead, SheetError> {
        read(bytes, &BTreeMap::new(), &NumberDefaults::default())
    }

    #[test]
    fn defaults_fill_empty_cells_and_short_lines() {
        let defaults = BTreeMap::from([("branchcode".to_owned(), "CTR".to_owned())]);
        let read = read(
            "cardnumber,surname,categorycode,branchcode\nA1,Lima,ADU\n".as_bytes(),
            &defaults,
            &NumberDefaults::default(),
        )
        .unwrap();
        assert_eq!(read.lines.first().unwrap().get("branchcode"), Some("CTR"));
        let wrong = BTreeMap::from([("userid".to_owned(), "x".to_owned())]);
        assert!(matches!(
            super::read(&b""[..], &wrong, &NumberDefaults::default()),
            Err(SheetError::UnknownDefault(_))
        ));
    }

    #[test]
    fn attributes_are_pairs_sorted_by_code() {
        assert_eq!(
            attributes("TURNO:N,\u{201c}ESCOLA:Escola, A\u{201d},bad,X:"),
            [
                ("ESCOLA".to_owned(), "Escola, A".to_owned()),
                ("TURNO".to_owned(), "N".to_owned())
            ]
        );
    }

    #[test]
    fn the_overlay_keeps_what_the_file_lacks_or_preserves() {
        let read = the(
            "cardnumber,surname,firstname,branchcode,categorycode,city,privacy\n\
             A1,Lima,,CTR,ADU,Palotina,0\n",
        );
        let line = read.lines.first().unwrap();
        let mut fields = PatronFields {
            cardnumber: "OLD".to_owned(),
            surname: "Velho".to_owned(),
            first_name: Some("Ana".to_owned()),
            preferred_name: None,
            second_email: None,
            external_id: None,
            cpf: None,
            date_of_birth: None,
            email: Some("a@example.org".to_owned()),
            phone: None,
            mobile_number: None,
            address: None,
            branch: elzevir_domain::catalog::BranchId(1),
            category: elzevir_domain::patron::PatronCategoryId(1),
            enrolled: jiff::civil::date(2020, 1, 1),
            expires: None,
            staff_note: None,
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        };
        line.overlay(&mut fields, &["surname".to_owned()]);
        assert_eq!(fields.cardnumber, "A1");
        assert_eq!(fields.surname, "Velho", "preserved");
        assert_eq!(
            fields.first_name.as_deref(),
            Some("Ana"),
            "an empty cell keeps it"
        );
        assert_eq!(fields.email.as_deref(), Some("a@example.org"));
        assert_eq!(fields.address.as_deref(), Some("Palotina"));
        assert_eq!(fields.reading_history, ReadingHistory::Kept);
    }

    #[test]
    fn the_expiry_follows_the_update() {
        let read = the("surname,branchcode,categorycode,dateexpiry\nLima,CTR,ADU,2030-01-01\n");
        let line = read.lines.first().unwrap();
        let year = Enrolment::Months(12);
        let days = (
            year,
            jiff::civil::date(2026, 1, 10),
            jiff::civil::date(2026, 12, 5),
        );
        let existing = Some(jiff::civil::date(2027, 6, 1));
        assert_eq!(
            line.expiry(ExpiryUpdate::Kept, days, None),
            Some(jiff::civil::date(2030, 1, 1))
        );
        assert_eq!(
            line.expiry(ExpiryUpdate::FromEnrolment, days, existing),
            Some(jiff::civil::date(2027, 1, 10))
        );
        assert_eq!(
            line.expiry(ExpiryUpdate::FromToday, days, existing),
            Some(jiff::civil::date(2027, 12, 5))
        );
        assert_eq!(
            line.expiry(ExpiryUpdate::FromExisting, days, existing),
            Some(jiff::civil::date(2028, 6, 1))
        );
    }
}
