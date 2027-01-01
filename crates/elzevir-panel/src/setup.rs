// SPDX-License-Identifier: GPL-3.0-or-later
//! First-run form. The initializer validates and persists its result.

use crate::{
    Messages, PanelError, runtime,
    ui::{self, Action, Scene, theme},
};
use ratatui::{
    Frame,
    crossterm::event::{
        self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind,
    },
    layout::{Constraint, Rect, Size},
    style::{Modifier, Style},
    widgets::{Clear, Paragraph, Wrap},
};
use zeroize::Zeroizing;

/// The optional institutional settings requested by the operator.
#[derive(Clone, Copy, Debug, Default)]
pub enum SetupProfile {
    /// Leave the built-in catalog empty.
    #[default]
    Empty,
    /// Start with a public library's basic registries.
    Public,
    /// Start with a school's basic registries.
    School,
    /// Start with a university's basic registries.
    University,
    /// Start with the basic registries of a specialized library, such as a company's.
    Specialized,
}

impl SetupProfile {
    /// Every profile, in the order the screen lists them, which is that of the enumeration.
    pub const ALL: [Self; 5] = [
        Self::Empty,
        Self::Public,
        Self::School,
        Self::University,
        Self::Specialized,
    ];

    /// The message with its name.
    const fn label(self) -> &'static str {
        match self {
            Self::Empty => "setup-empty",
            Self::Public => "setup-public",
            Self::School => "setup-school",
            Self::University => "setup-university",
            Self::Specialized => "setup-specialized",
        }
    }
}

/// The loan rule a profile starts with, supplied by the initializer that writes it.
#[derive(Clone, Copy, Debug)]
pub struct SetupLoanRule {
    /// Items a patron may have on loan at once.
    pub loans: u32,
    /// Days of a loan and of a renewal.
    pub days: u32,
    /// Times a loan may be renewed.
    pub renewals: u32,
    /// Holds a patron may have at once.
    pub holds: u32,
}

impl SetupLoanRule {
    /// The rule in one line, for the review and for the command line.
    #[must_use]
    pub fn line(&self, messages: &Messages) -> String {
        messages.values(
            "setup-rule-value",
            &[
                ("loans", self.loans.to_string()),
                ("days", self.days.to_string()),
                ("renewals", self.renewals.to_string()),
                ("holds", self.holds.to_string()),
            ],
        )
    }
}

/// Proposed destination supplied by the initializer for operator review.
pub struct SetupDestination {
    /// Data directory selected for this institution.
    pub directory: std::path::PathBuf,
    /// Configuration to publish.
    pub config: std::path::PathBuf,
    /// Selected server listener.
    pub listen: std::net::SocketAddr,
    /// Available bytes measured on the nearest existing ancestor.
    pub available: Option<u64>,
    /// Initial registries explicitly selected on the command line.
    pub fixed_profile: Option<SetupProfile>,
    /// The rule of a new staff password.
    pub password_rule: PasswordRule,
    /// The loan rule of each profile, in the order of [`SetupProfile::ALL`].
    pub loan_rules: [SetupLoanRule; SetupProfile::ALL.len()],
}

/// The program's rule for a new staff password: the message that refuses `password` for the
/// account `login` in the library `name`, or none when it may be used.
pub type PasswordRule = fn(password: &str, login: &str, name: &str) -> Option<&'static str>;

/// Input for the first administrator and institution.
pub struct Setup {
    /// Language selected by the operator.
    pub language: &'static str,
    /// Institution name.
    pub name: String,
    /// Login chosen for the initial administrator.
    pub login: String,
    /// Administrator password, zeroed on drop.
    pub password: Zeroizing<String>,
    /// Optional starting profile.
    pub profile: SetupProfile,
}

#[derive(Clone, Copy, Default)]
enum Step {
    #[default]
    Language,
    Name,
    Login,
    Password,
    Confirm,
    Profile,
    Review,
}

#[derive(Default)]
struct Wizard {
    account: bool,
    language: &'static str,
    password_rule: Option<PasswordRule>,
    destination: Option<SetupDestination>,
    offset: u16,
    login: String,
    step: Step,
    name: String,
    password: Zeroizing<String>,
    confirm: Zeroizing<String>,
    profile: usize,
    error: Option<&'static str>,
}

