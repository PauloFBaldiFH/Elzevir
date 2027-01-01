// SPDX-License-Identifier: GPL-3.0-or-later
//! Offline repository through the actual executable, across fresh processes.
#![expect(
    clippy::unwrap_used,
    reason = "integration fixture helpers fail the test on errors"
)]
use elzevir_app::{
    catalog::{CatalogCommand, CatalogReader, InstanceChange, InstanceUpdate, WorkChange},
    commands::WriteCommand,
    creating::new_record,
};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

fn institution() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::File::create(dir.path().join("elzevir.lock")).unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let record = new_record(vec![WorkChange::Title("Digital thesis".into())], vec![]).unwrap();
    store
        .submit(WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(
            record,
        ))))
        .unwrap()
        .wait()
        .unwrap();
    store.shutdown().unwrap();
    dir
}
fn cli(dir: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_elzevir"));
    cmd.arg("repository")
        .arg("--data-dir")
        .arg(dir)
        .args(["--min-free-bytes", "0"]);
    cmd
}
fn run(dir: &Path, args: &[&str]) -> String {
    let output = cli(dir).args(args).output().unwrap();
    assert!(
        output.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .unwrap()
        .trim_end()
        .to_owned()
}
fn refuses(dir: &Path, args: &[&str], code: &str) {
    let output = cli(dir).args(args).output().unwrap();
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains(code),
        "{:?}",
        output.stderr
    );
}
fn upload(
    dir: &Path,
    deposit: &str,
    file: &str,
    op: u32,
    expected: Option<&str>,
    data: &[u8],
) -> String {
    upload_as(
        dir,
        deposit,
        file,
        (op, expected),
        data,
        "application/octet-stream",
    )
}
/// Uploads `data` as `media_type`; `step` is the operation and the expected current
/// version.
fn upload_as(
    dir: &Path,
    deposit: &str,
    file: &str,
    step: (u32, Option<&str>),
    data: &[u8],
    media_type: &str,
) -> String {
    let (op, expected) = step;
    let input = dir.join("fixture");
    fs::write(&input, data).unwrap();
    let key = format!("{op:032x}");
    let mut args = vec![
        "upload",
        deposit,
        file,
        input.to_str().unwrap(),
        "--name",
        "thesis",
        "--media-type",
        media_type,
        "--operation",
        &key,
    ];
    if let Some(seq) = expected {
        args.extend(["--expected-current-seq", seq]);
    }
    run(dir, &args)
}

#[test]
fn thesis_publication_retries_restrictions_deduplication_and_withdrawal() {
    let fixture = institution();
    let d = fixture.path();
    let deposit = run(d, &["draft", "1"]);
    let primary = run(
        d,
        &["add-file", &deposit, "Thesis PDF", "primary", "public"],
    );
    let sheet = run(
        d,
        &["add-file", &deposit, "Public data", "supplement", "public"],
    );
    let term = run(
        d,
        &["add-file", &deposit, "Consent", "administrative", "staff"],
    );
    for name in ["Theses", "Department"] {
        let collection = run(d, &["collection", name]);
        run(d, &["join", &deposit, &collection]);
    }
    refuses(d, &["publish", &deposit], "invalid_state");
    let pdf = upload(d, &deposit, &primary, 1, None, b"%PDF-example");
    upload(d, &deposit, &sheet, 2, None, b"a,b");
    upload(d, &deposit, &term, 3, None, b"a,b");
    assert!(run(d, &["verify", &deposit, &term, "1"]).contains("references=2"));
    refuses(d, &["show", &deposit, "--public"], "not_visible");
    run(d, &["publish", &deposit]);
    let page = run(d, &["show", &deposit, "--public"]);
    assert_eq!(
        page.lines()
            .filter(|s| s.starts_with("collection="))
            .count(),
        2
    );
    assert!(page.contains(&primary) && page.contains(&sheet) && !page.contains(&term));
    refuses(d, &["download", &deposit, &term, "--public"], "not_visible");
    assert_eq!(run(d, &["download", &deposit, &sheet, "--public"]), "a,b");
    upload(d, &deposit, &primary, 4, Some("1"), b"%PDF-revised");
    // Repeat the original operation after a later commit using a fresh process.
    assert_eq!(pdf, upload(d, &deposit, &primary, 1, None, b"%PDF-example"));
    refuses(
        d,
        &["download", &deposit, &primary, "--seq", "1", "--public"],
        "not_visible",
    );
    assert_eq!(
        run(d, &["download", &deposit, &primary, "--seq", "1"]),
        "%PDF-example"
    );
    refuses(d, &["retire", &deposit, &primary, "2"], "invalid_state");
    run(
        d,
        &["retire", &deposit, &primary, "2", "--withdraw-deposit"],
    );
    refuses(d, &["show", &deposit, "--public"], "withdrawn");
    refuses(
        d,
        &["download", &deposit, &primary, "--public"],
        "not_visible",
    );
    assert!(run(d, &["maintain", "--apply"]).contains("first_observations=0"));
    assert_eq!(
        run(d, &["download", &deposit, &primary, "--seq", "2"]),
        "%PDF-revised"
    );
    let hash = pdf
        .split_whitespace()
        .find_map(|s| s.strip_prefix("sha256="))
        .unwrap();
    let object = d
        .join("repository/objects/sha256")
        .join(hash.get(..2).unwrap())
        .join(hash.get(2..4).unwrap())
        .join(hash);
    fs::write(&object, b"%PDF-damaged").unwrap();
    refuses(
        d,
        &["verify", &deposit, &primary, "1"],
        "object_unavailable",
    );
    refuses(
        d,
        &["download", &deposit, &primary, "--seq", "1"],
        "object_unavailable",
    );
    fs::remove_file(object).unwrap();
    let output = cli(d)
        .args(["verify", &deposit, &primary, "1"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("integrity=Missing"));
}

#[test]
fn interrupted_process_releases_offline_lock_and_leaves_only_staging() {
    let fixture = institution();
    let d = fixture.path();
    let deposit = run(d, &["draft", "1"]);
    let file = run(d, &["add-file", &deposit, "PDF", "primary", "public"]);
    let args = [
        "upload",
        &deposit,
        &file,
        "-",
        "--operation",
        "00000000000000000000000000000001",
        "--name",
        "pdf",
        "--media-type",
        "application/pdf",
    ];
    let mut child = cli(d).args(args).stdin(Stdio::piped()).spawn().unwrap();
    let mut input = child.stdin.take().unwrap();
    let partial = b"partial upload";
    input.write_all(partial).unwrap();
    let staging = d.join("repository/staging");
    let deadline = Instant::now() + Duration::from_secs(30);
    // On Windows the directory entry may report a stale length until the writer
    // closes. Read the file itself to synchronize with the completed chunk write.
    while !staging
        .read_dir()
        .unwrap()
        .any(|entry| fs::read(entry.unwrap().path()).unwrap() == partial)
    {
        assert!(child.try_wait().unwrap().is_none());
        assert!(Instant::now() < deadline, "upload never staged its input");
        thread::sleep(Duration::from_millis(10));
    }
    refuses(d, &["maintain", "--apply"], "stop the institution");
    child.kill().unwrap();
    child.wait().unwrap();
    drop(input);
    assert_eq!(staging.read_dir().unwrap().count(), 1);
    assert!(run(d, &["maintain", "--apply"]).contains("temporary=0 orphan=0"));
    assert!(run(d, &["show", &deposit]).contains("current=None"));
    let temp = staging.read_dir().unwrap().next().unwrap().unwrap().path();
    fs::File::options()
        .write(true)
        .open(temp)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH)
        .unwrap();
    assert!(run(d, &["maintain", "--apply"]).contains("temporary=1 orphan=0 recoverable_bytes=14"));
    assert!(upload(d, &deposit, &file, 1, None, b"complete").contains("seq=1"));
}

