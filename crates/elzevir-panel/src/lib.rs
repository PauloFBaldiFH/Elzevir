// SPDX-License-Identifier: GPL-3.0-or-later
//! Terminal administration interface.

/// Maximum size of an archive stored as verified `WebDAV` parts.
pub const WEBDAV_LIMIT: u64 = 8 * 1024 * 1024 * 1024;

mod access_actions;
mod access_center;
mod addresses;
mod backup_center;
mod backup_options;
mod explorer;
mod google_view;
mod schedule_view;
mod webdav_view;
pub use backup_center::{BackupCenter, BackupPage};
mod cloud;
mod cloud_folder;
mod cloud_view;
mod dashboard;
pub use backup_options::{BackupOptions, BackupProfile, BackupScope};
pub use cloud::{
    CloudConnection, CloudOperation, CloudPlan, CloudQuestion, CloudTarget, CloudView,
    GOOGLE_KEY_PAGE, RemoteCommand, RemotePage,
};
mod diagnostic_view;
mod diagnostics;
mod live;
mod messages;
mod network_view;
mod operation_view;
mod operations;
mod overview;
mod port;
mod provider_picker;
mod publication;
pub use port::{MIN_PORT, PortForm, PortStep, Refusal, choose_port};
pub use publication::{
    Publication, PublicationAction, PublicationDraft, PublicationPhase, PublicationProblem,
    PublicationRoute, TunnelCode,
};
mod entry_labels;
mod inspection;
mod restore_paths;
mod restore_view;
mod runtime;
mod sections;
mod service_view;
mod settings_view;
mod setup;
pub use inspection::{Inspection, InspectionAction, InstallationIssue};
pub use setup::{
    PasswordRule, Setup, SetupDestination, SetupLoanRule, SetupOutcome, SetupProfile, setup,
    setup_at, setup_complete, setup_with_login,
};
mod transfer;
mod ui;
mod update_view;
mod view;
mod weekdays;
mod worker;
mod zone_view;

pub use addresses::{AddressBook, StaffAccess};
pub use diagnostics::{
    AccountPassword, CheckResult, DiagnosticAction, Diagnostics, ExportState, LogEntry, LogEvent,
    LogFeed, LogState, ObservationRequest,
};
pub use live::{
    Component, Details, Host, Institution, LiveState, Mode, ServerStatus, Snapshot, Storage,
};
pub use messages::Messages;
pub use network_view::reach as network_reach;
pub use operations::{
    BackupArtifact, BackupFormat, COPY_PASSWORD_LENGTH, DailyRun, FailedBackup, Form, Job,
    LocalBackup, Operation, Operations, PlanAttempt, ProgramState, RestoreReview, ServerAction,
    UpdateStep, WebdavAttempt, WebdavRecovery,
};
pub use runtime::{RestoreSource, inspect_installation, run, run_live, run_live_until};
pub use view::draw;
pub use weekdays::{InvalidWeekdays, Weekdays};

use ratatui::crossterm::event::{
    Event, KeyCode, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind,
};

/// A failure loading messages or operating the terminal.
#[derive(Debug, thiserror::Error)]
pub enum PanelError {
    /// Invalid or unsupported embedded translations.
    #[error("panel messages: {0}")]
    Messages(String),
    /// The terminal could not be opened, read, drawn or restored.
    #[error("panel terminal: {0}")]
    Terminal(#[from] std::io::Error),
}

/// The seven administration sections, shared by keyboard, mouse and rendering.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Section {
    /// Service overview.
    #[default]
    Dashboard,
    /// Health checks and logs.
    Diagnostics,
    /// Public and local addresses.
    Addresses,
    /// Backups and schedules.
    Backup,
    /// Release management.
    Updates,
    /// Service and machine restart.
    Restart,
    /// Institution preferences and initial setup.
    Settings,
}

impl Section {
    /// Navigation order.
    pub const ALL: [Self; 7] = [
        Self::Dashboard,
        Self::Diagnostics,
        Self::Addresses,
        Self::Backup,
        Self::Updates,
        Self::Restart,
        Self::Settings,
    ];

