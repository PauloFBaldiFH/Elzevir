// SPDX-License-Identifier: GPL-3.0-or-later
//! Pure live-dashboard rendering and failure transitions.
#![expect(clippy::unwrap_used, reason = "rendering helpers fail tests on errors")]

use elzevir_panel::{
    Component, Details, Host, Institution, Messages, Mode, Panel, ServerStatus, Snapshot, Storage,
    draw,
};
use ratatui::{Terminal, backend::TestBackend};

fn screen(panel: &Panel, language: &str) -> String {
    sized_screen(panel, language, 140, 30)
}

fn sized_screen(panel: &Panel, language: &str, width: u16, height: u16) -> String {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    let messages = Messages::new(language).unwrap();
    terminal
        .draw(|frame| draw(frame, panel, &messages, true))
        .unwrap();
    terminal
        .backend()
        .buffer()
        .content
        .chunks(usize::from(width))
        .map(|row| {
            row.iter()
                .map(ratatui::buffer::Cell::symbol)
                .collect::<String>()
                .trim_end()
                .to_owned()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn connected_details() -> Details {
    Details {
        version: "0.0.0".to_owned(),
        pid: 42,
        uptime_seconds: 123,
        database: Component::Ok,
        indexer: Component::Ok,
        listen: Some("127.0.0.1:8080".parse().unwrap()),
    }
}

fn connected() -> Panel {
    let mut panel = Panel::live(Institution {
        name: Some("Biblioteca de teste".to_owned()),
        configured_listen: Some("127.0.0.1:0".parse().unwrap()),
        ..Institution::default()
    });
    let details = connected_details();
    if let Mode::Live(state) = &mut panel.mode {
        state.snapshot = Some(Snapshot {
            status: ServerStatus::Running(details),
            storage: Storage {
                database_bytes: Some(4 * 1024 * 1024),
                wal_bytes: Some(0),
                available_bytes: Some(100 * 1024 * 1024),
                capacity_bytes: Some(1 << 30),
            },
            host: Host {
                cpu_percent: Some(12.5),
                memory_bytes: Some((1024 * 1024 * 1024, 8 * 1024 * 1024 * 1024)),
                ..Host::default()
            },
            addresses: elzevir_panel::AddressBook {
                observed_mode: Some(elzevir_panel::StaffAccess::SameAddress),
                catalog: Some("http://127.0.0.1:8080/".to_owned()),
                staff: Some("http://127.0.0.1:8080/equipe".to_owned()),
                ..elzevir_panel::AddressBook::default()
            },
            ..Snapshot::default()
        });
    }
    panel
}

#[test]
fn local_catalog_check_never_claims_tls_or_uses_the_release_status() {
    use elzevir_panel::CheckResult;
    let mut panel = connected();
    for (result, en, pt) in [
        (CheckResult::NotRun, "Not tested yet", "Ainda não testado"),
        (CheckResult::Ok, "Answers", "Responde"),
        (CheckResult::Failed, "Does not answer", "Não responde"),
    ] {
        if let Mode::Live(live) = &mut panel.mode {
            live.snapshot.as_mut().unwrap().addresses.catalog_test = result;
        }
        for (lang, expected) in [("en", en), ("pt-BR", pt)] {
            for (width, height) in [(80, 24), (160, 45)] {
                let display = sized_screen(&panel, lang, width, height);
                assert!(
                    display.lines().take(12).any(|line| line.contains(expected)),
                    "{display}"
                );
                assert!(!display.contains("HTTPS"), "{display}");
            }
        }
    }
}

#[test]
fn live_navigation_tracks_numeric_shortcuts_at_every_breakpoint() {
    use elzevir_panel::Section;
    use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
    let labels = [
        "tab-overview",
        "tab-health",
        "tab-access",
        "tab-backup",
        "tab-updates",
        "tab-restart",
        "tab-settings",
    ];
    for lang in ["en", "pt-BR"] {
        let m = Messages::new(lang).unwrap();
        for (w, h) in [
            (80, 18),
            (80, 24),
            (99, 24),
            (100, 30),
            (120, 30),
            (160, 45),
        ] {
            let mut panel = connected();
            let mut first = None;
            for (n, expected) in ('1'..='7').zip(Section::ALL) {
                panel.handle(
                    &Event::Key(KeyEvent::new(KeyCode::Char(n), KeyModifiers::NONE)),
                    w,
                    h,
                );
                assert_eq!(panel.section, expected);
                let display = sized_screen(&panel, lang, w, h);
                let row = display.lines().nth(1).unwrap();
                let expected_labels: Vec<_> = labels
                    .iter()
                    .enumerate()
                    .map(|(i, key)| {
                        let label = m.get(key);
                        if w < 100 {
                            label
                        } else {
                            format!("{} {label}", i + 1)
                        }
                    })
                    .collect();
                assert_eq!(
                    row.split_whitespace().collect::<Vec<_>>().join(" "),
                    expected_labels.join(" "),
                    "{w}×{h} {expected:?}"
                );
                assert_eq!(
                    row,
                    first.get_or_insert_with(|| row.to_owned()),
                    "{w}×{h} {expected:?}"
                );
            }
        }
    }
}

#[test]
fn live_navigation_preserves_compact_installation_guidance() {
    use elzevir_panel::{Inspection, InstallationIssue};
    for lang in ["en", "pt-BR"] {
        let m = Messages::new(lang).unwrap();
        for (issue, reason, label, path) in [
            (
                InstallationIssue::New,
                "inspect-new",
                "desk-data",
                "/library",
            ),
            (
                InstallationIssue::Unavailable,
                "inspect-unknown",
                "inspect-path",
                "/library/data",
            ),
            (
                InstallationIssue::InvalidConfig,
                "inspect-config",
                "inspect-config-path",
                "/library/server.toml",
            ),
            (
                InstallationIssue::MissingDatabase,
                "inspect-no-db",
                "desk-data",
                "/library",
            ),
            (
                InstallationIssue::DamagedDatabase,
                "inspect-bad-db",
                "desk-data",
                "/library",
            ),
        ] {
            let mut panel = connected();
            panel.inspection = Some(Inspection {
                location: path.into(),
                issue,
                running: false,
                managed: false,
                administrator: None,
            });
            for h in [18, 24] {
                let screen = sized_screen(&panel, lang, 80, h);
                let compact = screen.split_whitespace().collect::<Vec<_>>().join(" ");
                assert!(compact.contains(&m.get(reason)), "{screen}");
                assert!(compact.contains(&m.get(label)), "{screen}");
                assert!(compact.contains(path), "{screen}");
                panel.scroll = 2;
                let scrolled = sized_screen(&panel, lang, 80, h);
                assert_eq!(screen.lines().nth(1), scrolled.lines().nth(1));
                assert!(scrolled.contains(&m.get("inspect-diagnosis")), "{scrolled}");
                panel.scroll = 0;
            }
        }
    }
}

#[test]
fn live_dashboard_is_translated_and_separates_configured_and_observed() {
    let panel = connected();
    insta::assert_snapshot!(screen(&panel, "en"));
    insta::assert_snapshot!(screen(&panel, "pt-BR"));
    for language in ["en", "pt-BR"] {
        let text = screen(&panel, language);
        assert!(!text.contains("DEMO"));
        assert!(!text.contains("panel-"));
        assert!(text.contains("127.0.0.1:0"));
        assert!(text.contains("127.0.0.1:8080"));
    }
}

#[test]
fn failures_and_old_observations_never_show_old_health_as_current() {
    let mut panel = connected();
    if let Mode::Live(state) = &mut panel.mode {
        state.age_seconds = 6;
    }
    let stale = screen(&panel, "en");
    assert!(stale.contains("No recent observation"));
    assert!(!stale.contains("PID: 42"));
    for (status, expected) in [
        (ServerStatus::Stopped, "Off"),
        (ServerStatus::Unavailable, "Unavailable"),
    ] {
        if let Mode::Live(state) = &mut panel.mode {
            state.age_seconds = 0;
            state.snapshot = Some(Snapshot {
                status,
                ..Snapshot::default()
            });
        }
        let text = screen(&panel, "en");
        assert!(text.contains(expected));
        assert!(!text.contains("PID: 42"));
    }
}

#[test]
fn untrusted_strings_cannot_inject_terminal_controls() {
    let mut panel = connected();
    if let Mode::Live(state) = &mut panel.mode {
        state.institution.name = Some("library\x1b[31m\u{202e}name".to_owned());
        if let Some(Snapshot {
            status: ServerStatus::Running(details),
            ..
        }) = &mut state.snapshot
        {
            details.version = "0\x1b[2J".to_owned();
        }
    }
    let text = screen(&panel, "en");
    assert!(!text.contains('\x1b') && !text.contains('\u{202e}'));
}

#[test]
fn live_states_and_sections_have_both_translations() {
    for language in ["en", "pt-BR"] {
        let mut panel = connected();
        for section in elzevir_panel::Section::ALL {
            panel.section = section;
            assert!(!screen(&panel, language).contains("panel-"));
        }
        panel.section = elzevir_panel::Section::Dashboard;
        if let Mode::Live(state) = &mut panel.mode
            && let Some(snapshot) = &mut state.snapshot
            && let ServerStatus::Running(details) = &snapshot.status
        {
            let mut details = details.clone();
            details.indexer = Component::Failed;
            snapshot.status = ServerStatus::Degraded(details);
        }
        assert!(!screen(&panel, language).contains("panel-"));
        if let Mode::Live(state) = &mut panel.mode {
            state.snapshot = None;
        }
        assert!(!screen(&panel, language).contains("panel-"));
    }
}

#[test]
fn wildcard_binding_is_rendered_as_a_local_address_not_a_publication_claim() {
    for (bound, local) in [
        ("0.0.0.0:8080", "http://127.0.0.1:8080/"),
        ("[::]:8080", "http://[::1]:8080/"),
    ] {
        let mut panel = connected();
        if let Mode::Live(state) = &mut panel.mode
            && let Some(Snapshot {
                status: ServerStatus::Running(details),
                ..
            }) = &mut state.snapshot
        {
            details.listen = Some(bound.parse().unwrap());
            if let Some(snapshot) = &mut state.snapshot {
                snapshot.addresses.catalog = Some(local.to_owned());
                snapshot.addresses.staff = Some(format!("{local}equipe"));
            }
        }
        let text = screen(&panel, "en");
        assert!(text.contains(local));
        assert!(text.contains("Not tested yet"));
        assert!(!text.contains("Public HTTPS"));
    }
}

#[test]
fn refresh_and_scroll_are_ui_actions_without_backend_io() {
    use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
    let mut panel = connected();
    panel.handle(
        &Event::Key(KeyEvent::new(KeyCode::Char('f'), KeyModifiers::NONE)),
        140,
        30,
    );
    assert!(panel.refresh_requested);
    panel.handle(
        &Event::Key(KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE)),
        140,
        30,
    );
    assert!(panel.scroll > 0);
    panel.handle(
        &Event::Key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE)),
        140,
        30,
    );
    assert_eq!(panel.scroll, 0);
}

