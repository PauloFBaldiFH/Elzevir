// SPDX-License-Identifier: GPL-3.0-or-later
//! Read-only installation overview used before an operational session is available.
use crate::{
    Messages, Section,
    dashboard::text,
    sections::{Card, Command, Content, Side},
    ui::{Action, Availability, Variant, theme},
};
use ratatui::{crossterm::event::KeyCode, text::Line};

/// Reason the normal personal startup was deferred.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallationIssue {
    /// Empty default destination suitable for the existing initializer.
    New,
    /// Existing database without configuration.
    Legacy,
    /// Configuration exists but cannot be loaded.
    InvalidConfig,
    /// A configured database is absent.
    MissingDatabase,
    /// A read under the institution lock found no administrator.
    MissingAdministrator,
    /// Inspection could not establish safe startup.
    Unavailable,
}

/// An explicit operator choice made in local inspection mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectionAction {
    /// Start the initializer for a new destination.
    Create,
    /// Initialize an empty personal destination, then open the offline restore page.
    PrepareRestore,
    /// Attach to the already running server.
    Connect,
}

/// Evidence obtained before starting services or opening an institution for writing.
#[derive(Debug)]
pub struct Inspection {
    /// Local path that needs the operator's attention.
    pub location: String,
    /// Result of the installation inspection.
    pub issue: InstallationIssue,
    /// A live server was confirmed by local discovery.
    pub running: bool,
    /// Service control belongs to the host instead of this operator.
    pub managed: bool,
    /// Admin membership observed under the existing lock.
    pub administrator: Option<bool>,
}

impl Inspection {
    pub(crate) fn can_prepare_restore(&self) -> bool {
        self.issue == InstallationIssue::New && !self.running && !self.managed
    }

    /// The one place for guidance: what was found, and the single next step of this section.
    pub(crate) fn content(&self, section: Section, m: &Messages) -> Content {
        let back = Command {
            label: "ac-back",
            action: Action::Key(KeyCode::Esc),
            shortcut: None,
            variant: Variant::Secondary,
            state: Availability::Enabled,
        };
        if section == Section::Backup && self.can_prepare_restore() {
            return Content {
                heading: (m.get("desk-restore"), theme::TEXT),
                cards: vec![Card::new(
                    "inspect-restore-steps",
                    Side::Full,
                    [
                        "inspect-restore-create",
                        "inspect-restore-check",
                        "inspect-restore-accounts",
                        "inspect-restore-cancel",
                    ]
                    .map(|key| Line::from(m.get(key)))
                    .into(),
                )],
                commands: vec![
                    Command::new(
                        "inspect-restore-prepare",
                        'c',
                        Variant::Primary,
                        Availability::Enabled,
                    ),
                    back,
                ],
            };
        }
        let fresh = self.issue == InstallationIssue::New;
        let tint = if fresh { theme::ACCENT } else { theme::WARNING };
        let status = if self.running {
            "inspect-active"
        } else if fresh {
            "inspect-empty"
        } else {
            "inspect-review"
        };
        let reason = match self.issue {
            InstallationIssue::New => "inspect-new",
            InstallationIssue::MissingAdministrator => "inspect-no-admin",
            InstallationIssue::Legacy => "inspect-legacy",
            InstallationIssue::MissingDatabase => "inspect-no-db",
            InstallationIssue::InvalidConfig => "inspect-config",
            InstallationIssue::Unavailable => "inspect-unknown",
        };
        let help = match (section, self.issue) {
            (Section::Diagnostics | Section::Settings, InstallationIssue::New) => {
                "inspect-new-help"
            }
            (Section::Diagnostics | Section::Settings, InstallationIssue::MissingAdministrator) => {
                "inspect-admin-help"
            }
            (Section::Diagnostics, InstallationIssue::Legacy) => "inspect-legacy-next",
            (Section::Diagnostics, InstallationIssue::InvalidConfig) => "inspect-config-next",
            (Section::Diagnostics, InstallationIssue::MissingDatabase) => "inspect-db-next",
            (Section::Diagnostics, InstallationIssue::Unavailable) => "inspect-preserve",
            (Section::Settings, _) => match self.administrator {
                Some(true) => "inspect-admin-present",
                Some(false) => "inspect-admin-help",
                None => "inspect-preserve",
            },
            _ => "inspect-section-later",
        };
        let action = match section {
            Section::Settings if fresh => Some(("inspect-create", 'c')),
            Section::Settings if self.running => Some(("inspect-connect", 'c')),
            Section::Settings => None,
            _ => Some(("inspect-go-settings", 'g')),
        };
        Content {
            heading: (m.get(status), tint),
            cards: vec![
                Card::new(
                    "inspect-installation",
                    Side::Left,
                    vec![
                        Line::from(m.get(reason)),
                        Line::default(),
                        Line::from(text(&self.location)),
                    ],
                ),
                Card::new("inspect-next", Side::Right, vec![Line::from(m.get(help))]),
            ],
            commands: action
                .map(|(label, key)| {
                    Command::new(label, key, Variant::Primary, Availability::Enabled)
                })
                .into_iter()
                .collect(),
        }
    }
}
