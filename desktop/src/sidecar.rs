// SPDX-License-Identifier: GPL-3.0-or-later
//! The `elzevir` program the shell drives: where it is, and the catalog
//! address its `status --json` reports. The shell never opens the database.

use std::env;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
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
    listen: Option<SocketAddr>,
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
        .args(["status", "--json", "--data-dir"])
        .arg(data_dir()?)
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    hide_console(&mut command);
    let output = command.output().ok()?;
    if !output.status.success() || output.stdout.len() > STATUS_LIMIT {
        return None;
    }
    let status: Status = serde_json::from_slice(&output.stdout).ok()?;
    address(&status.state, status.listen)
}

/// The personal installation's data directory, as `elzevir` chooses it when
/// none is given. `status` requires one, so this mirrors `first_use::data_dir`
/// until step 3 of the study lets `status --json` find it by itself.
fn data_dir() -> Option<PathBuf> {
    let absolute = |key| {
        env::var_os(key)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    if cfg!(windows) {
        return absolute("LOCALAPPDATA").map(|path| path.join("Elzevir").join("data"));
    }
    absolute("XDG_DATA_HOME")
        .or_else(|| absolute("HOME").map(|home| home.join(".local/share")))
        .map(|path| path.join("elzevir"))
}

/// Loopback address of a server that answers; an unspecified listen address
/// (all interfaces) is reached through loopback of the same family.
fn address(state: &str, listen: Option<SocketAddr>) -> Option<Url> {
    if !matches!(state, "running" | "degraded") {
        return None;
    }
    let listen = listen?;
    let host = match listen.ip() {
        IpAddr::V4(ip) if ip.is_unspecified() => IpAddr::V4(Ipv4Addr::LOCALHOST),
        IpAddr::V6(ip) if ip.is_unspecified() => IpAddr::V6(Ipv6Addr::LOCALHOST),
        ip => ip,
    };
    Url::parse(&format!("http://{}/", SocketAddr::new(host, listen.port()))).ok()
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

    #[test]
    fn only_a_server_that_answers_has_an_address() {
        let listen = Some("127.0.0.1:7390".parse().unwrap());
        assert_eq!(
            address("running", listen).unwrap().as_str(),
            "http://127.0.0.1:7390/"
        );
        assert!(address("degraded", listen).is_some());
        assert!(address("stopped", listen).is_none());
        assert!(address("unavailable", listen).is_none());
        assert!(address("running", None).is_none());
    }

    #[test]
    fn all_interfaces_are_reached_through_loopback() {
        let any4 = Some("0.0.0.0:8080".parse().unwrap());
        assert_eq!(
            address("running", any4).unwrap().as_str(),
            "http://127.0.0.1:8080/"
        );
        let any6 = Some("[::]:8080".parse().unwrap());
        assert_eq!(
            address("running", any6).unwrap().as_str(),
            "http://[::1]:8080/"
        );
    }

    #[test]
    fn the_report_ignores_fields_the_window_does_not_use() {
        let report = r#"{"schema":1,"state":"running","health":null,"listen":"127.0.0.1:7390","staff":null,"reason":null}"#;
        let status: Status = serde_json::from_str(report).unwrap();
        assert!(address(&status.state, status.listen).is_some());
    }
}
