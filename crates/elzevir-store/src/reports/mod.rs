// SPDX-License-Identifier: GPL-3.0-or-later
//! The fixed reports, read from the pool (docs/specs/operations/reports.md).

#[cfg(test)]
mod account_tests;
#[cfg(test)]
mod branch_tests;
#[cfg(test)]
mod census_tests;
mod circulation;
#[cfg(test)]
mod compiler_tests;
#[cfg(test)]
mod corpus;
#[cfg(test)]
mod corpus_loan_tests;
#[cfg(test)]
mod corpus_tests;
#[cfg(test)]
mod course_tests;
#[cfg(test)]
mod cross_tests;
#[cfg(test)]
mod described_tests;
#[cfg(test)]
mod desk_tests;
mod fund_orders;
mod gifts;
#[cfg(test)]
mod hold_tests;
#[cfg(test)]
mod hostile_tests;
#[cfg(test)]
mod interlibrary_tests;
pub(crate) mod library;
#[cfg(test)]
mod loan_tests;
#[cfg(test)]
mod model_tests;
#[cfg(test)]
mod patron_tests;
#[cfg(test)]
mod population_compiled_tests;
#[cfg(test)]
mod population_tests;
#[cfg(test)]
mod projection_tests;
#[cfg(test)]
mod purchase_tests;
mod run;
#[cfg(test)]
mod run_tests;
#[cfg(test)]
mod sent_tests;
#[cfg(test)]
mod serial_tests;
mod sql;
#[cfg(test)]
mod sql_tests;
mod studio;
#[cfg(test)]
mod subject_tests;
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
#[cfg(test)]
use elzevir_app::reports::catalog::InventorySource;
use elzevir_app::reports::catalog::{CirculationGrouping, CirculationRow};
use elzevir_app::reports::institution::{Group, GroupChange, GroupId, InstitutionReport};
use elzevir_app::reports::projections::Projection;
use elzevir_app::reports::run::{Asked, DEADLINE, EXPORT_DEADLINE, ReportPage, RunError};
use elzevir_app::reports::sql::SqlError;
use elzevir_app::reports::studio::{
    Definition, Draft, History, Library, Preview, PreviewError, RecentRun, Run,
};
use elzevir_app::staff::{Permission, StaffId};

use std::collections::{BTreeMap, HashMap};

use elzevir_app::material::ContentKind;
use elzevir_app::reports::{
    BranchQuery, BranchScope, BranchTotal, CirculationLine, CollectionLine, DailyReturnsPage,
    GiftLine, MoneyLine, OPEN_LOANS_PER_PAGE, OpenLoanLine, OpenLoansPage, PatronGroup,
    PatronsLine, PaymentsLine, Period, RETURNS_PER_PAGE, ReportError, ReportReader, ReturnLine,
};
use elzevir_domain::catalog::{BranchId, Money};
use elzevir_domain::labels::dewey_main_class;
use jiff::civil::Date;
use rusqlite::{Connection, params};

use crate::ElzevirStore;

/// The barcode in a column, `None` when the Item has none.
fn barcode(row: &rusqlite::Row<'_>, column: usize) -> rusqlite::Result<Option<String>> {
    let read: Option<String> = row.get(column)?;
    Ok(read.filter(|barcode| !barcode.is_empty()))
}

/// Items 2 to 4: every loan issued or returned in the period, by branch and by the category
/// held by the patron now for open loans or saved at check-in for completed loans.
/// A moment is stored with the library's offset, so its first ten characters are its day.
/// Only a single-desk request binds ?3 and excludes in-house use. For a
/// comparison ?4 limits each event to assigned desks before grouping. Join
/// totals back to the desks afterwards to keep zero rows out of the sums.
const CIRCULATION: &str = "WITH desks AS (
         SELECT id, name FROM branches
         WHERE (?3 IS NULL OR id=?3)
           AND (?4 IS NULL OR id IN (SELECT branch_id FROM report_branch_grants WHERE staff_id=?4))
     ), counted (branch, category, issued, returned, used) AS (
         SELECT l.branch_id, p.category_id, 1, 0, 0
         FROM loans l JOIN patrons p ON p.id = l.patron_id
         WHERE l.branch_id IN (SELECT id FROM desks) AND substr(l.issued_at, 1, 10) BETWEEN ?1 AND ?2
         UNION ALL
         SELECT branch_id, category_id, 1, 0, 0 FROM returned_loans
         WHERE branch_id IN (SELECT id FROM desks) AND substr(issued_at, 1, 10) BETWEEN ?1 AND ?2
         UNION ALL
         SELECT return_branch_id, category_id, 0, 1, 0 FROM returned_loans
         WHERE return_branch_id IN (SELECT id FROM desks) AND substr(returned_at, 1, 10) BETWEEN ?1 AND ?2
         UNION ALL
         SELECT branch_id, NULL, 0, 0, 1 FROM local_uses
         WHERE ?3 IS NULL AND branch_id IN (SELECT id FROM desks)
           AND substr(used_at, 1, 10) BETWEEN ?1 AND ?2
     ), totals AS (
         SELECT branch, CASE WHEN ?4 IS NULL THEN category END AS patron_category,
                sum(issued) AS issues, sum(returned) AS receipts, sum(used) AS uses
         FROM counted GROUP BY branch, patron_category
     )
     SELECT b.id, b.name, c.name, coalesce(t.issues,0), coalesce(t.receipts,0), coalesce(t.uses,0)
     FROM desks b LEFT JOIN totals t ON t.branch=b.id
     LEFT JOIN patron_categories c ON c.id=t.patron_category
     WHERE ?4 IS NOT NULL OR t.branch IS NOT NULL
     ORDER BY b.name COLLATE NAMES, b.id, c.name IS NULL, c.name COLLATE NAMES, c.id";

/// Items 8 and 9: the patrons, and the ones whose latest checkout is on the day or after.
/// Only a comparison binds the operator. In that mode group by home alone
/// and retain empty assigned homes without counting a synthetic registration.
const PATRONS: &str = "WITH homes AS (
         SELECT id, name FROM branches
         WHERE (?2 IS NULL OR id=?2)
           AND (?3 IS NULL OR id IN (SELECT branch_id FROM report_branch_grants WHERE staff_id=?3))
     ), counts AS (
         SELECT p.branch_id, CASE WHEN ?3 IS NULL THEN p.category_id END AS category,
                count(*) AS registered, count(*) FILTER (WHERE p.last_issued_on >= ?1) AS active
         FROM patrons p
         WHERE p.anonymized_at IS NULL AND p.branch_id IN (SELECT id FROM homes)
         GROUP BY p.branch_id, category
     )
     SELECT b.id, b.name, c.name, coalesce(n.registered,0), coalesce(n.active,0)
     FROM homes b LEFT JOIN counts n ON n.branch_id=b.id
     LEFT JOIN patron_categories c ON c.id=n.category
     WHERE ?3 IS NOT NULL OR c.id IS NOT NULL
     ORDER BY b.name COLLATE NAMES, b.id, c.name COLLATE NAMES, c.id";

