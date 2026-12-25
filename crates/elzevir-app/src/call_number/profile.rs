// SPDX-License-Identifier: GPL-3.0-or-later
//! Composition of local shelf marks, separate from bibliographic classification.

use super::biography::Life;
use super::filing::{TitleRule, typed};
use super::reason::{EntryIssue, Reasons, TitleUsed, filed_title};
use super::volume::{ItemParts, says_what_it_numbers};
use super::{
    Adjustment, AuthorTable, BiographyRule, CompiledRule, Corporate, CriticismRule, EventRule,
    EventUsed, LanguageMark, MainEntry, NewRecord, Personal, TranslationIssue, TranslatorMark,
};
use elzevir_domain::call_number::{NotationError, name_key};
use elzevir_domain::shelf_order::ShelfScheme;
use serde::{Deserialize, Serialize};

/// Source of the identifying portion.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    /// The library's installed author table.
    Table,
    /// Enter by title even with an author.
    Title,
    /// First three filing letters.
    Letters,
    /// A Cutter by the table of the Library of Congress, which ships with Elzevir.
    Lc,
    /// No author portion.
    None,
}

/// Numeric display applied after lookup, independent of the table file.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TableDigits {
    /// Keep the number exactly as supplied.
    #[default]
    Original,
    /// Printed PHA number, up to three digits.
    PhaThree,
    /// Local PHA abbreviation, omitting the third digit.
    PhaTwo,
}

impl TableDigits {
    /// Whether this rule was made for tables of `system`. The PHA rules shorten or refuse
    /// numbers, so they fit PHA only; keeping the printed number fits every table.
    #[must_use]
    pub const fn fits(self, system: super::System) -> bool {
        matches!(
            (self, system),
            (Self::Original, _) | (_, super::System::Pha)
        )
    }

    fn display(self, number: &str) -> Result<&str, Issue> {
        match (self, number.len()) {
            (Self::Original, _) | (_, 0..=2) | (Self::PhaThree, 3) => Ok(number),
            (Self::PhaTwo, 3) => number.get(..2).ok_or(Issue::Digits),
            _ => Err(Issue::Digits),
        }
    }
}

/// Significant characters taken from the title.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mark {
    /// Omit the work mark.
    None,
    /// Initial.
    One,
    /// Two letters.
    Two,
    /// Three letters.
    Three,
}

/// Which numbers to display.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Frequency {
    /// Include even the first.
    All,
    /// Skip a numeric first.
    Later,
    /// Omit this component.
    Never,
}

/// An administrator's reusable layout, independent of the interface language.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    /// Primary or a scheme code.
    pub scheme: String,
    /// Display policy for numbers in a local table.
    #[serde(default)]
    pub digits: TableDigits,
    /// Personal and family filing policy.
    #[serde(default)]
    pub personal: Personal,
    /// Organization and meeting filing policy.
    #[serde(default)]
    pub corporate: Corporate,
    /// Which title files.
    #[serde(default, skip_serializing_if = "TitleRule::is_default")]
    pub title: TitleRule,
    /// Whether a translation gets the letters of its language.
    #[serde(default, skip_serializing_if = "LanguageMark::is_default")]
    pub translation: LanguageMark,
    /// The letters of each language, such as `por P; eng I`. They follow the names of the
    /// languages in the library's own language, so no list fits every library.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub language_letters: String,
    /// Whether the translator's initial follows the language.
    #[serde(default, skip_serializing_if = "TranslatorMark::is_default")]
    pub translator: TranslatorMark,
    /// Who a biography stands under.
    #[serde(default, skip_serializing_if = "BiographyRule::is_default")]
    pub biography: BiographyRule,
    /// Who criticism of an author's work stands under.
    #[serde(default, skip_serializing_if = "CriticismRule::is_default")]
    pub criticism: CriticismRule,
    /// Where a collection stands when its main entry only organized it.
    #[serde(default, skip_serializing_if = "CompiledRule::is_default")]
    pub compiled: CompiledRule,
    /// What tells apart the papers of the editions of one event.
    #[serde(default, skip_serializing_if = "EventRule::is_default")]
    pub event: EventRule,
    /// Comparison area for the shelf warning.
    #[serde(default)]
    pub shelf: super::ShelfArea,
    /// Empty for manual use, * for the library, otherwise branch or branch/collection.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub scope: String,
    /// Optional section of the installed author table file.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub table_name: String,
    /// Author notation source.
    pub method: Method,
    /// Title mark length.
    pub mark: Mark,
    /// Edition display.
    pub edition: Frequency,
    /// Copy display.
    pub copy: Frequency,
    /// One token per part, separated by semicolons.
    pub layout: String,
    /// Between present parts only.
    pub separator: String,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            scheme: "primary".into(),
            digits: TableDigits::Original,
            personal: Personal::Recorded,
            corporate: Corporate::First,
            title: TitleRule::Instance,
            translation: LanguageMark::None,
            language_letters: String::new(),
            translator: TranslatorMark::Never,
            biography: BiographyRule::Writer,
            criticism: CriticismRule::Critic,
            compiled: CompiledRule::Organizer,
            event: EventRule::Usual,
            shelf: super::ShelfArea::Branch,
            scope: String::new(),
            table_name: String::new(),
            method: Method::Table,
            mark: Mark::One,
            edition: Frequency::Later,
            copy: Frequency::Later,
            layout: "{class};{notation};{edition}. ed.;ex. {copy}".into(),
            separator: " ".into(),
        }
    }
}

