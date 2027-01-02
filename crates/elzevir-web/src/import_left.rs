// SPDX-License-Identifier: GPL-3.0-or-later
//! "What stayed only in the original record", in words, for the import screens and for the
//! terminal (docs/specs/catalog/marc-coverage.md, items 10 to 14).

use elzevir_app::import::left::{LeftInSource, LeftLine};
use elzevir_app::marc_mapping::LeftPart;
use elzevir_data::marc_coverage::Coverage;
use elzevir_web_templates::{I18n, ImportLeft, ImportLeftField, ImportLeftGroup};

/// The report in the language of `t`; `None` when nothing was measured, as in a spreadsheet.
/// `record` names a record by its position in the file, counted from 0.
#[must_use]
pub fn left_view(
    t: &I18n,
    left: &LeftInSource,
    record: impl Fn(u64) -> String,
) -> Option<ImportLeft> {
    if left.measured() == 0 && left.unmeasured() == 0 {
        return None;
    }
    let lines = left.lines();
    let group = |heading: &str, wanted: fn(&LeftLine) -> bool| {
        let fields: Vec<_> = (lines.iter().filter(|line| wanted(line)))
            .map(|line| field(t, line))
            .collect();
        (!fields.is_empty()).then(|| ImportLeftGroup {
            heading: t.get(heading),
            fields,
        })
    };
    let groups = [
        group("import-left-place", |line| {
            matches!(line.coverage, Some(Coverage::Read | Coverage::SourceOnly))
        }),
        group("import-left-unconverted", |line| {
            line.coverage == Some(Coverage::NotConverted)
        }),
        group("import-left-local", |line| line.coverage.is_none()),
    ];
    let named = left.named_prices();
    Some(ImportLeft {
        nothing: left.is_empty(),
        groups: groups.into_iter().flatten().collect(),
        prices: (left.prices() > 0)
            .then(|| t.get_numbers("import-left-prices", &[("items", left.prices())])),
        priced: named
            .iter()
            .map(|price| {
                let item = u64::try_from(price.item).unwrap_or(u64::MAX);
                t.get_numbers_and_texts(
                    "import-left-price",
                    &[("item", item.saturating_add(1))],
                    &[("record", &record(price.record))],
                )
            })
            .collect(),
        more: (left.prices() > named.len() as u64)
            .then(|| t.get_numbers("import-left-prices-more", &[("shown", named.len() as u64)])),
        unnumbered: (left.unnumbered() > 0)
            .then(|| t.get_numbers("import-left-unnumbered", &[("items", left.unnumbered())])),
        unmeasured: (left.unmeasured() > 0)
            .then(|| t.get_numbers("import-left-unmeasured", &[("records", left.unmeasured())])),
    })
}

/// One field: its tag, its name with the part that stayed, and how many records have it.
fn field(t: &I18n, line: &LeftLine) -> ImportLeftField {
    let name = if line.coverage.is_none() {
        t.get("import-left-local-field")
    } else {
        t.get(&format!("marc-field-{}", line.tag))
    };
    let name = match line.part {
        LeftPart::Whole => name,
        LeftPart::AfterFirst => t.get_with("import-left-after-first", "name", &name),
        LeftPart::Subfields => {
            let codes: Vec<String> = line.codes.iter().map(|code| format!("${code}")).collect();
            t.get_numbers_and_texts(
                "import-left-parts",
                &[("count", codes.len() as u64)],
                &[("name", &name), ("codes", &codes.join(" "))],
            )
        }
    };
    ImportLeftField {
        tag: line.tag.clone(),
        name,
        records: line.records,
    }
}

/// The same report as lines for a terminal.
#[must_use]
pub fn left_text(t: &I18n, left: &LeftInSource, record: impl Fn(u64) -> String) -> Vec<String> {
    let Some(view) = left_view(t, left, record) else {
        return Vec::new();
    };
    let mut lines = vec![t.get("import-left")];
    if view.nothing {
        lines.push(format!("  {}", t.get("import-left-none")));
        lines.extend(view.unnumbered.iter().map(|text| format!("  {text}")));
        return lines;
    }
    for group in &view.groups {
        lines.push(format!("  {}", group.heading));
        for field in &group.fields {
            let records = t.get_numbers("import-left-records", &[("records", field.records)]);
            lines.push(format!("    {}  {}: {records}", field.tag, field.name));
        }
    }
    if let Some(prices) = &view.prices {
        lines.push(format!("  {prices}"));
        lines.extend(view.priced.iter().map(|price| format!("    {price}")));
        lines.extend(view.more.iter().map(|more| format!("    {more}")));
    }
    lines.extend(view.unnumbered.iter().map(|text| format!("  {text}")));
    lines.extend(view.unmeasured.iter().map(|text| format!("  {text}")));
    lines
}

/// The same report for the downloaded file, without words.
pub(crate) fn left_json(left: &LeftInSource) -> serde_json::Value {
    let fields: Vec<_> = (left.lines().iter())
        .map(|line| {
            serde_json::json!({
                "tag": line.tag,
                "status": match line.coverage {
                    Some(Coverage::Read) => "read_in_part",
                    Some(Coverage::SourceOnly) => "source_only",
                    Some(Coverage::NotConverted) => "not_converted",
                    Some(Coverage::System) => "system",
                    None => "local",
                },
                "after_first": line.part == LeftPart::AfterFirst,
                "subfields": line.codes.iter().collect::<String>(),
                "records": line.records,
            })
        })
        .collect();
    serde_json::json!({
        "fields": fields,
        "prices_unread": left.prices(),
        "prices": left.named_prices(),
        "items_without_call_number": left.unnumbered(),
        "unmeasured": left.unmeasured(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use elzevir_data::marc_coverage::MARC_COVERAGE;
    use std::collections::BTreeSet;

    /// Every field that the report can name has its name in both languages.
    #[test]
    fn every_field_of_the_report_has_a_name_in_both_languages() {
        for t in [I18n::english().unwrap(), I18n::portuguese().unwrap()] {
            let mut missing = BTreeSet::new();
            for line in &MARC_COVERAGE {
                let key = format!("marc-field-{}", line.tag);
                let reported = match line.coverage {
                    Coverage::System => false,
                    Coverage::Read => {
                        !line.left.is_empty()
                            || line.occurrences != elzevir_data::marc_coverage::Occurrences::All
                            || matches!(line.tag, "007" | "008" | "024")
                    }
                    Coverage::SourceOnly | Coverage::NotConverted => true,
                };
                if reported && !t.has(&key) {
                    missing.insert(line.tag);
                }
            }
            assert!(missing.is_empty(), "{missing:?}");
        }
    }
}
