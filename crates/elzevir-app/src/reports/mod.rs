// SPDX-License-Identifier: GPL-3.0-or-later
//! Fixed reports, each also as CSV (docs/specs/operations/reports.md).

pub mod address;
pub mod behind;
pub mod catalog;
pub mod compiler;
mod conversion;
pub mod definition;
pub mod delivery;
pub mod explanation;
pub mod file;
pub mod guided;
pub mod institution;
pub mod kept;
pub mod model;
pub mod panel;
pub mod projections;
pub mod questions;
pub mod ready;
pub use conversion::{ConversionDiagnostic, ConversionError, SqlPosition};
pub mod run;
pub mod schedule;
pub mod spreadsheet;
pub mod sql;
pub mod studio;

use elzevir_domain::acquisitions::gift::GiftKind;
use elzevir_domain::catalog::{BranchId, Money};
use jiff::civil::{Date, DateTime};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use crate::gifts::{CopyCounts, GiftEntryId};
use crate::material::ContentKind;

/// Comparison text for guided requests and private title searches.
/// Keep punctuation literal and retain the original input for display.
#[must_use]
pub fn search_text(text: &str) -> String {
    let folded: String = text
        .nfd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .collect();
    folded.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// One entry without a purchase, for the report of entries (item 9e). It names no donor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GiftLine {
    /// Which entry.
    pub entry: GiftEntryId,
    /// A gift or an exchange.
    pub kind: GiftKind,
    /// The day it came.
    pub received_on: Date,
    /// The branch that received it.
    pub branch: String,
    /// Its copies, by what became of them.
    pub copies: CopyCounts,
}

/// The days a report counts, both included (item 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Period {
    /// The first day.
    pub from: Date,
    /// The last day.
    pub to: Date,
}

impl Period {
    /// The period from `from` to `to`; `None` when it ends before it starts.
    #[must_use]
    pub fn new(from: Date, to: Date) -> Option<Self> {
        (from <= to).then_some(Self { from, to })
    }

    /// The Studio circulation report covers at most 366 inclusive calendar days.
    #[must_use]
    pub fn fits_studio_circulation(self) -> bool {
        use jiff::ToSpan;
        self.from.year() > 0
            && self.from <= self.to
            && self.to <= self.from.saturating_add(365.days())
    }
}

/// How the money of a line of the report of payments came or went (item 9b).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MoneyLine {
    /// Payments received in the method of this name.
    Received(String),
    /// Payments whose method was not stated.
    NotStated,
    /// Refunds handed to the patron.
    HandedBack,
}

/// The payments of one branch in one method, or what it handed back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaymentsLine {
    /// The branch's name; none for an entry without one.
    pub branch: Option<String>,
    /// Which money.
    pub what: MoneyLine,
    /// How many entries.
    pub entries: u64,
    /// How much, always positive.
    pub amount: Money,
}

/// Event counts at one branch, optionally broken down by category.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CirculationLine {
    /// Checked against the current assignments before delivering a Studio comparison.
    pub branch_id: BranchId,
    /// The branch's name.
    pub branch: String,
    /// Category name when known and grouped by category.
    pub category: Option<String>,
    /// Loans issued at the branch in the period.
    pub checkouts: u64,
    /// Loans returned at the branch in the period.
    pub returns: u64,
    /// In-house uses recorded at the branch in the period, without a patron, so under no
    /// category (item 4a).
    pub local_uses: u64,
}

/// One line of the collection report: a Dewey main class and a kind of content (item 5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectionLine {
    /// The hundreds of the class (0 to 900); `None` for a call number without one.
    pub class: Option<u16>,
    /// The content of the Item's Instance, when its description gives it.
    pub content: Option<ContentKind>,
    /// Items, withdrawn ones left out.
    pub items: u64,
}

/// Studio branch selection. Both choices require explicit assignments.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BranchScope {
    /// One assigned branch.
    One(BranchId),
    /// Compare all currently assigned branches.
    Assigned,
}

/// The unit counted in a patron population report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PatronGroup {
    /// Current category within the home branch.
    Category(String),
    /// All categories at one home branch. The ID is for checking access before delivery.
    Home(BranchId),
}

