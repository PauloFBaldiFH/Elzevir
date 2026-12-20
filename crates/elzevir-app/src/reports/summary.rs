// SPDX-License-Identifier: GPL-3.0-or-later
//! Reduce filtered detail pages from one snapshot, including cross-page duplicates.

use std::collections::{BTreeMap, BTreeSet};

use super::catalog::{ColumnAggregate, InventorySource};
use super::studio::{Cell, Definition, Preview, PreviewError};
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

fn value(cell: Option<&Cell>) -> Result<Option<Value>, PreviewError> {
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
    quantity: Option<i64>,
    seen: BTreeSet<Value>,
}

impl Measure {
    fn observe(&mut self, op: ColumnAggregate, item: &Value) -> Result<(), PreviewError> {
        let &Value::Integer(n) = item else {
            return Err(PreviewError::Unavailable);
        };
        let previous = self.quantity.unwrap_or(n);
        self.quantity = Some(match op {
            ColumnAggregate::Sum | ColumnAggregate::Avg => self
                .quantity
                .unwrap_or(0)
                .checked_add(n)
                .ok_or(PreviewError::Refused)?,
            ColumnAggregate::Min => previous.min(n),
            ColumnAggregate::Max => previous.max(n),
            ColumnAggregate::Present | ColumnAggregate::Distinct => {
                return Err(PreviewError::Unavailable);
            }
        });
        Ok(())
    }

    #[expect(
        clippy::cast_precision_loss,
        clippy::float_arithmetic,
        reason = "AVG returns SQLite REAL, while sums and counts stay exact integers"
    )]
    fn result(self, op: ColumnAggregate) -> Option<Cell> {
        match op {
            ColumnAggregate::Present | ColumnAggregate::Distinct => Some(Cell::Integer(self.count)),
            ColumnAggregate::Avg => Some(Cell::Real(self.quantity? as f64 / self.count as f64)),
            ColumnAggregate::Min | ColumnAggregate::Max | ColumnAggregate::Sum => {
                self.quantity.map(Cell::Integer)
            }
        }
    }
}

