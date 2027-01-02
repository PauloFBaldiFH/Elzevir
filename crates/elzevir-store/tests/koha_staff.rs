// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's staff accounts and their profiles through the real store
//! (docs/specs/operations/staff-profiles.md, items 16 to 20), with fictional staff.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;

use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{KohaPlan, KohaStaffMigrated, StaffLeftover, plan};
use elzevir_app::staff::{LoginRefused, Permission, StaffDirectory, hash_password, log_in};
use elzevir_app::staff_profiles::{ProfileCommand, ProfileName, Reach, StaffProfiles};
use elzevir_domain::catalog::BranchId;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use jiff::tz::TimeZone;

/// Koha 26.05 on the oracle: `bcrypt('Senha fictícia 1', …)`, as in the OPAC tests.
const KOHA_HASH: &str = "$2a$08$KBCwKxOzLha2MUDgW0PjXeL8PLapJrHH7Qyn8x/oWtvIYu16Gx/s2";

/// Staff 1 superlibrarian, 2 and 3 at the desk by sub-permissions, 4 with circulation but
/// no staff interface, 5 an e-mail as login, 6 no login, 7 with the login `admin`, 8 a
/// patron. Only `catalogue` (4) opens the staff interface. `SpecifyDueDate` is on, as Koha
/// ships it.
fn dump() -> String {
    format!(
        "CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), \
         `surname` text, `branchcode` varchar(10), `categorycode` varchar(10), \
         `password` varchar(60), `flags` bigint, `userid` varchar(75));
INSERT INTO `borrowers` VALUES
 (1,'S1','Fictícia','CTR','STAFF','{KOHA_HASH}',1,'chefe'),
 (2,'S2','Fictícia','CTR','STAFF','{KOHA_HASH}',4,'balcao.um'),
 (3,'S3','Fictícia','CTR','STAFF','X03MO1qnZdYdgyfeuILPmQ',4,'balcao-dois'),
 (4,'S4','Fictícia','CTR','STAFF',NULL,2,'sem.acesso'),
 (5,'S5','Fictícia','CTR','STAFF',NULL,4,'pessoa@example.org'),
 (6,'S6','Fictícia','CTR','STAFF',NULL,4,NULL),
 (7,'S7','Fictícia','CTR','STAFF',NULL,4,'admin'),
 (8,'P8','Fictício','CTR','ADU',NULL,0,'leitor');
CREATE TABLE `user_permissions` (`borrowernumber` int, `module_bit` int, `code` varchar(64));
INSERT INTO `user_permissions` VALUES
 (2,1,'circulate_remaining_permissions'),(2,6,'place_holds'),
 (3,1,'circulate_remaining_permissions'),(3,6,'place_holds'),
 (3,10,'remaining_permissions');
CREATE TABLE `systempreferences` (`variable` varchar(50), `value` mediumtext);
INSERT INTO `systempreferences` VALUES ('SpecifyDueDate','1');
"
    )
}

/// Koha's home library `CTR`, as the patrons step of the switch leaves it (item 39 of
/// staff-profiles.md).
fn central_from_koha(dir: &std::path::Path) -> rusqlite::Connection {
    let db = rusqlite::Connection::open(dir.join("elzevir.db")).unwrap();
    db.execute_batch(
        "INSERT INTO branches (id, name) VALUES (7, 'Central');
         INSERT INTO koha_codes (kind, local_id, code) VALUES (1, 7, 'CTR');",
    )
    .unwrap();
    db
}

/// Each report branch grant, by login.
fn report_branches(db: &rusqlite::Connection) -> Vec<(String, i64)> {
    db.prepare(
        "SELECT s.login, g.branch_id FROM report_branch_grants g
         JOIN staff_accounts s ON s.id = g.staff_id",
    )
    .unwrap()
    .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
    .unwrap()
    .collect::<Result<_, _>>()
    .unwrap()
}

fn the_plan() -> KohaPlan {
    plan(
        dump().as_bytes(),
        date(2026, 12, 4),
        &TimeZone::get("America/Sao_Paulo").unwrap(),
    )
    .unwrap()
}

fn migrate(store: &ElzevirStore, plan: &KohaPlan) -> KohaStaffMigrated {
    let answer = store
        .submit(WriteCommand::Staff(StaffCommand::MigrateKoha(Box::new(
            plan.staff_accounts.clone(),
        ))))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::KohaStaffMigrated(done) = answer else {
        panic!("not a staff migration: {answer:?}")
    };
    done
}

/// What the two desk accounts of [`dump`] get.
const DESK: [Permission; 8] = [
    Permission::StaffInterface,
    Permission::OperateDesk,
    Permission::CirculationBackOffice,
    Permission::DeskException,
    Permission::OfflineOperations,
    Permission::ChooseDueDate,
    Permission::Holds,
    Permission::ArticleCopies,
];