/// Collects first-use choices in a terminal dialog with hidden password fields.
///
/// # Errors
/// Reports terminal, I/O and translation failures.
pub fn setup(language: &str) -> Result<Option<Setup>, PanelError> {
    setup_with_login(language, "admin", false)
}

/// Collects the initial account, using the suggested login and terminal border mode.
///
/// # Errors
/// Reports terminal and localization failures.
pub fn setup_with_login(
    language: &str,
    login: &str,
    ascii: bool,
) -> Result<Option<Setup>, PanelError> {
    setup_at(language, login, ascii, None)
}

/// Collects first-use choices and reviews the selected installation paths.
///
/// # Errors
/// Reports terminal and localization failures.
pub fn setup_at(
    language: &str,
    login: &str,
    ascii: bool,
    destination: Option<SetupDestination>,
) -> Result<Option<Setup>, PanelError> {
    let initial = runtime::prepare(language)?;
    let other = Messages::new(if language == "en" { "pt-BR" } else { "en" })?;
    runtime::with_terminal(|mut terminal| {
        let initial_profile = destination
            .as_ref()
            .and_then(|d| d.fixed_profile)
            .unwrap_or_default() as usize;
        let wizard = Wizard {
            account: false,
            step: Step::Language,
            language: if language == "en" { "en" } else { "pt-BR" },
            offset: 0,
            password_rule: destination.as_ref().map(|chosen| chosen.password_rule),
            destination,
            login: login.to_owned(),
            name: String::new(),
            password: Zeroizing::new(String::new()),
            confirm: Zeroizing::new(String::new()),
            profile: initial_profile,
            error: None,
        };
        dialog(&mut terminal, wizard, ascii, |lang| {
            if lang == language { &initial } else { &other }
        })
    })
}

pub(crate) fn administrator(
    terminal: &mut ratatui::DefaultTerminal,
    messages: &Messages,
    ascii: bool,
    password_rule: Option<PasswordRule>,
) -> std::io::Result<Option<Setup>> {
    let wizard = Wizard {
        account: true,
        password_rule,
        step: Step::Login,
        ..Default::default()
    };
    dialog(terminal, wizard, ascii, |_| messages)
}

fn dialog<'a>(
    terminal: &mut ratatui::DefaultTerminal,
    mut wizard: Wizard,
    ascii: bool,
    translate: impl Fn(&str) -> &'a Messages,
) -> std::io::Result<Option<Setup>> {
    let mut scene = Scene::for_terminal();
    loop {
        let messages = translate(wizard.language);
        let drawn = scene
            .draw(terminal, |frame, scene| {
                wizard.draw(frame, messages, scene, ascii);
            })?
            .area;
        scene.reconcile();
        let input = event::read()?;
        if let Event::Paste(value) = input {
            let value = Zeroizing::new(value);
            if fits(terminal.size()?)
                && !value.chars().any(char::is_control)
                && let Some(field) = wizard.field()
                && field.len() + value.len() <= 1024
            {
                field.push_str(&value);
                wizard.error = None;
            }
            continue;
        }
        let key = control(&input, &mut scene);
        if let Some(key) = key {
            scene.reset_input();
            if key.code == KeyCode::Esc
                || (key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL))
            {
                return Ok(None);
            }
            let size = terminal.size()?;
            if size.width == drawn.width && size.height == drawn.height && wizard.handle(key, size)
            {
                let profile = wizard.chosen();
                return Ok(Some(Setup {
                    language: wizard.language,
                    name: wizard.name,
                    login: wizard.login,
                    password: wizard.password,
                    profile,
                }));
            }
        }
    }
}

/// How the library came to exist on this computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupOutcome {
    /// Empty, with its first administrator.
    Created,
    /// From a backup, with the accounts it holds.
    Restored,
}

