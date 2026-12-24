// SPDX-License-Identifier: GPL-3.0-or-later
//! Structural evidence over decoded rows from one source set. No role binding.
use super::{MAX_TABLE_COLUMNS, MAX_TABLE_ROWS};
use crate::import::relations::Cardinality;
use serde::Serialize;
use std::collections::{BTreeMap, btree_map::Entry};

mod composite;
pub mod mapping;
pub mod pass;
mod paths;
pub mod roles;
mod tuples;
pub use composite::{Path, discover};

const MAX_PAIRS: usize = 2_048;
const MAX_LOOKUPS: usize = 4_000_000;
const MAX_LOOKUP_BYTES: usize = 256 * 1024 * 1024;

/// Every comparison, including those with no common values.
#[derive(Serialize)]
pub struct Inventory {
    /// Structural rules and budgets.
    pub version: u8,
    /// Ordered by child column, parent member and parent column.
    pub pairs: Vec<Pair>,
    /// Two-step witnesses in version 2.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paths: Option<Vec<Path>>,
    /// What version 3 covered and how it treats blanks.
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    pub coverage: Option<Coverage>,
}

/// Coverage of a version 3 inventory (ADR 0014, decisions 4 and 5).
#[derive(Serialize)]
pub struct Coverage {
    /// Every member was compared. When false, no pair is a `candidate`.
    pub complete: bool,
    /// Members left out, in reading order, with the budget that left them out.
    pub dropped: Vec<Dropped>,
    /// How missing or whitespace-only cells compare.
    pub nulls: Nulls,
    /// The definition of the frequency weights, [`WEIGHTS`].
    pub weights: &'static str,
    /// The definition of the orphan bands, [`ORPHANS`] (ADR 0022).
    pub orphans: &'static str,
}

/// Version of the frequency weight definition: constants
/// [`MIN_WEIGHT`], [`MAX_VALUE_WEIGHT`] and [`TIE_BREAK_PERCENT`], the
/// formula in [`value_weight`] and the coverage tie-break in
/// [`Pair::tie_break`] (ADR 0037). Any change to them is a new version.
pub const WEIGHTS: &str = "keys-2";
/// Centibits a pair needs before its values can be more than a coincidence.
pub const MIN_WEIGHT: u64 = 600;
/// Most centibits one distinct value adds.
pub const MAX_VALUE_WEIGHT: u64 = 2_000;
/// Share of its parent's distinct values a competing many-to-one child must
/// use to win the coverage tie-break, while every other competing parent
/// has at most half of that share (ADR 0037, rule 1).
pub const TIE_BREAK_PERCENT: u64 = 90;

/// Version of the orphan band definition (ADR 0022, option C): constants
/// [`ORPHAN_REVIEW_PERCENT`], [`ORPHAN_REFUSED_PERCENT`] and
/// [`ORPHAN_MIN_MATCHED`] and the rules in [`Pair::band`]. Any change to
/// them is a new version.
pub const ORPHANS: &str = "orphans-1";
/// Highest orphan share, of rows and of distinct values, a pair may have
/// and still be proposed for review.
pub const ORPHAN_REVIEW_PERCENT: u64 = 5;
/// Orphan share of the child's nonblank rows from which a pair is
/// incompatible: one row in five without a parent.
pub const ORPHAN_REFUSED_PERCENT: u64 = 20;
/// Matched rows a pair with orphans needs before it can be proposed: below
/// it a 5% share is two or three rows, which chance can give.
pub const ORPHAN_MIN_MATCHED: u64 = 50;

/// How far a pair's orphans go (ADR 0022). The review band needs both the
/// row share and the distinct value share; the refused band reads the row
/// share.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Band {
    /// No orphan.
    Clean,
    /// Both shares at most [`ORPHAN_REVIEW_PERCENT`].
    Review,
    /// Outside the review band, with a row share below
    /// [`ORPHAN_REFUSED_PERCENT`].
    Wide,
    /// A row share at [`ORPHAN_REFUSED_PERCENT`] or more.
    Refused,
}