fn backup(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .arg("backup")
        .args(args)
        .output()
        .unwrap()
}
fn checked_backup(args: &[&str]) -> serde_json::Value {
    let result = backup(args);
    assert!(
        result.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    if result.stdout.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_slice(&result.stdout).unwrap()
    }
}
#[test]
fn backup_help_distinguishes_integrity_from_encryption() {
    let output = backup(&["--help"]);
    assert!(output.status.success());
    let help = String::from_utf8_lossy(&output.stdout);
    assert!(help.contains("unencrypted Zstandard"), "{help}");
    assert!(help.contains("archive hashes"), "{help}");
    assert!(!help.contains("Authenticate"), "{help}");
}

#[test]
fn full_backup_moves_history_shared_objects_and_permissions_to_another_institution() {
    let src = institution();
    let s = src.path();
    let source = s.to_str().unwrap();
    let deposit = run(s, &["draft", "1"]);
    let primary = run(
        s,
        &["add-file", &deposit, "Thesis PDF", "primary", "public"],
    );
    let sheet = run(
        s,
        &["add-file", &deposit, "Public data", "supplement", "public"],
    );
    let term = run(
        s,
        &["add-file", &deposit, "Consent", "administrative", "staff"],
    );
    upload(s, &deposit, &primary, 1, None, b"first edition");
    upload(s, &deposit, &primary, 2, Some("1"), b"revised edition");
    upload(s, &deposit, &sheet, 3, None, b"research data");
    upload(s, &deposit, &term, 4, None, b"research data");
    run(s, &["publish", &deposit]);
    run(s, &["retire", &deposit, &primary, "1"]);
    let artifact = checked_backup(&["now", "--data-dir", source]);
    // A backup made with the server stopped belongs to the list that the panel shows.
    let list = fs::read_to_string(s.join("backup-artifacts.json")).unwrap();
    assert!(list.contains(artifact["id"].as_str().unwrap()), "{list}");
    let temp = tempfile::tempdir().unwrap();
    let archive = temp.path().join("thesis.elzevir.zst");
    let archive = archive.to_str().unwrap();
    checked_backup(&[
        "export",
        "--data-dir",
        source,
        "--id",
        artifact["id"].as_str().unwrap(),
        "--output",
        archive,
    ]);
    assert!(!s.join("backup.key").exists());
    drop(src);
    let manifest = checked_backup(&["verify", "--input", archive]);
    assert_eq!(manifest["schema"], 3);
    let objects: Vec<_> = manifest["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["name"].as_str().unwrap().starts_with("object-"))
        .collect();
    assert_eq!(objects.len(), 3);
    let target = institution();
    let t = target.path();
    let restore = [
        "restore",
        "--confirm-restore",
        "--input",
        archive,
        "--data-dir",
        t.to_str().unwrap(),
    ];
    // A conflicting destination must keep its live database and damaged evidence.
    let local = run(t, &["draft", "1"]);
    // The first object is installed before the second one fails verification.
    let hash = objects[1]["sha256"].as_str().unwrap();
    let shard = t
        .join("repository/objects/sha256")
        .join(hash.get(..2).unwrap())
        .join(hash.get(2..4).unwrap());
    fs::create_dir_all(&shard).unwrap();
    let damaged = shard.join(hash);
    let wrong = vec![0; usize::try_from(objects[1]["bytes"].as_u64().unwrap()).unwrap()];
    fs::write(&damaged, &wrong).unwrap();
    let conflict = backup(&restore);
    assert!(!conflict.status.success());
    assert!(String::from_utf8_lossy(&conflict.stderr).contains(hash));
    assert!(run(t, &["show", &local]).contains("Draft"));
    assert_eq!(fs::read(&damaged).unwrap(), wrong);
    fs::remove_file(damaged).unwrap();
    assert!(run(t, &["maintain", "--apply"]).contains("first_observations=1 temporary=0 orphan=0"));
    assert_eq!(checked_backup(&restore)["state"], "completed");
    checked_backup(&restore); // safely reuse every installed object
    assert_eq!(
        run(t, &["download", &deposit, &primary, "--public"]),
        "revised edition"
    );
    assert_eq!(
        run(t, &["download", &deposit, &primary, "--seq", "1"]),
        "first edition"
    );
    refuses(
        t,
        &["download", &deposit, &primary, "--seq", "1", "--public"],
        "not_visible",
    );
    assert_eq!(
        run(t, &["download", &deposit, &sheet, "--public"]),
        "research data"
    );
    refuses(t, &["download", &deposit, &term, "--public"], "not_visible");
    assert_eq!(run(t, &["download", &deposit, &term]), "research data");
}

#[test]
fn missing_or_corrupt_historical_bytes_prevent_backup_publication() {
    let src = institution();
    let d = src.path();
    let deposit = run(d, &["draft", "1"]);
    let file = run(d, &["add-file", &deposit, "PDF", "primary", "public"]);
    let first = upload(d, &deposit, &file, 1, None, b"original");
    upload(d, &deposit, &file, 2, Some("1"), b"updated");
    let hash = first
        .split_whitespace()
        .find_map(|s| s.strip_prefix("sha256="))
        .unwrap();
    let object = d
        .join("repository/objects/sha256")
        .join(hash.get(..2).unwrap())
        .join(hash.get(2..4).unwrap())
        .join(hash);
    let args = ["now", "--data-dir", d.to_str().unwrap()];
    fs::write(&object, b"corrupt!").unwrap();
    let corrupt = backup(&args);
    assert!(!corrupt.status.success());
    assert!(String::from_utf8_lossy(&corrupt.stderr).contains(hash));
    fs::remove_file(object).unwrap();
    let missing = backup(&args);
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr).contains(hash));
    assert_eq!(fs::read_dir(d.join("backups")).unwrap().count(), 0);
}