/// Offers the dashboard and, on personal installations, an explicit service start.
///
/// # Errors
/// Returns terminal or localization failures.
pub fn setup_complete(
    language: &str,
    name: &str,
    outcome: SetupOutcome,
    personal: bool,
    ascii: bool,
) -> Result<bool, PanelError> {
    let (title, help) = match outcome {
        SetupOutcome::Created => ("setup-created", "setup-created-help"),
        SetupOutcome::Restored => ("setup-restored", "setup-restored-help"),
    };
    let messages = runtime::prepare(language)?;
    runtime::with_terminal(|mut terminal| {
        let mut scene = Scene::for_terminal();
        loop {
            let drawn = scene
                .draw(&mut terminal, |frame, scene| {
                    scene.clear();
                    let screen = frame.area();
                    ui::fill(frame, screen, theme::muted());
                    if !fits(Size::new(screen.width, screen.height)) {
                        frame.render_widget(
                            Paragraph::new(messages.get("setup-small")).wrap(Wrap { trim: true }),
                            screen,
                        );
                        return;
                    }
                    let area = screen.centered(Constraint::Length(82), Constraint::Length(13));
                    frame.render_widget(crate::view::block(messages.get(title), ascii), area);
                    let inner = area.inner(ratatui::layout::Margin::new(2, 1));
                    let text = vec![
                        ratatui::text::Line::from(crate::dashboard::text(name))
                            .style(theme::surface().fg(theme::ACCENT)),
                        ratatui::text::Line::from(messages.get(help)),
                    ];
                    frame.render_widget(Paragraph::new(text).wrap(Wrap { trim: true }), inner);
                    let mut choices = Vec::new();
                    if personal {
                        choices.push((
                            messages.get("setup-start"),
                            Action::Key(KeyCode::Char('s')),
                            true,
                        ));
                    }
                    choices.push((
                        messages.get("setup-dashboard"),
                        Action::Key(KeyCode::Enter),
                        !personal,
                    ));
                    scene.buttons(
                        frame,
                        Rect::new(inner.x, inner.bottom() - 2, inner.width, 2),
                        choices,
                    );
                })?
                .area;
            scene.reconcile();
            if let Some(key) = control(&event::read()?, &mut scene) {
                let size = terminal.size()?;
                if size != Size::new(drawn.width, drawn.height) {
                    scene.reset_input();
                    continue;
                }
                match key.code {
                    KeyCode::Esc => return Ok(false),
                    KeyCode::Enter if fits(size) => return Ok(false),
                    KeyCode::Char('s') if personal && fits(size) => return Ok(true),
                    _ => {}
                }
            }
        }
    })
}

fn control(input: &Event, scene: &mut Scene) -> Option<KeyEvent> {
    match input {
        Event::Key(key)
            if key.kind == KeyEventKind::Press
                && matches!(key.code, KeyCode::Tab | KeyCode::BackTab) =>
        {
            scene.focus_next(key.code == KeyCode::Tab);
            None
        }
        Event::Key(key)
            if key.kind == KeyEventKind::Press
                && key.code == KeyCode::Enter
                && scene.focus().is_some() =>
        {
            match scene.focus() {
                Some(Action::Key(code)) => Some(KeyEvent::new(code, KeyModifiers::NONE)),
                _ => None,
            }
        }
        Event::Key(key) if key.kind != KeyEventKind::Press => None,
        Event::Key(key) => Some(*key),
        Event::Mouse(mouse) => {
            let point = (mouse.column, mouse.row).into();
            scene.pointer = Some(point);
            match mouse.kind {
                MouseEventKind::Down(MouseButton::Left) => {
                    scene.press(point);
                    None
                }
                MouseEventKind::Up(MouseButton::Left) => match scene.release(point) {
                    Some(Action::Key(key)) => Some(KeyEvent::new(key, KeyModifiers::NONE)),
                    _ => None,
                },
                _ => None,
            }
        }
        Event::Resize(_, _) | Event::FocusLost => {
            scene.reset_input();
            None
        }
        _ => None,
    }
}

