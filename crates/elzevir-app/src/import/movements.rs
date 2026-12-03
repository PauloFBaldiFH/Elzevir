// SPDX-License-Identifier: GPL-3.0-or-later
//! Private projection of explicitly mapped loan events. Identity resolution belongs to the institution.
use super::table::{Delimiter, Encoding, MAX_TABLE_COLUMNS, TableReader};
use jiff::Zoned;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Read,
};

/// Maximum movements submitted in one transaction.
pub const MAX_ROWS: usize = 4096;
const MAX_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Column {
    Loan,
    Patron,
    Item,
    Status,
    Issued,
    Due,
    Returned,
    Renewals,
    Renewed,
    OnSite,
    Omit,
}

/// Approved interpretation of one source member. Branches are explicit native defaults.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    version: u8,
    /// Exact original bytes selected by the operator.
    pub source_sha256: String,
    /// Namespace of external loan identifiers.
    pub loan_agency: String,
    /// Namespace of imported patron identifiers.
    pub patron_agency: String,
    /// Assigning system of external item identifiers.
    pub item_system: String,
    /// Native issuing branch for this selection.
    pub branch: i64,
    /// Native return branch for closed movements in this selection.
    pub return_branch: i64,
    open_status: String,
    returned_status: String,
    delimiter: Delimiter,
    encoding: Encoding,
    columns: Vec<Column>,
}

fn valid_key(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 256
        && value.trim() == value
        && !value.chars().any(char::is_control)
}
impl Plan {
    /// Read a bounded recipe requiring an explicit decision for every column.
    /// # Errors
    /// Invalid bindings, size, or vocabulary.
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > 65536 {
            return Err("movement plan too large".into());
        }
        let p: Self = serde_json::from_slice(bytes).map_err(|_| "invalid movement plan")?;
        p.validate()?;
        Ok(p)
    }
    fn validate(&self) -> Result<(), String> {
        let mapped: BTreeSet<_> = self
            .columns
            .iter()
            .filter(|&&c| c != Column::Omit)
            .collect();
        if self.version != 1
            || self.source_sha256.len() != 64
            || !self
                .source_sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            || self.columns.len() > MAX_TABLE_COLUMNS
            || mapped.len() != 10
            || mapped.len() != self.columns.iter().filter(|&&c| c != Column::Omit).count()
            || self.branch <= 0
            || self.return_branch <= 0
            || self.open_status == self.returned_status
            || [
                &self.loan_agency,
                &self.patron_agency,
                &self.open_status,
                &self.returned_status,
            ]
            .iter()
            .any(|s| !valid_key(s))
            || !valid_key(&self.item_system)
        {
            return Err("invalid movement bindings".into());
        }
        Ok(())
    }
}

/// Typed movement whose private keys are used solely to resolve native relationships.
#[derive(Clone, Eq, PartialEq)]
pub struct Row {
    /// Original logical position including header.
    pub number: u64,
    /// Qualified by the loan agency.
    pub loan: String,
    /// Qualified by the patron agency.
    pub patron: String,
    /// Qualified by the reviewed item key.
    pub item: String,
    /// Source checkout time.
    pub issued: Zoned,
    /// Last approved due time.
    pub due: Zoned,
    /// Closed movement evidenced by both status and date.
    pub returned: Option<Zoned>,
    /// Explicit renewal count.
    pub renewals: u32,
    /// Latest renewal of the loan.
    pub renewed: Option<Zoned>,
    /// Whether this was an on-site loan.
    pub on_site: bool,
}
impl std::fmt::Debug for Row {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Movement")
            .field("number", &self.number)
            .finish_non_exhaustive()
    }
}
fn moment(value: &str) -> Option<Zoned> {
    let parts = jiff::fmt::temporal::Pieces::parse(value).ok()?;
    parts.time()?;
    parts.offset()?;
    if parts.time_zone_annotation().is_some() {
        value.parse().ok()
    } else {
        Some(
            value
                .parse::<jiff::Timestamp>()
                .ok()?
                .to_zoned(jiff::tz::TimeZone::UTC),
        )
    }
}