#[test]
fn koha_staff_become_accounts_that_follow_profiles() {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    // `elzevir init`'s administrator holds the login `admin` already.
    store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: "admin".to_owned(),
            password_hash: hash_password("first password").unwrap(),
            permissions: Permission::ALL.into(),
        }))
        .unwrap()
        .wait()
        .unwrap();
    // A profile the library made, with the permissions of the superlibrarian.
    // Koha has no sensitive data, so nobody comes with the permission to see it.
    let of_superlibrarian: BTreeSet<_> = (Permission::ALL.into_iter())
        .filter(|one| *one != Permission::SensitivePatronData)
        .collect();
    store
        .submit(WriteCommand::Staff(StaffCommand::Profile(
            ProfileCommand::Save {
                profile: None,
                name: ProfileName::new("Gestão").unwrap(),
                permissions: of_superlibrarian.clone(),
                read: None,
                second_factor: None,
            },
        )))
        .unwrap()
        .wait()
        .unwrap();

    let plan = the_plan();
    assert_eq!(
        plan.staff_left,
        [
            (StaffLeftover::NoStaffInterface, 1),
            (StaffLeftover::NoLogin, 1),
            (StaffLeftover::InvalidLogin, 1),
        ]
        .into()
    );
    let db = central_from_koha(dir.path());
    let done = migrate(&store, &plan);
    assert_eq!(
        done,
        KohaStaffMigrated {
            accounts: 3,
            without_password: 1,
            own_permissions: 0,
            profiles_created: 1,
            profiles_reused: 1,
            logins_taken: 1,
            locked: 0,
            report_branches: 1,
            limited: 0,
            // Item 48: what the library is asked to confirm, in the profiles that came.
            to_confirm: vec![
                ("Gestão".to_owned(), Permission::GIVEN_KNOWINGLY.into()),
                ("Koha 1".to_owned(), [Permission::DeskException].into()),
            ],
        }
    );
    // Only the superlibrarian ran Koha's reports; the desk accounts did not.
    assert_eq!(report_branches(&db), vec![("chefe".to_owned(), 7)]);

    let desk: BTreeSet<_> = DESK.into();
    let profiles = store.profiles().unwrap();
    let named = |name: &str| {
        profiles
            .iter()
            .find(|profile| profile.name == name)
            .unwrap()
    };
    // Edge case 11: `updatecharges` without `borrowers` gives no fines, so both desk
    // accounts share one profile.
    assert_eq!(named("Koha 1").permissions, desk);
    assert_eq!(named("Koha 1").accounts, 2);
    assert_eq!(named("Gestão").accounts, 1);
    // `Koha 2` is the staff interface alone, of `admin`, which did not come: never made.
    assert_eq!(profiles.len(), 2, "{profiles:?}");

    // Item 19: Koha's password works at the staff login; a missing one does not.
    let chefe = log_in(&store, "chefe", "Senha fictícia 1").unwrap();
    assert_eq!(chefe.permissions, of_superlibrarian);
    assert_eq!(
        log_in(&store, "balcao.um", "Senha fictícia 2"),
        Err(LoginRefused::InvalidCredentials)
    );
    assert_eq!(
        log_in(&store, "balcao.um", "Senha fictícia 1")
            .unwrap()
            .permissions,
        desk
    );
    assert_eq!(
        log_in(&store, "balcao-dois", ""),
        Err(LoginRefused::InvalidCredentials)
    );
    assert!(store.by_login("leitor").unwrap().is_none());
    assert_eq!(
        store.by_login("admin").unwrap().unwrap().permissions,
        Permission::ALL.into()
    );

    // Edge case 14: the same dump again adds nothing.
    let again = migrate(&store, &plan);
    assert_eq!((again.accounts, again.logins_taken), (0, 4));
    assert_eq!(store.profiles().unwrap().len(), 2);

    audit_names_no_one(dir.path());
}

/// Item 20: the audit log has the number of accounts, never a login or hash.
fn audit_names_no_one(dir: &std::path::Path) {
    let audit = rusqlite::Connection::open(dir.join("elzevir.db")).unwrap();
    let commands: Vec<String> = audit
        .prepare("SELECT command FROM audit_log WHERE kind = 'staff.migrate_koha'")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(commands.len(), 2);
    for command in &commands {
        assert!(
            !command.contains("chefe") && !command.contains("$2a$"),
            "{command}"
        );
    }
}