impl Wizard {
    fn handle(&mut self, key: KeyEvent, size: Size) -> bool {
        if !fits(size) {
            return false;
        }
        if key.code == KeyCode::F(3) {
            self.step = match self.step {
                Step::Language | Step::Name => Step::Language,
                Step::Login if self.account => Step::Login,
                Step::Login => Step::Name,
                Step::Password => Step::Login,
                Step::Confirm => Step::Password,
                Step::Profile => Step::Confirm,
                Step::Review => Step::Profile,
            };
            self.error = None;
            self.offset = 0;
            return false;
        }
        if key.code == KeyCode::Enter {
            return self.advance();
        }
        if matches!(self.step, Step::Language) {
            match key.code {
                KeyCode::Left | KeyCode::Char('1') => self.language = "en",
                KeyCode::Right | KeyCode::Char('2') => self.language = "pt-BR",
                _ => {}
            }
            return false;
        }
        if matches!(self.step, Step::Review) {
            match key.code {
                KeyCode::PageDown | KeyCode::Down => self.offset = self.offset.saturating_add(1),
                KeyCode::PageUp | KeyCode::Up => self.offset = self.offset.saturating_sub(1),
                _ => {}
            }
            return false;
        }
        if matches!(self.step, Step::Profile) {
            if self
                .destination
                .as_ref()
                .and_then(|d| d.fixed_profile)
                .is_some()
            {
                return false;
            }
            match key.code {
                KeyCode::Left | KeyCode::Up => {
                    let last = SetupProfile::ALL.len() - 1;
                    self.profile = self.profile.checked_sub(1).unwrap_or(last);
                }
                KeyCode::Right | KeyCode::Down => {
                    self.profile = (self.profile + 1) % SetupProfile::ALL.len();
                }
                KeyCode::Char(c @ '0'..='4') => {
                    self.profile = c.to_digit(10).unwrap_or_default() as usize;
                }
                _ => {}
            }
            return false;
        }
        self.error = None;
        let Some(field) = self.field() else {
            return false;
        };
        match key.code {
            KeyCode::Backspace => {
                field.pop();
            }
            KeyCode::Char(c)
                if !c.is_control()
                    && !key
                        .modifiers
                        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
                    && field.len() + c.len_utf8() <= 1024 =>
            {
                field.push(c);
            }
            _ => {}
        }
        false
    }

    /// The profile marked in the list.
    fn chosen(&self) -> SetupProfile {
        SetupProfile::ALL
            .get(self.profile)
            .copied()
            .unwrap_or_default()
    }

