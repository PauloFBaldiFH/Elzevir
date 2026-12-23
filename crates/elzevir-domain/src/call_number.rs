// SPDX-License-Identifier: GPL-3.0-or-later
//! The author notation of a call number from the library's own author table, such as
//! the Tabela PHA or a Cutter-Sanborn table (docs/specs/catalog/call-number.md).
//!
//! The tables are copyrighted and never ship with Elzevir: the library gives its copy as
//! text, one row per line, and [`AuthorTable::parse`] reads it. The rules follow the
//! explanation of the PHA table: the entry right before the name in alphabetical order,
//! the initial of the surname, the number and the initial of the title without its
//! initial article.

use std::collections::{BTreeMap, BTreeSet};

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::initial_articles::ANY_LANGUAGE;

/// Most lines a table may have; the printed tables have a few thousand.
pub const MAX_TABLE_LINES: usize = 100_000;

/// Most bytes of one line of a table.
const MAX_LINE: usize = 512;

/// Most lines kept in each list of a [`TableReport`].
const MAX_REPORTED: usize = 30;

/// One entry of the table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableEntry {
    /// One-based line in the installed file.
    pub line: usize,
    /// The entry as the sort compares it ([`name_key`]).
    pub key: String,
    /// The number, as printed.
    pub number: String,
    /// The entry as printed.
    pub text: String,
}

/// An author table, its entries by initial letter and in key order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AuthorTable {
    letters: BTreeMap<char, Vec<TableEntry>>,
    named: BTreeMap<String, Self>,
    report: TableReport,
}

/// What reading a table found, for the library to check against the book.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TableReport {
    /// Lines with an entry or a row (blank lines and `#` comments do not count).
    pub lines: usize,
    /// Entries kept.
    pub entries: usize,
    /// Lines with no number or no entry, by line number (the first 30).
    pub not_understood: Vec<usize>,
    /// Entries whose number comes before the number of the entry before them, which is a
    /// typing error in a decimal table (the first 30), by line number.
    pub out_of_order: Vec<usize>,
    /// Entries already in the table, by line number (the first 30); the first one stays.
    pub repeated: Vec<usize>,
}

/// Why a table could not be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TableError {
    /// More lines than [`MAX_TABLE_LINES`].
    #[error("the table has more than {MAX_TABLE_LINES} lines")]
    TooLong,
    /// No line gave an entry.
    #[error("the table has no entries")]
    Empty,
    /// Malformed or repeated section header.
    #[error("invalid or duplicate author table name on line {0}")]
    Header(usize),
}

/// How the record is entered: the main entry decides the letter and the number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MainEntry<'a> {
    /// A person or a family, as `Surname, Forename`.
    Person(&'a str),
    /// An organization, a meeting or a jurisdiction: its first word.
    Corporate(&'a str),
    /// Use the complete local filing text, including internal spaces.
    Filing(&'a str),
    /// No author: the first word of the title, with no mark of the title.
    Title,
}

/// The author notation of a record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notation {
    /// The notation, such as `A848d`.
    pub notation: String,
    /// The entry of the table it comes from, as printed.
    pub entry: String,
    /// The entry's number.
    pub number: String,
}

/// Why there is no notation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NotationError {
    /// The name (or the title) does not start with a letter.
    #[error("the name does not start with a letter")]
    NoLetter,
    /// The table has no entry for the name's letter.
    #[error("the table has no entry for the letter")]
    NoEntryForLetter,
}