    /// Fluent message key for this section.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Dashboard => "tab-overview",
            Self::Diagnostics => "tab-health",
            Self::Addresses => "tab-access",
            Self::Backup => "tab-backup",
            Self::Updates => "tab-updates",
            Self::Restart => "tab-restart",
            Self::Settings => "tab-settings",
        }
    }

    /// Direct keyboard shortcut, identical in each language.
    #[must_use]
    pub const fn shortcut(self) -> char {
        match self {
            Self::Dashboard => 'd',
            Self::Diagnostics => 'x',
            Self::Addresses => 'a',
            Self::Backup => 'b',
            Self::Updates => 'u',
            Self::Restart => 'r',
            Self::Settings => 'g',
        }
    }

    fn from_shortcut(key: char) -> Option<Self> {
        if let Some(index) = key.to_digit(10).and_then(|n| n.checked_sub(1)) {
            return Self::ALL.get(usize::try_from(index).ok()?).copied();
        }
        Self::ALL
            .into_iter()
            .find(|section| section.shortcut() == key)
    }

    fn adjacent(self, forward: bool) -> Self {
        let index = Self::ALL
            .iter()
            .position(|section| *section == self)
            .unwrap_or_default();
        let step = if forward { 1 } else { Self::ALL.len() - 1 };
        Self::ALL
            .get((index + step) % Self::ALL.len())
            .copied()
            .unwrap_or(self)
    }
}

/// Pure presentation state. It owns no database, filesystem or network handles.
#[derive(Debug, Default)]
pub struct Panel {
    /// Read-only presentation of an installation that needs attention.
    pub inspection: Option<Inspection>,
    /// Explicit choice returned to the launcher when inspection finishes.
    pub inspection_action: Option<InspectionAction>,
    /// Demo or a selected institution's observations.
    pub mode: Mode,
    /// Coalesced manual refresh request.
    pub refresh_requested: bool,
    /// Coalesced explicit diagnostic work and its presentation state.
    pub diagnostics: DiagnosticAction,
    /// Bounded operation form and explicit confirmation.
    pub form: Option<Form>,
    /// Local backup workspace and its selected artifact.
    pub backups: BackupCenter,
    /// Cloud backup tab (connections, plans, files or history).
    pub cloud_tab: usize,
    /// Index of the plan whose connection and folder are displayed.
    pub cloud_plan: usize,
    /// Identity and destination of the selected remote backup.
    pub cloud_file: Option<(CloudTarget, String)>,
    /// Reviewed destinations marked for a single upload.
    pub cloud_targets: Vec<CloudTarget>,
    /// Most recent desktop or clipboard action feedback.
    pub access_notice: Option<&'static str>,
    /// Available terminal-host actions.
    pub access_help: Option<&'static str>,
    /// Vertical dashboard scroll offset.
    pub scroll: u16,
    /// Currently selected section.
    pub section: Section,
    /// Whether the section palette is open.
    pub palette: bool,
    /// Highlighted destination while the section palette is open.
    pub palette_cursor: Section,
    /// Whether the user requested exit.
    pub quit: bool,
    /// Animation phase, advanced by the event loop.
    pub tick: usize,
}

