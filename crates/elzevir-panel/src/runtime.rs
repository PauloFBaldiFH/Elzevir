// SPDX-License-Identifier: GPL-3.0-or-later
//! Interactive terminal boundary. The demo never opens institution data.

use crate::{
    Institution, Messages, Mode, ObservationRequest, Panel, PanelError, Snapshot,
    explorer::{Explorer, Outcome, Purpose},
    worker::Worker,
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
    let mut messages = prepare(language)?;
    terminal(&mut messages, ascii, Panel::default(), None, || false)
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
    run_live_until(language, ascii, institution, None, source, || false)
}

/// Runs the connected session until the operator leaves or `stopping` answers true.
/// `backup` is a file to show in the restore form; nothing about it runs by itself.
///
/// # Errors
/// Reports failures initializing the terminal, messages or observation worker.
pub fn run_live_until(
    language: &str,
    ascii: bool,
    institution: Institution,
    backup: Option<&str>,
    source: impl FnMut(ObservationRequest) -> Snapshot + Send + 'static,
    stopping: impl Fn() -> bool,
) -> Result<(), PanelError> {
    let mut messages = prepare(language)?;
    let worker = Worker::start(source)?;
    let mut panel = Panel::live(institution);
    if let Some(path) = backup {
        panel.open_backup(path);
    }
    terminal(&mut messages, ascii, panel, Some(&worker), stopping)
}

/// Checks and applies the backup chosen on a new installation.
pub type RestoreSource = Box<dyn FnMut(ObservationRequest) -> Snapshot + Send>;

