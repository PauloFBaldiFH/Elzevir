// SPDX-License-Identifier: GPL-3.0-or-later
//! The rules of what the library expects of a record
//! (docs/specs/catalog/quality-rules.md). The database keeps which records miss each one;
//! this module says how the set is changed and read.

use std::collections::BTreeMap;

use elzevir_domain::catalog::{InstanceId, WorkId};
use elzevir_domain::quality::QualityRule;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::staff::StaffId;

/// One rule in force.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleInForce {
    /// The rule.
    pub rule: QualityRule,
    /// Whether it is for every record; if not, only record templates ask for it, of the
    /// records they are for (record-templates.md, item 9a).
    pub for_all: bool,
    /// How many records miss it, of the ones read so far.
    pub missing: u64,
    /// Whether every record was read for it (item 8).
    pub measured: bool,
}

/// The rules in force.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct QualityRules {
    /// The rules, in a stable order.
    pub rules: Vec<RuleInForce>,
    /// How many records miss at least one.
    pub incomplete: u64,
    /// The version, for an edit.
    pub row_version: i64,
}

/// What a set of rules would find now (item 13).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct QualityPreview {
    /// Records in the catalog.
    pub records: u64,
    /// Records that would miss at least one rule.
    pub incomplete: u64,
    /// How many records would miss each rule, in the order given.
    pub missing: Vec<u64>,
}

/// The records that miss a rule in force, or any of them (items 19 to 21).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Incomplete {
    /// The records, by their number.
    pub instances: Vec<InstanceId>,
    /// Whether the rules asked about read every record.
    pub measured: bool,
}

/// The effect of an order, a gift or an exchange that brought the first copy the library has
/// of a record (item 27).
pub const FIRST_COPY_RECEIVED: &str = "acquisitions.first_copy_received";

/// The effect of undoing all that was received of a record (item 27).
pub const FIRST_COPY_RETURNED: &str = "acquisitions.first_copy_returned";

/// What [`FIRST_COPY_RECEIVED`] and [`FIRST_COPY_RETURNED`] carry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FirstCopy {
    /// The record.
    pub instance: InstanceId,
    /// The day it was received; none when the receipt was undone.
    pub received_on: Option<Date>,
}

/// Titles on one page of the list of titles received (item 25).
pub const TITLES_PER_PAGE: usize = 50;

/// A title received that waits for cataloging (item 25).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TitleToCatalog {
    /// The record.
    pub instance: InstanceId,
    /// Its Work, whose family the catalog opens.
    pub work: WorkId,
    /// The Instance's title.
    pub title: String,
    /// The day the first copy was received.
    pub received_on: Date,
    /// What it misses of what the library expects, in a stable order.
    pub missing: Vec<QualityRule>,
}

/// One page of the titles received that wait for cataloging.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TitlesToCatalog {
    /// The page's titles, the one that waits longest first.
    pub titles: Vec<TitleToCatalog>,
    /// The titles of every page.
    pub total: u64,
    /// The page shown, from 1: the last one when the page asked for is past the end.
    pub page: usize,
}

/// A change to the rules or to their marks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum QualityRulesCommand {
    /// Replaces the whole set; a rule given twice is kept once (item 11).
    Save {
        /// The rules.
        rules: Vec<QualityRule>,
        /// The version the person read.
        row_version: i64,
    },
    /// Reads the next slice of the catalog for the rules that did not read it whole
    /// (item 8). The server sends it.
    Measure,
}

impl QualityRulesCommand {
    /// The kind recorded in `audit_log`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Save { .. } => "quality_rules.save",
            Self::Measure => "quality_rules.measure",
        }
    }
}

/// Why a change to the rules was refused. Nothing was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum QualityRulesRefusal {
    /// Someone saved the rules since they were read.
    #[error("the quality rules changed meanwhile")]
    Stale,
}

/// The rules could not be read or changed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum QualityRulesError {
    /// The change was refused.
    #[error(transparent)]
    Refused(#[from] QualityRulesRefusal),
    /// The account may not change the rules.
    #[error("not permitted")]
    Denied,
    /// The writer queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("quality rules unavailable: {0}")]
    Unavailable(String),
}

/// Port: the rules, read and changed. The store implements it.
pub trait QualityRulesStore: Send + Sync {
    /// The rules in force, with how many records miss each.
    ///
    /// # Errors
    ///
    /// [`QualityRulesError::Unavailable`] when storage fails.
    fn quality_rules(&self) -> Result<QualityRules, QualityRulesError>;

    /// The records that miss `rule`, or any rule in force without one; `None` when the
    /// library does not expect it, or expects nothing (item 21).
    ///
    /// # Errors
    ///
    /// [`QualityRulesError::Unavailable`] when storage fails.
    fn incomplete(
        &self,
        rule: Option<&QualityRule>,
    ) -> Result<Option<Incomplete>, QualityRulesError>;

    /// The rules each of `instances` misses, in a stable order; a record that misses
    /// nothing is left out (item 16).
    ///
    /// # Errors
    ///
    /// [`QualityRulesError::Unavailable`] when storage fails.
    fn missing_of(
        &self,
        instances: &[InstanceId],
    ) -> Result<BTreeMap<InstanceId, Vec<QualityRule>>, QualityRulesError>;

    /// The page `page`, from 1, of the titles received that wait for cataloging (items 24
    /// to 26).
    ///
    /// # Errors
    ///
    /// [`QualityRulesError::Unavailable`] when storage fails.
    fn titles_to_catalog(&self, page: usize) -> Result<TitlesToCatalog, QualityRulesError>;

    /// The page `page`, from 1, of the minimal records of the desk that wait for a cataloger
    /// (docs/specs/circulation/desk-record.md, item 14).
    ///
    /// # Errors
    ///
    /// [`QualityRulesError::Unavailable`] when storage fails.
    fn desk_records(
        &self,
        page: usize,
    ) -> Result<crate::desk_record::WaitingDeskRecords, QualityRulesError>;

    /// What `rules` would find now, read as saving them reads, without saving them.
    ///
    /// # Errors
    ///
    /// [`QualityRulesError::Unavailable`] when storage fails.
    fn quality_preview(&self, rules: &[QualityRule]) -> Result<QualityPreview, QualityRulesError>;

    /// Saves `rules` as `actor`, waiting for the writer.
    ///
    /// # Errors
    ///
    /// [`QualityRulesError`] when it is refused or storage fails.
    fn save_quality_rules(
        &self,
        actor: StaffId,
        rules: Vec<QualityRule>,
        row_version: i64,
    ) -> Result<(), QualityRulesError>;
}
