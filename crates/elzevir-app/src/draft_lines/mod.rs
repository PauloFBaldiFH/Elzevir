// SPDX-License-Identifier: GPL-3.0-or-later
//! Records of the same edition from several servers as one line, the most complete one
//! first (docs/specs/catalog/copy-cataloging.md, items 23 to 24a).

use std::collections::BTreeSet;

use elzevir_domain::catalog::IdentifierKind;
use elzevir_marc::{Field, Record, Tag};

use crate::catalog::NewRecord;
use crate::drafts::{Draft, DraftSummary, FoundRecord, draft_description};
use crate::duplicates::same_title;
use crate::matching::{MatchKey, identifier_key};
use crate::search::normalized_identifier;
use crate::source_servers::ServerId;

/// Contributors that count towards completeness; more of them say no more.
const MOST_CONTRIBUTORS: u32 = 3;
/// Subjects that count towards completeness.
const MOST_SUBJECTS: u32 = 5;

/// The code of the Library of Congress as the agency of a control number.
const CONGRESS: &str = "DLC";

/// What a record says of the edition, to tell it from another one's.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Edition {
    keys: BTreeSet<EditionKey>,
    title: String,
    years: BTreeSet<String>,
}

/// A number that two records of one edition share.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum EditionKey {
    /// An ISBN, whatever its form, or an ISSN.
    Standard(MatchKey),
    /// The control number of an agency.
    Control { agency: String, number: String },
}

impl EditionKey {
    fn of(agency: &str, number: &str) -> Self {
        let number = if agency == CONGRESS {
            normalized_identifier(IdentifierKind::Lccn, number)
        } else {
            number.to_owned()
        };
        Self::Control {
            agency: agency.to_owned(),
            number,
        }
    }
}

impl Edition {
    fn of(record: &FoundRecord, mapped: &NewRecord) -> Self {
        let identifiers = &mapped.instance.identifiers;
        let standard = identifiers.iter().filter_map(|identifier| {
            identifier_key(identifier.kind, &identifier.value).map(EditionKey::Standard)
        });
        // Other libraries repeat the control number of the Library of Congress in `010`.
        let congress = identifiers
            .iter()
            .filter(|identifier| identifier.kind == IdentifierKind::Lccn)
            .map(|identifier| EditionKey::of(CONGRESS, &identifier.value));
        // Without its agency a control number says nothing outside its own library.
        let own = match record {
            FoundRecord::Marc(record) => {
                control_field(record, *b"003").zip(control_field(record, *b"001"))
            }
            FoundRecord::Bibframe(found) => found.control.clone(),
        }
        .map(|(agency, number)| EditionKey::of(&agency, &number));
        Self {
            keys: standard.chain(congress).chain(own).collect(),
            title: mapped.instance.title.clone(),
            years: mapped
                .instance
                .date
                .as_deref()
                .map(years)
                .unwrap_or_default(),
        }
    }

    /// Whether the two share a number.
    fn shares_a_number(&self, other: &Self) -> bool {
        !self.keys.is_disjoint(&other.keys)
    }

    /// Whether title or year tell the two apart. What a record does not say does not.
    fn contradicts(&self, other: &Self) -> bool {
        let years = [&self.years, &other.years];
        !same_title(&self.title, &other.title)
            || (years.iter().all(|years| !years.is_empty()) && self.years.is_disjoint(&other.years))
    }
}

/// The text of the first control field `tag`, unless it is blank.
fn control_field(record: &Record, tag: [u8; 3]) -> Option<String> {
    let tag = Tag::new(tag);
    let field = record.fields.iter().find(|field| field.tag() == tag)?;
    let Field::Control { value, .. } = field else {
        return None;
    };
    let text = String::from_utf8_lossy(value).trim().to_owned();
    (!text.is_empty()).then_some(text)
}

/// The years written in a date of publication, such as "c2001" or "[2001?]".
fn years(date: &str) -> BTreeSet<String> {
    date.split(|c: char| !c.is_ascii_digit())
        .filter(|digits| digits.len() == 4)
        .map(str::to_owned)
        .collect()
}

/// A part of a description that a record either has or does not (item 24), in the order
/// they are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Part {
    /// An edition statement.
    Edition,
    /// The language.
    Language,
    /// A physical description.
    Extent,
    /// A classification number.
    Classification,
    /// The rules it was described by.
    Rules,
}

/// How much a record says, by what it says (item 24).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Completeness {
    /// How many contributors it names.
    pub contributors: u32,
    /// How many subjects it has.
    pub subjects: u32,
    /// The other parts it has.
    pub parts: BTreeSet<Part>,
}

impl Completeness {
    /// The most points a record can have.
    pub const MOST: u32 = MOST_CONTRIBUTORS + MOST_SUBJECTS + 5;

    fn of(record: &FoundRecord, mapped: &NewRecord) -> Self {
        let count = |many: usize| u32::try_from(many).unwrap_or(u32::MAX);
        let filled =
            |text: &Option<String>| text.as_deref().is_some_and(|text| !text.trim().is_empty());
        let parts = [
            (Part::Edition, filled(&mapped.instance.edition)),
            (Part::Language, !mapped.languages.is_empty()),
            (Part::Extent, filled(&mapped.instance.extent)),
            (Part::Classification, filled(&mapped.classification)),
            (
                Part::Rules,
                match record {
                    FoundRecord::Marc(record) => says_its_rules(record),
                    FoundRecord::Bibframe(found) => found.says_its_rules,
                },
            ),
        ];
        Self {
            contributors: count(mapped.contributions.len()),
            subjects: count(mapped.subjects.len()),
            parts: parts
                .into_iter()
                .filter_map(|(part, has)| has.then_some(part))
                .collect(),
        }
    }

