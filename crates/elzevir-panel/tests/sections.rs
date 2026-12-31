// SPDX-License-Identifier: GPL-3.0-or-later
//! The seven sections share one frame, plain words, the library's clock and one way back.
#![expect(
    clippy::unwrap_used,
    clippy::unreachable,
    reason = "test helpers fail on errors"
)]

use elzevir_panel::{
    AddressBook, BackupPage, CheckResult, Component, Details, DiagnosticAction, Diagnostics,
    Institution, Job, LocalBackup, LogEntry, LogEvent, LogFeed, LogState, Messages, Mode,
    ObservationRequest, Operation, Operations, Panel, ProgramState, Section, ServerStatus,
    Snapshot, Storage, UpdateStep, draw,
};
use jiff::tz::TimeZone;
use ratatui::{
    Terminal,
    backend::TestBackend,
    crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers},
};

const SIZES: [(u16, u16); 5] = [(80, 18), (80, 24), (100, 30), (120, 40), (160, 50)];

/// A library three hours behind UTC, with something to say in every section.
fn library(managed: bool) -> Panel {
    let mut panel = Panel::live(Institution {
        name: Some("Biblioteca Horizonte".into()),
        configured_listen: Some("127.0.0.1:7390".parse().unwrap()),
        language: Some("pt-BR".into()),
        time_zone: Some(TimeZone::get("America/Bahia").unwrap()),
        managed,
        ..Institution::default()
    });
    let Mode::Live(live) = &mut panel.mode else {
        unreachable!()
    };
    live.snapshot = Some(Snapshot {
        status: ServerStatus::Running(Details {
            version: "0.1.0".into(),
            pid: 42,
            uptime_seconds: 3_900,
            database: Component::Ok,
            indexer: Component::Ok,
            listen: Some("127.0.0.1:7390".parse().unwrap()),
        }),
        storage: Storage {
            available_bytes: Some(50 << 30),
            capacity_bytes: Some(100 << 30),
            ..Storage::default()
        },
        diagnostics: Diagnostics {
            quick_check: CheckResult::Ok,
            catalog_http: CheckResult::Ok,
            directory_access: CheckResult::Ok,
            local_volume: CheckResult::Ok,
            verified_at: Some("2026-12-22T01:15:00Z".into()),
            logs: LogFeed {
                state: LogState::Ready,
                entries: vec![LogEntry {
                    timestamp: "2026-12-22T01:10:00Z".into(),
                    event: LogEvent::ServerStarted,
                }],
                ..LogFeed::default()
            },
            ..Diagnostics::default()
        },
        addresses: AddressBook {
            catalog: Some("http://127.0.0.1:7390/".into()),
            staff: Some("http://127.0.0.1:7390/equipe".into()),
            tested_at: Some("2026-12-22T01:15:00Z".into()),
            ..AddressBook::default()
        },
        operations: Operations {
            keep: Some(7),
            local_backup: LocalBackup::Verified,
            sessions: Some(2),
            latest: Some("v0.2.0".into()),
            update_available: true,
            release_notes: Some("## What's Changed\n* feat(circ): **faster** loans by @someone in https://example.org/pull/1\n".into()),
            last_local_request: Some(("2026-12-22 01:20 UTC".into(), "op-completed")),
            jobs: vec![Job {
                id: "a".repeat(32),
                at: "2026-12-22 01:20 UTC".into(),
                action: "op-update",
                state: "op-completed",
                phase: None,
            }],
            ..Operations::default()
        },
        ..Snapshot::default()
    });
    panel
}

fn messages(lang: &str) -> Messages {
    Messages::new(lang)
        .unwrap()
        .in_zone(TimeZone::get("America/Bahia").unwrap())
}

fn screen(panel: &Panel, lang: &str, (width, height): (u16, u16)) -> Vec<String> {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    let m = messages(lang);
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
        .collect()
}

/// Everything a section holds, also what needs scrolling.
fn whole(panel: &mut Panel, lang: &str, size: (u16, u16)) -> String {
    let mut text = String::new();
    for offset in [0, 5, 10, 15, 20, 30, 40] {
        panel.scroll = offset;
        text += &screen(panel, lang, size).join("\n");
        text.push('\n');
    }
    panel.scroll = 0;
    text
}

fn press(panel: &mut Panel, code: KeyCode) {
    panel.handle(&Event::Key(KeyEvent::new(code, KeyModifiers::NONE)), 80, 24);
}