/// Items 9a to 9c: the payments not voided, those of a sale among them, and the refunds handed to the patron, by the branch
/// of the entry and the method it kept.
const PAYMENTS: &str = "SELECT b.name, a.debit_type IS NOT NULL AS handed,
            CASE WHEN a.debit_type IS NULL THEN a.payment_method END AS method,
            count(*), sum(abs(a.amount))
     FROM account_lines a LEFT JOIN branches b ON b.id = a.branch_id
     WHERE (a.credit_type IN ('PAYMENT', 'PURCHASE') OR a.debit_type = 'PAYOUT')
       AND a.status IS NOT 'VOID' AND substr(a.created_at, 1, 10) BETWEEN ?1 AND ?2
     GROUP BY a.branch_id, handed, method
     ORDER BY b.name IS NULL, b.name COLLATE NAMES, a.branch_id, handed, method IS NULL,
              method COLLATE NAMES, method";

/// Items 5 to 7: every Item not withdrawn, with its Instance and Work.
const ITEMS: &str = "SELECT instance_id, call_number FROM items WHERE withdrawn = 0";

fn failed(error: impl std::fmt::Display) -> ReportError {
    ReportError(error.to_string())
}

fn count(value: i64) -> u64 {
    u64::try_from(value).unwrap_or_default()
}

impl ElzevirStore {
    fn change_reports(
        &self,
        by: StaffId,
        command: WriteCommand,
    ) -> Result<WriteOutput, PreviewError> {
        self.submit_as(by.0, command)
            .map_err(|_| PreviewError::Unavailable)?
            .wait()
            .map_err(|failed| match failed {
                crate::CommandFailed::Rejected(WriteRefusal::Report(why)) => why.into(),
                crate::CommandFailed::Rejected(_) => PreviewError::Refused,
                crate::CommandFailed::Storage(_) | crate::CommandFailed::WriterGone => {
                    PreviewError::Unavailable
                }
            })
    }

    fn checked_preview<Row: BranchTotal>(
        &self,
        operator: StaffId,
        totals: Result<Option<Vec<Row>>, ReportError>,
        definition: &Definition,
        value: i64,
    ) -> Result<Preview, PreviewError> {
        let lines = totals
            .map_err(|_| PreviewError::Unavailable)?
            .ok_or(PreviewError::Refused)?;
        let preview =
            studio::branch_preview(&lines, definition, value).map_err(|_| PreviewError::Refused)?;
        let current = self
            .circulation_branches(operator)
            .map_err(|_| PreviewError::Unavailable)?;
        if !Row::matches_assignments(&lines, &current) {
            return Err(PreviewError::Refused);
        }
        Ok(preview)
    }
}

impl ReportReader for ElzevirStore {
    fn run_report(&self, operator: StaffId, asked: Asked<'_>) -> Result<ReportPage, RunError> {
        let mut reader = self
            .readers()
            .export_reader()
            .map_err(|error| RunError::Unavailable(error.to_string()))?;
        run::page(&mut reader, operator, asked, DEADLINE)
    }

    fn list_records(
        &self,
        operator: StaffId,
        numbered: elzevir_app::reports::compiler::Filled<'_>,
        most: u64,
    ) -> Result<elzevir_app::reports::run::Listed, RunError> {
        let mut reader = self
            .readers()
            .export_reader()
            .map_err(|error| RunError::Unavailable(error.to_string()))?;
        run::listed(&mut reader, operator, numbered, most, DEADLINE)
    }

    fn visit_report(
        &self,
        operator: StaffId,
        filled: elzevir_app::reports::compiler::Filled<'_>,
        visit: &mut dyn FnMut(elzevir_app::reports::run::Piece) -> std::ops::ControlFlow<()>,
    ) -> Result<elzevir_app::reports::run::Visited, RunError> {
        let mut reader = self
            .readers()
            .export_reader()
            .map_err(|error| RunError::Unavailable(error.to_string()))?;
        run::visit(&mut reader, operator, filled, EXPORT_DEADLINE, visit)
    }

    fn pinned_reports(&self) -> Result<Vec<elzevir_app::reports::panel::Pinned>, ReportError> {
        self.readers().read(library::pins::pinned).map_err(failed)
    }

    fn reports_to_pin(&self) -> Result<Vec<elzevir_app::reports::panel::Offered>, ReportError> {
        self.readers().read(library::pins::offered).map_err(failed)
    }

    fn list_choices(
        &self,
        lists: Vec<elzevir_app::reports::model::CodeList>,
    ) -> Result<Vec<Vec<(i64, String)>>, ReportError> {
        self.readers()
            .read(|db| {
                lists
                    .into_iter()
                    .map(|list| run::choices(db, list))
                    .collect()
            })
            .map_err(failed)
    }

    fn fund_orders(
        &self,
        operator: StaffId,
        budget: elzevir_domain::acquisitions::budget::BudgetId,
        prefix: &str,
        values: elzevir_domain::acquisitions::totals::FundValues,
    ) -> Result<Option<elzevir_app::reports::catalog::FundOrders>, ReportError> {
        let mut reader = self.readers().export_reader().map_err(failed)?;
        fund_orders::read(&mut reader, operator, budget, prefix, values, Ok).map_err(failed)
    }

    fn fund_preview(
        &self,
        operator: StaffId,
        budget: elzevir_domain::acquisitions::budget::BudgetId,
        prefix: &str,
        values: elzevir_domain::acquisitions::totals::FundValues,
        definition: &Definition,
        amount: elzevir_domain::acquisitions::amount::Amount,
    ) -> Result<Option<elzevir_app::reports::catalog::FundOrders<Preview>>, ReportError> {
        let mut reader = self.readers().export_reader().map_err(failed)?;
        fund_orders::read(&mut reader, operator, budget, prefix, values, |lines| {
            studio::fund_preview(lines, definition, amount)
        })
        .map_err(failed)
    }

    fn granted_branches(&self, operator: StaffId) -> Result<Vec<BranchId>, ReportError> {
        self.readers()
            .read(|db| circulation::assigned_to(db, operator))
            .map(|of| of.into_iter().map(|(branch, _)| branch).collect())
            .map_err(failed)
    }