    fn field(&mut self) -> Option<&mut String> {
        Some(match self.step {
            Step::Name => &mut self.name,
            Step::Login => &mut self.login,
            Step::Password => &mut *self.password,
            Step::Confirm => &mut *self.confirm,
            Step::Language | Step::Profile | Step::Review => return None,
        })
    }
    fn advance(&mut self) -> bool {
        self.step = match self.step {
            Step::Language => Step::Name,
            Step::Name if self.name.trim().is_empty() || self.name.chars().count() > 200 => {
                self.error = Some("setup-invalid-name");
                return false;
            }
            Step::Name => Step::Login,
            Step::Login
                if self.login.is_empty()
                    || self.login.len() > 64
                    || !self
                        .login
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-')) =>
            {
                self.error = Some("setup-invalid-login");
                return false;
            }
            Step::Login => Step::Password,
            Step::Password if self.password.chars().count() < 8 => {
                self.error = Some("setup-short");
                return false;
            }
            Step::Password => {
                if let Some(refusal) = self
                    .password_rule
                    .and_then(|rule| rule(&self.password, &self.login, &self.name))
                {
                    self.error = Some(refusal);
                    return false;
                }
                self.error = None;
                Step::Confirm
            }
            Step::Confirm if self.account && self.password.as_str() == self.confirm.as_str() => {
                return true;
            }
            Step::Confirm if self.password.as_str() == self.confirm.as_str() => Step::Profile,
            Step::Confirm => {
                self.confirm = Zeroizing::new(String::new());
                self.password = Zeroizing::new(String::new());
                self.error = Some("setup-mismatch");
                Step::Password
            }
            Step::Profile => Step::Review,
            Step::Review => return true,
        };
        false
    }
    fn prompt(&self, ascii: bool) -> (&'static str, String) {
        let (key, value) = match self.step {
            Step::Language => ("setup-language", String::new()),
            Step::Review => ("setup-review", String::new()),
            Step::Name => ("setup-name", crate::dashboard::text(&self.name)),
            Step::Login => ("setup-login", crate::dashboard::text(&self.login)),
            Step::Password => (
                "setup-password-step",
                (if ascii { "*" } else { "•" }).repeat(self.password.chars().count().min(50)),
            ),
            Step::Confirm => (
                "setup-repeat-step",
                (if ascii { "*" } else { "•" }).repeat(self.confirm.chars().count().min(50)),
            ),
            Step::Profile => ("setup-profile", String::new()),
        };
        let key = if self.account {
            match self.step {
                Step::Login => "account-login",
                Step::Password => "account-password",
                Step::Confirm => "account-repeat",
                _ => key,
            }
        } else {
            key
        };
        (key, value)
    }
    fn draw(&mut self, frame: &mut Frame, messages: &Messages, scene: &mut Scene, ascii: bool) {
        scene.clear();
        let screen = frame.area();
        ui::fill(frame, screen, theme::muted());
        if !fits(Size::new(screen.width, screen.height)) {
            frame.render_widget(
                Paragraph::new(messages.get("setup-small")).wrap(Wrap { trim: true }),
                screen,
            );
            return;
        }
        let area = screen.centered(Constraint::Length(86), Constraint::Length(18));
        if matches!(self.step, Step::Review) {
            self.review(frame, messages, area, scene, ascii);
            return;
        }
        frame.render_widget(Clear, area);
        let (key, value) = self.prompt(ascii);
        let title = format!(
            " {} ",
            messages.get(if self.account {
                "account-title"
            } else {
                "setup-title"
            })
        );
        frame.render_widget(crate::view::block(title, ascii), area);
        let inner = |offset, height| {
            Rect::new(
                area.x + 2,
                area.y + offset,
                area.width.saturating_sub(4),
                height,
            )
        };
        frame.render_widget(
            Paragraph::new(messages.get(key)).style(
                theme::surface()
                    .fg(theme::ACCENT)
                    .add_modifier(Modifier::BOLD),
            ),
            inner(1, 1),
        );
        let hint = match self.step {
            Step::Language => "setup-language-help",
            Step::Review => return,
            Step::Name => "setup-name-help",
            Step::Login => "setup-login-help",
            Step::Password | Step::Confirm => "setup-password-help",
            Step::Profile => "setup-profile-help",
        };
        frame.render_widget(
            Paragraph::new(messages.get(hint)).wrap(Wrap { trim: true }),
            inner(2, 2),
        );
        if matches!(self.step, Step::Language) {
            scene.buttons(
                frame,
                inner(4, 2),
                [("en", "language-en", '1'), ("pt-BR", "language-pt-BR", '2')].map(
                    |(lang, label, key)| {
                        (
                            marked(self.language == lang, &messages.get(label)),
                            Action::Key(KeyCode::Char(key)),
                            self.language == lang,
                        )
                    },
                ),
            );
        } else if !matches!(self.step, Step::Profile) {
            let cursor = if ascii { "_" } else { "▏" };
            let field = inner(4, 3);
            let line = ratatui::text::Line::from(format!("{value}{cursor}"));
            let width = line.width();
            let value = Paragraph::new(line).block(
                crate::view::block(String::new(), ascii)
                    .border_style(Style::new().fg(theme::ACCENT)),
            );
            // Keep the end of a long value and its insertion point visible.
            let offset = u16::try_from(width)
                .unwrap_or(u16::MAX)
                .saturating_sub(field.width.saturating_sub(2));
            frame.render_widget(value.scroll((0, offset)), field);
        }
        if let Some(key) = self.error {
            frame.render_widget(
                Paragraph::new(messages.get(key))
                    .style(theme::surface().fg(theme::WARNING))
                    .wrap(Wrap { trim: true }),
                inner(7, 2),
            );
        }
        self.profile_choices(frame, scene, area, messages);
        self.controls(frame, messages, scene, area);
    }

    fn controls(&self, frame: &mut Frame, m: &Messages, scene: &mut Scene, area: Rect) {
        let buttons = Rect::new(area.x + 1, area.bottom() - 2, area.width - 2, 1);
        let primary = match self.step {
            Step::Confirm if self.account => "account-title",
            Step::Profile => "setup-review",
            Step::Review => "setup-create",
            _ => "setup-next",
        };
        let mut actions = vec![(m.get(primary), Action::Key(KeyCode::Enter), true)];
        if !(matches!(self.step, Step::Language)
            || self.account && matches!(self.step, Step::Login))
        {
            actions.push((m.get("ac-back"), Action::Key(KeyCode::F(3)), false));
        }
        actions.push((m.get("desk-cancel"), Action::Key(KeyCode::Esc), false));
        scene.buttons(frame, buttons, actions);
    }

