// SPDX-License-Identifier: GPL-3.0-or-later
//! The catalog settings and the next automatic barcode of each format, read from the
//! catalog (docs/specs/catalog/automatic-barcodes.md, items 3 to 9, 16 and 17).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;

use elzevir_app::catalog::CatalogCommand;
use elzevir_app::catalog_settings::{
    CatalogChoice, CatalogSettings, CatalogSettingsCommand, CatalogSettingsError,
    CatalogSettingsRefusal, CatalogSettingsStore,
};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::export::item_codes;
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::barcode::AutoBarcode;
use elzevir_domain::barcode_format::{AutomaticRefusal, BarcodePrefix};
use elzevir_domain::bin_period::BinPeriod;
use elzevir_marc::Limits;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;

const STAFF_EXPORT: &[u8] =
    include_bytes!("../../elzevir-app/tests/data/koha-staff-bibs-1-200.mrc");

fn open(dir: &tempfile::TempDir) -> ElzevirStore {
    ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn admin(store: &ElzevirStore) -> StaffId {
    let created = store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: "admin".to_owned(),
            password_hash: String::new(),
            permissions: BTreeSet::from([
                Permission::StaffInterface,
                Permission::CatalogPolicy,
                Permission::StaffAccounts,
            ]),
        }))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::StaffCreated(staff) = created else {
        panic!("expected an account, got {created:?}")
    };
    staff
}

/// A catalog whose Items have exactly `barcodes`, the others none.
fn with_barcodes(dir: &tempfile::TempDir, barcodes: &[&str]) -> ElzevirStore {
    let store = open(dir);
    let codes = item_codes(STAFF_EXPORT, Limits::default()).unwrap();
    let named = codes
        .branches
        .into_iter()
        .map(|code| (CodeTable::Branch, code))
        .chain(
            codes
                .item_types
                .into_iter()
                .map(|code| (CodeTable::ItemType, code)),
        );
    for (table, code) in named {
        store
            .submit(WriteCommand::Catalog(CatalogCommand::NameCodes(vec![
                NamedCode {
                    table,
                    name: code.clone(),
                    code,
                },
            ])))
            .unwrap()
            .wait()
            .unwrap();
    }
    import_marc21(STAFF_EXPORT, &store, &ImportOptions::default()).unwrap();
    let db = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    db.execute("UPDATE items SET barcode = NULL", []).unwrap();
    let items: Vec<i64> = {
        let mut statement = db.prepare("SELECT id FROM items ORDER BY id").unwrap();
        statement
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    assert!(items.len() >= barcodes.len());
    for (item, barcode) in items.iter().zip(barcodes) {
        db.execute(
            "UPDATE items SET barcode = ?2 WHERE id = ?1",
            rusqlite::params![item, barcode],
        )
        .unwrap();
    }
    store
}

#[test]
fn the_screen_saves_the_format_over_the_version_it_read() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let staff = admin(&store);
    // A database made before this part: the file still gives the format (item 16).
    assert_eq!(
        store.catalog_settings().unwrap(),
        CatalogSettings {
            auto_barcode: None,
            row_version: 1,
            ..CatalogSettings::default()
        }
    );
    let save = |format, row_version| {
        store.change(
            staff,
            CatalogSettingsCommand::Save {
                auto_barcode: format,
                row_version,
            },
        )
    };
    save(AutoBarcode::Annual, 1).unwrap();
    assert_eq!(
        store.catalog_settings().unwrap(),
        CatalogSettings {
            auto_barcode: Some(AutoBarcode::Annual),
            row_version: 2,
            ..CatalogSettings::default()
        }
    );
    // Edge case 12: another admin saved first.
    assert_eq!(
        save(AutoBarcode::Ean13, 1),
        Err(CatalogSettingsError::Refused(CatalogSettingsRefusal::Stale))
    );
    save(AutoBarcode::Off, 2).unwrap();
    assert_eq!(
        store.catalog_settings().unwrap().auto_barcode,
        Some(AutoBarcode::Off)
    );
    // The switch writes Koha's format whatever version is stored (item 20).
    store
        .submit(WriteCommand::CatalogSettings(
            CatalogSettingsCommand::MigrateKoha {
                auto_barcode: AutoBarcode::BranchYearMonth,
            },
        ))
        .unwrap()
        .wait()
        .unwrap();
    assert_eq!(
        store.catalog_settings().unwrap(),
        CatalogSettings {
            auto_barcode: Some(AutoBarcode::BranchYearMonth),
            row_version: 4,
            ..CatalogSettings::default()
        }
    );
    let kinds: Vec<(String, Option<i64>)> = store
        .readers()
        .read(|c| {
            let mut statement = c.prepare(
                "SELECT kind, actor FROM audit_log WHERE kind LIKE 'catalog_settings.%'
                 ORDER BY seq",
            )?;
            statement
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect::<Result<Vec<_>, _>>()
        })
        .unwrap();
    assert_eq!(
        kinds,
        [
            ("catalog_settings.save".to_owned(), Some(staff.0)),
            ("catalog_settings.save".to_owned(), Some(staff.0)),
            ("catalog_settings.migrate_koha".to_owned(), None),
        ]
    );
}