/// One line of the patrons report (item 8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatronsLine {
    /// The home branch's name.
    pub branch: String,
    /// Category detail or home branch total.
    pub group: PatronGroup,
    /// Patrons, anonymized ones left out.
    pub patrons: u64,
    /// Of those, the ones who borrowed on the day asked or after it.
    pub active: u64,
}

/// Runtime parameters for assigned-branch reports, never persisted with a definition.
#[derive(Clone, Copy)]
pub enum BranchQuery {
    /// Events in the selected period.
    Circulation(Period),
    /// Current patrons who borrowed since this local date.
    Patrons(Date),
}

/// Each comparison must include every assigned branch once in name and ID order.
pub trait BranchTotal: Sized + 'static {
    /// Source and measure order for the disposable database.
    const SOURCE: catalog::BranchSource;
    /// The same count accessors as the fixed report.
    const MEASURES: &'static [catalog::CountMeasure<Self>];
    /// Category rows are ineligible for branch comparisons.
    fn branch(&self) -> Option<(BranchId, &str)>;

    /// Reject changed assignments or labels before delivery.
    #[must_use]
    fn matches_assignments(rows: &[Self], current: &[(BranchId, String)]) -> bool {
        !current.is_empty()
            && rows
                .iter()
                .map(Self::branch)
                .eq(current.iter().map(|(id, name)| Some((*id, name.as_str()))))
    }
}

impl BranchTotal for CirculationLine {
    const SOURCE: catalog::BranchSource = catalog::BranchSource::Circulation;
    const MEASURES: &'static [catalog::CountMeasure<Self>] = &catalog::BRANCH_CIRCULATION_MEASURES;

    fn branch(&self) -> Option<(BranchId, &str)> {
        self.category
            .is_none()
            .then_some((self.branch_id, &self.branch))
    }
}

impl BranchTotal for PatronsLine {
    const SOURCE: catalog::BranchSource = catalog::BranchSource::Patrons;
    const MEASURES: &'static [catalog::CountMeasure<Self>] = &catalog::PATRON_MEASURES;

    fn branch(&self) -> Option<(BranchId, &str)> {
        match self.group {
            PatronGroup::Home(id) => Some((id, &self.branch)),
            PatronGroup::Category(_) => None,
        }
    }
}

/// One open checkout at an assigned lending branch.
pub struct OpenLoanLine {
    /// Issuing branch.
    pub branch: String,
    /// The Item's barcode, if it has one.
    pub barcode: Option<String>,
    /// The title of the Item's Instance.
    pub title: String,
    /// When the loan is due, on the library's clock.
    pub due: DateTime,
    /// Calendar days past the due date when the operator filters by date.
    pub days_overdue: Option<i64>,
}

/// A page of the open loans at the operator's assigned branches, the first due first.
#[derive(Default)]
pub struct OpenLoansPage {
    /// How many loans the whole list has.
    pub total: u64,
    /// The page's rows, at most [`OPEN_LOANS_PER_PAGE`].
    pub rows: Vec<OpenLoanLine>,
}

/// Rows a page of the open loans shows.
pub const OPEN_LOANS_PER_PAGE: usize = 50;

/// A page of a day's check-ins at the operator's assigned branches, the first returned first.
#[derive(Default)]
pub struct DailyReturnsPage {
    /// How many check-ins the whole day has.
    pub total: u64,
    /// The page's rows, at most [`RETURNS_PER_PAGE`].
    pub rows: Vec<ReturnLine>,
}

/// Rows a page of the daily returns shows.
pub const RETURNS_PER_PAGE: usize = 50;

/// A check-in at one of the operator's assigned receiving branches.
pub struct ReturnLine {
    /// Branch where the item was checked in.
    pub branch: String,
    /// The Item's barcode, if it has one and still exists.
    pub barcode: Option<String>,
    /// The title of the Item's Instance; `None` when the Item was deleted.
    pub title: Option<String>,
    /// When the loan ended, on the library's clock.
    pub returned_at: DateTime,
}

/// Why a report could not be read.
#[derive(Debug, thiserror::Error)]
#[error("the reports could not be read: {0}")]
pub struct ReportError(pub String);

