// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's in-house uses (`statistics` rows of type `localuse`), read for the migration
//! (docs/specs/migration/koha-circulation.md, items 22 and 23).

use std::collections::BTreeMap;

use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

use super::circulation::{barcodes, row_item, zoned};
use super::dump::{Row, Table};
use super::{KohaItem, KohaPlan, number, text};

/// The uses of one Item at one branch at one moment; Koha's `statistics` has no key, so
/// the same moment can repeat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaLocalUse {
    /// `itemnumber`.
    pub item: KohaItem,
    /// `branch`, where it was used.
    pub branch: String,
    /// `datetime`, in the library's zone.
    pub used_at: String,
    /// How many rows have this Item, branch and moment.
    pub count: u32,
}

/// Reads the `localuse` rows of `statistics` into the plan, grouped by Item, branch and
/// moment, and how many uses the Items count without a row (`items.localuse`).
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, zone: &TimeZone, plan: &mut KohaPlan) {
    let rows = |table| tables.get(&table).map_or(&[][..], Vec::as_slice);
    let barcodes = barcodes(tables);
    let mut uses: BTreeMap<(u64, String, String), KohaLocalUse> = BTreeMap::new();
    let mut dated: BTreeMap<u64, u64> = BTreeMap::new();
    for row in rows(Table::Statistics) {
        // The dump keeps only `localuse` rows (dump.rs), so the type needs no check here.
        let Some((item, branch, used_at)) = (|| {
            Some((
                row_item(row, &barcodes)?,
                text(row, "branch")?,
                zoned(text(row, "datetime").as_deref(), zone)?,
            ))
        })() else {
            plan.local_uses_left += 1;
            continue;
        };
        *dated.entry(item.itemnumber).or_default() += 1;
        uses.entry((item.itemnumber, branch.clone(), used_at.clone()))
            .and_modify(|found| found.count = found.count.saturating_add(1))
            .or_insert(KohaLocalUse {
                item,
                branch,
                used_at,
                count: 1,
            });
    }
    plan.local_uses = uses.into_values().collect();
    plan.local_uses_undated = rows(Table::Items)
        .iter()
        .filter_map(|row| {
            let itemnumber = number(text(row, "itemnumber").as_deref())?;
            let counted = number(text(row, "localuse").as_deref())?;
            Some(counted.saturating_sub(dated.get(&itemnumber).copied().unwrap_or(0)))
        })
        .sum();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(cells: &[(&'static str, Option<&str>)]) -> Row {
        cells
            .iter()
            .map(|(column, value)| (*column, value.map(|text| text.as_bytes().to_vec())))
            .collect()
    }

    #[test]
    fn uses_group_by_moment_and_the_items_count_the_rest() {
        let use_row = |item: Option<&str>, at: Option<&str>| {
            row(&[
                ("datetime", at),
                ("branch", Some("CTR")),
                ("type", Some("localuse")),
                ("itemnumber", item),
            ])
        };
        let at = Some("2026-10-01 10:00:00");
        let tables = BTreeMap::from([
            (
                Table::Statistics,
                vec![
                    use_row(Some("100"), at),
                    use_row(Some("100"), at),
                    use_row(Some("100"), Some("2026-10-02 10:00:00")),
                    use_row(None, at),
                    use_row(Some("101"), None),
                ],
            ),
            (
                Table::Items,
                vec![
                    row(&[
                        ("itemnumber", Some("100")),
                        ("barcode", Some("B100")),
                        ("localuse", Some("5")),
                    ]),
                    row(&[("itemnumber", Some("101")), ("localuse", Some("1"))]),
                    row(&[("itemnumber", Some("102")), ("localuse", None)]),
                ],
            ),
        ]);
        let mut plan = KohaPlan::default();
        read(
            &tables,
            &TimeZone::get("America/Sao_Paulo").unwrap(),
            &mut plan,
        );
        let read: Vec<_> = plan
            .local_uses
            .iter()
            .map(|found| {
                (
                    found.item.barcode.as_deref(),
                    found.used_at.as_str(),
                    found.count,
                )
            })
            .collect();
        assert_eq!(
            read,
            [
                (
                    Some("B100"),
                    "2026-10-01T10:00:00-03:00[America/Sao_Paulo]",
                    2
                ),
                (
                    Some("B100"),
                    "2026-10-02T10:00:00-03:00[America/Sao_Paulo]",
                    1
                ),
            ]
        );
        assert_eq!(plan.local_uses_left, 2);
        // Item 100 counts 5 with 3 rows; 101 counts 1 whose row has no moment.
        assert_eq!(plan.local_uses_undated, 3);
    }
}
