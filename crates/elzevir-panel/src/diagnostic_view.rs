// SPDX-License-Identifier: GPL-3.0-or-later
//! Health: what works, what needs attention and the recent events, in the operator's words.

use crate::sections::{Card, Command, Content, Side, fact, note, state, tint};
use crate::{
    CheckResult, Component, ExportState, LogState, Messages, Panel, ServerStatus, Snapshot,
    backup_center::{bytes, sample},
    dashboard::text,
    ui::{Variant, page::ready, theme},
};
use ratatui::text::Line;

const fn component(value: Component) -> (&'static str, Option<bool>) {
    match value {
        Component::Ok => ("health-ok", Some(true)),
        Component::Starting => ("health-starting", None),
        Component::Failed => ("health-failed", Some(false)),
    }
}

const fn check(value: CheckResult) -> (&'static str, Option<bool>) {
    match value {
        CheckResult::NotRun => ("health-not-run", None),
        CheckResult::Ok => ("health-ok", Some(true)),
        CheckResult::Failed => ("health-failed", Some(false)),
        CheckResult::Unknown => ("health-unknown", None),
    }
}

/// Every observation this screen judges, with the words for its state.
fn checks(sample: Option<&Snapshot>) -> Vec<(&'static str, (&'static str, Option<bool>))> {
    let details = sample.and_then(|s| match &s.status {
        ServerStatus::Running(details) | ServerStatus::Degraded(details) => Some(details),
        _ => None,
    });
    let of = |read: fn(&crate::Diagnostics) -> CheckResult| {
        sample.map_or(("panel-unknown", None), |s| check(read(&s.diagnostics)))
    };
    let observed = |value: Option<Component>| value.map_or(("panel-unknown", None), component);
    vec![
        ("health-database", observed(details.map(|d| d.database))),
        ("health-search", observed(details.map(|d| d.indexer))),
        ("health-integrity", of(|d| d.quick_check)),
        ("health-catalog", of(|d| d.catalog_http)),
        ("health-folder", of(|d| d.directory_access)),
        ("health-volume", of(|d| d.local_volume)),
    ]
}

pub(crate) fn content(panel: &Panel, m: &Messages, ascii: bool) -> Content {
    let sample = sample(panel);
    let values = sample.map(|s| &s.diagnostics);
    let checks = checks(sample);
    let space = sample.and_then(|s| s.storage.available_bytes);
    let failed = checks
        .iter()
        .filter(|(_, (_, ok))| *ok == Some(false))
        .count()
        + usize::from(space == Some(0));
    let offline = !sample.is_some_and(|s| {
        matches!(
            s.status,
            ServerStatus::Running(_) | ServerStatus::Degraded(_)
        )
    });
    let heading = if failed > 0 {
        (
            m.values("health-attention", &[("count", failed.to_string())]),
            theme::WARNING,
        )
    } else if offline {
        (m.get("health-offline"), theme::MUTED)
    } else if values.is_some_and(|v| v.verified_at.is_some()) {
        (m.get("health-good"), theme::SUCCESS)
    } else {
        (m.get("health-not-verified"), theme::TEXT)
    };
    let mut rows: Vec<_> = checks
        .into_iter()
        .map(|(key, (word, ok))| state(m, key, (m.get(word), tint(ok)), ascii))
        .collect();
    rows.push(state(
        m,
        "health-space",
        (
            space.map_or_else(|| m.get("panel-unknown"), bytes),
            tint(space.map(|free| free > 0)),
        ),
        ascii,
    ));
    rows.push(Line::default());
    rows.push(fact(
        m,
        "health-checked-at",
        values.map(|v| {
            v.verified_at
                .as_deref()
                .map_or_else(|| m.get("health-never"), |at| m.time(at))
        }),
    ));
    let pending = panel.diagnostics.pending;
    // Where the file went comes first: a small window may not show the whole card.
    let mut support = Vec::new();
    match values.map(|v| &v.export) {
        Some(ExportState::Saved(path)) => {
            support.push(Line::from(
                m.values("panel-export-saved", &[("value", text(path))]),
            ));
        }
        Some(ExportState::Failed) => support.push(Line::from(m.get("panel-export-failed"))),
        _ => {}
    }
    support.push(Line::from(m.get("health-support-help")));
    Content {
        heading,
        cards: vec![
            Card::new("health-checks", Side::Left, rows),
            Card::new("health-support", Side::Right, support),
            Card::new("health-events", Side::Full, events(sample, m)),
        ],
        commands: vec![
            Command::new(
                "health-verify",
                'v',
                Variant::Primary,
                ready(sample.is_some(), pending),
            ),
            Command::new(
                "health-export",
                'e',
                Variant::Secondary,
                ready(sample.is_some(), pending),
            ),
        ],
    }
}

fn events(sample: Option<&Snapshot>, m: &Messages) -> Vec<Line<'static>> {
    let Some(logs) = sample.map(|s| &s.diagnostics.logs) else {
        return vec![note(m, "panel-unknown")];
    };
    let mut rows: Vec<_> = logs
        .entries
        .iter()
        .map(|entry| {
            let event = m.get(&format!(
                "panel-log-{}",
                entry.event.code().replace('.', "-")
            ));
            let line = Line::from(format!("{}   {event}", m.time(&entry.timestamp)));
            if entry.event.level() == "INFO" {
                line
            } else {
                line.style(ratatui::style::Style::new().fg(theme::WARNING))
            }
        })
        .collect();
    match logs.state {
        LogState::Missing => rows.push(note(m, "panel-logs-missing")),
        LogState::Unavailable => rows.push(note(m, "panel-logs-unavailable")),
        LogState::Ready if rows.is_empty() => rows.push(note(m, "panel-logs-empty")),
        LogState::Ready => {}
    }
    if logs.limited || logs.omitted > 0 {
        rows.push(note(m, "panel-logs-limited"));
    }
    rows
}