fn project(p: &Plan, cells: &[String], number: u64) -> Option<Row> {
    if cells.len() != p.columns.len() {
        return None;
    }
    let fields: BTreeMap<_, _> = p
        .columns
        .iter()
        .copied()
        .zip(cells.iter().map(String::as_str))
        .collect();
    let field = |c| fields.get(&c).copied();
    let key = |c| field(c).filter(|v| valid_key(v)).map(str::to_owned);
    let issued: Zoned = moment(field(Column::Issued)?)?;
    let due: Zoned = moment(field(Column::Due)?)?;
    let returned = match (field(Column::Status)?, field(Column::Returned)?) {
        (s, "") if s == p.open_status => None,
        (s, time) if s == p.returned_status => Some(moment(time)?),
        _ => return None,
    };
    let renewals: u32 = field(Column::Renewals)?.parse().ok()?;
    let renewed = match (renewals, field(Column::Renewed)?) {
        (_, "") if returned.is_some() => None,
        (0, "") => None,
        (0, _) => return None,
        (_, time) => Some(moment(time)?),
    };
    if due < issued
        || returned.as_ref().is_some_and(|v| v < issued)
        || renewed
            .as_ref()
            .is_some_and(|v| v < issued || v > due || returned.as_ref().is_some_and(|r| v > r))
    {
        return None;
    }
    Some(Row {
        number,
        loan: key(Column::Loan)?,
        patron: key(Column::Patron)?,
        item: key(Column::Item)?,
        issued,
        due,
        returned,
        renewals,
        renewed,
        on_site: field(Column::OnSite)?.parse().ok()?,
    })
}

/// Events and their verified interpretation. Only the bounded reader can construct this value.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Document {
    plan: Plan,
    rows: Vec<Row>,
}

impl Document {
    /// Mapping checked against the complete original.
    #[must_use]
    pub fn plan(&self) -> &Plan {
        &self.plan
    }
    /// Immutable private events in source order.
    #[must_use]
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }
}

/// Read the whole source before making any movement available to the native adapter.
/// # Errors
/// Inconsistent or duplicate events and exhausted limits refuse the complete selection.
pub fn prepare(input: impl Read, p: Plan) -> Result<Document, String> {
    p.validate()?;
    let mut bytes = Vec::new();
    input
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "movement source unavailable")?;
    if bytes.len() as u64 > MAX_BYTES
        || super::independent::source_digest(&bytes) != p.source_sha256
    {
        return Err("movement source size or digest changed".into());
    }
    let mut table = TableReader::new(bytes.as_slice(), p.delimiter, p.encoding)
        .map_err(|_| "invalid movement source")?;
    let header = table
        .next()
        .ok_or("missing movement header")?
        .map_err(|_| "invalid movement header")?;
    if header.cells.len() != p.columns.len() {
        return Err("movement header width differs from plan".into());
    }
    let mut rows = Vec::new();
    let mut ids = BTreeSet::new();
    for row in table {
        let r = row.map_err(|e| format!("invalid movement table at row {}", e.row))?;
        if rows.len() >= MAX_ROWS {
            return Err("movement row limit exceeded".into());
        }
        let event = project(&p, &r.cells, r.number)
            .ok_or_else(|| format!("row {}: invalid movement evidence", r.number))?;
        if !ids.insert(event.loan.clone()) {
            return Err(format!("row {}: duplicate movement identity", r.number));
        }
        rows.push(event);
    }
    if rows.is_empty() {
        return Err("empty movement source".into());
    }
    Ok(Document { plan: p, rows })
}

/// Only aggregate counts and a stamp leave the institution.
#[derive(Default, Serialize)]
pub struct Review {
    /// New open loans.
    pub open: usize,
    /// New returns retaining the patron.
    pub identified: usize,
    /// New returns omitting the patron under native privacy policy.
    pub anonymous: usize,
    /// Receipts from an identical source and mapping.
    pub already_imported: usize,
    /// Reviewed native facts and private source revision.
    pub stamp: String,
}

/// Reviewed command for the native writer.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Command {
    /// Source installation.
    pub origin: String,
    /// Immutable events prepared from the verified original.
    pub document: Document,
    /// Institution time zone for native dates.
    pub zone: jiff::tz::TimeZone,
    /// Institution reading history retention period.
    pub history_days: Option<u32>,
    /// Expected observation on the writer.
    pub stamp: String,
}