#[test]
fn every_section_keeps_the_same_header_and_tabs_at_every_size() {
    for lang in ["en", "pt-BR"] {
        let m = messages(lang);
        for size in SIZES {
            let mut panel = library(false);
            let expected = screen(&panel, lang, size);
            assert!(expected[0].contains("ELZEVIR  Biblioteca Horizonte"));
            assert!(expected[0].ends_with(&m.get("panel-state-running")));
            for section in Section::ALL {
                panel.section = section;
                let shown = screen(&panel, lang, size);
                assert_eq!(shown[0], expected[0], "{section:?} {size:?}");
                assert_eq!(shown[1], expected[1], "{section:?} {size:?}");
                assert!(shown[1].contains(&m.get(section.key())));
                assert!(
                    shown.last().unwrap().contains(&m.get("desk-help"))
                        || !shown.last().unwrap().trim().is_empty(),
                    "{section:?} {size:?}"
                );
            }
        }
    }
}

#[test]
fn the_commands_of_a_section_stay_visible_at_every_size() {
    for managed in [false, true] {
        for lang in ["en", "pt-BR"] {
            for size in SIZES {
                for (section, keys) in [
                    (Section::Diagnostics, &["[v]", "[e]"][..]),
                    (Section::Addresses, &["[v]"]),
                    (Section::Updates, &["[c]", "[i]", "[l]"]),
                    (
                        Section::Restart,
                        if managed {
                            &["[t]", "[m]"]
                        } else {
                            &["[p]", "[t]", "[m]"]
                        },
                    ),
                    (Section::Settings, &["[c]", "[z]", "[n]"]),
                ] {
                    let mut panel = library(managed);
                    panel.section = section;
                    for scroll in [0, 50] {
                        panel.scroll = scroll;
                        let shown = screen(&panel, lang, size).join("\n");
                        for key in keys {
                            assert!(shown.contains(key), "{key} {size:?}\n{shown}");
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn home_always_offers_what_the_library_does_every_day() {
    for managed in [false, true] {
        for (lang, labels) in [
            ("en", ["Create backup", "Restore data", "Restart", "Stop"]),
            (
                "pt-BR",
                ["Criar backup", "Restaurar dados", "Reiniciar", "Parar"],
            ),
        ] {
            for size in SIZES {
                let mut panel = library(managed);
                for scroll in [0, 50] {
                    panel.scroll = scroll;
                    let shown = screen(&panel, lang, size).join("\n");
                    for label in &labels[..if managed { 3 } else { 4 }] {
                        assert!(shown.contains(label), "{label} {size:?}\n{shown}");
                    }
                }
            }
        }
    }
}

#[test]
fn no_section_shows_internal_terms_or_missing_messages() {
    for lang in ["en", "pt-BR"] {
        for size in [(80, 24), (160, 50)] {
            let mut panel = library(false);
            for section in Section::ALL {
                panel.section = section;
                let text = whole(&mut panel, lang, size);
                for term in [
                    "istener",
                    "quick_check",
                    "RSS",
                    "UTC",
                    "IANA",
                    "PID",
                    "etapa futura",
                    "future stage",
                    "panel-",
                    "health-",
                    "access-",
                    "version-",
                    "service-",
                    "settings-",
                    "@someone",
                    "**",
                ] {
                    assert!(!text.contains(term), "{term} in {section:?}\n{text}");
                }
            }
        }
    }
}

#[test]
fn moments_read_on_the_clock_of_the_library() {
    for (lang, verified, event) in [
        ("pt-BR", "21/12/2026 22:15", "21/12/2026 22:10"),
        ("en", "2026-12-21 22:15", "2026-12-21 22:10"),
    ] {
        let mut panel = library(false);
        panel.section = Section::Diagnostics;
        let health = whole(&mut panel, lang, (80, 24));
        assert!(health.contains(verified), "{health}");
        assert!(health.contains(event), "{health}");
        panel.section = Section::Addresses;
        assert!(whole(&mut panel, lang, (80, 24)).contains(verified));
        panel.section = Section::Settings;
        assert!(whole(&mut panel, lang, (80, 24)).contains("America/Bahia"));
    }
}

#[test]
fn escape_goes_one_step_back_until_the_start() {
    let mut panel = library(false);
    for section in Section::ALL {
        panel.section = section;
        press(&mut panel, KeyCode::Esc);
        assert_eq!(panel.section, Section::Dashboard, "{section:?}");
        assert!(!panel.quit);
    }
    for (page, parent) in [
        (BackupPage::History, BackupPage::Overview),
        (BackupPage::Result, BackupPage::Overview),
        (BackupPage::Restore, BackupPage::Overview),
        (BackupPage::Schedules, BackupPage::Overview),
        (BackupPage::Cloud, BackupPage::Overview),
        (BackupPage::Connections, BackupPage::Cloud),
        (BackupPage::PlanConnection, BackupPage::Connections),
    ] {
        panel.section = Section::Backup;
        panel.backups.page = page;
        press(&mut panel, KeyCode::Esc);
        assert_eq!(panel.section, Section::Backup);
        assert_eq!(panel.backups.page, parent, "{page:?}");
    }
}

#[test]
fn escape_only_closes_an_open_form_or_palette() {
    let mut panel = library(false);
    panel.section = Section::Settings;
    press(&mut panel, KeyCode::Char('c'));
    assert!(panel.form.is_some());
    press(&mut panel, KeyCode::Esc);
    assert!(panel.form.is_none());
    assert_eq!(panel.section, Section::Settings);
    panel.palette = true;
    press(&mut panel, KeyCode::Esc);
    assert!(!panel.palette);
    assert_eq!(panel.section, Section::Settings);
}

#[test]
fn a_finished_request_replaces_the_notice_that_it_was_accepted() {
    for lang in ["en", "pt-BR"] {
        let m = messages(lang);
        let mut panel = library(false);
        panel.section = Section::Updates;
        let Mode::Live(live) = &mut panel.mode else {
            unreachable!()
        };
        live.snapshot.as_mut().unwrap().operations.result = Some("op-submitted");
        let last = screen(&panel, lang, (160, 50)).pop().unwrap();
        assert!(last.contains(&m.get("op-completed")), "{last}");
        assert!(!last.contains(&m.get("op-submitted")), "{last}");
        // While the answer to a new request is awaited, only that is said.
        panel.diagnostics = DiagnosticAction {
            pending: true,
            ..DiagnosticAction::default()
        };
        let last = screen(&panel, lang, (160, 50)).pop().unwrap();
        assert!(last.contains(&m.get("op-pending")), "{last}");
    }
}

#[test]
fn a_new_schedule_starts_in_the_time_zone_of_the_library() {
    let mut panel = library(false);
    panel.section = Section::Backup;
    panel.backups.page = BackupPage::Schedules;
    press(&mut panel, KeyCode::Char('s'));
    let form = panel.form.as_ref().unwrap();
    assert!(
        matches!(&form.operation, Operation::Policy { zone, time, .. } if zone == "America/Bahia" && time.is_empty())
    );
}

fn with_program(managed: bool, state: ProgramState) -> Panel {
    let mut panel = library(managed);
    panel.section = Section::Updates;
    let Mode::Live(live) = &mut panel.mode else {
        unreachable!()
    };
    live.snapshot.as_mut().unwrap().operations.program = state;
    panel
}

#[test]
fn installing_a_version_asks_only_for_the_confirmation() {
    for managed in [false, true] {
        for lang in ["en", "pt-BR"] {
            let m = messages(lang);
            let mut panel = with_program(managed, ProgramState::Settled);
            press(&mut panel, KeyCode::Char('i'));
            assert!(panel.form.as_ref().unwrap().confirming());
            let shown = screen(&panel, lang, (80, 24)).join("\n");
            let version = m.values("op-version", &[("value", "0.2.0".to_owned())]);
            assert!(shown.contains(&version), "{shown}");
            assert!(panel.diagnostics.requested.is_none());
            press(&mut panel, KeyCode::Char('y'));
            assert_eq!(
                panel.diagnostics.requested,
                Some(ObservationRequest::Operate(Operation::Update {
                    version: "v0.2.0".into(),
                }))
            );
        }
    }
}

#[test]
fn an_update_shows_its_step_and_lets_nothing_else_touch_the_server() {
    for lang in ["en", "pt-BR"] {
        let m = messages(lang);
        for (step, key) in [
            (UpdateStep::Downloading, "version-downloading"),
            (UpdateStep::Copying, "version-copying"),
            (UpdateStep::Exchanging, "version-exchanging"),
            (UpdateStep::Starting, "version-starting"),
            (UpdateStep::Returning, "version-returning"),
        ] {
            let mut panel = with_program(false, ProgramState::Updating(step));
            let shown = screen(&panel, lang, (80, 24)).join("\n");
            assert!(shown.contains(&m.get(key)), "{key}\n{shown}");
            press(&mut panel, KeyCode::Char('i'));
            assert!(panel.form.is_none(), "a second update");
            panel.section = Section::Restart;
            for key in ['p', 't', 'm'] {
                press(&mut panel, KeyCode::Char(key));
                assert!(panel.form.is_none(), "{key} during an update");
            }
        }
    }
}

#[test]
fn after_an_update_the_panel_offers_only_to_reopen() {
    for lang in ["en", "pt-BR"] {
        let mut panel = with_program(false, ProgramState::Replaced);
        for size in SIZES {
            let shown = screen(&panel, lang, size).join("\n");
            assert!(shown.contains("[a]"), "{shown}");
            for gone in ["[c]", "[i]", "[r]", "[l]"] {
                assert!(!shown.contains(gone), "{gone}\n{shown}");
            }
        }
        panel.section = Section::Dashboard;
        let shown = screen(&panel, lang, (160, 50)).join("\n");
        assert!(
            shown.contains(&messages(lang).get("desk-reopen")),
            "{shown}"
        );
        panel.section = Section::Updates;
        press(&mut panel, KeyCode::Char('a'));
        assert_eq!(
            panel.diagnostics.requested,
            Some(ObservationRequest::Operate(Operation::Reopen))
        );
    }
}

#[test]
fn a_failed_installation_says_why_next_to_the_versions() {
    for lang in ["en", "pt-BR"] {
        let m = messages(lang);
        for state in [
            "op-undone",
            "op-uncopied",
            "op-later-work",
            "op-unreachable",
            "op-unfinished",
            "op-denied",
        ] {
            let mut panel = with_program(false, ProgramState::Settled);
            let Mode::Live(live) = &mut panel.mode else {
                unreachable!()
            };
            live.snapshot.as_mut().unwrap().operations.jobs[0].state = state;
            // A long reason goes on in the next line.
            let shown = screen(&panel, lang, (80, 24)).join("\n");
            let shown = shown.split_whitespace().collect::<Vec<_>>().join(" ");
            let said = format!("{} {}", m.get("version-last"), m.get(state));
            assert!(shown.contains(&said), "{said}\n{shown}");
        }
    }
}

#[test]
fn recovery_is_offered_only_for_an_update_that_stopped_halfway() {
    let mut panel = with_program(false, ProgramState::Settled);
    press(&mut panel, KeyCode::Char('r'));
    assert!(panel.form.is_none());
    let mut panel = with_program(false, ProgramState::Unfinished);
    let shown = screen(&panel, "pt-BR", (80, 24)).join("\n");
    assert!(shown.contains("[r]") && !shown.contains("[i]"), "{shown}");
    press(&mut panel, KeyCode::Char('r'));
    assert!(panel.form.as_ref().unwrap().confirming());
    assert!(panel.diagnostics.requested.is_none());
    press(&mut panel, KeyCode::Char('y'));
    assert_eq!(
        panel.diagnostics.requested,
        Some(ObservationRequest::Operate(Operation::RecoverUpdate))
    );
}

#[test]
fn a_program_updated_elsewhere_says_where_and_offers_no_installation() {
    for lang in ["en", "pt-BR"] {
        let mut panel = with_program(false, ProgramState::Elsewhere);
        let shown = screen(&panel, lang, (160, 50)).join("\n");
        assert!(shown.contains("WinGet") && shown.contains("[c]"), "{shown}");
        assert!(!shown.contains("[i]"), "{shown}");
        press(&mut panel, KeyCode::Char('i'));
        assert!(panel.form.is_none());
    }
}

#[test]
fn confirmations_name_the_action_its_effect_and_the_sessions_only_when_they_end() {
    let m = messages("pt-BR");
    for (section, key, action, sessions) in [
        (Section::Restart, 'p', "op-server-stop", true),
        (Section::Restart, 't', "op-server-restart", true),
        (Section::Restart, 'm', "op-reboot", true),
        (Section::Updates, 'i', "op-update", true),
        (Section::Updates, 'c', "op-update-check", false),
        (Section::Updates, 'l', "op-install-rclone", false),
        (Section::Settings, 'c', "op-settings", false),
        (Section::Settings, 'z', "zone-title", false),
    ] {
        let mut panel = library(false);
        panel.section = section;
        press(&mut panel, KeyCode::Char(key));
        let shown = screen(&panel, "pt-BR", (80, 24)).join("\n");
        let action = m.get(action);
        let title = action.split(" — ").next().unwrap();
        assert!(shown.contains(&format!("╭ {title} ")), "{shown}");
        assert!(!shown.contains(" — "), "{shown}");
        let open = m.values("op-sessions", &[("value", "2".into())]);
        assert_eq!(shown.contains(&open), sessions, "{shown}");
    }
}

#[test]
fn the_address_section_says_who_can_open_the_library() {
    for (bound, key) in [
        ("127.0.0.1:7390", "access-only-here"),
        ("[::1]:7390", "access-only-here"),
        ("0.0.0.0:7390", "access-network"),
        ("192.168.0.10:7390", "access-network"),
    ] {
        let mut panel = library(false);
        panel.section = Section::Addresses;
        if let Mode::Live(live) = &mut panel.mode
            && let Some(ServerStatus::Running(details)) =
                live.snapshot.as_mut().map(|s| &mut s.status)
        {
            details.listen = Some(bound.parse().unwrap());
        }
        for lang in ["en", "pt-BR"] {
            let shown = screen(&panel, lang, (100, 30)).join("\n");
            assert!(shown.contains(&messages(lang).get(key)), "{bound}\n{shown}");
        }
    }
}

#[test]
fn health_counts_what_failed_and_never_calls_an_unread_server_healthy() {
    let m = messages("en");
    let mut panel = library(false);
    panel.section = Section::Diagnostics;
    assert!(
        screen(&panel, "en", (80, 24))
            .join("\n")
            .contains(&m.get("health-good"))
    );
    let Mode::Live(live) = &mut panel.mode else {
        unreachable!()
    };
    let sample = live.snapshot.as_mut().unwrap();
    sample.diagnostics.quick_check = CheckResult::Failed;
    sample.diagnostics.catalog_http = CheckResult::Failed;
    let text = m.values("health-attention", &[("count", "2".into())]);
    assert!(text.contains('2'));
    assert!(screen(&panel, "en", (80, 24)).join("\n").contains(&text));
    let Mode::Live(live) = &mut panel.mode else {
        unreachable!()
    };
    // An old observation says nothing about now.
    live.age_seconds = 6;
    let shown = screen(&panel, "en", (80, 24)).join("\n");
    assert!(!shown.contains(&m.get("health-good")) && !shown.contains(&text));
}

/// The screen with the library's clock stopped, which Settings shows beside its zone.
fn still(panel: &Panel, lang: &str) -> String {
    let shown = screen(panel, lang, (120, 34)).join("\n");
    let Some((before, after)) = shown.split_once("America/Bahia · ") else {
        return shown;
    };
    let (time, rest) = after.split_at(5);
    assert!(jiff::civil::Time::strptime("%H:%M", time).is_ok(), "{time}");
    format!("{before}America/Bahia · 14:32{rest}")
}

#[test]
fn sections_read_the_same_in_both_languages_at_a_common_size() {
    for lang in ["en", "pt-BR"] {
        let mut panel = library(false);
        for section in [
            Section::Diagnostics,
            Section::Addresses,
            Section::Updates,
            Section::Restart,
            Section::Settings,
        ] {
            panel.section = section;
            insta::assert_snapshot!(format!("{}_{lang}", section.key()), still(&panel, lang));
        }
    }
}

#[test]
fn a_count_agrees_with_its_noun() {
    for (lang, one, many) in [
        ("en", "1 check needs attention", "2 checks need attention"),
        (
            "pt-BR",
            "1 verificação precisa de atenção",
            "2 verificações precisam de atenção",
        ),
    ] {
        let m = messages(lang);
        for (count, expected) in [("1", one), ("2", many)] {
            let shown = m.values("health-attention", &[("count", count.to_owned())]);
            assert_eq!(shown, expected);
        }
    }
}

/// Fills the policy the way the server reports it.
fn scheduled(days: &[&str]) -> Panel {
    let mut panel = library(false);
    if let Mode::Live(state) = &mut panel.mode {
        let ops = &mut state.snapshot.as_mut().unwrap().operations;
        ops.keep = Some(7);
        ops.daily = Some("22:30 America/Bahia".into());
        ops.days = days
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .try_into()
            .unwrap();
        ops.next_daily = Some(elzevir_panel::DailyRun::At(
            "2026-12-23T22:30".parse().unwrap(),
        ));
    }
    panel.section = Section::Backup;
    panel
}

#[test]
fn the_days_of_a_schedule_are_marked_by_key_and_never_all_cleared() {
    let mut panel = scheduled(&["monday", "wednesday"]);
    press(&mut panel, KeyCode::Char('s'));
    for size in SIZES {
        let shown = screen(&panel, "pt-BR", size).join("\n");
        for text in ["[x] Seg", "[ ] Ter", "[x] Qua", "[ ] Dom", "Salvar"] {
            assert!(shown.contains(text), "{text} {size:?}\n{shown}");
        }
    }
    // From the number of copies to the time, then to the days.
    press(&mut panel, KeyCode::Tab);
    press(&mut panel, KeyCode::Tab);
    for key in ['1', '5', '3', '5'] {
        press(&mut panel, KeyCode::Char(key));
    }
    let form = panel.form.as_ref().unwrap();
    assert_eq!(form.values, ["7", "22:30", "5", "America/Bahia"]);
}

#[test]
fn the_schedule_reads_the_same_on_home_in_the_center_and_in_its_page() {
    let mut panel = scheduled(&["monday", "tuesday", "wednesday", "thursday", "friday"]);
    let center = screen(&panel, "pt-BR", (80, 24)).join("\n");
    assert!(center.contains("Seg a Sex · 22:30"), "{center}");
    panel.backups.page = BackupPage::Schedules;
    for size in SIZES {
        let page = screen(&panel, "pt-BR", size).join("\n");
        assert!(page.contains("Seg a Sex"), "{size:?}\n{page}");
        assert!(page.contains("23/12/2026 22:30"), "{size:?}\n{page}");
    }
    panel.section = Section::Dashboard;
    let home = whole(&mut panel, "pt-BR", (120, 40));
    assert!(home.contains("Próximo backup: 23/12/2026 22:30"), "{home}");
}

#[test]
fn a_cloud_plan_form_keeps_its_buttons_and_the_field_in_use_at_every_size() {
    let plan = elzevir_panel::CloudOperation::Plan {
        id: String::new(),
        name: "Drive".into(),
        connection: "a".repeat(32),
        folder: "Elzevir".into(),
        keep: "7".into(),
        time: "22:30".into(),
        days: elzevir_panel::Weekdays::default(),
        zone: "America/Bahia".into(),
    };
    let mut panel = library(false);
    panel.form = Some(elzevir_panel::Form::new(Operation::Cloud(plan)));
    for size in SIZES {
        for field in 0..6 {
            if let Some(form) = &mut panel.form {
                form.field = field;
            }
            let shown = screen(&panel, "pt-BR", size).join("\n");
            assert!(
                shown.contains("Salvar") && shown.contains("Cancelar"),
                "{size:?}\n{shown}"
            );
            assert!(
                shown.contains('▏') || shown.contains("[x] Seg"),
                "{field} {size:?}\n{shown}"
            );
        }
    }
}

#[test]
fn a_failed_automatic_backup_says_why_and_when_the_next_attempt_is() {
    let mut panel = scheduled(&["monday", "friday"]);
    let fail = |panel: &mut Panel, full_disk, retry: Option<&str>| {
        if let Mode::Live(state) = &mut panel.mode {
            let ops = &mut state.snapshot.as_mut().unwrap().operations;
            ops.failed_backup = Some(elzevir_panel::FailedBackup {
                full_disk,
                retry: retry.map(Into::into),
            });
        }
    };
    fail(&mut panel, true, Some("2026-12-22 01:40 UTC"));
    let center = screen(&panel, "pt-BR", (80, 24)).join("\n");
    assert!(center.contains("Backup falhou"), "{center}");
    panel.backups.page = BackupPage::Schedules;
    for size in SIZES {
        let page = screen(&panel, "pt-BR", size).join("\n");
        assert!(page.contains("Repete · 21/12/2026 22:40"), "{page}");
    }
    panel.section = Section::Dashboard;
    let home = screen(&panel, "pt-BR", (160, 50)).join("\n");
    for text in [
        "Backup falhou",
        "Backup automático falhou: falta espaço no disco",
        "Nova tentativa: 21/12/2026 22:40",
    ] {
        assert!(home.contains(text), "{text}\n{home}");
    }
    fail(&mut panel, false, None);
    let home = screen(&panel, "pt-BR", (160, 50)).join("\n");
    assert!(home.contains("Sem novas tentativas. Crie um backup agora."));
    assert!(!home.contains("falta espaço"));
}
