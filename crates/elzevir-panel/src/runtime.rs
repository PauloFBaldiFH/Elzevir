// SPDX-License-Identifier: GPL-3.0-or-later
//! Interactive terminal boundary. The demo never opens institution data.

use crate::{
    Institution, Messages, Mode, ObservationRequest, Panel, PanelError, Snapshot, worker::Worker,
};
use ratatui::crossterm::{
    event::{self, DisableMouseCapture, EnableMouseCapture, Event, MouseButton, MouseEventKind},
    execute,
    terminal::{Clear, ClearType},
};
use std::io::{self, IsTerminal};
use std::time::{Duration, Instant};

/// Runs the demonstration, restoring the terminal before returning any error.
///
/// # Errors
/// Fails if translations cannot load or the terminal cannot be used or restored.
pub fn run(language: &str, ascii: bool) -> Result<(), PanelError> {
    let messages = prepare(language)?;
    terminal(&messages, ascii, Panel::default(), None, || false)
}

/// Runs the read-only dashboard with one background observation source.
///
/// # Errors
/// Fails if messages, the terminal or the polling thread cannot initialize.
pub fn run_live(
    language: &str,
    ascii: bool,
    institution: Institution,
    source: impl FnMut(ObservationRequest) -> Snapshot + Send + 'static,
) -> Result<(), PanelError> {
    run_live_until(language, ascii, institution, source, || false)
}

/// Runs the connected panel until the caller requests shutdown or the operator exits.
///
/// # Errors
/// Reports failures initializing the terminal, messages or observation worker.
pub fn run_live_until(
    language: &str,
    ascii: bool,
    institution: Institution,
    source: impl FnMut(ObservationRequest) -> Snapshot + Send + 'static,
    stopping: impl Fn() -> bool,
) -> Result<(), PanelError> {
    run_live_at(
        language,
        ascii,
        institution,
        InitialPage::Dashboard,
        source,
        stopping,
    )
}

/// Initial view of a connected session. Selecting a view never submits a job.
#[derive(Clone, Copy)]
pub enum InitialPage {
    /// Normal operational overview.
    Dashboard,
    /// Select an archive after creating a personal restore destination.
    Restore,
}

/// Runs the ordinary live session on the selected page.
///
/// # Errors
/// Reports failures initializing the terminal, messages or observation worker.
pub fn run_live_at(
    language: &str,
    ascii: bool,
    institution: Institution,
    page: InitialPage,
    source: impl FnMut(ObservationRequest) -> Snapshot + Send + 'static,
    stopping: impl Fn() -> bool,
) -> Result<(), PanelError> {
    let mut messages = prepare(language)?;
    if let Some(zone) = institution.time_zone.clone() {
        messages = messages.in_zone(zone);
    }
    let worker = Worker::start(source)?;
    let mut panel = Panel::live(institution);
    if matches!(page, InitialPage::Restore) && !panel.managed() {
        panel.select(crate::Section::Backup);
        panel.backups.page = crate::BackupPage::Restore;
    }
    terminal(&messages, ascii, panel, Some(&worker), stopping)
}

/// Opens the installation overview without a worker, network access, or writable operations.
/// Returns the explicit action chosen by the operator, or None on exit.
///
/// # Errors
/// Reports terminal or localization failures.
pub fn inspect_installation(
    language: &str,
    ascii: bool,
    inspection: crate::Inspection,
) -> Result<Option<crate::InspectionAction>, PanelError> {
    let messages = prepare(language)?;
    let mut panel = Panel::live(Institution::default());
    panel.inspection = Some(inspection);
    with_terminal(|terminal| interact(terminal, &messages, ascii, &mut panel, None, || false))?;
    Ok(panel.inspection_action)
}

pub(crate) fn prepare(language: &str) -> Result<Messages, PanelError> {
    let messages = Messages::new(language)?;
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err(io::Error::other(messages.get("panel-tty")).into());
    }
    Ok(messages)
}

fn terminal(
    messages: &Messages,
    ascii: bool,
    mut panel: Panel,
    worker: Option<&Worker>,
    stopping: impl Fn() -> bool,
) -> Result<(), PanelError> {
    with_terminal(|terminal| interact(terminal, messages, ascii, &mut panel, worker, stopping))
}

pub(crate) fn with_terminal<T>(
    action: impl FnOnce(ratatui::DefaultTerminal) -> io::Result<T>,
) -> Result<T, PanelError> {
    let guard = TerminalGuard { active: true };
    let terminal = ratatui::try_init()?;
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        drop(execute!(
            io::stdout(),
            event::DisableBracketedPaste,
            DisableMouseCapture
        ));
        previous(info);
    }));
    // Some terminals retain the previous screen. The first frame diff
    // assumes blank cells, especially when using the default colors.
    execute!(
        io::stdout(),
        Clear(ClearType::All),
        event::EnableBracketedPaste,
        EnableMouseCapture
    )?;
    let result = action(terminal);
    let restored = guard.restore();
    let value = result?;
    restored?;
    Ok(value)
}

