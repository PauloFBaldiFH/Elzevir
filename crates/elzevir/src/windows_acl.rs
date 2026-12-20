// SPDX-License-Identifier: GPL-3.0-or-later
//! Restricted Windows ACL operations, independently testable from the host runner.
use crate::process_runner::{Request, Runner};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Clone, Copy)]
pub(super) enum Scope {
    Operator,
    SharedTools,
}

pub(super) fn protect(
    path: &Path,
    directory: bool,
    scope: Scope,
    program: &Path,
    runner: &impl Runner,
) -> Result<(), String> {
    // Inheritance removal alone retains explicit grants from the creator or a prior owner.
    apply(
        program,
        runner,
        vec![path.as_os_str().to_owned(), "/reset".into()],
        "cannot reset private Windows ACL",
    )?;
    let rights = if directory { "(OI)(CI)F" } else { "F" };
    let mut args = vec![
        path.as_os_str().to_owned(),
        "/inheritance:r".into(),
        "/grant:r".into(),
        format!("*S-1-5-18:{rights}").into(),
        format!("*S-1-5-32-544:{rights}").into(),
    ];
    if matches!(scope, Scope::SharedTools) {
        args.push("*S-1-5-6:(OI)(CI)RX".into());
    }
    // icacls uses separate command forms for DACL changes and changing the owner.
    apply(program, runner, args, "cannot set restricted Windows DACL")?;
    apply(
        program,
        runner,
        vec![
            path.as_os_str().to_owned(),
            "/setowner".into(),
            "*S-1-5-32-544".into(),
        ],
        "cannot set administrator ownership",
    )
}
/// Gives a path moved into place the permissions its new folder hands down.
///
/// Windows keeps a moved file's own DACL, so a file staged in an operator-private
/// folder would stay closed to the service identity after it is published.
pub(super) fn inherit(
    path: &Path,
    directory: bool,
    program: &Path,
    runner: &impl Runner,
) -> Result<(), String> {
    let mut args = vec![path.as_os_str().to_owned(), "/reset".into()];
    if directory {
        args.push("/T".into());
    }
    args.push("/Q".into());
    apply(
        program,
        runner,
        args,
        "cannot give the restored file the permissions of its folder",
    )
}

/// Saves a file's DACL so the file that replaces it can receive the same grants.
pub(super) fn save(
    path: &Path,
    file: &Path,
    program: &Path,
    runner: &impl Runner,
) -> Result<(), String> {
    apply(
        program,
        runner,
        vec![
            path.as_os_str().to_owned(),
            "/save".into(),
            file.as_os_str().to_owned(),
            "/Q".into(),
        ],
        "cannot read the permissions of the file being replaced",
    )
}

