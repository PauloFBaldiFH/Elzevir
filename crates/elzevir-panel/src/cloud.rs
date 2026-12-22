// SPDX-License-Identifier: GPL-3.0-or-later
//! Pure cloud-connection forms and safe provider observations.

use crate::{Weekdays, operations::DAYS};

/// Destination shown in the confirmation and checked again by the worker.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CloudTarget {
    /// Plan identity.
    pub plan: String,
    /// Connection identity.
    pub connection: String,
    /// Relative folder.
    pub folder: String,
}
/// Work against one explicitly selected destination.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum RemoteCommand {
    /// Create a new backup for the selected plan.
    Create,
    /// List a one-based page.
    Browse(u16),
    /// Download the selected encrypted artifact.
    Download(String),
    /// Send an existing local artifact.
    Send(String),
}
/// Bounded result of an explicit remote folder inspection.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct RemotePage {
    /// Exact destination inspected.
    pub target: CloudTarget,
    /// Current one-based page.
    pub page: u16,
    /// Number of pages including an empty page.
    pub pages: u16,
    /// Object identity and encrypted size.
    pub files: Vec<(String, u64)>,
    /// Zstandard IDs on this page. Older cached pages contain age files.
    #[serde(default)]
    pub zstandard: Vec<String>,
    /// Available quota, when reported by the provider.
    pub free: Option<u64>,
}

impl RemotePage {
    /// Reviewed filename on this page.
    #[must_use]
    pub fn filename(&self, id: &str) -> String {
        if self.zstandard.iter().any(|key| key == id) {
            crate::BackupFormat::Zstandard
        } else {
            crate::BackupFormat::Age
        }
        .filename(id)
    }

    pub(crate) fn selected_index(
        &self,
        selection: Option<&(CloudTarget, String)>,
    ) -> Option<usize> {
        let (target, id) = selection?;
        if *target != self.target {
            return None;
        }
        self.files.iter().position(|(file, _)| file == id)
    }
}

