// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of the system's health, of a running server
//! (docs/specs/operations/system-health.md).
#![expect(
    clippy::unwrap_used,
    reason = "integration helpers fail the test on error"
)]

mod running_server;

use std::net::SocketAddr;
use std::path::Path;
use std::time::{Duration, Instant};

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use running_server::{first_round, request, sign_in, start};

const PASSWORD: &str = "synthetic-password";
const PAGE: &str = "/equipe/admin/saude";

fn library(data: &Path) {
    std::fs::write(data.join("elzevir.toml"), "[covers]\nsources = []\n").unwrap();
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (login, permission) in [
        ("ana", Permission::Tasks),
        ("balcao", Permission::OperateDesk),
    ] {
        store
            .submit(WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password(PASSWORD).unwrap(),
                permissions: [Permission::StaffInterface, permission].into(),
            }))
            .unwrap()
            .wait()
            .unwrap();
    }
    store.shutdown().unwrap();
}

fn page(address: SocketAddr, login: &str) -> String {
    let (session, _) = sign_in(address, login, PASSWORD);
    let headers = format!("{session}Accept: text/html\r\n");
    request(address, "GET", PAGE, &headers, "")
}

/// The row of a part, from its name to its end.
fn row<'a>(page: &'a str, name: &str) -> &'a str {
    let (_, rest) = page
        .split_once(&format!("<th scope=\"row\">{name}<br>"))
        .unwrap();
    rest.split_once("</tr>").unwrap().0
}

/// The page once `said` is in the row `name`: the search follows in its own time.
fn until(address: SocketAddr, name: &str, said: &str) -> String {
    let deadline = Instant::now() + Duration::from_mins(1);
    loop {
        let page = page(address, "ana");
        if row(&page, name).contains(said) {
            return page;
        }
        assert!(Instant::now() < deadline, "{said}: {page}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

const HOLDS: &str = "What the search holds";

#[test]
fn a_new_library_reads_its_health_and_an_index_that_lost_a_record_is_told() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    library(data);
    let (_server, address) = start(data);
    first_round(data);
    let page_now = until(address, HOLDS, "Records: 0, all of them.");
    let backup = row(&page_now, "Backup");
    for said in ["No backup was ever made", "No copy leaves this computer"] {
        assert!(backup.contains(said), "{backup}");
    }
    // The daily check of the database is made by itself, and it is whole.
    let database = until(address, "Database", "The database is whole.");
    assert!(!row(&database, "Database").contains("Next step"));
    let notices = row(&page_now, "Notices to patrons");
    assert!(
        notices.contains("E-mail: this library did not set it up"),
        "{notices}"
    );
    // Ana may not open the notice center.
    assert!(!notices.contains("<a "), "{notices}");
    assert!(row(&page_now, "Disk").contains("Free: "));
    assert!(!page_now.contains(data.to_str().unwrap()), "{page_now}");

    // Records written without the change that tells the index: nothing is on its way.
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute_batch("INSERT INTO agents (kind, heading) VALUES (1, 'Autoria inventada');")
        .unwrap();
    let differs = until(
        address,
        HOLDS,
        "Authorities: 0 in the search and 1 in the database.",
    );
    assert!(row(&differs, HOLDS).contains("delete only the folder “index”"));

    let desk = page(address, "balcao");
    assert!(
        desk.contains("403") && desk.contains("Automatic tasks"),
        "{desk}"
    );
    let nobody = request(address, "GET", PAGE, "", "");
    assert!(nobody.contains("/equipe/login"), "{nobody}");
}

/// `[opac]` and `[suggestions]` write the names of a category and of two branches, and the
/// library changes them on the screens: the next start goes on, and the page tells.
#[test]
fn a_name_of_the_file_that_a_screen_changed_does_not_stop_the_server() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    library(data);
    std::fs::write(
        data.join("elzevir.toml"),
        "[covers]\nsources = []\n[opac]\nself_registration = true\n\
         self_registration_category = \"Visitante\"\n\
         self_registration_branches = [\"Bairro\", \"Central\"]\n\
         [suggestions]\nexcluded_categories = [\"Visitante\"]\n",
    )
    .unwrap();
    let database = || rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    database()
        .execute_batch(
            "INSERT INTO branches (name) VALUES ('Bairro'), ('Central');
             INSERT INTO patron_categories (name, enrolment_months) VALUES ('Visitante', 12);",
        )
        .unwrap();
    let names = "Names in the server&#39;s file";
    let form = |address| request(address, "GET", "/conta/cadastro", "", "");
    {
        let (_server, address) = start(data);
        assert!(!page(address, "ana").contains(names));
        assert!(form(address).starts_with("HTTP/1.0 200"));
        // The change shows before the next start.
        database()
            .execute_batch(
                "UPDATE branches SET name = 'Bairro Novo' WHERE name = 'Bairro';
                 UPDATE patron_categories SET name = 'Visitante de fora';",
            )
            .unwrap();
        let now = page(address, "ana");
        let told = row(&now, names);
        assert_eq!(told.matches("“Visitante”").count(), 2, "{told}");
        assert!(told.contains("offers the branch “Bairro”"), "{told}");
        assert!(!told.contains("“Central”"), "{told}");
    }
    let (_server, address) = start(data);
    assert!(row(&page(address, "ana"), names).contains("nobody can enrol there"));
    assert!(form(address).starts_with("HTTP/1.0 404"));
}

const NOTICES: &str = "Notices to patrons";

fn backup(args: &[&str]) -> std::process::Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .arg("backup")
        .args(args)
        .output()
        .unwrap()
}

