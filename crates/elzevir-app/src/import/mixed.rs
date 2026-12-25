// SPDX-License-Identifier: GPL-3.0-or-later
//! Source-local dependency review for explicitly mapped mixed datasets.
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::BufRead;

use serde::{Deserialize, Serialize};

use super::{postgres, preview::MAX_IMPORT_FILE_BYTES};

/// Classes whose source rows the operator wants to review.
#[derive(Debug, Clone, Copy, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Class {
    /// Descriptions and their items.
    Catalog,
    /// Independent registrations.
    Patrons,
    /// Independent headings.
    Authorities,
}

impl std::str::FromStr for Class {
    type Err = &'static str;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "catalog" => Ok(Self::Catalog),
            "patrons" => Ok(Self::Patrons),
            "authorities" => Ok(Self::Authorities),
            _ => Err("expected catalog, patrons or authorities"),
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Reader {
    #[default]
    PostgresCopy,
    MariadbValues,
}

/// Explicit bindings. Each role can name its own source table and key columns.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    version: u32,
    #[serde(default)]
    reader: Reader,
    #[serde(default)]
    members: Members,
    descriptions: Option<Entity>,
    items: Option<Item>,
    patrons: Option<Entity>,
    authorities: Option<Entity>,
    contributions: Option<Contribution>,
    movements: Option<Movement>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Members {
    descriptions: Option<String>,
    items: Option<String>,
    patrons: Option<String>,
    authorities: Option<String>,
    contributions: Option<String>,
    movements: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entity {
    table: String,
    id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Item {
    table: String,
    id: String,
    description: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Contribution {
    table: String,
    description: String,
    authority: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Movement {
    table: String,
    id: String,
    patron: String,
    item: String,
    returned: String,
}

/// Rows with all source-local dependencies, and rows requiring resolution.
#[derive(Default, Debug, Serialize)]
pub struct Counts {
    /// Rows with unique, complete source keys and dependencies.
    pub ready: usize,
    /// Rows with missing or conflicting keys.
    pub pending: usize,
}

/// Aggregate counts for the selected classes and their relationships.
#[derive(Default, Debug, Serialize)]
pub struct Report {
    /// Classes requested by the operator.
    pub classes: Vec<Class>,
    /// Whether circulation dependencies were requested.
    pub include_movements: bool,
    /// Members scanned in deterministic order.
    pub source_members: Vec<String>,
    /// Source rows outside the selected bindings, including unrecognized tables.
    pub outside_selection: u64,
    /// Bibliographic descriptions.
    pub descriptions: Counts,
    /// Items and their descriptions.
    pub items: Counts,
    /// Patron registrations.
    pub patrons: Counts,
    /// Authority records.
    pub authorities: Counts,
    /// Typed references from descriptions to authorities.
    pub contributions: Counts,
    /// Resolved movements with a null return date.
    pub open: usize,
    /// Resolved movements with a valid return date.
    pub returned: usize,
    /// Transactions referencing patrons and items.
    pub movements: Counts,
}

#[derive(Default)]
struct Dataset<'a> {
    table: &'a str,
    member: &'a str,
    columns: Vec<&'a str>,
    rows: Vec<[String; 4]>,
}

impl<'a> Dataset<'a> {
    fn bind<const N: usize>(
        binding: Option<(&'a String, [&'a String; N])>,
    ) -> Result<Self, String> {
        let Some((table, keys)) = binding else {
            return Ok(Self::default());
        };
        let columns: Vec<_> = keys.iter().map(|s| s.as_str()).collect();
        if table.is_empty()
            || columns.iter().any(|name| name.is_empty())
            || columns.iter().collect::<BTreeSet<_>>().len() != N
        {
            return Err("missing or repeated key column in source binding".into());
        }
        Ok(Self {
            table,
            member: "",
            columns,
            rows: Vec::new(),
        })
    }

    fn positions(&self, columns: &[String]) -> Result<Vec<usize>, &'static str> {
        self.columns
            .iter()
            .map(|name| {
                columns
                    .iter()
                    .position(|column| column == name)
                    .ok_or("missing mapped column")
            })
            .collect()
    }

    fn identities(&self, eligible: impl Fn(&[String; 4]) -> bool) -> (Counts, BTreeSet<&str>) {
        let mut ids = HashMap::new();
        for row in &self.rows {
            ids.entry(row[0].as_str())
                .and_modify(|unique| *unique = false)
                .or_insert(true);
        }
        let valid: BTreeSet<_> = self
            .rows
            .iter()
            .filter(|row| {
                !row[0].is_empty() && ids.get(row[0].as_str()) == Some(&true) && eligible(row)
            })
            .map(|row| row[0].as_str())
            .collect();
        (counts(self.rows.len(), valid.len()), valid)
    }
}

fn counts(total: usize, ready: usize) -> Counts {
    Counts {
        ready,
        pending: total - ready,
    }
}

fn entity(e: &Entity) -> (&String, [&String; 1]) {
    (&e.table, [&e.id])
}

/// Read the entire mapped source before returning any counts. Only mapped key cells enter memory.
/// # Errors
/// Rejects unsupported plans, missing selected roots, ambiguous layouts and input limits.
pub fn review(
    input: impl BufRead,
    plan: &Plan,
    classes: &[Class],
    movements: bool,
) -> Result<Report, String> {
    let mut source = Some(input);
    review_set("", plan, classes, movements, |digest| {
        if !digest.is_empty() {
            return Err("additional source set member required".into());
        }
        source
            .take()
            .ok_or_else(|| "source already consumed".into())
    })
}

/// Review tables from one installation, opening each selected member exactly once.
/// # Errors
/// Missing or conflicting bindings, input limits, interrupted reads or failed verification.
pub fn review_set<R: BufRead>(
    primary: &str,
    plan: &Plan,
    classes: &[Class],
    movements: bool,
    mut open: impl FnMut(&str) -> Result<R, String>,
) -> Result<Report, String> {
    let selected: BTreeSet<_> = classes.iter().collect();
    if plan.version != 1 || selected.is_empty() || selected.len() != classes.len() {
        return Err("invalid version or class selection".into());
    }
    let catalog = selected.contains(&Class::Catalog);
    let patrons = selected.contains(&Class::Patrons);
    let authorities = selected.contains(&Class::Authorities);
    if (catalog && plan.descriptions.is_none())
        || (patrons && plan.patrons.is_none())
        || (authorities && plan.authorities.is_none())
        || (movements && plan.movements.is_none())
    {
        return Err("missing selected class binding".into());
    }

    let mut datasets = [
        Dataset::bind(plan.descriptions.as_ref().filter(|_| catalog).map(entity))?,
        Dataset::bind(
            plan.items
                .as_ref()
                .filter(|_| catalog)
                .map(|r| (&r.table, [&r.id, &r.description])),
        )?,
        Dataset::bind(plan.patrons.as_ref().filter(|_| patrons).map(entity))?,
        Dataset::bind(
            plan.authorities
                .as_ref()
                .filter(|_| authorities)
                .map(entity),
        )?,
        Dataset::bind(
            plan.contributions
                .as_ref()
                .filter(|_| catalog)
                .map(|r| (&r.table, [&r.description, &r.authority])),
        )?,
        Dataset::bind(
            plan.movements
                .as_ref()
                .filter(|_| movements)
                .map(|r| (&r.table, [&r.id, &r.patron, &r.item, &r.returned])),
        )?,
    ];
    let m = &plan.members;
    let bindings = [
        &m.descriptions,
        &m.items,
        &m.patrons,
        &m.authorities,
        &m.contributions,
        &m.movements,
    ];
    let mut members = BTreeSet::from([primary]);
    for (dataset, binding) in datasets.iter_mut().zip(bindings) {
        if let Some(digest) = binding
            && (digest.len() != 64
                || !digest
                    .bytes()
                    .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)))
        {
            return Err("invalid bound member digest".into());
        }
        if !dataset.table.is_empty() {
            dataset.member = binding.as_deref().unwrap_or(primary);
            members.insert(dataset.member);
        }
    }
    let mut row_count = 0;
    let mut outside = 0;
    let mut key_bytes = 0;
    for member in &members {
        let input = open(member)?;
        outside += match plan.reader {
            Reader::PostgresCopy => read_source(input, &mut datasets, member, &mut row_count)?,
            Reader::MariadbValues => {
                read_values(input, &mut datasets, member, &mut row_count, &mut key_bytes)?
            }
        };
    }
    let mut report = reconcile(&datasets, classes, movements, outside);
    report.source_members = members
        .into_iter()
        .filter(|m| !m.is_empty())
        .map(str::to_owned)
        .collect();
    Ok(report)
}

