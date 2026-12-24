// SPDX-License-Identifier: GPL-3.0-or-later
//! The reports screen (docs/specs/operations/reports.md, items 10 to 13).

use askama::Template;

use crate::{I18n, ReportRunLines};

/// The reports page.
#[derive(Template)]
#[template(path = "staff_reports.html")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is one permission of the account"
)]
pub struct StaffReports<'a> {
    /// Show the inventory authoring entry point.
    pub studio: bool,
    /// Whether the account runs the reports of the institution.
    pub runs: bool,
    /// Show the branch-scoped circulation report link.
    pub circulation: bool,
    /// Show the report of the payments received.
    pub payments: bool,
    /// Interface texts.
    pub t: &'a I18n,
    /// The report asked for: `circulacao`, `acervo`, `leitores` or
    /// `recebido`; empty for none.
    pub report: &'a str,
    /// The first day of the period, as typed.
    pub from: &'a str,
    /// The last day of the period, as typed.
    pub to: &'a str,
    /// The day the active patrons are counted from, as typed.
    pub since: &'a str,
    /// Message key of why the report was refused.
    pub refused: Option<&'static str>,
    /// The report read, when one was.
    pub table: Option<ReportTable>,
    /// The same report as CSV.
    pub csv_url: Option<String>,
}

/// Check-ins on a local calendar day at assigned receiving desks.
#[derive(Template)]
#[template(path = "daily_returns.html")]
pub struct DailyReturns<'a> {
    /// Interface language.
    pub t: &'a I18n,
    /// Requested day in ISO format.
    pub day: String,
    /// Receiving branch name, barcode, title and return time.
    pub rows: Vec<[String; 4]>,
    /// Exclusive cursor for the next page.
    pub next: Option<i64>,
    /// Which branches the account reads, and why (reports.md, "Report branches").
    pub scope: String,
}

/// Open loans at assigned desks, the first due first.
#[derive(Template)]
#[template(path = "open_loans.html")]
pub struct OpenLoans<'a> {
    /// Interface language.
    pub t: &'a I18n,
    /// Selected cutoff, defaulting to the library's current date.
    pub due_before: String,
    /// Whether the cutoff applies to the displayed rows.
    pub filtered: bool,
    /// Branch, barcode, title and due time, and the calendar days overdue when filtered.
    pub rows: Vec<([String; 4], Option<i64>)>,
    /// "Loans 1 to 50 of 120", when there is any.
    pub range: Option<String>,
    /// The previous page, when there is one.
    pub previous_url: Option<String>,
    /// The next page, when there is one.
    pub next_url: Option<String>,
    /// Which branches the account reads, and why (reports.md, "Report branches").
    pub scope: String,
}

/// A report as a table: its headers and rows, each cell already written out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReportTable {
    /// Largest groups for each typed measure, calculated before the total row.
    pub charts: Vec<ReportChart>,
    /// The column headers.
    pub headers: Vec<String>,
    /// The rows, the last one the totals.
    pub rows: Vec<Vec<String>>,
}

/// Circulation or patron totals for assigned branches.
#[derive(Template)]
#[template(path = "studio_circulation.html")]
pub struct StudioCirculation<'a> {
    /// Operator interface language.
    pub t: &'a I18n,
    /// Session token for running or exporting the report.
    pub csrf: &'a str,
    /// Current assignments in name order.
    pub branches: Vec<(i64, String)>,
    /// Whether this is the separate circulation comparison form.
    pub comparison: bool,
    /// Selected desk, or all assigned home branches for a patron comparison.
    pub branch: Option<i64>,
    /// First local day or inclusive last-checkout threshold.
    pub from: String,
    /// End day and category grouping for events. Patron counts use only the threshold.
    pub period: Option<(String, bool)>,
    /// Localized validation error key.
    pub refused: Option<&'static str>,
    /// Grouped counts and the total, after a successful run.
    pub table: Option<ReportTable>,
    /// Whether CSV is available.
    pub can_export: bool,
}