#[test]
fn each_format_reads_its_next_barcode_from_the_catalog() {
    let dir = tempfile::tempdir().unwrap();
    let store = with_barcodes(
        &dir,
        &[
            "0041",
            "41A",
            "2025-0099",
            "2026-0007",
            "CENTRO26120004",
            "NORTE26110009",
            "9780000000002",
            "9780000000000",
        ],
    );
    let today = date(2026, 12, 12);
    let norte = BarcodePrefix::parse("NORTE").unwrap();
    let next: Vec<(AutoBarcode, Result<Option<String>, AutomaticRefusal>)> = store
        .next_barcodes(today, Some(&norte))
        .unwrap()
        .into_iter()
        .map(|next| (next.format, next.next))
        .collect();
    // Edge cases 1, 3, 5 and 7; the EAN-13 barcodes are the highest made of digits.
    assert_eq!(
        next,
        [
            (AutoBarcode::Off, Ok(None)),
            (
                AutoBarcode::Incremental,
                Ok(Some("9780000000003".to_owned()))
            ),
            (AutoBarcode::Annual, Ok(Some("2026-0008".to_owned()))),
            (
                AutoBarcode::BranchYearMonth,
                Ok(Some("NORTE26120005".to_owned()))
            ),
            (AutoBarcode::Ean13, Ok(Some("9780000000019".to_owned()))),
        ]
    );
    // Edge case 2: only barcodes made of digits count.
    let dir = tempfile::tempdir().unwrap();
    let digits = with_barcodes(&dir, &["0041", "41A", "ABC"]);
    assert_eq!(
        digits
            .next_barcodes(today, None)
            .unwrap()
            .get(1)
            .map(|next| next.next.clone()),
        Some(Ok(Some("42".to_owned())))
    );
    let without_prefix = store.next_barcodes(today, None).unwrap();
    assert_eq!(
        without_prefix.get(3).map(|next| next.next.clone()),
        Some(Err(AutomaticRefusal::NoPrefix))
    );
}

#[test]
fn a_taken_barcode_is_passed_over() {
    // Edge case 10: the counter starts again after 9999, and a taken one is skipped, in
    // any case.
    let dir = tempfile::tempdir().unwrap();
    let store = with_barcodes(&dir, &["NORTE26129999", "norte26120001"]);
    let norte = BarcodePrefix::parse("NORTE").unwrap();
    let next = store
        .next_barcodes(date(2026, 12, 12), Some(&norte))
        .unwrap();
    assert_eq!(
        next.get(3).map(|next| next.next.clone()),
        Some(Ok(Some("NORTE26120002".to_owned())))
    );
}

#[test]
fn call_number_profiles_survive_restart_and_reject_stale_writes() {
    use elzevir_app::call_number::Profile;
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let actor = admin(&store);
    let command = |row_version, profile| CatalogSettingsCommand::Profile {
        name: "Study".into(),
        profile,
        row_version,
    };
    let profile = Profile {
        scope: "*".into(),
        ..Profile::default()
    };
    store
        .change(actor, command(1, Some(Box::new(profile.clone()))))
        .unwrap();
    assert_eq!(
        store.change(actor, command(1, None)),
        Err(CatalogSettingsError::Refused(CatalogSettingsRefusal::Stale))
    );
    store.shutdown().unwrap();
    let store = open(&dir);
    assert_eq!(store.profiles().unwrap().get("Study"), Some(&profile));
    let duplicate = CatalogSettingsCommand::Profile {
        name: "Other".into(),
        row_version: 2,
        profile: Some(Box::new(profile.clone())),
    };
    assert_eq!(
        store.change(actor, duplicate),
        Err(CatalogSettingsError::Refused(
            CatalogSettingsRefusal::InvalidProfile
        ))
    );
    let bad = Profile {
        layout: "{unknown}".into(),
        ..profile
    };
    assert_eq!(
        store.change(actor, command(2, Some(Box::new(bad)))),
        Err(CatalogSettingsError::Refused(
            CatalogSettingsRefusal::InvalidProfile
        ))
    );
    store.change(actor, command(2, None)).unwrap();
    assert!(store.profiles().unwrap().is_empty());
    store.shutdown().unwrap();
}