    fn circulation_branches(
        &self,
        operator: StaffId,
    ) -> Result<Vec<(BranchId, String)>, ReportError> {
        self.readers()
            .read(|db| circulation::branches(db, operator))
            .map_err(failed)
    }

    fn patron_totals(
        &self,
        operator: StaffId,
        scope: BranchScope,
        since: Date,
    ) -> Result<Option<Vec<PatronsLine>>, ReportError> {
        let mut reader = self.readers().export_reader().map_err(failed)?;
        circulation::patron_totals(&mut reader, operator, scope, since).map_err(failed)
    }

    fn circulation_by_branch(
        &self,
        operator: StaffId,
        period: Period,
    ) -> Result<Option<Vec<CirculationLine>>, ReportError> {
        let mut reader = self.readers().export_reader().map_err(failed)?;
        circulation::comparison(&mut reader, operator, period).map_err(failed)
    }

    fn branch_preview(
        &self,
        operator: StaffId,
        query: BranchQuery,
        definition: &Definition,
        value: i64,
    ) -> Result<Preview, PreviewError> {
        match query {
            BranchQuery::Circulation(period) => self.checked_preview(
                operator,
                self.circulation_by_branch(operator, period),
                definition,
                value,
            ),
            BranchQuery::Patrons(since) => self.checked_preview(
                operator,
                self.patron_totals(operator, BranchScope::Assigned, since),
                definition,
                value,
            ),
        }
    }

    fn circulation_totals(
        &self,
        operator: StaffId,
        branch: BranchId,
        period: Period,
        grouping: CirculationGrouping,
    ) -> Result<Option<Vec<CirculationRow>>, ReportError> {
        let mut reader = self.readers().export_reader().map_err(failed)?;
        circulation::totals(&mut reader, operator, branch, period, grouping).map_err(failed)
    }

    fn open_loans(
        &self,
        operator: StaffId,
        page: usize,
        due_before: Option<Date>,
    ) -> Result<OpenLoansPage, ReportError> {
        const FROM: &str = "FROM loans l
            JOIN report_branch_grants g ON g.branch_id=l.branch_id AND g.staff_id=?1
            WHERE (?2 IS NULL OR substr(l.due,1,10) < ?2)
              AND EXISTS (SELECT 1 FROM staff_permissions WHERE staff_id=?1 AND permission='operate_desk')
              AND EXISTS (SELECT 1 FROM staff_permissions WHERE staff_id=?1 AND permission='staff_interface')";
        let due_before = due_before.map(|day| day.to_string());
        let whole = |number: usize| i64::try_from(number).unwrap_or(i64::MAX);
        let skipped = page.saturating_sub(1).saturating_mul(OPEN_LOANS_PER_PAGE);
        self.readers()
            .read(|db| {
                let total: i64 = db
                    .prepare_cached(&format!("SELECT count(*) {FROM}"))?
                    .query_row(params![operator.0, due_before], |row| row.get(0))?;
                let mut statement = db.prepare_cached(&format!(
                    "SELECT b.name, i.barcode, n.title, p.due,
                            CAST(julianday(?2) - julianday(substr(p.due,1,10)) AS INTEGER)
                     FROM (SELECT l.id, l.branch_id, l.item_id, l.due {FROM}
                           ORDER BY l.due, l.id LIMIT ?3 OFFSET ?4) p
                     JOIN branches b ON b.id=p.branch_id
                     JOIN items i ON i.id=p.item_id
                     JOIN instances n ON n.id=i.instance_id
                     ORDER BY p.due, p.id"
                ))?;
                let rows = statement.query_map(
                    params![
                        operator.0,
                        due_before,
                        whole(OPEN_LOANS_PER_PAGE),
                        whole(skipped)
                    ],
                    |row| {
                        Ok(OpenLoanLine {
                            branch: row.get(0)?,
                            barcode: barcode(row, 1)?,
                            title: row.get(2)?,
                            due: crate::pending::civil(&row.get::<_, String>(3)?, 3)?,
                            days_overdue: row.get(4)?,
                        })
                    },
                )?;
                Ok::<_, rusqlite::Error>(OpenLoansPage {
                    total: u64::try_from(total).unwrap_or(0),
                    rows: rows.collect::<rusqlite::Result<Vec<_>>>()?,
                })
            })
            .map_err(failed)
    }

    fn daily_returns(
        &self,
        operator: StaffId,
        day: Date,
        page: usize,
    ) -> Result<DailyReturnsPage, ReportError> {
        const FROM: &str = "FROM returned_loans r
            JOIN report_branch_grants g ON g.branch_id=r.return_branch_id AND g.staff_id=?1
            JOIN branches b ON b.id=r.return_branch_id
            LEFT JOIN items i ON i.id=r.item_id
            LEFT JOIN instances n ON n.id=i.instance_id
            WHERE substr(r.returned_at,1,10)=?2
              AND EXISTS (SELECT 1 FROM staff_permissions WHERE staff_id=?1 AND permission='operate_desk')
              AND EXISTS (SELECT 1 FROM staff_permissions WHERE staff_id=?1 AND permission='staff_interface')";
        let day = day.to_string();
        let whole = |number: usize| i64::try_from(number).unwrap_or(i64::MAX);
        let skipped = page.saturating_sub(1).saturating_mul(RETURNS_PER_PAGE);
        self.readers()
            .read(|db| {
                let total: i64 = db
                    .prepare_cached(&format!("SELECT count(*) {FROM}"))?
                    .query_row(params![operator.0, day], |row| row.get(0))?;
                let mut statement = db.prepare_cached(&format!(
                    "SELECT b.name, i.barcode, n.title, r.returned_at {FROM}
                     ORDER BY r.returned_at, r.id LIMIT ?3 OFFSET ?4"
                ))?;
                let rows = statement.query_map(
                    params![operator.0, day, whole(RETURNS_PER_PAGE), whole(skipped)],
                    |row| {
                        Ok(ReturnLine {
                            branch: row.get(0)?,
                            barcode: barcode(row, 1)?,
                            title: row.get(2)?,
                            returned_at: crate::pending::civil(&row.get::<_, String>(3)?, 3)?,
                        })
                    },
                )?;
                Ok::<_, rusqlite::Error>(DailyReturnsPage {
                    total: u64::try_from(total).unwrap_or(0),
                    rows: rows.collect::<rusqlite::Result<Vec<_>>>()?,
                })
            })
            .map_err(failed)
    }