#[test]
fn diagnostics_show_translated_checks_events_and_explicit_actions() {
    use elzevir_panel::{CheckResult, Diagnostics, LogEntry, LogEvent, LogFeed, LogState};
    use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
    let mut panel = connected();
    panel.section = elzevir_panel::Section::Diagnostics;
    if let Mode::Live(state) = &mut panel.mode
        && let Some(snapshot) = &mut state.snapshot
    {
        snapshot.diagnostics = Diagnostics {
            quick_check: CheckResult::Ok,
            catalog_http: CheckResult::Failed,
            verified_at: Some("2026-11-16T12:00:00Z".to_owned()),
            logs: LogFeed {
                state: LogState::Ready,
                entries: vec![LogEntry {
                    timestamp: "2026-11-16T12:00:00Z".to_owned(),
                    event: LogEvent::ServerStarted,
                }],
                ..LogFeed::default()
            },
            ..Diagnostics::default()
        };
    }
    for (lang, event) in [("en", "Server started"), ("pt-BR", "Servidor ligado")] {
        let text = screen(&panel, lang);
        let m = Messages::new(lang).unwrap();
        assert!(text.contains(&m.time("2026-11-16T12:00:00Z")));
        assert!(text.contains(&m.values("health-attention", &[("count", "1".into())])));
        assert!(text.contains(event));
        assert!(!text.contains("panel-"));
        insta::assert_snapshot!(format!("diagnostics_{lang}"), text);
    }
    for key in ['v', 'e'] {
        panel.handle(
            &Event::Key(KeyEvent::new(KeyCode::Char(key), KeyModifiers::NONE)),
            140,
            30,
        );
    }
    assert!(panel.diagnostics.pending);
    assert_eq!(
        panel.diagnostics.requested,
        Some(elzevir_panel::ObservationRequest::Export)
    );
}

#[test]
fn diagnostic_states_events_and_exports_are_localized_without_terminal_payloads() {
    use elzevir_panel::{CheckResult, ExportState, LogEntry, LogEvent, LogState};
    let mut panel = connected();
    panel.section = elzevir_panel::Section::Diagnostics;
    for language in ["en", "pt-BR"] {
        for event in [
            LogEvent::ServerStarted,
            LogEvent::ServerStopped,
            LogEvent::ServerFailed,
            LogEvent::IndexerCommitted,
            LogEvent::IndexerFailed,
            LogEvent::IndexerPanicked,
            LogEvent::AdminHandlerFailed,
            LogEvent::RuntimeCleanupFailed,
        ] {
            if let Mode::Live(state) = &mut panel.mode
                && let Some(snapshot) = &mut state.snapshot
            {
                let values = &mut snapshot.diagnostics;
                values.logs.state = LogState::Ready;
                values.logs.entries = vec![LogEntry {
                    timestamp: "2026-11-16T12:00:00Z".to_owned(),
                    event,
                }];
                values.quick_check = CheckResult::Unknown;
                values.export = ExportState::Saved("test\x1b[2J\u{202e}.zip".to_owned());
            }
            let text = screen(&panel, language);
            assert!(!text.contains("panel-"));
            assert!(!text.contains('\x1b') && !text.contains('\u{202e}'));
        }
        for log_state in [LogState::Missing, LogState::Unavailable, LogState::Ready] {
            if let Mode::Live(state) = &mut panel.mode
                && let Some(snapshot) = &mut state.snapshot
            {
                snapshot.diagnostics.logs.state = log_state;
                snapshot.diagnostics.logs.entries.clear();
                snapshot.diagnostics.logs.limited = true;
                snapshot.diagnostics.logs.omitted = 3;
                snapshot.diagnostics.export = ExportState::Failed;
            }
            assert!(!screen(&panel, language).contains("panel-"));
        }
    }
}

#[test]
fn addresses_separate_loaded_configuration_observation_and_local_tests() {
    use elzevir_panel::{AddressBook, CheckResult, StaffAccess};
    use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
    let mut panel = connected();
    panel.section = elzevir_panel::Section::Addresses;
    if let Mode::Live(state) = &mut panel.mode {
        state.institution.configured_access = Some(StaffAccess::SameAddress);
        if let Some(snapshot) = &mut state.snapshot {
            snapshot.addresses = AddressBook {
                observed_mode: Some(StaffAccess::Hostname {
                    catalog_host: "catalog.example".to_owned(),
                    staff_host: "staff.example".to_owned(),
                }),
                catalog: Some("http://catalog.example:8080/".to_owned()),
                staff: Some("http://staff.example:8080/equipe".to_owned()),
                catalog_test: CheckResult::Ok,
                staff_test: CheckResult::Failed,
                tested_at: Some("2026-11-16T12:00:00Z".to_owned()),
                ..AddressBook::default()
            };
        }
    }
    for lang in ["en", "pt-BR"] {
        let text = screen(&panel, lang);
        assert!(text.contains("http://staff.example:8080/equipe"));
        let m = Messages::new(lang).unwrap();
        assert!(text.contains(&m.time("2026-11-16T12:00:00Z")));
        assert!(!text.contains("panel-"));
        insta::assert_snapshot!(format!("addresses_{lang}"), text);
    }
    panel.handle(
        &Event::Key(KeyEvent::new(KeyCode::Char('v'), KeyModifiers::NONE)),
        140,
        30,
    );
    assert_eq!(
        panel.diagnostics.requested,
        Some(elzevir_panel::ObservationRequest::TestAddresses)
    );
    panel.handle(
        &Event::Key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::NONE)),
        140,
        30,
    );
    assert_eq!(
        panel.diagnostics.requested,
        Some(elzevir_panel::ObservationRequest::TestAddresses)
    );
}

#[test]
fn cloud_provider_answers_are_masked_and_bound_to_the_current_question_revision() {
    use elzevir_panel::{
        CloudOperation, CloudQuestion, CloudView, ObservationRequest, Operation, Section,
    };
    use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
    let mut panel = connected();
    panel.section = Section::Backup;
    if let Mode::Live(state) = &mut panel.mode {
        state.snapshot.as_mut().unwrap().operations.cloud = Some(CloudView {
            question: Some(CloudQuestion {
                id: "a".repeat(32),
                revision: "b".repeat(32),
                name: "config_token".to_owned(),
                help: String::new(),
                examples: vec![],
                default: String::new(),
                secret: true,
                refused: false,
            }),
            ..CloudView::default()
        });
    }
    for code in std::iter::once(KeyCode::Char('a'))
        .chain("fictional-private-token".chars().map(KeyCode::Char))
    {
        panel.handle(
            &Event::Key(KeyEvent::new(code, KeyModifiers::NONE)),
            120,
            32,
        );
    }
    for language in ["en", "pt-BR"] {
        assert!(!screen(&panel, language).contains("fictional-private-token"));
        assert!(screen(&panel, language).contains("********"));
    }
    panel.handle(
        &Event::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
        120,
        32,
    );
    panel.handle(
        &Event::Key(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE)),
        120,
        32,
    );
    assert!(
        matches!(&panel.diagnostics.requested,Some(ObservationRequest::Operate(Operation::Cloud(CloudOperation::Answer {revision,..}))) if *revision=="b".repeat(32))
    );
}

fn service_state(panel: &mut Panel, status: Option<ServerStatus>, age: u64) {
    if let Mode::Live(state) = &mut panel.mode {
        state.snapshot = status.map(|status| Snapshot {
            status,
            ..Snapshot::default()
        });
        state.age_seconds = age;
    }
}

fn service_key(panel: &mut Panel, key: char) {
    use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
    panel.handle(
        &Event::Key(KeyEvent::new(KeyCode::Char(key), KeyModifiers::NONE)),
        80,
        18,
    );
}

#[test]
fn service_shortcuts_require_an_applicable_recent_observation() {
    let mut panel = connected();
    panel.section = elzevir_panel::Section::Restart;
    let details = connected_details();
    for (status, age, allowed) in [
        (Some(ServerStatus::Stopped), 0, "i"),
        (Some(ServerStatus::Running(details.clone())), 5, "pt"),
        (Some(ServerStatus::Degraded(details.clone())), 5, "pt"),
        (Some(ServerStatus::Running(details)), 6, ""),
        (Some(ServerStatus::Stopped), 6, ""),
        (Some(ServerStatus::Unavailable), 0, ""),
        (None, 0, ""),
    ] {
        service_state(&mut panel, status, age);
        for pending in [false, true] {
            panel.diagnostics.pending = pending;
            for key in ['i', 'p', 't'] {
                service_key(&mut panel, key);
                assert_eq!(
                    panel.form.take().is_some(),
                    !pending && allowed.contains(key),
                    "{key}, {age}, {allowed}, {pending}"
                );
                assert!(panel.diagnostics.requested.is_none());
            }
        }
    }
}

#[test]
fn service_confirmation_cannot_survive_a_change_in_availability() {
    for key in ['i', 'p', 't'] {
        let mut panel = connected();
        panel.section = elzevir_panel::Section::Restart;
        if key == 'i' {
            service_state(&mut panel, Some(ServerStatus::Stopped), 0);
        }
        service_key(&mut panel, key);
        assert!(panel.form.is_some());
        service_state(
            &mut panel,
            Some(ServerStatus::Stopped),
            if key == 'i' { 6 } else { 0 },
        );
        service_key(&mut panel, 'y');
        assert!(panel.diagnostics.requested.is_none());
        for lang in ["en", "pt-BR"] {
            let messages = Messages::new(lang).unwrap();
            let shown = sized_screen(&panel, lang, 80, 18);
            for id in ["service-changed", "restore-back"] {
                assert_ne!(messages.get(id), id);
                assert!(shown.contains(&messages.get(id)), "{shown}");
            }
            assert!(!shown.contains(&messages.get("op-confirm")));
        }
        if key == 'i' {
            service_state(&mut panel, Some(ServerStatus::Stopped), 0);
        }
        panel.submit_form();
        assert!(panel.diagnostics.requested.is_none());
    }
}