/// Reason a preview cannot be applied.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum Issue {
    /// A setting or template is invalid.
    #[error("invalid layout")]
    Layout,
    /// No number of the requested scheme.
    #[error("missing classification")]
    MissingClass,
    /// Explicit choice required.
    #[error("choose a classification")]
    Choose(Vec<String>),
    /// No installed table.
    #[error("author table unavailable")]
    Table,
    /// The selected row does not fit the PHA policy.
    #[error("expected at most three PHA digits")]
    Digits,
    /// The heading or the title gives no safe entry.
    #[error("check the main entry: {0}")]
    Entry(#[from] EntryIssue),
    /// The language letters of a translation need a decision.
    #[error("check the language of the translation: {0}")]
    Translation(#[from] TranslationIssue),
    /// One volume for each row was asked for, and the first one is not a number.
    #[error("the first volume is not a number to count from")]
    Volume,
    /// No safe result.
    #[error("empty or invalid call number")]
    Value,
    /// The class already has the Cutters of a whole call number.
    #[error("{0:?} already has two Cutters")]
    WholeNumber(String),
    /// The selected managed section failed verification; never use the file instead.
    #[error("the author table section failed verification")]
    Unverified,
}

struct Part<'a> {
    before: &'a str,
    key: &'a str,
    after: &'a str,
}

/// Data shared by the Items of one Instance for a batch preview.
pub struct Prepared<'a> {
    profile: &'a Profile,
    parts: Vec<Part<'a>>,
    pub(super) class: String,
    pub(super) notation: String,
    /// The number the notation shows, empty when no table supplied it.
    pub(super) shown: String,
    /// The number the table prints, which the profile may abbreviate.
    pub(super) printed: String,
    /// The matched row, if a table supplied it.
    pub entry: String,
    /// Filing text used for this preview.
    pub filing: String,
    /// Why that text was used; absent when the layout has no author portion.
    pub reasons: Option<Reasons>,
    edition: String,
    /// Whether the edition of the record has a number, which the profile may leave out.
    numbered: bool,
    year: String,
    /// Whether the Cutter takes the point that divides it from a Library of Congress class.
    point: bool,
}

/// The author portion of one preview, empty when the layout has none.
#[derive(Default)]
pub(super) struct Filed {
    pub notation: String,
    pub shown: String,
    pub printed: String,
    pub entry: String,
    pub filing: String,
    pub reasons: Option<Reasons>,
}

fn clean(value: &str, max: usize) -> bool {
    value.chars().count() <= max && !value.chars().any(char::is_control)
}

impl Profile {
    /// Whether rendering this layout can consult this exact author table section.
    #[must_use]
    pub fn uses_section(&self, section: &str) -> bool {
        self.table_name == section
            && matches!(self.method, Method::Table | Method::Title)
            && self.layout.contains("{notation}")
    }