    fn review(
        &mut self,
        frame: &mut Frame,
        m: &Messages,
        area: Rect,
        scene: &mut Scene,
        ascii: bool,
    ) {
        use crate::dashboard::{row, safe_text};
        frame.render_widget(crate::view::block(m.get("setup-review"), ascii), area);
        let mut rows = vec![
            row(
                m,
                "setup-library-value",
                Some(crate::dashboard::text(&self.name)),
            ),
            row(m, "setup-login-value", Some(self.login.clone())),
            row(m, "setup-profile-value", Some(m.get(self.chosen().label()))),
        ];
        if let Some(d) = &self.destination {
            if let Some(rule) = d.loan_rules.get(self.profile) {
                rows.push(rule.line(m).into());
            }
            rows.extend([
                row(
                    m,
                    "setup-data-value",
                    Some(safe_text(&d.directory.to_string_lossy(), 4096)),
                ),
                row(
                    m,
                    "setup-config-value",
                    Some(safe_text(&d.config.to_string_lossy(), 4096)),
                ),
                row(m, "setup-listen-value", Some(d.listen.to_string())),
                row(
                    m,
                    "setup-space-value",
                    d.available.map(crate::backup_center::bytes),
                ),
            ]);
        }
        rows.push(m.get("setup-review-help").into());
        let body = Rect::new(area.x + 2, area.y + 1, area.width - 4, area.height - 5);
        let para = Paragraph::new(rows).wrap(Wrap { trim: false });
        let limit = u16::try_from(para.line_count(body.width))
            .unwrap_or(u16::MAX)
            .saturating_sub(body.height);
        self.offset = self.offset.min(limit);
        frame.render_widget(para.scroll((self.offset, 0)), body);
        if limit > 0 {
            scene.buttons(
                frame,
                Rect::new(area.x + 1, area.bottom() - 4, area.width - 2, 1),
                [("bc-prev", KeyCode::PageUp), ("bc-next", KeyCode::PageDown)]
                    .map(|(k, c)| (m.get(k), Action::Key(c), false)),
            );
        }
        self.controls(frame, m, scene, area);
    }
    fn profile_choices(
        &self,
        frame: &mut Frame,
        scene: &mut Scene,
        area: Rect,
        messages: &Messages,
    ) {
        if !matches!(self.step, Step::Profile) || area.height < 8 {
            return;
        }
        let fixed = self.destination.as_ref().and_then(|d| d.fixed_profile);
        let choices: Vec<_> = SetupProfile::ALL
            .into_iter()
            .zip('0'..='4')
            .enumerate()
            .filter(|(index, _)| fixed.is_none() || self.profile == *index)
            .map(|(index, (profile, key))| {
                let chosen = self.profile == index;
                (
                    marked(chosen, &messages.get(profile.label())),
                    Action::Key(KeyCode::Char(key)),
                    chosen,
                )
            })
            .collect();
        let beside = Rect::new(
            area.x + 1,
            area.bottom() - 4,
            area.width.saturating_sub(2),
            1,
        );
        let rows = u16::try_from(choices.len()).unwrap_or(4);
        if area.height < 8 + rows {
            // A very short window has no room for a list.
            scene.buttons(frame, beside, choices);
            return;
        }
        // Same width for all, so that the marks line up in the centered buttons.
        let width = |label: &str| ratatui::text::Line::from(label).width();
        let widest = choices.iter().map(|(label, ..)| width(label)).max();
        for (y, (label, action, chosen)) in (area.y + 5..).zip(choices) {
            let rest = widest.unwrap_or(0).saturating_sub(width(&label));
            let choice = (label + &" ".repeat(rest), action, chosen);
            let line = Rect::new(area.x + 2, y, 36.min(area.width.saturating_sub(4)), 1);
            scene.buttons(frame, line, [choice]);
        }
    }
}

/// The mark that tells the chosen option apart without color.
fn marked(chosen: bool, label: &str) -> String {
    format!("{} {label}", if chosen { "(*)" } else { "( )" })
}