    /// A point for each contributor and subject, up to a limit, and for each other part.
    #[must_use]
    pub fn points(&self) -> u32 {
        let parts = u32::try_from(self.parts.len()).unwrap_or(u32::MAX);
        self.contributors.min(MOST_CONTRIBUTORS) + self.subjects.min(MOST_SUBJECTS) + parts
    }
}

/// Whether the record names its rules: `040 $e`, or ISBD, AACR2 and the like in Leader/18.
fn says_its_rules(record: &Record) -> bool {
    let source = Tag::new(*b"040");
    let named = record
        .fields
        .iter()
        .filter(|field| field.tag() == source)
        .filter_map(|field| match field {
            Field::Data { subfields, .. } => Some(subfields),
            Field::Control { .. } => None,
        })
        .flatten()
        .any(|subfield| subfield.code == b'e' && !subfield.value.trim_ascii().is_empty());
    named || matches!(record.leader.get(18), Some(b'a' | b'c' | b'i' | b'n'))
}

/// One record of a line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineRecord {
    /// The server it came from.
    pub server: ServerId,
    /// Its name.
    pub server_name: String,
    /// The page of its answer.
    pub page: u32,
    /// What approves it.
    pub key: String,
    /// What the list shows of it.
    pub summary: DraftSummary,
    /// How much it says.
    pub completeness: Completeness,
    edition: Edition,
}

impl LineRecord {
    /// The record `draft` of the `page` of a server, given with its name, approved by
    /// `key`; `None` when it cannot be mapped.
    #[must_use]
    pub fn of(server: (ServerId, &str), page: u32, key: String, draft: &Draft) -> Option<Self> {
        let mapped = draft_description(&draft.record).ok()?;
        Some(Self {
            server: server.0,
            server_name: server.1.to_owned(),
            page,
            key,
            summary: draft.summary.clone(),
            completeness: Completeness::of(&draft.record, &mapped),
            edition: Edition::of(&draft.record, &mapped),
        })
    }
}

/// The records of one edition, the most complete one first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftLine {
    /// Its number, which does not change while the search is kept.
    pub number: usize,
    records: Vec<LineRecord>,
}

impl DraftLine {
    /// The record that represents the line.
    #[must_use]
    pub fn best(&self) -> Option<&LineRecord> {
        self.records.first()
    }

    /// The others.
    #[must_use]
    pub fn others(&self) -> &[LineRecord] {
        self.records.get(1..).unwrap_or_default()
    }

    /// How many servers have the edition.
    #[must_use]
    pub fn servers(&self) -> usize {
        let servers: BTreeSet<i64> = self.records.iter().map(|record| record.server.0).collect();
        servers.len()
    }

    fn takes(&self, record: &LineRecord) -> bool {
        let editions = || self.records.iter().map(|other| &other.edition);
        editions().any(|other| other.shares_a_number(&record.edition))
            && !editions().any(|other| other.contradicts(&record.edition))
    }

    /// Puts `record` after the ones that say as much or more.
    fn add(&mut self, record: LineRecord) {
        let points = record.completeness.points();
        let at = self
            .records
            .partition_point(|other| other.completeness.points() >= points);
        self.records.insert(at, record);
    }
}

/// What the answers of a search became, as they come.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DraftLines {
    lines: Vec<DraftLine>,
    /// How many lines there have ever been.
    numbered: usize,
}

/// What an answer changed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LinesChanged {
    /// The lines that are new or have other records now, by their numbers.
    pub lines: Vec<DraftLine>,
    /// The numbers of the lines that went away.
    pub gone: Vec<usize>,
}

impl DraftLines {
    /// Joins `records` to the lines. A record goes to the first line with one that shares a
    /// number with it and none that contradicts it in title or year, and otherwise makes a
    /// line of its own. With `instead_of`, they take the place of what that page of that
    /// server had brought.
    pub fn join(
        &mut self,
        records: Vec<LineRecord>,
        instead_of: Option<(ServerId, u32)>,
    ) -> LinesChanged {
        let mut changed = BTreeSet::new();
        for line in &mut self.lines {
            let before = line.records.len();
            line.records
                .retain(|record| Some((record.server, record.page)) != instead_of);
            if line.records.len() != before {
                changed.insert(line.number);
            }
        }
        for record in records {
            // An empty line takes nothing: it no longer says which edition it was.
            let place = self.lines.iter_mut().find(|line| line.takes(&record));
            let number = if let Some(line) = place {
                line.add(record);
                line.number
            } else {
                self.numbered += 1;
                self.lines.push(DraftLine {
                    number: self.numbered,
                    records: vec![record],
                });
                self.numbered
            };
            changed.insert(number);
        }
        let (kept, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut self.lines)
            .into_iter()
            .partition(|line| !line.records.is_empty());
        self.lines = kept;
        LinesChanged {
            lines: self
                .lines
                .iter()
                .filter(|line| changed.contains(&line.number))
                .cloned()
                .collect(),
            gone: gone.into_iter().map(|line| line.number).collect(),
        }
    }
}

#[cfg(test)]
mod tests;
