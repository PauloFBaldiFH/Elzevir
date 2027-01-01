// SPDX-License-Identifier: GPL-3.0-or-later
//! Read-only rehearsal of a recipe against its verified members.
//!
//! Each member the recipe needs is read once. The subject member's rows go
//! through the native description checks, the rows that describe Items
//! (version 2) through the Item field checks that need no catalog, and every
//! declared key and foreign key is counted. Violations are reported, never repaired, and no
//! row reaches a writer. The report holds counts and row numbers only.
//! Version 3 link mappings are counted by [`links`].
mod columns;
mod links;
mod patrons;

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashSet};

use serde::Serialize;
use sha2::{Digest, Sha256};

use super::project::CopyNumbers;
use super::untitled::{TitleCheck, Untitled, UntitledCount, UntitledRow};
use super::{
    Column, Decision, Member, Orphans, PRESERVE, Recipe, RecipeError, Status, item_field,
    leaves_out,
};
use crate::import::evidence::PersonalCount;
use crate::import::evidence::keys::ORPHAN_REVIEW_PERCENT;
use crate::import::sheet::DescriptionMapping;
use crate::marc_mapping::items::cents;

use columns::{Accepted, Diagnosis, Side};

pub use columns::{ColumnCount, FormCount, Found, StepLeft};
pub use links::{
    LeftOutLink, LinkCount, LinkRefusal, MAX_CONTROL_NUMBER_CHARS, RefusedLink, valid_identifier,
};
pub use patrons::{
    FirstRefused, PatronCount, PatronRehearsal, ReasonCount, rehearse_patrons,
    rehearse_patrons_with,
};

/// Key tuples one rehearsal may hold in memory across all members.
pub const MAX_KEY_ENTRIES: u64 = 16_000_000;

/// Why a rehearsal stopped without a report.
#[derive(Debug, thiserror::Error)]
pub enum RehearsalError {
    /// The recipe itself is not valid.
    #[error(transparent)]
    Recipe(#[from] RecipeError),
    /// A member could not be opened or a row could not be decoded.
    #[error("member {member} could not be read at row {row}")]
    Table {
        /// 1-based member.
        member: usize,
        /// Logical row, counting the header as 1.
        row: u64,
    },
    /// The decoded header differs from the recipe's columns.
    #[error("the header of member {member} differs from the recipe")]
    Header {
        /// 1-based member.
        member: usize,
    },
    /// The key tuples passed the rehearsal's memory bound.
    #[error("key rehearsal budget exceeded")]
    Budget,
}

/// Counts for one declared primary key.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct KeyCount {
    /// 1-based member.
    pub member: usize,
    /// Rows whose key has a missing component.
    pub blank: u64,
    /// Rows whose key equals an earlier row's key.
    pub duplicate: u64,
}

/// Counts for one declared foreign key.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct ReferenceCount {
    /// 1-based referring member.
    pub member: usize,
    /// 1-based place in that member's `foreign_keys`.
    pub index: usize,
    /// Rows with a missing component; allowed, and not a violation.
    pub blank: u64,
    /// Rows whose reference matches no row of the referenced key.
    pub unresolved: u64,
    /// Rows with a nonblank reference.
    pub rows: u64,
    /// Distinct nonblank references.
    pub distinct: u64,
    /// Distinct references that match no row of the referenced key.
    pub unresolved_values: u64,
    /// `leave_out` when the recipe confirms that orphan rows are left out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orphans: Option<Orphans>,
}

impl ReferenceCount {
    /// Whether this reference keeps the recipe offerable: no unresolved
    /// row, or orphans confirmed as left out within the review band of
    /// definition `orphans-1`, for rows and for distinct values (ADR 0022).
    #[must_use]
    pub fn holds(&self) -> bool {
        let within = |part: u64, whole: u64| {
            u128::from(part) * 100 <= u128::from(whole) * u128::from(ORPHAN_REVIEW_PERCENT)
        };
        self.unresolved == 0
            || (self.orphans == Some(Orphans::LeaveOut)
                && within(self.unresolved, self.rows)
                && within(self.unresolved_values, self.distinct))
    }
}