struct TerminalGuard {
    active: bool,
}

impl TerminalGuard {
    fn restore(mut self) -> io::Result<()> {
        let mouse = execute!(
            io::stdout(),
            event::DisableBracketedPaste,
            DisableMouseCapture
        );
        let terminal = ratatui::try_restore();
        self.active = false;
        mouse.and(terminal)
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        // Emergency restoration also covers partial terminal initialization.
        if self.active {
            drop(execute!(
                io::stdout(),
                event::DisableBracketedPaste,
                DisableMouseCapture
            ));
            drop(ratatui::try_restore());
        }
    }
}

fn new_restore_review(
    previous: Option<&Snapshot>,
    current: &Snapshot,
) -> Option<crate::RestoreReview> {
    let review = current.operations.review.as_ref()?;
    if previous
        .and_then(|s| s.operations.review.as_ref())
        .is_some_and(|r| r.token == review.token)
    {
        return None;
    }
    Some(review.clone())
}

fn observe(
    panel: &mut Panel,
    worker: &Worker,
    observed_at: &mut Option<Instant>,
    action_sequence: &mut Option<u64>,
) {
    if let Some((snapshot, at, completed)) = worker.take()
        && let Mode::Live(state) = &mut panel.mode
    {
        let review = new_restore_review(state.snapshot.as_ref(), &snapshot);
        if let Some(institution) = &snapshot.operations.restored_institution {
            state.institution.clone_from(institution);
        }
        state.snapshot = Some(snapshot);
        if let Some(review) = review
            && panel.form.is_none()
            && panel.section == crate::Section::Backup
            && panel.backups.page == crate::BackupPage::Restore
        {
            panel.form = Some(crate::Form::new(crate::Operation::ApplyRestore(review)));
        }
        panel.initialize_cloud_file();
        *observed_at = Some(at);
        if action_sequence.is_some_and(|requested| completed >= requested) {
            panel.diagnostics.pending = false;
            panel.backups.waiting_ack = false;
            *action_sequence = None;
        }
    }
    if let Mode::Live(state) = &mut panel.mode {
        state.age_seconds = observed_at.map_or(0, |at| at.elapsed().as_secs());
    }
    panel.invalidate_service_form();
    if let Some(request) = panel.diagnostics.requested.take() {
        *action_sequence = worker.request(request);
        if action_sequence.is_none() {
            panel.diagnostics.pending = false;
            panel.backups.waiting_ack = false;
        }
    } else if panel.refresh_requested {
        worker.refresh();
    }
    panel.refresh_requested = false;
}

fn poll_explorers(
    panel: &Panel,
    picker: &mut Option<crate::folder_picker::Picker>,
    manual: &mut Option<crate::manual_backup::Manual>,
) {
    if let Some(active) = picker {
        active.poll();
    }
    if crate::manual_backup::Manual::active(panel) {
        if manual.is_none() {
            *manual = crate::manual_backup::Manual::start(panel);
        }
        if let Some(editor) = manual {
            editor.poll();
        }
    } else {
        *manual = None;
    }
}

fn account_dialog(
    panel: &mut Panel,
    terminal: &mut ratatui::DefaultTerminal,
    messages: &Messages,
    ascii: bool,
) -> io::Result<()> {
    if std::mem::take(&mut panel.diagnostics.account_requested)
        && let Some(account) = crate::setup::administrator(terminal, messages, ascii)?
    {
        panel.diagnostics.requested = Some(ObservationRequest::Administrator(
            account.login,
            crate::AccountPassword(account.password),
        ));
        panel.diagnostics.pending = true;
    }
    Ok(())
}

const TICK: Duration = Duration::from_millis(150);