struct Summary {
    inputs: Vec<(usize, ColumnAggregate)>,
    columns: Vec<String>,
    keys: Vec<usize>,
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
        let pairs = count
            .measures(&detail.columns)
            .ok_or(PreviewError::Refused)?;
        detail.columns.clear();
        // Each input field is projected once even when several measures or a key use it.
        let mut index = |field| {
            detail
                .columns
                .iter()
                .position(|&f| f == field)
                .unwrap_or_else(|| {
                    detail.columns.push(field);
                    detail.columns.len() - 1
                })
        };
        let mut columns: Vec<_> = groups.iter().map(|f| f.name().to_owned()).collect();
        let mut inputs = Vec::new();
        for (field, op) in pairs {
            columns.push(op.sql(field));
            let reduction = if op == ColumnAggregate::Distinct && source.row_key() == [field] {
                ColumnAggregate::Present
            } else {
                op
            };
            inputs.push((index(field), reduction));
        }
        let keys: Vec<_> = groups.into_iter().map(index).collect();
        let mut groups = BTreeMap::new();
        if keys.is_empty() {
            groups.insert(Vec::new(), vec![Measure::default(); inputs.len()]);
        }
        Ok(Self {
            inputs,
            columns,
            keys,
            groups,
            remaining: DISTINCT_LIMIT,
            matched: 0,
        })
    }

    fn push(&mut self, row: &[Option<Cell>]) -> Result<(), PreviewError> {
        let key = self
            .keys
            .iter()
            .map(|&i| value(row.get(i).ok_or(PreviewError::Unavailable)?.as_ref()))
            .collect::<Result<Vec<_>, _>>()?;
        let full = self.groups.len() >= GROUP_LIMIT;
        let measures = match self.groups.entry(key) {
            std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::btree_map::Entry::Vacant(entry) if !full => {
                entry.insert(vec![Measure::default(); self.inputs.len()])
            }
            std::collections::btree_map::Entry::Vacant(_) => return Err(PreviewError::Refused),
        };
        for (measure, &(i, operation)) in measures.iter_mut().zip(&self.inputs) {
            let Some(item) = value(row.get(i).ok_or(PreviewError::Unavailable)?.as_ref())? else {
                continue;
            };
            if !matches!(
                operation,
                ColumnAggregate::Present | ColumnAggregate::Distinct
            ) {
                measure.observe(operation, &item)?;
            } else if operation == ColumnAggregate::Distinct {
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
                    .chain(
                        measures
                            .into_iter()
                            .zip(&self.inputs)
                            .map(|(m, &(_, op))| m.result(op)),
                    )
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
    fn mixed_measures_share_inputs_but_reduce_independently() {
        let sql = "SELECT hub_id, COUNT(work_id), AVG(item_count), MAX(item_count), COUNT(DISTINCT item_count), COUNT(hub_id)\nFROM work_holdings_v1\nGROUP BY hub_id\nORDER BY hub_id";
        let blocks = Definition::try_from_sql(sql).unwrap();
        let mut restored: Definition =
            serde_json::from_str(&serde_json::to_string(&blocks).unwrap()).unwrap();
        assert_eq!(restored.sql().unwrap(), sql);
        let mut summary = Summary::new(&mut restored).unwrap();
        assert_eq!(restored.columns.len(), 3);
        let n = |v| Some(Cell::Integer(v));
        for (work, items, hub) in [(1, 0, None), (2, 4, None), (3, 4, None), (4, 4, n(9))] {
            summary.push(&[n(work), n(items), hub]).unwrap();
        }
        assert_eq!(
            summary.finish().rows,
            [
                vec![
                    None,
                    n(3),
                    Some(Cell::Real(2.666_666_666_666_666_5)),
                    n(4),
                    n(2),
                    n(0)
                ],
                vec![n(9), n(1), Some(Cell::Real(4.0)), n(4), n(1), n(1)],
            ]
        );
    }

    #[test]
    fn per_column_operations_must_match_the_projection_and_budget() {
        for ops in [
            r#"[]"#,
            r#"["avg"]"#,
            r#"["avg","avg"]"#,
            r#"["avg","sum","max"]"#,
        ] {
            let json = format!(
                r#"{{"version":13,"columns":["item_count","item_count"],"count":{ops},"filter":null}}"#
            );
            let blocks: Definition = serde_json::from_str(&json).unwrap();
            assert!(blocks.sql().is_none());
        }
        let mut fields = Vec::new();
        for field in ["item_count", "withdrawn_count", "instance_count"] {
            for op in ["COUNT", "SUM", "AVG", "MIN", "MAX"] {
                fields.push(format!("{op}({field})"));
            }
        }
        fields.push("COUNT(work_id)".to_owned());
        let measures = fields.join(", ");
        assert!(
            Definition::try_from_sql(&format!("SELECT {measures} FROM work_holdings_v1")).is_ok()
        );
        assert!(
            Definition::try_from_sql(&format!(
                "SELECT hub_id, {measures} FROM work_holdings_v1 GROUP BY hub_id ORDER BY hub_id"
            ))
            .is_err()
        );
    }

    #[test]
    fn holdings_operations_use_each_row_including_zero_and_preserve_empty_results() {
        let n = |x| Some(Cell::Integer(x));
        for (op, expected) in [
            ("SUM", n(7)),
            ("AVG", Some(Cell::Real(1.75))),
            ("MIN", n(0)),
            ("MAX", n(5)),
        ] {
            let sql = format!("SELECT {op}(item_count)\nFROM work_holdings_v1");
            let mut blocks = Definition::try_from_sql(&sql).unwrap();
            assert_eq!(blocks.sql().unwrap(), sql);
            assert_eq!(
                Summary::new(&mut blocks.clone()).unwrap().finish().rows,
                [vec![None]]
            );
            let mut summary = Summary::new(&mut blocks).unwrap();
            for value in [n(5), None, n(0), n(1), n(1)] {
                summary.push(&[value]).unwrap();
            }
            assert_eq!(summary.finish().rows, [vec![expected]]);
            let grouped = format!(
                "SELECT work_id, {op}(item_count)\nFROM instance_holdings_v1\nGROUP BY work_id\nORDER BY work_id"
            );
            assert_eq!(
                Definition::try_from_sql(&grouped).unwrap().sql().unwrap(),
                grouped
            );
        }
    }

    #[test]
    fn invalid_measures_and_overflow_are_refused() {
        for expr in [
            "SUM(work_id)",
            "AVG(has_items)",
            "MIN(hub_id)",
            "MAX(DISTINCT item_count)",
            "SUM(item_count), MAX(instance_count), SUM(item_count)",
        ] {
            assert!(
                Definition::try_from_sql(&format!("SELECT {expr} FROM work_holdings_v1")).is_err()
            );
        }
        let mut blocks =
            Definition::try_from_sql("SELECT SUM(item_count) FROM work_holdings_v1").unwrap();
        let mut summary = Summary::new(&mut blocks).unwrap();
        summary.push(&[Some(Cell::Integer(i64::MAX))]).unwrap();
        assert!(summary.push(&[Some(Cell::Integer(1))]).is_err());
        blocks.columns = vec![crate::reports::catalog::Field::WorkId];
        assert!(Summary::new(&mut blocks).is_err());
    }

    #[test]
    fn empty_selection_and_null_keys_follow_sqlite_counts() {
        let mut detail =
            Definition::try_from_sql("SELECT COUNT(item_id) FROM inventory_v2").unwrap();
        let empty = Summary::new(&mut detail).unwrap().finish();
        assert_eq!(empty.rows, [vec![Some(Cell::Integer(0))]]);
        let mut grouped = Definition::try_from_sql("SELECT hub_id, COUNT(hub_id), COUNT(item_id) FROM inventory_v2 GROUP BY hub_id ORDER BY hub_id").unwrap();
        assert!(
            Summary::new(&mut grouped.clone())
                .unwrap()
                .finish()
                .rows
                .is_empty()
        );
        let mut counts = Summary::new(&mut grouped).unwrap();
        let n = |i| Some(Cell::Integer(i));
        counts.push(&[n(40), n(1)]).unwrap();
        counts.push(&[None, n(2)]).unwrap();
        counts.push(&[None, n(3)]).unwrap();
        let result = counts.finish();
        assert_eq!(result.sampled, 3);
        assert_eq!(
            result.rows,
            [vec![None, n(0), n(2)], vec![n(40), n(1), n(1)]]
        );
    }

    #[test]
    fn only_a_complete_single_field_row_key_can_skip_deduplication() {
        let mut detail =
            Definition::try_from_sql("SELECT COUNT(DISTINCT item_id) FROM inventory_v2").unwrap();
        let mut counts = Summary::new(&mut detail).unwrap();
        counts.remaining = 0;
        counts.push(&[Some(Cell::Integer(1))]).unwrap();
        let mut links =
            Definition::try_from_sql("SELECT COUNT(DISTINCT work_id) FROM work_subjects_v1")
                .unwrap();
        let mut counts = Summary::new(&mut links).unwrap();
        for _ in 0..2 {
            counts.push(&[Some(Cell::Integer(1))]).unwrap();
        }
        assert_eq!(counts.finish().rows, [vec![Some(Cell::Integer(1))]]);
    }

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
