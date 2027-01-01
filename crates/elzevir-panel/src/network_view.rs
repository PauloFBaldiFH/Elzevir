// SPDX-License-Identifier: GPL-3.0-or-later
//! Who opens the library on its own network, in the person's words instead of an address.
use crate::{
    Mode, Operation, Panel, StaffAccess,
    overview::Endpoint,
    sections::{Body, Card, Command, Side, note},
    ui::{Variant, page::ready},
};
use ratatui::text::Line;
use std::net::SocketAddr;

/// The field that says who opens the library from another computer.
pub(crate) const REACH: &str = "network-reach";

/// Its answers, as [`Operation::Network`] carries them, with the words of their buttons.
pub(crate) const CHOICES: &[(&str, &str)] = &[
    ("here", "network-here"),
    ("catalog", "network-catalog"),
    ("protected", "network-protected"),
    ("all", "network-all"),
];

/// Who opens the library at these addresses, or `None` for a choice made by hand that this
/// question cannot express: names, a list of computers or a staff address of its own.
#[must_use]
pub fn reach(listen: SocketAddr, staff: &StaffAccess) -> Option<&'static str> {
    let open = !listen.ip().is_loopback();
    match staff {
        StaffAccess::SameAddress if open => Some("all"),
        StaffAccess::SameAddress => Some("here"),
        StaffAccess::SeparateListener { listen, allow_ips }
            if listen.ip().is_loopback() && allow_ips.is_empty() =>
        {
            Some(if open { "catalog" } else { "here" })
        }
        StaffAccess::EncryptedNetwork { listen: protected } => {
            (open && !protected.ip().is_loopback()).then_some("protected")
        }
        StaffAccess::SeparateListener { .. } | StaffAccess::Hostname { .. } => None,
    }
}

/// The form, which opens on what the configuration says now.
pub(crate) fn operation(panel: &Panel) -> Option<Operation> {
    let Mode::Live(live) = &panel.mode else {
        return None;
    };
    let library = &live.institution;
    let reach = reach(
        library.configured_listen?,
        library.configured_access.as_ref()?,
    )?;
    panel.inspection.is_none().then(|| Operation::Network {
        reach: reach.to_owned(),
    })
}

/// Where to save the certificate for the other computers, once the library chose the
/// protected connection.
pub(crate) fn certificate(panel: &Panel) -> Option<Operation> {
    let Mode::Live(live) = &panel.mode else {
        return None;
    };
    let chosen = matches!(
        live.institution.configured_access,
        Some(StaffAccess::EncryptedNetwork { .. })
    );
    (chosen && panel.inspection.is_none()).then(|| Operation::NetworkCertificate {
        output: String::new(),
    })
}

/// The button of [`certificate`], for a library that needs it.
pub(crate) fn certificate_command(panel: &Panel) -> Option<Command> {
    certificate(panel).map(|_| {
        Command::new(
            "network-certificate",
            'c',
            Variant::Secondary,
            ready(true, panel.diagnostics.pending),
        )
    })
}

pub(crate) fn command(panel: &Panel) -> Command {
    Command::new(
        "network-open",
        'r',
        Variant::Secondary,
        ready(operation(panel).is_some(), panel.diagnostics.pending),
    )
}

/// Who opens the library at the address in use, as the title line says it.
pub(crate) fn heading(bound: SocketAddr, staff: Option<&StaffAccess>) -> &'static str {
    if bound.ip().is_loopback() {
        "access-only-here"
    } else if staff.and_then(|staff| reach(bound, staff)) == Some("catalog") {
        "access-network-catalog"
    } else {
        "access-network"
    }
}

/// Whether the running server still answers as it did before a choice that was saved.
pub(crate) fn waits_for_restart(panel: &Panel) -> bool {
    let (Mode::Live(live), Some(sample)) = (&panel.mode, crate::backup_center::sample(panel))
    else {
        return false;
    };
    let library = &live.institution;
    let (Some(bound), Some(configured)) = (sample.status.listen(), library.configured_listen)
    else {
        return false;
    };
    let staff = library
        .configured_access
        .as_ref()
        .zip(sample.addresses.observed_mode.as_ref());
    configured.port() != 0
        && (bound != configured
            || staff.is_some_and(|(chosen, used)| reach(configured, chosen) != reach(bound, used)))
}

/// What opening the staff area costs, said before it is saved, and whether it is a danger.
pub(crate) fn warning(form: &crate::Form) -> Option<(&'static str, bool)> {
    if form.labels.first() != Some(&REACH) {
        return None;
    }
    match form.values.first()?.as_str() {
        "all" => Some(("network-warning", true)),
        "protected" => Some(("network-protected-note", false)),
        _ => None,
    }
}