fn interact(
    mut terminal: ratatui::DefaultTerminal,
    messages: &Messages,
    ascii: bool,
    panel: &mut Panel,
    worker: Option<&Worker>,
    stopping: impl Fn() -> bool,
) -> io::Result<()> {
    let mut access = crate::access_actions::Actions::detect();
    panel.access_help = Some(access.help());
    let mut scene = crate::ui::Scene::for_terminal();
    scene.desktop = access.desktop();
    let mut input_layer = None;
    let mut transfer: Option<crate::transfer::Dialog> = None;
    let mut picker: Option<crate::folder_picker::Picker> = None;
    let mut manual: Option<crate::manual_backup::Manual> = None;
    let mut observed_at: Option<Instant> = None;
    let mut action_sequence = None;
    let mut path_probe = crate::restore_paths::Probe::default();
    let mut last_tick = Instant::now();
    while !panel.quit && !stopping() {
        if let Some(worker) = worker {
            observe(panel, worker, &mut observed_at, &mut action_sequence);
        }
        poll_explorers(panel, &mut picker, &mut manual);
        access.poll(panel);
        path_probe.poll(panel.form.as_mut());
        let layer = (
            terminal.size()?,
            panel.section,
            panel.form.as_ref().map(|f| f.operation.key()),
            panel.palette,
            transfer.is_some(),
            picker.is_some(),
            scene.gallery,
            (panel.backups.page, panel.cloud_tab),
            manual.is_some(),
        );
        if input_layer != Some(layer) {
            scene.reset_input();
            input_layer = Some(layer);
        }
        let drawn = scene
            .draw(&mut terminal, |frame, scene| {
                if let Some(editor) = &manual
                    && !crate::view::too_small(frame.area().width, frame.area().height)
                {
                    editor.draw(frame, panel, messages, scene);
                } else if let Some(active) = &mut picker {
                    scene.clear();
                    active.draw(frame, messages, ascii, scene);
                } else {
                    crate::view::interactive(frame, panel, messages, ascii, scene);
                    if let Some(dialog) = &transfer
                        && !crate::view::too_small(frame.area().width, frame.area().height)
                    {
                        crate::ui::dim(frame);
                        dialog.draw(frame, messages, scene, ascii, access.desktop());
                    }
                }
            })?
            .area;
        scene.reconcile();
        if event::poll(TICK.saturating_sub(last_tick.elapsed()))? {
            let input = event::read()?;
            let size = terminal.size()?;
            if size != ratatui::layout::Size::new(drawn.width, drawn.height) {
                scene.reset_input();
                continue;
            }
            if picker.is_none() && crate::view::too_small(size.width, size.height) {
                panel.handle(&input, size.width, size.height);
                continue;
            }
            if let Some(editor) = &mut manual {
                editor.input(&input, &mut scene, panel, &mut access);
                continue;
            }
            if picker.is_some() && handle_picker(&input, &mut picker, panel, &mut scene) {
                continue;
            }
            let Some(input) = control_input(
                input,
                &mut scene,
                panel,
                drawn,
                &mut access,
                transfer.is_some(),
            ) else {
                continue;
            };
            if !open_picker(&input, &mut picker, panel)
                && !crate::transfer::handle(&mut transfer, &input, panel, &mut access)
            {
                panel.handle(&input, drawn.width, drawn.height);
            }
            if panel.measured_scroll() {
                panel.scroll = panel.scroll.min(scene.scroll_limit);
            }
        }
        account_dialog(panel, &mut terminal, messages, ascii)?;
        if last_tick.elapsed() >= TICK {
            panel.tick = panel.tick.wrapping_add(1) % 4;
            last_tick = Instant::now();
        }
    }
    Ok(())
}

fn control_input(
    input: Event,
    scene: &mut crate::ui::Scene,
    panel: &mut Panel,
    drawn: ratatui::layout::Rect,
    access: &mut crate::access_actions::Actions,
    transfer_open: bool,
) -> Option<Event> {
    let controls = (!transfer_open && matches!(panel.mode, Mode::Live(_)))
        || panel.section == crate::Section::Dashboard
        || panel.form.is_some()
        || scene.gallery
        || panel.palette;
    let input = match input {
        Event::Resize(_, _) | Event::FocusLost => {
            scene.reset_input();
            return None;
        }
        Event::Mouse(mouse) => {
            let modal = panel.form.is_some() || panel.palette || transfer_open || scene.gallery;
            let action = mouse_action(mouse, scene, panel, modal)?;
            if let crate::ui::Action::Key(code) = action {
                Event::Key(event::KeyEvent::new(code, event::KeyModifiers::NONE))
            } else {
                action.apply(panel, drawn, scene, access);
                return None;
            }
        }
        Event::Key(key) if controls && key.kind == event::KeyEventKind::Press => {
            use event::KeyCode::{BackTab, Char, Enter, Esc, Tab};
            // The palette owns its cursor. Generic Tab focus would create a second selection.
            if panel.palette && panel.form.is_none() && !transfer_open {
                scene.reset_input();
                panel.handle(&Event::Key(key), drawn.width, drawn.height);
                return None;
            }
            match key.code {
                event::KeyCode::PageUp | event::KeyCode::PageDown
                    if panel.measured_scroll()
                        && panel.form.is_none()
                        && !panel.palette
                        && !scene.gallery =>
                {
                    crate::ui::Action::Scroll(key.code == event::KeyCode::PageDown)
                        .apply(panel, drawn, scene, access);
                    return None;
                }
                event::KeyCode::PageUp | event::KeyCode::PageDown
                    if crate::backup_center::scrollable(panel)
                        && panel.form.is_none()
                        && !panel.palette
                        && !scene.gallery =>
                {
                    crate::backup_center::scroll(
                        panel,
                        key.code == event::KeyCode::PageDown,
                        usize::from(drawn.height.saturating_sub(12).max(1)),
                        scene.scroll_limit,
                    );
                    return None;
                }
                Tab | BackTab => {
                    if let Some(crate::ui::Action::Field(i) | crate::ui::Action::Choose(i, _)) =
                        scene.focus_next(key.code == Tab)
                        && let Some(form) = &mut panel.form
                    {
                        form.field = i;
                    }
                    return None;
                }
                Enter | Char(' ')
                    if scene.focus().is_some()
                        && !matches!(scene.focus(), Some(crate::ui::Action::Field(_))) =>
                {
                    if let Some(action) = scene.focus() {
                        if let crate::ui::Action::Key(code) = action {
                            return Some(Event::Key(event::KeyEvent::new(
                                code,
                                event::KeyModifiers::NONE,
                            )));
                        }
                        action.apply(panel, drawn, scene, access);
                    }
                    return None;
                }
                Esc if scene.gallery => {
                    scene.gallery = false;
                    return None;
                }
                _ if scene.gallery => return None,
                _ => Event::Key(key),
            }
        }
        Event::Key(key) if controls && key.kind != event::KeyEventKind::Press => return None,
        other => other,
    };
    Some(input)
}

