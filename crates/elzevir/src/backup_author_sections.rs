// SPDX-License-Identifier: GPL-3.0-or-later
//! Restore the same mixed library through the CLI and offline panel operations.
use super::{archive, lock, personal_signature, restore, restore_personal};
use elzevir_app::call_number::{
    Profile,
    preview::{Baseline, Submission},
};
use elzevir_app::catalog_settings::{CatalogSettingsCommand, CatalogSettingsStore};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::staff::Permission;
use elzevir_domain::call_number::{AuthorTable, MainEntry};
use std::path::Path;

const FILE: &str = "Ab 100\n@table kids\nAb 007\n";
const CONFIG: &str = "[call_number]\nauthor_table = 'legacy.txt'\n";

fn make_archive(directory: &Path, output: &Path, managed: bool) {
    let data = crate::open_store(directory).unwrap();
    let store = &data.store;
    std::fs::write(directory.join("elzevir.toml"), CONFIG).unwrap();
    std::fs::write(directory.join("legacy.txt"), FILE).unwrap();
    if managed {
        let result = store
            .submit(WriteCommand::Staff(StaffCommand::Create {
                login: "admin".into(),
                password_hash: String::new(),
                permissions: [Permission::StaffInterface, Permission::Administration].into(),
            }))
            .unwrap()
            .wait()
            .unwrap();
        let WriteOutput::StaffCreated(actor) = result else {
            panic!("expected administrator")
        };
        store
            .change(
                actor,
                CatalogSettingsCommand::Profile {
                    name: "Children".into(),
                    row_version: 1,
                    profile: Some(Box::new(Profile {
                        table_name: "kids".into(),
                        ..Profile::default()
                    })),
                },
            )
            .unwrap();
        let input = Submission {
            bytes: b"Ab 008",
            source: "Local",
            edition: "2",
            system: None,
            mapping: &serde_json::from_str(r#"{"encoding":"utf8","section":"kids"}"#).unwrap(),
            profiles: &store.profiles().unwrap(),
            baseline: Baseline::File(&AuthorTable::parse(FILE).unwrap().0),
        };
        let (review, _) = input.review().unwrap();
        let command = review.confirm(&input).unwrap();
        store
            .submit_as(actor.0, WriteCommand::AuthorTable(Box::new(command)))
            .unwrap()
            .wait()
            .unwrap();
    }
    archive::create(
        directory,
        "[institution]\nname = 'Recovered'\n",
        output,
        Some(store.readers()),
    )
    .unwrap();
    data.store.shutdown().unwrap();
}

#[test]
fn cli_and_personal_restore_preserve_managed_and_file_sections() {
    for managed in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let output = root.path().join("test.elzevir.zst");
        let key = root.path().join("backup.key");
        make_archive(&root.path().join("source"), &output, managed);
        for panel in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let target = dir.path();
            crate::open_store(target).unwrap().store.shutdown().unwrap();
            // Exercise a noncanonical parent even on platforms without Windows path prefixes.
            let config = target.join(".").join("server.toml");
            std::fs::write(&config, "[server]\ndata_dir = '.'\n").unwrap();
            if panel {
                // Match panel review and the locked recheck. The signature binds path bytes.
                let config = crate::installation::absolute(&config).unwrap();
                let manifest = archive::verify(&output, &key).unwrap();
                let reviewed = {
                    let _lock = lock(target).unwrap();
                    personal_signature(target, &config, &manifest, true).unwrap()
                };
                restore_personal(target, &output, &key, &config, &reviewed).unwrap();
            } else {
                restore(&output, &key, target, None).unwrap();
            }
            assert_eq!(
                std::fs::read_to_string(target.join("author-table.txt")).unwrap(),
                FILE
            );
            let data = crate::open_store(target).unwrap();
            let store = &data.store;
            assert!(store.managed_author_table("").unwrap().is_none());
            let selected = store.managed_author_table("kids").unwrap();
            assert_eq!(selected.is_some(), managed);
            if let Some(saved) = selected {
                assert_eq!((saved.revision, saved.version), (1, 1));
                assert_eq!(
                    store
                        .profiles()
                        .unwrap()
                        .get("Children")
                        .unwrap()
                        .table_name,
                    "kids"
                );
                assert_eq!(
                    saved
                        .table
                        .lookup(MainEntry::Filing("Ab"), "", "")
                        .unwrap()
                        .notation,
                    "A008"
                );
            }
            data.store.shutdown().unwrap();
        }
    }
}
