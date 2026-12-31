// SPDX-License-Identifier: GPL-3.0-or-later
//! What the pages of the usage say.

use elzevir_app::online_collection::usage::{
    LoadState, UsageCommand, UsageCommandRefusal, UsageYear,
};
use elzevir_domain::acquisitions::counter::{
    MAX_USAGE_ROWS, Month, UsageProblem, UsageProblemKind, UsageRefusal, UsedTitle,
};
use elzevir_web_templates::I18n;

/// The reports with a name of their own; another is called by its letters.
const NAMED: [&str; 11] = [
    "TR", "TR_J1", "TR_J2", "TR_J3", "TR_J4", "TR_B1", "TR_B2", "TR_B3", "DR", "DR_D1", "DR_D2",
];

/// What a report is, with its letters.
pub(super) fn report_name(t: &I18n, report: &str) -> String {
    if NAMED.contains(&report) {
        t.get(&format!("online-report-{report}"))
    } else {
        report.to_owned()
    }
}

/// The numbers of a title, the online one first.
pub(super) fn numbers(title: &UsedTitle) -> String {
    [&title.online_issn, &title.print_issn, &title.isbn]
        .into_iter()
        .filter(|number| !number.is_empty())
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ")
}

pub(super) fn month(t: &I18n, month: Month) -> String {
    t.get_texts(
        "online-month",
        &[
            ("month", &format!("{:02}", month.month)),
            ("year", &month.year.to_string()),
        ],
    )
}

/// The months in order, those that follow each other as one stretch.
pub(super) fn said_months(t: &I18n, months: &[Month]) -> String {
    let mut stretches: Vec<(Month, Month)> = Vec::new();
    for &month in months {
        match stretches.last_mut() {
            Some((_, last)) if last.next() == month => *last = month,
            _ => stretches.push((month, month)),
        }
    }
    stretches
        .into_iter()
        .map(|(first, last)| {
            if first == last {
                month(t, first)
            } else {
                let (first, last) = (month(t, first), month(t, last));
                t.get_texts("online-covers-both", &[("first", &first), ("last", &last)])
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Which months of the year there are, when they are not the twelve (item 50).
pub(super) fn missing_months(t: &I18n, year: &UsageYear) -> Option<String> {
    if year.months.len() >= 12 {
        return None;
    }
    let months: Vec<Month> = year
        .months
        .iter()
        .filter_map(|month| Month::new(year.year, *month))
        .collect();
    Some(t.get_with("online-usage-only", "months", &said_months(t, &months)))
}

/// Why a report was not read (item 45).
pub(super) fn unread_report(t: &I18n, refusal: &UsageRefusal) -> String {
    match refusal {
        UsageRefusal::NotAReport => t.get("online-usage-not-a-report"),
        UsageRefusal::Release(release) => t.get_with("online-usage-release", "release", release),
        UsageRefusal::NotByTitle(report) => {
            t.get_with("online-usage-not-by-title", "report", report)
        }
        UsageRefusal::NoMonths => t.get("online-usage-no-months"),
        UsageRefusal::TooLong => {
            t.get_with("online-usage-too-long", "most", &MAX_USAGE_ROWS.to_string())
        }
        UsageRefusal::Cut => t.get("online-usage-cut"),
    }
}

/// What is wrong with a row (item 46).
pub(super) fn problem(t: &I18n, problem: &UsageProblem) -> String {
    let row = problem.row.to_string();
    match &problem.kind {
        UsageProblemKind::NoTitle => t.get_with("online-usage-row-no-title", "row", &row),
        UsageProblemKind::Metric(metric) => t.get_texts(
            "online-usage-row-metric",
            &[("row", &row), ("metric", metric)],
        ),
        UsageProblemKind::Number(of, number) => t.get_texts(
            "online-usage-row-number",
            &[("row", &row), ("month", &month(t, *of)), ("number", number)],
        ),
    }
}

/// Why the usage was not changed.
pub(super) fn said_of_usage(t: &I18n, refusal: &UsageCommandRefusal) -> String {
    match refusal {
        UsageCommandRefusal::UnknownPlatform => t.get("online-refused-platform-unknown"),
        UsageCommandRefusal::NotNow(LoadState::Used) => t.get("online-usage-refused-used"),
        UsageCommandRefusal::UnknownLoad
        | UsageCommandRefusal::NotNow(_)
        | UsageCommandRefusal::TooMany => t.get("online-usage-refused-changed"),
    }
}

/// What a command did, for the History of the platform (item 51).
pub(super) fn logged(t: &I18n, command: &UsageCommand) -> String {
    match command {
        UsageCommand::Begin(head) => t.get_texts(
            "trail-online-usage-sent",
            &[
                ("report", &report_name(t, &head.report)),
                ("months", &said_months(t, &head.months)),
                ("file", &head.file),
            ],
        ),
        UsageCommand::Use { .. } => t.get("trail-online-usage-used"),
        UsageCommand::Discard { .. } => t.get("trail-online-usage-discarded"),
        // They show in no History.
        UsageCommand::Read { .. } | UsageCommand::Clean { .. } => String::new(),
    }
}
