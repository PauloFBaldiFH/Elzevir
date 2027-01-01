// SPDX-License-Identifier: GPL-3.0-or-later
//! The reach of a staff account through the real command handler
//! (docs/specs/operations/staff-profiles.md, item 42a; evolution roadmap item W2-06).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::circulation_rules::CirculationCommand;
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::desk_exceptions::DeskException;
use elzevir_app::loans::{CheckinRequest, LoanId};
use elzevir_app::staff::{ActiveBranchChanged, Permission, StaffId};
use elzevir_app::staff_profiles::{
    ProfileCommand, ProfileError, ProfileRefusal, Reach, StaffProfiles,
};
use elzevir_app::transfers::TransferRequest;
use elzevir_app::undo_checkout::{BeforeCheckout, UndoCheckout};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::PatronId;
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    manager: StaffId,
    desk: StaffId,
    central: BranchId,
    annex: BranchId,
}

fn open(dir: &tempfile::TempDir) -> ElzevirStore {
    ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let account = |login: &str, permissions: &[Permission]| {
        let created = store
            .submit(WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: String::new(),
                permissions: permissions.iter().copied().collect(),
            }))
            .unwrap()
            .wait()
            .unwrap();
        let WriteOutput::StaffCreated(id) = created else {
            panic!("expected an account, got {created:?}")
        };
        id
    };
    let branch = |name: &str| {
        let created = store
            .submit(WriteCommand::Catalog(CatalogCommand::CreateBranch {
                name: name.to_owned(),
            }))
            .unwrap()
            .wait()
            .unwrap();
        let WriteOutput::Catalog(CatalogOutput::Branch(id)) = created else {
            panic!("expected a branch, got {created:?}")
        };
        id
    };
    let manager = account(
        "gestora",
        &[Permission::StaffInterface, Permission::StaffAccounts],
    );
    let desk = account(
        "balcao",
        &[
            Permission::StaffInterface,
            Permission::OperateDesk,
            Permission::CirculationBackOffice,
        ],
    );
    let (central, annex) = (branch("Central"), branch("Anexo"));
    Library {
        dir,
        store,
        manager,
        desk,
        central,
        annex,
    }
}

impl Library {
    fn limit(&self, reach: Reach) -> Result<(), ProfileError> {
        self.store
            .change(
                self.manager,
                ProfileCommand::SetReach {
                    staff: self.desk,
                    reach,
                },
            )
            .map(|_| ())
    }

    fn sent(&self, command: WriteCommand) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
        self.store.submit_as(self.desk.0, command).unwrap().wait()
    }

    /// The permission and branch the writer refused for, if it refused for the reach.
    fn beyond(&self, command: WriteCommand) -> Option<(Permission, BranchId)> {
        match self.sent(command) {
            Err(CommandFailed::Rejected(WriteRefusal::OutOfReach { permission, branch })) => {
                Some((permission, branch))
            }
            _ => None,
        }
    }
}

fn checkin(desk: BranchId) -> WriteCommand {
    WriteCommand::Circulation(CirculationCommand::Checkin(CheckinRequest {
        barcode: "0001".to_owned(),
        desk,
        returned: None,
        at: "2026-12-21T10:00:00-03:00[America/Bahia]".parse().unwrap(),
        at_desk: false,
        parts_checked: false,
        fill_hold: false,
        branch_desk: None,
    }))
}

fn undo(desk: BranchId) -> WriteCommand {
    WriteCommand::Circulation(CirculationCommand::UndoCheckout(Box::new(UndoCheckout {
        patron: PatronId(1),
        desk,
        barcode: "0001".to_owned(),
        loan: LoanId(1),
        before: BeforeCheckout {
            holding_branch: desk,
            lost: 0,
            lost_on: None,
            put_back: None,
            transfer: None,
            loss: None,
            on_site: None,
            settled: false,
            last_issued_on: None,
            hold: None,
            stood: elzevir_app::undo_checkout::Stood::default(),
        },
        reason: DeskException {
            reason: None,
            note: "Wrong book".to_owned(),
            authorized_by: None,
        },
        at: "2026-12-21T10:00:00-03:00[America/Bahia]".parse().unwrap(),
    })))
}

fn transfer(from: BranchId, to: BranchId) -> WriteCommand {
    WriteCommand::Circulation(CirculationCommand::Transfer(TransferRequest {
        barcode: "0001".to_owned(),
        from,
        to,
        ignore_hold: false,
        at: "2026-12-21T10:00:00-03:00[America/Bahia]".parse().unwrap(),
    }))
}