/// The computer broke, and the backup goes to another one, which has the configuration and
/// none of the secrets (docs/specs/circulation/notices.md, item 18f; backup.md).
#[test]
fn a_library_restored_without_its_passwords_starts_and_tells_which_channels_stopped() {
    let broken = tempfile::tempdir().unwrap();
    let from = broken.path();
    library(from);
    let secret = |name: &str| {
        format!(
            "[covers]\nsources = []\n\
             [notices.email]\nfrom = \"b@example.org\"\nhost = \"127.0.0.1\"\nuser = \"u\"\n\
             password_env = \"{name}\"\n\
             [notices.telegram]\napi = \"http://127.0.0.1:9\"\ntoken_env = \"{name}\"\n\
             [notices.whatsapp]\nurl = \"http://127.0.0.1:9\"\ngateway = \"json\"\n\
             token_env = \"{name}\"\n\
             [notices.sms]\nurl = \"http://127.0.0.1:9\"\ntoken_env = \"{name}\"\n"
        )
    };
    let missing = "ELZEVIR_NO_SUCH_VARIABLE_FOR_TESTS";
    std::fs::write(from.join("elzevir.toml"), secret(missing)).unwrap();
    std::fs::File::create(from.join("elzevir.lock")).unwrap();
    let made = backup(&["now", "--data-dir", from.to_str().unwrap()]);
    let said = String::from_utf8_lossy(&made.stderr).into_owned();
    assert!(made.status.success(), "{said}");
    let artifact: serde_json::Value = serde_json::from_slice(&made.stdout).unwrap();
    let archive = broken.path().join("copy.elzevir.zst");
    let archive = archive.to_str().unwrap();
    let id = artifact["id"].as_str().unwrap();
    let source = from.to_str().unwrap();
    let exported = backup(&[
        "export",
        "--data-dir",
        source,
        "--id",
        id,
        "--output",
        archive,
    ]);
    assert!(exported.status.success());

    let other = tempfile::tempdir().unwrap();
    let data = other.path();
    library(data);
    std::fs::File::create(data.join("elzevir.lock")).unwrap();
    let target = data.to_str().unwrap();
    let restored = backup(&[
        "restore",
        "--confirm-restore",
        "--input",
        archive,
        "--data-dir",
        target,
    ]);
    let said = String::from_utf8_lossy(&restored.stderr).into_owned();
    assert!(restored.status.success(), "{said}");
    let keys = [
        "notices.email.password_env",
        "notices.telegram.token_env",
        "notices.whatsapp.token_env",
        "notices.sms.token_env",
    ];
    for key in keys {
        assert!(said.contains(key), "{key}: {said}");
    }
    {
        let (_server, address) = start(data);
        let page_now = page(address, "ana");
        let notices = row(&page_now, NOTICES);
        assert_eq!(notices.matches("stopped, because").count(), 2, "{notices}");
        for key in keys {
            assert!(notices.contains(key), "{key}: {notices}");
        }
        // What is written there may be the secret itself, by mistake.
        let console = std::fs::read_to_string(data.join("output.log")).unwrap();
        assert!(!page_now.contains(missing) && !console.contains(missing));
    }
    // `PATH` is always set: the secret is back, and so are the channels.
    std::fs::write(data.join("elzevir.toml"), secret("PATH")).unwrap();
    let (_server, address) = start(data);
    let page_now = page(address, "ana");
    let notices = row(&page_now, NOTICES);
    assert!(notices.contains("E-mail: in the last"), "{notices}");
    assert!(!notices.contains("stopped"), "{notices}");
}