    /// Whether this layout reads `section` with a number rule made for another system
    /// than the declared one. Advice only: generation and the profile stay as they are.
    #[must_use]
    pub fn misfits(&self, section: &str, system: Option<super::System>) -> bool {
        self.uses_section(section) && system.is_some_and(|system| !self.digits.fits(system))
    }

    fn parts(&self) -> Result<Vec<Part<'_>>, Issue> {
        if !clean(&self.layout, 256)
            || !clean(&self.separator, 8)
            || self.scheme.trim().is_empty()
            || !clean(&self.scheme, 40)
        {
            return Err(Issue::Layout);
        }
        let mut used = std::collections::BTreeSet::new();
        let mut parts = Vec::new();
        for piece in self.layout.split(';') {
            let (before, tail) = piece.trim().split_once('{').ok_or(Issue::Layout)?;
            let (key, after) = tail.split_once('}').ok_or(Issue::Layout)?;
            if before.contains('}')
                || after.contains(['{', '}'])
                || !used.insert(key)
                || !matches!(
                    key,
                    "class"
                        | "notation"
                        | "edition"
                        | "year"
                        | "volume"
                        | "chronology"
                        | "copy"
                        | "inventory"
                )
            {
                return Err(Issue::Layout);
            }
            parts.push(Part { before, key, after });
        }
        if !(used.contains("class")
            || used.contains("inventory")
            || (used.contains("notation") && self.method != Method::None))
        {
            return Err(Issue::Layout);
        }
        Ok(parts)
    }

    /// Check settings independently of any specific record.
    #[must_use]
    pub fn valid(&self) -> bool {
        self.parts().is_ok()
            && super::Scope::parse(&self.scope).is_some()
            && self.valid_languages()
            && self.table_name.len() <= 48
            && self
                .table_name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    }

    /// Two fictional rows illustrating suppression and part order without a lookup.
    ///
    /// # Errors
    /// Returns the same layout errors as a real preview.
    pub fn examples(&self) -> Result<[String; 2], Issue> {
        let mark = match self.mark {
            Mark::None => "",
            Mark::One => "p",
            Mark::Two => "pa",
            Mark::Three => "par",
        };
        let notation = match self.method {
            Method::None => String::new(),
            Method::Letters => format!("SAM{mark}"),
            Method::Lc => format!("S26{mark}"),
            Method::Title => "P42".into(),
            Method::Table => format!("S{}{mark}", self.digits.display("123")?),
        };
        let mut base = Prepared {
            profile: self,
            parts: self.parts()?,
            class: match self.scheme.as_str() {
                "lcc" => "QA76.73",
                "udc" => "004.4",
                _ => "005.1",
            }
            .into(),
            notation,
            shown: String::new(),
            printed: String::new(),
            entry: String::new(),
            filing: String::new(),
            reasons: None,
            edition: String::new(),
            numbered: true,
            year: "2026".into(),
            point: self.method == Method::Lc && self.scheme == "lcc",
        };
        if display(self.edition, "1") {
            base.edition = "1".into();
        }
        let first = base.compose("1", "0001", "")?;
        base.edition = if display(self.edition, "2") {
            "2".into()
        } else {
            String::new()
        };
        let second = ItemParts {
            copy: "2",
            inventory: "0002",
            volume: "3",
            chronology: "2026",
        };
        Ok([first, base.compose_item(&second)?])
    }

    /// Resolve the bibliographic parts once, never changing the Work.
    ///
    /// # Errors
    /// Returns the missing source, ambiguity or invalid layout.
    pub fn prepare(
        &self,
        record: &NewRecord,
        table: Option<&AuthorTable>,
        choice: &str,
    ) -> Result<Prepared<'_>, Issue> {
        self.adjusted(record, table, choice, &Adjustment::default())
    }

    /// Apply a temporary choice without mutating the profile or the record.
    ///
    /// # Errors
    /// As for a regular preview, including stale or ambiguous contributor choices.
    pub fn adjusted(
        &self,
        record: &NewRecord,
        table: Option<&AuthorTable>,
        choice: &str,
        adjustment: &Adjustment,
    ) -> Result<Prepared<'_>, Issue> {
        let section = table.and_then(|t| t.select(&self.table_name));
        self.build(record, section, choice, adjustment)
    }

    /// As [`Self::adjusted`], reading the section from one resolved view.
    ///
    /// # Errors
    /// As [`Self::adjusted`], and [`Issue::Unverified`] for a corrupt managed section
    /// this profile consults.
    pub fn resolved(
        &self,
        record: &NewRecord,
        tables: &super::Tables,
        choice: &str,
        adjustment: &Adjustment,
    ) -> Result<Prepared<'_>, Issue> {
        let section = if self.uses_section(&self.table_name) {
            tables
                .section(&self.table_name)
                .map_err(|_| Issue::Unverified)?
        } else {
            None
        };
        self.build(record, section, choice, adjustment)
    }

    /// The rule that orders the shelf of this profile for `record`.
    #[must_use]
    pub fn shelf_scheme(&self, record: &NewRecord) -> ShelfScheme {
        crate::classification_rows::scheme_code(record, self.scheme.trim())
            .map_or(ShelfScheme::Other, ShelfScheme::from_code)
    }

    fn build(
        &self,
        record: &NewRecord,
        section: Option<&AuthorTable>,
        choice: &str,
        adjustment: &Adjustment,
    ) -> Result<Prepared<'_>, Issue> {
        let parts = self.parts()?;
        let class = if parts.iter().any(|p| p.key == "class") {
            let numbers = crate::classification_rows::numbers(record, &self.scheme);
            if numbers.is_empty() {
                return Err(Issue::MissingClass);
            }
            if numbers.len() == 1 {
                numbers.into_iter().next().ok_or(Issue::MissingClass)?
            } else if numbers.contains(choice) {
                choice.to_owned()
            } else {
                return Err(Issue::Choose(numbers.into_iter().collect()));
            }
        } else {
            String::new()
        };
        let point = self.point(record, &class)?;
        let filed = if parts.iter().any(|p| p.key == "notation") && self.method != Method::None {
            let book = self.recorded_book(record, &class, adjustment);
            let mut filed = self.notation(record, section, adjustment, book)?;
            let (letters, used) = self.language_mark(record, adjustment)?;
            let (initial, by) = self.translator_mark(record, adjustment, used.as_ref());
            filed.notation.push_str(&letters);
            filed.notation.push_str(&initial);
            if let Some(reasons) = &mut filed.reasons {
                reasons.language = used;
                reasons.translator = by;
            }
            filed
        } else {
            Filed::default()
        };
        let statement = record
            .instance
            .edition
            .as_deref()
            .unwrap_or_default()
            .trim();
        let digits: String = statement.chars().take_while(char::is_ascii_digit).collect();
        let numbered = digits.len() <= 3 && digits.parse::<u16>().is_ok_and(|n| n > 0);
        let edition = if numbered && display(self.edition, &digits) {
            digits
        } else {
            String::new()
        };
        let event = filed.reasons.as_ref().and_then(|why| why.event.as_ref());
        let event = event.and_then(|used| match used {
            EventUsed::Year(year) => Some(year.clone()),
            EventUsed::NoYear => None,
        });
        let published = record
            .instance
            .date
            .as_deref()
            .map(str::trim)
            .filter(|y| y.len() == 4 && y.bytes().all(|c| c.is_ascii_digit()))
            .unwrap_or_default();
        let dated = event.is_some();
        let mut prepared = Prepared {
            profile: self,
            parts,
            class,
            notation: filed.notation,
            shown: filed.shown,
            printed: filed.printed,
            entry: filed.entry,
            filing: filed.filing,
            reasons: filed.reasons,
            edition,
            numbered,
            year: event.unwrap_or_else(|| published.to_owned()),
            point,
        };
        if dated {
            prepared.show_year();
        }
        Ok(prepared)
    }

    /// The mark when nobody asks for another in the preview: none for an autobiography, nor
    /// for an event its year tells apart.
    pub(super) fn usual_mark(&self, life: &Life<'_>, event: Option<&EventUsed>) -> Mark {
        if life.unmarked() || matches!(event, Some(EventUsed::Year(_))) {
            Mark::None
        } else {
            self.mark
        }
    }

    /// The first `count` letters of the title, or of a biography's writer.
    fn mark_letters(&self, text: &str, count: usize) -> Result<String, EntryIssue> {
        let key = name_key(text);
        let mark: String = key
            .chars()
            .filter(char::is_ascii_alphabetic)
            .take(count)
            .map(|c| {
                if c == 'l' && self.method == Method::Table {
                    'L'
                } else {
                    c
                }
            })
            .collect();
        if count > 0 && (mark.is_empty() || !key.starts_with(|c: char| c.is_ascii_lowercase())) {
            return Err(EntryIssue::NoMark(text.to_owned()));
        }
        Ok(mark)
    }

    fn notation(
        &self,
        record: &NewRecord,
        section: Option<&AuthorTable>,
        adjustment: &Adjustment,
        book: Option<&str>,
    ) -> Result<Filed, Issue> {
        let (title, article, used) = if let Some(text) = &adjustment.typed_title {
            // Typed as it files, so its first word is never taken for an article.
            let title = typed(text).ok_or(EntryIssue::TypedTitle)?;
            (title, None, Some(TitleUsed::Typed(title.to_owned())))
        } else {
            let (title, language, used) = adjustment.title.unwrap_or(self.title).choose(record)?;
            let (title, article) = filed_title(title, language);
            (title, article, used)
        };
        let life = self.life(record, adjustment);
        let (entry, source, form) = self.filing(record, adjustment, &life)?;
        let name = match entry {
            MainEntry::Title => title,
            MainEntry::Person(n) | MainEntry::Corporate(n) | MainEntry::Filing(n) => n,
        };
        // The mark of a biography is its writer's, and the title's when nobody is.
        let marked = life.marked();
        let event = self.event_used(record, adjustment, source);
        let usual = self.usual_mark(&life, event.as_ref());
        let mark = adjustment.mark.unwrap_or(usual);
        let count = match (entry, mark) {
            (MainEntry::Title, _) | (_, Mark::None) => 0,
            (_, Mark::One) => 1,
            (_, Mark::Two) => 2,
            (_, Mark::Three) => 3,
        };
        let letters = self.mark_letters(marked.unwrap_or(title), count)?;
        let mark = if matches!(life, Life::Critic(..)) {
            format!("Z{letters}")
        } else {
            letters
        };
        // The title's first word matters only when the title supplied a letter.
        let titled = (count > 0 && marked.is_none()) || matches!(entry, MainEntry::Title);
        let writer = marked.filter(|_| count > 0).map(str::to_owned);
        let (biography, criticism) = life.said(writer);
        let reasons = Some(Reasons {
            source,
            form,
            article: article.filter(|_| titled),
            title: used.filter(|_| titled),
            language: None,
            translator: None,
            biography,
            criticism,
            event,
            cutter: None,
            recorded: None,
        });
        if self.method == Method::Lc {
            return super::lc::notation(entry, name, &mark, reasons, book);
        }
        if self.method == Method::Letters {
            let letters: String = name_key(name)
                .chars()
                .take_while(char::is_ascii_alphabetic)
                .take(3)
                .collect();
            if letters.is_empty() {
                return Err(EntryIssue::NoLetter(name.to_owned()).into());
            }
            return Ok(Filed {
                notation: format!("{}{mark}", letters.to_ascii_uppercase()),
                filing: name.to_owned(),
                reasons,
                ..Filed::default()
            });
        }
        let n = section
            .ok_or(Issue::Table)?
            .lookup(entry, title, &mark)
            .map_err(|error| match error {
                NotationError::NoLetter => EntryIssue::NoLetter(name.to_owned()),
                NotationError::NoEntryForLetter => EntryIssue::NoRow(name.to_owned()),
            })?;
        let filing = match entry {
            MainEntry::Title | MainEntry::Corporate(_) => name
                .trim()
                .split([' ', '\t', ','])
                .next()
                .unwrap_or_default(),
            _ => name,
        };
        let digits = self.digits.display(&n.number)?.to_owned();
        let notation = if digits == n.number {
            n.notation
        } else {
            n.notation.replacen(&n.number, &digits, 1)
        };
        Ok(Filed {
            notation,
            shown: digits,
            printed: n.number,
            entry: n.entry,
            filing: filing.to_owned(),
            reasons,
        })
    }
}