impl Panel {
    /// Builds a real view with no fabricated initial observations.
    #[must_use]
    pub fn live(institution: Institution) -> Self {
        Self {
            mode: Mode::Live(Box::new(LiveState {
                institution,
                snapshot: None,
                age_seconds: 0,
            })),
            ..Self::default()
        }
    }
    fn password_rule(&self) -> Option<PasswordRule> {
        match &self.mode {
            Mode::Live(live) => live.institution.password_rule,
            Mode::Demo => None,
        }
    }
    fn handle_size_warning(&mut self, event: &Event) {
        if let Event::Key(key) = event
            && key.kind == KeyEventKind::Press
        {
            match key.code {
                KeyCode::Char('q') => self.quit = true,
                KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    self.quit = true;
                }
                _ => {}
            }
        }
    }

    /// Applies an input event using the same geometry as the renderer.
    pub fn handle(&mut self, event: &Event, width: u16, height: u16) {
        if view::too_small(width, height) {
            if self.form.is_none() {
                self.handle_size_warning(event);
            }
            return;
        }
        if (self.form.is_some() && self.handle_form(event)) || provider_picker::input(self, event) {
            return;
        }
        if self.busy(event) {
            return;
        }
        let previous = self.section;
        match event {
            Event::Key(key) if key.kind != KeyEventKind::Release => {
                if key.code == KeyCode::Char('q')
                    || (key.code == KeyCode::Char('c')
                        && key.modifiers.contains(KeyModifiers::CONTROL))
                {
                    self.quit = true;
                } else if key.code == KeyCode::Char('p')
                    && key.modifiers.contains(KeyModifiers::CONTROL)
                {
                    self.palette_cursor = self.section;
                    self.palette = !self.palette;
                } else if self.palette {
                    self.palette_key(key.code);
                    return;
                } else {
                    match key.code {
                        KeyCode::Char(c) if self.begin_operation(c) => {}
                        KeyCode::Char('f') if matches!(&self.mode, Mode::Live(_)) => {
                            self.refresh_requested = true;
                        }
                        KeyCode::Char('v') if self.live_diagnostics() || self.live_addresses() => {
                            if !self.diagnostics.pending {
                                self.diagnostics.requested =
                                    Some(if self.section == Section::Addresses {
                                        ObservationRequest::TestAddresses
                                    } else {
                                        ObservationRequest::Verify
                                    });
                            }
                            self.diagnostics.pending = true;
                        }
                        KeyCode::Char('e') if self.live_diagnostics() => {
                            self.diagnostics.requested = Some(ObservationRequest::Export);
                            self.diagnostics.pending = true;
                        }
                        KeyCode::PageDown => self.scroll = self.scroll.saturating_add(5).min(500),
                        KeyCode::PageUp => self.scroll = self.scroll.saturating_sub(5),
                        KeyCode::Home => self.scroll = 0,
                        KeyCode::Esc => self.dismiss(),
                        KeyCode::Tab | KeyCode::Down | KeyCode::Right => {
                            self.section = self.section.adjacent(true);
                        }
                        KeyCode::BackTab | KeyCode::Up | KeyCode::Left => {
                            self.section = self.section.adjacent(false);
                        }
                        KeyCode::Char(c) => {
                            if let Some(section) = Section::from_shortcut(c) {
                                self.section = section;
                            }
                        }
                        _ => {}
                    }
                }
            }
            Event::Mouse(mouse) if mouse.kind == MouseEventKind::Down(MouseButton::Left) => {
                self.palette_click(mouse.column, mouse.row, width, height);
            }
            _ => {}
        }
        if previous != self.section {
            self.enter_section();
        }
    }

    fn palette_key(&mut self, code: KeyCode) {
        match code {
            KeyCode::Esc => self.palette = false,
            KeyCode::Tab | KeyCode::Down | KeyCode::Right => {
                self.palette_cursor = self.palette_cursor.adjacent(true);
            }
            KeyCode::BackTab | KeyCode::Up | KeyCode::Left => {
                self.palette_cursor = self.palette_cursor.adjacent(false);
            }
            KeyCode::Home => self.palette_cursor = Section::Dashboard,
            KeyCode::End => self.palette_cursor = Section::Settings,
            KeyCode::Enter | KeyCode::Char(' ') => self.select(self.palette_cursor),
            KeyCode::Char(c) => {
                if let Some(section) = Section::from_shortcut(c) {
                    self.select(section);
                }
            }
            _ => {}
        }
    }

    fn palette_click(&mut self, column: u16, row: u16, width: u16, height: u16) {
        if !self.palette {
            return;
        }
        let area = ratatui::layout::Rect::new(0, 0, width, height);
        let menu = view::palette_area(area).inner(ratatui::layout::Margin::new(1, 1));
        if menu.contains((column, row).into())
            && let Some(section) = Section::ALL.get(usize::from(row - menu.y))
        {
            self.section = *section;
            self.palette = false;
        }
    }

    pub(crate) fn select(&mut self, section: Section) {
        if self.section != section {
            self.section = section;
            self.enter_section();
        }
        self.palette = false;
    }

    /// `Esc` always goes one step back: from a page to its section, then to the start.
    fn dismiss(&mut self) {
        if self.section != Section::Backup || self.inspection.is_some() {
            self.select(Section::Dashboard);
            return;
        }
        self.backups.page = match self.backups.page {
            BackupPage::Overview => {
                self.select(Section::Dashboard);
                return;
            }
            BackupPage::PlanConnection | BackupPage::Providers => BackupPage::Connections,
            BackupPage::Connections => BackupPage::Cloud,
            _ => BackupPage::Overview,
        };
        self.backups.offset = 0;
    }

    fn enter_section(&mut self) {
        self.scroll = 0;
    }

    fn live_diagnostics(&self) -> bool {
        self.inspection.is_none()
            && matches!(&self.mode, Mode::Live(_))
            && self.section == Section::Diagnostics
            && !self.palette
    }

    fn measured_scroll(&self) -> bool {
        !backup_center::scrollable(self)
    }

    fn live_addresses(&self) -> bool {
        self.inspection.is_none()
            && matches!(&self.mode, Mode::Live(_))
            && self.section == Section::Addresses
            && !self.palette
    }
}