/// Confirmed cloud connection intention; sensitive values have no debug representation.
#[derive(Clone, PartialEq, Eq)]
pub enum CloudOperation {
    /// Authorize the first `WebDAV` folder for manual backups.
    ConfigureWebdav {
        /// HTTPS folder URL.
        endpoint: String,
        /// Account name.
        username: String,
        /// Masked during editing and excluded from debug output.
        password: zeroize::Zeroizing<String>,
        /// Identity of the folder in use that this one takes the place of.
        replaces: Option<String>,
    },
    /// Authorize the first bucket of an S3-compatible service for manual backups.
    ConfigureS3 {
        /// HTTPS address of the service.
        endpoint: String,
        /// Bucket name, optionally followed by a folder: `name/folder`.
        bucket: String,
        /// Region, for a service that asks for one.
        region: String,
        /// Access key ID.
        key: String,
        /// Secret access key. Masked during editing and excluded from debug output.
        secret: zeroize::Zeroizing<String>,
        /// Identity of the folder in use that this one takes the place of.
        replaces: Option<String>,
    },
    /// Choose a person's own Google Drive. The next form asks for the code of their account.
    ChooseGoogle {
        /// Also send the daily backups there.
        daily: bool,
        /// Identity of the folder in use that this one takes the place of.
        replaces: Option<String>,
    },
    /// Ask for a link that lets Elzevir keep backups in a person's own Google Drive.
    AuthorizeGoogle {
        /// ID of the code that the person generated in their account. Empty with the secret,
        /// the code in use authorizes again.
        id: String,
        /// Secret of the same code. Masked during editing and excluded from debug output.
        secret: zeroize::Zeroizing<String>,
        /// Also send the daily backups there.
        daily: bool,
        /// Identity of the folder in use that this one takes the place of.
        replaces: Option<String>,
    },
    /// Hand over the address of the page that did not open in a browser on another computer.
    AnswerGoogle {
        /// The link that waits for this answer.
        link: String,
        /// What the operator copied from the browser.
        address: zeroize::Zeroizing<String>,
    },
    /// Wait for the person to turn Google Drive on in their account.
    EnableGoogle {
        /// The page of Google that turns it on.
        link: String,
    },
    /// Stop waiting for the authorization of Google Drive.
    LeaveGoogle {
        /// The link that waits.
        link: String,
    },
    /// Look in the remote folder for backups that this computer does not know.
    FindCopies {
        /// Identity of the folder in use.
        binding: String,
    },
    /// Change the daily copy policy for a reviewed folder.
    DailyWebdav {
        /// Account and folder shown on confirmation.
        destination: String,
        /// Identity of the reviewed folder.
        binding: String,
        /// Desired daily copy setting.
        enabled: bool,
    },
    /// Copy a selected archive to the reviewed `WebDAV` folder.
    StoreObject {
        /// Managed archive identifier.
        id: String,
        /// Format shown when the operator reviewed the file.
        format: crate::BackupFormat,
        /// Display name of the reviewed account and folder.
        destination: String,
        /// Identifies the reviewed storage configuration.
        binding: String,
    },
    /// Download a verified archive into a chosen folder.
    RecoverObject {
        /// Backup ID from the selected receipt.
        id: String,
        /// Account and folder displayed during confirmation.
        destination: String,
        /// Expected account and folder identity.
        binding: String,
        /// Existing output directory.
        folder: String,
    },
    /// Browse, transfer or retrieve at the reviewed destination.
    Remote(CloudTarget, RemoteCommand),
    /// Send one authenticated snapshot to the explicitly marked destinations.
    SendGroup(Vec<CloudTarget>, String),
    /// Refresh available rclone providers.
    Providers,
    /// Begin a provider-generated configuration session.
    Connect {
        /// Human-readable name.
        name: String,
        /// Rclone provider name.
        provider: String,
    },
    /// Configure an encryption wrapper around a ready managed connection.
    Crypt {
        /// Human-readable name.
        name: String,
        /// Base connection identity.
        parent: String,
        /// Relative encrypted folder.
        folder: String,
    },
    /// Answer the current provider-generated question.
    Answer {
        /// Connection identity.
        id: String,
        /// Expected private-question revision.
        revision: String,
        /// Private answer.
        value: String,
        /// Whether rendering must mask the answer.
        secret: bool,
    },
    /// Send and remove a fictitious test file.
    Test {
        /// Connection identity.
        id: String,
        /// Relative destination folder.
        folder: String,
    },
    /// Create or edit a cloud plan.
    Plan {
        /// Existing ID, empty for a new plan.
        id: String,
        /// Unique plan name.
        name: String,
        /// Ready connection ID.
        connection: String,
        /// Relative remote folder.
        folder: String,
        /// Retention count.
        keep: String,
        /// Optional HH:MM schedule.
        time: String,
        /// Days on which it runs.
        days: Weekdays,
        /// IANA zone.
        zone: String,
    },
    /// Run a plan immediately.
    RunPlan {
        /// Plan identity.
        id: String,
    },
    /// Disable a plan's schedule.
    DisablePlan {
        /// Plan identity.
        id: String,
    },
    /// Remove a plan while preserving remote artifacts.
    RemovePlan {
        /// Plan identity.
        id: String,
    },
    /// Remove a connection without deleting backups.
    RemoveConnection {
        /// Connection identity.
        id: String,
    },
}
/// The field that chooses between the services a remote folder can be in. The other
/// fields follow it.
pub(crate) const KIND: &str = "storage-kind";

/// Whether the daily backups also go to the Google Drive being authorized.
pub(crate) const GOOGLE_DAILY: &str = "google-daily";
/// The two parts of the code that a person generates in their Google account.
pub(crate) const GOOGLE_ID: &str = "google-id";
pub(crate) const GOOGLE_SECRET: &str = "google-secret";
/// Where a person generates it, for a desktop app that only their account can use.
pub const GOOGLE_KEY_PAGE: &str =
    "https://console.cloud.google.com/auth/overview/personal?apis=ws&clientType=desktop";

