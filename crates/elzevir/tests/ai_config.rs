// SPDX-License-Identifier: GPL-3.0-or-later
//! The local check must work without a running server, catalog or provider.
use std::process::Command;

fn diagnose(root: &std::path::Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_elzevir"));
    cmd.arg("diagnose")
        .arg("--data-dir")
        .arg(root)
        .env_remove("ELZEVIR_AI_TEST_ENDPOINT")
        .env_remove("ELZEVIR_AI_TEST_KEY");
    cmd
}

#[test]
fn the_ai_check_is_explicit_and_never_opens_a_library() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let result = diagnose(root).arg("--check-ai").output().unwrap();
    assert!(result.status.success());
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&result.stdout).unwrap(),
        serde_json::json!({"ai":"disabled","vision":false,"text":false})
    );
    assert_eq!(std::fs::read_dir(root).unwrap().count(), 0);
}

#[test]
fn a_key_saved_on_the_screen_is_reported_by_its_state_only() {
    let dir = tempfile::tempdir().unwrap();
    let file = elzevir::ai_key::KeyFile::of(dir.path());
    let report = || {
        let result = diagnose(dir.path()).arg("--check-ai").output().unwrap();
        assert!(result.status.success() && result.stderr.is_empty());
        let text = String::from_utf8(result.stdout).unwrap();
        assert!(!text.contains("fictional") && !text.contains("example.org"));
        serde_json::from_str::<serde_json::Value>(&text).unwrap()
    };
    file.stage(ENDPOINT, "fictional-key-000", jiff::Timestamp::UNIX_EPOCH)
        .unwrap()
        .publish()
        .unwrap();
    assert_eq!(
        report(),
        serde_json::json!({"ai":"set_on_screen","key":"saved"})
    );
    std::fs::write(dir.path().join("ai-key.json"), "fictional").unwrap();
    assert_eq!(report()["key"], "key_file_malformed");
    for table in [
        "[ai]\nenabled = false\n",
        "[[ai_profiles]]\nenabled = false\n",
    ] {
        std::fs::write(dir.path().join("elzevir.toml"), table).unwrap();
        assert_eq!(report()["ai"], "disabled", "{table}");
    }
}

const ENDPOINT: &str = "https://never-contact.example.org/v1/messages";
const SETTINGS: &str = r#"[ai]
enabled = true
provider = "Fictional service"
protocol = "anthropic-messages"
endpoint = "https://never-contact.example.org/v1/messages"
credential = "TEST"
vision_model = "example/vision:2"
"#;

#[test]
fn only_a_host_approved_destination_can_use_the_credential() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let file = root.join("elzevir.toml");
    std::fs::write(&file, SETTINGS).unwrap();
    let mut check = diagnose(root);
    check.arg("--check-ai");
    let report = |cmd: &mut Command| {
        let result = cmd.output().unwrap();
        assert!(result.status.success());
        assert!(result.stderr.is_empty());
        serde_json::from_slice::<serde_json::Value>(&result.stdout).unwrap()
    };
    let denied = |reason| serde_json::json!({"ai":reason,"vision":false,"text":false});
    assert_eq!(report(&mut check), denied("destination_unapproved"));
    check.env("ELZEVIR_AI_TEST_ENDPOINT", ENDPOINT);
    assert_eq!(report(&mut check), denied("credential_unavailable"));
    check.env("ELZEVIR_AI_TEST_KEY", "invalid key");
    assert_eq!(report(&mut check), denied("credential_unavailable"));
    check.env("ELZEVIR_AI_TEST_KEY", "synthetic-sentinel");
    assert_eq!(
        report(&mut check),
        serde_json::json!({"ai":"ready","vision":true,"text":false})
    );
    std::fs::write(&file, SETTINGS.replace("/v1/messages", "/other")).unwrap();
    assert_eq!(report(&mut check), denied("destination_unapproved"));
    std::fs::write(
        &file,
        SETTINGS
            .replace("anthropic-messages", "chat-completions")
            .replace("vision_model", "text_model"),
    )
    .unwrap();
    assert_eq!(
        report(&mut check),
        serde_json::json!({"ai":"ready","vision":false,"text":true})
    );
    assert_eq!(std::fs::read_dir(root).unwrap().count(), 1);
}

#[test]
fn diagnostics_keep_credentials_out_of_reports_exports_and_parse_errors() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let path = root.join("elzevir.toml");
    let archive = root.join("support.zip");
    std::fs::write(&path, format!("{SETTINGS}api_key = 'inline-sentinel'\n")).unwrap();
    let result = diagnose(root).arg("--check-ai").output().unwrap();
    assert!(result.status.success());
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&result.stdout).unwrap(),
        serde_json::json!({"ai":"invalid_configuration","vision":false,"text":false})
    );
    let refused = Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(["draft-search", "--isbn", "9780306406157", "--data-dir"])
        .arg(root)
        .output()
        .unwrap();
    assert!(!refused.status.success());
    assert!(!String::from_utf8_lossy(&refused.stderr).contains("inline-sentinel"));
    assert!(
        !diagnose(root)
            .args(["--check-ai", "--output"])
            .arg(&archive)
            .output()
            .unwrap()
            .status
            .success()
    );
    assert!(!archive.exists());
    std::fs::write(&path, SETTINGS).unwrap();
    let draft = Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(["draft-search", "--isbn", "9780306406157", "--data-dir"])
        .arg(root)
        .env_remove("ELZEVIR_AI_TEST_ENDPOINT")
        .env_remove("ELZEVIR_AI_TEST_KEY")
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&draft.stderr).contains("no draft source is configured"));
    let ordinary = diagnose(root)
        .env("ELZEVIR_AI_TEST_KEY", "synthetic-sentinel")
        .arg("--output")
        .arg(&archive)
        .output()
        .unwrap();
    assert!(ordinary.status.success());
    let report: serde_json::Value = serde_json::from_slice(&ordinary.stdout).unwrap();
    assert!(report.get("ai").is_none());
    let mut zip = zip::ZipArchive::new(std::fs::File::open(archive).unwrap()).unwrap();
    for i in 0..zip.len() {
        use std::io::Read;
        let mut text = String::new();
        zip.by_index(i).unwrap().read_to_string(&mut text).unwrap();
        for secret in [
            "sentinel",
            "never-contact",
            "Fictional service",
            "example/vision",
        ] {
            assert!(!text.contains(secret));
        }
    }
}