impl Panel {
    fn observed_operations(&self) -> Option<&Operations> {
        if let Mode::Live(state) = &self.mode {
            state.snapshot.as_ref().map(|s| &s.operations)
        } else {
            None
        }
    }
    /// Leaving, or starting another setup, would lose the library being restored. Ctrl+C
    /// still leaves, and nothing of it is kept.
    pub(crate) fn busy(&self, event: &Event) -> bool {
        self.creating_library()
            && !matches!(event, Event::Key(key) if key.code == KeyCode::Char('c')
                && key.modifiers.contains(KeyModifiers::CONTROL))
    }
    /// A confirmed backup is becoming the library of a new installation.
    fn creating_library(&self) -> bool {
        self.inspection.is_some() && self.diagnostics.pending && self.backups.waiting_ack
    }
    fn cloud_view(&self) -> Option<&CloudView> {
        self.observed_operations()?.cloud.as_ref()
    }
    /// Whether the selected institution runs under a service manager.
    #[must_use]
    pub fn managed(&self) -> bool {
        matches!(&self.mode, Mode::Live(state) if state.institution.managed)
    }

    /// The library's time zone name, the starting value of every new schedule.
    fn zone(&self) -> &str {
        match &self.mode {
            Mode::Live(state) => state.institution.time_zone.as_ref(),
            Mode::Demo => None,
        }
        .and_then(jiff::tz::TimeZone::iana_name)
        .unwrap_or("UTC")
    }

    fn service_unavailable(&self, operation: &Operation) -> bool {
        // The update stops and starts the server by itself.
        if operation.interrupts() && matches!(update_view::program(self), ProgramState::Updating(_))
        {
            return true;
        }
        let applicable = match operation {
            Operation::Server(action) => {
                !self.managed() && action.applies_to(backup_center::sample(self).map(|s| &s.status))
            }
            Operation::Restart { .. } => self.managed(),
            _ => return false,
        };
        !applicable || self.diagnostics.pending || self.inspection.is_some()
    }

    fn service_changed(&self, form: &Form) -> bool {
        form.notice == Some("service-changed") || self.service_unavailable(&form.operation)
    }

    // Once invalid, an old confirmation must not become actionable on a later poll.
    fn invalidate_service_form(&mut self) -> bool {
        if self
            .form
            .as_ref()
            .is_some_and(|form| self.service_changed(form))
            && let Some(form) = &mut self.form
        {
            form.notice = Some("service-changed");
            return true;
        }
        false
    }

    fn restore_read_only(&self, operation: &Operation) -> bool {
        let Operation::ApplyRestore(review) = operation else {
            return false;
        };
        if self.managed() {
            return review.personal_offline;
        }
        !review.personal_offline
            || self.diagnostics.pending
            || !backup_center::sample(self).is_some_and(|sample| {
                matches!(sample.status, ServerStatus::Stopped)
                    && sample.operations.review.as_ref() == Some(review)
            })
    }

    fn can_create_administrator(&self) -> bool {
        !self.diagnostics.pending
            && self.inspection.is_none()
            && backup_center::sample(self).is_some_and(|s| {
                matches!(
                    s.status,
                    ServerStatus::Running(_) | ServerStatus::Degraded(_)
                )
            })
    }

    /// Asks for an operation that needs no confirmation.
    fn request(&mut self, operation: Operation) {
        self.diagnostics.requested = Some(ObservationRequest::Operate(operation));
        self.diagnostics.pending = true;
    }

    /// The form of what the library says about itself: its data, its time zone or who opens it.
    fn library_setting(&self, key: char) -> Option<Operation> {
        match key {
            'z' => zone_view::operation(self),
            'r' => network_view::operation(self),
            'c' if self.section == Section::Addresses => network_view::certificate(self),
            _ => self.settings(),
        }
    }

    /// The settings form, filled with the values read when the panel opened;
    /// only an institution with a configuration file has any.
    fn settings(&self) -> Option<Operation> {
        let Mode::Live(state) = &self.mode else {
            return None;
        };
        let institution = &state.institution;
        Some(Operation::Settings {
            name: institution.name.clone().unwrap_or_default(),
            listen: institution.configured_listen?.to_string(),
            language: institution.language.clone().unwrap_or_default(),
        })
    }

    fn remote_page(&self) -> Option<&RemotePage> {
        let view = self.cloud_view()?;
        let plan = view
            .plans
            .get(self.cloud_plan)
            .or_else(|| view.plans.first())?;
        view.remote.as_ref().filter(|r| r.target == plan.target())
    }