/// The default section is empty. Named sections use the legacy file ID syntax.
#[must_use]
pub fn valid_section(name: &str) -> bool {
    name.len() <= 48
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

impl AuthorTable {
    /// Reads a table given as text, one row per line: `entry number`, `number entry`, or
    /// a row of the PHA book, `entry number entry`; tabs or `;` may separate the parts,
    /// and a comma when the number is next to it (`Sampaio M.,184`).
    ///
    /// # Errors
    ///
    /// [`TableError`] for excessive input, invalid headers or empty sections.
    pub fn parse(text: &str) -> Result<(Self, TableReport), TableError> {
        let mut report = TableReport::default();
        let mut table = Self::default();
        let mut name = "";
        let mut rows = Vec::new();
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        for (index, line) in text.lines().enumerate() {
            let number = index + 1;
            if number > MAX_TABLE_LINES {
                return Err(TableError::TooLong);
            }
            if let Some(header) = line.trim().strip_prefix('@') {
                table.add_section(name, std::mem::take(&mut rows), &mut report)?;
                name = header.strip_prefix("table ").unwrap_or("").trim();
                if table.named.len() >= 32
                    || name.is_empty()
                    || !valid_section(name)
                    || table.named.contains_key(name)
                {
                    return Err(TableError::Header(number));
                }
            } else {
                rows.push((number, line));
            }
        }
        table.add_section(name, rows, &mut report)?;
        Ok((table, report))
    }

    /// Counts and bounded diagnostics for this section only.
    #[must_use]
    pub fn report(&self) -> &TableReport {
        &self.report
    }

    /// Browse in filing order, skipping whole initial groups before the offset.
    pub fn rows(&self, mut offset: usize) -> impl Iterator<Item = &TableEntry> {
        self.letters.values().flat_map(move |group| {
            let skip = offset.min(group.len());
            offset -= skip;
            group.iter().skip(skip)
        })
    }

    /// Locate a normalized filing key and its zero-based position in this section.
    /// A key before all entries in its initial group selects the first.
    ///
    /// # Errors
    /// Returns a missing or unsupported initial without crossing letter boundaries.
    pub fn match_key(&self, key: &str) -> Result<(usize, &TableEntry), NotationError> {
        let letter = key
            .chars()
            .next()
            .filter(char::is_ascii_lowercase)
            .ok_or(NotationError::NoLetter)?;
        let entries = self
            .letters
            .get(&letter)
            .ok_or(NotationError::NoEntryForLetter)?;
        let index = entries
            .partition_point(|row| row.key.as_str() <= key)
            .saturating_sub(1);
        let start: usize = self
            .letters
            .range(..letter)
            .map(|(_, rows)| rows.len())
            .sum();
        let found = entries.get(index).ok_or(NotationError::NoEntryForLetter)?;
        Ok((start + index, found))
    }

    /// The empty name selects the original table. Missing sections never fall back.
    #[must_use]
    pub fn select(&self, name: &str) -> Option<&Self> {
        if name.is_empty() {
            Some(self)
        } else {
            self.named.get(name)
        }
    }

    /// Stable identifiers available for selection in addition to the default.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.named.keys().map(String::as_str)
    }

    fn add_section(
        &mut self,
        name: &str,
        lines: Vec<(usize, &str)>,
        total: &mut TableReport,
    ) -> Result<(), TableError> {
        let mut report = TableReport::default();
        let mut seen: BTreeMap<char, BTreeSet<String>> = BTreeMap::new();
        let mut rows: BTreeMap<char, Vec<TableEntry>> = BTreeMap::new();
        for (number, line) in lines {
            let line = line.trim_end_matches('\r');
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            report.lines += 1;
            let Some((left, digits, right)) = split_row(line).filter(|_| line.len() <= MAX_LINE)
            else {
                note(&mut report.not_understood, number);
                continue;
            };
            for side in [left, right] {
                let side = side.trim();
                if side.is_empty() {
                    continue;
                }
                let key = name_key(side);
                let Some(letter) = key.chars().next().filter(char::is_ascii_lowercase) else {
                    note(&mut report.not_understood, number);
                    continue;
                };
                let keys = seen.entry(letter).or_default();
                if !keys.insert(key.clone()) {
                    note(&mut report.repeated, number);
                    continue;
                }
                rows.entry(letter).or_default().push(TableEntry {
                    line: number,
                    key,
                    number: digits.to_owned(),
                    text: side.to_owned(),
                });
            }
        }
        let mut letters = BTreeMap::new();
        for (letter, mut entries) in rows {
            // Stable: a key repeated is refused above, so the order is total.
            entries.sort_by(|a, b| a.key.cmp(&b.key));
            // Decimal numbering (1, 11, 111, 112 ... 12) compares as text.
            for pair in entries.windows(2) {
                if let [before, entry] = pair
                    && entry.number < before.number
                {
                    note(&mut report.out_of_order, entry.line);
                }
            }
            report.entries += entries.len();
            letters.insert(letter, entries);
        }
        if letters.is_empty() {
            return Err(TableError::Empty);
        }
        total.lines += report.lines;
        total.entries += report.entries;
        for (all, local) in [
            (&mut total.not_understood, &report.not_understood),
            (&mut total.out_of_order, &report.out_of_order),
            (&mut total.repeated, &report.repeated),
        ] {
            for &line in local {
                note(all, line);
            }
        }
        if name.is_empty() {
            self.report = report;
            self.letters = letters;
        } else {
            self.named.insert(
                name.to_owned(),
                Self {
                    letters,
                    report,
                    ..Self::default()
                },
            );
        }
        Ok(())
    }

    /// The notation of a record entered under `entry`, with `title` the title proper.
    ///
    /// # Errors
    ///
    /// [`NotationError`] when the name has no letter or the table none of its entries.
    pub fn notation(&self, entry: MainEntry<'_>, title: &str) -> Result<Notation, NotationError> {
        self.lookup(entry, title_rest(title), &work_mark(title))
    }

    /// Look up an entry with an already filed title and a caller-selected work mark.
    ///
    /// # Errors
    /// Returns the missing initial or table range.
    pub fn lookup(
        &self,
        entry: MainEntry<'_>,
        filed: &str,
        mark: &str,
    ) -> Result<Notation, NotationError> {
        let (key, mark) = match entry {
            MainEntry::Person(name) => (author_key(name), mark),
            MainEntry::Filing(name) => (name_key(name), mark),
            MainEntry::Corporate(name) => (name_key(first_word(name)), mark),
            MainEntry::Title => (name_key(first_word(filed)), ""),
        };
        let (_, found) = self.match_key(&key)?;
        let letter = found.key.chars().next().ok_or(NotationError::NoLetter)?;
        Ok(Notation {
            notation: format!("{}{}{mark}", letter.to_ascii_uppercase(), found.number),
            entry: found.text.clone(),
            number: found.number.clone(),
        })
    }
}

