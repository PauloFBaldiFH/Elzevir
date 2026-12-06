// SPDX-License-Identifier: GPL-3.0-or-later
//! The `elzevir` program the shell drives: where it is, and the catalog
//! address its `status --json` reports. The shell never opens the database.

use std::env;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::Deserialize;
use tauri::Url;

const PROGRAM: &str = if cfg!(windows) {
    "elzevir.exe"
} else {
    "elzevir"
};

/// Largest status report read; a real one is a few hundred bytes.
const STATUS_LIMIT: usize = 64 * 1024;

/// The fields of `elzevir status --json` the window needs.
#[derive(Deserialize)]
struct Status {
    state: String,
    catalog_url: Option<String>,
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

/// The catalog address of a running server, or `None` when there is no
/// institution, the server is stopped, or the report cannot be read.
pub(crate) fn catalog(program: &Path) -> Option<Url> {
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

/// The catalog of a server that answers. `elzevir` computes the address
/// (the rule the tray uses); the window only checks that it is plain HTTP on
/// this computer, the only origin its web view may show.
fn address(status: &Status) -> Option<Url> {
    if !matches!(status.state.as_str(), "running" | "degraded") {
        return None;
    }
    let url = Url::parse(status.catalog_url.as_deref()?).ok()?;
    let host = url.host_str()?;
    // An IPv6 host keeps its brackets in the URL.
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    let local = host == "localhost" || bare.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback());
    (url.scheme() == "http" && local).then_some(url)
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
        }
    }

    #[test]
    fn only_a_server_that_answers_has_an_address() {
        let catalog = Some("http://127.0.0.1:7390/");
        assert_eq!(
            address(&status("running", catalog)).unwrap().as_str(),
            "http://127.0.0.1:7390/"
        );
        assert!(address(&status("degraded", catalog)).is_some());
        assert!(address(&status("stopped", catalog)).is_none());
        assert!(address(&status("unavailable", None)).is_none());
        assert!(address(&status("running", None)).is_none());
    }

    #[test]
    fn only_plain_http_on_this_computer_is_shown() {
        assert!(address(&status("running", Some("http://[::1]:8080/"))).is_some());
        assert!(address(&status("running", Some("http://localhost:8080/"))).is_some());
        assert!(address(&status("running", Some("http://192.0.2.10:8080/"))).is_none());
        assert!(address(&status("running", Some("http://catalog.example:8080/"))).is_none());
        assert!(address(&status("running", Some("https://127.0.0.1:8080/"))).is_none());
        assert!(address(&status("running", Some("not a url"))).is_none());
    }

    #[test]
    fn the_report_ignores_fields_the_window_does_not_use() {
        let report = r#"{"schema":1,"state":"running","health":null,"listen":"127.0.0.1:7390","staff":null,"catalog_url":"http://127.0.0.1:7390/","staff_url":"http://127.0.0.1:7390/equipe","reason":null}"#;
        let status: Status = serde_json::from_str(report).unwrap();
        assert!(address(&status).is_some());
    }
}