/// Item 42d: a Koha that kept its libraries apart leaves each account at its home library,
/// and the superlibrarian everywhere.
#[test]
fn libraries_kept_apart_leave_each_account_at_its_home_library() {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let dump = dump()
        .replace(
            "('SpecifyDueDate','1')",
            "('SpecifyDueDate','1'),('IndependentBranches','1')",
        )
        .replace("(3,'S3','Fictícia','CTR'", "(3,'S3','Fictícia','GONE'");
    let plan = plan(
        dump.as_bytes(),
        date(2026, 12, 4),
        &TimeZone::get("America/Sao_Paulo").unwrap(),
    )
    .unwrap();
    let _db = central_from_koha(dir.path());
    // `balcao.um`, `balcao-dois` and `admin`, whose login no account holds here.
    assert_eq!(migrate(&store, &plan).limited, 3);
    let reach = |login: &str| {
        let account = store.by_login(login).unwrap().unwrap();
        store.reach(account.id).unwrap()
    };
    assert_eq!(reach("chefe"), Reach::Everywhere);
    assert_eq!(reach("balcao.um"), Reach::Only([BranchId(7)].into()));
    // A library that did not come: no branch until a person gives one, never every one.
    assert_eq!(reach("balcao-dois"), Reach::Only([].into()));
}

#[test]
fn the_verifier_compares_the_serials_permissions_of_each_account() {
    use elzevir_app::koha_verify::{Unexplained, serial_permissions};

    // koha-verification.md, item 27: 1 superlibrarian, 2 with two serials sub-permissions,
    // 3 with the whole serials module (bit 15).
    let dump = "CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), \
         `surname` text, `branchcode` varchar(10), `categorycode` varchar(10), \
         `password` varchar(60), `flags` bigint, `userid` varchar(75));
INSERT INTO `borrowers` VALUES
 (1,'S1','Fictícia','CTR','STAFF',NULL,1,'chefe'),
 (2,'S2','Fictícia','CTR','STAFF',NULL,4,'periodicos.um'),
 (3,'S3','Fictícia','CTR','STAFF',NULL,32772,'periodicos.dois');
CREATE TABLE `user_permissions` (`borrowernumber` int, `module_bit` int, `code` varchar(64));
INSERT INTO `user_permissions` VALUES (2,15,'receive_serials'),(2,15,'claim_serials');
";
    let plan = plan(
        dump.as_bytes(),
        date(2026, 12, 15),
        &TimeZone::get("America/Sao_Paulo").unwrap(),
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("elzevir.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    migrate(&store, &plan);
    let check = serial_permissions(&plan, &store.koha_footprint().unwrap());
    assert_eq!((check.in_dump, check.arrived), (3, 3));
    assert!(check.unexplained.is_empty(), "{check:?}");

    // An account that lost a permission Koha gave it is a difference, by borrowernumber.
    let db = rusqlite::Connection::open(path).unwrap();
    db.execute(
        "DELETE FROM staff_permissions WHERE permission = ?1 AND staff_id =
             (SELECT id FROM staff_accounts WHERE login = 'periodicos.um')",
        [Permission::ClaimIssues.as_str()],
    )
    .unwrap();
    assert_eq!(
        serial_permissions(&plan, &store.koha_footprint().unwrap()).unexplained,
        [("2".to_owned(), Unexplained::Field("claim_serials"))]
    );
}

#[test]
fn the_verifier_compares_the_acquisitions_permissions_of_each_account() {
    use elzevir_app::koha_verify::{Unexplained, acquisition_permissions};

    // koha-verification.md, item 32: 1 superlibrarian, 2 with three acquisitions
    // sub-permissions and suggestions, 3 with the whole acquisitions module (bit 11).
    let dump = "CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), \
         `surname` text, `branchcode` varchar(10), `categorycode` varchar(10), \
         `password` varchar(60), `flags` bigint, `userid` varchar(75));
INSERT INTO `borrowers` VALUES
 (1,'S1','Fictícia','CTR','STAFF',NULL,1,'chefe'),
 (2,'S2','Fictícia','CTR','STAFF',NULL,4,'compras.um'),
 (3,'S3','Fictícia','CTR','STAFF',NULL,2052,'compras.dois');
CREATE TABLE `user_permissions` (`borrowernumber` int, `module_bit` int, `code` varchar(64));
INSERT INTO `user_permissions` VALUES (2,11,'order_manage'),(2,11,'order_receive'),\
(2,11,'edit_invoices'),(2,12,'suggestions_manage');
";
    let plan = plan(
        dump.as_bytes(),
        date(2026, 12, 18),
        &TimeZone::get("America/Sao_Paulo").unwrap(),
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("elzevir.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    migrate(&store, &plan);
    let check = acquisition_permissions(&plan, &store.koha_footprint().unwrap());
    assert_eq!((check.in_dump, check.arrived), (3, 3));
    assert!(check.unexplained.is_empty(), "{check:?}");

    // An account that lost a permission Koha gave it is a difference, by borrowernumber.
    let db = rusqlite::Connection::open(path).unwrap();
    db.execute(
        "DELETE FROM staff_permissions WHERE permission = ?1 AND staff_id =
             (SELECT id FROM staff_accounts WHERE login = 'compras.um')",
        [Permission::ReceiveOrders.as_str()],
    )
    .unwrap();
    assert_eq!(
        acquisition_permissions(&plan, &store.koha_footprint().unwrap()).unexplained,
        [("2".to_owned(), Unexplained::Field("order_receive"))]
    );
}