#[test]
fn service_controls_fit_the_smallest_screen_and_distinguish_managed_stops() {
    for lang in ["en", "pt-BR"] {
        let messages = Messages::new(lang).unwrap();
        for managed in [false, true] {
            let mut panel = Panel::live(Institution {
                managed,
                ..Institution::default()
            });
            panel.section = elzevir_panel::Section::Restart;
            service_state(&mut panel, Some(ServerStatus::Stopped), 0);
            for width in [80, 120] {
                let whole = sized_screen(&panel, lang, width, 18);
                // The state is in the first card; the buttons are the last rows.
                let shown = whole
                    .lines()
                    .map(|line| {
                        let two_cards = width == 120 && !line.contains("[m]");
                        let cells = if two_cards { 59 } else { usize::MAX };
                        line.chars().take(cells).collect::<String>()
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                let hint = if managed {
                    "service-managed-stopped"
                } else {
                    "service-stopped-hint"
                };
                assert_ne!(messages.get(hint), hint);
                assert!(
                    shown
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                        .contains(&messages.get(hint)),
                    "{shown}"
                );
                assert!(
                    shown.contains(if managed { "[t]" } else { "[i]" }),
                    "{shown}"
                );
                assert_eq!(shown.contains("[i]"), !managed);
                assert!(shown.contains("[m]"));
                assert!(!shown.contains("[p]"));
                assert!(!shown.contains("[c]"));
            }
            service_state(&mut panel, Some(ServerStatus::Stopped), 6);
            assert!(
                sized_screen(&panel, lang, 80, 18).contains(&messages.get("panel-state-stale"))
            );
        }
    }
}

#[test]
fn the_service_section_starts_and_stops_a_personal_server_and_restarts_a_managed_one() {
    use elzevir_panel::{Operation, Section, ServerAction};
    use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
    let press = |panel: &mut Panel, key| {
        panel.handle(
            &Event::Key(KeyEvent::new(KeyCode::Char(key), KeyModifiers::NONE)),
            140,
            30,
        );
    };
    let chosen = |key| {
        let mut panel = connected();
        panel.section = Section::Restart;
        if key == 'i' {
            service_state(&mut panel, Some(ServerStatus::Stopped), 0);
        }
        press(&mut panel, key);
        panel.form.take().and_then(elzevir_panel::Form::finish)
    };
    assert_eq!(chosen('i'), Some(Operation::Server(ServerAction::Start)));
    assert_eq!(chosen('p'), Some(Operation::Server(ServerAction::Stop)));
    assert_eq!(chosen('t'), Some(Operation::Server(ServerAction::Restart)));
    for language in ["en", "pt-BR"] {
        let mut panel = connected();
        panel.section = Section::Restart;
        let messages = Messages::new(language).unwrap();
        for key in [
            "op-server-start",
            "op-server-stop",
            "op-server-restart",
            "op-server-done",
            "service-uptime",
            "service-stopped-hint",
            "ui-reboot",
        ] {
            assert_ne!(messages.get(key), key);
        }
        let shown = screen(&panel, language);
        for button in ["ui-start", "ui-stop", "ui-restart", "ui-reboot"] {
            let text = messages.get(button);
            let text = text.trim_start_matches(|c: char| !c.is_alphabetic());
            assert!(shown.contains(text), "{button}\n{shown}");
        }
        insta::assert_snapshot!(format!("service_{language}"), shown);
    }

    let mut managed = Panel::live(Institution {
        managed: true,
        ..Institution::default()
    });
    managed.section = Section::Restart;
    press(&mut managed, 'p');
    assert!(
        managed.form.is_none(),
        "the service manager stops a managed server"
    );
    press(&mut managed, 't');
    assert!(matches!(
        managed.form.take().map(|form| form.operation),
        Some(Operation::Restart { .. })
    ));
}

#[test]
fn the_settings_form_shows_every_field_and_picks_the_language_from_buttons() {
    use elzevir_panel::{Operation, Section};
    use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
    let press = |panel: &mut Panel, code| {
        panel.handle(
            &Event::Key(KeyEvent::new(code, KeyModifiers::NONE)),
            140,
            30,
        );
    };
    let mut panel = Panel::live(Institution {
        name: Some("Biblioteca de teste".to_owned()),
        configured_listen: Some("127.0.0.1:7390".parse().unwrap()),
        language: Some("pt-BR".to_owned()),
        ..Institution::default()
    });
    panel.section = Section::Restart;
    press(&mut panel, KeyCode::Char('c'));
    let shown = screen(&panel, "pt-BR");
    for text in [
        "Nome da biblioteca",
        "Biblioteca de teste",
        "127.0.0.1:7390",
        "English",
        "Português",
        "Salvar",
    ] {
        assert!(shown.contains(text), "{text}\n{shown}");
    }
    insta::assert_snapshot!("settings_form_pt-BR", shown);
    // Typing never edits a choice; the arrows change it.
    press(&mut panel, KeyCode::Tab);
    press(&mut panel, KeyCode::Tab);
    press(&mut panel, KeyCode::Char('x'));
    press(&mut panel, KeyCode::Right);
    panel.submit_form();
    assert!(panel.form.is_none());
    assert!(matches!(
        &panel.diagnostics.requested,
        Some(elzevir_panel::ObservationRequest::Operate(Operation::Settings { name, listen, language }))
            if name == "Biblioteca de teste" && listen == "127.0.0.1:7390" && language == "en"
    ));
}

#[test]
fn local_backup_form_shows_scope_codec_and_destination() {
    let mut panel = connected();
    panel.section = elzevir_panel::Section::Backup;
    panel.form = Some(elzevir_panel::Form::new(
        elzevir_panel::Operation::BackupNow {
            options: elzevir_panel::BackupOptions::default(),
            folder: String::new(),
        },
    ));
    for language in ["en", "pt-BR"] {
        insta::assert_snapshot!(format!("local_backup_{language}"), screen(&panel, language));
    }
}

#[test]
fn long_backup_names_keep_their_end_through_selection_and_review() {
    use elzevir_panel::{
        BackupFormat, BackupScope, CloudOperation, Form, Operation, RestoreReview,
    };
    let mut panel = connected();
    panel.section = elzevir_panel::Section::Backup;
    panel.backups.page = elzevir_panel::BackupPage::Restore;
    let folder = format!(r"C:\Biblioteca\{}São José", "Coleções antigas\\".repeat(36));
    let file = format!("Acervo-{}-sexta.elzevir.zst", "東京".repeat(24));
    let review = RestoreReview {
        personal_offline: false,
        format: BackupFormat::Zstandard,
        token: "d".repeat(32),
        id: "b".repeat(32),
        file,
        created: "2026-12-14".into(),
        scope: BackupScope::Full,
        library: Some("Biblioteca Horizonte".into()),
        cloud: true,
        managed: false,
    };
    if let Mode::Live(state) = &mut panel.mode {
        state.institution.managed = true;
        state.snapshot.as_mut().unwrap().operations.review = Some(review.clone());
    }
    for lang in ["en", "pt-BR"] {
        let messages = Messages::new(lang).unwrap();
        for height in [18, 24] {
            panel.form = None;
            let screen = sized_screen(&panel, lang, 80, height);
            assert!(screen.contains("sexta.elzevir.zst"), "{screen}");
            panel.form = Some(Form::new(Operation::ApplyRestore(review.clone())));
            let screen = sized_screen(&panel, lang, 80, height);
            let line = screen
                .lines()
                .find(|line| line.contains("Acervo-"))
                .unwrap();
            assert!(
                line.contains("...") && line.contains("sexta.elzevir.zst"),
                "{screen}"
            );
            for key in [
                "restore-reauthorize-cloud",
                "restore-outage",
                "restore-confirm",
            ] {
                assert!(screen.contains(&messages.get(key)), "{screen}");
            }
            panel.form = Some(Form::new(Operation::Cloud(CloudOperation::RecoverObject {
                id: review.id.clone(),
                binding: "one".into(),
                destination: "Library".into(),
                folder: folder.clone(),
            })));
            let screen = sized_screen(&panel, lang, 80, height);
            assert!(screen.contains("São José"), "{screen}");
            assert_eq!(panel.form.as_ref().unwrap().values, [folder.as_str()]);
        }
    }
}

#[test]
fn assisted_restore_review_defaults_to_back_and_requires_a_choice() {
    use elzevir_panel::{BackupScope, Form, ObservationRequest, Operation, RestoreReview};
    use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
    let mut panel = connected();
    panel.section = elzevir_panel::Section::Backup;
    if let Mode::Live(state) = &mut panel.mode {
        state.institution.managed = true;
    }
    let review = RestoreReview {
        personal_offline: false,
        format: elzevir_panel::BackupFormat::Age,
        token: "local-review".into(),
        id: "00112233445566778899aabbccddeeff".into(),
        file: "biblioteca.age".into(),
        created: "2026-11-20T22:30:00Z".into(),
        scope: BackupScope::Database,
        library: Some("Biblioteca Horizonte".into()),
        cloud: true,
        managed: false,
    };
    for format in [
        elzevir_panel::BackupFormat::Age,
        elzevir_panel::BackupFormat::Zstandard,
    ] {
        panel.form = Some(Form::new(Operation::ApplyRestore(RestoreReview {
            scope: BackupScope::Full,
            format,
            file: format.filename(&review.id),
            ..review.clone()
        })));
        for lang in ["en", "pt-BR"] {
            let messages = Messages::new(lang).unwrap();
            let rendered = sized_screen(&panel, lang, 80, 18);
            let guidance = if format == elzevir_panel::BackupFormat::Zstandard {
                "restore-reauthorize-cloud"
            } else {
                "restore-paused-cloud"
            };
            assert!(rendered.contains(&messages.get(guidance)), "{rendered}");
            assert!(
                rendered.contains(&messages.get("restore-outage")),
                "{rendered}"
            );
        }
    }
    let event = |code| Event::Key(KeyEvent::new(code, KeyModifiers::NONE));
    panel.form = Some(Form::new(Operation::ApplyRestore(review.clone())));
    for lang in ["pt-BR", "en"] {
        insta::assert_snapshot!(format!("restore_review_{lang}"), screen(&panel, lang));
    }
    panel.handle(&Event::Paste("y\n".into()), 140, 30);
    panel.handle(&event(KeyCode::Enter), 140, 30);
    assert!(panel.diagnostics.requested.is_none());
    panel.form = Some(Form::new(Operation::ApplyRestore(review.clone())));
    panel.handle(&event(KeyCode::Right), 140, 30);
    for (width, height) in [(79, 24), (80, 17)] {
        panel.handle(&event(KeyCode::Enter), width, height);
        panel.handle(&event(KeyCode::Char('y')), width, height);
        assert!(panel.form.is_some());
        assert!(panel.diagnostics.requested.is_none());
    }
    for height in [18, 24] {
        for (lang, impact, choice) in [
            ("en", "Only the data comes back", "Back"),
            ("pt-BR", "Só os dados voltam", "Voltar"),
        ] {
            let shown = sized_screen(&panel, lang, 80, height);
            for label in ["biblioteca.age", impact, choice] {
                assert!(shown.contains(label), "{shown}");
            }
        }
    }
    panel.handle(&event(KeyCode::Enter), 80, 18);
    assert_eq!(
        panel.diagnostics.requested,
        Some(ObservationRequest::Operate(Operation::ApplyRestore(review)))
    );
}

#[test]
fn pasted_restore_fields_cannot_trigger_navigation_or_submission() {
    use ratatui::crossterm::event::Event;
    let mut panel = connected();
    panel.form = Some(elzevir_panel::Form::new(
        elzevir_panel::Operation::Restore {
            input: String::new(),
            key: String::new(),
        },
    ));
    panel.handle(&Event::Paste("'/media/a b.age'".into()), 140, 30);
    assert_eq!(
        panel.form.as_ref().unwrap().values.first().unwrap(),
        "'/media/a b.age'"
    );
    panel.handle(&Event::Paste("y\nq".into()), 140, 30);
    assert!(
        panel
            .form
            .as_ref()
            .unwrap()
            .values
            .first()
            .unwrap()
            .is_empty()
    );
    assert!(panel.diagnostics.requested.is_none());
    assert!(!panel.quit);
}

#[test]
fn recovery_paste_replaces_previous_folder_and_rejects_multiple_paths() {
    use elzevir_panel::{CloudOperation, Form, Operation};
    use ratatui::crossterm::event::Event;

    let mut panel = connected();
    panel.form = Some(Form::new(Operation::Cloud(CloudOperation::RecoverObject {
        id: "a".repeat(32),
        binding: String::new(),
        destination: String::new(),
        folder: "old folder".into(),
    })));
    let path = std::env::temp_dir().join("Biblioteca São José");
    let path = path.to_str().unwrap();
    panel.handle(&Event::Paste(format!("\"{path}\"")), 80, 24);
    assert_eq!(panel.form.as_ref().unwrap().values, [path]);
    panel.handle(&Event::Paste(format!("{path}\r\n{path}")), 80, 24);
    let form = panel.form.as_ref().unwrap();
    assert!(form.values[0].is_empty());
    assert!(panel.diagnostics.requested.is_none());
}

fn displayed_files(panel: &mut Panel) -> Option<&mut Vec<(String, u64)>> {
    let Mode::Live(state) = &mut panel.mode else {
        return None;
    };
    Some(
        &mut state
            .snapshot
            .as_mut()?
            .operations
            .cloud
            .as_mut()?
            .remote
            .as_mut()?
            .files,
    )
}

#[test]
fn cloud_tabs_show_destination_quota_pending_status_and_bound_actions() {
    use elzevir_panel::{
        CloudConnection, CloudOperation, CloudPlan, CloudTarget, CloudView, Operation,
        RemoteCommand, RemotePage,
    };
    use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
    let mut panel = connected();
    panel.section = elzevir_panel::Section::Backup;
    panel.backups.page = elzevir_panel::BackupPage::Connections;
    let target = CloudTarget {
        plan: "a".repeat(32),
        connection: "b".repeat(32),
        folder: "Acervo/noite".into(),
    };
    if let Mode::Live(state) = &mut panel.mode {
        state.snapshot.as_mut().unwrap().operations.cloud = Some(CloudView {
            plans: vec![CloudPlan {
                id: target.plan.clone(),
                name: "Noite".into(),
                connection: target.connection.clone(),
                folder: target.folder.clone(),
                keep: 7,
                daily: None,
                days: elzevir_panel::Weekdays::default(),
                previous_daily: None,
                retention_pending: false,
            }],
            connections: vec![CloudConnection {
                id: target.connection.clone(),
                name: "Biblioteca".into(),
                provider: "s3".into(),
                ready: true,
                test_failed: false,
                tested_at: None,
            }],
            transfers: vec![(target.clone(), "c".repeat(32), "cloud-unconfirmed".into())],
            remote: Some(RemotePage {
                zstandard: vec![],
                target: target.clone(),
                page: 1,
                pages: 1,
                files: vec![("c".repeat(32), 128), ("d".repeat(32), 256)],
                free: None,
            }),
            ..Default::default()
        });
    }
    let key = |panel: &mut Panel, c| {
        panel.handle(
            &Event::Key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)),
            140,
            30,
        );
    };
    for tab in ["connections", "plans", "files", "history"] {
        insta::assert_snapshot!(format!("cloud_{tab}_pt_BR"), screen(&panel, "pt-BR"));
        key(&mut panel, ']');
    }
    key(&mut panel, '.');
    displayed_files(&mut panel).unwrap().reverse();
    key(&mut panel, 'D');
    assert_eq!(
        panel.form.take().unwrap().operation,
        Operation::Cloud(CloudOperation::Remote(
            target.clone(),
            RemoteCommand::Download("d".repeat(32))
        ))
    );
    key(&mut panel, 'D');
    displayed_files(&mut panel)
        .unwrap()
        .retain(|(id, _)| *id != "d".repeat(32));
    panel.submit_form();
    assert!(panel.diagnostics.requested.is_none());
    assert_eq!(panel.cloud_tab, 2);
    key(&mut panel, 'D');
    assert!(panel.form.is_none());
    assert!(screen(&panel, "pt-BR").contains("saiu da lista"));
    key(&mut panel, '.');
    key(&mut panel, 'D');
    assert!(
        matches!(panel.form.take().unwrap().operation,Operation::Cloud(CloudOperation::Remote(_,RemoteCommand::Download(id))) if id == "c".repeat(32))
    );
    key(&mut panel, '+');
    key(&mut panel, 'M');
    assert!(
        matches!(panel.form.take().unwrap().operation,Operation::Cloud(CloudOperation::SendGroup(targets,_)) if targets==[target])
    );
}

