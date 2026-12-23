// SPDX-License-Identifier: GPL-3.0-or-later
//! Publishing on the internet from the Access section: the form, its review and every state.
#![expect(
    clippy::unwrap_used,
    clippy::unreachable,
    clippy::panic,
    reason = "test helpers fail on errors"
)]

use elzevir_panel::{
    AddressBook, Component, Details, Institution, Messages, Mode, ObservationRequest, Operation,
    Panel, Publication, PublicationAction, PublicationDraft, PublicationPhase, PublicationProblem,
    PublicationRoute, Section, ServerStatus, Snapshot, StaffAccess, TunnelCode, draw,
};
use jiff::tz::TimeZone;
use ratatui::{
    Terminal,
    backend::TestBackend,
    crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers},
};

/// The port the form suggests in a personal installation (publishing.md): any account may
/// open 443 on Windows, and on Linux that needs administrator rights.
const PERSONAL_PORT: &str = if cfg!(windows) { "443" } else { "7443" };

const SIZES: [(u16, u16); 5] = [(80, 18), (80, 24), (100, 30), (160, 50), (240, 70)];

fn library(managed: bool, publication: Option<Publication>) -> Panel {
    let mut panel = Panel::live(Institution {
        name: Some("Biblioteca da Praça".into()),
        configured_listen: Some("127.0.0.1:7390".parse().unwrap()),
        managed,
        ..Institution::default()
    });
    panel.section = Section::Addresses;
    snapshot(&mut panel, |snapshot| {
        snapshot.status = ServerStatus::Running(Details {
            version: "0.1.0".into(),
            pid: 42,
            uptime_seconds: 60,
            database: Component::Ok,
            indexer: Component::Ok,
            listen: Some("127.0.0.1:7390".parse().unwrap()),
        });
        snapshot.addresses = AddressBook {
            catalog: Some("http://127.0.0.1:7390/".into()),
            staff: Some("http://127.0.0.1:7390/equipe".into()),
            ..AddressBook::default()
        };
        snapshot.operations.publication = publication;
    });
    panel
}

fn snapshot(panel: &mut Panel, change: impl FnOnce(&mut Snapshot)) {
    let Mode::Live(live) = &mut panel.mode else {
        unreachable!()
    };
    change(live.snapshot.get_or_insert_default());
}

fn published() -> Publication {
    Publication {
        phase: PublicationPhase::Published,
        name: Some("biblioteca.example.org".into()),
        address: Some("https://biblioteca.example.org".into()),
        port: 7443,
        until: Some("2027-03-20T12:00:00Z".into()),
        computer: Some("192.168.0.10".into()),
        ..Publication::default()
    }
}