fn only(branches: &[BranchId]) -> Reach {
    Reach::Only(branches.iter().copied().collect())
}

#[test]
fn a_limited_account_works_only_at_its_branches() {
    let library = library();
    let (central, annex) = (library.central, library.annex);
    // Nobody is limited until someone says so.
    assert_eq!(
        library.store.reach(library.desk).unwrap(),
        Reach::Everywhere
    );
    assert_eq!(library.beyond(checkin(annex)), None);

    library.limit(only(&[central])).unwrap();
    assert_eq!(library.store.reach(library.desk).unwrap(), only(&[central]));
    assert_eq!(
        library.beyond(checkin(annex)),
        Some((Permission::OperateDesk, annex))
    );
    assert_eq!(
        library.beyond(undo(annex)),
        Some((Permission::OperateDesk, annex))
    );
    assert_eq!(library.beyond(undo(central)), None);
    assert_eq!(
        library.beyond(transfer(annex, central)),
        Some((Permission::CirculationBackOffice, annex))
    );
    // Sending to a branch beyond the reach is work of the branch it leaves from.
    assert_eq!(library.beyond(transfer(central, annex)), None);
    assert_eq!(library.beyond(checkin(central)), None);
    let moves = |to: BranchId| {
        WriteCommand::Staff(StaffCommand::ActiveBranch(ActiveBranchChanged {
            staff: library.desk,
            from: None,
            to: to.0,
        }))
    };
    assert_eq!(
        library.beyond(moves(annex)),
        Some((Permission::StaffInterface, annex))
    );
    assert!(library.sent(moves(central)).is_ok());
    // The system has no reach.
    let system = library.store.submit(checkin(annex)).unwrap().wait();
    assert!(
        !matches!(
            system,
            Err(CommandFailed::Rejected(WriteRefusal::OutOfReach { .. }))
        ),
        "{system:?}"
    );

    library.limit(Reach::Everywhere).unwrap();
    assert_eq!(library.beyond(checkin(annex)), None);
    library.store.shutdown().unwrap();
}

#[test]
fn a_reach_is_saved_whole_or_refused_whole() {
    let library = library();
    let refused = |outcome: Result<(), ProfileError>| match outcome {
        Err(ProfileError::Refused(refusal)) => refusal,
        other => panic!("expected a refusal, got {other:?}"),
    };
    library.limit(only(&[library.annex])).unwrap();
    assert_eq!(
        refused(library.limit(only(&[]))),
        ProfileRefusal::EmptyReach
    );
    assert_eq!(
        refused(library.limit(only(&[library.central, BranchId(999)]))),
        ProfileRefusal::UnknownBranch
    );
    // Neither refusal touched what was saved.
    assert_eq!(
        library.store.reach(library.desk).unwrap(),
        only(&[library.annex])
    );
    // Neither narrower nor wider: another account does it.
    let own = library
        .store
        .change(
            library.manager,
            ProfileCommand::SetReach {
                staff: library.manager,
                reach: only(&[library.central]),
            },
        )
        .map(|_| ());
    assert_eq!(refused(own), ProfileRefusal::OwnReach);
    let nobody = library
        .store
        .change(
            library.manager,
            ProfileCommand::SetReach {
                staff: StaffId(999),
                reach: Reach::Everywhere,
            },
        )
        .map(|_| ());
    assert_eq!(refused(nobody), ProfileRefusal::UnknownAccount);
    library.store.shutdown().unwrap();
}

#[test]
fn deleting_the_last_branch_of_a_reach_does_not_open_every_branch() {
    let library = library();
    library.limit(only(&[library.annex])).unwrap();
    library.store.shutdown().unwrap();
    let db = rusqlite::Connection::open(library.dir.path().join("elzevir.db")).unwrap();
    db.execute_batch(&format!(
        "PRAGMA foreign_keys = ON; DELETE FROM branches WHERE id = {};",
        library.annex.0
    ))
    .unwrap();
    drop(db);

    let store = open(&library.dir);
    assert_eq!(store.reach(library.desk).unwrap(), only(&[]));
    let refused = store
        .submit_as(library.desk.0, checkin(library.central))
        .unwrap()
        .wait();
    assert!(
        matches!(
            refused,
            Err(CommandFailed::Rejected(WriteRefusal::OutOfReach { .. }))
        ),
        "{refused:?}"
    );
    store.shutdown().unwrap();
}