/// Local request for an unsaved comparison in the ordinary Studio editor.
#[derive(Template)]
#[template(path = "studio_guided.html")]
pub struct GuidedReport<'a> {
    /// Interface language.
    pub t: &'a I18n,
    /// Session form token.
    pub csrf: &'a str,
    /// Show help for an unsupported request without echoing the input.
    pub refused: bool,
}

/// Choose a report template and its starting branch.
#[derive(Template)]
#[template(path = "report_templates.html")]
pub struct ReportTemplates<'a> {
    /// Operator interface language.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// Why a ready report was not saved.
    pub refused: Option<&'static str>,
    /// Ready reports: the name and the key of the title of each.
    pub ready: Vec<(&'static str, &'static str)>,
    /// Institution branches in name order.
    pub branches: Vec<(i64, String)>,
    /// Available operational reports, with Studio paths and translation keys.
    pub operational: Vec<(&'static str, &'static str)>,
    /// Whether the operator may open SQL templates.
    pub can_sql: bool,
}

/// Budget selector and direct order charges for permitted funds.
#[derive(Template)]
#[template(path = "studio_fund_orders.html")]
pub struct StudioFundOrders<'a> {
    /// Operator interface language.
    pub t: &'a I18n,
    /// Session form token.
    pub csrf: &'a str,
    /// ID, description and first day of each budget.
    pub budgets: Vec<(i64, String, String)>,
    /// Selected budget ID.
    pub selected: Option<i64>,
    /// Literal prefix of the fund code.
    pub prefix: &'a str,
    /// Whether downloads are allowed.
    pub can_export: bool,
    /// Narrow the prefix before calculating a total.
    pub too_many: bool,
    /// Complete results for the current selection.
    pub table: Option<ReportTable>,
}

/// Runtime inputs for the editor's financial projection.
pub struct FundParameters<'a> {
    /// Budget ID, description and start date.
    pub budgets: Vec<(i64, String, String)>,
    /// Budget selected for this run.
    pub selected: Option<i64>,
    /// Literal prefix of eligible codes.
    pub prefix: &'a str,
    /// Decimal parameter in the operator's language.
    pub amount: &'a str,
}