/// Both parts, from the file that Google offers when the code is generated.
pub(crate) fn google_file(text: &str) -> Option<(String, String)> {
    let value = |name: &str| {
        let rest = text.split_once(&format!("\"{name}\""))?.1;
        let rest = rest.trim_start().strip_prefix(':')?.trim_start();
        let (value, _) = rest.strip_prefix('"')?.split_once('"')?;
        (!value.is_empty() && value.len() <= 256).then(|| value.to_owned())
    };
    Some((value("client_id")?, value("client_secret")?))
}

impl std::fmt::Debug for CloudOperation {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("CloudOperation { .. }")
    }
}
impl CloudOperation {
    pub(crate) const fn key(&self) -> &'static str {
        match self {
            Self::RecoverObject { .. } => "storage-recover",
            Self::ConfigureWebdav { .. } | Self::ConfigureS3 { .. } | Self::ChooseGoogle { .. } => {
                "dav-configure"
            }
            Self::AuthorizeGoogle { .. } => "google-key-title",
            Self::EnableGoogle { .. } => "google-enable-title",
            Self::AnswerGoogle { .. } | Self::LeaveGoogle { .. } => "google-title",
            Self::DailyWebdav { enabled: true, .. } => "dav-enable",
            Self::DailyWebdav { enabled: false, .. } => "dav-pause",
            Self::StoreObject { .. } => "storage-copy",
            Self::FindCopies { .. } => "storage-find",
            Self::SendGroup(..) => "cloud-send-group",
            Self::Remote(_, cmd) => match cmd {
                RemoteCommand::Create => "cloud-run-plan",
                RemoteCommand::Browse(_) => "cloud-browse",
                RemoteCommand::Send(_) => "cloud-send",
                RemoteCommand::Download(_) => "cloud-download",
            },
            Self::Plan { id, .. } if !id.is_empty() => "schedule-edit-plan",
            Self::Plan { connection, .. } if !connection.is_empty() => "cc-new-plan",
            Self::Plan { .. } => "cloud-plan",
            Self::RunPlan { .. } => "cloud-run-plan",
            Self::DisablePlan { .. } => "cloud-disable-plan",
            Self::RemovePlan { .. } => "cloud-remove-plan",
            Self::RemoveConnection { .. } => "cloud-remove-connection",
            Self::Providers => "cloud-providers",
            Self::Connect { .. } => "cloud-connect",
            Self::Crypt { .. } => "cloud-crypt",
            Self::Answer { .. } => "cloud-answer-action",
            Self::Test { .. } => "cloud-test",
        }
    }
    /// What to know before connecting a remote folder. `None` for any other action.
    pub(crate) const fn setup_help(&self) -> Option<&'static str> {
        match self {
            Self::ConfigureWebdav { .. } => Some("dav-help"),
            Self::ConfigureS3 { .. } => Some("s3-help"),
            Self::ChooseGoogle { .. } => Some("google-help"),
            _ => None,
        }
    }

    /// The kind of remote folder this form authorizes, and the folder it takes the place of.
    pub(crate) fn folder_kind(&self) -> Option<(&'static str, Option<&str>)> {
        match self {
            Self::ConfigureWebdav { replaces, .. } => Some(("webdav", replaces.as_deref())),
            Self::ConfigureS3 { replaces, .. } => Some(("s3", replaces.as_deref())),
            Self::ChooseGoogle { replaces, .. } => Some(("google", replaces.as_deref())),
            _ => None,
        }
    }

    /// Whether this form still takes the place of the folder in use. `None` when it does not
    /// end in a remote folder.
    pub(crate) fn still_replaces(&self, current: Option<&str>) -> Option<bool> {
        let replaces = match self {
            Self::AuthorizeGoogle { replaces, .. } => replaces.as_deref(),
            _ => self.folder_kind()?.1,
        };
        Some(replaces == current)
    }

    /// The empty form that authorizes a remote folder of this kind.
    pub(crate) fn configure(kind: &str, replaces: Option<String>) -> Self {
        match kind {
            "s3" => Self::ConfigureS3 {
                endpoint: String::new(),
                bucket: String::new(),
                region: String::new(),
                key: String::new(),
                secret: zeroize::Zeroizing::default(),
                replaces,
            },
            "google" => Self::ChooseGoogle {
                daily: true,
                replaces,
            },
            _ => Self::ConfigureWebdav {
                endpoint: String::new(),
                username: String::new(),
                password: zeroize::Zeroizing::default(),
                replaces,
            },
        }
    }
    /// The remote folder the answers of [`Self::folder_fields`] describe.
    fn configured(
        mut values: impl Iterator<Item = String>,
        replaces: Option<String>,
    ) -> Option<Self> {
        let kind = values.next()?;
        if kind == "google" {
            return Some(Self::ChooseGoogle {
                daily: values.next()? == "yes",
                replaces,
            });
        }
        let endpoint = values.next()?.trim().to_owned();
        if kind == "s3" {
            return Some(Self::ConfigureS3 {
                endpoint,
                bucket: values.next()?.trim().to_owned(),
                key: values.next()?.trim().to_owned(),
                secret: zeroize::Zeroizing::new(values.next()?.trim().to_owned()),
                region: values.next()?.trim().to_owned(),
                replaces,
            });
        }
        Some(Self::ConfigureWebdav {
            endpoint,
            username: values.next()?,
            password: zeroize::Zeroizing::new(values.next()?),
            replaces,
        })
    }
    pub(crate) fn new_plan(connection: String, zone: &str) -> Self {
        Self::Plan {
            id: String::new(),
            name: String::new(),
            connection,
            folder: "Elzevir/backups".to_owned(),
            keep: "7".to_owned(),
            time: String::new(),
            days: Weekdays::default(),
            zone: zone.to_owned(),
        }
    }

    fn folder_fields(&self) -> (Vec<&'static str>, Vec<String>) {
        match self {
            Self::AuthorizeGoogle { id, secret, .. } => {
                let values = vec![id.clone(), secret.as_str().to_owned()];
                return (vec![GOOGLE_ID, GOOGLE_SECRET], values);
            }
            Self::AnswerGoogle { address, .. } => {
                return (vec!["google-address"], vec![address.as_str().to_owned()]);
            }
            Self::RecoverObject { folder, .. } => {
                return (vec!["storage-output-folder"], vec![folder.clone()]);
            }
            _ => {}
        }
        let kind = self.folder_kind().map_or("webdav", |(kind, _)| kind);
        let labels = match kind {
            "s3" => vec![
                KIND,
                "s3-url",
                "s3-bucket",
                "s3-key",
                "s3-secret",
                "s3-region",
            ],
            "google" => vec![KIND, GOOGLE_DAILY],
            _ => vec![KIND, "dav-url", "dav-user", "dav-password"],
        };
        let mut values = vec![String::new(); labels.len()];
        if let Some(first) = values.first_mut() {
            kind.clone_into(first);
        }
        if let (Self::ChooseGoogle { daily, .. }, Some(last)) = (self, values.last_mut()) {
            if *daily { "yes" } else { "no" }.clone_into(last);
        }
        (labels, values)
    }

    pub(crate) fn fields(&self) -> (Vec<&'static str>, Vec<String>) {
        match self {
            Self::SendGroup(_, id) | Self::Remote(_, RemoteCommand::Send(id)) => {
                (vec!["cloud-artifact"], vec![id.clone()])
            }
            Self::Remote(_, RemoteCommand::Browse(page)) => {
                (vec!["cloud-page"], vec![page.to_string()])
            }
            Self::Plan {
                id,
                name,
                connection,
                folder,
                keep,
                time,
                days,
                zone,
            } if !connection.is_empty() || !id.is_empty() => {
                let mut labels = vec!["cloud-plan-name"];
                let mut values = vec![name.clone()];
                if id.is_empty() {
                    labels.push("cloud-folder");
                    values.push(folder.clone());
                }
                labels.extend(["op-keep", "op-time", DAYS, "op-zone"]);
                values.extend([keep.clone(), time.clone(), days.digits(), zone.clone()]);
                (labels, values)
            }
            Self::Plan {
                id,
                name,
                connection,
                folder,
                keep,
                time,
                days,
                zone,
            } => (
                vec![
                    "cloud-plan-id-optional",
                    "cloud-plan-name",
                    "cloud-id",
                    "cloud-folder",
                    "op-keep",
                    "op-time",
                    DAYS,
                    "op-zone",
                ],
                vec![
                    id.clone(),
                    name.clone(),
                    connection.clone(),
                    folder.clone(),
                    keep.clone(),
                    time.clone(),
                    days.digits(),
                    zone.clone(),
                ],
            ),
            Self::RunPlan { id } | Self::DisablePlan { id } | Self::RemovePlan { id } => {
                (vec!["cloud-plan-id"], vec![id.clone()])
            }
            Self::RemoveConnection { id } => (vec!["cloud-id"], vec![id.clone()]),
            Self::RecoverObject { .. }
            | Self::ConfigureWebdav { .. }
            | Self::ConfigureS3 { .. }
            | Self::ChooseGoogle { .. }
            | Self::AuthorizeGoogle { .. }
            | Self::AnswerGoogle { .. } => self.folder_fields(),
            Self::Providers
            | Self::Remote(_, RemoteCommand::Create | RemoteCommand::Download(_))
            | Self::DailyWebdav { .. }
            | Self::StoreObject { .. }
            | Self::FindCopies { .. }
            | Self::EnableGoogle { .. }
            | Self::LeaveGoogle { .. } => (vec![], vec![]),
            Self::Connect { name, provider } => (
                vec!["cloud-name", "cloud-provider"],
                vec![name.clone(), provider.clone()],
            ),
            Self::Crypt {
                name,
                parent,
                folder,
            } => (
                vec!["cloud-name", "cloud-parent", "cloud-folder"],
                vec![name.clone(), parent.clone(), folder.clone()],
            ),
            Self::Answer { value, secret, .. } => (
                vec![if *secret {
                    "cloud-secret-answer"
                } else {
                    "cloud-answer"
                }],
                vec![value.clone()],
            ),
            Self::Test { id, folder } => (
                vec!["cloud-id", "cloud-folder"],
                vec![id.clone(), folder.clone()],
            ),
        }
    }
    fn finish_folder(self, mut values: impl Iterator<Item = String>) -> Option<Self> {
        Some(match self {
            Self::ConfigureWebdav { replaces, .. }
            | Self::ConfigureS3 { replaces, .. }
            | Self::ChooseGoogle { replaces, .. } => Self::configured(values, replaces)?,
            Self::AuthorizeGoogle {
                daily, replaces, ..
            } => Self::AuthorizeGoogle {
                id: values.next()?.trim().to_owned(),
                secret: zeroize::Zeroizing::new(values.next()?.trim().to_owned()),
                daily,
                replaces,
            },
            Self::AnswerGoogle { link, .. } => Self::AnswerGoogle {
                link,
                address: zeroize::Zeroizing::new(values.next()?),
            },
            _ => return None,
        })
    }

    pub(crate) fn finish(self, values: Vec<String>) -> Option<Self> {
        let mut values = values.into_iter();
        Some(match self {
            action @ (Self::ConfigureWebdav { .. }
            | Self::ConfigureS3 { .. }
            | Self::ChooseGoogle { .. }
            | Self::AuthorizeGoogle { .. }
            | Self::AnswerGoogle { .. }) => action.finish_folder(values)?,
            Self::RecoverObject {
                id,
                binding,
                destination,
                ..
            } => {
                let folder = values.next()?;
                if !std::path::Path::new(&folder).is_absolute() {
                    return None;
                }
                Self::RecoverObject {
                    id,
                    binding,
                    destination,
                    folder,
                }
            }
            action @ (Self::StoreObject { .. }
            | Self::FindCopies { .. }
            | Self::DailyWebdav { .. }
            | Self::EnableGoogle { .. }
            | Self::LeaveGoogle { .. }) => action,
            Self::SendGroup(targets, _) => Self::SendGroup(targets, values.next()?),
            Self::Remote(target, cmd) => Self::Remote(
                target,
                match cmd {
                    RemoteCommand::Create => RemoteCommand::Create,
                    RemoteCommand::Browse(_) => RemoteCommand::Browse(values.next()?.parse().ok()?),
                    RemoteCommand::Send(_) => RemoteCommand::Send(values.next()?),
                    RemoteCommand::Download(id) => RemoteCommand::Download(id),
                },
            ),
            Self::Plan {
                id,
                connection,
                folder,
                ..
            } if !id.is_empty() || !connection.is_empty() => Self::Plan {
                name: values.next()?,
                folder: if id.is_empty() {
                    values.next()?
                } else {
                    folder
                },
                id,
                connection,
                keep: values.next()?,
                time: values.next()?,
                days: Weekdays::from_digits(&values.next()?)?,
                zone: values.next()?,
            },
            Self::Plan { .. } => Self::Plan {
                id: values.next()?,
                name: values.next()?,
                connection: values.next()?,
                folder: values.next()?,
                keep: values.next()?,
                time: values.next()?,
                days: Weekdays::from_digits(&values.next()?)?,
                zone: values.next()?,
            },
            Self::RunPlan { .. } => Self::RunPlan { id: values.next()? },
            Self::DisablePlan { .. } => Self::DisablePlan { id: values.next()? },
            Self::RemovePlan { .. } => Self::RemovePlan { id: values.next()? },
            Self::RemoveConnection { .. } => Self::RemoveConnection { id: values.next()? },
            Self::Providers => Self::Providers,
            Self::Connect { .. } => Self::Connect {
                name: values.next()?,
                provider: values.next()?,
            },
            Self::Crypt { .. } => Self::Crypt {
                name: values.next()?,
                parent: values.next()?,
                folder: values.next()?,
            },
            Self::Answer {
                id,
                revision,
                secret,
                ..
            } => Self::Answer {
                id,
                revision,
                value: values.next()?,
                secret,
            },
            Self::Test { .. } => Self::Test {
                id: values.next()?,
                folder: values.next()?,
            },
        })
    }
}
/// Safe view of a configured or pending connection.
#[derive(Debug, Clone, serde::Serialize)]
pub struct CloudConnection {
    /// Connection identity.
    pub id: String,
    /// Human-readable name.
    pub name: String,
    /// Provider name.
    pub provider: String,
    /// Whether configuration finished.
    pub ready: bool,
    /// Most recent test failed.
    pub test_failed: bool,
    /// Most recent completed fictitious upload test.
    pub tested_at: Option<String>,
}
/// Next provider question, without its opaque state or secret defaults.
#[derive(Debug, Clone, serde::Serialize)]
pub struct CloudQuestion {
    /// Revision used to reject answers to a replaced question.
    pub revision: String,
    /// Connection identity.
    pub id: String,
    /// Provider field name.
    pub name: String,
    /// Static help from the provider catalog.
    pub help: String,
    /// Safe example values and descriptions.
    pub examples: Vec<(String, String)>,
    /// Default value, empty for sensitive fields.
    pub default: String,
    /// Whether the answer is private.
    pub secret: bool,
    /// Whether the preceding answer was refused.
    pub refused: bool,
}
/// Bounded cloud metadata; no credentials or provider state.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct CloudView {
    /// Most recent successful folder listing.
    pub remote: Option<RemotePage>,
    /// Transfers with their exact destination, identity and localized outcome.
    pub transfers: Vec<(CloudTarget, String, String)>,
    /// Private encrypted download available to the restore wizard.
    pub download: Option<(CloudTarget, std::path::PathBuf)>,
    /// Result of the most recent remote read.
    pub notice: Option<(CloudTarget, String)>,

    /// Provider names and static descriptions.
    pub providers: Vec<(String, String)>,
    /// Connection states.
    pub connections: Vec<CloudConnection>,
    /// Current configuration question.
    pub question: Option<CloudQuestion>,
    /// Configured cloud plans.
    pub plans: Vec<CloudPlan>,
}