#[test]
fn dashboard_reports_a_published_backup_even_after_an_export_failure() {
    let mut panel = connected();
    if let Mode::Live(state) = &mut panel.mode {
        let ops = &mut state.snapshot.as_mut().unwrap().operations;
        ops.local_backup = elzevir_panel::LocalBackup::Verified;
        ops.latest_export_failed = Some(true);
        ops.jobs = vec![elzevir_panel::Job {
            id: String::new(),
            at: "10:00 UTC".to_owned(),
            action: "op-backup-now",
            state: "op-failed",
            phase: None,
        }];
        ops.cloud = Some(elzevir_panel::CloudView {
            transfers: vec![(
                elzevir_panel::CloudTarget {
                    plan: String::new(),
                    connection: String::new(),
                    folder: String::new(),
                },
                String::new(),
                "op-queued".to_owned(),
            )],
            ..Default::default()
        });
    }
    let rendered = screen(&panel, "en");
    assert!(rendered.contains("Verified at creation"));
    assert!(rendered.contains("Export failed"));
    assert!(rendered.contains("Last request: Failed"));
    assert!(rendered.contains("Cloud transfer: Queued"));
    if let Mode::Live(state) = &mut panel.mode {
        state.age_seconds = 6;
    }
    assert!(!screen(&panel, "en").contains("Verified at creation"));
}

#[test]
fn local_schedule_reports_due_and_last_request_only_from_a_fresh_observation() {
    use elzevir_panel::{BackupPage, DailyRun, Section};
    let mut panel = connected();
    panel.section = Section::Backup;
    panel.backups.page = BackupPage::Schedules;
    for (next, label) in [
        (Some(DailyRun::At("2026-12-18T02:30".parse().unwrap())), ""),
        (Some(DailyRun::Due), "schedule-due"),
        (None, "schedule-next-unknown"),
    ] {
        if let Mode::Live(state) = &mut panel.mode {
            let ops = &mut state.snapshot.as_mut().unwrap().operations;
            ops.daily = Some("02:30 America/Sao_Paulo".into());
            ops.keep = Some(12);
            ops.next_daily = next;
            ops.last_local_request = Some(("2026-12-17 05:30 UTC".into(), "op-failed"));
        }
        for lang in ["en", "pt-BR"] {
            let m = Messages::new(lang).unwrap();
            for (w, h) in [(80, 18), (80, 24), (104, 24), (160, 45)] {
                let view = sized_screen(&panel, lang, w, h);
                for key in [
                    label,
                    "op-failed",
                    &m.time("2026-12-17 05:30 UTC"),
                    &next.map_or_else(String::new, |next| match next {
                        DailyRun::At(at) => m.wall(at),
                        DailyRun::Due => String::new(),
                    }),
                    "America/Sao_Paulo",
                    "schedule-edit",
                ] {
                    assert!(view.contains(&m.get(key)), "{key}: {view}");
                }
            }
        }
    }
    if let Mode::Live(state) = &mut panel.mode {
        state.age_seconds = 6;
    }
    let view = sized_screen(&panel, "en", 80, 24);
    assert!(!view.contains("2026-12-17") && !view.contains("America/Sao_Paulo"));
    assert!(view.contains("Local schedule unavailable"));
}

#[test]
fn local_schedule_cannot_be_replaced_from_an_unknown_or_stale_policy() {
    use elzevir_panel::Section;
    use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
    let mut panel = connected();
    panel.section = Section::Backup;
    let edit = Event::Key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::NONE));
    panel.handle(&edit, 80, 24);
    assert!(panel.form.is_none());
    if let Mode::Live(state) = &mut panel.mode {
        state.snapshot.as_mut().unwrap().operations.keep = Some(12);
        state.age_seconds = 6;
    }
    panel.handle(&edit, 80, 24);
    assert!(panel.form.is_none());
    if let Mode::Live(state) = &mut panel.mode {
        state.age_seconds = 0;
    }
    panel.handle(&edit, 80, 24);
    assert_eq!(panel.form.as_ref().unwrap().values[0], "12");
}

#[test]
fn cloud_workspace_exposes_mouse_actions_in_a_compact_terminal() {
    let mut panel = connected();
    panel.section = elzevir_panel::Section::Backup;
    panel.backups.page = elzevir_panel::BackupPage::Connections;
    if let Mode::Live(state) = &mut panel.mode {
        state.snapshot.as_mut().unwrap().operations.cloud =
            Some(elzevir_panel::CloudView::default());
    }
    let compact = sized_screen(&panel, "pt-BR", 80, 24);
    for label in [
        "Consultar provedores",
        "Nova conexão",
        "Agendamentos",
        "Voltar à Nuvem",
    ] {
        assert!(compact.contains(label), "{compact}");
    }
}

#[test]
fn provider_selection_filters_the_verified_catalogue_without_requesting_a_job() {
    use elzevir_panel::{BackupPage, CloudView, Section};
    use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
    let mut panel = connected();
    panel.section = Section::Backup;
    panel.backups.page = BackupPage::Providers;
    if let Mode::Live(state) = &mut panel.mode {
        state.snapshot.as_mut().unwrap().operations.cloud = Some(CloudView {
            providers: vec![
                ("drive".into(), "Google Drive".into()),
                ("sftp".into(), "SFTP".into()),
            ],
            ..CloudView::default()
        });
    }
    for c in "GOOGLE".chars() {
        panel.handle(
            &Event::Key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)),
            80,
            24,
        );
    }
    let content = sized_screen(&panel, "pt-BR", 80, 24);
    assert!(content.contains("Google Drive"));
    assert!(!content.contains("SFTP"));
    assert!(panel.diagnostics.requested.is_none());
    panel.handle(
        &Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
        80,
        24,
    );
    assert_eq!(panel.backups.page, BackupPage::Connections);
}

