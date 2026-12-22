// SPDX-License-Identifier: GPL-3.0-or-later
//! Versions: what is installed, what is new and what happened to the last update.

use crate::sections::{Card, Command, Content, Side, emphasis, fact, note};
use crate::{
    Messages, Operations, Panel, ServerStatus,
    backup_center::sample,
    dashboard::{safe_text, text},
    ui::{Variant, page::ready, theme},
};
use ratatui::text::Line;

/// Lines of release notes shown before the rest is left to the release page.
const NOTES: usize = 40;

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
    let newer = ops.is_some_and(|o| o.update_available);
    let heading = if newer {
        (m.get("version-newer"), theme::WARNING)
    } else if latest.is_some() {
        (m.get("version-current"), theme::SUCCESS)
    } else {
        (m.get("version-unchecked"), theme::MUTED)
    };
    let mut cards = vec![
        Card::new(
            "version-card",
            Side::Left,
            vec![
                fact(m, "version-installed", Some(installed)),
                fact(
                    m,
                    "version-latest",
                    Some(latest.map_or_else(
                        || m.get("version-press-search"),
                        |v| text(v.trim_start_matches('v')),
                    )),
                ),
            ],
        ),
        Card::new(
            "version-safety",
            Side::Right,
            vec![Line::from(m.get("version-safety-help"))],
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
    let news = News {
        known: observed.is_some(),
        checked: latest.is_some(),
        newer,
    };
    Content {
        heading,
        cards,
        commands: commands(news, panel.diagnostics.pending, tunnel),
    }
}

/// What is known about a newer version.
#[derive(Clone, Copy)]
struct News {
    known: bool,
    checked: bool,
    newer: bool,
}

fn commands(news: News, pending: bool, tunnel: bool) -> Vec<Command> {
    let known = news.known;
    let (search, install) = if news.newer {
        (Variant::Secondary, Variant::Primary)
    } else {
        (Variant::Primary, Variant::Secondary)
    };
    let mut commands = vec![
        Command::new("version-search", 'c', search, ready(known, pending)),
        Command::new(
            "version-install",
            'i',
            install,
            ready(known && (news.newer || !news.checked), pending),
        ),
        Command::new(
            "version-recover",
            'r',
            Variant::Secondary,
            ready(known, pending),
        ),
        Command::new(
            // Five buttons only fit the narrowest terminal with short names.
            if tunnel {
                "version-rclone-short"
            } else {
                "version-rclone"
            },
            'l',
            Variant::Secondary,
            ready(known, pending),
        ),
    ];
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
            if matches!(
                job.state,
                "op-failed" | "op-interrupted" | "restore-pending"
            ) {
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
