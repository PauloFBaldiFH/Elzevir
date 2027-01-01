// SPDX-License-Identifier: GPL-3.0-or-later
//! Access: the addresses that open the library, who else can reach them and the local test.

use crate::sections::{Body, Card, Command, Content, Side, fact, note, state, tint};
use crate::{
    CheckResult, LiveState, Messages, Panel,
    backup_center::sample,
    ui::{Action, Intent, Variant, page::ready, theme},
};
use ratatui::text::Line;

pub(crate) const fn answer(result: CheckResult) -> (&'static str, Option<bool>) {
    match result {
        CheckResult::Ok => ("access-answers", Some(true)),
        CheckResult::Failed => ("access-no-answer", Some(false)),
        CheckResult::NotRun => ("health-not-run", None),
        CheckResult::Unknown => ("health-unknown", None),
    }
}

pub(crate) fn content(panel: &Panel, live: &LiveState, m: &Messages, ascii: bool) -> Content {
    let observed = sample(panel);
    let bound = observed.and_then(|s| s.status.listen());
    let configured = live.institution.configured_listen;
    let heading = crate::publication::heading(panel, m).unwrap_or_else(|| match bound {
        None => (m.get("access-offline"), theme::MUTED),
        Some(address) => {
            let staff = observed.and_then(|s| s.addresses.observed_mode.as_ref());
            (
                m.get(crate::network_view::heading(address, staff)),
                theme::TEXT,
            )
        }
    });
    let book = observed.map(|s| &s.addresses);
    let test = |key, result: Option<CheckResult>| {
        let (word, ok) = result.map_or(("panel-unknown", None), answer);
        state(m, key, (m.get(word), tint(ok)), ascii)
    };
    let mut reach = vec![
        fact(m, "access-in-use", bound.map(|a| a.to_string())),
        fact(m, "access-configured", configured.map(|a| a.to_string())),
    ];
    if crate::network_view::waits_for_restart(panel) {
        reach.push(crate::sections::emphasis(
            m.get("access-restart-to-apply"),
            theme::WARNING,
        ));
    }
    reach.push(Line::default());
    reach.push(note(
        m,
        match bound.or(configured) {
            Some(address) if address.ip().is_loopback() => "access-loopback-help",
            _ => "access-network-help",
        },
    ));
    let mut cards = vec![
        Card {
            title: "access-here",
            side: Side::Full,
            body: Body::Addresses(
                crate::overview::Endpoint::LOCAL,
                vec![note(
                    m,
                    if panel.access_help == Some("address-desktop") {
                        "access-open-help"
                    } else {
                        "desk-no-desktop"
                    },
                )],
            ),
        },
        Card::new(
            "access-test",
            Side::Left,
            vec![
                test("desk-local-catalog", book.map(|b| b.catalog_test)),
                test("desk-local-staff", book.map(|b| b.staff_test)),
                Line::default(),
                fact(
                    m,
                    "health-checked-at",
                    book.map(|b| {
                        b.tested_at
                            .as_deref()
                            .map_or_else(|| m.get("health-never"), |at| m.time(at))
                    }),
                ),
                note(m, "access-test-help"),
            ],
        ),
        Card::new("access-reach", Side::Right, reach),
    ];
    if let Some(network) = crate::network_view::card(panel, m) {
        cards.insert(1, network);
    }
    // A library on the internet reads about it first; the others, after the daily tests.
    let place = if crate::publication::leads(panel) {
        0
    } else {
        cards.len()
    };
    cards.insert(place, crate::publication::card(panel, m, ascii));
    Content {
        heading,
        cards,
        commands: commands(panel, observed.is_some()),
    }
}

fn commands(panel: &Panel, running: bool) -> Vec<Command> {
    let publication = crate::publication::commands(panel);
    let test = Command::new(
        // Four buttons only fit the narrowest terminal with short names.
        if publication.len() > 1 {
            "access-test-short"
        } else {
            "desk-test-local"
        },
        'v',
        if crate::publication::waits(panel) {
            Variant::Secondary
        } else {
            Variant::Primary
        },
        ready(running, panel.diagnostics.pending),
    );
    // Four buttons are the most that fit; a publication in trouble comes first.
    let network = (publication.len() < 3).then(|| crate::network_view::command(panel));
    let certificate = (publication.len() < 2)
        .then(|| crate::network_view::certificate_command(panel))
        .flatten();
    let first = if crate::network_view::waits_for_restart(panel) {
        // Testing the address that is about to change says nothing; what was chosen waits.
        Command {
            label: "access-restart-now",
            action: Action::Launch(Intent::Restart),
            shortcut: None,
            variant: Variant::Primary,
            state: ready(running, panel.diagnostics.pending),
        }
    } else {
        test
    };
    std::iter::once(first)
        .chain(network)
        .chain(certificate)
        .chain(publication)
        .collect()
}