impl Band {
    /// Whether a longer tuple may grow from, or be proposed over, a tuple
    /// in this band.
    #[must_use]
    pub fn reviewable(self) -> bool {
        matches!(self, Self::Clean | Self::Review)
    }
}

/// One member that a budget left out of the comparison.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct Dropped {
    /// One-based member in the same manifest.
    pub member: usize,
    /// Columns of that member, none of which was compared.
    pub columns: usize,
    /// The budget that was reached.
    pub budget: Budget,
}

/// A named budget of one-pass key discovery.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Budget {
    /// Bytes this inspection may spill to scratch storage.
    Spill,
    /// Child and parent column pairs compared.
    Pairs,
    /// Memory, row visits and comparisons for composite keys. Only the
    /// member's tuples are left out; its single columns stand.
    Tuples,
}

/// Null semantics of an inventory.
#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Nulls {
    /// A blank cell equals nothing, another blank included.
    NeverEqual,
}

/// Column coordinates and coverage without its label or values.
#[derive(Clone, Copy, Serialize)]
pub struct Column {
    /// One-based member in the same manifest.
    pub member: usize,
    /// One-based column.
    pub column: usize,
    /// Second position for a tuple, in comparison order.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub second: Option<usize>,
    /// Third position for a tuple of three or four columns.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub third: Option<usize>,
    /// Fourth position for a tuple of four columns.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fourth: Option<usize>,
    /// Logical data rows.
    pub rows: u64,
    /// Missing or whitespace-only cells.
    pub blank: u64,
    /// Blank tuples with some but not all components missing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub partial: Option<u64>,
    /// Different nonblank spellings.
    pub distinct: u64,
    /// All nonblank values look like numeric IDs.
    pub numeric_only: bool,
}

/// Structural support only. No outcome authorizes a write.
#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Assessment {
    /// No overlapping values.
    Unmapped,
    /// The proposed key or reference fails a constraint.
    Incompatible,
    /// Too little evidence, a possible coincidence or competing parents.
    Ambiguous,
    /// Consistent many-to-one pattern for manual review.
    Candidate,
    /// A candidate except for orphans within the review band (ADR 0022).
    /// Never preselected and never a step of a path or a junction.
    CandidateWithOrphans,
}

/// Child rows partition into blanks, unique matches, orphans and multiple matches.
#[derive(Serialize)]
pub struct Pair {
    /// Potential foreign key.
    pub child: Column,
    /// Potential referenced key.
    pub parent: Column,
    /// Rows referencing exactly one parent.
    pub matched: u64,
    /// Rows with no parent for their nonblank value.
    pub orphans: u64,
    /// Distinct nonblank child values with no parent.
    pub orphan_values: u64,
    /// Rows referencing multiple parents.
    pub multiple: u64,
    /// First matching logical row numbers (child, parent), counting headers as one.
    pub first_match: Option<(u64, u64)>,
    /// First orphan child row.
    pub first_orphan: Option<u64>,
    /// First child row with an ambiguous parent.
    pub first_multiple: Option<u64>,
    /// Observed multiplicity for references to a complete, unique parent key.
    pub cardinality: Option<Cardinality>,
    /// Frequency weight of the shared values in centibits (version 3).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weight: Option<u64>,
    /// Another column also contains every nonblank child value.
    pub competing: bool,
    /// The coverage tie-break this pair won, which keeps it from competing
    /// (definition `keys-2`, version 3 only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub share: Option<Share>,
    /// Decision after considering the entire set.
    pub assessment: Assessment,
    /// A shorter tuple inside this one is outside the review band, so its
    /// orphans cannot make it a proposal (ADR 0022, composite keys).
    #[serde(skip)]
    pub shorter_outside_review: bool,
}