    fn record_run(&self, operator: StaffId, run: Run) -> Result<(), PreviewError> {
        match self
            .submit_as(operator.0, WriteCommand::RecordReportRun(operator, run))
            .map_err(|_| PreviewError::Unavailable)?
            .wait()
        {
            Ok(WriteOutput::ReportRunRecorded) => Ok(()),
            Err(crate::CommandFailed::Rejected(_)) => Err(PreviewError::Refused),
            _ => Err(PreviewError::Unavailable),
        }
    }

    fn recent_runs(&self, operator: StaffId, sql: bool) -> Result<Vec<RecentRun>, ReportError> {
        self.readers()
            .read(|db| {
                // A preview and several exports often refer to the same revision.
                let mut access = BTreeMap::new();
                db.prepare(
                    "SELECT at, command FROM audit_log WHERE actor=?1 AND kind='reports.run'
                        ORDER BY seq DESC LIMIT 20",
                )?
                .query_map([operator.0], |row| {
                    let json: String = row.get(1)?;
                    let run: Run = serde_json::from_str(&json).map_err(|error| {
                        rusqlite::Error::FromSqlConversionFailure(
                            1,
                            rusqlite::types::Type::Text,
                            Box::new(error),
                        )
                    })?;
                    let can_open = if let Some(saved) = run.saved {
                        let key = (saved.report_id, saved.revision);
                        if let Some(&allowed) = access.get(&key) {
                            allowed
                        } else {
                            let allowed = library::load(
                                db,
                                operator,
                                saved.report_id,
                                Some(saved.revision),
                                sql,
                            )?
                            .is_some();
                            access.insert(key, allowed);
                            allowed
                        }
                    } else {
                        false
                    };
                    Ok(RecentRun {
                        at: row.get(0)?,
                        run,
                        can_open,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()
            })
            .map_err(failed)
    }

    fn library(&self, owner: StaffId, sql: bool) -> Result<Library, ReportError> {
        self.readers()
            .read(|db| library::list(db, owner, sql))
            .map_err(failed)
    }

    fn institution_reports(
        &self,
        account: StaffId,
        sql: bool,
    ) -> Result<Vec<InstitutionReport>, ReportError> {
        self.readers()
            .read(|db| library::institution::list(db, account, sql))
            .map_err(failed)
    }

    fn report_groups(&self) -> Result<Vec<Group>, ReportError> {
        self.readers()
            .read(library::institution::groups)
            .map_err(failed)
    }

    fn received(&self, recipient: StaffId) -> Result<Vec<(i64, String, i64)>, ReportError> {
        self.readers()
            .read_with_hooks(|db| {
                library::sharing::received(db, recipient, None).map(|rows| {
                    rows.into_iter()
                        .map(|d| (d.id, d.name, d.revision))
                        .collect()
                })
            })
            .map_err(failed)
    }

    fn received_draft(
        &self,
        recipient: StaffId,
        id: i64,
        revision: i64,
    ) -> Result<Option<Draft>, ReportError> {
        self.readers()
            .read_with_hooks(|db| {
                library::sharing::received(db, recipient, Some((id, revision))).map(|mut rows| {
                    rows.pop().map(|d| Draft {
                        id: 0,
                        revision: 0,
                        ..d
                    })
                })
            })
            .map_err(failed)
    }

    fn draft(&self, owner: StaffId, id: i64, sql: bool) -> Result<Option<Draft>, ReportError> {
        self.readers()
            .read(|db| library::load(db, owner, id, None, sql))
            .map_err(failed)
    }
    fn history(
        &self,
        owner: StaffId,
        id: i64,
        revision: Option<i64>,
        sql: bool,
    ) -> Result<Option<History>, ReportError> {
        self.readers()
            .read_with_hooks(|db| library::history(db, owner, id, revision, sql))
            .map_err(failed)
    }

    fn accepts_inventory_sql(&self, statement: &str) -> bool {
        sql::accepts(statement)
    }

    fn change_library(
        &self,
        owner: StaffId,
        report_id: i64,
        change: elzevir_app::reports::studio::LibraryChange,
    ) -> Result<(), PreviewError> {
        let command = WriteCommand::ChangeReportLibrary {
            owner,
            report_id,
            change,
        };
        self.change_reports(owner, command).map(|_| ())
    }

    fn change_report_group(
        &self,
        by: StaffId,
        group: GroupId,
        change: GroupChange,
    ) -> Result<(), PreviewError> {
        let command = WriteCommand::ChangeReportGroup { by, group, change };
        self.change_reports(by, command).map(|_| ())
    }

    fn save_draft(&self, owner: StaffId, draft: Draft) -> Result<i64, PreviewError> {
        match self.change_reports(owner, WriteCommand::SaveReport(owner, draft))? {
            WriteOutput::ReportSaved(id) => Ok(id),
            _ => Err(PreviewError::Unavailable),
        }
    }

    fn inventory_preview(&self, sql: &str, value: i64) -> Result<Preview, PreviewError> {
        let plan = studio::query_plan(sql).ok_or(PreviewError::Refused)?;
        let sample = self
            .readers()
            .read(|db| plan.sample(db, value))
            .map_err(|_| PreviewError::Unavailable)?;
        studio::run_sample(sample, sql, value, &plan).map_err(|_| PreviewError::Refused)
    }

    fn run_sql(
        &self,
        operator: StaffId,
        asked: elzevir_app::reports::sql::Asked<'_>,
    ) -> Result<elzevir_app::reports::sql::SqlPage, SqlError> {
        let library = self
            .readers()
            .export_reader()
            .map_err(|error| SqlError::Unavailable(error.to_string()))?;
        sql::page(library, operator, asked, DEADLINE)
    }

    fn visit_sql(
        &self,
        operator: StaffId,
        filled: elzevir_app::reports::sql::Filled<'_>,
        visit: &mut dyn FnMut(elzevir_app::reports::run::Piece) -> std::ops::ControlFlow<()>,
    ) -> Result<elzevir_app::reports::run::Visited, SqlError> {
        let library = self
            .readers()
            .export_reader()
            .map_err(|error| SqlError::Unavailable(error.to_string()))?;
        sql::visit(library, operator, filled, EXPORT_DEADLINE, visit)
    }

    fn circulation(&self, period: Period) -> Result<Vec<CirculationLine>, ReportError> {
        self.readers()
            .read(|db| circulation_lines(db, period, None))
            .map_err(failed)
    }

    fn payments(&self, period: Period) -> Result<Vec<PaymentsLine>, ReportError> {
        self.readers()
            .read(|db| payment_lines(db, period))
            .map_err(failed)
    }

    fn collection(&self) -> Result<Vec<CollectionLine>, ReportError> {
        self.readers().read(collection).map_err(failed)
    }

    fn patrons(&self, since: Date) -> Result<Vec<PatronsLine>, ReportError> {
        self.readers()
            .read(|db| patron_lines(db, since, None))
            .map_err(failed)
    }

    fn gifts(&self, period: Period) -> Result<Vec<GiftLine>, ReportError> {
        self.readers()
            .read(|db| gifts::lines(db, period))
            .map_err(failed)
    }
}

/// Only the fixed institutional reports have neither a branch nor a grant filter.
fn scope_parameters(studio: Option<(StaffId, BranchScope)>) -> (Option<i64>, Option<i64>) {
    match studio {
        None => (None, None),
        Some((_, BranchScope::One(id))) => (Some(id.0), None),
        Some((operator, BranchScope::Assigned)) => (None, Some(operator.0)),
    }
}

/// Whether `operator`, an enabled staff account, holds what `projection` asks for
/// (lgpd.md, item 31). The names come from the declaration as JSON parameters.
fn permitted(
    db: &Connection,
    operator: StaffId,
    projection: &Projection,
) -> rusqlite::Result<bool> {
    let names = |grants: &[Permission]| {
        serde_json::Value::from(grants.iter().map(|g| g.as_str()).collect::<Vec<_>>()).to_string()
    };
    db.query_row(
        "SELECT NOT EXISTS (SELECT 1 FROM disabled_staff WHERE staff_id=?1)
         AND (SELECT count(DISTINCT permission) FROM staff_permissions WHERE staff_id=?1
              AND permission IN (SELECT value FROM json_each(?2)))=json_array_length(?2)
         AND (json_array_length(?3)=0 OR EXISTS (SELECT 1 FROM staff_permissions
              WHERE staff_id=?1 AND permission IN (SELECT value FROM json_each(?3))))",
        params![
            operator.0,
            names(projection.all_of),
            names(projection.any_of)
        ],
        |r| r.get(0),
    )
}

fn payment_lines(db: &Connection, period: Period) -> rusqlite::Result<Vec<PaymentsLine>> {
    let mut statement = db.prepare_cached(PAYMENTS)?;
    let days = params![period.from.to_string(), period.to.to_string()];
    let lines = statement.query_map(days, |row| {
        let what = match (row.get(1)?, row.get::<_, Option<String>>(2)?) {
            (true, _) => MoneyLine::HandedBack,
            (false, Some(method)) => MoneyLine::Received(method),
            (false, None) => MoneyLine::NotStated,
        };
        Ok(PaymentsLine {
            branch: row.get(0)?,
            what,
            entries: count(row.get(3)?),
            amount: Money(row.get(4)?),
        })
    })?;
    lines.collect()
}

fn patron_lines(
    db: &Connection,
    since: Date,
    studio: Option<(StaffId, BranchScope)>,
) -> rusqlite::Result<Vec<PatronsLine>> {
    let (home, assigned) = scope_parameters(studio);
    let mut statement = db.prepare_cached(PATRONS)?;
    let rows = statement.query_map(params![since.to_string(), home, assigned], |row| {
        Ok(PatronsLine {
            branch: row.get(1)?,
            group: if assigned.is_some() {
                PatronGroup::Home(BranchId(row.get(0)?))
            } else {
                PatronGroup::Category(row.get(2)?)
            },
            patrons: count(row.get(3)?),
            active: count(row.get(4)?),
        })
    })?;
    rows.collect()
}

fn circulation_lines(
    db: &Connection,
    period: Period,
    studio: Option<(StaffId, BranchScope)>,
) -> rusqlite::Result<Vec<CirculationLine>> {
    let (desk, assigned) = scope_parameters(studio);
    let mut statement = db.prepare_cached(CIRCULATION)?;
    let rows = statement.query_map(
        params![
            period.from.to_string(),
            period.to.to_string(),
            desk,
            assigned
        ],
        |row| {
            Ok(CirculationLine {
                branch_id: BranchId(row.get(0)?),
                branch: row.get(1)?,
                category: row.get(2)?,
                checkouts: count(row.get(3)?),
                returns: count(row.get(4)?),
                local_uses: count(row.get(5)?),
            })
        },
    )?;
    rows.collect()
}

/// The content of each Instance with an Item in the collection. The whole description of a
/// record is many times what this needs of it.
fn contents(c: &Connection) -> rusqlite::Result<HashMap<i64, Option<ContentKind>>> {
    run::lend(c)?;
    let mut statement = c.prepare_cached(&format!(
        "SELECT n.id, {} FROM instances n
         WHERE EXISTS (SELECT 1 FROM items WHERE instance_id = n.id AND withdrawn = 0)",
        elzevir_app::reports::compiler::content_of("n.work_id", "n.id")
    ))?;
    statement
        .query_map([], |row| {
            let code: Option<u8> = row.get(1)?;
            let known = |kind: &&ContentKind| Some(kind.code()) == code;
            Ok((row.get(0)?, ContentKind::all().iter().find(known).copied()))
        })?
        .collect()
}

/// Items 5 to 7: the Items by main class and content.
fn collection(c: &Connection) -> rusqlite::Result<Vec<CollectionLine>> {
    let contents = contents(c)?;
    let mut statement = c.prepare_cached(ITEMS)?;
    let items = statement
        .query_map([], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, Option<String>>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    // Classes in order, none last; contents in the order of their list, none last.
    let rank = |content: Option<ContentKind>| {
        content.map_or(usize::MAX, |kind| {
            ContentKind::all()
                .iter()
                .position(|known| *known == kind)
                .unwrap_or(usize::MAX)
        })
    };
    let mut counts: BTreeMap<(u16, usize), (Option<ContentKind>, u64)> = BTreeMap::new();
    for (instance, call_number) in items {
        let content = contents.get(&instance).copied().flatten();
        let class = call_number.as_deref().and_then(dewey_main_class);
        let key = (class.unwrap_or(u16::MAX), rank(content));
        counts.entry(key).or_insert((content, 0)).1 += 1;
    }
    Ok(counts
        .into_iter()
        .map(|((class, _), (content, items))| CollectionLine {
            class: (class != u16::MAX).then_some(class),
            content,
            items,
        })
        .collect())
}

#[cfg(test)]
mod studio_tests {
    use super::*;
    use elzevir_app::reports::studio::Cell;

    #[test]
    fn converted_boolean_chains_and_presence_filters_preserve_work_rows() {
        let db = Connection::open_in_memory().unwrap();
        crate::names::teach_order(&db).unwrap();
        db.execute_batch(
            "CREATE TABLE works(id INTEGER PRIMARY KEY, hub_id INTEGER);
            CREATE TABLE instances(id INTEGER PRIMARY KEY, work_id INTEGER);
            CREATE TABLE items(instance_id INTEGER);
            INSERT INTO works VALUES (1,NULL),(2,0),(3,7);",
        )
        .unwrap();
        let sample = studio::sample(&db, InventorySource::Works).unwrap();
        for (condition, expected) in [
            ("hub_id IS NULL", vec![1]),
            ("hub_id IS NOT NULL", vec![2, 3]),
            ("(hub_id IS NULL) OR (NOT (hub_id > :value))", vec![1, 2]),
            (
                "hub_id IS NULL OR hub_id < :value AND NOT work_id = :value",
                vec![1, 2],
            ),
            (
                "(hub_id IS NULL OR hub_id < :value) AND NOT work_id = :value",
                vec![2],
            ),
            (
                "NOT hub_id IS NULL AND NOT hub_id > :value OR work_id = :value",
                vec![1, 2],
            ),
            ("NOT NOT hub_id > :value", vec![3]),
            (
                "hub_id IS NULL OR hub_id < :value OR hub_id > :value",
                vec![1, 2, 3],
            ),
            (
                "hub_id IS NOT NULL AND work_id > :value AND hub_id > :value",
                vec![3],
            ),
        ] {
            let sql = format!("SELECT work_id FROM works_v1 WHERE {condition} ORDER BY work_id");
            let blocks = Definition::try_from_sql(&sql).unwrap();
            let saved = serde_json::to_string(&blocks).unwrap();
            let restored: Definition = serde_json::from_str(&saved).unwrap();
            let rows: Vec<_> = expected
                .into_iter()
                .map(|id| vec![Some(Cell::Integer(id))])
                .collect();
            assert_eq!(studio::preview(&sample, &sql, 1).unwrap().rows, rows);
            let again = restored.sql().unwrap();
            assert_eq!(studio::preview(&sample, &again, 1).unwrap().rows, rows);
        }
    }

    #[test]
    fn grouped_counts_preserve_entity_grain_and_null_groups() {
        // The first two Items share an Instance. Work 5 spans both branches.
        let row = |item, instance, branch, withdrawn, work, hub: Option<i64>| {
            [item, instance, branch, branch, withdrawn, work]
                .map(rusqlite::types::Value::Integer)
                .into_iter()
                .chain([hub.into()])
                .collect()
        };
        let sample = [
            row(1, 10, 2, 0, 5, None),
            row(2, 10, 2, 0, 5, None),
            row(3, 20, 1, 0, 5, None),
            row(4, 30, 1, 0, 6, Some(40)),
            row(5, 31, 1, 1, 7, Some(40)),
        ];
        let cell = |n| Some(Cell::Integer(n));
        for (query, value, expected) in [
            ("SELECT home_branch_id, COUNT(item_id) FROM inventory_v2
              WHERE withdrawn = 0 AND work_id = :value GROUP BY home_branch_id ORDER BY home_branch_id",
              5, vec![vec![cell(1),cell(1)],vec![cell(2),cell(2)]]),
            ("SELECT home_branch_id, COUNT(DISTINCT item_id), COUNT(DISTINCT work_id)
              FROM inventory_v2 WHERE withdrawn = :value GROUP BY home_branch_id ORDER BY home_branch_id ASC",
              0, vec![vec![cell(1),cell(2),cell(2)],vec![cell(2),cell(2),cell(1)]]),
            ("SELECT work_id, COUNT(DISTINCT instance_id) FROM inventory_v2
              WHERE withdrawn = :value GROUP BY work_id ORDER BY work_id",
              0, vec![vec![cell(5),cell(2)],vec![cell(6),cell(1)]]),
            ("SELECT hub_id, COUNT(item_id), COUNT(hub_id) FROM inventory_v2 GROUP BY hub_id ORDER BY hub_id",
              0, vec![vec![None,cell(3),cell(0)],vec![cell(40),cell(2),cell(2)]]),
            ("SELECT work_id, COUNT(item_id) FROM inventory_v2 WHERE withdrawn = :value GROUP BY work_id ORDER BY work_id",
              2, vec![]),
            ("SELECT home_branch_id, withdrawn, COUNT(DISTINCT item_id), COUNT(DISTINCT work_id)
              FROM inventory_v2 GROUP BY home_branch_id, withdrawn ORDER BY home_branch_id ASC, withdrawn",
              0, vec![vec![cell(1),cell(0),cell(2),cell(2)],vec![cell(1),cell(1),cell(1),cell(1)],
                      vec![cell(2),cell(0),cell(2),cell(1)]]),
            ("SELECT hub_id, home_branch_id, withdrawn, COUNT(item_id) FROM inventory_v2
              WHERE withdrawn = :value GROUP BY hub_id, home_branch_id, withdrawn
              ORDER BY hub_id, home_branch_id, withdrawn ASC",
              0, vec![vec![None,cell(1),cell(0),cell(1)],vec![None,cell(2),cell(0),cell(2)],
                      vec![cell(40),cell(1),cell(0),cell(1)]]),
        ] {
            let blocks = Definition::try_from_sql(query).unwrap();
            let saved = serde_json::to_string(&blocks).unwrap();
            let restored: Definition = serde_json::from_str(&saved).unwrap();
            let generated = restored.sql().unwrap();
            assert_eq!(Definition::try_from_sql(&generated).unwrap().sql().unwrap(), generated);
            for sql in [query, &generated] {
                assert_eq!(studio::preview(&sample, sql, value).unwrap().rows, expected, "{sql}");
            }
        }
    }

    #[test]
    fn grouped_preview_caps_groups_after_counting_the_source_sample() {
        let items: Vec<_> = (1..=1001)
            .map(|id| {
                [id, 1, id % 101, 1, 0]
                    .map(rusqlite::types::Value::Integer)
                    .to_vec()
            })
            .collect();
        let sql = Definition::try_from_sql(
            "SELECT home_branch_id, COUNT(item_id) FROM inventory_v1 GROUP BY home_branch_id ORDER BY home_branch_id"
        ).unwrap().sql().unwrap();
        let result = studio::preview(&items, &sql, 0).unwrap();
        assert_eq!(result.sampled, 1000);
        assert!(result.partial_source && result.partial_result);
        assert_eq!(result.rows.len(), 100);
        for (key, row) in (0..100).zip(result.rows) {
            let total = if (1..=91).contains(&key) { 10 } else { 9 };
            assert_eq!(row, [Some(Cell::Integer(key)), Some(Cell::Integer(total))]);
        }
    }

    #[test]
    fn bibliographic_inventory_counts_entities_and_preserves_optional_hubs() {
        let db = Connection::open_in_memory().unwrap();
        crate::names::teach_order(&db).unwrap();
        db.execute_batch("CREATE TABLE works(id INTEGER PRIMARY KEY, hub_id INTEGER);
            CREATE TABLE instances(id INTEGER PRIMARY KEY, work_id INTEGER NOT NULL);
            CREATE TABLE items(id INTEGER PRIMARY KEY, instance_id, home_branch, holding_branch, withdrawn);
            INSERT INTO works VALUES (5,NULL), (6,40);
            INSERT INTO instances VALUES (10,5), (20,5), (30,6);
            INSERT INTO items VALUES (1,10,1,1,0), (2,10,1,2,0), (3,20,2,2,1);").unwrap();
        let source = InventorySource::Bibliographic;
        let rows = studio::sample(&db, source).unwrap();
        let counts = "SELECT count(*), count(DISTINCT instance_id), count(DISTINCT work_id), count(hub_id) FROM inventory_v2";
        let reference = db.query_row("SELECT (SELECT count(*) FROM items),
            (SELECT count(*) FROM instances WHERE id IN (SELECT instance_id FROM items)),
            (SELECT count(*) FROM works WHERE id IN (SELECT work_id FROM instances WHERE id IN (SELECT instance_id FROM items)))",
            [], |r| Ok([r.get::<_,i64>(0)?,r.get(1)?,r.get(2)?])).unwrap();
        assert_eq!(reference, [3, 2, 1]);
        let cell = |n| Some(Cell::Integer(n));
        assert_eq!(
            studio::preview(&rows, counts, 0).unwrap().rows,
            [vec![
                cell(reference[0]),
                cell(reference[1]),
                cell(reference[2]),
                cell(0)
            ]]
        );
        for (modifier, value, expected) in [
            (
                "DISTINCT ",
                5,
                [reference[0], reference[1], reference[2], 0],
            ),
            ("", 5, [3, 3, 3, 0]),
            ("DISTINCT ", 6, [0, 0, 0, 0]),
        ] {
            let sql = format!(
                "SELECT COUNT({modifier}item_id), COUNT({modifier}instance_id), COUNT({modifier}work_id), COUNT({modifier}hub_id) FROM inventory_v2 WHERE work_id=:value"
            );
            let blocks = Definition::try_from_sql(&sql).unwrap();
            let saved = serde_json::to_string(&blocks).unwrap();
            let restored: Definition = serde_json::from_str(&saved).unwrap();
            for query in [sql, restored.sql().unwrap()] {
                let result = studio::preview(&rows, &query, value).unwrap();
                assert_eq!(result.rows, [expected.map(cell).to_vec()]);
            }
        }
        let sql = "SELECT item_id,instance_id,work_id,hub_id FROM inventory_v2 WHERE work_id=:value ORDER BY item_id";
        let blocks = Definition::try_from_sql(sql).unwrap();
        assert_eq!(blocks.version, 2);
        for value in [5, 6] {
            let page = studio::preview(&rows, &blocks.sql().unwrap(), value).unwrap();
            let expected = if value == 5 {
                vec![
                    vec![cell(1), cell(10), cell(5), None],
                    vec![cell(2), cell(10), cell(5), None],
                    vec![cell(3), cell(20), cell(5), None],
                ]
            } else {
                Vec::new()
            };
            assert_eq!(page.rows, expected);
            assert_eq!(studio::preview(&rows, sql, value).unwrap().rows, expected);
        }
        let filter = Definition::try_from_sql(
            "SELECT work_id FROM inventory_v2 WHERE hub_id=:value ORDER BY item_id",
        )
        .unwrap();
        assert!(
            Definition {
                version: 1,
                ..filter
            }
            .sql()
            .is_none()
        );
        assert!(!studio::accepts_sql("SELECT work_id FROM inventory_v1"));
        assert!(!studio::accepts_sql("SELECT hub_id FROM works"));
    }

    #[test]
    fn inventory_catalog_matches_v1_fields_and_sql_results() {
        use elzevir_app::reports::studio::Field;
        let expected = [
            "item_id",
            "instance_id",
            "home_branch_id",
            "holding_branch_id",
            "withdrawn",
        ];
        assert_eq!(Field::ALL.map(Field::name), expected);
        let values = [11, 37, 2, 5, 0];
        let sample = [values.map(rusqlite::types::Value::Integer).to_vec()];
        for (field, value) in expected.into_iter().zip(values) {
            let sql =
                format!("SELECT {field} FROM inventory_v1 WHERE {field} = :value ORDER BY item_id");
            let definition = Definition::try_from_sql(&sql).unwrap();
            let result = studio::preview(&sample, &definition.sql().unwrap(), value).unwrap();
            assert_eq!(result.columns, [field]);
            assert_eq!(result.rows, [vec![Some(Cell::Integer(value))]]);
            let aggregate =
                format!("SELECT sum({field}), nullif({field}, {field}) FROM inventory_v1");
            let result = studio::preview(&sample, &aggregate, 0).unwrap();
            assert_eq!(result.rows, [vec![Some(Cell::Integer(value)), None]]);
        }
        assert!(!studio::accepts_sql(
            "SELECT missing_field FROM inventory_v1"
        ));
    }

    #[test]
    fn preview_groups_only_the_copied_items_and_binds_the_threshold() {
        let source = Connection::open_in_memory().unwrap();
        crate::names::teach_order(&source).unwrap();
        source
            .execute_batch(
                "CREATE TABLE items(id, instance_id, home_branch, holding_branch, withdrawn);
            INSERT INTO items VALUES (1, 30, 4, 4, 0), (2, 30, 4, 7, 0), (3, 32, 7, 7, 1);
            CREATE TABLE private_notes(note);",
            )
            .unwrap();
        let sample = studio::sample(&source, InventorySource::Inventory).unwrap();
        let result = studio::preview(&sample, "SELECT home_branch_id, count(*) FROM inventory_v1 WHERE withdrawn = :value GROUP BY home_branch_id ORDER BY home_branch_id", 0).unwrap();
        assert_eq!(
            result.rows,
            vec![vec![Some(Cell::Integer(4)), Some(Cell::Integer(2))]]
        );
        for sql in [
            "SELECT note FROM private_notes",
            "SELECT sql FROM sqlite_schema",
            "PRAGMA user_version",
            "DELETE FROM inventory_v1",
            "SELECT 1; SELECT 2",
            "SELECT randomblob(4)",
            "SELECT :unknown",
        ] {
            assert!(studio::preview(&sample, sql, 0).is_err(), "{sql}");
        }
    }
    #[test]
    fn converted_nested_filters_preserve_results_and_order() {
        use elzevir_app::reports::studio::Definition;
        let sample = [[1, 8, 2, 2, 0], [2, 9, 3, 3, 1], [3, 8, 2, 2, 1]]
            .map(|row| row.map(rusqlite::types::Value::Integer).to_vec());
        let sql = "SELECT instance_id,item_id FROM inventory_v1 WHERE (withdrawn = :value) AND (NOT (home_branch_id = :value)) ORDER BY item_id";
        let generated = Definition::from_sql(sql).unwrap().sql().unwrap();
        let expected = vec![
            vec![Some(Cell::Integer(9)), Some(Cell::Integer(2))],
            vec![Some(Cell::Integer(8)), Some(Cell::Integer(3))],
        ];
        for query in [sql, &generated] {
            assert_eq!(studio::preview(&sample, query, 1).unwrap().rows, expected);
        }
        assert!(Definition::from_sql("SELECT count(*) FROM inventory_v1").is_none());
        assert!(
            Definition::from_sql(
                "SELECT item_id FROM inventory_v1 WHERE item_id = :VALUE ORDER BY item_id"
            )
            .is_none()
        );
    }

    #[test]
    fn fixed_withdrawal_and_parameterized_owning_branch_survive_reopening() {
        let source = Connection::open_in_memory().unwrap();
        crate::names::teach_order(&source).unwrap();
        source.execute_batch(
            "CREATE TABLE items(id INTEGER PRIMARY KEY, instance_id, home_branch, holding_branch, withdrawn);
             INSERT INTO items VALUES (1,30,4,7,0),(2,30,4,4,1),(3,32,7,4,0),(4,33,7,7,8);"
        ).unwrap();
        let sample = studio::sample(&source, InventorySource::Inventory).unwrap();
        for (filter, branch, expected) in [
            ("withdrawn = 0 AND home_branch_id = :value", 4, vec![1]),
            ("withdrawn = 0 AND home_branch_id = :value", 7, vec![3]),
            ("home_branch_id = :value AND withdrawn = 1", 7, vec![4]),
            ("withdrawn = 1", 7, vec![2, 4]),
            ("withdrawn = :value", 7, vec![]),
            (
                "withdrawn = 1 OR home_branch_id = :value AND NOT withdrawn = 1",
                4,
                vec![1, 2, 4],
            ),
        ] {
            let sql = format!("SELECT item_id FROM inventory_v1 WHERE {filter} ORDER BY item_id");
            let blocks = Definition::try_from_sql(&sql).unwrap();
            let saved = serde_json::to_string(&blocks).unwrap();
            let reopened: Definition = serde_json::from_str(&saved).unwrap();
            let rows: Vec<_> = expected
                .into_iter()
                .map(|id| vec![Some(Cell::Integer(id))])
                .collect();
            assert_eq!(studio::preview(&sample, &sql, branch).unwrap().rows, rows);
            let again = reopened.sql().unwrap();
            assert_eq!(studio::preview(&sample, &again, branch).unwrap().rows, rows);
        }
        let sql = "SELECT COUNT(DISTINCT instance_id) FROM inventory_v1 WHERE withdrawn = 1 AND home_branch_id = :value";
        let compiled = Definition::try_from_sql(sql).unwrap().sql().unwrap();
        for query in [sql, &compiled] {
            for (branch, count) in [(4, 1), (7, 1), (9, 0)] {
                assert_eq!(
                    studio::preview(&sample, query, branch).unwrap().rows,
                    [vec![Some(Cell::Integer(count))]]
                );
            }
        }
    }

    #[test]
    fn inventory_comparisons_keep_boundary_rows_when_converted() {
        let sample = [[1, 1, 1, 1, 0], [2, 1, 1, 1, 0], [3, 1, 1, 1, 0]]
            .map(|row| row.map(rusqlite::types::Value::Integer).to_vec());
        for (op, ids) in [
            ("<", vec![1]),
            ("<=", vec![1, 2]),
            (">", vec![3]),
            (">=", vec![2, 3]),
            ("=", vec![2]),
            ("<>", vec![1, 3]),
            ("!=", vec![1, 3]),
        ] {
            let sql = format!(
                "SELECT item_id FROM inventory_v1 WHERE item_id{op}:value ORDER BY item_id"
            );
            let blocks = Definition::from_sql(&sql).unwrap();
            let expected: Vec<_> = ids
                .into_iter()
                .map(|id| vec![Some(Cell::Integer(id))])
                .collect();
            assert_eq!(
                studio::preview(&sample, &blocks.sql().unwrap(), 2)
                    .unwrap()
                    .rows,
                expected,
                "{op}"
            );
        }
        for op in ["< =", "! =", "< >", "=>", "><"] {
            let sql = format!(
                "SELECT item_id FROM inventory_v1 WHERE item_id {op} :value ORDER BY item_id"
            );
            assert!(Definition::from_sql(&sql).is_none(), "{op}");
        }
    }

    #[test]
    fn preview_limits_separate_the_source_from_the_output() {
        let items: Vec<_> = (1..=1001)
            .map(|id| {
                [id, 1, 1, 1, 0]
                    .map(rusqlite::types::Value::Integer)
                    .to_vec()
            })
            .collect();
        let result = studio::preview(
            &items,
            "SELECT item_id FROM inventory_v1 ORDER BY item_id",
            0,
        )
        .unwrap();
        assert_eq!(result.sampled, 1000);
        assert!(result.partial_source && result.partial_result);
        assert_eq!(result.rows.len(), 100);
        let count = studio::preview(&items, "SELECT count(*) FROM inventory_v1", 0).unwrap();
        assert_eq!(count.rows, vec![vec![Some(Cell::Integer(1000))]]);
        assert!(!count.partial_result);
        let sql = Definition::try_from_sql(
            "SELECT COUNT(DISTINCT item_id), COUNT(DISTINCT instance_id), COUNT(DISTINCT withdrawn) FROM inventory_v1"
        ).unwrap().sql().unwrap();
        let summary = studio::preview(&items, &sql, 0).unwrap();
        assert!(summary.partial_source && !summary.partial_result);
        assert_eq!(
            summary.rows,
            [[1000, 1, 1].map(|n| Some(Cell::Integer(n))).to_vec()]
        );
    }
}