/// Opens the installation overview without network access or work on an existing library.
///
/// `restore` serves only an empty destination, and `restored` ends the view once the library
/// exists. `backup` is a file to show in the restore form. Returns the explicit action chosen by the operator, or None on exit.
///
/// # Errors
/// Reports terminal or localization failures.
pub fn inspect_installation(
    language: &str,
    ascii: bool,
    inspection: crate::Inspection,
    backup: Option<&str>,
    restore: Option<RestoreSource>,
    restored: impl Fn() -> bool,
) -> Result<Option<crate::InspectionAction>, PanelError> {
    let mut messages = prepare(language)?;
    let worker = restore.map(Worker::start).transpose()?;
    let mut panel = Panel::live(Institution::default());
    panel.inspection = Some(inspection);
    if let Some(path) = backup {
        panel.open_backup(path);
    }
    with_terminal(|terminal| {
        interact(
            terminal,
            &mut messages,
            ascii,
            &mut panel,
            worker.as_ref(),
            restored,
        )
    })?;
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
    messages: &mut Messages,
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
        if let Some(institution) = &snapshot.operations.reread_institution {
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
        crate::restore_view::resume_check(panel);
        // Only now is the last answer known, and no typing is lost before the window is back.
        crate::google_view::follow(panel);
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

/// Whether the restore form is open and still has no file.
fn asks_for_a_backup(panel: &Panel) -> bool {
    panel.form.as_ref().is_some_and(|form| {
        matches!(form.operation, crate::Operation::Restore { .. })
            && form.values.first().is_some_and(String::is_empty)
    })
}

/// Opens the explorer that a form is, reads its folders and closes it with the form.
/// `asked` says whether the form of the previous turn already asked for a backup file.
fn poll_explorer(panel: &mut Panel, explorer: &mut Option<Explorer>, asked: &mut bool) {
    let asking = asks_for_a_backup(panel);
    if asking && !*asked && explorer.is_none() {
        // Choosing is all there is to do in an empty form, so the list comes first.
        *explorer = Explorer::choose(panel, Purpose::Archive, None);
    }
    *asked = asking;
    if Explorer::active(panel) {
        if explorer.is_none() {
            *explorer = Explorer::start(panel);
        }
    } else if panel.form.is_none() || explorer.as_ref().is_some_and(|e| !e.fills_field()) {
        *explorer = None;
    }
    if let Some(explorer) = explorer {
        explorer.poll();
    }
}

fn account_dialog(
    panel: &mut Panel,
    terminal: &mut ratatui::DefaultTerminal,
    messages: &Messages,
    ascii: bool,
) -> io::Result<()> {
    if std::mem::take(&mut panel.diagnostics.account_requested)
        && let Some(account) =
            crate::setup::administrator(terminal, messages, ascii, panel.password_rule())?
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
    messages: &mut Messages,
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
    let mut explorer: Option<Explorer> = None;
    let mut observed_at: Option<Instant> = None;
    let mut action_sequence = None;
    let mut path_probe = crate::restore_paths::Probe::default();
    let mut asked = false;
    let mut last_tick = Instant::now();
    while !panel.quit && !stopping() {
        if let Some(worker) = worker {
            observe(panel, worker, &mut observed_at, &mut action_sequence);
        }
        messages.follow(panel);
        poll_explorer(panel, &mut explorer, &mut asked);
        access.poll(panel);
        if path_probe.poll(panel.form.as_mut()) {
            panel.submit_form();
        }
        let layer = (
            terminal.size()?,
            panel.section,
            panel.form.as_ref().map(|f| f.operation.key()),
            panel.palette,
            transfer.is_some(),
            scene.gallery,
            (panel.backups.page, panel.cloud_tab),
            explorer.is_some(),
        );
        if input_layer != Some(layer) {
            scene.reset_input();
            input_layer = Some(layer);
        }
        let drawn = scene
            .draw(&mut terminal, |frame, scene| {
                if let Some(editor) = &explorer
                    && !crate::view::too_small(frame.area().width, frame.area().height)
                {
                    editor.draw(frame, panel, messages, scene);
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
            if crate::view::too_small(size.width, size.height) {
                panel.handle(&input, size.width, size.height);
                continue;
            }
            if let Some(editor) = &mut explorer {
                editor.input(&input, &mut scene, panel, &mut access);
                if let Some(outcome) = editor.take_outcome() {
                    explorer = None;
                    fill_field(panel, outcome);
                }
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
            if !open_explorer(&input, &mut explorer, panel)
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
        input if panel.busy(&input) => return None,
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
                    if let Some(form) = &panel.form {
                        let value = form.values.get(form.field).map_or("", String::as_str);
                        scene.follow_field(form.field, value);
                    }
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

/// Takes the operator's choice back to the form that asked for it.
fn fill_field(panel: &mut Panel, outcome: Outcome) {
    let mut path = match outcome {
        Outcome::Cancelled => {
            // Without a file there is nothing to go back to in the restore form.
            if asks_for_a_backup(panel) {
                panel.form = None;
            }
            return;
        }
        Outcome::Cloud => {
            panel.form = None;
            // Files of rclone plans are listed on their own page.
            let plans = panel
                .cloud_view()
                .is_some_and(|view| !view.plans.is_empty());
            let folder = crate::backup_center::sample(panel)
                .is_some_and(|s| s.operations.object_destination.is_some());
            panel.backups.page = if plans && !folder {
                crate::BackupPage::Connections
            } else {
                crate::BackupPage::Cloud
            };
            panel.backups.offset = 0;
            panel.cloud_tab = 2;
            panel.scroll = 0;
            return;
        }
        Outcome::Chosen(path) => path,
    };
    let Some(form) = &mut panel.form else { return };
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
    form.check_when_readable = form.field == 0
        && matches!(form.operation, crate::Operation::Restore { .. })
        && crate::BackupFormat::from_path(std::path::Path::new(&path))
            == crate::BackupFormat::Zstandard;
    if let Some(value) = form.values.get_mut(form.field) {
        *value = path;
        form.field += 1;
    }
}

/// F2 chooses the current field. A restore also has F3 for the backup and F4 for its key.
fn open_explorer(input: &Event, explorer: &mut Option<Explorer>, panel: &mut Panel) -> bool {
    let Event::Key(key) = input else { return false };
    if key.kind != event::KeyEventKind::Press || !matches!(key.code, event::KeyCode::F(2..=4)) {
        return false;
    }
    let Some(form) = &mut panel.form else {
        return false;
    };
    let restore = matches!(form.operation, crate::Operation::Restore { .. });
    match (&form.operation, key.code) {
        (crate::Operation::Restore { .. }, event::KeyCode::F(3)) => form.field = 0,
        (crate::Operation::Restore { .. }, event::KeyCode::F(4)) => {
            if form.field_count() < 2 || form.restores_protected() {
                return true;
            }
            form.field = 1;
        }
        (crate::Operation::ExportLatest { .. }, event::KeyCode::F(2)) => {
            form.field = form.values.len().saturating_sub(1);
        }
        (
            crate::Operation::Restore { .. }
            | crate::Operation::Cloud(crate::CloudOperation::RecoverObject { .. }),
            event::KeyCode::F(2),
        ) => {}
        _ => return false,
    }
    let draft = |index| {
        form.values
            .get(index)
            .filter(|path: &&String| !path.is_empty())
            .cloned()
    };
    let (purpose, draft) = if matches!(form.operation, crate::Operation::ExportLatest { .. }) {
        (Purpose::Folder, None)
    } else if !restore {
        // The recovery keeps both its draft and its confirmation step on Esc.
        (Purpose::Folder, draft(0))
    } else if form.field == 0 {
        (Purpose::Archive, draft(0))
    } else if form.field < form.field_count() && !form.restores_protected() {
        // The key usually sits beside the archive.
        let beside = || {
            let archive = draft(0)?;
            let folder = std::path::Path::new(&archive).parent()?;
            folder.to_str().map(str::to_owned)
        };
        (Purpose::Key, draft(1).or_else(beside))
    } else {
        return true;
    };
    *explorer = Explorer::choose(panel, purpose, draft.as_deref());
    true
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
mod field_explorer {
    use super::{fill_field, open_explorer};
    use crate::{
        CloudOperation, Form, Institution, Messages, Mode, Operation, Panel, Snapshot,
        access_actions::Actions,
        explorer::{Explorer, Outcome},
        ui::{Action, Scene},
    };
    use ratatui::{
        Terminal,
        backend::TestBackend,
        crossterm::event::{Event, KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind},
        layout::Position,
        text::Line,
    };
    use std::path::Path;

    fn recovery(draft: &str) -> Operation {
        Operation::Cloud(CloudOperation::RecoverObject {
            id: "a".repeat(32),
            binding: "original".into(),
            destination: "Library".into(),
            folder: draft.into(),
        })
    }

    fn restore(input: &str, key: &str) -> Operation {
        Operation::Restore {
            input: input.into(),
            key: key.into(),
        }
    }

    fn opened(root: &Path, operation: Operation) -> (Panel, Explorer) {
        let mut panel = Panel::live(Institution::default());
        if let Mode::Live(state) = &mut panel.mode {
            let mut sample = Snapshot::default();
            sample.operations.backup_folder = Some(root.to_owned());
            state.snapshot = Some(sample);
        }
        panel.form = Some(Form::new(operation));
        let explorer = open(&mut panel, 2).unwrap();
        (panel, explorer)
    }

    #[test]
    fn a_file_opened_from_the_desktop_waits_in_the_restore_form() {
        let mut panel = Panel::live(Institution::default());
        panel.open_backup("/media/pen drive/library.elzevir.zst");
        assert_eq!(panel.section, crate::Section::Backup);
        assert!(matches!(
            panel.form.as_ref().map(|form| &form.operation),
            Some(Operation::Restore { input, key })
                if input == "/media/pen drive/library.elzevir.zst" && key.is_empty()
        ));
        assert!(!panel.diagnostics.pending);
    }

    #[test]
    fn choosing_a_backup_starts_in_the_list_and_checks_the_file_that_was_picked() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("library.elzevir.zst");
        std::fs::write(&file, b"x").unwrap();
        let path = file.to_str().unwrap().to_owned();
        let (mut panel, _) = opened(root.path(), restore("", ""));
        let (mut explorer, mut asked) = (None, false);
        super::poll_explorer(&mut panel, &mut explorer, &mut asked);
        assert!(explorer.is_some(), "the list is the first step");
        // Leaving the list without a file leaves nothing open behind it.
        explorer = None;
        fill_field(&mut panel, Outcome::Cancelled);
        assert!(panel.form.is_none());
        super::poll_explorer(&mut panel, &mut explorer, &mut asked);
        assert!(explorer.is_none());

        let checked = |panel: &mut Panel| {
            let mut probe = crate::restore_paths::Probe::default();
            for _ in 0..200 {
                if probe.poll(panel.form.as_mut()) {
                    panel.submit_form();
                    break;
                }
                if panel
                    .form
                    .as_ref()
                    .is_some_and(|f| f.checks[0].status(&f.values[0]) == "restore-readable")
                {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            panel.diagnostics.requested.take()
        };
        panel.form = Some(Form::new(restore("", "")));
        super::poll_explorer(&mut panel, &mut explorer, &mut asked);
        assert!(explorer.is_some());
        fill_field(&mut panel, Outcome::Chosen(path.clone()));
        assert_eq!(
            checked(&mut panel),
            Some(crate::ObservationRequest::Operate(restore(&path, "")))
        );
        // A file that came from the desktop still waits for the button.
        panel.diagnostics.pending = false;
        panel.form = Some(Form::new(restore(&path, "")));
        assert_eq!(checked(&mut panel), None);
        assert!(panel.form.is_some());
    }

    #[test]
    fn tab_goes_on_from_the_field_the_operator_is_in() {
        let mut panel = Panel::live(Institution::default());
        panel.form = Some(Form::new(Operation::Cloud(CloudOperation::configure(
            "webdav", None,
        ))));
        let m = Messages::new("en").unwrap();
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        let mut scene = Scene::default();
        let mut draw = |panel: &Panel, scene: &mut Scene| {
            terminal
                .draw(|frame| crate::view::interactive(frame, panel, &m, false, scene))
                .unwrap();
        };
        draw(&panel, &mut scene);
        // Choosing the service asks its own fields, and goes on to the first of them.
        panel.form.as_mut().unwrap().choose(0, "s3");
        assert_eq!(panel.form.as_ref().unwrap().labels[1], "s3-url");
        draw(&panel, &mut scene);
        let tab = |panel: &mut Panel, scene: &mut Scene, code| {
            super::control_input(
                Event::Key(code),
                scene,
                panel,
                ratatui::layout::Rect::new(0, 0, 80, 24),
                &mut Actions::default(),
                false,
            );
            panel.form.as_ref().unwrap().field
        };
        assert_eq!(tab(&mut panel, &mut scene, KeyCode::Tab.into()), 2);
        // A click on another field is where the next Tab starts.
        panel.form.as_mut().unwrap().field = 4;
        assert_eq!(tab(&mut panel, &mut scene, KeyCode::Tab.into()), 5);
        assert_eq!(tab(&mut panel, &mut scene, KeyCode::BackTab.into()), 4);
    }

    fn open(panel: &mut Panel, key: u8) -> Option<Explorer> {
        let mut explorer = None;
        assert!(open_explorer(
            &Event::Key(KeyCode::F(key).into()),
            &mut explorer,
            panel
        ));
        explorer
    }

    fn screen(
        panel: &Panel,
        explorer: &mut Explorer,
        lang: &str,
        (width, height): (u16, u16),
    ) -> (String, Scene) {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        let m = Messages::new(lang).unwrap();
        loop {
            explorer.poll();
            let mut scene = Scene::default();
            let frame = terminal
                .draw(|f| explorer.draw(f, panel, &m, &mut scene))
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
            if !shown.contains(&m.get("folder-loading")) && !explorer.is_finding_places() {
                return (shown, scene);
            }
            std::thread::yield_now();
        }
    }

    fn send(panel: &mut Panel, explorer: &mut Explorer, event: &Event) -> Option<Outcome> {
        explorer.input(event, &mut Scene::default(), panel, &mut Actions::default());
        explorer.take_outcome()
    }

    fn key(panel: &mut Panel, explorer: &mut Explorer, code: KeyCode) -> Option<Outcome> {
        send(panel, explorer, &Event::Key(code.into()))
    }

    fn paste(panel: &mut Panel, explorer: &mut Explorer, value: &str) {
        assert_eq!(send(panel, explorer, &Event::Paste(value.into())), None);
    }

    /// The control under the first place where `label` is written.
    fn target(scene: &mut Scene, shown: &str, label: &str) -> Option<Action> {
        let (y, before) = shown
            .lines()
            .enumerate()
            .find_map(|(y, line)| line.split_once(label).map(|(before, _)| (y, before)))
            .unwrap_or_else(|| panic!("{label}\n{shown}"));
        let point = Position::new(
            u16::try_from(Line::from(before).width()).unwrap(),
            u16::try_from(y).unwrap(),
        );
        scene.press(point);
        scene.release(point)
    }

    /// Reads the folder and clicks the button that uses it.
    fn use_shown(panel: &mut Panel, explorer: &mut Explorer) -> Option<String> {
        let (shown, mut scene) = screen(panel, explorer, "en", (80, 18));
        click_use(panel, explorer, &shown, &mut scene)
    }

    fn click_use(
        panel: &mut Panel,
        explorer: &mut Explorer,
        shown: &str,
        scene: &mut Scene,
    ) -> Option<String> {
        let label = ["Use this folder", "Use this file"]
            .into_iter()
            .find(|label| shown.contains(label))
            .unwrap();
        target(scene, shown, label)?;
        let (y, before) = shown
            .lines()
            .enumerate()
            .find_map(|(y, line)| line.split_once(label).map(|(before, _)| (y, before)))
            .unwrap();
        let at = |kind| {
            Event::Mouse(MouseEvent {
                kind,
                column: u16::try_from(Line::from(before).width()).unwrap(),
                row: u16::try_from(y).unwrap(),
                modifiers: KeyModifiers::NONE,
            })
        };
        for kind in [
            MouseEventKind::Down(MouseButton::Left),
            MouseEventKind::Up(MouseButton::Left),
        ] {
            explorer.input(&at(kind), scene, panel, &mut Actions::default());
        }
        match explorer.take_outcome() {
            Some(Outcome::Chosen(path)) => Some(path),
            other => {
                assert_eq!(other, None);
                None
            }
        }
    }

    #[test]
    fn a_recovery_never_promises_to_create_the_folder_by_itself() {
        let tmp = tempfile::tempdir().unwrap();
        let (panel, mut explorer) = opened(tmp.path(), recovery(""));
        for lang in ["en", "pt-BR"] {
            let m = Messages::new(lang).unwrap();
            for size in [(80, 18), (80, 24), (120, 36)] {
                let (shown, _) = screen(&panel, &mut explorer, lang, size);
                assert!(shown.contains(&m.get("mb-title-folder")), "{shown}");
                assert!(shown.contains(&m.get("storage-recovery-help")), "{shown}");
                assert!(shown.contains(&m.get("storage-use-folder")), "{shown}");
                assert!(!shown.contains(&m.get("mb-file-name")), "{shown}");
            }
        }
    }

    #[test]
    fn a_recovery_requires_a_successful_read_of_the_exact_path() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut panel, mut explorer) = opened(tmp.path(), recovery(""));
        let file = tmp.path().join("existing file");
        std::fs::write(&file, b"keep").unwrap();
        assert_eq!(
            use_shown(&mut panel, &mut explorer).as_deref(),
            tmp.path().to_str()
        );
        for path in [file.clone(), tmp.path().join("missing")] {
            paste(&mut panel, &mut explorer, path.to_str().unwrap());
            assert_eq!(use_shown(&mut panel, &mut explorer), None);
            assert_eq!(key(&mut panel, &mut explorer, KeyCode::Enter), None);
            let (shown, mut scene) = screen(&panel, &mut explorer, "en", (80, 18));
            let error = Messages::new("en").unwrap().get("folder-error");
            assert!(shown.contains(&error), "{shown}");
            assert_eq!(
                click_use(&mut panel, &mut explorer, &shown, &mut scene),
                None
            );
        }
        assert!(!tmp.path().join("missing").exists());
        assert_eq!(std::fs::read(file).unwrap(), b"keep");
    }

    #[test]
    fn a_recovery_rejects_stale_input_and_returns_the_opened_unicode_folder_for_review() {
        let tmp = tempfile::tempdir().unwrap();
        let chosen = tmp.path().join("São José 東京");
        std::fs::create_dir(&chosen).unwrap();
        let (mut panel, mut explorer) = opened(tmp.path(), recovery(""));
        screen(&panel, &mut explorer, "en", (80, 18));
        for bad in ["one\r\ntwo".to_owned(), "é".repeat(513)] {
            paste(&mut panel, &mut explorer, tmp.path().to_str().unwrap());
            paste(&mut panel, &mut explorer, &bad);
            assert_eq!(use_shown(&mut panel, &mut explorer), None);
            let (shown, _) = screen(&panel, &mut explorer, "en", (80, 18));
            assert!(shown.contains("512"), "{shown}");
        }
        paste(
            &mut panel,
            &mut explorer,
            &format!("\"{}\"", chosen.display()),
        );
        key(&mut panel, &mut explorer, KeyCode::Enter);
        let path = use_shown(&mut panel, &mut explorer).unwrap();
        fill_field(&mut panel, Outcome::Chosen(path));
        let form = panel.form.as_ref().unwrap();
        assert!(form.confirming());
        assert_eq!(Path::new(&form.values[0]), chosen);
        assert!(panel.diagnostics.requested.is_none());
    }

    #[test]
    fn a_recovery_opens_a_child_before_allowing_it_as_the_destination() {
        let root = tempfile::tempdir().unwrap();
        let child = root.path().join("Série 1");
        std::fs::create_dir(&child).unwrap();
        let (mut panel, mut explorer) = opened(root.path(), recovery(""));
        screen(&panel, &mut explorer, "en", (80, 18));
        // The arrows only choose. Enter opens, and the folder is read before it can be used.
        key(&mut panel, &mut explorer, KeyCode::Down);
        assert_eq!(key(&mut panel, &mut explorer, KeyCode::Enter), None);
        assert_eq!(
            use_shown(&mut panel, &mut explorer).as_deref(),
            child.to_str()
        );
        key(&mut panel, &mut explorer, KeyCode::Backspace);
        assert_eq!(
            use_shown(&mut panel, &mut explorer).as_deref(),
            root.path().to_str()
        );
    }

    #[test]
    fn a_recovery_accepts_quoted_key_events_and_refuses_what_overflows() {
        let root = tempfile::tempdir().unwrap();
        let (mut panel, mut explorer) = opened(root.path(), recovery(""));
        screen(&panel, &mut explorer, "en", (80, 18));
        paste(&mut panel, &mut explorer, "one\ntwo");
        assert_eq!(use_shown(&mut panel, &mut explorer), None);
        key(&mut panel, &mut explorer, KeyCode::Esc);
        paste(&mut panel, &mut explorer, "x");
        key(&mut panel, &mut explorer, KeyCode::Backspace);
        for c in format!("\"{}\"", root.path().display()).chars() {
            key(&mut panel, &mut explorer, KeyCode::Char(c));
        }
        key(&mut panel, &mut explorer, KeyCode::Enter);
        assert_eq!(
            use_shown(&mut panel, &mut explorer).as_deref(),
            root.path().to_str()
        );
        paste(&mut panel, &mut explorer, &"a".repeat(512));
        key(&mut panel, &mut explorer, KeyCode::Char('b'));
        key(&mut panel, &mut explorer, KeyCode::Enter);
        assert_eq!(use_shown(&mut panel, &mut explorer), None);
        let (shown, _) = screen(&panel, &mut explorer, "en", (80, 18));
        assert!(shown.contains("512"), "{shown}");
    }

    #[test]
    fn a_recovery_reopens_the_draft_and_cancel_preserves_the_review() {
        let tmp = tempfile::tempdir().unwrap();
        let draft = tmp.path().join("Draft");
        std::fs::create_dir(&draft).unwrap();
        let (mut panel, mut explorer) = opened(tmp.path(), recovery(draft.to_str().unwrap()));
        assert_eq!(
            use_shown(&mut panel, &mut explorer).as_deref(),
            draft.to_str()
        );
        panel.form.as_mut().unwrap().field = 1;
        let mut explorer = open(&mut panel, 2).unwrap();
        screen(&panel, &mut explorer, "en", (80, 18));
        let outcome = key(&mut panel, &mut explorer, KeyCode::Esc).unwrap();
        assert_eq!(outcome, Outcome::Cancelled);
        fill_field(&mut panel, outcome);
        let form = panel.form.as_ref().unwrap();
        assert!(form.confirming());
        assert_eq!(Path::new(&form.values[0]), draft);
        assert!(panel.diagnostics.requested.is_none());
    }

    #[test]
    fn a_backup_is_chosen_from_the_newest_and_other_files_only_on_request() {
        let root = tempfile::tempdir().unwrap();
        let file = |name: &str, age: u64| {
            let path = root.path().join(name);
            std::fs::write(&path, b"x").unwrap();
            let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_800_000_000 - age);
            std::fs::File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(at)
                .unwrap();
        };
        file("a-old.elzevir.zst", 90_000);
        file("z-new.ZST", 0);
        file("legacy.age", 180_000);
        file("notes.txt", 0);
        for (lang, all) in [("en", "Show all"), ("pt-BR", "Mostrar tudo")] {
            let (mut panel, mut explorer) = opened(root.path(), restore("", ""));
            let (shown, mut scene) = screen(&panel, &mut explorer, lang, (80, 24));
            let at = |name| {
                shown
                    .find(name)
                    .unwrap_or_else(|| panic!("{name}\n{shown}"))
            };
            assert!(at("z-new.ZST") < at("a-old.elzevir.zst"));
            assert!(at("a-old.elzevir.zst") < at("legacy.age"));
            assert!(!shown.contains("notes.txt"), "{shown}");
            assert!(target(&mut scene, &shown, all).is_some());
            // Down, Enter: the newest backup fills the form, and nothing runs.
            key(&mut panel, &mut explorer, KeyCode::Down);
            let outcome = key(&mut panel, &mut explorer, KeyCode::Enter).unwrap();
            assert_eq!(
                outcome,
                Outcome::Chosen(root.path().join("z-new.ZST").to_str().unwrap().to_owned())
            );
            fill_field(&mut panel, outcome);
            assert!(panel.form.is_some() && panel.diagnostics.requested.is_none());
        }
    }

    #[test]
    fn a_pasted_file_is_found_even_when_the_filter_would_hide_it() {
        let root = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let file = other.path().join("Cópia de março.bak");
        std::fs::write(&file, b"x").unwrap();
        let (mut panel, mut explorer) = opened(root.path(), restore("", ""));
        screen(&panel, &mut explorer, "en", (80, 18));
        assert_eq!(use_shown(&mut panel, &mut explorer), None);
        paste(
            &mut panel,
            &mut explorer,
            &format!("\"{}\"", file.display()),
        );
        key(&mut panel, &mut explorer, KeyCode::Enter);
        assert_eq!(
            use_shown(&mut panel, &mut explorer).as_deref(),
            file.to_str()
        );
    }

    #[test]
    fn the_key_is_looked_for_beside_the_archive_and_shows_every_file() {
        let backups = tempfile::tempdir().unwrap();
        let external = tempfile::tempdir().unwrap();
        let archive = external.path().join("library.age");
        std::fs::write(&archive, b"x").unwrap();
        std::fs::write(external.path().join("exported.key"), b"x").unwrap();
        let (mut panel, _) = opened(backups.path(), restore(archive.to_str().unwrap(), ""));
        let mut explorer = open(&mut panel, 4).unwrap();
        let (shown, _) = screen(&panel, &mut explorer, "en", (80, 24));
        assert!(shown.contains("exported.key"), "{shown}");
        assert!(!shown.contains("In the cloud"), "{shown}");
        assert_eq!(panel.form.as_ref().unwrap().field, 1);
    }

    #[test]
    fn a_new_installation_offers_neither_a_backup_folder_nor_the_cloud() {
        let root = tempfile::tempdir().unwrap();
        let (mut panel, mut explorer) = opened(root.path(), restore("", ""));
        let cloud = Messages::new("en").unwrap().get("restore-cloud");
        for size in [(80, 18), (160, 45)] {
            let (shown, _) = screen(&panel, &mut explorer, "en", size);
            assert!(shown.contains(&cloud), "{shown}");
        }
        panel.inspection = Some(crate::Inspection {
            issue: crate::InstallationIssue::New,
            location: String::new(),
            running: false,
            managed: false,
            administrator: None,
        });
        let mut explorer = open(&mut panel, 2).unwrap();
        for size in [(80, 18), (160, 45)] {
            let (shown, _) = screen(&panel, &mut explorer, "en", size);
            assert!(!shown.contains(&cloud), "{shown}");
        }
        let (shown, _) = screen(&panel, &mut explorer, "en", (160, 45));
        assert!(shown.contains("Home folder"), "{shown}");
        assert!(!shown.lines().any(|l| l.trim() == "Backups"), "{shown}");
    }
}
