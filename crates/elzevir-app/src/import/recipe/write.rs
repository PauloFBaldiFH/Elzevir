// SPDX-License-Identifier: GPL-3.0-or-later
//! What writing a recipe would do to each row, decided from what the
//! catalog showed (spec `import-recipe.md`, Writing a recipe, points 4 and
//! 5; ADR 0016). The store gathers what it saw for each row; the decision
//! itself is here, with no I/O, so preview and writer decide alike.
use std::collections::{BTreeSet, HashMap};

use elzevir_domain::catalog::{IdentifierKind, MatchRule};
use elzevir_domain::statement::{Description, Resource, Statement, Value};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use super::item_write::{ItemChoice, ItemReview};
use super::project::{LeftOutTitleLink, ProjectedRow, SYSTEM};
use super::rehearse::RefusedLink;
use super::untitled::UntitledRow;
use crate::catalog::NewRecord;
use crate::import::catalog_field::CatalogField;
use crate::import::identifiers::Scheme;
use crate::import::joint_catalog;
use crate::matching::{MatchKey, identifier_key};

/// What happens to a row whose identifier matches a stored Instance.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum OnMatch {
    /// Keep the stored record and bind the row identity to it.
    Keep,
    /// Create a new record anyway and bind the identity to the new one.
    Create,
}

/// The matching an operator picks; `Default` leaves it to the recipe.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[serde(rename_all = "snake_case")]
pub enum Matching {
    /// ISBN when the recipe maps it, then ISSN, then none.
    #[default]
    Default,
    /// Match by ISBN.
    Isbn,
    /// Match by ISSN.
    Issn,
    /// No matching: every row without a known identity is new.
    None,
}

/// How rows without a known identity meet the catalog.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Choice {
    /// `isbn`, `issn`, or `None` for no matching.
    pub rule: Option<MatchRule>,
    /// What a match leads to.
    pub on_match: OnMatch,
}

impl Choice {
    /// ISBN when the recipe maps it, then ISSN, then no matching; a match
    /// keeps the stored record.
    #[must_use]
    pub fn default_for<'a>(targets: impl IntoIterator<Item = &'a str>) -> Self {
        let mapped: BTreeSet<&str> = targets.into_iter().collect();
        let rule = [
            (Scheme::Isbn, MatchRule::Isbn),
            (Scheme::Issn, MatchRule::Issn),
        ]
        .into_iter()
        .find(|(scheme, _)| mapped.contains(scheme.target()))
        .map(|(_, rule)| rule);
        Self {
            rule,
            on_match: OnMatch::Keep,
        }
    }

    /// The choice an operator made for a recipe writing `targets`.
    #[must_use]
    pub fn picked<'a>(
        matching: Matching,
        on_match: OnMatch,
        targets: impl IntoIterator<Item = &'a str>,
    ) -> Self {
        let rule = match matching {
            Matching::Default => Self::default_for(targets).rule,
            Matching::Isbn => Some(MatchRule::Isbn),
            Matching::Issn => Some(MatchRule::Issn),
            Matching::None => None,
        };
        Self { rule, on_match }
    }

    /// Whether the rule is one a recipe can match by.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        matches!(self.rule, None | Some(MatchRule::Isbn | MatchRule::Issn))
    }

    /// The match keys of a projected record under this choice's rule.
    #[must_use]
    pub fn keys(&self, record: &NewRecord) -> Vec<MatchKey> {
        let Some(rule) = self.rule else {
            return Vec::new();
        };
        let mut keys: Vec<MatchKey> = record
            .instance
            .identifiers
            .iter()
            .filter_map(|identifier| identifier_key(identifier.kind, &identifier.value))
            .filter(|key| key.rule == rule)
            .collect();
        keys.sort();
        keys.dedup();
        keys
    }
}

/// What the catalog showed for one row, read by the store.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum Seen {
    /// The row identity is already bound to this stored record.
    Bound {
        /// The stored Instance.
        instance: i64,
        /// The stored Work and Instance, read back as a record.
        stored: Box<NewRecord>,
        /// SHA-256 of the row as it was read when the identity was bound;
        /// none for a record bound before step 4m.
        source_row: Option<String>,
    },
    /// The identity is unknown; Instances sharing a match key, in order.
    Unbound {
        /// Stored Instances with one of the row's keys. Under
        /// [`OnMatch::Create`], those this import created are left out:
        /// they are rows of the same source, and each row gets its record.
        candidates: Vec<i64>,
    },
}