/// Counts for the rows that describe Items, in a version 2 recipe.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct ItemCount {
    /// 1-based member read: the item member, or the subject when the Item
    /// targets are on it.
    pub member: usize,
    /// Item rows whose cells each fit their Item field.
    pub valid: u64,
    /// Item rows with a cell its field cannot take: a price that is not an
    /// amount of money, or more than one value for one field.
    pub invalid: u64,
    /// First invalid logical row of that member, counting the header as 1.
    pub first_invalid: Option<u64>,
    /// Rows that describe no Item: on the item member, rows whose cells are
    /// all missing; on the subject, title rows whose Item cells are all missing.
    pub blank: u64,
    /// Item rows whose reference reaches no title row, left out because the
    /// recipe confirms it (ADR 0022). Their cells are still checked.
    #[serde(skip_serializing_if = "is_zero")]
    pub left_out: u64,
    /// Copies the valid rows describe, when a column of the titles numbers
    /// several in a cell.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub copies: Option<u64>,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's skip_serializing_if passes a reference"
)]
fn is_zero(value: &u64) -> bool {
    *value == 0
}

impl ItemCount {
    const fn empty(member: usize) -> Self {
        Self {
            member,
            valid: 0,
            invalid: 0,
            first_invalid: None,
            blank: 0,
            left_out: 0,
            copies: None,
        }
    }
}

/// A `preserve` column whose cells mostly read as personal data.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct PersonalColumn {
    /// 1-based member: the subject, or the item member.
    pub member: usize,
    /// 1-based column of that member.
    pub position: usize,
    /// The column's header, so the reason names it without any cell value.
    pub header: String,
}

/// What one rehearsal found. Cell values never appear here.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct Rehearsal {
    /// Digest of the canonical recipe rehearsed.
    pub recipe_sha256: String,
    /// Status of the recipe; a draft's rows are counted but not checked.
    pub status: Status,
    /// Subject rows passing the native description checks.
    pub valid: u64,
    /// Subject rows failing them.
    pub invalid: u64,
    /// First failing logical row, counting the header as 1.
    pub first_invalid: Option<u64>,
    /// Subject rows whose cells are all missing.
    pub blank: u64,
    /// Subject rows with a value in a `leave_out` column. Only their keys
    /// are checked.
    #[serde(skip_serializing_if = "is_zero")]
    pub left_out: u64,
    /// Subject rows without a usable title: part of `left_out` when the
    /// recipe leaves them out, and of `invalid` otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub untitled: Option<UntitledCount>,
    /// One entry per declared primary key, in member order.
    pub keys: Vec<KeyCount>,
    /// One entry per declared foreign key, in member order.
    pub references: Vec<ReferenceCount>,
    /// `preserve` columns refused as personal data, in member and position
    /// order.
    pub personal: Vec<PersonalColumn>,
    /// Version 2: the rows that describe Items. Names of branches, policies,
    /// locations and collections are resolved by the write preview, not here.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub items: Option<ItemCount>,
    /// Version 3: one entry per link mapping, in mapping order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<LinkCount>,
    /// Version 4: the patron member of a mixed set.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub patrons: Option<PatronCount>,
    /// What keeps the values of each column from their destination, for
    /// columns with a destination and columns of a key.
    pub columns: Vec<ColumnCount>,
}

impl Rehearsal {
    fn empty(recipe_sha256: String, status: Status) -> Self {
        Self {
            recipe_sha256,
            status,
            valid: 0,
            invalid: 0,
            first_invalid: None,
            blank: 0,
            left_out: 0,
            untitled: None,
            keys: Vec::new(),
            references: Vec::new(),
            personal: Vec::new(),
            items: None,
            links: Vec::new(),
            patrons: None,
            columns: Vec::new(),
        }
    }