#[test]
fn public_http_exposes_only_the_current_authorized_version() {
    let fixture = institution();
    let d = fixture.path();
    let deposit = run(d, &["draft", "1"]);
    let pdf = run(
        d,
        &["add-file", &deposit, "Public thesis", "primary", "public"],
    );
    let consent = run(
        d,
        &["add-file", &deposit, "Consent", "administrative", "staff"],
    );
    upload(d, &deposit, &pdf, 1, None, b"earlier");
    upload(d, &deposit, &pdf, 2, Some("1"), b"final thesis");
    upload(d, &deposit, &consent, 3, None, b"final thesis");
    run(d, &["publish", &deposit]);
    let (_server, host, agent) = start_http(d);
    let url = format!("{host}/repository/{deposit}");
    let mut bib = agent.get(format!("{host}/record/1")).call().unwrap();
    assert!(
        bib.body_mut()
            .read_to_string()
            .unwrap()
            .contains(&format!("/repository/{deposit}"))
    );
    // The citation formats carry the deposit's absolute address (citacao-e-intercambio.md, 5).
    let mut cited = agent
        .get(format!("{host}/record/1/export?format=bibtex"))
        .call()
        .unwrap();
    assert_eq!(cited.status(), 200);
    assert!(
        cited
            .body_mut()
            .read_to_string()
            .unwrap()
            .contains(&format!(
                "://{}/repository/{deposit}}}",
                host.strip_prefix("http://").unwrap()
            ))
    );
    // The home page offers the Repository scope in the bar, not a separate link
    // (deposit.md, stage 5, items 4 and 11).
    let mut home = agent.get(format!("{host}/")).call().unwrap();
    let home = home.body_mut().read_to_string().unwrap();
    assert!(home.contains(r#"value="repositorios""#));
    assert!(!home.contains(r#"<a href="/repository">"#));
    let mut page = agent.get(&url).call().unwrap();
    assert_eq!(page.status(), 200);
    assert_eq!(page.headers()["cache-control"], "no-store");
    let html = page.body_mut().read_to_string().unwrap();
    assert!(html.contains("Public thesis") && html.contains(&pdf));
    assert!(!html.contains("Consent") && !html.contains(&consent));
    // The stable page shows the record with its files, as the record page does; only the
    // current version is offered (deposit.md, stage 5, items 9 and 10).
    let mut record = agent.get(format!("{host}/record/1")).call().unwrap();
    let record = record.body_mut().read_to_string().unwrap();
    for shown in [&html, &record] {
        assert!(
            shown.contains("<h1 class=\"record-crumb\">Digital thesis</h1>")
                && shown.contains("Digital files")
        );
        assert!(shown.contains(&format!("{pdf}/versions/2")));
        assert!(!shown.contains(&format!("{pdf}/versions/1")));
        assert!(shown.contains("12 B"));
    }
    let current = format!("{url}/files/{pdf}/versions/2");
    let mut download = agent.get(&current).call().unwrap();
    assert_eq!(download.status(), 200);
    assert!(
        download.headers()["content-disposition"]
            .to_str()
            .unwrap()
            .starts_with("attachment")
    );
    assert_eq!(
        download.body_mut().read_to_string().unwrap(),
        "final thesis"
    );
    assert_eq!(
        agent.head(&current).call().unwrap().headers()["content-length"],
        "12"
    );
    for (id, seq) in [(&pdf, 1), (&consent, 1)] {
        let path = format!("{url}/files/{id}/versions/{seq}");
        assert_eq!(agent.get(&path).call().unwrap().status(), 404);
        assert_eq!(agent.head(&path).call().unwrap().status(), 404);
    }
}
fn start_http(d: &Path) -> (HttpServer, String, ureq::Agent) {
    let log = d.join("server-output");
    let output = fs::File::create(&log).unwrap();
    let mut server = HttpServer(
        Command::new(env!("CARGO_BIN_EXE_elzevir"))
            .args(["serve", "--data-dir"])
            .arg(d)
            .args(["--listen", "127.0.0.1:0"])
            .stdout(output.try_clone().unwrap())
            .stderr(output)
            .spawn()
            .unwrap(),
    );
    let deadline = Instant::now() + Duration::from_secs(30);
    let url = loop {
        let text = fs::read_to_string(&log).unwrap();
        if let Some(address) = text
            .lines()
            .find_map(|s| s.strip_prefix("elzevir: listening on http://"))
        {
            break format!("http://{address}");
        }
        assert!(
            server.0.try_wait().unwrap().is_none() && Instant::now() < deadline,
            "{text}"
        );
        thread::sleep(Duration::from_millis(20));
    };
    let agent = ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .proxy(None)
            .http_status_as_error(false)
            .build(),
    );
    (server, url, agent)
}
struct HttpServer(std::process::Child);
impl Drop for HttpServer {
    fn drop(&mut self) {
        drop(self.0.kill());
        drop(self.0.wait());
    }
}

#[test]
fn files_are_viewed_inline_by_type_and_sent_in_one_range() {
    // deposit.md, stage 5, items 13 and 14.
    let fixture = institution();
    let d = fixture.path();
    let deposit = run(d, &["draft", "1"]);
    let pdf = run(d, &["add-file", &deposit, "Text", "primary", "public"]);
    let image = run(d, &["add-file", &deposit, "Plate", "supplement", "public"]);
    let page = run(d, &["add-file", &deposit, "Page", "supplement", "public"]);
    upload_as(
        d,
        &deposit,
        &pdf,
        (1, None),
        b"0123456789",
        "application/pdf",
    );
    upload_as(d, &deposit, &image, (2, None), b"png", "image/png");
    upload_as(d, &deposit, &page, (3, None), b"<script>", "text/html");
    upload_as(
        d,
        &deposit,
        &pdf,
        (4, Some("1")),
        b"final text",
        "application/pdf",
    );
    run(d, &["publish", &deposit]);
    let (_server, host, agent) = start_http(d);
    let file =
        |id: &str, seq: u32| format!("{host}/repository/{deposit}/files/{id}/versions/{seq}");
    let view = |url: String| {
        let mut response = agent.get(format!("{url}?view=1")).call().unwrap();
        response.body_mut().read_to_vec().unwrap();
        let header = |name: &str| {
            response
                .headers()
                .get(name)
                .map(|value| value.to_str().unwrap().to_owned())
        };
        (
            header("content-type").unwrap(),
            header("content-disposition").unwrap(),
            header("content-security-policy").unwrap(),
            header("x-content-type-options").unwrap(),
            header("x-frame-options").unwrap(),
        )
    };
    // Shown files open in a panel of the record page, so only the site may frame them.
    let (kind, disposition, policy, sniff, framing) = view(file(&pdf, 2));
    assert_eq!(
        (kind.as_str(), sniff.as_str(), framing.as_str()),
        ("application/pdf", "nosniff", "SAMEORIGIN")
    );
    assert!(disposition.starts_with("inline") && !policy.contains("sandbox"));
    assert!(policy.contains("frame-ancestors 'self'"));
    let (kind, disposition, policy, _, _) = view(file(&image, 1));
    assert_eq!(kind, "image/png");
    assert!(disposition.starts_with("inline") && policy.starts_with("sandbox; default-src 'none'"));
    // Anything else is attached, even when asked to show it, and nothing may frame it.
    let (kind, disposition, policy, _, framing) = view(file(&page, 1));
    assert_eq!(kind, "application/octet-stream");
    assert!(disposition.starts_with("attachment"));
    assert_eq!(framing, "DENY");
    assert!(policy.contains("frame-ancestors 'none'"));
    // Only the current version is shown.
    let old = agent
        .get(format!("{}?view=1", file(&pdf, 1)))
        .call()
        .unwrap();
    assert_eq!(old.status(), 404);
    ranges(&agent, &file(&pdf, 2));
}

/// One range of the 10-byte file at `url` answers 206, two ranges the whole file, and one
/// past the end 416 (deposit.md, stage 5, item 14).
fn ranges(agent: &ureq::Agent, url: &str) {
    let ranged = |range: &str| {
        let mut response = agent.get(url).header("Range", range).call().unwrap();
        let content_range = response
            .headers()
            .get("content-range")
            .map(|value| value.to_str().unwrap().to_owned());
        (
            response.status().as_u16(),
            content_range,
            response.body_mut().read_to_string().unwrap(),
        )
    };
    let part = |range: &str| (206, Some(range.to_owned()));
    let (status, content_range, body) = ranged("bytes=0-4");
    assert_eq!(
        ((status, content_range), body.as_str()),
        (part("bytes 0-4/10"), "final")
    );
    let (status, content_range, body) = ranged("bytes=-4");
    assert_eq!(
        ((status, content_range), body.as_str()),
        (part("bytes 6-9/10"), "text")
    );
    let (status, content_range, body) = ranged("bytes=0-1,3-4");
    assert_eq!(
        (status, content_range, body.as_str()),
        (200, None, "final text")
    );
    let (status, content_range, _) = ranged("bytes=10-");
    assert_eq!(
        (status, content_range),
        (416, Some("bytes */10".to_owned()))
    );
}

#[test]
fn opac_conceals_drafts_then_distinguishes_unavailable_bytes_and_withdrawal() {
    let fixture = institution();
    let d = fixture.path();
    let deposit = run(d, &["draft", "1"]);
    let file = run(d, &["add-file", &deposit, "Article", "primary", "public"]);
    let receipt = upload(d, &deposit, &file, 1, None, b"article");
    let path = format!("/repository/{deposit}");
    let version = format!("{path}/files/{file}/versions/1");
    let assert_status = |page, download, linked, exported: u16, listed: bool| {
        let (_server, host, agent) = start_http(d);
        let mut response = agent.get(format!("{host}{path}")).call().unwrap();
        assert_eq!(response.status().as_u16(), page);
        assert_eq!(response.headers()["cache-control"], "no-store");
        assert_eq!(
            response
                .body_mut()
                .read_to_string()
                .unwrap()
                .contains(&file),
            listed
        );
        assert_eq!(
            agent
                .head(format!("{host}{version}"))
                .call()
                .unwrap()
                .status()
                .as_u16(),
            download
        );
        let mut bib = agent.get(format!("{host}/record/1")).call().unwrap();
        assert_eq!(
            bib.body_mut().read_to_string().unwrap().contains(&path),
            linked
        );
        let mut cited = agent
            .get(format!("{host}/record/1/export?format=ris"))
            .call()
            .unwrap();
        assert_eq!(cited.status().as_u16(), exported);
        assert_eq!(
            cited.body_mut().read_to_string().unwrap().contains(&path),
            linked
        );
    };
    assert_status(404, 404, false, 200, false);
    run(d, &["publish", &deposit]);
    let hash = receipt
        .split_whitespace()
        .find_map(|entry| entry.strip_prefix("sha256="))
        .unwrap();
    let object = d
        .join("repository/objects/sha256")
        .join(hash.get(..2).unwrap())
        .join(hash.get(2..4).unwrap())
        .join(hash);
    assert_status(200, 200, true, 200, true);
    fs::write(&object, b"changed").unwrap();
    // The page checks presence and size only; the download checks the hash (stage 5, item 12).
    assert_status(200, 503, true, 200, true);
    fs::remove_file(object).unwrap();
    assert_status(200, 503, true, 200, false);
    run(d, &["withdraw", &deposit]);
    assert_status(410, 404, false, 200, false);
    let store = ElzevirStore::open(
        &d.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let instance = elzevir_domain::catalog::InstanceId(1);
    let row_version = store.public_version(instance).unwrap().unwrap();
    store
        .submit(WriteCommand::Catalog(CatalogCommand::UpdateInstance(
            Box::new(InstanceUpdate {
                instance,
                row_version,
                changes: vec![InstanceChange::OpacHidden(true)],
            }),
        )))
        .unwrap()
        .wait()
        .unwrap();
    store.shutdown().unwrap();
    // A record the OPAC hides is not exported either.
    assert_status(404, 404, false, 404, false);
}

#[test]
fn long_downloads_hold_only_transfer_slots_and_never_block_pages() {
    // deposit.md, stage 5, item 12: a visitor has six transfers, the others still have
    // theirs, and search, the record page and the deposit page still answer.
    let fixture = institution();
    let d = fixture.path();
    let deposit = run(d, &["draft", "1"]);
    let file = run(d, &["add-file", &deposit, "Scan", "primary", "public"]);
    // Larger than loopback socket buffers, so an unread body keeps its slot.
    upload(d, &deposit, &file, 1, None, &vec![7; 16 << 20]);
    run(d, &["publish", &deposit]);
    let (_server, host, agent) = start_http(d);
    let version = format!("{host}/repository/{deposit}/files/{file}/versions/1");
    // A tunnel of the library says who visits.
    let from = |visitor: &str| {
        let request = agent.get(&version).header("x-forwarded-for", visitor);
        request.call().unwrap()
    };
    let slow: Vec<_> = (0..6).map(|_| from("192.0.2.1")).collect();
    assert!(slow.iter().all(|answer| answer.status() == 200));
    for path in [
        format!("/repository/{deposit}"),
        "/search?escopo=repositorios&q=thesis".to_owned(),
        "/record/1".to_owned(),
    ] {
        let status = agent.get(format!("{host}{path}")).call().unwrap().status();
        assert_eq!(status, 200, "{path}");
    }
    assert_eq!(from("192.0.2.1").status(), 503);
    assert_eq!(from("192.0.2.2").status(), 200);
    drop(slow);
    // The server notices the closed sockets on its next write and frees their slots.
    let deadline = Instant::now() + Duration::from_secs(30);
    while from("192.0.2.1").status() != 200 {
        assert!(
            Instant::now() < deadline,
            "the transfer slots were not freed"
        );
        thread::sleep(Duration::from_millis(25));
    }
}

#[test]
fn repository_scope_of_the_opac_search_keeps_published_deposits_only() {
    // deposit.md, stage 5, items 1 to 8 and 11.
    let fixture = institution();
    let d = fixture.path();
    add_record(d, "Printed atlas");
    let deposit = run(d, &["draft", "1"]);
    let pdf = run(d, &["add-file", &deposit, "PDF", "primary", "public"]);
    let term = run(
        d,
        &[
            "add-file",
            &deposit,
            "Privateconsent",
            "administrative",
            "staff",
        ],
    );
    upload(d, &deposit, &pdf, 1, None, b"paper");
    upload(d, &deposit, &term, 2, None, b"paper");
    let collection = run(d, &["collection", "Paleobotânica"]);
    let other = run(d, &["collection", "Paleobotânica"]);
    run(d, &["join", &deposit, &collection]);
    run(d, &["publish", &deposit]);
    let (_server, host, agent) = start_http(d);
    let get = |path: &str| {
        let mut res = agent.get(format!("{host}{path}")).call().unwrap();
        assert_eq!(res.status(), 200, "{path}");
        res.body_mut().read_to_string().unwrap()
    };
    let search = |query: &str| get(&format!("/search?escopo=repositorios{query}"));
    let (thesis, atlas) = ("href=\"/record/1\"", "href=\"/record/2\"");
    let deadline = Instant::now() + Duration::from_secs(30);
    while !search("&q=paleobotanica").contains(thesis) {
        assert!(
            Instant::now() < deadline,
            "deposit did not reach the search index"
        );
        thread::sleep(Duration::from_millis(25));
    }
    // Without words the scope lists every published deposit, with the collection facet.
    let all = search("");
    assert!(all.contains(thesis) && !all.contains(atlas));
    assert!(all.contains(&format!("f=digital_collection:{collection}")));
    assert!(!all.contains(&other));
    assert!(search("&q=thesis").contains(thesis));
    assert!(!search("&q=atlas").contains(atlas));
    assert!(!search("&q=Privateconsent").contains(thesis));
    // Both scopes mark a result with a published deposit (item 7).
    assert!(all.contains("digital-badge"));
    assert!(get("/search?q=thesis").contains("digital-badge"));
    assert!(!get("/search?q=atlas").contains("digital-badge"));
    let kept = search(&format!("&q=thesis&f=digital_collection:{collection}"));
    assert!(kept.contains(thesis) && kept.contains("chip-filter"));
    assert!(!search(&format!("&f=digital_collection:{other}")).contains(thesis));
    // The catalog scope, also for an unknown scope, searches everything but not the
    // names of digital collections.
    for scope in ["", "&escopo=acervo", "&escopo=other"] {
        assert!(get(&format!("/search?q=atlas{scope}")).contains(atlas));
        assert!(!get(&format!("/search?q=paleobotanica{scope}")).contains(thesis));
    }
    // One search box, with the scopes as radio buttons, and no separate repository link.
    let home = get("/");
    assert_eq!(home.matches("type=\"search\"").count(), 1);
    assert!(home.contains("name=\"escopo\" value=\"repositorios\""));
    assert!(!home.contains("href=\"/repository\""));
    let stay = ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .proxy(None)
            .max_redirects(0)
            .http_status_as_error(false)
            .build(),
    );
    let moved = |path: &str| {
        let res = stay.get(format!("{host}{path}")).call().unwrap();
        assert_eq!(res.status(), 308, "{path}");
        res.headers()["location"].to_str().unwrap().to_owned()
    };
    assert_eq!(
        moved(&format!(
            "/repository?q=digital+thesis&collection={collection}&page=2"
        )),
        format!(
            "/search?escopo=repositorios&q=digital%20thesis&f=digital_collection:{collection}&page=2"
        )
    );
    assert_eq!(
        moved("/repository?collection=zz"),
        "/search?escopo=repositorios&q="
    );
}

/// A digital collection offered as a set (oai-pmh.md, item 11b): the published deposits in
/// it, and one withdrawn is told as deleted from the set.
#[test]
fn a_digital_collection_is_a_set_for_harvest() {
    use elzevir_app::oai::{OaiSetCommand, OaiSetFields};
    let fixture = institution();
    let d = fixture.path();
    add_record(d, "Printed atlas");
    fs::write(
        d.join("elzevir.toml"),
        "[oai]\nenabled = true\nrepository_identifier = \"biblioteca.example\"\n\
         base_url = \"https://biblioteca.example/oai\"\nrepository_name = \"Exemplo\"\n\
         admin_email = [\"admin@biblioteca.example\"]\n",
    )
    .unwrap();
    let deposit = run(d, &["draft", "1"]);
    let pdf = run(d, &["add-file", &deposit, "PDF", "primary", "public"]);
    upload(d, &deposit, &pdf, 1, None, b"paper");
    let collection = run(d, &["collection", "Theses"]);
    run(d, &["join", &deposit, &collection]);
    run(d, &["publish", &deposit]);
    let store = ElzevirStore::open(
        &d.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    store
        .submit(WriteCommand::OaiSets(OaiSetCommand::Add(OaiSetFields {
            spec: "theses".to_owned(),
            name: "Theses".to_owned(),
            description: String::new(),
            search: format!("escopo=repositorios&f=digital_collection:{collection}"),
        })))
        .unwrap()
        .wait()
        .unwrap();
    store.shutdown().unwrap();

    let harvested = |live: bool| {
        let (_server, host, agent) = start_http(d);
        let address = format!("{host}/oai?verb=ListIdentifiers&metadataPrefix=oai_dc&set=theses");
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let mut answer = agent.get(&address).call().unwrap();
            let xml = answer.body_mut().read_to_string().unwrap();
            if xml.contains("biblioteca.example:1<") && xml.contains("status=\"deleted\"") != live {
                return xml;
            }
            assert!(Instant::now() < deadline, "{xml}");
            thread::sleep(Duration::from_millis(25));
        }
    };
    let xml = harvested(true);
    assert!(!xml.contains("biblioteca.example:2<"), "{xml}");
    run(d, &["withdraw", &deposit]);
    let xml = harvested(false);
    assert!(xml.contains("<setSpec>theses</setSpec>"), "{xml}");
}

#[test]
fn the_opac_repository_scope_has_its_advanced_search_without_the_deposit_state() {
    // deposit.md, stage 5, item 22.
    let fixture = institution();
    let d = fixture.path();
    add_record(d, "Herbarium plates");
    add_record(d, "Printed atlas");
    let thesis = run(d, &["draft", "1"]);
    let text = run(d, &["add-file", &thesis, "Text", "primary", "public"]);
    upload_as(d, &thesis, &text, (1, None), b"%PDF-1.7", "application/pdf");
    let plates = run(d, &["draft", "2"]);
    let plate = run(d, &["add-file", &plates, "Plate", "primary", "public"]);
    upload_as(d, &plates, &plate, (2, None), b"plate", "image/png");
    let dissertations = run(d, &["collection", "Theses"]);
    let herbarium = run(d, &["collection", "Herbarium"]);
    run(d, &["join", &thesis, &dissertations]);
    run(d, &["join", &plates, &herbarium]);
    run(d, &["publish", &thesis]);
    run(d, &["publish", &plates]);
    let (_server, host, agent) = start_http(d);
    let get = |path: &str| {
        let mut res = agent.get(format!("{host}{path}")).call().unwrap();
        assert_eq!(res.status(), 200, "{path}");
        res.body_mut().read_to_string().unwrap()
    };
    let (one, two, atlas) = (
        "href=\"/record/1\"",
        "href=\"/record/2\"",
        "href=\"/record/3\"",
    );
    let deadline = Instant::now() + Duration::from_secs(30);
    while !get("/search?escopo=repositorios").contains(two) {
        assert!(
            Instant::now() < deadline,
            "deposits did not reach the index"
        );
        thread::sleep(Duration::from_millis(25));
    }
    let page = get("/search?escopo=repositorios&advanced=1");
    let panel = page
        .split_once("id=\"advanced-panel\"")
        .unwrap()
        .1
        .split_once("</section>")
        .unwrap()
        .0;
    // The panel searches this scope, with the collections named and the formats.
    assert!(panel.contains("action=\"/search\""), "{panel}");
    assert!(panel.contains("data-scopes=\"repositorios\""));
    assert!(panel.contains("<input type=\"hidden\" name=\"escopo\" value=\"repositorios\""));
    for (value, name) in [
        (format!("digital_collection:{dissertations}"), "Theses"),
        (format!("digital_collection:{herbarium}"), "Herbarium"),
        ("file_format:pdf".to_owned(), "PDF"),
        ("file_format:image".to_owned(), "Image"),
    ] {
        assert!(
            panel.contains(&format!("value=\"{value}\"")) && panel.contains(&format!("> {name} <")),
            "{value} {name}: {panel}"
        );
    }
    // Never the deposit state, even typed into the address.
    assert!(!panel.contains("deposit:"));
    let typed = get("/search?escopo=repositorios&f=deposit%3Adraft&advanced=1");
    assert!(typed.contains(one) && typed.contains(two) && !typed.contains("deposit:"));
    // The bar's filter icon leads to this scope's panel.
    assert!(page.contains("href=\"/search?escopo=repositorios&amp;advanced=1\""));
    // A format, two collections (either passes), and the links keep the scope.
    let pdf = get("/search?escopo=repositorios&f=file_format%3Apdf");
    assert!(pdf.contains(one) && !pdf.contains(two) && !pdf.contains(atlas));
    assert!(
        pdf.contains("href=\"/search?escopo=repositorios&#38;q=\""),
        "{pdf}"
    );
    let both = get(&format!(
        "/search?escopo=repositorios&f=digital_collection%3A{dissertations}&f=digital_collection%3A{herbarium}"
    ));
    assert!(both.contains(one) && both.contains(two));
    let herbs = get(&format!(
        "/search?escopo=repositorios&f=digital_collection%3A{herbarium}"
    ));
    assert!(!herbs.contains(one) && herbs.contains(two));
    assert!(herbs.contains("Digital collection: Herbarium"), "{herbs}");
    // The live count counts published deposits only.
    let count = get("/search/contagem?escopo=repositorios&f=file_format%3Aimage");
    assert!(count.contains("\"families\":1"), "{count}");
    assert!(get("/search/contagem?escopo=repositorios").contains("\"families\":2"));
    // The Catalog scope drops the repository's filters.
    let catalog = get("/search?q=atlas&f=file_format%3Apdf");
    assert!(catalog.contains(atlas));
}

/// Adds a record titled `title` to the institution in `dir`.
fn add_record(dir: &Path, title: &str) {
    let store = ElzevirStore::open(
        &dir.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let record = new_record(vec![WorkChange::Title(title.into())], vec![]).unwrap();
    store
        .submit(WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(
            record,
        ))))
        .unwrap()
        .wait()
        .unwrap();
    store.shutdown().unwrap();
}

/// How many Instances a deposit filter on `state` finds in `scope`.
fn deposits(
    index: &elzevir_search::TantivyIndex,
    state: &str,
    scope: elzevir_app::search::SearchScope,
) -> usize {
    use elzevir_app::search::{Facet, Filter, SearchIndex, SearchQuery};
    let filters = [Filter {
        facet: Facet::Deposit,
        value: state.to_owned(),
    }];
    let asked = SearchQuery {
        filters: &filters,
        ..SearchQuery::words("")
    };
    index.search(&asked, scope, 0, 0).unwrap().total
}

#[test]
fn withdrawal_is_effective_in_discovery_before_and_after_outbox_replay() {
    use elzevir_app::{
        opac::{self, OpacScope, OpacSearch},
        parallelism::Parallelism,
        repository::DiscoveryReader,
        search::{IndexOptions, SearchIndex, SearchQuery, SearchScope, index_pending},
    };
    let fixture = institution();
    let d = fixture.path();
    let open = || {
        ElzevirStore::open(
            &d.join("elzevir.db"),
            &StoreConfig::default(),
            ElzevirHandler,
        )
        .unwrap()
    };
    let index = elzevir_search::TantivyIndex::in_memory(Parallelism::Serial).unwrap();
    let options = IndexOptions::default();
    let count = || deposits(&index, "published", SearchScope::Public);
    // The staff filter on every state (deposit.md, stage 5, items 15 and 20).
    let staff = |state: &str| deposits(&index, state, SearchScope::Staff);
    // The OPAC's Repository scope, confirmed in SQLite (stage 5, item 5).
    let herbarium = |store: &ElzevirStore| {
        let asked = OpacSearch {
            text: "herbarium",
            scope: OpacScope::Repository,
            ..OpacSearch::default()
        };
        opac::search(&index, store, Some(store as &dyn DiscoveryReader), &asked)
            .unwrap()
            .rows
    };
    let deposit = run(d, &["draft", "1"]);
    let file = run(d, &["add-file", &deposit, "PDF", "primary", "public"]);
    upload(d, &deposit, &file, 1, None, b"article");
    let store = open();
    index_pending(&store, &store, &index, &options).unwrap();
    assert_eq!(count(), 0);
    assert_eq!(
        (staff("draft"), staff("any"), staff("published")),
        (1, 1, 0)
    );
    store.shutdown().unwrap();
    run(d, &["publish", &deposit]);
    let store = open();
    index_pending(&store, &store, &index, &options).unwrap();
    assert_eq!(count(), 1); // a published deposit need not belong to a collection
    assert_eq!((staff("draft"), staff("published")), (0, 1));
    // The format filter reads the current public files' media types.
    let published = store
        .published_deposits(&[elzevir_domain::catalog::InstanceId(1)])
        .unwrap();
    assert_eq!(
        published.values().next().unwrap().media_types,
        ["application/octet-stream"]
    );
    store.shutdown().unwrap();
    let coll = run(d, &["collection", "Herbarium"]);
    run(d, &["join", &deposit, &coll]);
    let store = open();
    index_pending(&store, &store, &index, &options).unwrap();
    assert_eq!(herbarium(&store).len(), 1);
    assert_eq!(
        index
            .search(
                &SearchQuery::words("digital_collection:herbarium"),
                SearchScope::Public,
                0,
                0
            )
            .unwrap()
            .total,
        0
    );
    store.shutdown().unwrap();
    run(d, &["withdraw", &deposit]);
    let store = open();
    assert_eq!(count(), 1); // the index intentionally lags the committed withdrawal
    assert!(herbarium(&store).is_empty());
    index_pending(&store, &store, &index, &options).unwrap();
    assert_eq!(count(), 0);
    assert_eq!((staff("withdrawn"), staff("any")), (1, 1));
    assert_eq!(
        index
            .search(&SearchQuery::words(""), SearchScope::Public, 0, 0)
            .unwrap()
            .total,
        1
    );
    store.shutdown().unwrap();
}

#[test]
fn staff_repository_requires_an_authenticated_cataloguer() {
    let fixture = institution();
    let (_server, host, agent) = start_http(fixture.path());
    let response = agent
        .get(format!("{host}/equipe/repositorio"))
        .call()
        .unwrap();
    assert_eq!(response.status(), 401);
}

#[path = "repository_media/mod.rs"]
mod media;
#[path = "repository_staff/mod.rs"]
mod staff;

#[test]
fn exports_derive_only_the_published_deposit_of_a_visible_instance() {
    // deposit.md, stage 5, items 23 to 25 and 29.
    use elzevir_app::export::RecordSource;
    use elzevir_app::rdf::{IriBase, RdfFormat, export_rdf};
    let fixture = institution();
    let d = fixture.path();
    let deposit = run(d, &["draft", "1"]);
    let primary = run(d, &["add-file", &deposit, "Full text", "primary", "public"]);
    let tables = run(d, &["add-file", &deposit, "Tables", "supplement", "public"]);
    let notes = run(d, &["add-file", &deposit, "Notes", "supplement", "staff"]);
    let collection = run(d, &["collection", "Theses"]);
    run(d, &["join", &deposit, &collection]);
    upload_as(
        d,
        &deposit,
        &primary,
        (1, None),
        b"%PDF-1",
        "application/pdf",
    );
    upload_as(d, &deposit, &tables, (2, None), b"a,b", "text/csv");
    upload(d, &deposit, &notes, 3, None, b"staff");
    let open = || {
        ElzevirStore::open(
            &d.join("elzevir.db"),
            &StoreConfig::default(),
            ElzevirHandler,
        )
        .unwrap()
    };
    let instance = elzevir_domain::catalog::InstanceId(1);
    // A draft is not exported.
    assert_eq!(open().deposit(instance).unwrap(), None);
    run(d, &["publish", &deposit]);
    let exported = open().deposit(instance).unwrap().unwrap();
    assert_eq!(format!("{:032x}", exported.id.0), deposit);
    let primary_file = exported.primary.as_ref().unwrap();
    assert_eq!(
        (
            primary_file.media_type.as_str(),
            primary_file.bytes,
            primary_file.seq
        ),
        ("application/pdf", 6, 1)
    );
    let supplements: Vec<_> = exported
        .supplements
        .iter()
        .map(|f| f.label.as_str())
        .collect();
    assert_eq!(supplements, ["Tables"]);
    let collections: Vec<_> = exported.collections.iter().map(|c| c.1.as_str()).collect();
    assert_eq!(collections, ["Theses"]);
    let base = IriBase::new("https://library.example/bf").with_server("https://library.example");
    let turtle = export_rdf(&open(), instance, RdfFormat::Turtle, &base)
        .unwrap()
        .unwrap();
    assert!(turtle.contains(&format!("<https://library.example/bf/deposits/{deposit}>")));
    assert!(turtle.contains(&format!("<https://library.example/repository/{deposit}>")));
    assert!(turtle.contains(&format!(
        "<https://library.example/bf/digital-collections/{collection}>"
    )));
    assert!(!turtle.contains(&notes), "{turtle}");
    // A hidden Instance exports no deposit; a withdrawn deposit neither.
    let db = rusqlite::Connection::open(d.join("elzevir.db")).unwrap();
    db.execute("UPDATE instances SET opac_hidden = 1 WHERE id = 1", [])
        .unwrap();
    assert_eq!(open().deposit(instance).unwrap(), None);
    db.execute("UPDATE instances SET opac_hidden = 0 WHERE id = 1", [])
        .unwrap();
    run(d, &["withdraw", &deposit]);
    assert_eq!(open().deposit(instance).unwrap(), None);
}

#[test]
fn the_marc_export_writes_the_deposit_page_once_across_a_round_trip() {
    // deposit.md, stage 5, items 26 and 29.
    use elzevir_app::catalog::StatementReader;
    use elzevir_app::export::{Addressed, RecordFormat, export_record};
    use elzevir_app::marc_mapping::marc_to_bibframe;
    use elzevir_app::oai::DcElement;
    use elzevir_domain::catalog::InstanceId;
    use elzevir_domain::statement::{EntityKind, EntityRef};
    use elzevir_marc::{Limits, Record, RecordRef};
    let fixture = institution();
    let d = fixture.path();
    let deposit = published_pdf(d);
    let page = format!("https://library.example/repository/{deposit}");
    let store = ElzevirStore::open(
        &d.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let addressed = Addressed::new(&store, Some("https://library.example/".to_owned()));
    let export = |instance: i64, format| {
        export_record(&addressed, InstanceId(instance), format, &Limits::default())
            .unwrap()
            .unwrap()
    };
    let expected = vec![(
        b"40".to_vec(),
        vec![
            (b'u', page.clone()),
            (b'q', "application/pdf".to_owned()),
            (b's', "6".to_owned()),
        ],
    )];
    let marc21 = export(1, RecordFormat::Marc21);
    assert_eq!(locators(&marc21), expected);
    let unimarc = export(1, RecordFormat::Unimarc);
    assert_eq!(locators(&unimarc)[0].0, b"4 ");
    let xml = String::from_utf8(export(1, RecordFormat::MarcXml)).unwrap();
    assert!(xml.contains(&page), "{xml}");
    // Without the server's address, no 856.
    let plain = Addressed::new(&store, None);
    let bytes = export_record(
        &plain,
        InstanceId(1),
        RecordFormat::Marc21,
        &Limits::default(),
    )
    .unwrap()
    .unwrap();
    assert!(locators(&bytes).is_empty());
    // OAI-PMH and SRU read the same record: Dublin Core gains the page and the media type
    // (item 27).
    let marc = elzevir_app::oai::marc(&addressed, InstanceId(1), false)
        .unwrap()
        .unwrap();
    let dc = elzevir_app::oai::dublin_core(&marc);
    assert!(
        dc.contains(&(DcElement::Identifier, page.clone())),
        "{dc:?}"
    );
    assert!(dc.contains(&(DcElement::Format, "application/pdf".to_owned())));
    // BIBFRAME has it as an Item of its own, the only one (oai-pmh.md, item 16a).
    let base = elzevir_app::rdf::IriBase::new("https://library.example/bibframe")
        .with_server("https://library.example");
    let rdf = elzevir_app::oai::bibframe(&addressed, InstanceId(1), &base, false)
        .unwrap()
        .unwrap();
    assert!(
        rdf.contains(&format!("<bf:electronicLocator rdf:resource=\"{page}\"/>")),
        "{rdf}"
    );
    assert_eq!(rdf.matches("<bf:Item ").count(), 1);
    // The export read back replaces the record: the page is no statement of the
    // Instance, and the next export still has it once.
    let parsed = Record::from_ref(&RecordRef::parse(&marc21, &Limits::default()).unwrap());
    let record = marc_to_bibframe(&parsed, Some(marc21.clone())).unwrap();
    let submit = |command| {
        store
            .submit(WriteCommand::Catalog(command))
            .unwrap()
            .wait()
            .unwrap()
    };
    submit(CatalogCommand::ReplaceRecord {
        instance: InstanceId(1),
        record: Box::new(record.clone()),
    });
    submit(CatalogCommand::AddRecord(Box::new(record)));
    for instance in [1, 2] {
        let statements = store
            .statements(EntityRef {
                entity: EntityKind::Instance,
                id: instance,
            })
            .unwrap();
        assert!(
            statements
                .iter()
                .all(|statement| statement.property != "electronicLocator"),
            "{statements:?}"
        );
    }
    assert_eq!(locators(&export(1, RecordFormat::Marc21)), expected);
    // A copy of the record is not the deposit's: it names no page.
    assert!(locators(&export(2, RecordFormat::Marc21)).is_empty());
    store.shutdown().unwrap();
}

/// A published deposit of Instance 1 with a six-byte PDF as its public primary file.
fn published_pdf(d: &Path) -> String {
    let deposit = run(d, &["draft", "1"]);
    let primary = run(d, &["add-file", &deposit, "Full text", "primary", "public"]);
    upload_as(
        d,
        &deposit,
        &primary,
        (1, None),
        b"%PDF-1",
        "application/pdf",
    );
    run(d, &["publish", &deposit]);
    deposit
}

/// The indicators and subfields of one `856`.
type Locator = (Vec<u8>, Vec<(u8, String)>);

/// The `856` fields of an ISO 2709 record.
fn locators(bytes: &[u8]) -> Vec<Locator> {
    use elzevir_marc::{Field, Limits, Record, RecordRef};
    let record = Record::from_ref(&RecordRef::parse(bytes, &Limits::default()).unwrap());
    record
        .fields
        .into_iter()
        .filter_map(|field| match field {
            Field::Data {
                tag,
                indicators,
                subfields,
            } if tag.as_bytes() == b"856" => Some((
                indicators.to_vec(),
                subfields
                    .into_iter()
                    .map(|s| (s.code, String::from_utf8(s.value).unwrap()))
                    .collect(),
            )),
            _ => None,
        })
        .collect()
}
