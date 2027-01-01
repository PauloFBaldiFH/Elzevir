// SPDX-License-Identifier: GPL-3.0-or-later
//! Initialization preserves existing work and creates a usable administrator.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

use elzevir_app::staff::{Permission, StaffDirectory, log_in};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

const PASSWORD: &str = "fictional-init-password-123";

#[test]
fn installer_port_preflight_refuses_an_occupied_address_without_creating_data() {
    let root = tempfile::tempdir().unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let result = init(
        root.path(),
        &["--check-port", "--listen", &address],
        PASSWORD,
    );
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("listen address is unavailable"));
    assert!(!root.path().join("elzevir.toml").exists());
    assert!(!root.path().join("data-local").exists());
}

fn init(directory: &Path, extra: &[&str], password: &str) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_elzevir"));
    command.arg("init");
    if !extra.contains(&"--name") {
        command.args(["--name", "Biblioteca de demonstração"]);
    }
    if !extra.contains(&"--data-dir") {
        command.args(["--data-dir", "data-local"]);
    }
    command
        .args(extra)
        .current_dir(directory)
        .env("ELZEVIR_STAFF_PASSWORD", password)
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

fn open(directory: &Path) -> ElzevirStore {
    ElzevirStore::open(
        &directory.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

#[test]
fn initializes_a_private_config_and_a_usable_admin_without_plaintext_password() {
    let root = tempfile::tempdir().unwrap();
    let result = init(root.path(), &[], PASSWORD);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(!String::from_utf8_lossy(&result.stdout).contains(PASSWORD));
    assert!(!String::from_utf8_lossy(&result.stderr).contains(PASSWORD));
    let source = std::fs::read_to_string(root.path().join("elzevir.toml")).unwrap();
    assert!(!source.contains(PASSWORD));
    assert!(!source.contains("argon2"));
    let config: toml::Value = toml::from_str(&source).unwrap();
    assert_eq!(
        config["institution"]["name"].as_str(),
        Some("Biblioteca de demonstração")
    );
    let data = root.path().join("data-local");
    assert_eq!(
        config["server"]["data_dir"].as_str(),
        data.canonicalize().unwrap().to_str()
    );
    let store = open(&data);
    let account = store.by_login("admin").unwrap().unwrap();
    assert!(account.password_hash.starts_with("$argon2id$"));
    let identity = log_in(&store, "admin", PASSWORD).unwrap();
    for permission in [
        Permission::StaffInterface,
        Permission::System,
        Permission::Cataloguing,
        Permission::OperateDesk,
        Permission::EditPatrons,
    ] {
        assert!(identity.can(permission));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&data).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            std::fs::metadata(root.path().join("elzevir.toml"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }
}

/// The day and the first backup of a library both follow the time zone chosen for it.
#[test]
fn the_first_backup_follows_the_time_zone_chosen_for_the_library() {
    let root = tempfile::tempdir().unwrap();
    let result = init(root.path(), &["--time-zone", "america/manaus"], PASSWORD);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let zone = |file: &str, table: &str| {
        let text = std::fs::read_to_string(root.path().join("data-local").join(file)).unwrap();
        let read: toml::Value = toml::from_str(&text).unwrap();
        read[table]["time_zone"].as_str().unwrap().to_owned()
    };
    assert_eq!(zone("elzevir.toml", "library"), "America/Manaus");
    assert_eq!(zone("operations.toml", "daily"), "America/Manaus");
}

#[test]
fn rerunning_init_never_resets_credentials_or_rewrites_config() {
    let root = tempfile::tempdir().unwrap();
    assert!(init(root.path(), &[], PASSWORD).status.success());
    let config = std::fs::read(root.path().join("elzevir.toml")).unwrap();
    let store = open(&root.path().join("data-local"));
    let digest = store.digest().unwrap();
    assert!(
        !init(root.path(), &[], "a-different-password")
            .status
            .success()
    );
    assert_eq!(
        std::fs::read(root.path().join("elzevir.toml")).unwrap(),
        config
    );
    assert_eq!(store.digest().unwrap(), digest);
    assert!(log_in(&store, "admin", PASSWORD).is_ok());
}

#[test]
fn preserves_existing_paths_and_rejects_bad_input_without_side_effects() {
    let long_name = "é".repeat(201);
    for extra in [
        vec!["--login", "bad login"],
        vec!["--name", "   "],
        vec!["--name", "Library\n"],
        vec!["--name", &long_name],
        vec!["--data-dir", ""],
        vec!["--data-dir", "elzevir.toml"],
        vec!["--data-dir", "missing/data"],
        vec!["--config", "missing/elzevir.toml"],
    ] {
        let root = tempfile::tempdir().unwrap();
        assert!(!init(root.path(), &extra, PASSWORD).status.success());
        assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 0);
    }
    for password in ["short", &"x".repeat(1025)] {
        let root = tempfile::tempdir().unwrap();
        assert!(!init(root.path(), &[], password).status.success());
        assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 0);
    }
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("data-local")).unwrap();
    std::fs::write(root.path().join("data-local/user-file"), "preserve").unwrap();
    assert!(!init(root.path(), &[], PASSWORD).status.success());
    assert_eq!(
        std::fs::read_to_string(root.path().join("data-local/user-file")).unwrap(),
        "preserve"
    );
    assert!(!root.path().join("elzevir.toml").exists());
}

