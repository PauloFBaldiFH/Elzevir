// SPDX-License-Identifier: GPL-3.0-or-later
//! Read-only installation overview used before an operational session is available.
use crate::{
    Messages, Panel, Section,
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
    /// A configured database is absent or empty.
    MissingDatabase,
    /// A configured database cannot be read: it is damaged, or of a newer version.
    DamagedDatabase,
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
    /// Whether a backup can become the library here: nothing exists yet, or the library
    /// that existed has no database to open.
    #[must_use]
    pub fn can_restore(&self) -> bool {
        (self.issue == InstallationIssue::New || self.lost_database())
            && !self.running
            && !self.managed
    }

    /// Whether the library exists and its database is gone or unreadable.
    pub(crate) fn lost_database(&self) -> bool {
        matches!(
            self.issue,
            InstallationIssue::MissingDatabase | InstallationIssue::DamagedDatabase
        )
    }

    /// The one place for guidance: what was found, and the single next step of this section.
    pub(crate) fn content(&self, panel: &Panel, m: &Messages) -> Content {
        let section = panel.section;
        if section == Section::Backup && self.can_restore() {
            return restore(panel, self, m);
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
            InstallationIssue::DamagedDatabase => "inspect-bad-db",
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
            (Section::Diagnostics | Section::Dashboard, _) if self.lost_database() => {
                if self.issue == InstallationIssue::MissingDatabase {
                    "inspect-db-next"
                } else {
                    "inspect-bad-db-next"
                }
            }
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

/// The backup becomes the library: choose the file, see what it holds, confirm.
fn restore(panel: &Panel, inspection: &Inspection, m: &Messages) -> Content {
    let (last, folder) = if inspection.lost_database() {
        ("inspect-restore-kept", "inspect-restore-same-folder")
    } else {
        ("inspect-restore-cloud", "inspect-restore-folder")
    };
    let ops = panel.observed_operations();
    let pending = panel.diagnostics.pending;
    let review = ops.and_then(|o| o.review.as_ref()).filter(|_| !pending);
    let (heading, tint) = if panel.creating_library() {
        ("inspect-restore-running", theme::WARNING)
    } else {
        ("desk-restore", theme::TEXT)
    };
    let chosen = if pending {
        vec![Line::from(m.get("op-pending"))]
    } else if let Some(review) = review {
        vec![
            Line::from(text(&review.file)),
            Line::from(m.values(
                "inspect-restore-made",
                &[("value", m.time(&review.created))],
            )),
        ]
    } else {
        let result = ops.and_then(|o| o.result);
        vec![Line::from(m.get(result.unwrap_or("inspect-restore-none")))]
    };
    let state = |enabled| {
        if pending {
            Availability::Busy
        } else if enabled {
            Availability::Enabled
        } else {
            Availability::Disabled
        }
    };
    let (choose, apply) = if review.is_some() {
        (Variant::Secondary, Variant::Primary)
    } else {
        (Variant::Primary, Variant::Secondary)
    };
    Content {
        heading: (m.get(heading), tint),
        cards: vec![
            Card::new(
                "inspect-restore-steps",
                Side::Full,
                [
                    "inspect-restore-choose",
                    "inspect-restore-check",
                    "inspect-restore-accounts",
                    last,
                ]
                .map(|key| Line::from(m.get(key)))
                .into(),
            ),
            Card::new("inspect-restore-file", Side::Left, chosen),
            Card::new(
                folder,
                Side::Right,
                vec![Line::from(text(&inspection.location))],
            ),
        ],
        commands: vec![
            Command::new("restore-select", 'o', choose, state(true)),
            Command::new("restore-review", 'r', apply, state(review.is_some())),
            Command {
                label: "ac-back",
                action: Action::Key(KeyCode::Esc),
                shortcut: None,
                variant: Variant::Secondary,
                state: Availability::Enabled,
            },
        ],
    }
}
