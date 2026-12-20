// SPDX-License-Identifier: GPL-3.0-or-later
//! Evidence from the displayed branch rows only (docs/specs/operations/reports.md).

use super::catalog::{BranchSource, Field};
use super::studio::{Cell, Definition, Preview};

/// One selected column across the rows displayed in a circulation preview.
#[derive(Debug, PartialEq, Eq)]
pub struct Measure {
    /// Which recorded events are counted.
    pub field: Field,
    /// The sum of the displayed nonnegative SQLite integers, without rounding.
    pub events: u128,
    /// Number of displayed branches reporting at least one such event.
    pub with_activity: usize,
}

/// Summarize the authorized Studio preview alongside its executed definition.
/// The assigned source guarantees one row per branch, even without a name
/// column. Never join or merge by name. Empty results have no subtotals.
/// Suppress the whole explanation for another source, missing measures or
/// inconsistent data, leaving Studio's own result untouched.
#[must_use]
pub fn circulation(blocks: &Definition, preview: &Preview) -> Option<Vec<Measure>> {
    if blocks.version != BranchSource::Circulation as u8
        || preview.rows.len() > preview.sampled
        || preview
            .rows
            .iter()
            .any(|row| row.len() != blocks.columns.len())
        || !blocks
            .columns
            .iter()
            .map(|f| f.name())
            .eq(preview.columns.iter().map(String::as_str))
    {
        return None;
    }

    let mut measures = Vec::new();
    for (index, &field) in blocks.columns.iter().enumerate() {
        if blocks.columns.get(..index)?.contains(&field) {
            return None;
        }
        match field {
            Field::BranchName => {
                if !preview
                    .rows
                    .iter()
                    .all(|row| matches!(row.get(index), Some(Some(Cell::Text(_)))))
                {
                    return None;
                }
                continue;
            }
            Field::Checkouts | Field::Returns | Field::LocalUses => {}
            _ => return None,
        }
        let mut events = 0_u128;
        let mut with_activity = 0;
        for row in &preview.rows {
            let Some(Cell::Integer(value)) = row.get(index)? else {
                return None;
            };
            events = events.checked_add(u128::try_from(*value).ok()?)?;
            with_activity += usize::from(*value > 0);
        }
        measures.push(Measure {
            field,
            events,
            with_activity,
        });
    }
    if measures.is_empty() {
        return None;
    }
    if preview.rows.is_empty() {
        measures.clear();
    }
    Some(measures)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (Definition, Preview) {
        let blocks = Definition {
            count: None,
            group_by: Vec::new(),
            version: BranchSource::Circulation as u8,
            columns: vec![Field::Returns, Field::BranchName, Field::LocalUses],
            filter: None,
        };
        let row = |n| {
            vec![
                Some(Cell::Integer(i64::MAX)),
                Some(Cell::Text("<same>".into())),
                Some(Cell::Integer(n)),
            ]
        };
        let preview = Preview {
            columns: blocks.columns.iter().map(|f| f.name().into()).collect(),
            rows: vec![row(0), row(5), row(2)],
            sampled: 1000,
            partial_source: true,
            partial_result: true,
        };
        (blocks, preview)
    }

    #[test]
    fn circulation_explanation_counts_visible_rows_even_with_equal_labels_and_large_values() {
        let (blocks, preview) = fixture();
        let expected = vec![
            Measure {
                field: Field::Returns,
                events: 3 * u128::from(i64::MAX.unsigned_abs()),
                with_activity: 3,
            },
            Measure {
                field: Field::LocalUses,
                events: 7,
                with_activity: 2,
            },
        ];
        assert_eq!(circulation(&blocks, &preview).unwrap(), expected);
        let (mut blocks, mut preview) = fixture();
        blocks.columns.remove(1);
        preview.columns.remove(1);
        for row in &mut preview.rows {
            row.remove(1);
        }
        assert_eq!(circulation(&blocks, &preview).unwrap(), expected);
    }

    #[test]
    fn circulation_explanation_distinguishes_empty_rows_zero_activity_and_no_measure() {
        let (mut blocks, mut data) = fixture();
        data.rows.truncate(1);
        let counts = circulation(&blocks, &data).unwrap();
        assert_eq!(counts[1].events, 0);
        assert_eq!(counts[1].with_activity, 0);
        data.rows.clear();
        assert_eq!(circulation(&blocks, &data), Some(vec![]));
        blocks.columns = vec![Field::BranchName];
        data.columns = vec![Field::BranchName.name().into()];
        assert!(circulation(&blocks, &data).is_none());
    }

    #[test]
    fn circulation_explanation_refuses_the_entire_inconsistent_projection() {
        for cell in [
            None,
            Some(Cell::Integer(-1)),
            Some(Cell::Text("1".into())),
            Some(Cell::Real(1.0)),
        ] {
            let (blocks, mut data) = fixture();
            data.rows[2][2] = cell;
            assert!(circulation(&blocks, &data).is_none());
        }
        let (mut blocks, mut data) = fixture();
        blocks.version = BranchSource::Patrons as u8;
        assert!(circulation(&blocks, &data).is_none());
        blocks.version = BranchSource::Circulation as u8;
        data.columns.swap(0, 2);
        assert!(circulation(&blocks, &data).is_none());
        data.columns.swap(0, 2);
        data.rows[0].clear();
        assert!(circulation(&blocks, &data).is_none());
    }
}