/// The rows of a page that create a record, by the keys later rows are
/// matched by. With it, a row that repeats an identifier of the source has
/// the same outcome wherever a page ends (ADR 0048, item 4).
#[derive(Debug, Clone, Default)]
pub struct Earlier {
    /// By digest, since the review of a whole source holds every key of it.
    /// All are of the one rule of a [`Choice`].
    created: HashMap<Short, u64>,
}

/// The first half of a SHA-256, enough to tell the values of a source apart
/// in a fraction of their size.
pub(super) type Short = [u8; 16];

/// The [`Short`] digest of a value.
pub(super) fn short(value: &str) -> Short {
    let mut short = Short::default();
    for (to, from) in short.iter_mut().zip(Sha256::digest(value.as_bytes())) {
        *to = from;
    }
    short
}

impl Earlier {
    /// Notes one decided row. Only a record this page creates is not in the
    /// catalog yet; under [`OnMatch::Create`] no row is tied to another.
    pub fn add(&mut self, row: &ProjectedRow, outcome: &Outcome, choice: Choice) {
        if matches!(outcome, Outcome::New) && choice.on_match == OnMatch::Keep {
            for key in choice.keys(&row.record) {
                self.created.entry(short(&key.key)).or_insert(row.row);
            }
        }
    }

    /// The earlier rows that share a key with `row`, in order.
    fn sharing(&self, row: &ProjectedRow, choice: Choice) -> BTreeSet<u64> {
        choice
            .keys(&row.record)
            .iter()
            .filter_map(|key| self.created.get(&short(&key.key)).copied())
            .collect()
    }
}

/// Why a row cannot be written.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    /// Its identifier matches more than one record, stored or created by an
    /// earlier row of the page.
    Ambiguous,
    /// The item member has more copies of it than one page writes.
    TooManyCopies,
    /// One of its link rows is refused; [`Listed::link`] names it.
    Link,
}

/// Why an already imported row now differs (spec `import-recipe.md`,
/// Keeping preserved cells and lineage, point 4). Nothing is overwritten in
/// either case.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    /// The source row reads as it did when imported: the record was edited.
    EditedInElzevir,
    /// The source row reads differently from when it was imported.
    ChangedInSource,
}

/// What writing would do to one row.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum Outcome {
    /// A new Work and Instance.
    New,
    /// Already imported with the same values; nothing is written.
    Imported {
        /// The stored Instance.
        instance: i64,
    },
    /// Already imported, but these mapped properties now differ; nothing
    /// is written.
    Differs {
        /// The stored Instance.
        instance: i64,
        /// Mapped targets whose values differ, in mapping order.
        properties: Vec<String>,
        /// Which side changed, when the identity has a stored source row.
        #[serde(skip_serializing_if = "Option::is_none")]
        change: Option<Change>,
    },
    /// An identifier match; [`OnMatch`] says what is written.
    Matched {
        /// The stored Instance.
        instance: i64,
    },
    /// An identifier match with an earlier row of the page, which creates a
    /// record; the row identity is bound to that record.
    Repeats {
        /// Logical row that creates the record.
        row: u64,
    },
    /// The row cannot be written.
    Refused {
        /// Why.
        reason: Refusal,
        /// For [`Refusal::Link`], the refused link row.
        #[serde(skip_serializing_if = "Option::is_none")]
        link: Option<RefusedLink>,
    },
}