/// Safe schedule and retention view of a cloud plan.
#[derive(Debug, Clone, serde::Serialize)]
pub struct CloudPlan {
    /// Plan identity.
    pub id: String,
    /// Unique plan name.
    pub name: String,
    /// Connection identity.
    pub connection: String,
    /// Relative remote folder.
    pub folder: String,
    /// Retention count.
    pub keep: u16,
    /// Daily time and IANA zone, absent if disabled.
    pub daily: Option<String>,
    /// Days of the week of that schedule.
    pub days: Weekdays,
    /// Previously configured time awaiting explicit review for unencrypted uploads.
    pub previous_daily: Option<String>,
    /// Verified copies still awaiting retention cleanup.
    pub retention_pending: bool,
}

impl CloudPlan {
    pub(crate) fn policy(&self, default_zone: &str) -> Option<CloudOperation> {
        let (time, zone) = match self.daily.as_deref().or(self.previous_daily.as_deref()) {
            Some(daily) => daily.split_once(' ')?,
            None => ("", default_zone),
        };
        Some(CloudOperation::Plan {
            id: self.id.clone(),
            name: self.name.clone(),
            connection: self.connection.clone(),
            folder: self.folder.clone(),
            keep: self.keep.to_string(),
            time: time.into(),
            days: self.days,
            zone: zone.into(),
        })
    }