#[test]
fn cloud_connections_route_browser_guidance_to_the_active_worker_sign_in() {
    let mut panel = connected();
    panel.section = elzevir_panel::Section::Backup;
    panel.backups.page = elzevir_panel::BackupPage::Connections;
    let public_login = "https://dash.cloudflare.com/argotunnel?callback=fictional";
    let worker_login = "http://127.0.0.1:53682/auth?state=fictional";
    if let Mode::Live(state) = &mut panel.mode {
        let ops = &mut state.snapshot.as_mut().unwrap().operations;
        ops.cloud = Some(elzevir_panel::CloudView::default());
        ops.cloud_authorization_uri = Some(worker_login.into());
    }
    panel.access_help = Some("address-terminal");
    let terminal = sized_screen(&panel, "pt-BR", 160, 45);
    assert!(terminal.contains(worker_login) && terminal.contains("encaminhamento local"));
    assert!(!terminal.contains(public_login));
    panel.access_help = Some("address-desktop");
    let desktop = sized_screen(&panel, "en", 160, 45);
    assert!(desktop.contains(worker_login) && desktop.contains("browser on this computer"));
    panel.section = elzevir_panel::Section::Addresses;
    let addresses = screen(&panel, "en");
    assert!(!addresses.contains(public_login) && !addresses.contains(worker_login));
    if let Mode::Live(state) = &mut panel.mode {
        state
            .snapshot
            .as_mut()
            .unwrap()
            .operations
            .cloud_authorization_uri = None;
    }
    panel.section = elzevir_panel::Section::Backup;
    let ended = sized_screen(&panel, "en", 160, 45);
    assert!(!ended.contains(worker_login) && !ended.contains("browser on this computer"));
}

#[test]
fn restore_source_offers_both_pickers_and_personal_review_cannot_launch_a_swap() {
    use elzevir_panel::{BackupScope, Form, Operation, RestoreReview};
    let mut panel = connected();
    panel.section = elzevir_panel::Section::Backup;
    panel.form = Some(Form::new(Operation::Restore {
        input: String::new(),
        key: String::new(),
    }));
    let view = sized_screen(&panel, "en", 80, 24);
    assert!(view.contains("Browse archive"));
    assert!(
        !view.contains("Browse key"),
        "a key is only for an old file: {view}"
    );
    panel.form = Some(Form::new(Operation::Restore {
        input: "/copies/old.age".into(),
        key: String::new(),
    }));
    let view = sized_screen(&panel, "en", 80, 24);
    assert!(view.contains("Browse archive") && view.contains("Browse key"));
    let review = RestoreReview {
        personal_offline: false,
        format: elzevir_panel::BackupFormat::Zstandard,
        token: "a".repeat(32),
        id: "b".repeat(32),
        file: "chosen.elzevir.zst".into(),
        created: "2026-01-01".into(),
        scope: BackupScope::Full,
        library: Some("Biblioteca Horizonte".into()),
        cloud: true,
        managed: true,
    };
    panel.form = Some(Form::new(Operation::ApplyRestore(review)));
    for language in ["en", "pt-BR"] {
        let view = sized_screen(&panel, language, 80, 18);
        assert!(
            view.contains(
                &Messages::new(language)
                    .unwrap()
                    .get("restore-reauthorize-cloud")
            )
        );
        assert!(view.contains(&Messages::new(language).unwrap().get("restore-personal")));
        assert!(!view.contains("elzevir backup"), "{view}");
    }
    panel.form.as_mut().unwrap().values[0] = "apply".into();
    panel.submit_form();
    assert!(panel.diagnostics.requested.is_none());
}

#[test]
fn stopped_personal_restore_requires_a_fresh_matching_review_and_explicit_choice() {
    use elzevir_panel::{BackupScope, Form, ObservationRequest, Operation, RestoreReview};
    use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
    let mut panel = connected();
    panel.section = elzevir_panel::Section::Backup;
    let review = RestoreReview {
        personal_offline: true,
        format: elzevir_panel::BackupFormat::Zstandard,
        token: "d".repeat(32),
        id: "e".repeat(32),
        file: "saved.elzevir.zst".into(),
        created: "2026-12-14".into(),
        scope: BackupScope::Full,
        library: Some("Biblioteca Horizonte".into()),
        cloud: true,
        managed: false,
    };
    let form = || Form::new(Operation::ApplyRestore(review.clone()));
    let event = |code| Event::Key(KeyEvent::new(code, KeyModifiers::NONE));
    for (age, stopped, same) in [
        (6, true, true),
        (0, false, true),
        (0, true, false),
        (0, true, true),
    ] {
        if let Mode::Live(state) = &mut panel.mode {
            state.age_seconds = age;
            let snap = state.snapshot.as_mut().unwrap();
            snap.status = if stopped {
                ServerStatus::Stopped
            } else {
                ServerStatus::Unavailable
            };
            snap.operations.review = same.then(|| review.clone());
        }
        panel.form = Some(form());
        panel.handle(&event(KeyCode::Right), 80, 24);
        panel.handle(&event(KeyCode::Enter), 80, 24);
        if age == 0 && stopped && same {
            assert_eq!(
                panel.diagnostics.requested.take(),
                Some(ObservationRequest::Operate(Operation::ApplyRestore(
                    review.clone()
                )))
            );
            panel.diagnostics.pending = false;
        } else {
            assert!(panel.diagnostics.requested.is_none());
        }
    }
    panel.form = Some(form());
    for (language, height) in [("pt-BR", 24), ("pt-BR", 18), ("en", 24), ("en", 18)] {
        let m = Messages::new(language).unwrap();
        let screen = sized_screen(&panel, language, 80, height);
        for key in [
            "restore-offline",
            "restore-confirm-help",
            "restore-back",
            "restore-apply",
            "restore-confirm",
            "restore-reauthorize-cloud",
        ] {
            assert!(screen.contains(&m.get(key)), "{screen}");
        }
    }
    panel.handle(&Event::Paste("apply".into()), 80, 24);
    panel.handle(&event(KeyCode::Enter), 80, 24);
    assert!(panel.diagnostics.requested.is_none());
    panel.form = Some(form());
    panel.handle(&event(KeyCode::Right), 80, 24);
    panel.handle(&event(KeyCode::Esc), 80, 24);
    assert!(panel.diagnostics.requested.is_none());
}

#[test]
fn restore_page_says_where_the_previous_copy_is_and_how_many_are_past_retention() {
    let mut panel = connected();
    panel.section = elzevir_panel::Section::Backup;
    panel.backups.page = elzevir_panel::BackupPage::Restore;
    let folder = "/srv/.elzevir-restore-0123456789abcdef-aa";
    if let Mode::Live(state) = &mut panel.mode {
        let operations = &mut state.snapshot.as_mut().unwrap().operations;
        operations.previous_copy = Some((folder.into(), "2027-01-19".into()));
        operations.expired_previous_copies = 2;
    }
    for (language, kept, past, delete) in [
        (
            "en",
            "Previous copy, kept until 2027-01-19: ",
            "Copies kept beyond their time: 2.",
            "Delete old copies",
        ),
        (
            "pt-BR",
            "Cópia anterior, guardada até 2027-01-19: ",
            "Cópias guardadas além do prazo: 2.",
            "Apagar cópias antigas",
        ),
    ] {
        let view = sized_screen(&panel, language, 140, 30);
        assert!(view.contains(kept) && view.contains(folder), "{view}");
        assert!(view.contains("2027-01-19"), "{view}");
        assert!(view.contains(past), "{view}");
        assert!(view.contains(delete), "{view}");
        assert!(!view.contains("remove-previous-copy"), "{view}");
    }
    // In a small window the folder is shortened and the day stays.
    let small = sized_screen(&panel, "en", 80, 24);
    assert!(
        small.contains("kept until 2027-01-19: ") && small.contains("..."),
        "{small}"
    );
    // Without copies, neither line is drawn.
    if let Mode::Live(state) = &mut panel.mode {
        let operations = &mut state.snapshot.as_mut().unwrap().operations;
        operations.previous_copy = None;
        operations.expired_previous_copies = 0;
    }
    let view = sized_screen(&panel, "en", 140, 30);
    assert!(!view.contains("Previous copy") && !view.contains("beyond their time"));
}

#[test]
fn restore_from_a_download_is_only_offered_for_the_observed_destination() {
    for suffix in ["age", "elzevir.zst"] {
        check_downloaded_restore(suffix);
    }
}

fn check_downloaded_restore(suffix: &str) {
    use elzevir_panel::{BackupPage, CloudPlan, CloudTarget, CloudView, Operation, Section};
    use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
    let mut panel = connected();
    panel.section = Section::Backup;
    panel.backups.page = BackupPage::Connections;
    let target = CloudTarget {
        plan: "a".repeat(32),
        connection: "b".repeat(32),
        folder: "export".into(),
    };
    let name = format!("/archive/elzevir-{}.{suffix}", "c".repeat(32));
    let plan = CloudPlan {
        id: target.plan.clone(),
        name: "Archive".into(),
        connection: target.connection.clone(),
        folder: target.folder.clone(),
        keep: 5,
        daily: None,
        days: elzevir_panel::Weekdays::default(),
        previous_daily: None,
        retention_pending: false,
    };
    if let Mode::Live(state) = &mut panel.mode {
        state.snapshot.as_mut().unwrap().operations.cloud = Some(CloudView {
            plans: vec![plan],
            download: Some((target, name.clone().into())),
            ..CloudView::default()
        });
    }
    let key = |p: &mut Panel, c| {
        p.handle(
            &Event::Key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)),
            140,
            30,
        );
    };
    key(&mut panel, ']');
    key(&mut panel, ']');
    assert!(screen(&panel, "en").contains("Check downloaded backup"));
    key(&mut panel, 'O');
    let form = sized_screen(&panel, "en", 80, 24);
    assert_eq!(form.contains("Browse key"), suffix == "age", "{form}");
    assert_eq!(
        form.contains("checks the file first"),
        suffix == "elzevir.zst",
        "{form}"
    );
    assert_eq!(
        panel.form.take().unwrap().operation,
        Operation::Restore {
            input: name,
            key: String::new()
        }
    );
    if let Mode::Live(state) = &mut panel.mode {
        state
            .snapshot
            .as_mut()
            .unwrap()
            .operations
            .cloud
            .as_mut()
            .unwrap()
            .plans
            .first_mut()
            .unwrap()
            .folder = "another".into();
    }
    assert!(!screen(&panel, "en").contains("Check downloaded backup"));
    key(&mut panel, 'O');
    assert!(panel.form.is_none() && panel.diagnostics.requested.is_none());
}