    /// Whether step 4l may be offered this recipe: complete, at least one
    /// valid row, no invalid title or item row, no duplicate, blank or
    /// unresolved key, no `preserve` column that reads as personal data, no
    /// refused link row, and, with patrons, a valid patron row and no refused
    /// one.
    #[must_use]
    pub fn offerable(&self) -> bool {
        self.status == Status::Complete
            && self.valid > 0
            && self.invalid == 0
            && self.keys.iter().all(|k| k.blank == 0 && k.duplicate == 0)
            && self.references.iter().all(ReferenceCount::holds)
            && self.personal.is_empty()
            && self.items.as_ref().is_none_or(|items| items.invalid == 0)
            && self.links.iter().all(|links| links.refused == 0)
            && self.patrons.as_ref().is_none_or(patrons::offerable)
    }
}

/// A key tuple as the rehearsal compares it, without its values.
type Tuple = [u8; 16];

/// Positions of one member read together as one key.
#[derive(Clone, Copy)]
struct Key<'a> {
    positions: &'a [usize],
}

impl Key<'_> {
    /// The tuple's digest, or `None` when a component is missing.
    fn tuple(&self, columns: &[Column], cells: &[String]) -> Option<Tuple> {
        let mut digest = Sha256::new();
        for &position in self.positions {
            let index = position.checked_sub(1)?;
            let value = present(columns.get(index)?, cells.get(index)?)?;
            digest.update((value.len() as u64).to_le_bytes());
            digest.update(value.as_bytes());
        }
        let full = digest.finalize();
        let mut tuple = [0; 16];
        tuple.copy_from_slice(full.get(..16)?);
        Some(tuple)
    }
}

/// The cell as interpreted, or `None` when it counts as missing: trimmed
/// when the column trims, then through its declared cleaning step.
pub(super) fn present<'c>(column: &Column, cell: &'c str) -> Option<Cow<'c, str>> {
    let value = filled(column, cell)?;
    Some(match column.clean {
        Some(clean) => clean.apply(value),
        None => Cow::Borrowed(value),
    })
}

/// As [`present`], before the cleaning step.
pub(super) fn filled<'c>(column: &Column, cell: &'c str) -> Option<&'c str> {
    let trimmed = cell.trim();
    if trimmed.is_empty() || column.null.iter().any(|token| token == trimmed) {
        return None;
    }
    Some(if column.trim { trimmed } else { cell })
}

/// The values a description cell carries, after `separator` and `null`.
pub(super) fn values(column: &Column, cell: &str) -> Vec<String> {
    let parts: Vec<&str> = match column.separator {
        Some(separator) => cell.split(separator).collect(),
        None => vec![cell],
    };
    parts
        .into_iter()
        .filter_map(|part| present(column, part))
        .map(Cow::into_owned)
        .collect()
}

struct Budget {
    left: u64,
}

impl Budget {
    fn take(&mut self) -> Result<(), RehearsalError> {
        self.left = self.left.checked_sub(1).ok_or(RehearsalError::Budget)?;
        Ok(())
    }
}

/// Rehearses `recipe` over members opened by `open`, each a sequence of
/// decoded rows with the header first, in the reader the recipe names.
/// # Errors
/// Refuses an invalid recipe, a member that cannot be read, a row of
/// another width, a header that differs from the recipe, and key tuples
/// past [`MAX_KEY_ENTRIES`].
pub fn rehearse<R, E, F>(
    recipe: &Recipe,
    open: impl FnMut(usize) -> Result<R, F>,
) -> Result<Rehearsal, RehearsalError>
where
    R: IntoIterator<Item = Result<Vec<String>, E>>,
{
    rehearse_with(recipe, open, MAX_KEY_ENTRIES)
}