#[test]
fn explicit_stdin_overrides_environment_and_custom_paths_are_escaped() {
    let root = tempfile::tempdir().unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args([
            "init",
            "--name",
            "Test library",
            "--password-stdin",
            "--data-dir",
            "data with 'quotes'",
            "--login",
            "librarian",
            "--insecure-cookies",
        ])
        .current_dir(root.path())
        .env("ELZEVIR_STAFF_PASSWORD", "wrong-password")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(child.stdin.take().unwrap(), "{PASSWORD}").unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let store = open(&root.path().join("data with 'quotes'"));
    assert!(log_in(&store, "librarian", PASSWORD).is_ok());
    assert!(log_in(&store, "librarian", "wrong-password").is_err());
    let config: toml::Value =
        toml::from_str(&std::fs::read_to_string(root.path().join("elzevir.toml")).unwrap())
            .unwrap();
    assert_eq!(config["server"]["insecure_cookies"].as_bool(), Some(true));
}

#[test]
fn noninteractive_init_requires_an_explicit_password_source() {
    let root = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(["init", "--name", "Test library", "--data-dir", "data-local"])
        .current_dir(root.path())
        .env_remove("ELZEVIR_STAFF_PASSWORD")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("--password-stdin"));
    assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 0);
}

#[test]
fn an_existing_config_is_preserved_without_creating_data() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("elzevir.toml"), "user configuration").unwrap();
    assert!(!init(root.path(), &[], PASSWORD).status.success());
    assert_eq!(
        std::fs::read_to_string(root.path().join("elzevir.toml")).unwrap(),
        "user configuration"
    );
    assert!(!root.path().join("data-local").exists());
}

#[cfg(unix)]
#[test]
fn dangling_links_are_never_replaced_or_followed() {
    for target in ["elzevir.toml", "data-local"] {
        let root = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink("missing-target", root.path().join(target)).unwrap();
        assert!(!init(root.path(), &[], PASSWORD).status.success());
        assert!(
            std::fs::symlink_metadata(root.path().join(target))
                .unwrap()
                .is_symlink()
        );
        assert!(!root.path().join("missing-target").exists());
        assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 1);
    }
}

#[test]
#[cfg(unix)]
fn default_init_creates_the_institution_and_index_in_xdg_data_home() {
    let root = tempfile::tempdir().unwrap();
    let data_home = root.path().join("user-share");
    let out = Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(["init", "--name", "Library"])
        .env("XDG_DATA_HOME", &data_home)
        .env("ELZEVIR_STAFF_PASSWORD", PASSWORD)
        .current_dir(root.path())
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let data = data_home.join("elzevir");
    assert!(data.join("server.toml").is_file());
    assert!(data.join("index/meta.json").is_file());
    assert!(log_in(&open(&data), "admin", PASSWORD).is_ok());
}

#[test]
fn a_setup_profile_grants_its_first_branch_to_the_first_administrator() {
    // staff-profiles.md, item 38: the administrator made at installation reads the
    // individual circulation records of the only branch there is.
    let root = tempfile::tempdir().unwrap();
    let result = init(root.path(), &["--profile", "public"], PASSWORD);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let db = rusqlite::Connection::open(root.path().join("data-local/elzevir.db")).unwrap();
    let granted: Vec<(String, i64)> = db
        .prepare(
            "SELECT s.login, g.branch_id FROM report_branch_grants g
             JOIN staff_accounts s ON s.id = g.staff_id",
        )
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let branch: i64 = db
        .query_row("SELECT id FROM branches", [], |row| row.get(0))
        .unwrap();
    assert_eq!(granted, vec![("admin".to_owned(), branch)]);
}