/// Decides one row from what the catalog showed. A row with more copies
/// than one page writes, or with a refused link row, is refused whatever
/// the catalog showed.
#[must_use]
pub fn classify(
    row: &ProjectedRow,
    seen: &Seen,
    choice: Choice,
    targets: &[String],
    earlier: &Earlier,
) -> Outcome {
    if row.too_many_items {
        return Outcome::Refused {
            reason: Refusal::TooManyCopies,
            link: None,
        };
    }
    if let Some(link) = row.link_refusal {
        return Outcome::Refused {
            reason: Refusal::Link,
            link: Some(link),
        };
    }
    match seen {
        Seen::Bound {
            instance,
            stored,
            source_row,
        } => {
            let properties = differences(&row.record, stored, targets);
            if properties.is_empty() {
                Outcome::Imported {
                    instance: *instance,
                }
            } else {
                Outcome::Differs {
                    instance: *instance,
                    properties,
                    change: source_row.as_ref().map(|digest| {
                        if *digest == row.row_sha256 {
                            Change::EditedInElzevir
                        } else {
                            Change::ChangedInSource
                        }
                    }),
                }
            }
        }
        // Candidates only count under a rule.
        Seen::Unbound { .. } if choice.rule.is_none() => Outcome::New,
        Seen::Unbound { candidates } => {
            let mut repeated = earlier.sharing(row, choice).into_iter();
            match (candidates.as_slice(), repeated.next(), repeated.next()) {
                ([], None, _) => Outcome::New,
                ([instance], None, _) => Outcome::Matched {
                    instance: *instance,
                },
                ([], Some(row), None) => Outcome::Repeats { row },
                _ => Outcome::Refused {
                    reason: Refusal::Ambiguous,
                    link: None,
                },
            }
        }
    }
}

/// Mapped targets whose values differ between the two records, in the
/// order given. Order and repetition of values do not count, except for
/// the links (`contribution`, `subject`, `place`, `publisher` and `note`), which compare in
/// order (spec `import-recipe.md`, Writing links, point 6).
#[must_use]
pub fn differences(projected: &NewRecord, stored: &NewRecord, targets: &[String]) -> Vec<String> {
    targets
        .iter()
        .filter(
            |target| match (links(projected, target), links(stored, target)) {
                (Some(projected), Some(stored)) => projected != stored,
                _ => values(projected, target) != values(stored, target),
            },
        )
        .cloned()
        .collect()
}

/// The links a record holds for a link target, in order, each as the
/// fields the comparison reads; `None` for any other target.
fn links(record: &NewRecord, target: &str) -> Option<Vec<String>> {
    let json = |value: serde_json::Value| value.to_string();
    Some(match target {
        "contribution" => record
            .contributions
            .iter()
            .map(|link| {
                json(serde_json::json!([
                    link.heading,
                    link.kind,
                    link.role,
                    link.role_term,
                    link.primary
                ]))
            })
            .collect(),
        "subject" => record
            .subjects
            .iter()
            .map(|link| {
                json(serde_json::json!([
                    link.heading,
                    link.kind,
                    link.thesaurus,
                    link.uncontrolled
                ]))
            })
            .collect(),
        "place" => record.instance.place.iter().cloned().collect(),
        "publisher" => record.instance.publisher.iter().cloned().collect(),
        "note" => record
            .instance
            .notes
            .iter()
            .map(|note| note.text.clone())
            .collect(),
        _ => return None,
    })
}

/// The values a record holds for one mapping target.
fn values(record: &NewRecord, target: &str) -> BTreeSet<String> {
    if let Some(scheme) = Scheme::named(target) {
        return identifiers(record, scheme.kind());
    }
    let one = |value: &Option<String>| value.iter().cloned().collect();
    if let Some(field) = CatalogField::named(target) {
        let classified = |scheme: &str| record.classification_scheme.as_deref() == Some(scheme);
        return match field {
            // The subtitle has no place of its own: it is in the title.
            CatalogField::Subtitle => BTreeSet::from([record.instance.title.clone()]),
            CatalogField::Place => one(&record.instance.place),
            CatalogField::Publisher => one(&record.instance.publisher),
            CatalogField::Date => one(&record.instance.date),
            CatalogField::Extent => one(&record.instance.extent),
            CatalogField::Ddc if classified("ddc") => one(&record.classification),
            CatalogField::Ddc => BTreeSet::new(),
            CatalogField::Udc if classified("udc") => one(&record.classification),
            CatalogField::Udc => statements(&record.work_description, "classification"),
        };
    }
    match target {
        "Work.title" => BTreeSet::from([record.work_title.clone()]),
        "Instance.title" => BTreeSet::from([record.instance.title.clone()]),
        "Work.summary" => one(&record.summary),
        "Work.intendedAudience" => one(&record.audience),
        "Instance.editionStatement" => one(&record.instance.edition),
        "Instance.seriesStatement" => one(&record.instance.series),
        _ => match target.split_once('.') {
            Some(("Work", property)) => statements(&record.work_description, property),
            Some(("Instance", property)) => statements(&record.instance.description, property),
            _ => BTreeSet::new(),
        },
    }
}