/// [`rehearse`] with another bound on held key tuples, for tests.
/// # Errors
/// As [`rehearse`].
pub fn rehearse_with<R, E, F>(
    recipe: &Recipe,
    mut open: impl FnMut(usize) -> Result<R, F>,
    key_entries: u64,
) -> Result<Rehearsal, RehearsalError>
where
    R: IntoIterator<Item = Result<Vec<String>, E>>,
{
    recipe.validate()?;
    let members = &recipe.source.members;
    let status = recipe.status();
    let mut decisions: Vec<_> = recipe.mapping.columns.iter().collect();
    decisions.sort_by_key(|decision| decision.position);
    let names = super::description_names(&decisions);
    let mapping = match status {
        Status::Complete => Some(
            DescriptionMapping::compile(&names)
                .ok_or(RecipeError::Mapping(super::MappingProblem::Coverage))?,
        ),
        Status::Draft => None,
    };
    // A draft's rows are counted but not checked.
    let title = mapping
        .as_ref()
        .and_then(|_| TitleCheck::of(&recipe.mapping.columns));
    let targets: BTreeSet<Target<'_>> = members
        .iter()
        .flat_map(|member| member.foreign_keys.iter().flatten())
        .map(|reference| (reference.member, reference.key.as_slice()))
        .collect();
    let mut report = Rehearsal::empty(recipe.recipe_sha256()?, status);
    let mut preserved = personal_counts(decisions.iter().copied());
    let plan = ItemPlan::of(recipe);
    let mut item_count = plan.as_ref().map(|plan| ItemCount::empty(plan.member));
    let mut item_preserved = plan.as_ref().map_or_else(Vec::new, |plan| {
        personal_counts(plan.preserved.iter().copied())
    });
    let mut link_plans = links::plans(recipe);
    let mut patron_side = patron_side(recipe);
    let mut budget = Budget { left: key_entries };
    let mut seen: BTreeMap<Target<'_>, HashSet<Tuple>> = BTreeMap::new();
    let mut waiting: Vec<Waiting<'_>> = Vec::new();
    for (index, member) in members.iter().enumerate() {
        let number = index + 1;
        let subject = (number == recipe.mapping.subject).then_some(mapping.as_ref());
        let item_plan = plan.as_ref().filter(|plan| plan.member == number);
        let patron = patron_side.as_mut().filter(|side| side.member() == number);
        let needed = subject.is_some()
            || patron.is_some()
            || item_plan.is_some()
            || member.primary_key.is_some()
            || member.foreign_keys.is_some()
            || targets.iter().any(|(target, _)| *target == number);
        if !needed {
            continue;
        }
        let rows = open(number).map_err(|_| RehearsalError::Table {
            member: number,
            row: 1,
        })?;
        let mut scan = Scan::new(number, member, &targets, &side(recipe, number));
        let items = item_plan
            .zip(item_count.as_mut())
            .map(|(plan, count)| ItemSide {
                plan,
                count,
                check: status == Status::Complete,
                preserved: &mut item_preserved,
            });
        scan.read(
            rows,
            &mut budget,
            &mut link_plans,
            subject.map(|mapping| Subject {
                report: &mut report,
                leave_out: &recipe.mapping.leave_out,
                title: title.as_ref(),
                untitled: recipe.mapping.untitled,
                mapping,
                preserved: &mut preserved,
            }),
            items,
            patron,
        )?;
        if subject.is_some() {
            report.personal.extend(refused(number, member, &preserved));
        }
        if item_plan.is_some() {
            report
                .personal
                .extend(refused(number, member, &item_preserved));
        }
        report.columns.extend(scan.diagnosis.finish());
        report
            .keys
            .extend(scan.primary.map(|primary| primary.count));
        seen.extend(
            scan.referenced
                .into_iter()
                .map(|referenced| ((number, referenced.key.positions), referenced.seen)),
        );
        waiting.extend(scan.waiting);
    }
    report.links = links::resolve(link_plans, &seen);
    report.references = resolve(waiting, &seen);
    report.items = item_count.map(|items| with_left_out(recipe, items, &report.references));
    report.patrons = patron_side.map(patrons::PatronSide::finish);
    Ok(report)
}

