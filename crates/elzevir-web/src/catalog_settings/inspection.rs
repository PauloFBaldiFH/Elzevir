// SPDX-License-Identifier: GPL-3.0-or-later
//! CN-01. A read-only view of the same snapshot used by Item previews.

use elzevir_domain::call_number::{AuthorTable, MainEntry, NotationError, name_key};
use elzevir_web_templates::{I18n, TableInspection};
use std::cmp::Ordering;

use super::{Method, PageParams, Shown};

const PAGE_SIZE: usize = 15;

pub(super) fn inspect(
    root: &AuthorTable,
    params: &PageParams,
    shown: &Shown,
    t: &I18n,
) -> TableInspection {
    let mut view = TableInspection {
        open: params.section.is_some() || params.heading.is_some(),
        selected: params.section.clone().unwrap_or_default(),
        heading: params.heading.clone().unwrap_or_default(),
        sections: std::iter::once("")
            .chain(root.names())
            .filter_map(|id| Some((id.to_owned(), root.select(id)?.report().entries)))
            .collect(),
        ..Default::default()
    };
    view.users = shown
        .profiles
        .iter()
        .filter(|(_, p)| {
            p.table_name == view.selected
                && matches!(p.method, Method::Table | Method::Title)
                && p.layout.contains("{notation}")
        })
        .map(|(name, _)| name.clone())
        .collect();
    let Some(table) = root.select(&view.selected) else {
        view.missing = true;
        return view;
    };
    let report = table.report();
    for (label, lines) in [
        ("inspect-unread", &report.not_understood),
        ("inspect-repeated", &report.repeated),
        ("inspect-order", &report.out_of_order),
    ] {
        if !lines.is_empty() {
            view.diagnostics.push((
                t.get(label),
                lines
                    .iter()
                    .map(usize::to_string)
                    .collect::<Vec<_>>()
                    .join(", "),
            ));
        }
    }
    let mut matched = None;
    if !view.heading.trim().is_empty() {
        view.key = name_key(&view.heading);
        view.reason = t.get(match table.match_key(&view.key) {
            Err(NotationError::NoLetter) => "inspect-letter",
            Err(NotationError::NoEntryForLetter) => "inspect-absent",
            Ok((index, row)) => {
                matched = Some(index);
                if let Ok(n) = table.lookup(MainEntry::Filing(&view.heading), "", "") {
                    view.result = Some((n.entry, n.notation, row.line));
                }
                match row.key.cmp(&view.key) {
                    Ordering::Equal => "inspect-exact",
                    Ordering::Less => "inspect-previous",
                    Ordering::Greater => "inspect-first",
                }
            }
        });
    }
    view.pages = report.entries.div_ceil(PAGE_SIZE).max(1);
    view.page = params
        .table_page
        .unwrap_or_else(|| matched.unwrap_or(0) / PAGE_SIZE + 1)
        .clamp(1, view.pages);
    let offset = (view.page - 1) * PAGE_SIZE;
    view.rows = table
        .rows(offset)
        .take(PAGE_SIZE)
        .enumerate()
        .map(|(i, r)| {
            (
                r.line,
                r.text.clone(),
                r.number.clone(),
                matched == Some(offset + i),
            )
        })
        .collect();
    view
}
