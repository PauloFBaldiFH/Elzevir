// SPDX-License-Identifier: GPL-3.0-or-later
//! The `elzevir` program the shell drives: where it is, and the addresses its
//! `status --json` reports. The shell never opens the database.

use std::env;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use serde::Deserialize;
use tauri::Url;

const PROGRAM: &str = if cfg!(windows) {
    "elzevir.exe"
} else {
    "elzevir"
};

/// Largest status report read; a real one is a few hundred bytes.
const STATUS_LIMIT: usize = 64 * 1024;

/// Time `elzevir stop` gets before the window reports it as failed.
const STOP_TIMEOUT: Duration = Duration::from_mins(1);

/// Most of the error text of `elzevir` shown in the bar.
const MESSAGE_LIMIT: usize = 512;

/// Why a run of `elzevir` failed.
#[derive(Debug, thiserror::Error)]
pub(crate) enum SidecarError {
    /// The program could not be started.
    #[error("{0}")]
    Start(#[from] std::io::Error),
    /// It did not finish in time; it goes on in the background.
    #[error("no answer in {} seconds", .0.as_secs())]
    Timeout(Duration),
    /// It finished with an error, given in its own words.
    #[error("{0}")]
    Refused(String),
    /// Its report was larger than allowed or not what the window reads.
    #[error("unexpected report")]
    Report,
}

/// Stops the server with `elzevir stop`, the clean shutdown of the
/// administration channel (ADR 0005).
pub(crate) fn stop(program: &Path) -> Result<(), SidecarError> {
    run(program, &["stop"], STOP_TIMEOUT, 0).map(drop)
}

/// Runs `elzevir --no-self-update <arguments>` without a console and returns
/// what it printed, at most `limit` bytes. A run that takes longer than
/// `timeout` is left to finish on its own.
pub(crate) fn run(
    program: &Path,
    arguments: &[&str],
    timeout: Duration,
    limit: usize,
) -> Result<Vec<u8>, SidecarError> {
    let mut command = Command::new(program);
    command
        .arg("--no-self-update")
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(if limit == 0 {
            Stdio::null()
        } else {
            Stdio::piped()
        })
        .stderr(Stdio::piped());
    hide_console(&mut command);
    let child = command.spawn()?;
    let (sender, receiver) = mpsc::channel();
    thread::Builder::new()
        .name("elzevir-run".into())
        .spawn(move || {
            // The receiver is gone only after a timeout, and then nobody waits.
            drop(sender.send(child.wait_with_output()));
        })?;
    let output = receiver
        .recv_timeout(timeout)
        .map_err(|_| SidecarError::Timeout(timeout))??;
    if !output.status.success() {
        let text = String::from_utf8_lossy(&output.stderr);
        let text: String = text.trim().chars().take(MESSAGE_LIMIT).collect();
        return Err(SidecarError::Refused(text));
    }
    if output.stdout.len() > limit {
        return Err(SidecarError::Report);
    }
    Ok(output.stdout)
}

/// The fields of `elzevir status --json` the window needs.
#[derive(Deserialize)]
struct Status {
    state: String,
    catalog_url: Option<String>,
    staff_url: Option<String>,
}

/// The addresses of a server that answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Server {
    /// Where the web view opens.
    pub(crate) catalog: Url,
    /// The staff interface, on another origin in the `Hostname` and
    /// `SeparateListener` staff modes.
    pub(crate) staff: Option<Url>,
}

impl Server {
    /// Whether `url` belongs to this server, catalog or staff.
    pub(crate) fn owns(&self, url: &Url) -> bool {
        let origin = url.origin();
        self.catalog.origin() == origin
            || self
                .staff
                .as_ref()
                .is_some_and(|staff| staff.origin() == origin)
    }
}

