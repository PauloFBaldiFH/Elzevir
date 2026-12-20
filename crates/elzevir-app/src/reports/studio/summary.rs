// SPDX-License-Identifier: GPL-3.0-or-later
//! Reduce filtered detail pages from one snapshot, including cross-page duplicates.

use std::collections::{BTreeMap, BTreeSet};

use super::{Cell, ColumnCount, Definition, InventorySource, Preview, PreviewError};
use crate::reports::ReportReader;

const GROUP_LIMIT: usize = 100;
const DISTINCT_LIMIT: usize = 100_000;

// Inventory fields are integers or catalog codes. Option orders NULL first,
// and string ordering matches SQLite's default binary collation.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Value {
    Integer(i64),
    Text(String),
}

fn value(cell: &Option<Cell>) -> Result<Option<Value>, PreviewError> {
    Ok(match cell {
        None => None,
        Some(Cell::Integer(n)) => Some(Value::Integer(*n)),
        Some(Cell::Text(s)) => Some(Value::Text(s.clone())),
        _ => return Err(PreviewError::Unavailable),
    })
}

#[derive(Default, Clone)]
struct Measure {
    count: i64,
    seen: BTreeSet<Value>,
}

struct Summary {
    columns: Vec<String>,
    keys: Vec<usize>,
    distinct: Vec<bool>,
    groups: BTreeMap<Vec<Option<Value>>, Vec<Measure>>,
    remaining: usize,
    matched: usize,
}

impl Summary {
    fn new(detail: &mut Definition) -> Result<Self, PreviewError> {
        detail.sql().ok_or(PreviewError::Refused)?;
        let source = InventorySource::for_version(detail.version).ok_or(PreviewError::Refused)?;
        let count = detail.count.take().ok_or(PreviewError::Refused)?;
        let groups = std::mem::take(&mut detail.group_by);
        let columns = groups
            .iter()
            .map(|f| f.name().to_owned())
            .chain(detail.columns.iter().map(|&f| count.sql(f)))
            .collect();
        let distinct = detail
            .columns
            .iter()
            .map(|&field| count == ColumnCount::Distinct && source.row_key() != [field])
            .collect::<Vec<_>>();
        let mut keys = Vec::new();
        for key in groups {
            let index = detail
                .columns
                .iter()
                .position(|&f| f == key)
                .unwrap_or_else(|| {
                    detail.columns.push(key);
                    detail.columns.len() - 1
                });
            keys.push(index);
        }
        let mut groups = BTreeMap::new();
        if keys.is_empty() {
            groups.insert(Vec::new(), vec![Measure::default(); distinct.len()]);
        }
        Ok(Self {
            columns,
            keys,
            distinct,
            groups,
            remaining: DISTINCT_LIMIT,
            matched: 0,
        })
    }

    fn push(&mut self, row: &[Option<Cell>]) -> Result<(), PreviewError> {
        let key = self
            .keys
            .iter()
            .map(|&i| value(row.get(i).ok_or(PreviewError::Unavailable)?))
            .collect::<Result<Vec<_>, _>>()?;
        let full = self.groups.len() >= GROUP_LIMIT;
        let measures = match self.groups.entry(key) {
            std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::btree_map::Entry::Vacant(entry) if !full => {
                entry.insert(vec![Measure::default(); self.distinct.len()])
            }
            _ => return Err(PreviewError::Refused),
        };
        for (i, measure) in measures.iter_mut().enumerate() {
            let Some(item) = value(row.get(i).ok_or(PreviewError::Unavailable)?)? else {
                continue;
            };
            if self.distinct[i] {
                if !measure.seen.insert(item) {
                    continue;
                }
                self.remaining = self.remaining.checked_sub(1).ok_or(PreviewError::Refused)?;
            }
            measure.count += 1;
        }
        self.matched += 1;
        Ok(())
    }

    fn finish(self) -> Preview {
        let rows = self
            .groups
            .into_iter()
            .map(|(key, measures)| {
                key.into_iter()
                    .map(|v| {
                        v.map(|v| match v {
                            Value::Integer(n) => Cell::Integer(n),
                            Value::Text(s) => Cell::Text(s),
                        })
                    })
                    .chain(measures.into_iter().map(|m| Some(Cell::Integer(m.count))))
                    .collect()
            })
            .collect();
        Preview {
            columns: self.columns,
            rows,
            sampled: self.matched,
            partial_source: false,
            partial_result: false,
        }
    }
}

impl Definition {
    /// Count matching inventory rows across a single read transaction.
    ///
    /// # Errors
    /// Refuses invalid blocks, cancellation or excess groups or distinct values.
    /// Propagates snapshot failures without returning partial counts.
    pub fn full_summary(
        mut self,
        reader: &dyn ReportReader,
        parameter: i64,
        check: impl Fn() -> Result<(), PreviewError>,
    ) -> Result<Preview, PreviewError> {
        let mut summary = Summary::new(&mut self)?;
        reader.visit_inventory_snapshot(&self, parameter, &mut |page, _| {
            check()?;
            for row in &page.rows {
                summary.push(row)?;
            }
            Ok(())
        })?;
        check()?;
        Ok(summary.finish())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_share_a_distinct_budget_but_never_share_values() {
        let mut detail = Definition::try_from_sql("SELECT home_branch_id, COUNT(DISTINCT work_id), COUNT(DISTINCT hub_id) FROM inventory_v2 GROUP BY home_branch_id ORDER BY home_branch_id").unwrap();
        let mut counts = Summary::new(&mut detail).unwrap();
        assert!(detail.count.is_none() && detail.group_by.is_empty());
        let n = |i| Some(Cell::Integer(i));
        counts.remaining = 2;
        for branch in [2, 1, 2, 1] {
            counts.push(&[n(5), None, n(branch)]).unwrap();
        }
        assert_eq!(counts.remaining, 0);
        assert_eq!(
            counts.finish().rows,
            [vec![n(1), n(1), n(0)], vec![n(2), n(1), n(0)]]
        );
    }

    #[test]
    fn limits_refuse_new_values_and_groups_even_on_the_last_row() {
        let mut blocks = Definition::try_from_sql("SELECT work_id, COUNT(DISTINCT work_id) FROM inventory_v2 GROUP BY work_id ORDER BY work_id").unwrap();
        let mut counts = Summary::new(&mut blocks).unwrap();
        assert_eq!(blocks.columns.len(), 1);
        for id in 0..100 {
            counts.push(&[Some(Cell::Integer(id))]).unwrap();
        }
        counts.push(&[Some(Cell::Integer(0))]).unwrap();
        assert!(counts.push(&[Some(Cell::Integer(100))]).is_err());
        let mut blocks =
            Definition::try_from_sql("SELECT COUNT(DISTINCT work_id) FROM inventory_v2").unwrap();
        let mut counts = Summary::new(&mut blocks).unwrap();
        counts.remaining = 0;
        assert!(counts.push(&[Some(Cell::Integer(5))]).is_err());
    }
}