/// Adds a fictional patron of `branch` in a new category.
fn first_patron(
    store: &ElzevirStore,
    branch: elzevir_domain::catalog::BranchId,
) -> elzevir_domain::patron::PatronId {
    use elzevir_app::commands::{WriteCommand, WriteOutput};
    use elzevir_app::patrons::{
        CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
    };
    use jiff::civil::date;

    let run = |command| store.submit(command).unwrap().wait().unwrap();
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = run(
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Adult".to_owned(),
            enrolment: elzevir_domain::patron::Enrolment::Until(date(2027, 12, 31)),
        })),
    ) else {
        panic!("a category is created");
    };
    let WriteOutput::Patrons(PatronOutput::Added(patron)) = run(WriteCommand::Patrons(
        PatronCommand::Add(Box::new(PatronFields {
            cardnumber: "000123".to_owned(),
            surname: "Fictional".to_owned(),
            first_name: None,
            preferred_name: None,
            second_email: None,
            external_id: None,
            cpf: None,
            date_of_birth: None,
            email: None,
            phone: None,
            mobile_number: None,
            address: None,
            branch,
            category,
            enrolled: date(2026, 12, 1),
            expires: None,
            staff_note: None,
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        })),
    )) else {
        panic!("a patron is added");
    };
    patron
}

/// Registers a branch, a policy, a patron and an Item, as the staff of a new library do,
/// and lends the Item: the library's first loan.
fn first_loan(store: &ElzevirStore) -> elzevir_app::circulation_rules::CirculationOutput {
    use elzevir_app::catalog::{
        CatalogCommand, CatalogOutput, CatalogReader, ItemData, ItemStatus, NewInstance, NewItem,
        NewRecord, RecordItems,
    };
    use elzevir_app::circulation_rules::CirculationCommand;
    use elzevir_app::codes::{CodeTable, NamedCode};
    use elzevir_app::commands::{WriteCommand, WriteOutput};
    use elzevir_app::loans::CheckoutRequest;

    let run = |command| store.submit(command).unwrap().wait().unwrap();
    for (table, code, name) in [
        (CodeTable::Branch, "B1", "Central"),
        (CodeTable::ItemType, "P1", "Books"),
    ] {
        run(WriteCommand::Catalog(CatalogCommand::NameCodes(vec![
            NamedCode {
                table,
                code: code.to_owned(),
                name: name.to_owned(),
            },
        ])));
    }
    let branches = store.codes().unwrap().branches;
    let branch = branches.iter().find(|b| b.name == "Central").unwrap().id;
    let patron = first_patron(store, branch);
    let WriteOutput::Catalog(CatalogOutput::Record { instance, .. }) = run(WriteCommand::Catalog(
        CatalogCommand::AddRecord(Box::new(NewRecord {
            work_title: "Dom Casmurro".to_owned(),
            work_description: elzevir_domain::statement::Description::default(),
            hub: None,
            relations: Vec::new(),
            classification: None,
            classification_scheme: None,
            summary: None,
            audience: None,
            languages: Vec::new(),
            contributions: Vec::new(),
            subjects: Vec::new(),
            items: RecordItems::default(),
            source: None,
            instance: NewInstance {
                title: "Dom Casmurro".to_owned(),
                ..NewInstance::default()
            },
        })),
    )) else {
        panic!("a record is added");
    };
    run(WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(
        NewItem {
            instance,
            item: ItemData {
                barcode: Some("I1".to_owned()),
                status: ItemStatus::default(),
                ..ItemData::new("B1", "P1")
            },
        },
    ))));
    let answer = run(WriteCommand::Circulation(CirculationCommand::Checkout(
        CheckoutRequest {
            patron,
            barcode: "I1".to_owned(),
            desk: branch,
            on_site: false,
            // What the desk would have to confirm refuses here.
            confirmed: false,
            exception: None,
            later_in_list: false,
            chosen_due: None,
            keep_loan_period: false,
            automatic_renewal: false,
            at: "2026-12-21T10:00[America/Sao_Paulo]".parse().unwrap(),
        },
    )));
    let WriteOutput::Circulation(output) = answer else {
        panic!("a checkout answers with circulation");
    };
    output
}