fn identifiers(record: &NewRecord, kind: IdentifierKind) -> BTreeSet<String> {
    record
        .instance
        .identifiers
        .iter()
        .filter(|identifier| identifier.kind == kind)
        .map(|identifier| identifier.value.clone())
        .collect()
}

fn statements(description: &Description, property: &str) -> BTreeSet<String> {
    description
        .statements
        .iter()
        .filter(|statement| statement.property == property)
        .map(|statement| match &statement.value {
            Value::Literal {
                text,
                language: None,
            } => text.clone(),
            // Any other value compares by its whole serialization; a value of
            // strings always serializes, so the empty fallback is unreachable.
            other => serde_json::to_string(other).unwrap_or_default(),
        })
        .collect()
}

/// Outcome counts for a preview, with what version 1 leaves out.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct Counts {
    /// Rows that create a record.
    pub new: u64,
    /// Rows already imported with the same values.
    pub imported: u64,
    /// Rows already imported whose values differ.
    pub differs: u64,
    /// Rows matched by identifier, to a stored record or to that of an
    /// earlier row.
    pub matched: u64,
    /// Rows that cannot be written.
    pub refused: u64,
    /// Rows whose cells are all missing.
    pub blank: u64,
    /// Rows with a value in a `leave_out` column, not written.
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub left_out: u64,
    /// Those of them left out for having no usable title.
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub untitled: u64,
    /// Subject columns marked `preserve`, kept outside the description.
    pub preserved_columns: usize,
    /// Members other than the subject, the item member and the members
    /// links read, not written.
    pub other_members: usize,
}

impl Counts {
    /// Adds one row's outcome.
    pub fn add(&mut self, outcome: &Outcome) {
        let count = match outcome {
            Outcome::New => &mut self.new,
            Outcome::Imported { .. } => &mut self.imported,
            Outcome::Differs { .. } => &mut self.differs,
            Outcome::Matched { .. } | Outcome::Repeats { .. } => &mut self.matched,
            Outcome::Refused { .. } => &mut self.refused,
        };
        *count += 1;
    }

    /// Adds another page of the same member; the columns and members left
    /// out are those of the recipe, the same on every page.
    pub(super) const fn absorb(&mut self, next: &Self) {
        self.new += next.new;
        self.imported += next.imported;
        self.differs += next.differs;
        self.matched += next.matched;
        self.refused += next.refused;
        self.blank += next.blank;
        self.left_out += next.left_out;
        self.untitled += next.untitled;
    }
}

/// Records a preview shows as they will be written.
pub const SAMPLE: usize = 5;

/// A row the preview lists by number, with no cell values.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    /// Logical row, counting the header as 1.
    pub row: u64,
    /// For `differs`, the mapped targets whose values differ.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub properties: Vec<String>,
    /// For `differs`, which side changed, when that is known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub change: Option<Change>,
    /// For `refused`, why.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<Refusal>,
    /// For a row refused for a link, the refused link row.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<RefusedLink>,
}

/// One `preserve` column in a page review: its header and how many
/// non-blank cells the page keeps (spec `import-recipe.md`, Keeping
/// preserved cells and lineage, point 5).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    /// The column's header, as read.
    pub header: String,
    /// Non-blank cells kept by rows this page creates or binds.
    pub cells: u64,
}

/// The links one link mapping gives the titles of a page (spec
/// `import-recipe.md`, Writing links, point 9).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct PageLinks {
    /// 1-based place in `mapping.links`.
    pub index: usize,
    /// Links the page's titles carry, refused titles left out.
    pub links: u64,
    /// Link rows of the page's titles left out for a confirmed orphan
    /// reference (ADR 0022).
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub left_out: u64,
    /// The first of them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_left_out: Option<LeftOutTitleLink>,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's skip_serializing_if passes a reference"
)]
fn is_zero_u64(count: &u64) -> bool {
    *count == 0
}