/// Named alternatives for a coded operand in the block editor.
pub struct StudioCodeList {
    /// Catalog operand field.
    pub field: &'static str,
    /// Fluent key for the checkbox group.
    pub legend: &'static str,
    /// Stored codes and catalog label keys.
    pub choices: Vec<(u8, &'static str)>,
}

/// A prepared response from the operator's own audit history.
pub struct StudioRun {
    /// Database time in UTC.
    pub at: String,
    /// Render the revision link only while the definition is accessible.
    pub can_open: bool,
    /// Verified report ID and revision, if any.
    pub saved: Option<(i64, i64)>,
    /// Translated editor label key.
    pub editor: &'static str,
    /// Translated operation label key.
    pub operation: &'static str,
    /// Standard file format or screen output.
    pub download: Option<&'static str>,
}

/// Staff report designer.
#[derive(Template)]
#[template(path = "report_studio.html")]
pub struct ReportStudio<'a> {
    /// Public analytical source and its dictionary in presentation order.
    pub source: &'static str,
    /// Published analytical sources for the SQL editor hint.
    pub sql_sources: String,
    /// Activity threshold, with an end date only for circulation events.
    pub period: Option<(String, Option<String>)>,
    /// Inputs for fund totals only.
    pub funds: Option<FundParameters<'a>>,
    /// Block version used by this source dictionary.
    pub source_version: u8,
    /// Ordered dictionary labels of the grouping fields for a saved summary.
    pub group_labels: Vec<&'static str>,
    /// Label of the selected sample count for the editor without JavaScript.
    pub count_label: Option<&'static str>,
    /// Combined limit on grouping keys and measures.
    pub max_projection: u8,
    /// Field used to initialize comparisons and group the full count.
    pub default_field: &'static str,
    /// Description of the source population.
    pub grain_label: &'static str,
    /// Field identifiers, Fluent keys, nullability and comparison type.
    pub fields: Vec<(&'static str, &'static str, bool, &'static str)>,
    /// Relationship operators, target identifiers and Fluent labels for the button and ID input.
    pub membership_filters: Vec<(&'static str, String, &'static str, &'static str)>,
    /// Named choices offered by the active source.
    pub code_lists: Vec<StudioCodeList>,
    /// Maximum number of operands in a membership list.
    pub operand_limit: usize,
    /// Block identifiers, Fluent labels, SQL symbols and input kinds for comparisons.
    pub comparisons: Vec<(&'static str, &'static str, &'static str, &'static str)>,
    /// Open definition or zero for a new draft.
    pub id: i64,
    /// Revision against which the next save compares.
    pub revision: i64,
    /// Operator-assigned name.
    pub name: &'a str,
    /// Restrict results to the owner's favorites.
    pub favorites: bool,
    /// Selected private category or empty for all reports.
    pub category: String,
    /// Labels from visible definitions plus the active filter.
    pub categories: Vec<String>,
    /// Encoded library filters for the return trip after changing a favorite.
    pub library_query: Option<String>,
    /// Title and revision used to start a new, unsaved copy.
    pub copy_source: Option<(String, i64)>,
    /// Historical revision used as the starting point for this edit.
    pub source_revision: Option<i64>,
    /// Previous search.
    pub search: String,
    /// Authoring method selected in the library filter.
    pub method: String,
    /// List order by title, revision number or save time.
    pub order: String,
    /// Current one-based library page.
    pub page: usize,
    /// Visible definitions matching all filters before pagination.
    pub matches: usize,
    /// Number of pages after filtering.
    pub pages: usize,
    /// Selected number of saved definitions per page.
    pub page_size: usize,
    /// Current grants received from colleagues as draft sources.
    pub received: Vec<(i64, String, i64)>,
    /// Most recent Studio responses, newest first.
    pub runs: Vec<StudioRun>,
    /// Owner's saved definitions.
    pub library: Vec<StudioSaved>,
    /// Interface language.
    pub t: &'a I18n,
    /// Session token.
    pub csrf: &'a str,
    /// Current authorization for SQL input.
    pub can_sql: bool,
    /// Current CSV download options in the report editor.
    pub csv: CsvOptions,
    /// Current authorization for preview downloads.
    pub can_export: bool,
    /// Serialization of the edited blocks.
    pub definition: &'a str,
    /// SQL draft, including unsupported expressions.
    pub sql: &'a str,
    /// Integer run parameter.
    pub value: i64,
    /// Mode of this run.
    pub mode: &'a str,
    /// Safe diagnostic message key.
    pub message: Option<&'static str>,
    /// Why the report was not saved, when it takes more than a fixed sentence.
    pub told: Option<String>,
    /// Line, column, and textarea caret offset of an unsupported SQL construct.
    pub sql_position: Option<(usize, usize, usize)>,
    /// Why the blocks did not run, in words.
    pub refusal: Option<String>,
    /// A page of the blocks over the catalog, once they ran.
    pub lines: Option<ReportRunLines>,
    /// Matching entities by binary dimension from one full inventory snapshot.
    pub matching_items: Option<SourceCounts>,
    /// Localized notes for the last authorized circulation preview only.
    pub circulation_notes: Vec<String>,
    /// Rendered preview, preserving SQL NULL as a separate value.
    pub result: Option<StudioResult>,
}

/// A saved definition: ID, title, current revision, authoring mode, UTC save time, whether it
/// is a favorite, category, and whether the form of this page opens it, not the block editor.
pub type StudioSaved = (i64, String, i64, String, String, bool, String, bool);

/// Read-only revision history of a saved report.
#[derive(Template)]
#[template(path = "report_history.html")]
pub struct ReportHistory<'a> {
    /// Session token for grant and revoke requests.
    pub csrf: &'a str,
    /// Current recipient IDs and logins for revocation.
    pub recipients: &'a [(i64, String)],
    /// Can download this saved definition.
    pub can_export: bool,
    /// Interface language.
    pub t: &'a I18n,
    /// Report ID for navigation.
    pub id: i64,
    /// Current title.
    pub name: &'a str,
    /// Selected revision.
    pub revision: i64,
    /// Current revision of the report.
    pub latest_revision: i64,
    /// Saved definition at this revision.
    pub body: &'a str,
    /// Whether the block editor opens this revision, to change or copy it.
    pub edited_here: bool,
    /// Revision number, mode, UTC save time, and the login of who saved it.
    pub revisions: Vec<(i64, String, String, Option<String>)>,
    /// Whether it is of the institution, and not of the person who opened it.
    pub of_institution: bool,
}

/// Encoding choices shared by the preview and full CSV downloads.
pub struct CsvOptions {
    /// Use semicolon field separators for CSV downloads.
    pub semicolon: bool,
    /// Include the UTF-8 byte order mark in CSV downloads.
    pub bom: bool,
}

/// Counts by the two values of the source dimension for a complete inventory block report.
#[derive(Default)]
pub struct SourceCounts {
    /// Matching rows with dimension value zero.
    pub zero: u64,
    /// Matching rows with dimension value one.
    pub one: u64,
}

impl SourceCounts {
    fn total(&self) -> u64 {
        self.zero + self.one
    }