/// The patron member's side of a read, when the recipe maps one.
fn patron_side(recipe: &Recipe) -> Option<patrons::PatronSide<'_>> {
    let mapping = recipe.mapping.patrons.as_ref()?;
    let index = mapping.member.checked_sub(1)?;
    let member = recipe.source.members.get(index)?;
    Some(patrons::PatronSide::new(mapping.member, mapping, member))
}

/// Where the recipe's decisions send the columns of member `number`.
fn side(recipe: &Recipe, number: usize) -> Side<'_> {
    let mapping = &recipe.mapping;
    let items = mapping
        .items
        .as_ref()
        .filter(|items| items.member == number);
    let patrons = mapping
        .patrons
        .as_ref()
        .filter(|patrons| patrons.member == number);
    match (items, patrons) {
        _ if number == mapping.subject => Side::Titles(&mapping.columns),
        (Some(items), _) => Side::Copies(&items.columns),
        (None, Some(patrons)) => Side::Patrons(patrons),
        (None, None) => Side::Keys,
    }
}

/// Counts, for each foreign key, the tuples no row of its target key has.
fn resolve(
    waiting: Vec<Waiting<'_>>,
    seen: &BTreeMap<Target<'_>, HashSet<Tuple>>,
) -> Vec<ReferenceCount> {
    waiting
        .into_iter()
        .map(|mut reference| {
            let found = seen.get(&reference.target);
            let missing = |tuple: &Tuple| !found.is_some_and(|found| found.contains(tuple));
            reference.count.unresolved = reference
                .tuples
                .iter()
                .filter(|tuple| missing(tuple))
                .count() as u64;
            reference.count.rows = reference.tuples.len() as u64;
            let distinct: HashSet<&Tuple> = reference.tuples.iter().collect();
            reference.count.distinct = distinct.len() as u64;
            reference.count.unresolved_values =
                distinct.iter().filter(|tuple| missing(tuple)).count() as u64;
            reference.count
        })
        .collect()
}

/// Item rows of `member` whose reference to the subject reaches no title
/// row, when the recipe leaves them out.
/// `items` with the item rows left out for a confirmed orphan reference.
fn with_left_out(
    recipe: &Recipe,
    mut items: ItemCount,
    references: &[ReferenceCount],
) -> ItemCount {
    if let Some(mapping) = &recipe.mapping.items {
        items.left_out = left_out_items(recipe, mapping.member, references);
    }
    items
}

fn left_out_items(recipe: &Recipe, member: usize, references: &[ReferenceCount]) -> u64 {
    let place = member
        .checked_sub(1)
        .and_then(|index| recipe.source.members.get(index))
        .and_then(|item_member| item_member.foreign_keys.as_ref())
        .and_then(|keys| {
            keys.iter()
                .position(|key| key.member == recipe.mapping.subject && key.leaves_out_orphans())
        });
    place.map_or(0, |place| {
        references
            .iter()
            .filter(|count| count.member == member && count.index == place + 1)
            .map(|count| count.unresolved)
            .sum()
    })
}

/// An empty personal data count for each `preserve` decision.
fn personal_counts<'d>(
    decisions: impl Iterator<Item = &'d Decision>,
) -> Vec<(usize, PersonalCount)> {
    decisions
        .filter(|decision| decision.target == PRESERVE)
        .map(|decision| (decision.position, PersonalCount::default()))
        .collect()
}

/// Where a version 2 recipe's Items are read.
struct ItemPlan<'r> {
    /// 1-based member whose rows describe Items.
    member: usize,
    /// Zero-based column and the Item field it fills.
    fields: Vec<(usize, &'static str)>,
    /// True on an item member, whose whole row describes the Item; false on
    /// the subject, where only the Item columns do.
    whole_row: bool,
    /// The item member's `preserve` decisions; none on the subject, whose
    /// `preserve` columns are counted as the title row's.
    preserved: Vec<&'r Decision>,
}