/// What confirming one page would do.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct Review {
    /// Rows committed before this page, its end and the member's total.
    pub page: joint_catalog::Page,
    /// The matching in force.
    pub choice: Choice,
    /// Outcome counts for this page.
    pub counts: Counts,
    /// Rows already imported whose values differ.
    pub differs: Vec<Listed>,
    /// Rows that cannot be written; while any is listed, the page cannot be
    /// confirmed.
    pub refused: Vec<Listed>,
    /// Rows left out for having no usable title.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub untitled: Vec<UntitledRow>,
    /// The first records the page creates, as they will be written.
    pub sample: Vec<NewRecord>,
    /// Each `preserve` column with the cells this page keeps.
    pub preserved: Vec<Kept>,
    /// What the page does to Items, for a recipe that maps them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub items: Option<ItemReview>,
    /// Per link mapping, in order, the links of the page; empty for a
    /// recipe without link mappings.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<PageLinks>,
}

impl Review {
    /// Lists one decided row.
    pub fn add(&mut self, row: &ProjectedRow, outcome: &Outcome) {
        self.counts.add(outcome);
        for (index, given) in row.mapping_links.iter().enumerate() {
            if self.links.len() <= index {
                self.links.push(PageLinks {
                    index: index + 1,
                    links: 0,
                    left_out: 0,
                    first_left_out: None,
                });
            }
            if let Some(tally) = self.links.get_mut(index)
                && !matches!(outcome, Outcome::Refused { .. })
            {
                tally.links += given;
            }
        }
        if !matches!(outcome, Outcome::Refused { .. }) {
            for left in &row.left_out_links {
                if let Some(tally) = left
                    .link
                    .checked_sub(1)
                    .and_then(|index| self.links.get_mut(index))
                {
                    tally.left_out += 1;
                    tally.first_left_out.get_or_insert(*left);
                }
            }
        }
        match outcome {
            Outcome::Differs {
                properties, change, ..
            } => self.differs.push(Listed {
                row: row.row,
                properties: properties.clone(),
                change: *change,
                reason: None,
                link: None,
            }),
            Outcome::Refused { reason, link } => self.refused.push(Listed {
                row: row.row,
                properties: Vec::new(),
                change: None,
                reason: Some(*reason),
                link: *link,
            }),
            Outcome::New if self.sample.len() < SAMPLE => self.sample.push(row.record.clone()),
            _ => {}
        }
        if matches!(
            outcome,
            Outcome::New | Outcome::Matched { .. } | Outcome::Repeats { .. }
        ) {
            for [header, _] in &row.preserved {
                match self
                    .preserved
                    .iter_mut()
                    .find(|kept| kept.header == *header)
                {
                    Some(kept) => kept.cells += 1,
                    None => self.preserved.push(Kept {
                        header: header.clone(),
                        cells: 1,
                    }),
                }
            }
        }
    }

    /// Lists the rows left out for having no usable title.
    pub fn list_untitled(&mut self, rows: &[UntitledRow]) {
        self.counts.untitled = u64::try_from(rows.len()).unwrap_or(u64::MAX);
        self.untitled = rows.to_vec();
    }

    /// Lists every `preserve` column in column order, those with no
    /// non-blank cell on this page included.
    pub fn list_preserved(&mut self, headers: &[String]) {
        let mut listed = Vec::with_capacity(headers.len());
        for header in headers {
            if listed.iter().any(|kept: &Kept| kept.header == *header) {
                continue;
            }
            let cells = self
                .preserved
                .iter()
                .find(|kept| kept.header == *header)
                .map_or(0, |kept| kept.cells);
            listed.push(Kept {
                header: header.clone(),
                cells,
            });
        }
        self.preserved = listed;
    }
}

/// One reviewed page, submitted to the writer with the stamp it was
/// shown with. The writer reads the catalog again and refuses the page
/// when anything the stamp covers changed.
#[derive(Clone, PartialEq, Eq)]
pub struct Page {
    /// The source set's origin, recorded with every identity.
    pub origin: String,
    /// The matching in force.
    pub choice: Choice,
    /// Targets the recipe writes, in column order.
    pub targets: Vec<String>,
    /// The page's projected rows, blank rows left out.
    pub rows: Vec<ProjectedRow>,
    /// Cursor transition this page makes.
    pub checkpoint: joint_catalog::Checkpoint,
    /// Stamp of the reviewed page.
    pub stamp: String,
    /// The import the page belongs to.
    pub lineage: Lineage,
    /// The Item side of the stamp, for a recipe that maps Items.
    pub items: Option<ItemChoice>,
    /// The confirmation this page is a part of. Its rows are then judged by
    /// what the person was shown, and [`Self::stamp`] is not read.
    pub confirmed: Option<super::confirm::Confirmed>,
}