    fn meter_maximum(&self) -> u64 {
        self.total().max(1)
    }

    fn chart(&self, dimension: &str) -> (&'static str, [(&'static str, u64); 2]) {
        let (caption, zero, one) = Self::dimension_labels(dimension);
        (caption, [(zero, self.zero), (one, self.one)])
    }

    /// Fluent keys for the caption and both categories of an inventory count dimension.
    #[must_use]
    pub fn dimension_labels(dimension: &str) -> (&'static str, &'static str, &'static str) {
        match dimension {
            "related_has_items" => (
                "studio-relation-chart",
                "studio-related-no-items",
                "studio-related-with-items",
            ),
            "is_first" => (
                "studio-position-chart",
                "studio-position-subsequent",
                "studio-position-first",
            ),
            "has_assignments" => (
                "studio-subject-chart",
                "studio-subjects-unassigned",
                "studio-subjects-assigned",
            ),
            "is_uncontrolled" => (
                "studio-assignment-chart",
                "studio-subject-headings",
                "studio-uncontrolled-terms",
            ),
            "is_primary" => (
                "studio-primary-chart",
                "studio-other-contributions",
                "studio-primary-contributions",
            ),
            "has_works" => (
                "studio-hub-chart",
                "studio-without-works",
                "studio-with-works",
            ),
            "has_items" => (
                "studio-holdings-chart",
                "studio-without-items",
                "studio-with-items",
            ),
            "has_contributions" => (
                "studio-agent-chart",
                "studio-agents-without",
                "studio-agents-with",
            ),
            _ => (
                "studio-withdrawal-chart",
                "studio-retained-items",
                "studio-withdrawn-items",
            ),
        }
    }
}

/// Bounded preview and its source coverage.
pub struct StudioResult {
    /// SQL result columns.
    pub columns: Vec<String>,
    /// Rows, with missing cells for SQL NULL.
    pub rows: Vec<Vec<Option<String>>>,
    /// Number of sampled source entities.
    pub sampled: usize,
    /// Source exceeds projection.
    pub partial_source: bool,
    /// More result rows were available.
    pub partial_result: bool,
}

/// One aggregate measure across the complete fixed report.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReportChart {
    /// Localized measure name.
    pub measure: String,
    /// Up to twelve groups in decreasing count order.
    pub points: Vec<(String, u64)>,
    /// Common nonzero scale for this measure.
    pub maximum: u64,
    /// Number of additional groups outside the chart.
    pub omitted: usize,
}