/// How a competing many-to-one pair won the coverage tie-break (ADR 0037):
/// the parent's distinct values the child uses, beside those of the
/// competing parent with the largest share.
#[derive(Clone, Copy, Serialize)]
pub struct Share {
    /// Distinct parent values the child uses.
    pub used: u64,
    /// Distinct values of the parent key.
    pub distinct: u64,
    /// Distinct values of the runner-up parent the child uses.
    pub runner_up_used: u64,
    /// Distinct values of the runner-up parent key.
    pub runner_up_distinct: u64,
}

/// Value-free failures invalidate the entire comparison.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Unknown child or no peers.
    #[error("select a child in a set of at least two tables")]
    Selection,
    /// The table could not be read completely at its original width.
    #[error("invalid table at member {0}, row {1}")]
    Table(usize, u64),
    /// The analysis exceeded a fixed resource limit.
    #[error("key comparison budget exceeded")]
    Budget,
    /// Temporary bucket storage failed or returned unreadable bytes.
    #[error("key comparison scratch storage failed")]
    Scratch,
}

struct Occurrences {
    first: u64,
    count: u64,
}

impl Column {
    fn new(member: usize, column: usize, second: Option<usize>) -> Self {
        Self {
            member,
            column,
            second,
            third: None,
            fourth: None,
            rows: 0,
            blank: 0,
            partial: second.map(|_| 0),
            distinct: 0,
            numeric_only: true,
        }
    }

    /// One-based positions of every component, in comparison order.
    pub fn components(&self) -> impl Iterator<Item = usize> {
        [Some(self.column), self.second, self.third, self.fourth]
            .into_iter()
            .flatten()
    }

    fn positions(&self) -> (usize, Option<usize>, Option<usize>, Option<usize>) {
        (self.column, self.second, self.third, self.fourth)
    }
}

fn integer(value: &str) -> bool {
    let text = value.trim();
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    !digits.is_empty() && digits.chars().all(char::is_numeric)
}

struct Index<K = Box<str>> {
    profile: Column,
    values: BTreeMap<K, Occurrences>,
    bytes: usize,
}

fn index<E>(
    member: usize,
    rows: impl IntoIterator<Item = Result<Vec<String>, E>>,
) -> Result<Vec<Index>, Error> {
    let mut rows = rows.into_iter();
    let Some(Ok(header)) = rows.next() else {
        return Err(Error::Table(member, 1));
    };
    let width = header.len();
    if width == 0 || width > MAX_TABLE_COLUMNS {
        return Err(Error::Table(member, 1));
    }
    let mut fields: Vec<_> = (1..=width)
        .map(|column| Index {
            profile: Column::new(member, column, None),
            values: BTreeMap::new(),
            bytes: 0,
        })
        .collect();
    let (mut entries, mut bytes) = (0, 0);
    for (number, row) in (2..).zip(rows) {
        let row = row.map_err(|_| Error::Table(member, number))?;
        if number > MAX_TABLE_ROWS || row.len() != width {
            return Err(Error::Table(member, number));
        }
        for (field, value) in fields.iter_mut().zip(row) {
            let profile = &mut field.profile;
            profile.rows += 1;
            if value.trim().is_empty() {
                profile.blank += 1;
                continue;
            }
            match field.values.entry(value.into_boxed_str()) {
                Entry::Occupied(mut entry) => entry.get_mut().count += 1,
                Entry::Vacant(entry) => {
                    entries += 1;
                    bytes += entry.key().len();
                    if entries > 400_000 || bytes > 48 * 1024 * 1024 {
                        return Err(Error::Budget);
                    }
                    field.bytes += entry.key().len();
                    profile.distinct += 1;
                    profile.numeric_only &= integer(entry.key());
                    entry.insert(Occurrences {
                        first: number,
                        count: 1,
                    });
                }
            }
        }
    }
    Ok(fields)
}