fn read_source(
    input: impl BufRead,
    datasets: &mut [Dataset],
    member: &str,
    row_count: &mut usize,
) -> Result<u64, String> {
    let mut layouts = BTreeMap::new();
    for (index, dataset) in datasets
        .iter()
        .enumerate()
        .filter(|(_, d)| !d.table.is_empty() && d.member == member)
    {
        if layouts.insert(dataset.table, (index, None)).is_some() {
            return Err("table selected for multiple roles".into());
        }
    }
    let inventory = postgres::scan(input, MAX_IMPORT_FILE_BYTES, |table, columns, data| {
        let Some((index, layout)) = layouts.get_mut(table) else {
            return Ok(());
        };
        let dataset = datasets.get_mut(*index).ok_or("invalid dataset index")?;
        if layout.is_none() {
            *layout = Some(dataset.positions(columns)?);
        }
        *row_count += 1;
        if *row_count > 500_000 {
            return Err("mixed review row limit exceeded");
        }
        let mut row: [String; 4] = Default::default();
        for (i, value) in data.split(|b| *b == b'\t').enumerate() {
            if let Some(slot) = layout.iter().flatten().position(|position| *position == i) {
                if slot == 3 {
                    row[3].push_str(movement_status(value));
                    continue;
                }
                if value == br"\N" {
                    continue;
                }
                if value.len() > 256 || value.contains(&b'\\') {
                    return Err("unsupported source key length or escape");
                }
                let cell = row.get_mut(slot).ok_or("unsupported key width")?;
                cell.push_str(
                    std::str::from_utf8(value).map_err(|_| "invalid source key encoding")?,
                );
            }
        }
        dataset.rows.push(row);
        Ok(())
    })
    .map_err(|error| error.to_string())?;
    for d in datasets
        .iter()
        .filter(|d| !d.table.is_empty() && d.member == member)
    {
        d.positions(
            &inventory
                .tables
                .get(d.table)
                .ok_or("missing mapped table")?
                .columns,
        )?;
    }
    Ok(inventory
        .tables
        .iter()
        .filter(|(name, _)| !layouts.contains_key(name.as_str()))
        .map(|(_, table)| table.rows)
        .sum())
}