    fn initialize_cloud_file(&mut self) {
        if self.cloud_file.is_none()
            && let Some(r) = self.remote_page()
            && let Some((id, _)) = r.files.first()
        {
            self.cloud_file = Some((r.target.clone(), id.clone()));
        }
    }

    fn step_cloud_file(&mut self, forward: bool) {
        let Some(r) = self.remote_page() else { return };
        let current = r.selected_index(self.cloud_file.as_ref());
        let index = current.map_or_else(
            || {
                if forward {
                    0
                } else {
                    r.files.len().saturating_sub(1)
                }
            },
            |i| cycle(i, r.files.len(), forward),
        );
        if let Some((id, _)) = r.files.get(index) {
            self.cloud_file = Some((r.target.clone(), id.clone()));
        }
    }

    fn step_cloud_plan(&mut self, forward: bool) {
        self.cloud_file = None;
        let count = self.cloud_view().map_or(0, |v| v.plans.len()).max(1);
        self.cloud_plan = cycle(self.cloud_plan, count, forward);
    }

    fn cloud_navigation(&mut self, key: char) -> bool {
        if cloud_view::handle_guard(self, key) {
            return true;
        }
        self.initialize_cloud_file();
        match key {
            '[' | ']' => {
                self.backups.page = BackupPage::Connections;
                self.backups.offset = 0;
                self.cloud_tab = (self.cloud_tab + if key == ']' { 1 } else { 3 }) % 4;
            }
            ',' | '.' => {
                self.step_cloud_file(key == '.');
            }
            '<' | '>' => {
                self.step_cloud_plan(key == '>');
            }
            'O' => {
                if let Some((plan, file, _)) = restore_view::downloaded(self) {
                    restore_view::open_download(self, plan, file);
                }
            }
            'l' | 'D' | 'U' | 'u' | '+' | 'M' => {
                let Mode::Live(state) = &self.mode else {
                    return false;
                };
                let Some(snapshot) = &state.snapshot else {
                    return false;
                };
                let Some(view) = &snapshot.operations.cloud else {
                    return true;
                };
                let Some(plan) = view
                    .plans
                    .get(self.cloud_plan)
                    .or_else(|| view.plans.first())
                else {
                    return true;
                };
                let target = plan.target();
                if key == '+' {
                    if self.cloud_targets.contains(&target) {
                        self.cloud_targets.retain(|t| t != &target);
                    } else if self.cloud_targets.len() < 16 {
                        self.cloud_targets.push(target);
                    }
                    return true;
                }
                if key == 'M' {
                    if !self.cloud_targets.is_empty() {
                        self.form = Some(Form::new(Operation::Cloud(CloudOperation::SendGroup(
                            self.cloud_targets.clone(),
                            snapshot
                                .operations
                                .managed_ids
                                .last()
                                .cloned()
                                .unwrap_or_default(),
                        ))));
                    }
                    return true;
                }
                let listing = view.remote.as_ref().filter(|r| r.target == target);
                let cmd = match key {
                    'l' => RemoteCommand::Browse(listing.map_or(1, |r| r.page)),
                    'D' => {
                        let Some((id, _)) = listing
                            .and_then(|r| r.files.get(r.selected_index(self.cloud_file.as_ref())?))
                        else {
                            self.cloud_tab = 2;
                            self.scroll = 0;
                            return true;
                        };
                        RemoteCommand::Download(id.clone())
                    }
                    'u' => RemoteCommand::Create,
                    _ => RemoteCommand::Send(
                        view.transfers
                            .iter()
                            .find(|(t, _, s)| *t == target && s != "cloud-verified")
                            .map(|(_, id, _)| id)
                            .or_else(|| snapshot.operations.managed_ids.last())
                            .cloned()
                            .unwrap_or_default(),
                    ),
                };
                self.form = Some(Form::new(Operation::Cloud(CloudOperation::Remote(
                    target, cmd,
                ))));
            }
            _ => return false,
        }
        self.scroll = 0;
        true
    }
    fn inspection_shortcut(&mut self, key: char) -> bool {
        let Some(inspection) = &self.inspection else {
            return false;
        };
        if self.palette {
            return false;
        }
        if matches!(key, 'o' | 'r') && self.section == Section::Backup {
            if inspection.can_restore() && !self.diagnostics.pending {
                self.choose_first_backup(key == 'r');
            }
            return true;
        }
        if key != 'c' {
            return false;
        }
        if self.section == Section::Dashboard {
            self.select(Section::Settings);
        } else if self.section == Section::Settings {
            self.inspection_action = if inspection.issue == InstallationIssue::New {
                Some(InspectionAction::Create)
            } else if inspection.running {
                Some(InspectionAction::Connect)
            } else {
                None
            };
            self.quit = self.inspection_action.is_some();
        }
        true
    }
    /// Shows the restore form with `path` in it. Checking the file is the operator's next step.
    pub(crate) fn open_backup(&mut self, path: &str) {
        self.select(Section::Backup);
        match &self.inspection {
            Some(inspection) if !inspection.can_restore() => {
                return self.select(Section::Dashboard);
            }
            Some(_) => {}
            None => self.backups.page = BackupPage::Restore,
        }
        self.form = Some(Form::new(Operation::Restore {
            input: path.to_owned(),
            key: String::new(),
        }));
    }
    /// Opens the file form, or the review of the file already checked.
    fn choose_first_backup(&mut self, review: bool) {
        let operation = if review {
            backup_center::sample(self)
                .and_then(|s| s.operations.review.clone())
                .map(Operation::ApplyRestore)
        } else {
            Some(backup_operation('o'))
        };
        self.form = operation.map(Form::new);
    }
    fn begin_operation(&mut self, key: char) -> bool {
        if self.inspection.is_some() {
            return self.inspection_shortcut(key);
        }
        if !matches!(&self.mode, Mode::Live(_)) || self.palette || self.diagnostics.pending {
            return false;
        }
        if self.section == Section::Backup && self.backups.page == BackupPage::PlanConnection {
            return false;
        }
        if self.section == Section::Backup && self.cloud_navigation(key) {
            return true;
        }
        let operation = match (self.section, key) {
            (Section::Backup, 'R') => {
                let Some(review) =
                    backup_center::sample(self).and_then(|s| s.operations.review.clone())
                else {
                    return false;
                };
                Operation::ApplyRestore(review)
            }
            (Section::Backup, key)
                if cloud::shortcut(key, self.cloud_view(), self.zone()).is_some() =>
            {
                Operation::Cloud(
                    cloud::shortcut(key, self.cloud_view(), self.zone())
                        .unwrap_or(CloudOperation::Providers),
                )
            }
            (Section::Backup, 'v' | 'e') if self.backups.page != BackupPage::Connections => {
                let Some(operation) = backup_center::shortcut(self, key) else {
                    return true;
                };
                operation
            }
            (Section::Backup, 's') => {
                let Some(policy) = schedule_view::policy(self) else {
                    self.access_notice = Some("schedule-policy-unknown");
                    return true;
                };
                policy
            }
            (Section::Backup, 'k')
                if !backup_center::sample(self).is_some_and(|s| s.operations.has_legacy_key) =>
            {
                return true;
            }
            (Section::Backup, 'n' | 'v' | 'e' | 'k' | 'o') => backup_operation(key),
            (Section::Settings, 'n') if self.can_create_administrator() => {
                self.diagnostics.account_requested = true;
                return true;
            }
            (Section::Restart | Section::Settings, 'c')
            | (Section::Settings, 'z')
            | (Section::Addresses, 'r' | 'c') => match self.library_setting(key) {
                Some(operation) => operation,
                None => return false,
            },
            (Section::Restart, 'i') if !self.managed() => Operation::Server(ServerAction::Start),
            (Section::Restart, 'p') if !self.managed() => Operation::Server(ServerAction::Stop),
            (Section::Restart, 't') if !self.managed() => Operation::Server(ServerAction::Restart),
            (Section::Restart, 't') => Operation::Restart {
                name: "elzevir".to_owned(),
            },
            (Section::Restart, 'm') => Operation::Reboot,
            (Section::Addresses, 'i' | 'p' | 't') => match publication::shortcut(self, key) {
                Some(PublicationAction::Retry) => {
                    // Nothing becomes public by trying again, so there is nothing to confirm.
                    self.access_notice = None;
                    self.request(Operation::Publication(PublicationAction::Retry));
                    return true;
                }
                Some(action) => Operation::Publication(action),
                None => return false,
            },
            (Section::Updates, 'c') => Operation::CheckUpdates,
            (Section::Updates, 'a') if update_view::program(self) == ProgramState::Replaced => {
                // Nothing changes in the library, so there is nothing to confirm.
                self.request(Operation::Reopen);
                return true;
            }
            (Section::Updates, 'r') if update_view::program(self) == ProgramState::Unfinished => {
                Operation::RecoverUpdate
            }
            (Section::Updates, 'l') => Operation::InstallRclone,
            (Section::Updates, 't') if publication::uses_tunnel(self) => {
                Operation::Publication(PublicationAction::UpdateConnector)
            }
            (Section::Updates, 'i') if update_view::can_install(self) => Operation::Update {
                version: backup_center::sample(self)
                    .and_then(|sample| sample.operations.latest.clone())
                    .unwrap_or_else(|| "latest".to_owned()),
            },
            _ => return false,
        };
        if !self.service_unavailable(&operation) {
            self.form = Some(Form::new(operation));
        }
        true
    }