fn note(list: &mut Vec<usize>, line: usize) {
    if list.len() < MAX_REPORTED {
        list.push(line);
    }
}

/// The text before the number, the number, and the text after it.
#[must_use]
pub fn split_row(line: &str) -> Option<(&str, &str, &str)> {
    let delimiters: &[char] = if line.contains(['\t', ';']) {
        &['\t', ';']
    } else if line.contains(',') && line.split(',').any(|part| is_number(part.trim())) {
        &[',']
    } else {
        &[' ']
    };
    // Track the actual field. Its digits may also occur in the heading.
    let mut start = 0;
    for field in line.split(delimiters) {
        let end = start + field.len();
        let number = field.trim();
        if is_number(number) {
            let left = clean(line.get(..start)?);
            let right = clean(line.get(end..)?);
            return (!left.is_empty() || !right.is_empty()).then_some((left, number, right));
        }
        start = end + 1; // All permitted separators are one byte.
    }
    None
}

/// A side of a row without the separators around it.
fn clean(side: &str) -> &str {
    side.trim().trim_matches([',', ';', '\t', '-']).trim()
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

/// The characters of a text without their accents, and each Latin letter that is not an
/// accented one, such as `ø`, as the letters from A to Z it files as. Other alphabets and
/// signs stay as they are.
pub(crate) fn plain_letters(text: &str) -> impl Iterator<Item = char> + '_ {
    text.nfd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .flat_map(|c| {
            let [first, second] = match c {
                'ø' => ['o', '\0'],
                'ł' => ['l', '\0'],
                'đ' | 'ð' => ['d', '\0'],
                'ħ' => ['h', '\0'],
                'ı' => ['i', '\0'],
                'ß' => ['s', 's'],
                'æ' => ['a', 'e'],
                'œ' => ['o', 'e'],
                'þ' => ['t', 'h'],
                other => [other, '\0'],
            };
            std::iter::once(first).chain((second != '\0').then_some(second))
        })
}

/// Lower case without accents, only letters, digits and single spaces. A text that starts in
/// another alphabet keeps its first letter, so that nobody takes a later one for it.
#[must_use]
pub fn folded(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in plain_letters(text) {
        if c == '\'' || c == '’' {
            continue;
        }
        let foreign_initial = out.is_empty() && !c.is_ascii() && c.is_alphabetic();
        let c = if c.is_ascii_lowercase() || c.is_ascii_digit() || foreign_initial {
            c
        } else {
            ' '
        };
        if !(c == ' ' && (out.is_empty() || out.ends_with(' '))) {
            out.push(c);
        }
    }
    out.trim_end().to_owned()
}

/// Prefixes read as one word with the word after them (`Van der Berg`, `La Fonte`).
const JOINED: [&str; 8] = [
    "van der", "van den", "van de", "de la", "de las", "de los", "von der", "von",
];
const PREFIXES: [&str; 20] = [
    "la", "le", "les", "du", "des", "van", "ten", "ter", "del", "della", "delle", "di", "da", "de",
    "dos", "das", "do", "lo", "el", "al",
];