/// Applies a DACL saved by [`save`] to the file of the same name in `folder`.
pub(super) fn restore(
    folder: &Path,
    file: &Path,
    program: &Path,
    runner: &impl Runner,
) -> Result<(), String> {
    apply(
        program,
        runner,
        vec![
            folder.as_os_str().to_owned(),
            "/restore".into(),
            file.as_os_str().to_owned(),
            "/Q".into(),
        ],
        "cannot give the restored file the permissions of the file it replaced",
    )
}
fn apply(
    program: &Path,
    runner: &impl Runner,
    args: Vec<OsString>,
    failure: &str,
) -> Result<(), String> {
    let output = runner.run(Request {
        environment: None,
        progress: None,
        program: PathBuf::from(program),
        args,
        input: None,
        timeout: Duration::from_secs(10),
        limit: 4096,
    })?;
    if !output.success {
        return Err(failure.to_owned());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::process_runner::Output;
    use std::cell::RefCell;
    #[derive(Default)]
    struct Icacls {
        calls: RefCell<Vec<Vec<OsString>>>,
        fail: Option<usize>,
    }
    impl Runner for Icacls {
        fn run(&self, request: Request) -> Result<Output, String> {
            let owns = request.args.iter().any(|arg| arg == "/setowner");
            let valid = !owns || request.args.len() == 3;
            self.calls.borrow_mut().push(request.args);
            let success = valid && self.fail != Some(self.calls.borrow().len());
            Ok(Output {
                success,
                stdout: vec![],
            })
        }
    }
    #[test]
    fn operator_and_shared_tool_acls_use_valid_commands_and_keep_their_distinct_grants() {
        for (scope, shared) in [(Scope::Operator, false), (Scope::SharedTools, true)] {
            for directory in [false, true] {
                let runner = Icacls::default();
                protect(
                    Path::new("private path"),
                    directory,
                    scope,
                    Path::new("icacls.exe"),
                    &runner,
                )
                .unwrap();
                let calls = runner.calls.borrow();
                let grants = calls
                    .iter()
                    .find(|args| args.iter().any(|arg| arg == "/grant:r"))
                    .unwrap();
                assert!(grants.iter().any(|arg| arg == "/inheritance:r"));
                assert_eq!(
                    grants.iter().any(|arg| arg == "*S-1-5-6:(OI)(CI)RX"),
                    shared
                );
                assert!(calls.last().unwrap().iter().any(|arg| arg == "/setowner"));
                assert_eq!(calls.len(), 3);
                assert_eq!(calls.first().unwrap().get(1).unwrap(), "/reset");
            }
        }
    }
    #[test]
    fn published_files_inherit_their_folder_and_replaced_grants_are_carried_over() {
        let runner = Icacls::default();
        inherit(
            Path::new("data/index"),
            true,
            Path::new("icacls.exe"),
            &runner,
        )
        .unwrap();
        inherit(
            Path::new("data/elzevir.db"),
            false,
            Path::new("icacls.exe"),
            &runner,
        )
        .unwrap();
        save(
            Path::new("conf/elzevir.toml"),
            Path::new("stage/acl"),
            Path::new("icacls.exe"),
            &runner,
        )
        .unwrap();
        restore(
            Path::new("conf"),
            Path::new("stage/acl"),
            Path::new("icacls.exe"),
            &runner,
        )
        .unwrap();
        let calls = runner.calls.borrow();
        let words = |call: &Vec<OsString>| {
            call.iter()
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(words(&calls[0]), ["data/index", "/reset", "/T", "/Q"]);
        assert_eq!(words(&calls[1]), ["data/elzevir.db", "/reset", "/Q"]);
        assert_eq!(
            words(&calls[2]),
            ["conf/elzevir.toml", "/save", "stage/acl", "/Q"]
        );
        assert_eq!(words(&calls[3]), ["conf", "/restore", "stage/acl", "/Q"]);
        // Neither operation grants anything of its own.
        assert!(
            calls
                .iter()
                .flatten()
                .all(|arg| arg != "/grant:r" && arg != "/inheritance:r")
        );
        let failing = Icacls {
            fail: Some(1),
            ..Icacls::default()
        };
        assert!(inherit(Path::new("data"), true, Path::new("icacls.exe"), &failing).is_err());
    }
    #[test]
    fn acl_failure_stops_before_any_later_mutation() {
        for scope in [Scope::Operator, Scope::SharedTools] {
            for failed in 1..=3 {
                let runner = Icacls {
                    fail: Some(failed),
                    ..Icacls::default()
                };
                assert!(
                    protect(
                        Path::new("private path"),
                        true,
                        scope,
                        Path::new("icacls.exe"),
                        &runner
                    )
                    .is_err()
                );
                assert_eq!(runner.calls.borrow().len(), failed);
            }
        }
    }
}

#[cfg(all(test, windows))]
mod native_tests {
    use super::*;
    use serde::Deserialize;
    use std::process::Command;
    #[derive(Deserialize)]
    struct Security {
        owner: String,
        protected: bool,
        rules: Vec<Rule>,
    }
    #[derive(Deserialize)]
    struct Rule {
        sid: String,
        rights: u32,
        inherited: bool,
        kind: String,
    }
    fn security(path: &Path) -> Security {
        let script = r#"
$ErrorActionPreference = 'Stop'
$acl = Get-Acl -LiteralPath $env:ELZEVIR_ACL_TEST_PATH
$sid = [System.Security.Principal.SecurityIdentifier]
$rules = @($acl.GetAccessRules($true,$true,$sid) | ForEach-Object {
    @{ sid = $_.IdentityReference.Value; rights = [int]$_.FileSystemRights; inherited = $_.IsInherited; kind = $_.AccessControlType.ToString() }
})
@{ owner = $acl.GetOwner($sid).Value; protected = $acl.AreAccessRulesProtected; rules = $rules } | ConvertTo-Json -Depth 4 -Compress
"#;
        let powershell = PathBuf::from(std::env::var_os("SystemRoot").unwrap())
            .join("System32/WindowsPowerShell/v1.0/powershell.exe");
        let output = Command::new(powershell)
            .args([
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                script,
            ])
            // Windows PowerShell must load its own modules, not inherited PowerShell 7 modules.
            .env_remove("PSModulePath")
            .env("ELZEVIR_ACL_TEST_PATH", path)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout).unwrap()
    }
    #[test]
    fn native_operator_files_and_shared_tools_retain_the_required_owner_and_access() {
        let root = tempfile::tempdir().unwrap();
        for (name, directory, shared) in [
            ("operator directory", true, false),
            ("operator file", false, false),
            ("shared tools", true, true),
        ] {
            let path = root.path().join(name);
            if directory {
                std::fs::create_dir(&path).unwrap();
            } else {
                std::fs::write(&path, "fixture").unwrap();
            }
            // Recovery supplies canonical Windows paths, including the verbatim prefix.
            let canonical = path.canonicalize().unwrap();
            if shared {
                crate::file_owner::program_directory(&canonical).unwrap();
            } else {
                crate::file_owner::operator_private(&canonical).unwrap();
            }
            let acl = security(&path);
            assert_eq!(acl.owner, "S-1-5-32-544");
            assert!(acl.protected);
            for rule in &acl.rules {
                assert_eq!(rule.kind, "Allow");
                assert!(!rule.inherited);
                match rule.sid.as_str() {
                    "S-1-5-18" | "S-1-5-32-544" => assert_eq!(rule.rights & 0x1f_01ff, 0x1f_01ff),
                    "S-1-5-6" if shared => {
                        assert_eq!(rule.rights & 0x12_00a9, 0x12_00a9);
                        assert_eq!(rule.rights & (0x2 | 0x4 | 0x100 | 0x4_0000 | 0x8_0000), 0);
                    }
                    _ => panic!("unexpected ACL principal: {}", rule.sid),
                }
            }
            assert!(acl.rules.iter().any(|rule| rule.sid == "S-1-5-18"));
            assert!(acl.rules.iter().any(|rule| rule.sid == "S-1-5-32-544"));
            assert_eq!(acl.rules.iter().any(|rule| rule.sid == "S-1-5-6"), shared);
        }
    }
    fn grant(path: &Path, grant: &str) {
        let program = PathBuf::from(std::env::var_os("SystemRoot").unwrap())
            .join("System32")
            .join("icacls.exe");
        let status = Command::new(program)
            .arg(path)
            .args(["/grant", grant])
            .status()
            .unwrap();
        assert!(status.success());
    }
    #[test]
    fn restored_files_moved_from_an_operator_stage_keep_the_service_access_of_their_place() {
        let root = tempfile::tempdir().unwrap();
        let stage = root.path().join("stage");
        let data = root.path().join("data");
        let configuration = root.path().join("configuration");
        for folder in [&stage, &data, &configuration] {
            std::fs::create_dir(folder).unwrap();
        }
        crate::file_owner::operator_private(&stage.canonicalize().unwrap()).unwrap();
        // S-1-5-6 (SERVICE) stands in for the institution's virtual service account.
        grant(&data, "*S-1-5-6:(OI)(CI)M");
        let replaced = configuration.join("elzevir.toml");
        std::fs::write(&replaced, "old").unwrap();
        grant(&replaced, "*S-1-5-6:R");
        for name in ["elzevir.db", "elzevir.toml"] {
            std::fs::write(stage.join(name), "restored").unwrap();
        }
        let service = |path: &Path| {
            security(path)
                .rules
                .into_iter()
                .any(|rule| rule.sid == "S-1-5-6")
        };

        let database = data.join("elzevir.db");
        std::fs::rename(stage.join("elzevir.db"), &database).unwrap();
        assert!(!service(&database), "a moved file keeps its stage DACL");
        crate::file_owner::published(&database, crate::file_owner::KeptAccess::inherited())
            .unwrap();
        assert!(service(&database));

        let kept = crate::file_owner::keep_access(&replaced, &stage).unwrap();
        std::fs::remove_file(&replaced).unwrap();
        std::fs::rename(stage.join("elzevir.toml"), &replaced).unwrap();
        assert!(!service(&replaced));
        crate::file_owner::published(&replaced, kept).unwrap();
        assert!(service(&replaced));
    }
}