fn earliest<T: Ord>(slot: &mut Option<T>, value: T) {
    if slot.as_ref().is_none_or(|old| &value < old) {
        *slot = Some(value);
    }
}

impl Pair {
    fn compare<K: Ord>(child: &Index<K>, parent: &Index<K>) -> Self {
        let mut pair = Self {
            child: child.profile,
            parent: parent.profile,
            matched: 0,
            orphans: 0,
            orphan_values: 0,
            multiple: 0,
            first_match: None,
            first_orphan: None,
            first_multiple: None,
            cardinality: None,
            weight: None,
            competing: false,
            share: None,
            assessment: Assessment::Unmapped,
            shorter_outside_review: false,
        };
        for (key, rows) in &child.values {
            match parent.values.get(key) {
                None => {
                    pair.orphans += rows.count;
                    pair.orphan_values += 1;
                    earliest(&mut pair.first_orphan, rows.first);
                }
                Some(target) if target.count == 1 => {
                    pair.matched += rows.count;
                    earliest(&mut pair.first_match, (rows.first, target.first));
                }
                Some(_) => {
                    pair.multiple += rows.count;
                    earliest(&mut pair.first_multiple, rows.first);
                }
            }
        }
        pair
    }

    fn covers(&self) -> bool {
        self.orphans == 0 && self.child.distinct > 0
    }

    /// Covers the child up to orphans in the review band.
    pub(super) fn covers_for_review(&self) -> bool {
        self.child.distinct > 0 && self.band().reviewable()
    }

    /// The orphan band (ADR 0022): both shares within the review band, or
    /// the row share against the refused band.
    #[must_use]
    pub fn band(&self) -> Band {
        let nonblank = self.child.rows.saturating_sub(self.child.blank);
        let rows = (self.orphans, nonblank);
        let values = (self.orphan_values, self.child.distinct);
        let at_most = |(part, whole): (u64, u64), percent: u64| {
            u128::from(part) * 100 <= u128::from(whole) * u128::from(percent)
        };
        if self.orphans == 0 {
            Band::Clean
        } else if at_most(rows, ORPHAN_REVIEW_PERCENT) && at_most(values, ORPHAN_REVIEW_PERCENT) {
            Band::Review
        } else if u128::from(rows.0) * 100 < u128::from(rows.1) * u128::from(ORPHAN_REFUSED_PERCENT)
        {
            Band::Wide
        } else {
            Band::Refused
        }
    }

    /// Could reach `candidate_with_orphans`: in the review band, with a
    /// complete unique parent key. Such pairs compete with each other and
    /// with clean covers (ADR 0022, competition).
    fn rival_for_review(&self) -> bool {
        self.covers() || (self.covers_for_review() && self.parent.distinct == self.parent.rows)
    }

    /// `clean` counts the child's covers without orphans, `rivals` those
    /// that a pair in the review band competes with (ADR 0022, competition).
    fn assess(&mut self, clean: usize, rivals: usize) {
        if self.matched + self.multiple == 0 {
            return;
        }
        let band = self.band();
        self.competing = self.share.is_none()
            && match band {
                Band::Clean => self.covers() && clean > 1,
                Band::Review => self.rival_for_review() && rivals > 1,
                Band::Wide | Band::Refused => false,
            };
        if band == Band::Refused || self.parent.distinct != self.parent.rows {
            self.assessment = Assessment::Incompatible;
            return;
        }
        let matched_values = self.child.distinct.saturating_sub(self.orphan_values);
        let repeated = matched_values < self.matched;
        self.cardinality = Some(if repeated {
            Cardinality::ManyToOne
        } else {
            Cardinality::OneToOne
        });
        let weak = self.competing
            || !repeated
            || self.child.blank > 0
            || self.child.distinct < 3
            || self.coincidental();
        self.assessment = match band {
            Band::Clean if !weak => Assessment::Candidate,
            Band::Review
                if !weak && !self.shorter_outside_review && self.matched >= ORPHAN_MIN_MATCHED =>
            {
                Assessment::CandidateWithOrphans
            }
            _ => Assessment::Ambiguous,
        };
    }
}