    /// Confirms the current form using the same validation as its primary button.
    pub fn submit_form(&mut self) {
        if self.invalidate_service_form() {
            return;
        }
        if let Some(reason) = self.form.as_ref().and_then(|f| {
            webdav_view::obsolete(self, &f.operation)
                .or_else(|| schedule_view::obsolete(self, &f.operation))
        }) {
            self.form = None;
            self.access_notice = Some(reason);
            return;
        }
        if let Some(Operation::Cloud(CloudOperation::Remote(target, RemoteCommand::Download(id)))) =
            self.form.as_ref().map(|form| &form.operation)
            && !self
                .remote_page()
                .is_some_and(|r| r.target == *target && r.files.iter().any(|(file, _)| file == id))
        {
            self.form = None;
            self.cloud_tab = 2;
            self.scroll = 0;
            return;
        }
        if self.review_publication() || google_view::review(self) || zone_view::review(self) {
            return;
        }
        if let Some(form) = &mut self.form {
            if let Some(index) = form.missing_folder_field() {
                form.field = index;
                form.notice = Some(if form.labels.contains(&"s3-url") {
                    "s3-required"
                } else {
                    "dav-required"
                });
                return;
            }
            if matches!(
                form.operation,
                Operation::Cloud(CloudOperation::RecoverObject { .. })
            ) && !form
                .values
                .first()
                .is_some_and(|s| std::path::Path::new(s).is_absolute())
            {
                form.field = 0;
                form.notice = Some("storage-pick-folder");
                return;
            }
            if let Some((index, notice)) = form.refused_password() {
                form.field = index;
                form.notice = Some(notice);
                return;
            }
            if matches!(form.operation, Operation::Restore { .. }) && form.restore_files().is_none()
            {
                form.notice = Some(if form.restores_protected() {
                    "restore-password-needed"
                } else {
                    "restore-check-paths"
                });
                return;
            }

            form.field = form.field_count();
        }
        if self
            .form
            .as_ref()
            .is_some_and(|f| self.restore_read_only(&f.operation))
        {
            self.form = restore_view::waits_for_stop(self)
                .then(|| Form::new(Operation::Server(ServerAction::Stop)));
            return;
        }
        let operation = self.form.take().and_then(Form::finish);
        if matches!(operation, Some(Operation::Publication(_))) {
            // What the operator has just asked for is at the top of the section.
            self.scroll = 0;
        }
        restore_view::follow_submission(self, operation.as_ref());
        if matches!(
            operation,
            Some(Operation::Restore { .. } | Operation::ApplyRestore(_))
        ) {
            self.backups.page = BackupPage::Restore;
            self.backups.waiting_ack =
                self.inspection.is_some() && matches!(operation, Some(Operation::ApplyRestore(_)));
            self.backups.offset = 0;
            self.access_notice = None;
        }
        if self.section == Section::Backup && matches!(operation, Some(Operation::BackupNow { .. }))
        {
            self.backups.page = BackupPage::Result;
            self.backups.selected = None;
            self.backups.waiting_ack = true;
        }
        self.diagnostics.requested = operation.map(ObservationRequest::Operate);
        self.diagnostics.pending = self.diagnostics.requested.is_some();
    }