/// Port: reading the reports. The store implements it from the read pool.
pub trait ReportReader:
    kept::KeptReports
    + address::ReportAddresses
    + schedule::ReportSchedules
    + delivery::ReportDeliveries
{
    /// One page of a block report with its total, both from one snapshot, as this operator
    /// may read it now.
    ///
    /// # Errors
    /// On a refusal, a run over [`run::DEADLINE`], or a storage failure.
    fn run_report(
        &self,
        operator: crate::staff::StaffId,
        asked: run::Asked<'_>,
    ) -> Result<run::ReportPage, run::RunError>;

    /// The numbers of the first `most` records a block report lists, as this operator may read
    /// them now, with how many there are, both from one snapshot. The report is one that
    /// [`definition::Checked::numbered`] gives.
    ///
    /// # Errors
    /// On a refusal, a run over [`run::DEADLINE`], or a storage failure.
    fn list_records(
        &self,
        operator: crate::staff::StaffId,
        numbered: compiler::Filled<'_>,
        most: u64,
    ) -> Result<run::Listed, run::RunError>;

    /// Every line of a block report in its order, as this operator may read it now, each given
    /// to `visit` until it breaks, after the values that are columns. All are of one instant,
    /// and none is kept. Gives their totals, when the report has them and nothing broke, and
    /// the names of the personal fields of a patron it read.
    ///
    /// # Errors
    /// On a refusal, a read over [`run::EXPORT_DEADLINE`], or a storage failure.
    fn visit_report(
        &self,
        operator: crate::staff::StaffId,
        filled: compiler::Filled<'_>,
        visit: &mut dyn FnMut(run::Piece) -> std::ops::ControlFlow<()>,
    ) -> Result<run::Visited, run::RunError>;

    /// What each of these lists of the library offers, by name
    /// (docs/specs/operations/reports.md, "Report questions", item 2).
    ///
    /// # Errors
    /// On a storage failure.
    fn list_choices(
        &self,
        lists: Vec<model::CodeList>,
    ) -> Result<Vec<Vec<(i64, String)>>, ReportError>;

    /// Direct charges of order lines and invoices for permitted funds in one budget. No
    /// result on revoked access.
    ///
    /// # Errors
    /// On storage failure or interruption.
    fn fund_orders(
        &self,
        operator: crate::staff::StaffId,
        budget: elzevir_domain::acquisitions::budget::BudgetId,
        prefix: &str,
        values: elzevir_domain::acquisitions::totals::FundValues,
    ) -> Result<Option<catalog::FundOrders>, ReportError>;

    /// Apply an editable projection to the complete set of eligible funds.
    ///
    /// # Errors
    /// On storage failure, invalid projection or interruption.
    fn fund_preview(
        &self,
        operator: crate::staff::StaffId,
        budget: elzevir_domain::acquisitions::budget::BudgetId,
        prefix: &str,
        values: elzevir_domain::acquisitions::totals::FundValues,
        definition: &studio::Definition,
        amount: elzevir_domain::acquisitions::amount::Amount,
    ) -> Result<Option<catalog::FundOrders<studio::Preview>>, ReportError>;

    /// The reports pinned to the manager's page, by name, whoever pinned them.
    ///
    /// # Errors
    /// On storage failure.
    fn pinned_reports(&self) -> Result<Vec<panel::Pinned>, ReportError>;

    /// The reports of the institution that the manager's page can show and does not show at
    /// their current revision, by name.
    ///
    /// # Errors
    /// On storage failure.
    fn reports_to_pin(&self) -> Result<Vec<panel::Offered>, ReportError>;

    /// The branches whose rows this operator reads in reports.
    ///
    /// # Errors
    /// On storage failure.
    fn granted_branches(
        &self,
        operator: crate::staff::StaffId,
    ) -> Result<Vec<BranchId>, ReportError>;

    /// Assigned circulation desks available to this Studio operator.
    ///
    /// # Errors
    /// On storage failure.
    fn circulation_branches(
        &self,
        operator: crate::staff::StaffId,
    ) -> Result<Vec<(BranchId, String)>, ReportError>;

    /// Current registrations and active patrons at assigned home branches.
    /// Returns no result if access is refused.
    ///
    /// # Errors
    /// On storage failure or interruption.
    fn patron_totals(
        &self,
        operator: crate::staff::StaffId,
        scope: BranchScope,
        since: Date,
    ) -> Result<Option<Vec<PatronsLine>>, ReportError>;

    /// One row per assigned desk, including those without activity.
    /// Returns no result for a refused request.
    ///
    /// # Errors
    /// On storage failure or interruption.
    fn circulation_by_branch(
        &self,
        operator: crate::staff::StaffId,
        period: Period,
    ) -> Result<Option<Vec<CirculationLine>>, ReportError>;

    /// Run validated blocks on the scoped branch comparison.
    ///
    /// # Errors
    /// On refusal, storage failure or interruption.
    fn branch_preview(
        &self,
        operator: crate::staff::StaffId,
        query: BranchQuery,
        definition: &studio::Definition,
        value: i64,
    ) -> Result<studio::Preview, studio::PreviewError>;

    /// Grouped totals for an authorized desk, or no result for a refused request.
    ///
    /// # Errors
    /// On storage failure or interruption.
    fn circulation_totals(
        &self,
        operator: crate::staff::StaffId,
        branch: BranchId,
        period: Period,
        grouping: catalog::CirculationGrouping,
    ) -> Result<Option<Vec<catalog::CirculationRow>>, ReportError>;

    /// Page `page` (from 1) of the open loans at the current operator's assigned branches,
    /// with the whole list's total; past the end, the total and no rows.
    ///
    /// # Errors
    /// On storage failure.
    fn open_loans(
        &self,
        operator: crate::staff::StaffId,
        page: usize,
        due_before: Option<Date>,
    ) -> Result<OpenLoansPage, ReportError>;

    /// Page `page` (from 1) of the check-ins on the given local day, with the whole day's
    /// total; past the end, the total and no rows.
    ///
    /// # Errors
    /// On storage failure.
    fn daily_returns(
        &self,
        operator: crate::staff::StaffId,
        day: Date,
        page: usize,
    ) -> Result<DailyReturnsPage, ReportError>;

    /// Records a prepared response before delivery.
    ///
    /// # Errors
    /// Returns a refusal on lost permissions or an error if recording failed.
    fn record_run(
        &self,
        operator: crate::staff::StaffId,
        run: studio::Run,
    ) -> Result<(), studio::PreviewError>;

    /// Latest twenty prepared Studio responses for this operator in UTC.
    ///
    /// # Errors
    /// On storage failure.
    fn recent_runs(
        &self,
        operator: crate::staff::StaffId,
        sql: bool,
    ) -> Result<Vec<studio::RecentRun>, ReportError>;

    /// Lists definitions belonging to this authenticated owner.
    ///
    /// # Errors
    /// On storage failure.
    fn library(
        &self,
        owner: crate::staff::StaffId,
        sql: bool,
    ) -> Result<studio::Library, ReportError>;

    /// The reports of the institution this account may open, by shelf and by title.
    ///
    /// # Errors
    /// On storage failure.
    fn institution_reports(
        &self,
        account: crate::staff::StaffId,
        sql: bool,
    ) -> Result<Vec<institution::InstitutionReport>, ReportError>;

    /// Every group of the reports of the institution, each followed by its subgroups.
    ///
    /// # Errors
    /// On storage failure.
    fn report_groups(&self) -> Result<Vec<institution::Group>, ReportError>;

    /// Accessible incoming definitions by ID, title and revision.
    ///
    /// # Errors
    /// Returns a storage error when the snapshot is unavailable.
    fn received(
        &self,
        recipient: crate::staff::StaffId,
    ) -> Result<Vec<(i64, String, i64)>, ReportError>;

    /// Opens a grant as a new draft without exposing owner history.
    ///
    /// # Errors
    /// Returns a storage error when the snapshot is unavailable.
    fn received_draft(
        &self,
        recipient: crate::staff::StaffId,
        id: i64,
        revision: i64,
    ) -> Result<Option<studio::Draft>, ReportError>;

    /// Reads a private definition at its current revision.
    ///
    /// # Errors
    /// On storage failure.
    fn draft(
        &self,
        owner: crate::staff::StaffId,
        id: i64,
        sql: bool,
    ) -> Result<Option<studio::Draft>, ReportError>;

    /// Opens revision history for a private report. No revision selects the current one.
    ///
    /// # Errors
    /// On storage failure.
    fn history(
        &self,
        owner: crate::staff::StaffId,
        id: i64,
        revision: Option<i64>,
        sql: bool,
    ) -> Result<Option<studio::History>, ReportError>;

    /// Whether a statement can run, whoever runs it: over a source of format version 1, or over
    /// the relations of the report model. Nothing is read.
    fn accepts_inventory_sql(&self, sql: &str) -> bool;

    /// Updates a preference on an accessible report without editing the definition.
    ///
    /// # Errors
    /// Refuses inaccessible reports and propagates writer failures.
    fn change_library(
        &self,
        owner: crate::staff::StaffId,
        report_id: i64,
        change: studio::LibraryChange,
    ) -> Result<(), studio::PreviewError>;

    /// Renames or removes a group of the reports of the institution.
    ///
    /// # Errors
    /// Refuses a group that is not there, a name that does not fit, and an account that does
    /// not open the Studio, and propagates writer failures.
    fn change_report_group(
        &self,
        by: crate::staff::StaffId,
        group: institution::GroupId,
        change: institution::GroupChange,
    ) -> Result<(), studio::PreviewError>;

    /// Saves a checked definition of the owner, or a revision of one of the institution,
    /// through the institution writer.
    ///
    /// # Errors
    /// On conflicts, access changes, invalid definitions or storage failure.
    fn save_draft(
        &self,
        owner: crate::staff::StaffId,
        draft: studio::Draft,
    ) -> Result<i64, studio::PreviewError>;

    /// Runs one statement on an isolated, bounded inventory projection.
    ///
    /// # Errors
    ///
    /// Refuses statements outside the analytical policy and reports snapshot failures.
    fn inventory_preview(
        &self,
        sql: &str,
        value: i64,
    ) -> Result<studio::Preview, studio::PreviewError>;

    /// Runs a statement over the relations of the report model, as `operator` may read them.
    ///
    /// # Errors
    ///
    /// When the account may not, when the statement is refused, or when it reads too much.
    fn run_sql(
        &self,
        operator: crate::staff::StaffId,
        asked: sql::Asked<'_>,
    ) -> Result<sql::SqlPage, sql::SqlError>;

    /// Gives every line of the answer of a statement to `visit` until it breaks, for an
    /// account that may export.
    ///
    /// # Errors
    ///
    /// As [`Self::run_sql`].
    fn visit_sql(
        &self,
        operator: crate::staff::StaffId,
        filled: sql::Filled<'_>,
        visit: &mut dyn FnMut(run::Piece) -> std::ops::ControlFlow<()>,
    ) -> Result<run::Visited, sql::SqlError>;

    /// Loans issued and returned in `period`, by branch and category, in name order.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn circulation(&self, period: Period) -> Result<Vec<CirculationLine>, ReportError>;

    /// The money received and handed back in `period`, by branch and method, in name order
    /// (item 9b).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn payments(&self, period: Period) -> Result<Vec<PaymentsLine>, ReportError>;

    /// The Items of the collection, by main class and content, classes in order.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn collection(&self) -> Result<Vec<CollectionLine>, ReportError>;

    /// Patrons, and the ones who borrowed on `since` or after it, by home branch and
    /// category, in name order.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn patrons(&self, since: Date) -> Result<Vec<PatronsLine>, ReportError>;

    /// What came without a purchase in `period`, an entry a line, the first received
    /// first (items 9e to 9g).
    ///
    /// # Errors
    ///
    /// When the store does not answer.
    fn gifts(&self, period: Period) -> Result<Vec<GiftLine>, ReportError>;
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    #[test]
    fn studio_circulation_includes_a_full_leap_year() {
        let from = date(2024, 1, 1);
        assert!(
            Period {
                from,
                to: date(2024, 12, 31)
            }
            .fits_studio_circulation()
        );
        assert!(
            !Period {
                from,
                to: date(2025, 1, 1)
            }
            .fits_studio_circulation()
        );
        assert!(
            !Period {
                from,
                to: date(2023, 12, 31)
            }
            .fits_studio_circulation()
        );
    }

    #[test]
    fn a_period_does_not_end_before_it_starts() {
        assert!(Period::new(date(2026, 1, 1), date(2026, 1, 1)).is_some());
        assert!(Period::new(date(2026, 1, 2), date(2026, 1, 1)).is_none());
    }
}