/// A name as the tables sort it: lower case, no accents, `M'` and `Mc` as `Mac`, a
/// prefix joined to the word after it, only letters and single spaces.
#[must_use]
pub fn name_key(name: &str) -> String {
    let trimmed = name.trim();
    let lower = trimmed.to_lowercase();
    let mac = lower
        .strip_prefix("m'")
        .or_else(|| lower.strip_prefix("m’"))
        .or_else(|| lower.strip_prefix("mc"))
        .map(|rest| format!("mac{rest}"));
    let mut key = folded(mac.as_deref().unwrap_or(trimmed));
    let joined = |key: &str, prefix: &str| {
        key.strip_prefix(prefix)
            .and_then(|rest| rest.strip_prefix(' '))
            .filter(|rest| rest.starts_with(|c: char| c.is_ascii_lowercase()))
            .map(|rest| format!("{}{rest}", prefix.replace(' ', "")))
    };
    if let Some(one) = JOINED.iter().find_map(|prefix| joined(&key, prefix)) {
        key = one;
    } else if let Some(one) = PREFIXES.iter().find_map(|prefix| joined(&key, prefix)) {
        key = one;
    }
    key
}

/// `Surname, Forename` as the key of the surname followed by the forename.
fn author_key(name: &str) -> String {
    match name.split_once(',') {
        None => name_key(name),
        Some((surname, forename)) => {
            let (surname, forename) = (name_key(surname), name_key(forename));
            if forename.is_empty() {
                surname
            } else {
                format!("{surname} {forename}")
            }
        }
    }
}

/// The title without its initial article.
fn title_rest(title: &str) -> &str {
    let title = title.trim();
    if let Some(rest) = title
        .get(..2)
        .filter(|start| start.eq_ignore_ascii_case("l'"))
        .and_then(|_| title.get(2..))
    {
        return rest.trim();
    }
    match title.split_once([' ', '\t']) {
        Some((first, rest)) if ANY_LANGUAGE.contains(&folded(first).as_str()) => rest.trim(),
        _ => title,
    }
}

fn first_word(text: &str) -> &str {
    text.trim()
        .split([' ', '\t', ','])
        .next()
        .unwrap_or_default()
}

