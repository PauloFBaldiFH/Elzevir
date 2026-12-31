// SPDX-License-Identifier: GPL-3.0-or-later
//! Versions: what is installed, what is new and what happened to the last update.

use crate::sections::{Card, Command, Content, Side, emphasis, fact, note};
use crate::{
    Job, Messages, Operations, Panel, ProgramState, ServerStatus,
    backup_center::sample,
    dashboard::{safe_text, text},
    ui::{Variant, page::ready, theme},
};
use ratatui::text::Line;

/// Lines of release notes shown before the rest is left to the release page.
const NOTES: usize = 40;

pub(crate) fn program(panel: &Panel) -> ProgramState {
    sample(panel).map_or_else(ProgramState::default, |sample| sample.operations.program)
}

/// Whether a version can be installed from here: a newer one, or the newest when nobody
/// asked GitHub yet.
pub(crate) fn can_install(panel: &Panel) -> bool {
    program(panel) == ProgramState::Settled
        && sample(panel).is_some_and(|sample| {
            sample.operations.update_available || sample.operations.latest.is_none()
        })
}

fn heading(state: ProgramState, news: News, m: &Messages) -> (String, ratatui::style::Color) {
    let (key, colour) = match state {
        ProgramState::Updating(step) => (step.key(), theme::WARNING),
        ProgramState::Unfinished => ("version-unfinished", theme::WARNING),
        ProgramState::Replaced => ("version-replaced", theme::WARNING),
        ProgramState::Settled | ProgramState::Elsewhere if news.newer => {
            ("version-newer", theme::WARNING)
        }
        ProgramState::Settled | ProgramState::Elsewhere if news.checked => {
            ("version-current", theme::SUCCESS)
        }
        ProgramState::Settled | ProgramState::Elsewhere => ("version-unchecked", theme::MUTED),
    };
    (m.get(key), colour)
}

pub(crate) fn content(panel: &Panel, m: &Messages) -> Content {
    let observed = sample(panel);
    let ops = observed.map(|s| &s.operations);
    let installed = observed
        .and_then(|s| match &s.status {
            ServerStatus::Running(d) | ServerStatus::Degraded(d) => Some(text(&d.version)),
            _ => None,
        })
        .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_owned());
    let latest = ops.and_then(|o| o.latest.as_deref());
    let news = News {
        known: observed.is_some(),
        checked: latest.is_some(),
        newer: ops.is_some_and(|o| o.update_available),
    };
    let state = program(panel);
    let mut versions = vec![
        fact(m, "version-installed", Some(installed)),
        fact(
            m,
            "version-latest",
            Some(latest.map_or_else(
                || m.get("version-press-search"),
                |v| text(v.trim_start_matches('v')),
            )),
        ),
    ];
    if let Some(state) = last_failure(ops) {
        versions.push(emphasis(
            format!("{} {}", m.get("version-last"), m.get(state)),
            theme::WARNING,
        ));
    }
    let mut cards = vec![
        Card::new("version-card", Side::Left, versions),
        Card::new(
            if state == ProgramState::Settled {
                "version-safety"
            } else {
                "version-next"
            },
            Side::Right,
            vec![Line::from(m.get(match state {
                ProgramState::Settled => "version-safety-help",
                ProgramState::Updating(_) => "version-updating-help",
                ProgramState::Unfinished => "version-unfinished-help",
                ProgramState::Replaced => "version-replaced-help",
                ProgramState::Elsewhere => "version-elsewhere-help",
            }))],
        ),
    ];
    let tunnel = crate::publication::uses_tunnel(panel);
    let mut tools = vec![Line::from(m.get("version-tools-help"))];
    if tunnel {
        tools.push(Line::from(m.get("version-tunnel-help")));
    }
    cards.push(Card::new("version-tools", Side::Left, tools));
    let activity = activity(ops, m);
    if !activity.is_empty() {
        cards.push(Card::new("version-activity", Side::Right, activity));
    }
    if let Some(raw) = ops.and_then(|o| o.release_notes.as_deref()) {
        let mut lines = notes(raw);
        if lines.is_empty() {
            lines.push(note(m, "version-no-notes"));
        }
        cards.push(Card::new("version-notes", Side::Full, lines));
    }
    Content {
        heading: heading(state, news, m),
        cards,
        commands: commands(state, news, panel.diagnostics.pending, tunnel),
    }
}

/// What is known about a newer version.
#[derive(Clone, Copy)]
struct News {
    known: bool,
    checked: bool,
    newer: bool,
}

