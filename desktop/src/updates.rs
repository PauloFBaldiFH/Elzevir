// SPDX-License-Identifier: GPL-3.0-or-later
//! The window's own updates (`desktop-app.md`, "Updates"). The sidecar names
//! the release with the rule of `elzevir update` (`update --check`);
//! tauri-plugin-updater reads that release's `desktop-update.json`, verifies
//! the package's signature and installs it, after `update --prepare-package`
//! has stopped the server and taken a backup.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use serde::Deserialize;
use tauri::{AppHandle, Manager, Url};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::sidecar::{self, SidecarError};
use crate::{Event, Shell, lock};

const REPOSITORY: &str = "https://github.com/PauloFBaldiFH/Elzevir";
const MANIFEST: &str = "desktop-update.json";
/// The first check waits for the window to settle; then once a day.
const FIRST_CHECK: Duration = Duration::from_secs(30);
const CHECK_EVERY: Duration = Duration::from_hours(24);
/// `update --check` reads the release list with short network timeouts.
const CHECK_TIMEOUT: Duration = Duration::from_mins(1);
/// Stopping the server and backing up a large catalog takes a while.
const PREPARE_TIMEOUT: Duration = Duration::from_mins(30);
/// Largest report read from the sidecar; real ones are under 200 bytes.
const REPORT_LIMIT: usize = 4096;
/// Longest release tag, as `elzevir update` accepts it.
const TAG_LIMIT: usize = 40;

/// The report of `elzevir update --check`.
#[derive(Deserialize)]
struct Check {
    latest: Option<String>,
    newer: bool,
}

/// The part of the `elzevir update --prepare-package` report the window
/// needs; the backup's path stays in the panel's backup list.
#[derive(Debug, Deserialize, PartialEq, Eq)]
struct Prepared {
    /// Whether a running server was stopped.
    stopped: bool,
}