/// What a written page records about its import (spec `import-recipe.md`,
/// Keeping preserved cells and lineage, point 1). The writer opens one
/// activity per cursor and reuses it for every later page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lineage {
    /// Kind of the batch the member was read from, such as `source_set`.
    pub kind: String,
    /// Digest of the subject member.
    pub member_sha256: String,
    /// Digest of the canonical recipe.
    pub recipe_sha256: String,
    /// Canonical JSON object naming the recipe version, the reader and the
    /// engine versions.
    pub engine: String,
    /// Time of the page, RFC 3339 in UTC.
    pub at: String,
}

impl Lineage {
    /// The `bf:adminMetadata` of an Instance a page creates (spec
    /// `import-recipe.md`, Keeping preserved cells and lineage, point 3):
    /// the generation process and date, and the source row it was derived
    /// from, named by its origin, system and external id.
    #[must_use]
    pub fn admin_metadata(&self, origin: &str, external_id: &str) -> Statement {
        let source = resource(
            "identifiedBy",
            "Local",
            Some(external_id.to_owned()),
            vec![
                resource("source", "Source", Some(SYSTEM.to_owned()), Vec::new()),
                resource("assigner", "Agent", Some(origin.to_owned()), Vec::new()),
            ],
        );
        resource(
            "adminMetadata",
            "AdminMetadata",
            None,
            vec![
                resource(
                    "generationProcess",
                    "GenerationProcess",
                    Some(format!("Elzevir import {}", self.engine)),
                    Vec::new(),
                ),
                Statement {
                    property: "generationDate".to_owned(),
                    value: Value::Literal {
                        text: self.at.clone(),
                        language: None,
                    },
                },
                resource("derivedFrom", "AdminMetadata", None, vec![source]),
            ],
        )
    }
}

fn resource(
    property: &str,
    class: &str,
    label: Option<String>,
    statements: Vec<Statement>,
) -> Statement {
    Statement {
        property: property.to_owned(),
        value: Value::Resource(Resource {
            class: class.to_owned(),
            label,
            statements,
        }),
    }
}

impl std::fmt::Debug for Page {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Page")
            .field("row_count", &self.rows.len())
            .finish_non_exhaustive()
    }
}

/// A request to review, or with `approval` to confirm, the next page of a
/// recipe (spec `import-recipe.md`, Writing a recipe, points 5 and 6).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct WriteRequest {
    /// The recipe to write; it is rehearsed again before anything is read.
    pub recipe: super::Recipe,
    /// The identifier rows are matched by.
    pub matching: Matching,
    /// What a match leads to.
    pub on_match: OnMatch,
    /// The stamp of the reviewed page, which confirms it.
    #[serde(skip)]
    pub approval: Option<String>,
    /// Whether staff accept Items without a barcode (spec
    /// `import-recipe.md`, Writing items, point 1).
    pub allow_missing_barcode: bool,
}

/// What a confirmed page wrote.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Written {
    /// Records created.
    pub created: usize,
    /// Row identities bound, to new or to matched records.
    pub bound: usize,
    /// Items created.
    #[serde(skip_serializing_if = "is_zero")]
    pub items_created: usize,
    /// Item identities bound to stored Items by barcode.
    #[serde(skip_serializing_if = "is_zero")]
    pub items_bound: usize,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes skipped fields by reference"
)]
fn is_zero(count: &usize) -> bool {
    *count == 0
}

/// One page as the operator sees it, with the stamp that confirms it.
#[derive(Serialize, Clone, PartialEq, Eq)]
pub struct PageReview {
    /// Outcomes of the page's rows.
    pub review: Review,
    /// Digest of the canonical recipe the page was read with.
    pub recipe_sha256: String,
    /// Stamp to send back to confirm this page.
    pub stamp: String,
    /// Set once the page was confirmed and written.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub written: Option<Written>,
}