impl<'r> ItemPlan<'r> {
    fn of(recipe: &'r Recipe) -> Option<Self> {
        let fields = |decisions: &[Decision]| -> Vec<(usize, &'static str)> {
            decisions
                .iter()
                .filter_map(|d| Some((d.position.checked_sub(1)?, item_field(&d.target)?)))
                .collect()
        };
        if let Some(items) = &recipe.mapping.items {
            return Some(Self {
                member: items.member,
                fields: fields(&items.columns),
                whole_row: true,
                preserved: items.columns.iter().collect(),
            });
        }
        let on_subject = fields(&recipe.mapping.columns);
        (!on_subject.is_empty()).then(|| Self {
            member: recipe.mapping.subject,
            fields: on_subject,
            whole_row: false,
            preserved: Vec::new(),
        })
    }
}

/// The item side of a read: the plan, its counts, whether rows are checked
/// (only in a complete recipe) and the item member's `preserve` counts.
struct ItemSide<'a> {
    plan: &'a ItemPlan<'a>,
    count: &'a mut ItemCount,
    check: bool,
    preserved: &'a mut [(usize, PersonalCount)],
}

impl ItemSide<'_> {
    /// Counts one row of the member that describes Items.
    fn observe(&mut self, row: u64, columns: &[Column], cells: &[String]) {
        let numbers = (!self.plan.whole_row)
            .then(|| CopyNumbers::of(&self.plan.fields, columns, cells))
            .flatten();
        let numbering = numbers.as_ref().map(|found| found.index);
        let lists: Vec<(&'static str, Vec<String>)> = self
            .plan
            .fields
            .iter()
            .filter(|&&(index, _)| Some(index) != numbering)
            .filter_map(|&(index, field)| {
                Some((field, values(columns.get(index)?, cells.get(index)?)))
            })
            .collect();
        let blank = if self.plan.whole_row {
            columns
                .iter()
                .zip(cells)
                .all(|(column, cell)| values(column, cell).is_empty())
        } else {
            lists.iter().all(|(_, list)| list.is_empty())
                && numbers
                    .as_ref()
                    .is_none_or(|found| found.numbers.is_empty())
        };
        if blank {
            self.count.blank += 1;
            return;
        }
        if self.plan.whole_row {
            count_personal(self.preserved, columns, cells);
        }
        if !self.check {
            return;
        }
        if lists
            .iter()
            .all(|(field, list)| item_values_fit(field, list))
        {
            self.count.valid += 1;
            if let Some(found) = &numbers {
                // A copy without a number is still one.
                let copies = u64::try_from(found.numbers.len().max(1)).unwrap_or(u64::MAX);
                let total = self.count.copies.get_or_insert(0);
                *total = total.saturating_add(copies);
            }
        } else {
            self.count.invalid += 1;
            self.count.first_invalid.get_or_insert(row);
        }
    }
}

/// Whether one Item field can take these values without the catalog: at most
/// one value, and a price that is an amount of money. Registry names are
/// resolved by the write preview.
pub(super) fn item_values_fit(field: &str, values: &[String]) -> bool {
    match values {
        [] => true,
        [value] => field != "price" || cents(value.trim()).is_some(),
        _ => false,
    }
}

/// The subject member's side of a read: its report, its mapping when the
/// recipe is complete, and the counts of its `preserve` columns.
struct Subject<'a> {
    report: &'a mut Rehearsal,
    leave_out: &'a [usize],
    title: Option<&'a TitleCheck>,
    untitled: Option<Untitled>,
    mapping: Option<&'a DescriptionMapping>,
    preserved: &'a mut [(usize, PersonalCount)],
}

impl Subject<'_> {
    /// Counts a row the recipe leaves out, and one without a usable title
    /// whether or not it is left out.
    fn leaves_out(&mut self, row: u64, columns: &[Column], cells: &[String]) -> bool {
        let mut left_out = leaves_out(columns, self.leave_out, cells);
        if !left_out
            && let Some(reason) = self.title.and_then(|title| title.missing(columns, cells))
        {
            UntitledCount::add(&mut self.report.untitled, UntitledRow { row, reason });
            left_out = self.untitled == Some(Untitled::LeaveOut);
        }
        if left_out {
            self.report.left_out += 1;
        }
        left_out
    }
}