/// Why an update did not install.
#[derive(Debug, thiserror::Error)]
pub(crate) enum UpdateError {
    /// No update is waiting, or one is already installing.
    #[error("no update is waiting")]
    NothingWaiting,
    /// The sidecar failed to stop the server or back up.
    #[error("{0}")]
    Prepare(#[from] SidecarError),
    /// The plugin failed to download or verify the package; nothing changed.
    #[error("{0}")]
    Package(#[from] tauri_plugin_updater::Error),
    /// The package did not install after the server was prepared.
    #[error("{error}")]
    Install {
        /// What the plugin reported.
        error: tauri_plugin_updater::Error,
        /// Whether the server had been stopped for it.
        stopped: bool,
    },
}

/// The update found, kept until the operator installs it.
#[derive(Default)]
pub(crate) struct Updates {
    waiting: Mutex<Option<Update>>,
    installing: AtomicBool,
}

impl Updates {
    /// The version waiting to be installed, for a bar that loads again.
    pub(crate) fn waiting(&self) -> Option<String> {
        lock(&self.waiting)
            .as_ref()
            .map(|update| update.version.clone())
    }
}

/// The release tag the sidecar offers when it is newer than this version.
fn offered(report: &[u8]) -> Option<String> {
    let check: Check = serde_json::from_slice(report).ok()?;
    check.latest.filter(|tag| check.newer && valid_tag(tag))
}

/// A tag as `elzevir update` accepts it: `v`, then digits, letters, dots and
/// hyphens, so it cannot leave the release's download path.
fn valid_tag(tag: &str) -> bool {
    tag.len() <= TAG_LIMIT
        && tag.strip_prefix('v').is_some_and(|rest| {
            rest.starts_with(|first: char| first.is_ascii_digit())
                && rest
                    .chars()
                    .all(|letter| letter.is_ascii_alphanumeric() || matches!(letter, '.' | '-'))
        })
}

/// Where the manifest of a release is.
fn manifest(tag: &str) -> Option<Url> {
    if !valid_tag(tag) {
        return None;
    }
    Url::parse(&format!("{REPOSITORY}/releases/download/{tag}/{MANIFEST}")).ok()
}

fn prepared(report: &[u8]) -> Result<Prepared, SidecarError> {
    serde_json::from_slice(report).map_err(|_| SidecarError::Report)
}

/// Checks now and then once a day, telling the bar about a new version.
pub(crate) fn spawn(app: AppHandle, program: PathBuf) -> std::io::Result<()> {
    thread::Builder::new()
        .name("elzevir-updates".into())
        .spawn(move || {
            thread::sleep(FIRST_CHECK);
            loop {
                check(&app, &program);
                thread::sleep(CHECK_EVERY);
            }
        })
        .map(drop)
}

/// One check. Failures stay silent: the network may be down, and the next
/// check tries again.
fn check(app: &AppHandle, program: &Path) {
    let shell = app.state::<Shell>();
    if shell.updates.installing.load(Ordering::SeqCst) {
        return;
    }
    let Ok(report) = sidecar::run(program, &["update", "--check"], CHECK_TIMEOUT, REPORT_LIMIT)
    else {
        return;
    };
    let Some(address) = offered(&report).as_deref().and_then(manifest) else {
        return;
    };
    let found = tauri::async_runtime::block_on(async {
        app.updater_builder()
            .endpoints(vec![address])?
            .build()?
            .check()
            .await
    });
    let Ok(Some(update)) = found else {
        return;
    };
    let version = update.version.clone();
    let known = shell.updates.waiting().as_deref() == Some(version.as_str());
    *lock(&shell.updates.waiting) = Some(update);
    if !known {
        shell.tell(Event::Update {
            text: shell.messages.update_available(&version),
        });
    }
}

/// Installs the waiting update on a thread of its own, telling the bar how
/// it goes. On success the window closes (Windows, where the installer takes
/// over) or starts again in the new version.
pub(crate) fn install(app: &AppHandle) -> Result<(), UpdateError> {
    let shell = app.state::<Shell>();
    if shell.updates.installing.swap(true, Ordering::SeqCst) {
        return Err(UpdateError::NothingWaiting);
    }
    let Some(update) = lock(&shell.updates.waiting).take() else {
        shell.updates.installing.store(false, Ordering::SeqCst);
        return Err(UpdateError::NothingWaiting);
    };
    let app = app.clone();
    let spawned = thread::Builder::new()
        .name("elzevir-update".into())
        .spawn(move || {
            let shell = app.state::<Shell>();
            shell.tell(Event::Updating {
                text: shell.messages.updating(&update.version),
            });
            match apply(&app, &update) {
                Ok(()) => app.restart(),
                Err(error) => {
                    shell.tell(Event::UpdateFailed {
                        text: shell.messages.update_error(&error),
                    });
                    *lock(&shell.updates.waiting) = Some(update);
                    shell.updates.installing.store(false, Ordering::SeqCst);
                }
            }
        });
    if spawned.is_err() {
        shell.updates.installing.store(false, Ordering::SeqCst);
    }
    spawned
        .map(drop)
        .map_err(|error| SidecarError::Start(error).into())
}

/// Downloads and verifies first, so a failed download leaves the server
/// running; then ends the panel, stops the server, backs up and installs.
fn apply(app: &AppHandle, update: &Update) -> Result<(), UpdateError> {
    let shell = app.state::<Shell>();
    let program = shell.program.clone().ok_or(UpdateError::NothingWaiting)?;
    let package = tauri::async_runtime::block_on(update.download(|_received, _total| {}, || {}))?;
    // The panel runs the sidecar, which the package replaces.
    shell.panel.close();
    let report = sidecar::run(
        &program,
        &["update", "--prepare-package"],
        PREPARE_TIMEOUT,
        REPORT_LIMIT,
    )?;
    let Prepared { stopped } = prepared(&report)?;
    update
        .install(package)
        .map_err(|error| UpdateError::Install { error, stopped })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_newer_release_with_a_plain_tag_is_offered() {
        let report = |latest: &str, newer: bool| {
            format!(r#"{{"schema":1,"current":"0.1.0-alpha.2","latest":{latest},"newer":{newer}}}"#)
        };
        assert_eq!(
            offered(report(r#""v0.1.0-alpha.3""#, true).as_bytes()).as_deref(),
            Some("v0.1.0-alpha.3")
        );
        assert!(offered(report(r#""v0.1.0-alpha.2""#, false).as_bytes()).is_none());
        assert!(offered(report("null", false).as_bytes()).is_none());
        assert!(offered(report(r#""v1.0.0/../../x""#, true).as_bytes()).is_none());
        assert!(offered(b"elzevir: no network").is_none());
    }

    #[test]
    fn the_manifest_is_the_releases_own_asset() {
        assert_eq!(
            manifest("v0.2.0").unwrap().as_str(),
            "https://github.com/PauloFBaldiFH/Elzevir/releases/download/v0.2.0/desktop-update.json"
        );
        for refused in [
            "0.2.0",
            "v",
            "vx",
            "v1.0.0?x=1",
            "v1.0.0#x",
            "v1.0.0 x",
            &format!("v1.{}", "0".repeat(40)),
        ] {
            assert!(manifest(refused).is_none(), "{refused}");
        }
    }

    #[test]
    fn the_prepare_report_says_whether_the_server_stopped() {
        let report = br#"{"backup":"/home/reader/.local/share/elzevir/backups/elzevir-1.age","schema":1,"stopped":true}"#;
        assert_eq!(prepared(report).unwrap(), Prepared { stopped: true });
        let nothing = prepared(br#"{"backup":null,"schema":1,"stopped":false}"#).unwrap();
        assert_eq!(nothing, Prepared { stopped: false });
        assert!(prepared(b"not json").is_err());
    }
}