#[test]
fn compact_addresses_only_offers_local_checks() {
    use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
    let mut panel = connected();
    panel.section = elzevir_panel::Section::Addresses;
    let render = sized_screen(&panel, "pt-BR", 80, 24);
    assert!(render.contains("127.0.0.1:8080"));
    assert!(render.contains("Testar acessos locais"));
    for key in ['t', 'T', 'Q', 'g', 'l', 's', 'm', 'w'] {
        panel.handle(
            &Event::Key(KeyEvent::new(KeyCode::Char(key), KeyModifiers::NONE)),
            80,
            24,
        );
        assert!(panel.form.is_none() && panel.diagnostics.requested.is_none());
    }
}

fn interrupted_upload() -> Panel {
    let mut panel = connected();
    panel.section = elzevir_panel::Section::Backup;
    let id = "a".repeat(32);
    if let Mode::Live(state) = &mut panel.mode {
        let ops = &mut state.snapshot.as_mut().unwrap().operations;
        ops.keep = Some(7);
        ops.backup_folder = Some("a long library folder name with spaces/backups".into());
        ops.manual_job = Some(id.clone());
        ops.object_destination = Some(("Library".into(), "first".into()));
        ops.artifacts.push(elzevir_panel::BackupArtifact {
            format: elzevir_panel::BackupFormat::Zstandard,
            id: id.clone(),
            bytes: Some(9 << 20),
            ..Default::default()
        });
        ops.jobs.push(elzevir_panel::Job {
            id: "job".into(),
            phase: None,
            action: "dav-upload",
            state: "op-interrupted",
            at: "2026-01-01 08:00 UTC".into(),
        });
        ops.recovery_copies.push((id.clone(), "previous".into()));
        ops.webdav_attempts.push(elzevir_panel::WebdavAttempt {
            job: "job".into(),
            archive: id,
            state: "dav-interrupted",
            damaged: None,
        });
    }
    panel
}

#[test]
fn webdav_retry_is_visible_after_interruption_even_with_an_older_receipt() {
    let mut panel = interrupted_upload();
    panel.section = elzevir_panel::Section::Dashboard;
    let dashboard = sized_screen(&panel, "en", 160, 45);
    assert!(
        dashboard.contains("Remote copy") && dashboard.contains("Interrupted"),
        "{dashboard}"
    );
    panel.section = elzevir_panel::Section::Backup;
    for (width, height) in [(80, 24), (160, 45)] {
        for lang in ["en", "pt-BR"] {
            let m = Messages::new(lang).unwrap();
            for (page, key) in [
                (elzevir_panel::BackupPage::Overview, "dav-selected"),
                (elzevir_panel::BackupPage::History, "dav-open"),
                (elzevir_panel::BackupPage::Result, "dav-resend"),
            ] {
                panel.backups.page = page;
                let rendered = sized_screen(&panel, lang, width, height);
                assert!(rendered.contains(&m.get(key)), "{rendered}");
                assert!(rendered.contains(&m.get("dav-interrupted")), "{rendered}");
                if page == elzevir_panel::BackupPage::Result {
                    assert!(rendered.contains(".elzevir.zst"), "{rendered}");
                    assert!(rendered.contains(&m.get("bc-keyless")), "{rendered}");
                }
            }
        }
    }
}

#[test]
fn a_slow_line_and_a_damaged_part_say_what_to_do() {
    let mut panel = interrupted_upload();
    panel.backups.page = elzevir_panel::BackupPage::Result;
    let part = format!("{}.v1.12", "0123456789abcdef".repeat(4));
    for (state, damaged, help) in [
        ("dav-slow", None, "dav-help-slow"),
        ("dav-corrupt", Some(part), "dav-help-delete"),
    ] {
        if let Mode::Live(live) = &mut panel.mode {
            let ops = &mut live.snapshot.as_mut().unwrap().operations;
            ops.webdav_attempts[0].state = state;
            ops.webdav_attempts[0].damaged = damaged;
        }
        for lang in ["en", "pt-BR"] {
            let m = Messages::new(lang).unwrap();
            let shown = sized_screen(&panel, lang, 80, 24);
            let help = m.values(help, &[("file", "01234567….v1.12".into())]);
            for text in [m.get(state), help, m.get("dav-resend")] {
                assert!(shown.contains(&text), "{text}\n{shown}");
            }
        }
    }
}

#[test]
fn compact_webdav_review_identifies_the_file_and_warns_about_plaintext() {
    use elzevir_panel::{BackupFormat, BackupPage, CloudOperation, Form, Operation};
    let mut panel = interrupted_upload();
    panel.backups.page = BackupPage::Result;
    let id = "a".repeat(32);
    for format in [BackupFormat::Zstandard, BackupFormat::Age] {
        panel.form = Some(Form::new(Operation::Cloud(CloudOperation::StoreObject {
            id: id.clone(),
            format,
            destination: "Library".into(),
            binding: "first".into(),
        })));
        if let Mode::Live(state) = &mut panel.mode {
            state.snapshot.as_mut().unwrap().operations.artifacts[0].format = format;
        }
        for (lang, warning) in [("en", "Unencrypted"), ("pt-BR", "Sem criptografia")] {
            let m = Messages::new(lang).unwrap();
            let screen = sized_screen(&panel, lang, 80, 24);
            assert!(screen.contains(&format.filename(&id)), "{screen}");
            assert!(screen.contains("Library"), "{screen}");
            assert_eq!(
                screen.contains(warning),
                format == BackupFormat::Zstandard,
                "{screen}"
            );
            for key in [
                "storage-review",
                "storage-parts",
                "desk-confirm",
                "desk-cancel",
            ] {
                assert!(screen.contains(&m.get(key)), "{screen}");
            }
        }
    }
}

#[test]
fn stale_webdav_retry_cannot_send_to_a_different_folder_or_a_busy_worker() {
    for change in [
        "folder", "format", "busy", "missing", "failed", "offline", "large",
    ] {
        let mut panel = interrupted_upload();
        panel.backups.page = elzevir_panel::BackupPage::Result;
        panel.form = Some(elzevir_panel::Form::new(elzevir_panel::Operation::Cloud(
            elzevir_panel::CloudOperation::StoreObject {
                id: "a".repeat(32),
                format: elzevir_panel::BackupFormat::Zstandard,
                destination: "Library".into(),
                binding: "first".into(),
            },
        )));
        if let Mode::Live(state) = &mut panel.mode {
            let snapshot = state.snapshot.as_mut().unwrap();
            let ops = &mut snapshot.operations;
            match change {
                "folder" => ops.object_destination = Some(("Library".into(), "second".into())),
                "format" => ops.artifacts[0].format = elzevir_panel::BackupFormat::Age,
                "busy" => ops.jobs[0].state = "op-running",
                "failed" => ops.artifacts[0].recheck = Some("op-failed"),
                "offline" => snapshot.status = ServerStatus::Stopped,
                "large" => ops.artifacts[0].bytes = Some(elzevir_panel::WEBDAV_LIMIT + 1),
                _ => ops.artifacts.clear(),
            }
        }
        panel.submit_form();
        assert!(
            panel.form.is_none() && panel.diagnostics.requested.is_none(),
            "{change}"
        );
        let rendered = sized_screen(&panel, "en", 80, 24);
        assert!(rendered.contains("Review the backup again"), "{rendered}");
    }
}

#[test]
fn a_reopened_panel_keeps_download_history_separate_from_uploads() {
    let mut panel = interrupted_upload();
    let mut show = |state_key, hint: &str| {
        if let Mode::Live(state) = &mut panel.mode {
            let ops = &mut state.snapshot.as_mut().unwrap().operations;
            ops.artifacts.clear();
            let job = "b".repeat(32);
            ops.jobs.truncate(1);
            ops.jobs.push(elzevir_panel::Job {
                id: job.clone(),
                phase: None,
                action: "dav-download",
                state: state_key,
                at: "2026-01-01 08:05 UTC".into(),
            });
            ops.webdav_recoveries = vec![elzevir_panel::WebdavAttempt {
                job,
                archive: "a".repeat(32),
                state: state_key,
                damaged: None,
            }];
        }
        for lang in ["en", "pt-BR"] {
            let m = Messages::new(lang).unwrap();
            panel.backups.page = elzevir_panel::BackupPage::History;
            let history = sized_screen(&panel, lang, 80, 24);
            assert!(
                history
                    .lines()
                    .any(|line| line.contains(&m.get("dav-download"))
                        && line.contains(&m.get(state_key))
                        && line.contains("aaaaaa")),
                "{history}"
            );
            panel.backups.page = elzevir_panel::BackupPage::Restore;
            let restore = sized_screen(&panel, lang, 80, 24);
            assert!(restore.contains(&m.get(hint)), "{restore}");
            assert!(
                !restore.contains(&m.get("storage-open-recovered")),
                "{restore}"
            );
            assert_eq!(
                restore.contains(&m.get("storage-download-again")),
                state_key == "op-interrupted",
                "{restore}"
            );
        }
    };
    show("op-interrupted", "storage-download-interrupted");
    show("op-completed", "storage-download-completed");
}

#[test]
fn recovery_explains_space_before_confirming_in_a_compact_terminal() {
    use elzevir_panel::{CloudOperation, Form, Operation};
    let mut panel = interrupted_upload();
    panel.backups.page = elzevir_panel::BackupPage::Restore;
    let id = "a".repeat(32);
    let destination = format!(
        "Library · https://example.invalid/{}/backups",
        "a".repeat(65)
    );
    panel.form = Some(Form::new(Operation::Cloud(CloudOperation::RecoverObject {
        id: id.clone(),
        destination,
        binding: "first".into(),
        folder: String::new(),
    })));
    for lang in ["en", "pt-BR"] {
        let messages = Messages::new(lang).unwrap();
        let space = if cfg!(windows) {
            "storage-space-windows"
        } else {
            "storage-space"
        };
        for height in [18, 24] {
            let screen = sized_screen(&panel, lang, 80, height);
            for key in [
                space,
                "storage-recovery-help",
                "storage-browse",
                "desk-confirm",
                "desk-cancel",
            ] {
                assert!(screen.contains(&messages.get(key)), "{key}: {screen}");
            }
            assert!(
                screen.contains("/backups") && screen.contains(&id),
                "{screen}"
            );
        }
    }
}