fn commands(state: ProgramState, news: News, pending: bool, tunnel: bool) -> Vec<Command> {
    if state == ProgramState::Replaced {
        // The rest belongs to the version that is now installed.
        return vec![Command::new(
            "version-reopen",
            'a',
            Variant::Primary,
            ready(true, pending),
        )];
    }
    let known = news.known && !matches!(state, ProgramState::Updating(_));
    let (search, install) = if news.newer {
        (Variant::Secondary, Variant::Primary)
    } else {
        (Variant::Primary, Variant::Secondary)
    };
    let mut commands = Vec::new();
    if state == ProgramState::Unfinished {
        commands.push(Command::new(
            "version-recover",
            'r',
            Variant::Primary,
            ready(known, pending),
        ));
    } else {
        commands.push(Command::new(
            "version-search",
            'c',
            search,
            ready(known, pending),
        ));
        if state != ProgramState::Elsewhere {
            commands.push(Command::new(
                "version-install",
                'i',
                install,
                ready(known && (news.newer || !news.checked), pending),
            ));
        }
    }
    commands.push(Command::new(
        "version-rclone",
        'l',
        Variant::Secondary,
        ready(known, pending),
    ));
    if tunnel {
        commands.push(Command::new(
            "publish-program-short",
            't',
            Variant::Secondary,
            ready(known, pending),
        ));
    }
    commands
}

fn failed(job: &Job) -> bool {
    matches!(
        job.state,
        "op-failed"
            | "op-interrupted"
            | "op-undone"
            | "op-uncopied"
            | "op-later-work"
            | "op-unfinished"
            | "op-unreachable"
            | "op-denied"
    )
}

/// What stopped the last installation, while it is still the last word on the matter.
fn last_failure(ops: Option<&Operations>) -> Option<&'static str> {
    ops?.jobs
        .iter()
        .find(|job| matches!(job.action, "op-update" | "op-update-recover"))
        .filter(|job| failed(job))
        .map(|job| job.state)
}

/// The last installations and recoveries, newest first.
fn activity(ops: Option<&Operations>, m: &Messages) -> Vec<Line<'static>> {
    ops.into_iter()
        .flat_map(|o| &o.jobs)
        .filter(|job| {
            matches!(
                job.action,
                "op-update" | "op-update-recover" | "op-install-rclone"
            )
        })
        .take(6)
        .map(|job| {
            let line = format!(
                "{}   {} · {}",
                m.time(&job.at),
                crate::ui::page::short(&m.get(job.action)),
                m.get(job.state)
            );
            if failed(job) {
                emphasis(line, theme::WARNING)
            } else {
                Line::from(line)
            }
        })
        .collect()
}

/// Official release notes as plain reading text: no markup, no account names, no links
/// to development pages.
fn notes(raw: &str) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let mut comment = false;
    for source in raw.lines() {
        let source = source.trim();
        if source.starts_with("<!--") {
            comment = true;
        }
        if comment {
            comment = !source.contains("-->");
            continue;
        }
        if source.contains("Full Changelog") {
            continue;
        }
        let heading = source.starts_with('#');
        let bullet = source.starts_with("* ") || source.starts_with("- ");
        let body = source
            .trim_start_matches(['#', '*', '-'])
            .split(" by @")
            .next()
            .unwrap_or_default();
        let body = safe_text(&plain(body), 300);
        let body = body.trim();
        if body.is_empty() {
            if lines.last().is_some_and(|line: &Line<'_>| line.width() > 0) {
                lines.push(Line::default());
            }
            continue;
        }
        if lines.len() >= NOTES {
            lines.push(Line::from("…"));
            break;
        }
        lines.push(if heading {
            emphasis(body.to_owned(), theme::TEXT)
        } else if bullet {
            Line::from(format!("• {body}"))
        } else {
            Line::from(body.to_owned())
        });
    }
    while lines.last().is_some_and(|line| line.width() == 0) {
        lines.pop();
    }
    lines
}

/// Drops emphasis and code marks and keeps only the words of a link.
fn plain(source: &str) -> String {
    let mut text = String::with_capacity(source.len());
    let mut rest = source;
    while let Some((before, after)) = rest.split_once('[') {
        text.push_str(before);
        if let Some((words, link)) = after.split_once("](")
            && let Some((_, tail)) = link.split_once(')')
        {
            text.push_str(words);
            rest = tail;
        } else {
            text.push('[');
            rest = after;
        }
    }
    text.push_str(rest);
    text.replace("**", "").replace(['`'], "")
}

#[cfg(test)]
mod tests {
    use super::notes;

    #[test]
    fn release_notes_read_as_text_without_markup_people_or_pull_request_links() {
        let raw = "<!-- Release notes generated using configuration -->\n\n## What's Changed\n* feat(circ): a **new** rule by @someone in https://github.com/x/y/pull/1\n* See [the guide](https://example.org/a) and `init`\n\n\n**Full Changelog**: https://github.com/x/y/compare/a...b\n";
        let shown: Vec<_> = notes(raw).iter().map(ToString::to_string).collect();
        assert_eq!(
            shown,
            [
                "What's Changed",
                "• feat(circ): a new rule",
                "• See the guide and init",
            ]
        );
    }

    #[test]
    fn long_or_hostile_notes_stay_bounded_and_inert() {
        let raw = format!("{}\n", "* line \u{1b}[2J\u{202e}x".to_owned()).repeat(500);
        let shown = notes(&raw);
        assert_eq!(shown.len(), super::NOTES + 1);
        assert!(shown.iter().all(|line| {
            let text = line.to_string();
            !text.contains('\u{1b}') && !text.contains('\u{202e}')
        }));
    }
}