#[test]
fn assigned_registry_rows_cannot_be_removed_or_reused() {
    use elzevir_app::call_number::Profile;
    use elzevir_app::catalog::{CatalogOutput, CatalogRefusal};
    use elzevir_app::commands::WriteRefusal;
    use elzevir_app::registries::{RegistryChange, RegistryEntry, RegistryList, RegistryRefusal};
    use elzevir_store::CommandFailed;
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let actor = admin(&store);
    let change = |change| {
        store
            .submit(WriteCommand::Catalog(CatalogCommand::ChangeRegistry(
                change,
            )))
            .unwrap()
            .wait()
    };
    let create = |list| {
        let Ok(WriteOutput::Catalog(CatalogOutput::RegistryChanged(Some(entry)))) =
            change(RegistryChange::Create {
                list,
                name: "West".into(),
            })
        else {
            panic!("missing registry entry")
        };
        entry
    };
    let home = create(RegistryList::Branches);
    let RegistryEntry::Branch(branch) = home else {
        panic!("expected branch")
    };
    let shelves = create(RegistryList::Collections(branch));
    let RegistryEntry::Collection(collection) = shelves else {
        panic!("expected collection")
    };
    for (version, entry, scope) in [
        (1, shelves, format!("{}/{}", branch.0, collection.0)),
        (3, home, branch.0.to_string()),
    ] {
        let save = |row_version, profile| {
            store.change(
                actor,
                CatalogSettingsCommand::Profile {
                    name: "Test".into(),
                    row_version,
                    profile,
                },
            )
        };
        save(
            version,
            Some(Box::new(Profile {
                scope,
                ..Profile::default()
            })),
        )
        .unwrap();
        assert!(matches!(
            change(RegistryChange::Delete(entry)),
            Err(CommandFailed::Rejected(WriteRefusal::Catalog(
                CatalogRefusal::Registry(RegistryRefusal::InUse)
            )))
        ));
        save(version + 1, None).unwrap();
        change(RegistryChange::Delete(entry)).unwrap();
    }
    store.shutdown().unwrap();
}

#[path = "catalog_settings/resolution.rs"]
mod resolution;
#[path = "catalog_settings/versions.rs"]
mod versions;

/// The period of the bin is a choice of the same row (docs/specs/catalog/record-bin.md,
/// items 47 to 49): saved over the version read, emptied, and told in order.
#[test]
fn the_period_of_the_bin_is_saved_over_the_version_read() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let staff = admin(&store);
    let choose = |days: Option<u32>, row_version| {
        let choice = CatalogChoice::BinDays(days.map(|days| BinPeriod::from_days(days).unwrap()));
        store.change(
            staff,
            CatalogSettingsCommand::Choose {
                choice,
                row_version,
            },
        )
    };
    let period = || store.catalog_settings().unwrap().bin_period;
    assert_eq!(period(), None);
    choose(Some(36_500), 1).unwrap();
    assert_eq!(period(), BinPeriod::from_days(36_500));
    assert_eq!(
        choose(Some(30), 1),
        Err(CatalogSettingsError::Refused(CatalogSettingsRefusal::Stale))
    );
    choose(Some(0), 2).unwrap();
    assert_eq!(period(), Some(BinPeriod::ForEver));
    choose(None, 3).unwrap();
    assert_eq!(period(), None);
    // What happens after the period is a choice of its own, off until it is turned on.
    assert!(!store.catalog_settings().unwrap().bin_auto_purge);
    for (on, row_version) in [(true, 4), (false, 5)] {
        let choice = CatalogChoice::BinAutoPurge(on);
        let command = CatalogSettingsCommand::Choose {
            choice,
            row_version,
        };
        store.change(staff, command).unwrap();
        assert_eq!(store.catalog_settings().unwrap().bin_auto_purge, on);
    }
    // The format of the same row is as it was.
    assert_eq!(store.catalog_settings().unwrap().auto_barcode, None);

    let logged = store.choice_changes().unwrap();
    assert_eq!(
        logged.iter().map(|entry| entry.choice).collect::<Vec<_>>(),
        [
            CatalogChoice::BinDays(BinPeriod::from_days(36_500)),
            CatalogChoice::BinDays(Some(BinPeriod::ForEver)),
            CatalogChoice::BinDays(None),
            CatalogChoice::BinAutoPurge(true),
            CatalogChoice::BinAutoPurge(false),
        ]
    );
    assert!(
        logged
            .iter()
            .all(|entry| entry.actor.is_some() && entry.at.is_some())
    );
}