/// What to type on another computer, while the server answers there.
pub(crate) fn card(panel: &Panel, m: &crate::Messages) -> Option<Card> {
    let book = &crate::backup_center::sample(panel)?.addresses;
    let endpoints: &[Endpoint] = match (book.catalog_lan.first(), book.staff_lan.first()) {
        (Some(_), Some(_)) => &[Endpoint::NetworkCatalog, Endpoint::NetworkStaff],
        (Some(_), None) => &[Endpoint::NetworkCatalog],
        (None, Some(_)) => &[Endpoint::NetworkStaff],
        (None, None) => return None,
    };
    let mut lines = vec![note(m, "network-help")];
    if matches!(
        book.observed_mode,
        Some(StaffAccess::EncryptedNetwork { .. })
    ) {
        lines.push(note(m, "network-certificate-help"));
    }
    let others = book
        .catalog_lan
        .iter()
        .skip(1)
        .map(|address| crate::dashboard::text(address))
        .collect::<Vec<_>>();
    if !others.is_empty() {
        lines.push(Line::from(
            m.values("network-others", &[("value", others.join("  "))]),
        ));
    }
    Some(Card {
        title: "network-addresses",
        side: Side::Full,
        body: Body::Addresses(endpoints, lines),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        AddressBook, Component, Details, Institution, Messages, ObservationRequest, Section,
        ServerStatus, Snapshot,
    };
    use ratatui::{
        Terminal,
        backend::TestBackend,
        crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers},
    };

    const SIZES: [(u16, u16); 4] = [(80, 18), (80, 24), (120, 40), (200, 60)];

    fn separate(listen: &str, allow: &[&str]) -> StaffAccess {
        StaffAccess::SeparateListener {
            listen: listen.parse().unwrap(),
            allow_ips: allow.iter().map(|ip| (*ip).to_owned()).collect(),
        }
    }

    fn panel(listen: &str, staff: StaffAccess, lan: &[&str]) -> Panel {
        let listen: SocketAddr = listen.parse().unwrap();
        let mut panel = Panel::live(Institution {
            name: Some("Biblioteca Horizonte".into()),
            configured_listen: Some(listen),
            configured_access: Some(staff.clone()),
            ..Institution::default()
        });
        let of = |path: &str| {
            lan.iter()
                .map(|ip| format!("http://{ip}:7390{path}"))
                .collect()
        };
        let shared = matches!(staff, StaffAccess::SameAddress);
        let addresses = AddressBook {
            observed_mode: Some(staff),
            catalog: Some("http://127.0.0.1:7390/".into()),
            catalog_lan: of("/"),
            staff_lan: if shared { of("/equipe") } else { Vec::new() },
            ..AddressBook::default()
        };
        if let Mode::Live(live) = &mut panel.mode {
            live.snapshot = Some(Snapshot {
                status: ServerStatus::Running(Details {
                    version: "0.1.0".into(),
                    pid: 42,
                    uptime_seconds: 60,
                    database: Component::Ok,
                    indexer: Component::Ok,
                    listen: Some(listen),
                }),
                addresses,
                ..Snapshot::default()
            });
        }
        panel.section = Section::Addresses;
        panel
    }

    fn press(panel: &mut Panel, code: KeyCode) {
        panel.handle(&Event::Key(KeyEvent::new(code, KeyModifiers::NONE)), 80, 24);
    }

    fn screen(panel: &Panel, lang: &str, (width, height): (u16, u16)) -> String {
        let m = Messages::new(lang).unwrap();
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|f| crate::draw(f, panel, &m, false)).unwrap();
        let buffer = terminal.backend().buffer();
        let shown = (0..height)
            .flat_map(|y| (0..width).map(move |x| buffer[(x, y)].symbol()))
            .collect::<String>();
        shown.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn each_configuration_reads_as_one_answer_or_as_none() {
        let here: SocketAddr = "127.0.0.1:7390".parse().unwrap();
        let open: SocketAddr = "0.0.0.0:7390".parse().unwrap();
        let one: SocketAddr = "192.168.0.10:7390".parse().unwrap();
        let apart = separate("127.0.0.1:7391", &[]);
        let protected = StaffAccess::EncryptedNetwork {
            listen: "0.0.0.0:7391".parse().unwrap(),
        };
        for (listen, staff, expected) in [
            (here, StaffAccess::SameAddress, Some("here")),
            (here, apart.clone(), Some("here")),
            (open, StaffAccess::SameAddress, Some("all")),
            (one, StaffAccess::SameAddress, Some("all")),
            (open, apart, Some("catalog")),
            (open, protected.clone(), Some("protected")),
            (here, protected, None),
            (open, separate("0.0.0.0:7391", &[]), None),
            (open, separate("127.0.0.1:7391", &["192.0.2.1"]), None),
        ] {
            assert_eq!(reach(listen, &staff), expected, "{listen} {staff:?}");
        }
        let names = StaffAccess::Hostname {
            catalog_host: "a.example".into(),
            staff_host: "b.example".into(),
        };
        assert_eq!(reach(open, &names), None);
        let mut by_hand = panel("0.0.0.0:7390", names, &[]);
        press(&mut by_hand, KeyCode::Char('r'));
        assert!(by_hand.form.is_none());
    }

    #[test]
    fn opening_the_staff_area_says_what_it_costs_before_anything_is_sent() {
        let warning = "the password travels without protection";
        let mut panel = panel("127.0.0.1:7390", StaffAccess::SameAddress, &[]);
        press(&mut panel, KeyCode::Char('r'));
        for (answer, warned) in [
            ("here", false),
            ("catalog", false),
            ("protected", false),
            ("all", true),
        ] {
            assert_eq!(panel.form.as_ref().unwrap().values, [answer]);
            for size in SIZES {
                let shown = screen(&panel, "en", size);
                assert!(shown.contains("(*)"), "{shown}");
                assert_eq!(
                    shown.contains("travels without"),
                    warned,
                    "{size:?} {shown}"
                );
                for (_, words) in CHOICES {
                    let words = Messages::new("en").unwrap().get(words);
                    assert!(shown.contains(&words), "{size:?} {words} {shown}");
                }
                assert_eq!(
                    shown.contains("installed there once"),
                    answer == "protected",
                    "{size:?} {shown}"
                );
                assert!(shown.contains("Save"), "{size:?} {shown}");
                // The longer language keeps its last answer and the end of its note too.
                let shown = screen(&panel, "pt-BR", size);
                assert!(shown.contains("sem proteção"), "{size:?} {shown}");
                let end = shown.contains("certificado.");
                assert_eq!(end, answer == "protected", "{size:?} {shown}");
            }
            press(&mut panel, KeyCode::Down);
        }
        assert!(
            Messages::new("en")
                .unwrap()
                .get("network-warning")
                .contains(warning)
        );
        assert!(panel.diagnostics.requested.is_none());
        press(&mut panel, KeyCode::Right);
        panel.submit_form();
        assert!(matches!(
            &panel.diagnostics.requested,
            Some(ObservationRequest::Operate(Operation::Network { reach })) if reach == "catalog"
        ));
    }

    #[test]
    fn the_address_to_type_elsewhere_is_shown_only_when_it_opens() {
        for size in [(80, 24), (120, 40), (200, 60)] {
            let closed = screen(
                &panel("127.0.0.1:7390", StaffAccess::SameAddress, &[]),
                "pt-BR",
                size,
            );
            assert!(closed.contains("abre só neste computador"), "{closed}");
            assert!(closed.contains("Rede local"), "{closed}");
            assert!(!closed.contains("Catálogo na rede"), "{closed}");
            let mut catalog = panel(
                "0.0.0.0:7390",
                separate("127.0.0.1:7391", &[]),
                &["192.168.0.10", "10.0.0.5"],
            );
            let shown = screen(&catalog, "pt-BR", size);
            assert!(shown.contains("a equipe, só neste"), "{shown}");
            catalog.scroll = 6;
            let shown = shown + &screen(&catalog, "pt-BR", size);
            assert!(shown.contains("http://192.168.0.10:7390/"), "{shown}");
            assert!(shown.contains("http://10.0.0.5:7390/"), "{shown}");
            assert!(!shown.contains("Equipe na rede"), "{shown}");
            assert!(!shown.contains("Reiniciar agora"), "{shown}");
            // Chosen and saved, but the server still answers as before.
            if let Mode::Live(live) = &mut catalog.mode {
                live.institution.configured_access = Some(StaffAccess::SameAddress);
            }
            assert!(screen(&catalog, "pt-BR", size).contains("Reiniciar agora"));
        }
        let all = panel("0.0.0.0:7390", StaffAccess::SameAddress, &["192.168.0.10"]);
        let shown = screen(&all, "pt-BR", (120, 40));
        assert!(shown.contains("http://192.168.0.10:7390/equipe"), "{shown}");
    }

    #[test]
    fn a_protected_library_says_how_each_desk_enters_and_saves_the_certificate() {
        let mut open = panel("0.0.0.0:7390", StaffAccess::SameAddress, &["192.168.0.10"]);
        press(&mut open, KeyCode::Char('c'));
        assert!(open.form.is_none(), "there is no certificate to save");
        let protected = StaffAccess::EncryptedNetwork {
            listen: "0.0.0.0:7391".parse().unwrap(),
        };
        let mut panel = panel("0.0.0.0:7390", protected, &["192.168.0.10"]);
        if let Mode::Live(live) = &mut panel.mode
            && let Some(snapshot) = &mut live.snapshot
        {
            snapshot.addresses.staff_lan = vec!["https://192.168.0.10:7391/equipe".into()];
        }
        let shown = screen(&panel, "pt-BR", (120, 60));
        for said in [
            "https://192.168.0.10:7391/equipe",
            "Instale o certificado uma vez",
            "Salvar certificado",
            "Rede local",
        ] {
            assert!(shown.contains(said), "{said}: {shown}");
        }
        press(&mut panel, KeyCode::Char('c'));
        assert!(matches!(
            panel.form.as_ref().map(|form| &form.operation),
            Some(Operation::NetworkCertificate { .. })
        ));
    }
}