#[test]
fn recovery_rechecks_the_selected_copy_before_submitting() {
    use elzevir_panel::{CloudOperation, Form, Operation};
    for change in ["folder", "busy", "missing", "offline", "stale", "unchanged"] {
        let mut panel = interrupted_upload();
        panel.backups.page = elzevir_panel::BackupPage::Restore;
        let folder = std::env::temp_dir().join("Biblioteca São José");
        panel.form = Some(Form::new(Operation::Cloud(CloudOperation::RecoverObject {
            id: "a".repeat(32),
            destination: "Library".into(),
            binding: "first".into(),
            folder: folder.to_str().unwrap().into(),
        })));
        if let Mode::Live(state) = &mut panel.mode {
            let snapshot = state.snapshot.as_mut().unwrap();
            let ops = &mut snapshot.operations;
            match change {
                "folder" => ops.object_destination = Some(("Library".into(), "second".into())),
                "busy" => ops.jobs[0].state = "op-running",
                "missing" => ops.recovery_copies.clear(),
                "offline" => snapshot.status = ServerStatus::Stopped,
                "stale" => state.age_seconds = 6,
                _ => {}
            }
        }
        panel.submit_form();
        assert_eq!(
            panel.diagnostics.requested.is_some(),
            change == "unchanged",
            "{change}"
        );
        if change != "unchanged" {
            let rendered = sized_screen(&panel, "en", 80, 24);
            assert!(rendered.contains("Review the backup again"), "{rendered}");
        }
    }
}

#[test]
fn recovery_only_offers_validation_for_the_displayed_receipt() {
    let mut panel = interrupted_upload();
    panel.backups.page = elzevir_panel::BackupPage::Restore;
    for newer in [false, true] {
        if let Mode::Live(state) = &mut panel.mode {
            let ops = &mut state.snapshot.as_mut().unwrap().operations;
            let filename = elzevir_panel::BackupFormat::Zstandard.filename(&"a".repeat(32));
            ops.recovery_result = Some(elzevir_panel::WebdavRecovery {
                archive: "a".repeat(32),
                path: filename,
                state: "op-completed",
                retry: None,
            });
            if newer {
                ops.recovery_copies
                    .insert(0, ("b".repeat(32), "newer".into()));
            }
        }
        for lang in ["en", "pt-BR"] {
            let rendered = sized_screen(&panel, lang, 80, 24);
            let check = Messages::new(lang).unwrap().get("storage-open-recovered");
            assert_eq!(rendered.contains(&check), !newer, "{rendered}");
            assert_eq!(rendered.contains(".elzevir.zst"), !newer, "{rendered}");
        }
    }
}

#[test]
fn compact_validation_keeps_the_archive_identity_and_extension_visible() {
    let mut panel = connected();
    let id = "a".repeat(32);
    let file = elzevir_panel::BackupFormat::Zstandard.filename(&id);
    for folder in [
        r"C:\Users\São José\Downloads\",
        "/home/library/Recovered backups/",
    ] {
        panel.form = Some(elzevir_panel::Form::new(
            elzevir_panel::Operation::Restore {
                input: format!("{folder}{file}"),
                key: String::new(),
            },
        ));
        let rendered = sized_screen(&panel, "pt-BR", 80, 24);
        assert!(
            rendered.contains(&format!("{id}.elzevir.zst")),
            "{rendered}"
        );
    }
}

#[test]
fn compact_restore_shows_the_full_receipt_id_and_time() {
    let mut panel = connected();
    panel.section = elzevir_panel::Section::Backup;
    panel.backups.page = elzevir_panel::BackupPage::Restore;
    let id = "0123456789abcdef0123456789abcdef";
    let at = "2026-12-04 03:45 UTC";
    if let Mode::Live(state) = &mut panel.mode {
        state.snapshot.as_mut().unwrap().operations.recovery_copies = vec![(id.into(), at.into())];
    }
    for lang in ["pt-BR", "en"] {
        let rendered = sized_screen(&panel, lang, 80, 24);
        // The same date and zone as the other times of the panel.
        let at = Messages::new(lang).unwrap().time(at);
        assert!(at.ends_with("03:45"), "{at}");
        assert!(
            rendered
                .lines()
                .any(|line| line.contains(&at) && line.contains(id)),
            "{rendered}"
        );
    }
}

#[test]
fn download_history_distinguishes_local_failures_for_the_same_archive() {
    let mut panel = interrupted_upload();
    panel.backups.page = elzevir_panel::BackupPage::History;
    let cases = [
        ("storage-folder-full", "No space", "Sem espaço"),
        (
            "storage-folder-unavailable",
            "Folder error",
            "Erro na pasta",
        ),
        (
            "storage-folder-unwritable",
            "Write failed",
            "Erro ao gravar",
        ),
        ("storage-failed-occupied", "File exists", "Arquivo existe"),
        ("", "Failed", "Falhou"),
    ];
    if let Mode::Live(live) = &mut panel.mode {
        let ops = &mut live.snapshot.as_mut().unwrap().operations;
        ops.jobs.clear();
        for (i, (state, _, _)) in cases.iter().enumerate() {
            let job = format!("{i:032x}");
            ops.jobs.push(elzevir_panel::Job {
                id: job.clone(),
                phase: None,
                action: "dav-download",
                state: "op-failed",
                at: format!("2026-01-01 08:0{i} UTC"),
            });
            if !state.is_empty() {
                ops.webdav_recoveries.push(elzevir_panel::WebdavAttempt {
                    job,
                    archive: "a".repeat(32),
                    state,
                    damaged: None,
                });
            }
        }
    }
    for lang in ["en", "pt-BR"] {
        let history = sized_screen(&panel, lang, 80, 24);
        for (i, (state, en, pt)) in cases.iter().enumerate() {
            let row = history
                .lines()
                .find(|row| row.contains(&format!("08:0{i}")))
                .unwrap_or_else(|| panic!("{history}"));
            assert!(
                row.contains(if lang == "en" { en } else { pt }),
                "{history}"
            );
            assert_eq!(row.contains("aaaaaa"), !state.is_empty(), "{history}");
        }
    }
}

#[test]
fn uncertain_or_interrupted_download_guides_the_operator_even_after_reopening() {
    for (state, en, pt) in [
        (
            "op-interrupted",
            ".partial files are not backups",
            ".partial não são backups",
        ),
        (
            "storage-publication-uncertain",
            "Check the folder",
            "Confira a pasta",
        ),
    ] {
        let mut panel = interrupted_upload();
        panel.backups.page = elzevir_panel::BackupPage::Restore;
        for reopened in [false, true] {
            if let Mode::Live(live) = &mut panel.mode {
                let ops = &mut live.snapshot.as_mut().unwrap().operations;
                let archive = "a".repeat(32);
                let job = "b".repeat(32);
                ops.jobs = vec![elzevir_panel::Job {
                    id: job.clone(),
                    action: "dav-download",
                    phase: None,
                    at: "2026-01-01 08:05 UTC".into(),
                    state: if state == "op-interrupted" {
                        state
                    } else {
                        "op-failed"
                    },
                }];
                ops.webdav_recoveries = vec![elzevir_panel::WebdavAttempt {
                    job,
                    archive: archive.clone(),
                    state,
                    damaged: None,
                }];
                ops.recovery_result = (!reopened).then(|| elzevir_panel::WebdavRecovery {
                    archive: archive.clone(),
                    path: format!("C:/Biblioteca São João/elzevir-{archive}.elzevir.zst"),
                    state,
                    retry: Some(elzevir_panel::CloudOperation::RecoverObject {
                        id: archive,
                        destination: "Library".into(),
                        binding: "first".into(),
                        folder: "C:/Biblioteca São João".into(),
                    }),
                });
            }
            for (lang, hint) in [("en", en), ("pt-BR", pt)] {
                let m = Messages::new(lang).unwrap();
                for (width, height) in [(80, 24), (120, 30), (160, 45)] {
                    panel.backups.page = elzevir_panel::BackupPage::History;
                    let history = sized_screen(&panel, lang, width, height);
                    let summary = if state == "op-interrupted" {
                        state
                    } else {
                        "dav-unconfirmed"
                    };
                    assert!(
                        history
                            .lines()
                            .any(|row| row.contains(&m.get(summary)) && row.contains("aaaaaa")),
                        "{history}"
                    );
                    panel.backups.page = elzevir_panel::BackupPage::Restore;
                    let screen = sized_screen(&panel, lang, width, height);
                    assert!(screen.contains(hint), "{screen}");
                    assert!(!screen.contains(&m.get("storage-open-recovered")));
                    let retry = if reopened {
                        "storage-download-again"
                    } else {
                        "storage-review-retry"
                    };
                    assert!(screen.contains(&m.get(retry)), "{screen}");
                }
            }
        }
    }
}

#[test]
fn failed_recovery_offers_guidance_in_a_compact_terminal() {
    let mut panel = connected();
    panel.section = elzevir_panel::Section::Backup;
    panel.backups.page = elzevir_panel::BackupPage::Restore;
    if let Mode::Live(state) = &mut panel.mode {
        let ops = &mut state.snapshot.as_mut().unwrap().operations;
        ops.keep = Some(7);
        ops.object_destination = Some(("WebDAV".into(), "binding".into()));
        ops.result = Some("op-submitted");
        ops.recovery_copies
            .push(("a".repeat(32), "previous".into()));
        let retry = Some(elzevir_panel::CloudOperation::RecoverObject {
            id: "a".repeat(32),
            binding: "binding".into(),
            destination: "WebDAV".into(),
            folder: "/backup".into(),
        });
        ops.recovery_result = Some(elzevir_panel::WebdavRecovery {
            archive: "a".repeat(32),
            path: "archive.age".into(),
            state: "op-failed",
            retry,
        });
    }
    for (language, hint) in [
        (
            "en",
            "Check the connection and try another writable folder.",
        ),
        (
            "pt-BR",
            "Confira a conexão e tente outra pasta onde possa salvar arquivos.",
        ),
    ] {
        let screen = sized_screen(&panel, language, 80, 24);
        assert!(screen.contains(hint));
        let retry = if language == "en" {
            "Review and retry"
        } else {
            "Revisar e tentar novamente"
        };
        assert!(screen.contains(retry), "{screen}");
        assert!(!screen.contains(&Messages::new(language).unwrap().get("op-submitted")));
        assert!(!screen.contains("Check recovered archive"));
    }
    if let Mode::Live(state) = &mut panel.mode {
        let ops = &mut state.snapshot.as_mut().unwrap().operations;
        ops.recovery_result.as_mut().unwrap().state = "storage-folder-full";
    }
    for reopened in [false, true] {
        if reopened && let Mode::Live(state) = &mut panel.mode {
            let ops = &mut state.snapshot.as_mut().unwrap().operations;
            let result = ops.recovery_result.take().unwrap();
            ops.webdav_recoveries.push(elzevir_panel::WebdavAttempt {
                archive: result.archive,
                job: "job".into(),
                state: result.state,
                damaged: None,
            });
        }
        for (language, hint) in [
            (
                "en",
                "Not enough space. Free space or choose another folder.",
            ),
            ("pt-BR", "Sem espaço. Libere espaço ou escolha outra pasta."),
        ] {
            let screen = sized_screen(&panel, language, 80, 24);
            assert!(screen.contains(hint), "{screen}");
            let messages = Messages::new(language).unwrap();
            let action = if reopened {
                "storage-download-again"
            } else {
                "storage-review-retry"
            };
            assert!(screen.contains(&messages.get(action)), "{screen}");
            assert!(!screen.contains(&messages.get("storage-open-recovered")));
        }
    }
}