/// Compare one child against every other table, opening each member once.
/// The adapter bounds decoded cells and bytes and verifies the source set.
/// # Errors
/// Refuses an invalid selection, incomplete or ragged input and exhausted budgets.
pub fn analyze<R, E, F>(
    child: usize,
    members: usize,
    mut open: impl FnMut(usize) -> Result<R, F>,
) -> Result<Inventory, Error>
where
    R: IntoIterator<Item = Result<Vec<String>, E>>,
{
    if members < 2 || !(1..=members).contains(&child) {
        return Err(Error::Selection);
    }
    let mut read = |n| index(n, open(n).map_err(|_| Error::Table(n, 1))?);
    let fields = read(child)?;
    let mut pairs = Vec::new();
    let (mut lookups, mut bytes) = (0, 0);
    for member in (1..=members).filter(|n| *n != child) {
        let parents = read(member)?;
        for field in &fields {
            for parent in &parents {
                lookups += field.values.len();
                bytes += field.bytes;
                if pairs.len() >= MAX_PAIRS || lookups > MAX_LOOKUPS || bytes > MAX_LOOKUP_BYTES {
                    return Err(Error::Budget);
                }
                pairs.push(Pair::compare(field, parent));
            }
        }
    }
    assess(&mut pairs);
    Ok(Inventory {
        version: 1,
        pairs,
        paths: None,
        coverage: None,
    })
}

impl Pair {
    /// Whether the shared values could be a coincidence: a weight below
    /// [`MIN_WEIGHT`] in version 3, numeric values in versions 1 and 2.
    fn coincidental(&self) -> bool {
        self.weight
            .map_or(self.child.numeric_only, |weight| weight < MIN_WEIGHT)
    }
}

/// Weight of one distinct child value that the parent column holds:
/// log2((others + 2) / (holding + 1)) in centibits, at most
/// [`MAX_VALUE_WEIGHT`], where `holding` counts the cells holding the value
/// and `others` all nonblank cells, both outside the two compared columns.
fn value_weight(others: u64, holding: u64) -> u64 {
    centibits(others.saturating_add(2), holding.saturating_add(1)).min(MAX_VALUE_WEIGHT)
}

/// `⌊100 · log2(numerator / denominator)⌋` with integers only, so every
/// platform gives the same result; 0 when the ratio is below one.
fn centibits(numerator: u64, denominator: u64) -> u64 {
    const POINT: u32 = 62;
    const FRACTION_BITS: u32 = 24;
    if denominator == 0 || numerator <= denominator {
        return 0;
    }
    let (numerator, denominator) = (u128::from(numerator), u128::from(denominator));
    let mut whole = 0_u64;
    while denominator << (whole + 1) <= numerator {
        whole += 1;
    }
    // The ratio over 2^whole, in [1, 2), as a fixed-point number.
    let mut x = (numerator << POINT) / (denominator << whole);
    let mut fraction = 0_u64;
    for _ in 0..FRACTION_BITS {
        x = (x * x) >> POINT;
        fraction <<= 1;
        if x >= 2 << POINT {
            x >>= 1;
            fraction |= 1;
        }
    }
    whole * 100 + ((fraction * 100) >> FRACTION_BITS)
}

fn assess(pairs: &mut [Pair]) {
    assess_with(pairs, false);
}

/// Assess as version 3 does, with the coverage tie-break of `keys-2`.
pub(super) fn assess_by_coverage(pairs: &mut [Pair]) {
    assess_with(pairs, true);
}