fn mouse_action(
    mouse: event::MouseEvent,
    scene: &mut crate::ui::Scene,
    panel: &mut Panel,
    modal: bool,
) -> Option<crate::ui::Action> {
    let point = (mouse.column, mouse.row).into();
    scene.pointer = Some(point);
    match mouse.kind {
        MouseEventKind::Down(MouseButton::Left) => scene.press(point),
        MouseEventKind::Up(MouseButton::Left) => return scene.release(point),
        MouseEventKind::ScrollDown | MouseEventKind::ScrollUp if !modal => {
            scene.reset_input();
            if crate::backup_center::scrollable(panel) {
                crate::backup_center::scroll(
                    panel,
                    mouse.kind == MouseEventKind::ScrollDown,
                    3,
                    scene.scroll_limit,
                );
                return None;
            }
            panel.scroll = if mouse.kind == MouseEventKind::ScrollDown {
                panel.scroll.saturating_add(3).min(scene.scroll_limit)
            } else {
                panel.scroll.saturating_sub(3)
            };
        }
        _ => {}
    }
    None
}

fn handle_picker(
    input: &Event,
    picker: &mut Option<crate::folder_picker::Picker>,
    panel: &mut Panel,
    scene: &mut crate::ui::Scene,
) -> bool {
    if let Some(active) = picker {
        if let Event::Paste(path) = input {
            scene.reset_input();
            active.paste(path);
            return true;
        }
        let code = match input {
            Event::Key(k) if k.kind == event::KeyEventKind::Press => {
                scene.reset_input();
                Some(k.code)
            }
            Event::Mouse(m) => {
                let action = match m.kind {
                    MouseEventKind::ScrollDown | MouseEventKind::ScrollUp => {
                        scene.reset_input();
                        Some(crate::ui::Action::Key(
                            if m.kind == MouseEventKind::ScrollDown {
                                event::KeyCode::Down
                            } else {
                                event::KeyCode::Up
                            },
                        ))
                    }
                    _ => mouse_action(*m, scene, panel, true),
                };
                action.and_then(|a| active.activate(a))
            }
            Event::Resize(..) | Event::FocusLost => {
                scene.reset_input();
                None
            }
            _ => None,
        };
        if let Some(code) = code {
            if code == event::KeyCode::F(6)
                && panel.form.as_ref().is_some_and(|f| {
                    matches!(f.operation, crate::Operation::Restore { .. }) && f.field == 0
                })
            {
                *picker = None;
                panel.form = None;
                panel.backups.page = crate::BackupPage::Connections;
                panel.backups.offset = 0;
                panel.cloud_tab = 2;
                panel.scroll = 0;
            } else if code == event::KeyCode::Esc {
                *picker = None;
            } else if let Some(mut path) = active.key(code) {
                if let Some(form) = &mut panel.form {
                    if matches!(form.operation, crate::Operation::ExportLatest { .. }) {
                        path.push(std::path::MAIN_SEPARATOR);
                    }
                    if matches!(
                        form.operation,
                        crate::Operation::Cloud(crate::CloudOperation::RecoverObject { .. })
                    ) {
                        form.field = 0;
                        form.notice = None;
                    }
                    if let Some(value) = form.values.get_mut(form.field) {
                        *value = path;
                        form.field += 1;
                    }
                }
                *picker = None;
            }
        }
        return true;
    }
    false
}