    pub(crate) fn target(&self) -> CloudTarget {
        CloudTarget {
            plan: self.id.clone(),
            connection: self.connection.clone(),
            folder: self.folder.clone(),
        }
    }
}

pub(crate) fn shortcut(key: char, view: Option<&CloudView>, zone: &str) -> Option<CloudOperation> {
    Some(match key {
        'g' => CloudOperation::new_plan(String::new(), zone),
        'u' => CloudOperation::RunPlan { id: String::new() },
        'h' => CloudOperation::DisablePlan { id: String::new() },
        'G' => CloudOperation::RemovePlan { id: String::new() },
        'C' => CloudOperation::RemoveConnection { id: String::new() },
        'p' => CloudOperation::Providers,
        'c' => CloudOperation::Connect {
            name: String::new(),
            provider: String::new(),
        },
        'y' => CloudOperation::Crypt {
            name: String::new(),
            parent: String::new(),
            folder: "Elzevir".to_owned(),
        },
        't' => CloudOperation::Test {
            id: String::new(),
            folder: "Elzevir/tests".to_owned(),
        },
        'a' => {
            let question = view?.question.as_ref()?;
            CloudOperation::Answer {
                id: question.id.clone(),
                revision: question.revision.clone(),
                value: question.default.clone(),
                secret: question.secret,
            }
        }
        _ => return None,
    })
}

#[cfg(test)]
mod guided_creation_tests {
    use super::*;

    #[test]
    fn new_plan_with_selected_connection_pins_its_identity() {
        let mut op = shortcut('g', None, "UTC").unwrap();
        let CloudOperation::Plan { connection, .. } = &mut op else {
            panic!("expected a plan")
        };
        *connection = "a".repeat(32);
        let (labels, mut values) = op.fields();
        assert_eq!(
            labels,
            [
                "cloud-plan-name",
                "cloud-folder",
                "op-keep",
                "op-time",
                "op-days",
                "op-zone"
            ]
        );
        values[0] = "Archive".into();
        values[1] = "Daily".into();
        let Some(CloudOperation::Plan {
            id,
            name,
            connection,
            folder,
            ..
        }) = op.finish(values)
        else {
            panic!("incomplete form")
        };
        assert!(id.is_empty());
        assert_eq!(connection, "a".repeat(32));
        assert_eq!((name.as_str(), folder.as_str()), ("Archive", "Daily"));
    }
}