fn fits(size: Size) -> bool {
    size.width >= 38 && size.height >= 10
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_hidden_confirmation_cannot_create_an_institution() {
        let mut wizard = Wizard {
            account: false,
            login: "admin".into(),
            step: Step::Profile,
            language: "en",
            password_rule: None,
            destination: None,
            offset: 0,
            name: "Library".into(),
            password: Zeroizing::new(String::new()),
            confirm: Zeroizing::new(String::new()),
            profile: 0,
            error: None,
        };
        let enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
        assert!(!wizard.handle(enter, Size::new(37, 10)));
        assert!(!wizard.handle(enter, Size::new(80, 9)));
        assert!(!wizard.handle(enter, Size::new(38, 10)));
        assert!(wizard.handle(enter, Size::new(38, 10)));
    }

    #[test]
    fn a_password_the_program_refuses_says_why_and_stays_to_be_changed() {
        let mut wizard = Wizard {
            step: Step::Password,
            login: "ana".into(),
            name: "Library".into(),
            password: Zeroizing::new("ana12345".into()),
            password_rule: Some(|password, login, name| {
                assert_eq!((login, name), ("ana", "Library"));
                password
                    .starts_with(login)
                    .then_some("setup-password-is-login")
            }),
            ..Wizard::default()
        };
        let enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
        let size = Size::new(80, 30);
        assert!(!wizard.handle(enter, size));
        assert_eq!(wizard.error, Some("setup-password-is-login"));
        assert!(matches!(wizard.step, Step::Password));
        wizard.password = Zeroizing::new("sunflowers at the window".into());
        assert!(!wizard.handle(enter, size));
        assert_eq!(wizard.error, None);
        assert!(matches!(wizard.step, Step::Confirm));
        for lang in ["en", "pt-BR"] {
            let messages = Messages::new(lang).unwrap();
            for key in [
                "setup-password-is-login",
                "setup-password-is-library",
                "setup-password-common",
            ] {
                assert_ne!(messages.get(key), key);
            }
        }
    }

    /// The review says which loan rule the library starts with, by profile, except where a
    /// backup replaces everything (docs/specs/circulation/rules.md, item 22).
    #[test]
    fn the_review_shows_the_loan_rule_of_the_profile() {
        let rule = |loans| SetupLoanRule {
            loans,
            days: 14,
            renewals: 3,
            holds: loans,
        };
        let messages = Messages::new("en").unwrap();
        let review = |profile| {
            let mut wizard = Wizard {
                step: Step::Review,
                profile,
                destination: Some(SetupDestination {
                    directory: "data".into(),
                    config: "server.toml".into(),
                    listen: "127.0.0.1:8080".parse().unwrap(),
                    available: None,
                    fixed_profile: None,
                    password_rule: |_, _, _| None,
                    loan_rules: [rule(5), rule(5), rule(3), rule(5), rule(5)],
                }),
                ..Wizard::default()
            };
            let backend = ratatui::backend::TestBackend::new(160, 30);
            let mut terminal = ratatui::Terminal::new(backend).unwrap();
            terminal
                .draw(|frame| wizard.draw(frame, &messages, &mut Scene::for_terminal(), true))
                .unwrap();
            let buffer = terminal.backend().buffer().clone();
            buffer
                .content()
                .iter()
                .map(ratatui::buffer::Cell::symbol)
                .collect::<String>()
        };
        assert!(review(0).contains("up to 5 loans of 14 days"));
        assert!(review(2).contains("up to 3 loans of 14 days"));
    }

    /// Every profile is readable whole and the chosen one is marked without color.
    #[test]
    fn the_profiles_are_listed_whole_and_the_chosen_one_is_marked() {
        for (language, last) in [
            ("en", "Specialized library"),
            ("pt-BR", "Biblioteca especializada"),
        ] {
            let messages = Messages::new(language).unwrap();
            for (width, height) in [(80, 18), (80, 24), (160, 50)] {
                let mut wizard = Wizard {
                    step: Step::Profile,
                    profile: 4,
                    ..Wizard::default()
                };
                let backend = ratatui::backend::TestBackend::new(width, height);
                let mut terminal = ratatui::Terminal::new(backend).unwrap();
                terminal
                    .draw(|frame| {
                        wizard.draw(frame, &messages, &mut Scene::for_terminal(), true);
                    })
                    .unwrap();
                let shown: String = terminal
                    .backend()
                    .buffer()
                    .content()
                    .iter()
                    .map(ratatui::buffer::Cell::symbol)
                    .collect();
                assert!(shown.contains(&format!("(*) {last}")), "{width}x{height}");
                assert_eq!(shown.matches("( )").count(), 4);
            }
        }
    }
}