fn open_picker(
    input: &Event,
    picker: &mut Option<crate::folder_picker::Picker>,
    panel: &mut Panel,
) -> bool {
    if let Event::Key(key) = input
        && matches!(key.code, event::KeyCode::F(2..=4))
        && key.kind == event::KeyEventKind::Press
        && let Some(form) = &mut panel.form
        && matches!(
            form.operation,
            crate::Operation::Cloud(crate::CloudOperation::RecoverObject { .. })
                | crate::Operation::BackupNow { .. }
                | crate::Operation::ExportLatest { .. }
                | crate::Operation::Restore { .. }
        )
        && let Mode::Live(state) = &panel.mode
        && let Some(folder) = state
            .snapshot
            .as_ref()
            .and_then(|s| s.operations.backup_folder.clone())
    {
        if matches!(form.operation, crate::Operation::Restore { .. }) {
            match key.code {
                event::KeyCode::F(3) => form.field = 0,
                event::KeyCode::F(4) if form.field_count() > 1 => form.field = 1,
                event::KeyCode::F(4) => return true,
                _ => {}
            }
            if form.field < form.field_count()
                && let Some(s) = &state.snapshot
            {
                *picker = Some(crate::folder_picker::Picker::files(
                    folder.clone(),
                    form.field == 0,
                    &s.operations.managed_ids,
                    form.values
                        .get(form.field)
                        .filter(|p| !p.is_empty())
                        .or_else(|| {
                            // For an external archive, start the key picker beside the archive.
                            form.values.first().filter(|p| {
                                form.field == 1
                                    && std::path::Path::new(p).parent() != Some(folder.as_path())
                            })
                        })
                        .map(String::as_str),
                ));
            }
            return true;
        }
        if key.code != event::KeyCode::F(2) {
            return false;
        }
        if matches!(
            form.operation,
            crate::Operation::Cloud(crate::CloudOperation::RecoverObject { .. })
        ) {
            // Preserve both the draft and the confirmation step on Esc.
            let draft = form.values.first().map_or("", String::as_str);
            *picker = Some(crate::folder_picker::Picker::recovery(folder, draft));
        } else {
            form.field = form.values.len().saturating_sub(1);
            *picker = Some(crate::folder_picker::Picker::new(folder));
        }
        return true;
    }
    false
}

#[cfg(test)]
mod interaction_tests {
    use super::{control_input, mouse_action};
    use crate::{
        Messages, Mode, Panel, Section,
        access_actions::Actions,
        ui::{Action, Scene},
    };
    use ratatui::{
        Terminal,
        backend::TestBackend,
        crossterm::event::{
            Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
        },
        layout::Rect,
    };