fn display(rule: Frequency, value: &str) -> bool {
    match rule {
        Frequency::All => true,
        Frequency::Later => value.parse::<u64>() != Ok(1),
        Frequency::Never => false,
    }
}

/// Why a part of the layout does not show in the number of one Item.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LeftOut {
    /// The record or the Item does not have it.
    NoData,
    /// A rule of the profile leaves it out.
    Rule,
}

impl Prepared<'_> {
    /// The parts of the layout that the number of `item` does not show, by their names in
    /// the layout, and why (call-number.md, section 38).
    #[must_use]
    pub fn left_out(&self, item: &ItemParts<'_>) -> Vec<(&str, LeftOut)> {
        let missing = |value: &str| value.trim().is_empty().then_some(LeftOut::NoData);
        self.parts
            .iter()
            .filter_map(|part| {
                let why = match part.key {
                    "notation" if self.profile.method == Method::None => Some(LeftOut::Rule),
                    "notation" => missing(&self.notation),
                    "edition" if !self.numbered => Some(LeftOut::NoData),
                    "edition" => self.edition.is_empty().then_some(LeftOut::Rule),
                    "year" => missing(&self.year),
                    "volume" => missing(item.volume),
                    "chronology" => missing(item.chronology),
                    "inventory" => missing(item.inventory),
                    "copy" => missing(item.copy).or_else(|| {
                        (!display(self.profile.copy, item.copy)).then_some(LeftOut::Rule)
                    }),
                    _ => None,
                };
                why.map(|why| (part.key, why))
            })
            .collect()
    }

    /// Whether the layout has a place for the chronology.
    #[must_use]
    pub fn shows_chronology(&self) -> bool {
        self.parts.iter().any(|part| part.key == "chronology")
    }

    /// Whether the layout has a place for the volume.
    #[must_use]
    pub fn shows_volume(&self) -> bool {
        self.parts.iter().any(|part| part.key == "volume")
    }

    /// Adds the year after what identifies the book, or `false` when there is no year to
    /// add or the layout already shows it.
    pub(super) fn show_year(&mut self) -> bool {
        if self.year.is_empty() || self.parts.iter().any(|part| part.key == "year") {
            return false;
        }
        let last = |keys: &[&str]| self.parts.iter().rposition(|part| keys.contains(&part.key));
        let at = last(&["class", "notation", "edition"]).map_or(0, |at| at + 1);
        self.parts.insert(
            at,
            Part {
                before: "",
                key: "year",
                after: "",
            },
        );
        true
    }

    /// [`Self::compose_item`] for an Item without a chronology.
    ///
    /// # Errors
    /// As [`Self::compose_item`].
    pub fn compose(&self, copy: &str, inventory: &str, volume: &str) -> Result<String, Issue> {
        self.compose_item(&ItemParts {
            copy,
            inventory,
            volume,
            chronology: "",
        })
    }

    /// Render one draft row, preserving significant punctuation and zeroes.
    ///
    /// # Errors
    /// Refuses empty, oversized or multi-line results.
    pub fn compose_item(&self, item: &ItemParts<'_>) -> Result<String, Issue> {
        let mut pieces = Vec::new();
        for p in &self.parts {
            let value = match p.key {
                "class" => &self.class,
                "notation" => &self.notation,
                "year" => &self.year,
                "edition" => &self.edition,
                "inventory" => item.inventory,
                "copy" if display(self.profile.copy, item.copy) => item.copy,
                "volume" => item.volume,
                "chronology" => item.chronology,
                _ => "",
            }
            .trim();
            if !value.is_empty() {
                // `v. 2` typed or recorded whole does not become `v. v. 2`.
                if p.key == "volume" && says_what_it_numbers(value) {
                    pieces.push(value.to_owned());
                } else {
                    let point = if self.point && p.key == "notation" {
                        "."
                    } else {
                        ""
                    };
                    pieces.push(format!("{}{point}{value}{}", p.before, p.after));
                }
            }
        }
        let value = pieces.join(&self.profile.separator);
        if value.is_empty() || !clean(&value, 255) {
            Err(Issue::Value)
        } else {
            Ok(value)
        }
    }
}