fn read_values(
    input: impl BufRead,
    datasets: &mut [Dataset],
    member: &str,
    row_count: &mut usize,
    key_bytes: &mut usize,
) -> Result<u64, String> {
    use super::koha_sql::DumpProblem;
    let (bindings, mut rows): (Vec<_>, Vec<_>) = datasets
        .iter_mut()
        .filter(|d| !d.table.is_empty() && d.member == member)
        .map(|d| ((d.table, d.columns.as_slice()), &mut d.rows))
        .unzip();
    super::inspection::mariadb_rows(input, &bindings, |index, cells| {
        *row_count += 1;
        if *row_count > 500_000 {
            return Err(DumpProblem::Limit("mixed review rows"));
        }
        let mut row: [String; 4] = Default::default();
        for (slot, (field, cell)) in row.iter_mut().zip(cells.iter_mut()).enumerate() {
            let bytes = cell.take();
            if slot == 3 {
                *field = match bytes.as_deref() {
                    None => "open",
                    Some(date) if valid_sql_return(date) => "returned",
                    _ => "",
                }
                .into();
            } else if let Some(bytes) = bytes {
                if bytes.len() > 256 {
                    return Err(DumpProblem::Limit("mixed source key bytes"));
                }
                *key_bytes += bytes.len();
                if *key_bytes > 48 * 1024 * 1024 {
                    return Err(DumpProblem::Limit("mixed review key bytes"));
                }
                *field = String::from_utf8(bytes)
                    .map_err(|_| DumpProblem::Syntax("invalid source key encoding"))?;
            }
        }
        rows.get_mut(index)
            .ok_or(DumpProblem::Syntax("invalid mapped role"))?
            .push(row);
        Ok(())
    })
}

fn valid_sql_return(bytes: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    match bytes.len() {
        10 => text.parse::<jiff::civil::Date>().is_ok(),
        19 if bytes.get(10) == Some(&b' ') => text.parse::<jiff::civil::DateTime>().is_ok(),
        _ => false,
    }
}

// A text COPY null denotes an open loan. Blank or malformed dates require review.
fn movement_status(value: &[u8]) -> &'static str {
    if value == br"\N" {
        return "open";
    }
    if value.len() == 10
        && std::str::from_utf8(value).is_ok_and(|text| text.parse::<jiff::civil::Date>().is_ok())
    {
        return "returned";
    }
    ""
}

fn reconcile(
    datasets: &[Dataset; 6],
    classes: &[Class],
    include_movements: bool,
    outside_selection: u64,
) -> Report {
    let [desc, units, people, headings, links, loans] = datasets;
    let (descriptions, titles) = desc.identities(|_| true);
    let (items, copies) = units.identities(|row| titles.contains(row[1].as_str()));
    let (patrons, cards) = people.identities(|_| true);
    let (authorities, names) = headings.identities(|_| true);
    let ready = links
        .rows
        .iter()
        .filter(|row| titles.contains(row[0].as_str()) && names.contains(row[1].as_str()))
        .count();
    let contributions = counts(links.rows.len(), ready);
    let mut active_claims = HashMap::new();
    for row in loans
        .rows
        .iter()
        .filter(|row| row[3] == "open" && !row[2].is_empty())
    {
        *active_claims.entry(row[2].as_str()).or_insert(0usize) += 1;
    }
    let (movements, resolved) = loans.identities(|row| {
        let status_resolved = match row[3].as_str() {
            "open" => active_claims.get(row[2].as_str()) == Some(&1),
            "returned" => true,
            _ => false,
        };
        status_resolved && cards.contains(row[1].as_str()) && copies.contains(row[2].as_str())
    });
    let open = loans
        .rows
        .iter()
        .filter(|row| row[3] == "open" && resolved.contains(row[0].as_str()))
        .count();
    Report {
        open,
        returned: movements.ready - open,
        classes: classes.to_vec(),
        source_members: Vec::new(),
        include_movements,
        outside_selection,
        descriptions,
        items,
        patrons,
        authorities,
        contributions,
        movements,
    }
}