    fn mouse(kind: MouseEventKind, x: u16, y: u16) -> MouseEvent {
        MouseEvent {
            kind,
            column: x,
            row: y,
            modifiers: KeyModifiers::NONE,
        }
    }
    #[test]
    fn palette_hover_does_not_look_like_a_second_selection_or_move_the_keyboard_cursor() {
        let mut panel = Panel::live(crate::Institution::default());
        panel.section = Section::Backup;
        panel.backups.page = crate::BackupPage::History;
        panel.backups.selected = Some(17);
        panel.backups.offset = 4;
        panel.handle(
            &Event::Key(KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL)),
            80,
            18,
        );
        let mut scene = Scene::default();
        let mut terminal = Terminal::new(TestBackend::new(80, 18)).unwrap();
        let messages = Messages::new("en").unwrap();
        let area = Rect::new(0, 0, 80, 18);
        let menu = crate::view::palette_area(area);
        let x = menu.x + 9;
        let y = menu.y + 1;
        let mut actions = Actions::default();
        let mut point = |kind, panel: &mut Panel, scene: &mut Scene| {
            control_input(
                Event::Mouse(mouse(kind, x, y)),
                scene,
                panel,
                area,
                &mut actions,
                false,
            );
        };
        point(MouseEventKind::Moved, &mut panel, &mut scene);
        scene
            .draw(&mut terminal, |f, scene| {
                crate::view::interactive(f, &panel, &messages, true, scene);
            })
            .unwrap();
        let screen = terminal.backend().buffer();
        assert_ne!(screen[(x, y)].bg, screen[(x, y + 3)].bg);
        assert!(
            screen[(x, y)]
                .modifier
                .contains(ratatui::style::Modifier::UNDERLINED)
        );
        point(MouseEventKind::ScrollDown, &mut panel, &mut scene);
        assert_eq!(panel.backups.offset, 4);
        assert_eq!(panel.backups.selected, Some(17));
        panel.handle(
            &Event::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
            80,
            18,
        );
        assert_eq!(panel.section, Section::Backup);
        assert_eq!(panel.backups.page, crate::BackupPage::History);
        assert_eq!(panel.backups.offset, 4);
        panel.handle(
            &Event::Key(KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL)),
            80,
            18,
        );
        point(
            MouseEventKind::Down(MouseButton::Left),
            &mut panel,
            &mut scene,
        );
        assert!(panel.palette);
        point(
            MouseEventKind::Up(MouseButton::Left),
            &mut panel,
            &mut scene,
        );
        assert_eq!(panel.section, Section::Dashboard);
        assert!(!panel.palette);
    }

    #[test]
    fn palette_tab_and_arrows_share_one_selection_across_resize() {
        let mut panel = Panel::live(crate::Institution::default());
        panel.section = Section::Restart;
        let mut scene = Scene::default();
        let mut actions = Actions::default();
        let messages = Messages::new("en").unwrap();
        let mut bounds = Rect::new(0, 0, 80, 18);
        let mut send = |input: Event, panel: &mut Panel, scene: &mut Scene, bounds: Rect| {
            if let Some(event) = control_input(input, scene, panel, bounds, &mut actions, false) {
                panel.handle(&event, bounds.width, bounds.height);
            }
        };
        for confirm in [KeyCode::Enter, KeyCode::Char(' ')] {
            panel.section = Section::Restart;
            send(
                Event::Key(KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL)),
                &mut panel,
                &mut scene,
                bounds,
            );
            for (code, expected) in [
                (KeyCode::Tab, "7  g  Settings"),
                (KeyCode::Down, "1  d  Home"),
                (KeyCode::BackTab, "7  g  Settings"),
                (KeyCode::Left, "6  r  Service"),
                (KeyCode::Home, "1  d  Home"),
                (KeyCode::End, "7  g  Settings"),
                (KeyCode::Up, "6  r  Service"),
                (KeyCode::Right, "7  g  Settings"),
            ] {
                let mut terminal =
                    Terminal::new(TestBackend::new(bounds.width, bounds.height)).unwrap();
                let mut render = |panel: &Panel, scene: &mut Scene| {
                    scene
                        .draw(&mut terminal, |f, scene| {
                            crate::view::interactive(f, panel, &messages, true, scene);
                        })
                        .unwrap();
                    scene.reconcile();
                    terminal
                        .backend()
                        .buffer()
                        .content
                        .iter()
                        .map(ratatui::buffer::Cell::symbol)
                        .collect::<String>()
                };
                render(&panel, &mut scene);
                send(
                    Event::Key(KeyEvent::new(code, KeyModifiers::NONE)),
                    &mut panel,
                    &mut scene,
                    bounds,
                );
                assert_eq!(panel.section, Section::Restart);
                assert!(render(&panel, &mut scene).contains(&format!("> {expected}")));
            }
            bounds = Rect::new(0, 0, 120, 24);
            send(Event::Resize(120, 24), &mut panel, &mut scene, bounds);
            send(
                Event::Key(KeyEvent::new(confirm, KeyModifiers::NONE)),
                &mut panel,
                &mut scene,
                bounds,
            );
            assert_eq!(panel.section, Section::Settings);
            assert!(!panel.palette);
        }
    }

    #[test]
    fn service_focus_skips_disabled_controls_and_marks_the_actual_target() {
        let mut panel = Panel::live(crate::Institution::default());
        panel.section = Section::Restart;
        if let Mode::Live(state) = &mut panel.mode {
            state.snapshot = Some(crate::Snapshot {
                status: crate::ServerStatus::Stopped,
                ..crate::Snapshot::default()
            });
        }
        let mut scene = Scene::default();
        let messages = Messages::new("en").unwrap();
        let mut terminal = Terminal::new(TestBackend::new(80, 18)).unwrap();
        let mut render = |scene: &mut Scene| {
            scene
                .draw(&mut terminal, |f, scene| {
                    crate::view::interactive(f, &panel, &messages, true, scene);
                })
                .unwrap();
            scene.reconcile();
            terminal
                .backend()
                .buffer()
                .content
                .iter()
                .map(ratatui::buffer::Cell::symbol)
                .collect::<String>()
        };
        let screen = render(&mut scene);
        let pos = screen.find("- Stop").unwrap();
        let disabled = (
            u16::try_from(pos % 80).unwrap(),
            u16::try_from(pos / 80).unwrap(),
        )
            .into();
        scene.press(disabled);
        assert_eq!(scene.release(disabled), None);
        // Backwards from the end: the scroll control first, then only the available commands.
        assert_eq!(scene.focus_next(false), Some(Action::Scroll(true)));
        render(&mut scene);
        for key in ['m', 'i'] {
            assert_eq!(
                scene.focus_next(false),
                Some(Action::Key(KeyCode::Char(key)))
            );
            let shown = render(&mut scene);
            if key == 'm' {
                assert!(shown.contains("> Restart PC [m]"));
            }
            if key == 'i' {
                assert!(shown.contains("> Start [i]"));
            }
        }
        for code in [KeyCode::Enter, KeyCode::Char(' ')] {
            let event = control_input(
                Event::Key(KeyEvent::new(code, KeyModifiers::NONE)),
                &mut scene,
                &mut panel,
                Rect::new(0, 0, 80, 18),
                &mut Actions::default(),
                false,
            );
            assert_eq!(
                event,
                Some(Event::Key(KeyEvent::new(
                    KeyCode::Char('i'),
                    KeyModifiers::NONE
                )))
            );
        }
    }

    #[test]
    fn gallery_skips_busy_and_disabled_for_mouse_and_keyboard() {
        let mut panel = Panel::default();
        let mut scene = Scene::default();
        let messages = Messages::new("en").unwrap();
        let mut terminal = Terminal::new(TestBackend::new(120, 30)).unwrap();
        scene.gallery = true;
        terminal
            .draw(|f| crate::view::interactive(f, &panel, &messages, false, &mut scene))
            .unwrap();
        let screen = terminal.backend().buffer();
        for needle in ["Unavailable", "In progress"] {
            let y = (0..30)
                .find(|y| {
                    (0..120)
                        .map(|x| screen[(x, *y)].symbol())
                        .collect::<String>()
                        .contains(needle)
                })
                .unwrap();
            let line = (0..120)
                .map(|x| screen[(x, y)].symbol())
                .collect::<String>();
            let x = u16::try_from(line.find(needle).unwrap()).unwrap();
            mouse_action(
                mouse(MouseEventKind::Down(MouseButton::Left), x, y),
                &mut scene,
                &mut panel,
                true,
            );
            assert_eq!(
                mouse_action(
                    mouse(MouseEventKind::Up(MouseButton::Left), x, y),
                    &mut scene,
                    &mut panel,
                    true
                ),
                None
            );
        }
        let mut actions = Actions::default();
        let bounds = Rect::new(0, 0, 120, 30);
        for code in [KeyCode::Tab, KeyCode::Char(' ')] {
            control_input(
                Event::Key(KeyEvent::new(code, KeyModifiers::NONE)),
                &mut scene,
                &mut panel,
                bounds,
                &mut actions,
                false,
            );
        }
        assert_eq!(scene.sample, Some(true));
        control_input(
            Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
            &mut scene,
            &mut panel,
            bounds,
            &mut actions,
            false,
        );
        assert!(!scene.gallery && matches!(panel.mode, Mode::Demo));
    }

    #[test]
    fn a_resize_or_a_disappearing_target_cancels_mouse_capture() {
        let mut panel = Panel::default();
        let mut scene = Scene::default();
        let rect = Rect::new(1, 2, 16, 3);
        let action = Action::Section(Section::Settings);
        scene.add(rect, action);
        let mut access = Actions::default();
        scene.press((1, 2).into());
        control_input(
            Event::Resize(80, 24),
            &mut scene,
            &mut panel,
            rect,
            &mut access,
            false,
        );
        assert_eq!(scene.release((1, 2).into()), None);
        scene.press((16, 4).into());
        scene.clear();
        scene.reconcile();
        scene.add(rect, action);
        assert_eq!(scene.release((16, 4).into()), None);
    }
}