/// The `preserve` columns of `member` whose counts refuse them.
fn refused(
    number: usize,
    member: &Member,
    preserved: &[(usize, PersonalCount)],
) -> Vec<PersonalColumn> {
    preserved
        .iter()
        .filter(|(_, count)| count.refused())
        .map(|&(position, _)| PersonalColumn {
            member: number,
            position,
            header: member
                .columns
                .iter()
                .find(|column| column.position == position)
                .map(|column| column.header.clone())
                .unwrap_or_default(),
        })
        .collect()
}

/// A referenced member and key positions.
type Target<'r> = (usize, &'r [usize]);

/// A declared primary key while its member is read.
struct Primary<'r> {
    key: Key<'r>,
    count: KeyCount,
    seen: HashSet<Tuple>,
}

/// A key that some foreign key references, gathered from its member.
struct Referenced<'r> {
    key: Key<'r>,
    seen: HashSet<Tuple>,
}

/// A foreign key whose tuples wait until every member is read.
struct Waiting<'r> {
    count: ReferenceCount,
    target: Target<'r>,
    key: Key<'r>,
    tuples: Vec<Tuple>,
}

/// Everything one member contributes, gathered in one read.
struct Scan<'r> {
    number: usize,
    columns: &'r [Column],
    primary: Option<Primary<'r>>,
    referenced: Vec<Referenced<'r>>,
    waiting: Vec<Waiting<'r>>,
    diagnosis: Diagnosis<'r>,
}

impl<'r> Scan<'r> {
    fn new(
        number: usize,
        member: &'r Member,
        targets: &BTreeSet<Target<'r>>,
        side: &Side<'r>,
    ) -> Self {
        let here = targets.iter().filter(|(target, _)| *target == number);
        let diagnosis = Diagnosis::new(number, member, side, here.map(|(_, key)| *key));
        let primary = member.primary_key.as_deref().map(|positions| Primary {
            key: Key { positions },
            count: KeyCount {
                member: number,
                blank: 0,
                duplicate: 0,
            },
            seen: HashSet::new(),
        });
        let referenced = targets
            .iter()
            .filter(|(target, _)| *target == number)
            .map(|(_, positions)| Referenced {
                key: Key { positions },
                seen: HashSet::new(),
            })
            .collect();
        let waiting = member
            .foreign_keys
            .iter()
            .flatten()
            .enumerate()
            .map(|(place, reference)| Waiting {
                count: ReferenceCount {
                    member: number,
                    index: place + 1,
                    blank: 0,
                    unresolved: 0,
                    rows: 0,
                    distinct: 0,
                    unresolved_values: 0,
                    orphans: reference.orphans,
                },
                target: (reference.member, reference.key.as_slice()),
                key: Key {
                    positions: &reference.columns,
                },
                tuples: Vec::new(),
            })
            .collect();
        Self {
            number,
            columns: &member.columns,
            primary,
            referenced,
            waiting,
            diagnosis,
        }
    }

    fn refused(&self, row: u64) -> RehearsalError {
        RehearsalError::Table {
            member: self.number,
            row,
        }
    }