/// The library answers its choices as the profile it started from, which nobody undoes, and
/// without a profile answers none (library-profiles.md, item 20).
fn answers_as(store: &ElzevirStore, profile: Option<&str>) {
    use elzevir_app::circulation_rules::RuleBook as _;
    use elzevir_app::circulation_settings::{ChoiceKey, CirculationSettingsStore as _, in_force};
    use elzevir_app::library_profiles::{Applied, Proposal, Standing, answers, undoable};
    use elzevir_data::library_profile::LibraryProfile;
    use elzevir_domain::policy::Source;
    let applications = store.profile_applications().unwrap();
    let Some(profile) = profile else {
        assert_eq!(applications, []);
        let policies = store.policies_in_force().unwrap();
        // The installation answers that an inventory number belongs to one Item
        // (quality-rules.md, item 34). Three more choices start answered in every library, because Koha's own value would end a
        // session too late, show the reading history or write a code nobody chose
        // (policy-choices.md).
        let answered: Vec<_> = (ChoiceKey::ALL.into_iter())
            .filter(|choice| in_force(&policies, *choice).source != Source::KohaDefault)
            .collect();
        assert_eq!(
            answered,
            [
                ChoiceKey::SessionMinutes,
                ChoiceKey::OrganizationCode,
                ChoiceKey::StaffSeeHistory,
                ChoiceKey::UniqueInventoryNumber
            ]
        );
        return;
    };
    let profile = LibraryProfile::from_key(profile).unwrap();
    let [application] = applications.as_slice() else {
        panic!("{applications:?}");
    };
    assert!(application.origin && application.profile == Applied::Kind(profile));
    assert_eq!(undoable(&applications), None);
    for answer in answers(
        Proposal::of(profile),
        &store.policies_in_force().unwrap(),
        &store.rules().unwrap(),
    ) {
        assert_eq!(answer.standing, Standing::Same, "{profile:?}: {answer:?}");
    }
}

#[test]
fn a_new_library_lends_its_first_item_for_two_weeks_without_a_confirmation() {
    // rules.md, items 20 to 22: every new library starts with a loan rule, with or without
    // a setup profile.
    use elzevir_app::circulation_rules::{CirculationOutput, RuleBook};
    use elzevir_domain::circulation_rules::RuleScopeKey;
    for (profile, loans, suspends) in [
        (None, "5", false),
        (Some("public"), "5", true),
        (Some("school"), "3", true),
        (Some("university"), "5", true),
        (Some("specialized"), "5", false),
    ] {
        let root = tempfile::tempdir().unwrap();
        let extra: Vec<&str> = profile
            .iter()
            .flat_map(|name| ["--profile", name])
            .collect();
        let result = init(root.path(), &extra, PASSWORD);
        assert!(result.status.success(), "{result:?}");
        // The command line says what the library starts with.
        let printed = String::from_utf8_lossy(&result.stdout).into_owned();
        assert!(
            printed.contains(loans) && printed.contains("14"),
            "{printed}"
        );

        let store = open(&root.path().join("data-local"));
        let mut rules: Vec<(&str, String)> = store
            .rules()
            .unwrap()
            .into_iter()
            .map(|rule| {
                assert_eq!(rule.scope, RuleScopeKey::default(), "{profile:?}");
                (rule.kind.koha_name(), rule.value)
            })
            .collect();
        rules.sort();
        let expected = [
            ("holds_per_record", "1"),
            ("issuelength", "14"),
            ("lengthunit", "days"),
            ("maxissueqty", loans),
            ("onshelfholds", "1"),
            ("renewalperiod", "14"),
            ("renewalsallowed", "3"),
            ("reservesallowed", loans),
        ];
        let mut expected: Vec<_> = expected
            .into_iter()
            .chain(suspends.then_some(("finedays", "1")))
            .map(|(kind, value)| (kind, value.to_owned()))
            .collect();
        expected.sort();
        assert_eq!(rules, expected, "{profile:?}");
        answers_as(&store, profile);

        let CirculationOutput::CheckedOut(loan) = first_loan(&store) else {
            panic!("a checkout lends");
        };
        assert_eq!(
            loan.due.date(),
            jiff::civil::date(2027, 1, 4),
            "{profile:?}"
        );
    }
}