#[cfg(test)]
mod recovery_picker {
    use super::{handle_picker, open_picker};
    use crate::{
        CloudOperation, Form, Institution, Messages, Mode, Operation, Panel, Snapshot,
        folder_picker::Picker,
        ui::{Action, Scene},
    };
    use ratatui::{
        Terminal,
        backend::TestBackend,
        crossterm::event::{Event, KeyCode},
    };
    use std::path::Path;

    fn opened(root: &Path, draft: &str) -> (Panel, Picker) {
        let mut panel = Panel::live(Institution::default());
        if let Mode::Live(state) = &mut panel.mode {
            let mut sample = Snapshot::default();
            sample.operations.backup_folder = Some(root.to_owned());
            state.snapshot = Some(sample);
        }
        panel.form = Some(Form::new(Operation::Cloud(CloudOperation::RecoverObject {
            id: "a".repeat(32),
            binding: "original".into(),
            destination: "Library".into(),
            folder: draft.into(),
        })));
        let mut picker = None;
        assert!(open_picker(
            &Event::Key(KeyCode::F(2).into()),
            &mut picker,
            &mut panel
        ));
        (panel, picker.unwrap())
    }

    fn screen(picker: &mut Picker, lang: &str, width: u16, height: u16) -> (String, Scene) {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        let m = Messages::new(lang).unwrap();
        loop {
            picker.poll();
            let mut scene = Scene::default();
            let frame = terminal
                .draw(|f| picker.draw(f, &m, false, &mut scene))
                .unwrap();
            let shown = frame
                .buffer
                .content
                .chunks(usize::from(width))
                .map(|r| {
                    r.iter()
                        .map(ratatui::buffer::Cell::symbol)
                        .collect::<String>()
                })
                .collect::<Vec<_>>()
                .join("\n");
            if !shown.contains(&m.get("folder-loading")) {
                return (shown, scene);
            }
            std::thread::yield_now();
        }
    }

    fn use_folder(picker: &mut Picker) -> Option<String> {
        let code = picker.activate(Action::Field(2))?;
        picker.key(code)
    }

    #[test]
    fn recovery_picker_never_promises_export_or_directory_creation() {
        let tmp = tempfile::tempdir().unwrap();
        let (_, mut picker) = opened(tmp.path(), "");
        for lang in ["en", "pt-BR"] {
            let m = Messages::new(lang).unwrap();
            for (w, h) in [(80, 18), (80, 24), (120, 36)] {
                let (shown, _) = screen(&mut picker, lang, w, h);
                assert!(!shown.contains(&m.get("folder-title")), "{shown}");
                assert!(shown.contains(&m.get("storage-recovery-help")), "{shown}");
                assert!(shown.contains(&m.get("storage-use-folder")), "{shown}");
                assert!(!shown.contains(&m.get("folder-use")));
            }
        }
    }