#[test]
fn recovered_archive_accepts_the_key_as_the_first_paste() {
    use elzevir_panel::{Form, Operation};
    use ratatui::crossterm::event::Event;
    let mut panel = connected();
    panel.form = Some(Form::new(Operation::Restore {
        input: "recovered.age".into(),
        key: String::new(),
    }));
    panel.handle(&Event::Paste("exported.key".into()), 80, 24);
    assert_eq!(
        panel.form.as_ref().unwrap().values,
        ["recovered.age", "exported.key"]
    );
    assert!(panel.diagnostics.requested.is_none());
}

#[test]
fn compact_restore_explains_validation_errors_in_both_languages() {
    let mut panel = connected();
    panel.section = elzevir_panel::Section::Backup;
    panel.backups.page = elzevir_panel::BackupPage::Restore;
    for reason in [
        "restore-invalid",
        "restore-input-unavailable",
        "restore-temp-unavailable",
        "restore-temp-full",
        "restore-newer",
        "restore-checksum",
        "restore-administrator",
        "restore-invalid-key",
        "restore-refused-key",
        "restore-private-key",
        "restore-password-needed",
        "restore-password-wrong",
    ] {
        if let Mode::Live(state) = &mut panel.mode {
            state.snapshot.as_mut().unwrap().operations.result = Some(reason);
        }
        for lang in ["en", "pt-BR"] {
            let messages = Messages::new(lang).unwrap();
            let message = messages.get(reason);
            if reason == "restore-newer" {
                assert!(message.contains(&messages.get("tab-updates")));
            }
            if !reason.ends_with("-key") {
                let (result, key) = if lang == "en" {
                    ("Nothing was restored", "key")
                } else {
                    ("Nada foi restaurado", "chave")
                };
                assert!(
                    message.contains(result) && !message.contains(key),
                    "{message}"
                );
            }
            for height in [18, 24] {
                let screen = sized_screen(&panel, lang, 80, height);
                let (source, _) = screen.split_once(&messages.get("restore-select")).unwrap();
                assert!(source.contains(&message), "{message}\n{screen}");
            }
        }
    }
}

/// The empty destination as the launcher describes it.
fn first_use_panel() -> Panel {
    let mut panel = Panel::live(Institution::default());
    panel.inspection = Some(elzevir_panel::Inspection {
        issue: elzevir_panel::InstallationIssue::New,
        location: "/library".into(),
        running: false,
        managed: false,
        administrator: None,
    });
    panel
}

#[test]
fn first_use_chooses_the_backup_without_creating_a_library_first() {
    use elzevir_panel::{BackupPage, Operation, Section};
    use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
    for (lang, link, choose, accounts) in [
        (
            "en",
            "I have a backup",
            "1. Choose",
            "settings come from the backup",
        ),
        (
            "pt-BR",
            "Já tenho backup",
            "1. Escolha",
            "ajustes vêm da cópia",
        ),
    ] {
        for (w, h) in [(80, 18), (80, 24), (160, 45)] {
            let mut panel = first_use_panel();
            let key = |code| Event::Key(KeyEvent::new(code, KeyModifiers::NONE));
            let welcome = sized_screen(&panel, lang, w, h);
            assert!(welcome.contains(link), "{welcome}");
            panel.handle(&key(KeyCode::Char('4')), w, h);
            let guide = sized_screen(&panel, lang, w, h);
            assert!(
                guide.contains(choose) && guide.contains(accounts),
                "{guide}"
            );
            assert!(h < 24 || guide.contains("/library"), "{guide}");
            // Without a checked file there is nothing to review, and no setup starts by itself.
            panel.handle(&key(KeyCode::Char('r')), w, h);
            panel.handle(&key(KeyCode::Char('c')), w, h);
            assert!(!panel.quit && panel.form.is_none() && panel.inspection_action.is_none());
            panel.handle(&key(KeyCode::Char('o')), w, h);
            assert!(matches!(
                panel.form.as_ref().map(|f| &f.operation),
                Some(Operation::Restore { .. })
            ));
            assert!(panel.diagnostics.requested.is_none());
            panel.handle(&key(KeyCode::Esc), w, h);
            assert!(panel.form.is_none());
            panel.handle(&key(KeyCode::Esc), w, h);
            assert_eq!(panel.section, Section::Dashboard);
            assert_eq!(panel.backups.page, BackupPage::Overview);
            assert!(!panel.quit && panel.inspection_action.is_none());
        }
    }
}

#[test]
fn first_use_confirms_the_checked_backup_and_does_not_leave_while_it_restores() {
    use elzevir_panel::{
        BackupFormat, BackupScope, ObservationRequest, Operation, RestoreReview, Section,
    };
    use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
    let review = |scope| RestoreReview {
        format: BackupFormat::Zstandard,
        personal_offline: true,
        token: "token".into(),
        id: "0190".into(),
        created: "2026-12-20T12:00:00Z".into(),
        scope,
        library: Some("Biblioteca Horizonte".into()),
        cloud: true,
        managed: false,
        file: "library.elzevir.zst".into(),
    };
    let key = |code| Event::Key(KeyEvent::new(code, KeyModifiers::NONE));
    for (lang, scope, says) in [
        ("en", BackupScope::Full, "data, accounts and settings"),
        ("pt-BR", BackupScope::Full, "as contas e os ajustes"),
        ("en", BackupScope::Database, "the data and accounts"),
        ("pt-BR", BackupScope::Database, "os dados e as contas"),
    ] {
        let mut panel = first_use_panel();
        panel.section = Section::Backup;
        if let Mode::Live(state) = &mut panel.mode {
            state.snapshot = Some(Snapshot {
                status: ServerStatus::Stopped,
                operations: elzevir_panel::Operations {
                    review: Some(review(scope)),
                    ..Default::default()
                },
                ..Default::default()
            });
        }
        let guide = sized_screen(&panel, lang, 80, 24);
        assert!(guide.contains("library.elzevir.zst"), "{guide}");
        panel.handle(&key(KeyCode::Char('r')), 80, 24);
        let confirm = sized_screen(&panel, lang, 80, 24);
        assert!(
            confirm.contains(says) && confirm.contains("/library"),
            "{confirm}"
        );
        // The answer starts on Back, so Enter alone restores nothing.
        panel.handle(&key(KeyCode::Enter), 80, 24);
        assert!(panel.form.is_none() && panel.diagnostics.requested.is_none());
        panel.handle(&key(KeyCode::Char('r')), 80, 24);
        panel.handle(&key(KeyCode::Right), 80, 24);
        panel.handle(&key(KeyCode::Enter), 80, 24);
        assert_eq!(
            panel.diagnostics.requested,
            Some(ObservationRequest::Operate(Operation::ApplyRestore(
                review(scope)
            )))
        );
        for code in ['q', 'o', '1', 'c'].map(KeyCode::Char) {
            panel.handle(&key(code), 80, 24);
        }
        panel.handle(&key(KeyCode::Esc), 80, 24);
        assert!(!panel.quit && panel.form.is_none() && panel.inspection_action.is_none());
        assert_eq!(panel.section, Section::Backup);
        panel.handle(
            &Event::Key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL)),
            80,
            24,
        );
        assert!(panel.quit);
    }
}

#[test]
fn first_use_restore_is_unavailable_for_managed_running_or_incomplete_installations() {
    use elzevir_panel::{Inspection, InstallationIssue};
    use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
    for (issue, managed, running) in [
        (InstallationIssue::New, true, false),
        (InstallationIssue::New, false, true),
        (InstallationIssue::Legacy, false, false),
        (InstallationIssue::MissingAdministrator, false, false),
        (InstallationIssue::MissingDatabase, true, false),
        (InstallationIssue::DamagedDatabase, false, true),
        (InstallationIssue::InvalidConfig, false, false),
        (InstallationIssue::Unavailable, false, false),
    ] {
        let mut panel = Panel::live(Institution::default());
        panel.inspection = Some(Inspection {
            issue,
            managed,
            running,
            location: "/library".into(),
            administrator: None,
        });
        assert!(!sized_screen(&panel, "en", 80, 24).contains("I have a backup"));
        for key in ['4', 'c', 'o', 'r'] {
            panel.handle(
                &Event::Key(KeyEvent::new(KeyCode::Char(key), KeyModifiers::NONE)),
                80,
                24,
            );
        }
        assert!(!sized_screen(&panel, "en", 80, 24).contains("1. Choose"));
        assert!(!panel.quit && panel.inspection_action.is_none());
        assert!(panel.form.is_none() && panel.diagnostics.requested.is_none());
    }
}

#[test]
fn a_library_that_lost_its_database_is_told_so_and_offered_a_backup() {
    use elzevir_panel::{Inspection, InstallationIssue, Section};
    for (issue, lang, what, next, kept) in [
        (
            InstallationIssue::MissingDatabase,
            "en",
            "is missing or empty",
            "restore a backup in Backup",
            "stay kept beside the folder",
        ),
        (
            InstallationIssue::DamagedDatabase,
            "pt-BR",
            "não pôde ser lido",
            "Restaure uma cópia em Backup",
            "ficam guardados ao lado da pasta",
        ),
    ] {
        let mut panel = Panel::live(Institution::default());
        panel.inspection = Some(Inspection {
            issue,
            managed: false,
            running: false,
            location: "/library".into(),
            administrator: None,
        });
        // The words may be broken by the width of a card.
        let shown = |panel: &Panel| {
            sized_screen(panel, lang, 160, 40)
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        };
        let home = shown(&panel);
        assert!(home.contains(what), "{home}");
        panel.section = Section::Diagnostics;
        let health = shown(&panel);
        assert!(health.contains(next), "{health}");
        panel.section = Section::Backup;
        let backup = shown(&panel);
        assert!(
            backup.contains("/library") && backup.contains(kept),
            "{backup}"
        );
    }
}

#[test]
fn a_library_without_a_copy_is_not_asked_to_select_one() {
    use elzevir_panel::{LocalBackup, Section};
    for (lang, empty, select) in [
        ("en", "first backup will appear here", "Select a copy"),
        (
            "pt-BR",
            "primeiro backup vai aparecer aqui",
            "Selecione uma cópia",
        ),
    ] {
        let mut panel = connected();
        panel.section = Section::Backup;
        if let Mode::Live(state) = &mut panel.mode {
            let ops = &mut state.snapshot.as_mut().unwrap().operations;
            ops.local_backup = LocalBackup::Empty;
            ops.artifacts.clear();
        }
        let shown = sized_screen(&panel, lang, 120, 40);
        assert!(shown.contains(empty) && !shown.contains(select), "{shown}");
    }
}