fn assess_with(pairs: &mut [Pair], by_coverage: bool) {
    // A late alternative can veto the first pair, even on a different table.
    pairs.sort_by_key(|p| p.child.positions());
    for group in pairs.chunk_by_mut(|a, b| a.child.positions() == b.child.positions()) {
        let clean = group.iter().filter(|p| p.covers()).count();
        let rivals = group.iter().filter(|p| p.rival_for_review()).count();
        if by_coverage {
            let shares: Vec<_> = group
                .iter()
                .map(|pair| pair.tie_break(group, clean, rivals))
                .collect();
            for (pair, share) in group.iter_mut().zip(shares) {
                pair.share = share;
            }
        }
        for pair in group {
            pair.assess(clean, rivals);
        }
    }
}

impl Pair {
    /// Distinct child values the parent holds.
    fn used(&self) -> u64 {
        self.child.distinct.saturating_sub(self.orphan_values)
    }

    /// The coverage tie-break (ADR 0037, rule 1): a single-column child
    /// whose nonblank values repeat, competing for two parents or more,
    /// wins when it uses at least [`TIE_BREAK_PERCENT`] of this parent's
    /// distinct values and every rival parent's share is at most half of
    /// it. Rivals are competing pairs with a unique parent key. Shares are
    /// compared with integers. Values alone decide.
    fn tie_break(&self, group: &[Pair], clean: usize, rivals: usize) -> Option<Share> {
        let nonblank = self.child.rows.saturating_sub(self.child.blank);
        if self.child.second.is_some() || nonblank <= self.child.distinct {
            return None;
        }
        let rival: fn(&Pair) -> bool = match self.band() {
            Band::Clean if self.covers() && clean > 1 => Pair::covers,
            Band::Review if self.rival_for_review() && rivals > 1 => Pair::rival_for_review,
            _ => return None,
        };
        let (used, distinct) = (u128::from(self.used()), u128::from(self.parent.distinct));
        if distinct == 0 || used * 100 < distinct * u128::from(TIE_BREAK_PERCENT) {
            return None;
        }
        // A column with repeated values cannot be referenced, so it is no
        // parent to win against, whatever it covers.
        let unique = |pair: &Pair| pair.parent.distinct == pair.parent.rows;
        if !unique(self) {
            return None;
        }
        let mut runner_up: Option<&Pair> = None;
        for other in group
            .iter()
            .filter(|o| !std::ptr::eq(*o, self) && rival(o) && unique(o))
        {
            let (other_used, other_distinct) =
                (u128::from(other.used()), u128::from(other.parent.distinct));
            // Over half of this share: no margin, the pair keeps competing.
            if other_used * 2 * distinct > used * other_distinct {
                return None;
            }
            if runner_up.is_none_or(|best| {
                other_used * u128::from(best.parent.distinct)
                    > u128::from(best.used()) * other_distinct
            }) {
                runner_up = Some(other);
            }
        }
        let runner_up = runner_up?;
        Some(Share {
            used: self.used(),
            distinct: self.parent.distinct,
            runner_up_used: runner_up.used(),
            runner_up_distinct: runner_up.parent.distinct,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{centibits, value_weight};

    #[test]
    fn centibits_are_exact_integers() {
        for (numerator, denominator, expected) in [
            (1, 1, 0),
            (1, 2, 0),
            (2, 1, 100),
            (3, 1, 158),
            (4, 1, 200),
            (5, 1, 232),
            (14, 5, 148),
            (1_000, 1, 996),
            (1 << 40, 1, 4_000),
            (u64::MAX, 1, 6_399),
            (7, 0, 0),
        ] {
            assert_eq!(
                centibits(numerator, denominator),
                expected,
                "{numerator}/{denominator}"
            );
        }
    }

    #[test]
    fn a_value_weighs_less_the_more_cells_hold_it_and_at_most_twenty_bits() {
        assert_eq!(value_weight(0, 0), 100);
        assert_eq!(value_weight(12, 4), 148);
        assert!(value_weight(1_000, 0) > value_weight(1_000, 9));
        assert_eq!(value_weight(u64::MAX, 0), 2_000);
    }
}
