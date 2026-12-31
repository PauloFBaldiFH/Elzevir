// SPDX-License-Identifier: GPL-3.0-or-later
//! Updating a personal installation, with the real program and packages made here: the new
//! version takes the place of the old one only when it works, and what was running goes on.
//! The program tells its version, so a copy with another number stands for the next release.
#![cfg(target_os = "linux")]
#![expect(
    clippy::unwrap_used,
    reason = "integration helpers fail the test on error"
)]

use serde_json::Value;
use sha2::{Digest as _, Sha256};
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

const CURRENT: &str = env!("CARGO_PKG_VERSION");

/// A later version with a number of the same length.
fn next() -> String {
    format!("9{}", CURRENT.get(1..).unwrap())
}

/// The program under test without its symbols, which in a test build take half of it and of
/// the time to read it. Where there is no `strip`, the whole program does the same.
fn real() -> &'static Path {
    static REAL: OnceLock<(tempfile::TempDir, PathBuf)> = OnceLock::new();
    let (_, path) = REAL.get_or_init(|| {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("elzevir");
        let stripped = Command::new("strip")
            .arg("-o")
            .arg(&path)
            .arg(env!("CARGO_BIN_EXE_elzevir"))
            .status()
            .is_ok_and(|status| status.success());
        if !stripped {
            std::fs::copy(env!("CARGO_BIN_EXE_elzevir"), &path).unwrap();
        }
        (folder, path)
    });
    path
}

struct Library {
    root: tempfile::TempDir,
    program: PathBuf,
    data: PathBuf,
}

impl Drop for Library {
    fn drop(&mut self) {
        if let Some(server) = self.server() {
            drop(Command::new("kill").arg(server.to_string()).status());
        }
    }
}

impl Library {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let (programs, data) = (root.path().join("bin"), root.path().join("data"));
        std::fs::create_dir(&programs).unwrap();
        std::fs::create_dir(&data).unwrap();
        let program = programs.join("elzevir");
        std::fs::copy(real(), &program).unwrap();
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        std::fs::write(
            data.join("server.toml"),
            format!("[server]\ndata_dir = \".\"\nlisten = \"127.0.0.1:{port}\"\n"),
        )
        .unwrap();
        let library = Self {
            root,
            program,
            data,
        };
        library.start();
        library
    }

    fn run(&self, arguments: &[&str]) -> Output {
        Command::new(&self.program)
            .args(arguments)
            .output()
            .unwrap()
    }

    fn start(&self) {
        let config = self.data.join("server.toml");
        let started = self.run(&["background", "--config", config.to_str().unwrap()]);
        assert!(
            started.status.success(),
            "{}",
            String::from_utf8_lossy(&started.stderr)
        );
    }

    /// The version and the process of the running server, asked with the program under test.
    fn health(&self) -> Option<(String, u64)> {
        let shown = Command::new(env!("CARGO_BIN_EXE_elzevir"))
            .args(["status", "--json", "--data-dir"])
            .arg(&self.data)
            .output()
            .unwrap();
        let shown: Value = serde_json::from_slice(&shown.stdout).ok()?;
        Some((
            shown.pointer("/health/version")?.as_str()?.to_owned(),
            shown.pointer("/health/pid")?.as_u64()?,
        ))
    }

    fn server(&self) -> Option<u64> {
        self.health().map(|(_, pid)| pid)
    }

    fn stop(&self) {
        let server = self.server().unwrap();
        assert!(
            Command::new("kill")
                .arg(server.to_string())
                .status()
                .unwrap()
                .success()
        );
        let deadline = Instant::now() + Duration::from_secs(40);
        while Path::new(&format!("/proc/{server}")).exists() {
            assert!(Instant::now() < deadline, "the server did not end");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// A package with this program, named and summed as the release page does.
    fn package(&self, program: &[u8]) -> (PathBuf, PathBuf) {
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(
            Vec::new(),
            flate2::Compression::fast(),
        ));
        let mut header = tar::Header::new_gnu();
        header.set_size(program.len() as u64);
        header.set_mode(0o755);
        header.set_cksum();
        tar.append_data(&mut header, "elzevir", program).unwrap();
        let bytes = tar.into_inner().unwrap().finish().unwrap();
        let plan: Value = serde_json::from_slice(
            &self
                .run(&[
                    "update",
                    "--dry-run",
                    "--data-dir",
                    self.data.to_str().unwrap(),
                ])
                .stdout,
        )
        .unwrap();
        let name = format!(
            "elzevir-v{}-{}.tar.gz",
            next(),
            plan.get("target").unwrap().as_str().unwrap()
        );
        let package = self.root.path().join(&name);
        let sums = self.root.path().join("SHA256SUMS");
        std::fs::write(&sums, format!("{:x}  {name}\n", Sha256::digest(&bytes))).unwrap();
        std::fs::write(&package, bytes).unwrap();
        (package, sums)
    }

    fn update(&self, (package, sums): &(PathBuf, PathBuf)) -> Command {
        let mut command = Command::new(&self.program);
        command
            .args(["update", "--version", &format!("v{}", next()), "--data-dir"])
            .arg(&self.data)
            .arg("--package")
            .arg(package)
            .arg("--checksums")
            .arg(sums);
        command
    }

    fn runs(&self, program: &[u8]) -> bool {
        std::fs::read(&self.program).unwrap() == program
    }

    /// What an update leaves next to the program.
    fn leftovers(&self) -> Vec<String> {
        std::fs::read_dir(self.program.parent().unwrap())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .filter(|name| name != "elzevir" && !name.contains(".lock"))
            .collect()
    }

    fn backups(&self) -> usize {
        std::fs::read_dir(self.data.join("backups")).map_or(0, |found| {
            found
                .filter(|entry| {
                    let name = entry.as_ref().unwrap().file_name();
                    Path::new(&name).extension().is_some_and(|end| end == "age")
                })
                .count()
        })
    }
}