/// Finds the program: `ELZEVIR_BIN` (absolute), then next to this executable,
/// where a package puts its sidecar, then the `PATH`.
pub(crate) fn locate() -> Option<PathBuf> {
    let explicit = env::var_os("ELZEVIR_BIN")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute() && path.is_file());
    let beside = || {
        env::current_exe()
            .ok()
            .and_then(|executable| executable.parent().map(|folder| folder.join(PROGRAM)))
            .filter(|path| path.is_file())
    };
    let searched = || {
        env::var_os("PATH").and_then(|path| {
            env::split_paths(&path)
                .map(|folder| folder.join(PROGRAM))
                .find(|path| path.is_absolute() && path.is_file())
        })
    };
    explicit.or_else(beside).or_else(searched)
}

/// The addresses of a running server, or `None` when there is no
/// institution, the server is stopped, or the report cannot be read.
pub(crate) fn server(program: &Path) -> Option<Server> {
    let mut command = Command::new(program);
    command
        .args(["status", "--json"])
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    hide_console(&mut command);
    let output = command.output().ok()?;
    if !output.status.success() || output.stdout.len() > STATUS_LIMIT {
        return None;
    }
    let status: Status = serde_json::from_slice(&output.stdout).ok()?;
    address(&status)
}

/// The addresses of a server that answers. `elzevir` builds them from its
/// own listen addresses and host names (the rule the tray uses), so they name
/// this computer; the window only checks that they are plain HTTP without
/// user information, the only kind its web view may show.
fn address(status: &Status) -> Option<Server> {
    if !matches!(status.state.as_str(), "running" | "degraded") {
        return None;
    }
    let catalog = plain(status.catalog_url.as_deref()?)?;
    let staff = status.staff_url.as_deref().and_then(plain);
    Some(Server { catalog, staff })
}

fn plain(text: &str) -> Option<Url> {
    let url = Url::parse(text).ok()?;
    let plain = url.scheme() == "http"
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none();
    plain.then_some(url)
}

#[cfg(windows)]
fn hide_console(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    // The window has no console; without this flag each status check would
    // flash one.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn hide_console(_: &mut Command) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(state: &str, catalog: Option<&str>) -> Status {
        Status {
            state: state.to_owned(),
            catalog_url: catalog.map(str::to_owned),
            staff_url: None,
        }
    }

    fn catalog(status: &Status) -> Option<String> {
        address(status).map(|server| server.catalog.to_string())
    }

    #[test]
    fn only_a_server_that_answers_has_an_address() {
        let address = Some("http://127.0.0.1:7390/");
        assert_eq!(
            catalog(&status("running", address)).as_deref(),
            Some("http://127.0.0.1:7390/")
        );
        assert!(catalog(&status("degraded", address)).is_some());
        assert!(catalog(&status("stopped", address)).is_none());
        assert!(catalog(&status("unavailable", None)).is_none());
        assert!(catalog(&status("running", None)).is_none());
    }

    #[test]
    fn every_address_of_this_computer_in_plain_http_is_shown() {
        for shown in [
            "http://[::1]:8080/",
            "http://localhost:8080/",
            "http://192.0.2.10:7390/",
            "http://catalogo.biblioteca.example:7390/",
        ] {
            assert!(
                catalog(&status("running", Some(shown))).is_some(),
                "{shown}"
            );
        }
        for refused in [
            "https://127.0.0.1:8080/",
            "http://operator:secret@127.0.0.1:8080/",
            "file:///etc/passwd",
            "not a url",
        ] {
            assert!(
                catalog(&status("running", Some(refused))).is_none(),
                "{refused}"
            );
        }
    }

    #[test]
    fn the_staff_address_is_read_and_owned_by_the_server() {
        let report = r#"{"schema":1,"state":"running","health":null,"listen":"127.0.0.1:7390","staff":null,"catalog_url":"http://127.0.0.1:7390/","staff_url":"http://127.0.0.1:7391/equipe","reason":null}"#;
        let status: Status = serde_json::from_str(report).unwrap();
        let server = address(&status).unwrap();
        assert!(server.owns(&Url::parse("http://127.0.0.1:7390/busca").unwrap()));
        assert!(server.owns(&Url::parse("http://127.0.0.1:7391/equipe/leitores").unwrap()));
        assert!(!server.owns(&Url::parse("http://127.0.0.1:7392/").unwrap()));
        assert!(!server.owns(&Url::parse("https://127.0.0.1:7390/").unwrap()));
    }
}