/// The initial of the title without its article; a title in `l` gets a capital `L`, so
/// it is not read as the digit 1.
fn work_mark(title: &str) -> String {
    folded(title_rest(title))
        .chars()
        .find(|c| *c != ' ')
        .map(|c| if c == 'l' { 'L' } else { c })
        .map(String::from)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up table in the layouts the books print; the real tables are copyrighted.
    const TABLE: &str = "\u{feff}# made up\r\n111 Aa\n  127     Abbot, J.\n  847     Ass\n  848     Assi\n  849     Ast\nEa 18 Ec\n19\tEd\nLem;588\nLent 589 Leo\nSampaio M.,184\nMac 15\nMad 16\nFontes 32\nLafo 31\nzz\n";

    fn table() -> AuthorTable {
        AuthorTable::parse(TABLE).unwrap().0
    }

    #[test]
    fn an_initial_is_never_lost_to_the_letter_after_it() {
        for (name, key) in [
            ("Škvorecký, Josef", "skvorecky josef"),
            ("Çelik", "celik"),
            ("Dvořák", "dvorak"),
            ("Øverland", "overland"),
            ("Łukasz", "lukasz"),
            ("Æsop", "aesop"),
            ("Þórbergur", "thorbergur"),
            ("Weiß", "weiss"),
            ("“¿Qué?”", "que"),
        ] {
            assert_eq!(name_key(name), key, "{name}");
        }
        // Another alphabet has no letter from A to Z to file by, even with some after it.
        let (table, _) = AuthorTable::parse("Lev 1\nTol 2\n").unwrap();
        for name in ["Толстой", "Толстой Lev", "Ωmega"] {
            assert_eq!(
                table.match_key(&name_key(name)),
                Err(NotationError::NoLetter),
                "{name}"
            );
        }
    }

    #[test]
    fn inspect_the_numeric_field_even_when_its_digits_occur_in_the_heading() {
        let (table, report) =
            AuthorTable::parse("B29 29\n@table other\nÉ29; 29 ;F29\n???\n").unwrap();
        assert_eq!(report.entries, 3);
        assert_eq!(report.not_understood, [4]);
        assert!(table.report().not_understood.is_empty());
        assert_eq!(table.match_key("b29").unwrap().1.text, "B29");
        let other = table.select("other").unwrap();
        assert_eq!(other.report().not_understood, [4]);
        let (offset, entry) = other.match_key("f29").unwrap();
        assert_eq!(offset, 1);
        assert_eq!(entry.line, 3);
        assert_eq!(other.rows(offset).next(), Some(entry));
    }

    #[test]
    fn every_layout_of_a_row_is_read() {
        let (_, report) = AuthorTable::parse(TABLE).unwrap();
        assert_eq!(report.lines, 15);
        assert_eq!(report.entries, 16);
        assert_eq!(report.not_understood, [16]);
        assert!(report.repeated.is_empty());
    }

    #[test]
    fn the_notation_is_the_entry_before_the_name_and_the_title_initial() {
        let notation = table()
            .notation(MainEntry::Person("Assis, Machado de"), "Dom Casmurro")
            .unwrap();
        assert_eq!(notation.notation, "A848d");
        assert_eq!(notation.entry, "Assi");
        // The initial article does not count; a title in `l` gets a capital L.
        let rose = table()
            .notation(MainEntry::Person("Eco, Umberto"), "O nome da rosa")
            .unwrap();
        assert_eq!(rose.notation, "E18n");
        let lusiadas = table()
            .notation(MainEntry::Person("Assis, Ana"), "Os lusíadas")
            .unwrap();
        assert_eq!(lusiadas.notation, "A848L");
        // A name before every entry of its letter takes the first.
        let first = table()
            .notation(MainEntry::Person("A, B"), "Título")
            .unwrap();
        assert_eq!(first.notation, "A111t");
    }

    #[test]
    fn prefixes_mac_institutions_and_titles() {
        assert_eq!(name_key("McDonald"), "macdonald");
        assert_eq!(name_key("M'Intyre"), "macintyre");
        assert_eq!(name_key("La Fontaine"), "lafontaine");
        assert_eq!(name_key("Van der Berg"), "vanderberg");
        assert_eq!(name_key("O'Donnel"), "odonnel");
        assert_eq!(name_key("Ávila,  José"), "avila jose");
        assert_eq!(
            table()
                .notation(MainEntry::Person("McDonald, Ann"), "Avenida")
                .unwrap()
                .notation,
            "M15a"
        );
        assert_eq!(
            table()
                .notation(MainEntry::Person("La Fontaine, Jean de"), "Fábulas")
                .unwrap()
                .notation,
            "L31f"
        );
        assert_eq!(
            table()
                .notation(MainEntry::Corporate("Leopoldina Editora"), "Relatório")
                .unwrap()
                .notation,
            "L589r"
        );
        assert_eq!(
            table()
                .notation(MainEntry::Title, "A estatística")
                .unwrap()
                .notation,
            "E19"
        );
    }

    #[test]
    fn missing_letters_and_bad_tables_are_errors() {
        assert_eq!(
            table().notation(MainEntry::Person("Quintana, Mário"), "Poemas"),
            Err(NotationError::NoEntryForLetter)
        );
        assert_eq!(
            table().notation(MainEntry::Person("1984"), "x"),
            Err(NotationError::NoLetter)
        );
        assert_eq!(AuthorTable::parse("# nothing\n\n"), Err(TableError::Empty));
        let (_, report) = AuthorTable::parse("Ab 12\nAc 11\nAb 13\n").unwrap();
        assert_eq!(report.out_of_order, [2]);
        assert_eq!(report.repeated, [3]);
    }
}

#[cfg(test)]
mod sections {
    use super::{AuthorTable, TableError};

    #[test]
    fn isolates_duplicate_detection_and_preserves_line_numbers() {
        let (tables, report) = AuthorTable::parse("Ab 101\n@table other\nAb 202\nAb 203").unwrap();
        assert_eq!(tables.names().collect::<Vec<_>>(), ["other"]);
        assert_eq!(report.entries, 2);
        assert_eq!(report.repeated, [4]);
        assert_eq!(
            AuthorTable::parse("Ab 100\n@table x\nAb 201\n@table x"),
            Err(TableError::Header(4))
        );
        assert_eq!(
            AuthorTable::parse("Ab 100\n@table x"),
            Err(TableError::Empty)
        );
        assert_eq!(
            AuthorTable::parse("Ab 100\n@table ../x"),
            Err(TableError::Header(2))
        );
    }
}