/// The program under test, saying that it is the next version.
fn working() -> Vec<u8> {
    let changed = Command::new("sed")
        .env("LC_ALL", "C")
        .arg(format!("s/{}/{}/g", CURRENT.replace('.', "\\."), next()))
        .arg(real())
        .output()
        .unwrap();
    assert!(changed.status.success());
    changed.stdout
}

/// A version that says its number and then does not run the library.
fn broken(otherwise: &str) -> Vec<u8> {
    format!(
        "#!/bin/sh\n[ \"$1\" = --version ] && echo 'elzevir {}' && exit 0\n{otherwise}\n",
        next()
    )
    .into_bytes()
}

#[test]
fn a_new_version_takes_over_and_the_library_goes_on_as_it_was() {
    let library = Library::new();
    assert_eq!(library.health().unwrap().0, CURRENT);
    let before = library.server();

    let mut damaged = library.package(&working());
    std::fs::write(&damaged.0, b"another file").unwrap();
    let refused = library.update(&damaged).output().unwrap();
    assert!(!refused.status.success());
    assert_eq!(
        library.server(),
        before,
        "nothing stopped for a bad package"
    );
    assert_eq!(library.backups(), 0);

    damaged = library.package(&working());
    let updated = library.update(&damaged).output().unwrap();
    assert!(
        updated.status.success(),
        "{}",
        String::from_utf8_lossy(&updated.stderr)
    );
    assert_eq!(library.health().unwrap().0, next());
    assert_eq!(library.backups(), 1);
    assert_eq!(library.leftovers(), Vec::<String>::new());
    let mode = std::fs::metadata(&library.program).unwrap().permissions();
    assert_eq!(mode.mode() & 0o111, 0o111);
}

#[test]
fn a_library_that_was_stopped_stays_stopped() {
    let library = Library::new();
    library.stop();
    let undone = library
        .update(&library.package(&broken("exit 1")))
        .output()
        .unwrap();
    assert!(!undone.status.success());
    assert!(library.server().is_none());
    library.start();
    assert_eq!(library.health().unwrap().0, CURRENT);
}

#[test]
fn a_copy_that_cannot_be_made_leaves_the_library_as_it_was() {
    let library = Library::new();
    let program = std::fs::read(&library.program).unwrap();
    let package = library.package(&working());
    // No folder can be made where a file already is, as no copy fits in a full disk.
    std::fs::write(library.data.join("backups"), b"").unwrap();
    for running in [true, false] {
        if !running {
            library.stop();
        }
        let undone = library.update(&package).output().unwrap();
        assert!(!undone.status.success());
        let said = String::from_utf8_lossy(&undone.stderr);
        assert!(said.contains("nothing was changed"), "{said}");
        assert!(library.runs(&program), "another program is installed");
        assert_eq!(library.server().is_some(), running);
        assert_eq!(library.leftovers(), Vec::<String>::new());
    }
}

#[test]
fn a_version_that_does_not_run_gives_the_place_back_to_the_previous_one() {
    let library = Library::new();
    let program = std::fs::read(&library.program).unwrap();
    let undone = library
        .update(&library.package(&broken("exit 1")))
        .output()
        .unwrap();
    assert!(!undone.status.success());
    let said = String::from_utf8_lossy(&undone.stderr);
    assert!(
        said.contains("previous version and database were restored"),
        "{said}"
    );
    assert!(library.runs(&program), "another program is installed");
    assert_eq!(library.health().unwrap().0, CURRENT);
    assert_eq!(library.leftovers(), Vec::<String>::new());
}

#[test]
fn an_update_cut_short_blocks_another_and_can_be_recovered() {
    let library = Library::new();
    let program = std::fs::read(&library.program).unwrap();
    let package = library.package(&broken("exec sleep 300"));
    let mut updating = library.update(&package).spawn().unwrap();
    // Before the program is replaced the server ends and the database is copied, which has
    // taken over a minute on a slow machine of CI.
    let deadline = Instant::now() + Duration::from_mins(4);
    // The new version is in place and is asked to start: the moment of the power cut.
    while library.runs(&program) {
        assert!(Instant::now() < deadline, "the program was not replaced");
        std::thread::sleep(Duration::from_millis(50));
    }
    updating.kill().unwrap();
    updating.wait().unwrap();
    assert!(!library.leftovers().is_empty());

    let recovered = Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args([
            "recover-update",
            "--confirm-recovery",
            "--wait",
            "--executable",
        ])
        .arg(&library.program)
        .output()
        .unwrap();
    assert!(
        recovered.status.success(),
        "{}",
        String::from_utf8_lossy(&recovered.stderr)
    );
    assert!(library.runs(&program), "another program is installed");
    assert_eq!(library.health().unwrap().0, CURRENT);
    assert_eq!(library.leftovers(), Vec::<String>::new());
}