    #[test]
    fn recovery_picker_requires_a_successful_read_of_the_exact_path() {
        let tmp = tempfile::tempdir().unwrap();
        let (_, mut picker) = opened(tmp.path(), "");
        assert!(use_folder(&mut picker).is_none());
        screen(&mut picker, "en", 80, 18);
        let file = tmp.path().join("existing file");
        std::fs::write(&file, b"keep").unwrap();
        for path in [file.clone(), tmp.path().join("missing")] {
            picker.activate(Action::Field(1));
            picker.paste(path.to_str().unwrap());
            assert!(use_folder(&mut picker).is_none());
            picker.activate(Action::Field(1));
            picker.key(KeyCode::Enter);
            let (shown, mut scene) = screen(&mut picker, "en", 80, 18);
            assert!(
                shown.contains(
                    &Messages::new("en")
                        .unwrap()
                        .get("storage-folder-unavailable")
                ),
                "{shown}"
            );
            scene.press((40, 16).into());
            assert_eq!(scene.release((40, 16).into()), None);
            assert!(use_folder(&mut picker).is_none());
        }
        assert!(!tmp.path().join("missing").exists());
        assert_eq!(std::fs::read(file).unwrap(), b"keep");
    }

    #[test]
    fn recovery_picker_rejects_stale_input_and_returns_the_opened_unicode_folder_for_review() {
        let tmp = tempfile::tempdir().unwrap();
        let chosen = tmp.path().join("São José 東京");
        std::fs::create_dir(&chosen).unwrap();
        let (mut panel, mut picker) = opened(tmp.path(), "");
        screen(&mut picker, "en", 80, 18);
        for bad in ["one\r\ntwo".to_owned(), "é".repeat(513)] {
            picker.activate(Action::Field(1));
            picker.paste(tmp.path().to_str().unwrap());
            picker.paste(&bad);
            assert!(use_folder(&mut picker).is_none());
            assert!(screen(&mut picker, "en", 80, 18).0.contains("512"));
        }
        picker.activate(Action::Field(1));
        picker.paste(&format!("\"{}\"", chosen.display()));
        picker.key(KeyCode::Enter);
        screen(&mut picker, "pt-BR", 80, 18);
        let mut picker = Some(picker);
        let mut scene = Scene::default();
        for code in [KeyCode::Tab, KeyCode::Tab, KeyCode::Enter] {
            handle_picker(
                &Event::Key(code.into()),
                &mut picker,
                &mut panel,
                &mut scene,
            );
        }
        assert!(picker.is_none());
        let form = panel.form.as_ref().unwrap();
        assert!(form.confirming());
        assert_eq!(Path::new(&form.values[0]), chosen);
        assert!(panel.diagnostics.requested.is_none());
    }

    #[test]
    fn recovery_picker_opens_a_child_before_allowing_it_as_the_destination() {
        let root = tempfile::tempdir().unwrap();
        let child = root.path().join("Série 1");
        std::fs::create_dir(&child).unwrap();
        let (_, mut picker) = opened(root.path(), "");
        screen(&mut picker, "en", 80, 18);
        let key = picker.activate(Action::PickerEntry(0)).unwrap();
        assert!(picker.key(key).is_none());
        assert!(use_folder(&mut picker).is_none());
        assert_eq!(use_after_read(&mut picker).as_deref(), child.to_str());
    }

    #[test]
    fn recovery_picker_drops_late_reads_and_accepts_quoted_key_events() {
        let root = tempfile::tempdir().unwrap();
        let (_, mut picker) = opened(root.path(), "");
        picker.activate(Action::Field(1));
        picker.paste("one\ntwo");
        picker.poll();
        assert!(use_folder(&mut picker).is_none());
        picker.activate(Action::Field(1));
        for c in format!("\"{}\"", root.path().display()).chars() {
            picker.key(KeyCode::Char(c));
        }
        picker.key(KeyCode::Enter);
        assert_eq!(use_after_read(&mut picker).as_deref(), root.path().to_str());
        picker.activate(Action::Field(1));
        picker.paste(&"a".repeat(512));
        picker.key(KeyCode::Char('b'));
        picker.key(KeyCode::Enter);
        assert!(use_folder(&mut picker).is_none());
        assert!(screen(&mut picker, "en", 80, 18).0.contains("512"));
    }

    #[test]
    fn recovery_picker_reopens_the_draft_and_cancel_preserves_review() {
        let tmp = tempfile::tempdir().unwrap();
        let draft = tmp.path().join("Draft");
        std::fs::create_dir(&draft).unwrap();
        let (mut panel, mut picker) = opened(tmp.path(), draft.to_str().unwrap());
        assert_eq!(use_after_read(&mut picker).as_deref(), draft.to_str());
        panel.form.as_mut().unwrap().field = 1;
        let mut active = None;
        open_picker(&Event::Key(KeyCode::F(2).into()), &mut active, &mut panel);
        handle_picker(
            &Event::Key(KeyCode::Esc.into()),
            &mut active,
            &mut panel,
            &mut Scene::default(),
        );
        let form = panel.form.as_ref().unwrap();
        assert!(form.confirming() && active.is_none());
        assert_eq!(Path::new(&form.values[0]), draft);
        assert!(panel.diagnostics.requested.is_none());
    }

    fn use_after_read(picker: &mut Picker) -> Option<String> {
        screen(picker, "en", 80, 18);
        use_folder(picker)
    }
}