    /// Goes from the publication form to its review and back; nothing is sent by either step.
    fn review_publication(&mut self) -> bool {
        let code_kept = publication::code_kept(self);
        let Some(form) = &mut self.form else {
            return false;
        };
        let Operation::Publication(action) = &form.operation else {
            return false;
        };
        let next = match action {
            PublicationAction::Edit(draft) => {
                match publication::review(draft, &form.values, code_kept) {
                    Ok(draft) => PublicationAction::Publish(draft),
                    Err((field, notice)) => {
                        form.field = field;
                        form.notice = Some(notice);
                        return true;
                    }
                }
            }
            PublicationAction::Publish(draft)
                if form.values.first().is_none_or(|value| value != "publish") =>
            {
                PublicationAction::Edit(draft.clone())
            }
            _ => return false,
        };
        self.form = Some(Form::new(Operation::Publication(next)));
        true
    }

    fn handle_form(&mut self, event: &Event) -> bool {
        if let Event::Paste(value) = event {
            if let Some(form) = &mut self.form {
                form.paste(value);
            }
            return true;
        }
        let Event::Key(key) = event else {
            return true;
        };
        if key.kind == KeyEventKind::Release {
            return true;
        }
        if key.code == KeyCode::Esc
            || (key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL))
        {
            google_view::leave(self);
            self.form = None;
            return true;
        }
        if self.invalidate_service_form()
            || self
                .form
                .as_ref()
                .is_some_and(|f| self.restore_read_only(&f.operation))
        {
            if key.code == KeyCode::Enter {
                self.submit_form();
            }
            return true;
        }
        self.handle_form_key(key)
    }

    fn handle_form_key(&mut self, key: &ratatui::crossterm::event::KeyEvent) -> bool {
        if zone_view::key(self, key) {
            return true;
        }
        let Some(form) = &mut self.form else {
            return false;
        };

        if let Operation::Cloud(CloudOperation::SendGroup(targets, _)) = &form.operation
            && matches!(key.code, KeyCode::PageUp | KeyCode::PageDown)
        {
            let count = targets.len().max(1);
            form.target_page = cycle(form.target_page, count, key.code == KeyCode::PageDown);
            return true;
        }
        if key.code == KeyCode::Enter && form.enter_submits() {
            self.submit_form();
            return true;
        }
        if matches!(form.operation, Operation::Restore { .. })
            && let Some(check) = form.checks.get_mut(form.field)
        {
            if matches!(key.code, KeyCode::F(7 | 8)) {
                check.choose(key.code == KeyCode::F(8));
                return true;
            }
            form.notice = None;
        }
        if form.confirming() {
            if key.code == KeyCode::Char('y')
                || (key.code == KeyCode::Enter
                    && matches!(form.operation, Operation::Restore { .. }))
            {
                self.submit_form();
            } else if key.code == KeyCode::BackTab {
                form.field = form.field.saturating_sub(1);
            }
            return true;
        }
        let label = form.labels.get(form.field).copied().unwrap_or_default();
        if label == operations::DAYS && matches!(key.code, KeyCode::Char('1'..='7')) {
            if let KeyCode::Char(day) = key.code {
                form.choose(form.field, &day.to_string());
            }
            return true;
        }
        if let Some(choices) = operations::choices(label) {
            // A choice field changes with the arrows; typing never edits it.
            if let (KeyCode::Left | KeyCode::Up | KeyCode::Right | KeyCode::Down, Some(value)) =
                (key.code, form.values.get_mut(form.field))
                && label != operations::DAYS
            {
                let current = choices.iter().position(|(choice, _)| choice == value);
                let next = match (key.code, current) {
                    (KeyCode::Left | KeyCode::Up, Some(index)) => {
                        index.checked_sub(1).unwrap_or(choices.len() - 1)
                    }
                    (_, Some(index)) => (index + 1) % choices.len(),
                    (_, None) => 0,
                };
                if let Some((choice, _)) = choices.get(next) {
                    (*choice).clone_into(value);
                    form.follow_kind();
                }
            } else if matches!(key.code, KeyCode::Enter | KeyCode::Tab) {
                form.field += 1;
            } else if key.code == KeyCode::BackTab {
                form.field = form.field.saturating_sub(1);
            }
            return true;
        }
        match key.code {
            KeyCode::Enter | KeyCode::Tab => form.field += 1,
            KeyCode::BackTab => form.field = form.field.saturating_sub(1),
            KeyCode::Backspace => {
                if let Some(value) = form.values.get_mut(form.field) {
                    value.pop();
                }
            }
            KeyCode::Char(c)
                if !c.is_control()
                    && !key
                        .modifiers
                        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                if let Some(value) = form.values.get_mut(form.field)
                    && value.chars().count() < 512
                {
                    value.push(c);
                }
            }
            _ => {}
        }
        true
    }
}

fn cycle(current: usize, count: usize, forward: bool) -> usize {
    (current % count + if forward { 1 } else { count - 1 }) % count
}

fn backup_operation(key: char) -> Operation {
    match key {
        'n' => Operation::BackupNow {
            options: BackupOptions::default(),
            folder: String::new(),
        },
        'v' => Operation::VerifyLatest,
        'e' => Operation::ExportLatest {
            output: String::new(),
        },
        'k' => Operation::ExportKey {
            output: String::new(),
        },
        _ => Operation::Restore {
            input: String::new(),
            key: String::new(),
        },
    }
}