fn screen(panel: &Panel, lang: &str, (width, height): (u16, u16)) -> String {
    let m = Messages::new(lang)
        .unwrap()
        .in_zone(TimeZone::get("America/Bahia").unwrap());
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|f| draw(f, panel, &m, false)).unwrap();
    let buffer = terminal.backend().buffer();
    (0..height)
        .map(|y| {
            (0..width)
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
                .trim_end()
                .to_owned()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The screen without line breaks and borders, to find sentences that wrap.
fn flat(text: &str) -> String {
    text.split(|c: char| c.is_whitespace() || c == '│')
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The section with everything below the fold, in one line of single spaces.
fn whole(panel: &mut Panel, lang: &str, size: (u16, u16)) -> String {
    let mut text = String::new();
    for offset in [0, 4, 8, 12, 16, 20, 30] {
        panel.scroll = offset;
        text += &screen(panel, lang, size);
        text.push('\n');
    }
    panel.scroll = 0;
    flat(&text)
}

fn press(panel: &mut Panel, code: KeyCode) {
    panel.handle(
        &Event::Key(KeyEvent::new(code, KeyModifiers::NONE)),
        160,
        50,
    );
}

fn asked(panel: &mut Panel) -> Option<PublicationAction> {
    match panel.diagnostics.requested.take()? {
        ObservationRequest::Operate(Operation::Publication(action)) => Some(action),
        other => panic!("{other:?}"),
    }
}

#[test]
fn publishing_goes_through_a_form_and_a_review_that_starts_on_back() {
    let mut panel = library(false, Some(Publication::default()));
    panel.scroll = 9;
    press(&mut panel, KeyCode::Char('i'));
    for c in "https://Biblioteca.example.org/".chars() {
        press(&mut panel, KeyCode::Char(c));
    }
    for _ in 0..3 {
        press(&mut panel, KeyCode::Enter);
    }
    let review = flat(&screen(&panel, "pt-BR", (80, 24)));
    for text in [
        "https://biblioteca.example.org",
        "A área da equipe fica fora da internet",
        "registro público",
        "letsencrypt.org/repository",
        "(*) Voltar",
        "( ) Publicar",
        "Confirmar escolha",
    ] {
        assert!(review.contains(text), "{text}\n{review}");
    }
    assert!(asked(&mut panel).is_none(), "the form asked for something");
    // Enter on "Back" returns to the form with what was typed.
    press(&mut panel, KeyCode::Enter);
    assert!(asked(&mut panel).is_none());
    let form = screen(&panel, "pt-BR", (80, 24));
    assert!(form.contains("biblioteca.example.org") && form.contains(PERSONAL_PORT));
    for _ in 0..3 {
        press(&mut panel, KeyCode::Enter);
    }
    press(&mut panel, KeyCode::Right);
    press(&mut panel, KeyCode::Enter);
    assert_eq!(
        asked(&mut panel),
        Some(PublicationAction::Publish(PublicationDraft {
            route: PublicationRoute::Direct,
            code: TunnelCode::default(),
            other_port: "7480".into(),
            name: "biblioteca.example.org".into(),
            port: PERSONAL_PORT.into(),
            staff: Some(false),
        }))
    );
    assert!(panel.form.is_none() && panel.diagnostics.pending);
    assert_eq!(panel.scroll, 0, "the answer is out of sight");
}

#[test]
fn the_form_keeps_what_was_typed_and_says_which_field_is_wrong() {
    let mut panel = library(true, Some(Publication::default()));
    press(&mut panel, KeyCode::Char('i'));
    for c in "biblioteca".chars() {
        press(&mut panel, KeyCode::Char(c));
    }
    panel.submit_form();
    let shown = screen(&panel, "pt-BR", (80, 24));
    assert!(shown.contains("Digite um nome completo"), "{shown}");
    for c in ".example.org".chars() {
        press(&mut panel, KeyCode::Char(c));
    }
    press(&mut panel, KeyCode::Tab);
    for _ in 0..3 {
        press(&mut panel, KeyCode::Backspace);
    }
    for c in "80".chars() {
        press(&mut panel, KeyCode::Char(c));
    }
    panel.submit_form();
    let shown = screen(&panel, "pt-BR", (80, 24));
    assert!(shown.contains("A porta é 443"), "{shown}");
    assert!(shown.contains("biblioteca.example.org"), "{shown}");
    assert!(asked(&mut panel).is_none());
}

#[test]
fn the_staff_area_goes_public_only_when_chosen_and_never_with_an_address_of_its_own() {
    let mut panel = library(true, Some(published()));
    press(&mut panel, KeyCode::Char('i'));
    press(&mut panel, KeyCode::Tab);
    press(&mut panel, KeyCode::Tab);
    press(&mut panel, KeyCode::Right);
    press(&mut panel, KeyCode::Enter);
    let review = screen(&panel, "en", (80, 24));
    assert!(review.contains("staff sign-in page"), "{review}");

    let mut panel = library(true, Some(Publication::default()));
    snapshot(&mut panel, |snapshot| {
        snapshot.addresses.observed_mode = Some(StaffAccess::SeparateListener {
            listen: "127.0.0.1:7391".parse().unwrap(),
            allow_ips: vec![],
        });
    });
    press(&mut panel, KeyCode::Char('i'));
    assert!(!screen(&panel, "en", (80, 24)).contains("Catalog and staff"));
}

#[test]
fn every_problem_states_what_happened_what_to_do_and_when_it_tries_again() {
    use PublicationProblem as P;
    for lang in ["en", "pt-BR"] {
        let m = Messages::new(lang).unwrap();
        for problem in [
            P::NameNotFound,
            P::NotReached,
            P::AnotherAnswer,
            P::NameForbids,
            P::NameRefused,
            P::TooMany,
            P::NoAuthority,
            P::Refused,
            P::CannotSave,
        ] {
            let mut panel = library(
                false,
                Some(Publication {
                    phase: PublicationPhase::Waiting,
                    problem: Some(problem),
                    until: None,
                    next: Some("2026-12-22T15:30:00Z".into()),
                    ..published()
                }),
            );
            let shown = whole(&mut panel, lang, (100, 30));
            assert!(shown.contains(&m.get("access-internet-problem")), "{shown}");
            assert!(
                shown.contains(&m.get("publish-next")),
                "{problem:?} {shown}"
            );
            assert!(shown.contains("12:30"), "{problem:?} {shown}");
            press(&mut panel, KeyCode::Char('t'));
            assert_eq!(asked(&mut panel), Some(PublicationAction::Retry));
        }
        for (phase, reason) in [
            (PublicationPhase::PortBusy, "publish-busy-reason"),
            (PublicationPhase::PortRefused, "publish-denied-reason"),
        ] {
            let mut panel = library(
                false,
                Some(Publication {
                    phase,
                    until: None,
                    ..published()
                }),
            );
            let shown = whole(&mut panel, lang, (160, 50));
            let reason = m.values(reason, &[("port", "7443".into())]);
            assert!(shown.contains(&reason), "{reason}\n{shown}");
        }
    }
}

#[test]
fn the_card_explains_each_state_at_every_size() {
    for size in SIZES {
        let mut panel = library(false, Some(Publication::default()));
        let shown = whole(&mut panel, "pt-BR", size);
        assert!(shown.contains("Não publicada"), "{size:?}\n{shown}");
        assert!(shown.contains("Publicar [i]") && !shown.contains("Despublicar"));

        let mut panel = library(false, Some(published()));
        let shown = whole(&mut panel, "pt-BR", size);
        for text in [
            "A biblioteca está na internet",
            "https://biblioteca.example.org",
            "Só o catálogo",
            "Sim, certificado até 20/03/2027",
            "Despublicar [p]",
            "Alterar [i]",
        ] {
            assert!(shown.contains(text), "{text} {size:?}\n{shown}");
        }

        let mut panel = library(
            false,
            Some(Publication {
                phase: PublicationPhase::Waiting,
                problem: Some(PublicationProblem::NotReached),
                until: None,
                ..published()
            }),
        );
        let shown = screen(&panel, "pt-BR", size);
        for text in ["[t]", "[i]", "[p]", "[v]"] {
            assert!(shown.contains(text), "{text} {size:?}\n{shown}");
        }
        assert!(
            whole(&mut panel, "pt-BR", size).contains("192.168.0.10, porta 7443"),
            "{size:?}"
        );
    }
    let mut panel = library(false, None);
    assert!(whole(&mut panel, "en", (80, 24)).contains("Start the server"));
    press(&mut panel, KeyCode::Char('i'));
    assert!(panel.form.is_none());
}

#[test]
fn unpublishing_asks_first_and_says_that_nothing_changes_inside() {
    let mut panel = library(false, Some(published()));
    press(&mut panel, KeyCode::Char('p'));
    let shown = flat(&screen(&panel, "pt-BR", (80, 24)));
    assert!(shown.contains("Dentro da biblioteca nada muda"), "{shown}");
    press(&mut panel, KeyCode::Enter);
    assert!(asked(&mut panel).is_none());
    press(&mut panel, KeyCode::Char('y'));
    assert_eq!(asked(&mut panel), Some(PublicationAction::Stop));
}

#[test]
fn a_renewal_that_fails_warns_while_the_library_stays_published() {
    let mut panel = library(
        false,
        Some(Publication {
            problem: Some(PublicationProblem::NoAuthority),
            next: Some("2026-12-22T15:30:00Z".into()),
            ..published()
        }),
    );
    let shown = whole(&mut panel, "pt-BR", (100, 30));
    assert!(shown.contains("A biblioteca está na internet"), "{shown}");
    assert!(shown.contains("A autoridade de certificados não respondeu"));
    assert!(shown.contains("Tentar já [t]"));
}

#[test]
fn home_says_how_the_library_is_on_the_internet_only_when_it_was_published() {
    for size in [(80, 24), (160, 50)] {
        let mut panel = library(false, Some(Publication::default()));
        panel.section = Section::Dashboard;
        assert!(!whole(&mut panel, "pt-BR", size).contains("Internet:"));
        let mut panel = library(false, Some(published()));
        panel.section = Section::Dashboard;
        assert!(whole(&mut panel, "pt-BR", size).contains("Internet: Publicada"));
        let mut panel = library(
            false,
            Some(Publication {
                problem: Some(PublicationProblem::NotReached),
                ..published()
            }),
        );
        panel.section = Section::Dashboard;
        assert!(whole(&mut panel, "pt-BR", size).contains("Internet: A visita que confere"));
    }
}

const COMMAND: &str =
    "sudo cloudflared service install eyJhIjoiYWNjb3VudCIsInQiOiJ0dW5uZWwiLCJzIjoiYzJWamNtVjAifQ==";

fn through_tunnel() -> Publication {
    Publication {
        route: PublicationRoute::Tunnel,
        port: 7480,
        until: None,
        connector: Some("2026.12.0".into()),
        has_connector: true,
        ..published()
    }
}

#[test]
fn the_tunnel_is_a_choice_of_the_form_that_keeps_the_name_and_hides_the_code() {
    let mut panel = library(false, Some(Publication::default()));
    press(&mut panel, KeyCode::Char('i'));
    for c in "biblioteca.example.org".chars() {
        press(&mut panel, KeyCode::Char(c));
    }
    press(&mut panel, KeyCode::BackTab);
    press(&mut panel, KeyCode::Right);
    let form = flat(&screen(&panel, "pt-BR", (80, 24)));
    for text in [
        "(*) Túnel na Cloudflare",
        "biblioteca.example.org",
        "Create Tunnel",
        "7480",
        "( ) Catálogo e equipe",
    ] {
        assert!(form.contains(text), "{text}\n{form}");
    }
    panel.submit_form();
    let form = screen(&panel, "pt-BR", (80, 24));
    assert!(form.contains("Cole o comando inteiro"), "{form}");
    // The whole command, as people copy it, with the line break of a web page.
    panel.handle(&Event::Paste(format!("{COMMAND}\n")), 80, 24);
    let form = screen(&panel, "pt-BR", (80, 24));
    assert!(form.contains("****") && !form.contains("eyJ"), "{form}");
    panel.submit_form();
    let review = flat(&screen(&panel, "pt-BR", (80, 24)));
    for text in [
        "https://biblioteca.example.org",
        "http://localhost:7480",
        "pode ver o que passa",
        "será baixado agora",
        "A área da equipe fica fora da internet",
        "(*) Voltar",
        "Confirmar escolha",
    ] {
        assert!(review.contains(text), "{text}\n{review}");
    }
    assert!(!review.contains("eyJ") && !review.contains("Let's Encrypt"));
    // Back keeps the code, and going on asks for the publication.
    press(&mut panel, KeyCode::Enter);
    panel.submit_form();
    press(&mut panel, KeyCode::Right);
    press(&mut panel, KeyCode::Enter);
    let Some(PublicationAction::Publish(draft)) = asked(&mut panel) else {
        panic!("nothing was asked");
    };
    assert_eq!(draft.route, PublicationRoute::Tunnel);
    assert_eq!((draft.port.as_str(), draft.staff), ("7480", Some(false)));
    assert_eq!(Some(draft.code.expose()), COMMAND.split(' ').next_back());
    assert!(!format!("{draft:?}").contains("eyJ"));
}

#[test]
fn a_tunnel_in_use_does_not_ask_for_its_code_again() {
    let mut panel = library(false, Some(through_tunnel()));
    press(&mut panel, KeyCode::Char('i'));
    let form = flat(&screen(&panel, "en", (80, 24)));
    assert!(form.contains("already saved"), "{form}");
    panel.submit_form();
    let review = flat(&screen(&panel, "en", (80, 24)));
    assert!(review.contains("http://localhost:7480"), "{review}");
    assert!(!review.contains("will be downloaded"), "{review}");
    // The other way has its own port and needs no code.
    let mut panel = library(false, Some(through_tunnel()));
    press(&mut panel, KeyCode::Char('i'));
    press(&mut panel, KeyCode::BackTab);
    press(&mut panel, KeyCode::Right);
    let form = screen(&panel, "en", (80, 24));
    assert!(
        form.contains("(*) Straight") && form.contains("443"),
        "{form}"
    );
}

#[test]
fn the_card_of_a_tunnel_says_its_way_its_protection_and_each_problem() {
    use PublicationProblem as P;
    for size in SIZES {
        let mut panel = library(false, Some(through_tunnel()));
        let shown = whole(&mut panel, "pt-BR", size);
        for text in [
            "A biblioteca está na internet",
            "Túnel na conta da biblioteca",
            "certificado da Cloudflare",
            "2026.12.0",
            "Despublicar [p]",
        ] {
            assert!(shown.contains(text), "{text} {size:?}\n{shown}");
        }
        assert!(!shown.contains("roteador"), "{shown}");
    }
    for lang in ["en", "pt-BR"] {
        let m = Messages::new(lang).unwrap();
        for (problem, reason) in [
            (P::NoConnector, "publish-no-program"),
            (P::CodeRefused, "publish-code-refused"),
            (P::NoTunnel, "publish-no-tunnel"),
            (P::WrongRoute, "publish-wrong-route"),
            (P::NotConfirmed, "publish-not-confirmed"),
        ] {
            let mut panel = library(
                false,
                Some(Publication {
                    phase: PublicationPhase::Waiting,
                    problem: Some(problem),
                    ..through_tunnel()
                }),
            );
            let shown = whole(&mut panel, lang, (100, 30));
            assert!(shown.contains(&flat(&m.get(reason))), "{reason}\n{shown}");
            let help = m.values(&format!("{reason}-help"), &[("port", "7480".into())]);
            assert!(shown.contains(&flat(&help)), "{help}\n{shown}");
        }
    }
}

#[test]
fn the_program_of_the_tunnel_is_updated_where_versions_are_and_only_with_a_tunnel() {
    let mut panel = library(false, Some(published()));
    panel.section = Section::Updates;
    assert!(!whole(&mut panel, "pt-BR", (80, 24)).contains("programa do túnel"));
    press(&mut panel, KeyCode::Char('t'));
    assert!(panel.form.is_none());
    let mut panel = library(false, Some(through_tunnel()));
    panel.section = Section::Updates;
    let shown = screen(&panel, "pt-BR", (80, 24));
    assert!(shown.contains("[t]"), "{shown}");
    press(&mut panel, KeyCode::Char('t'));
    let form = flat(&screen(&panel, "pt-BR", (80, 24)));
    assert!(form.contains("para por alguns instantes"), "{form}");
    press(&mut panel, KeyCode::Char('y'));
    assert_eq!(asked(&mut panel), Some(PublicationAction::UpdateConnector));

    let mut panel = library(false, Some(through_tunnel()));
    press(&mut panel, KeyCode::Char('p'));
    assert!(flat(&screen(&panel, "pt-BR", (80, 24))).contains("código do túnel é apagado"));
}