    fn read<R, E>(
        &mut self,
        rows: R,
        budget: &mut Budget,
        link_plans: &mut [links::Plan<'_>],
        mut subject: Option<Subject<'_>>,
        mut items: Option<ItemSide<'_>>,
        mut patron: Option<&mut patrons::PatronSide<'_>>,
    ) -> Result<(), RehearsalError>
    where
        R: IntoIterator<Item = Result<Vec<String>, E>>,
    {
        let mut rows = rows.into_iter();
        let Some(Ok(header)) = rows.next() else {
            return Err(self.refused(1));
        };
        if header.len() != self.columns.len()
            || header
                .iter()
                .zip(self.columns)
                .any(|(text, column)| *text != column.header)
        {
            return Err(RehearsalError::Header {
                member: self.number,
            });
        }
        let mut row = 1_u64;
        for cells in rows {
            row += 1;
            let cells = cells.map_err(|_| self.refused(row))?;
            if cells.len() != self.columns.len() {
                return Err(self.refused(row));
            }
            // A wholly blank row of the patron member is counted as blank, as
            // on a set captured for patrons; it is no blank key (spec
            // `import-recipe.md`, "Writing patrons", point 5).
            let blank_patron = patron.is_some()
                && self
                    .columns
                    .iter()
                    .zip(&cells)
                    .all(|(column, cell)| present(column, cell).is_none());
            if !blank_patron {
                self.count_keys(&cells, budget)?;
            }
            if let Some(subject) = &mut subject
                && subject.leaves_out(row, self.columns, &cells)
            {
                continue;
            }
            links::observe(link_plans, self.number, row, self.columns, &cells, budget)?;
            let mut accepted = Accepted::default();
            if let Some(subject) = &mut subject {
                accepted.description =
                    observe(subject.report, row, self.columns, &cells, subject.mapping);
                count_personal(subject.preserved, self.columns, &cells);
            }
            if let Some(items) = &mut items {
                items.observe(row, self.columns, &cells);
            }
            if let Some(patron) = &mut patron {
                accepted.patron = patron.observe(row, &cells, budget)?;
            }
            self.diagnosis.observe(row, &cells, accepted);
        }
        Ok(())
    }

    fn count_keys(&mut self, cells: &[String], budget: &mut Budget) -> Result<(), RehearsalError> {
        let columns = self.columns;
        if let Some(primary) = &mut self.primary {
            match primary.key.tuple(columns, cells) {
                None => primary.count.blank += 1,
                Some(tuple) => {
                    budget.take()?;
                    if !primary.seen.insert(tuple) {
                        primary.count.duplicate += 1;
                    }
                }
            }
        }
        for referenced in &mut self.referenced {
            if let Some(tuple) = referenced.key.tuple(columns, cells) {
                budget.take()?;
                referenced.seen.insert(tuple);
            }
        }
        for waiting in &mut self.waiting {
            match waiting.key.tuple(columns, cells) {
                None => waiting.count.blank += 1,
                Some(tuple) => {
                    budget.take()?;
                    waiting.tuples.push(tuple);
                }
            }
        }
        Ok(())
    }
}

/// Counts the cells of one subject row that the `preserve` columns keep,
/// as they would be kept: as read, missing tokens out. A cleaning step never
/// reaches a kept cell, so it does not hide one from the rule either.
fn count_personal(preserved: &mut [(usize, PersonalCount)], columns: &[Column], cells: &[String]) {
    for (position, count) in preserved {
        let Some(index) = position.checked_sub(1) else {
            continue;
        };
        if let (Some(column), Some(cell)) = (columns.get(index), cells.get(index))
            && let Some(value) = filled(column, cell)
        {
            count.add(value);
        }
    }
}

/// Counts one subject row, checking it only when the recipe is complete;
/// returns whether the description checks accepted it.
fn observe(
    report: &mut Rehearsal,
    row: u64,
    columns: &[Column],
    cells: &[String],
    mapping: Option<&DescriptionMapping>,
) -> bool {
    let lists: Vec<Vec<String>> = columns
        .iter()
        .zip(cells)
        .map(|(column, cell)| values(column, cell))
        .collect();
    if lists.iter().all(Vec::is_empty) {
        report.blank += 1;
        return false;
    }
    let Some(mapping) = mapping else {
        return false;
    };
    let accepted = mapping.accepts_values(lists.iter().map(Vec::as_slice));
    if accepted {
        report.valid += 1;
    } else {
        report.invalid += 1;
        report.first_invalid.get_or_insert(row);
    }
    accepted
}
