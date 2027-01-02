// SPDX-License-Identifier: GPL-3.0-or-later
//! Transfers between branches through the real store: sending by hand, a loan ended
//! first, a hold that holds the Item back, the list to receive and cancelling, and the
//! branch transfer limits (docs/specs/circulation/transfers.md).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::branch_groups::{
    BranchGroupChange, BranchGroupId, BranchGroupRefusal, GroupContent,
};
use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogReader, ItemData, ItemNotes, ItemStatus, NewInstance,
    NewItem, NewRecord, RecordItems,
};
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationOutput, CirculationRefusal, RuleChange,
};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::holds::{CheckinHold, HoldLevel, HoldRefused, HoldRequest};
use elzevir_app::loans::CheckinRefusal;
use elzevir_app::loans::{CheckinRequest, CheckoutRequest, LoanDesk};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::transfers::{
    TransferId, TransferLimitsChange, TransferOutcome, TransferRefusal, TransferRequest,
    Transferred,
};
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId};
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::hold::{HoldMatch, HoldRefusal};
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronId};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;

const AT: &str = "2026-11-20T10:00:00-03:00[America/Sao_Paulo]";

fn submit(
    store: &ElzevirStore,
    command: WriteCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    store.submit(command).unwrap().wait()
}

struct Library {
    store: ElzevirStore,
    central: BranchId,
    north: BranchId,
    category: PatronCategoryId,
    instance: InstanceId,
}

fn library(dir: &tempfile::TempDir) -> Library {
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (table, code, name) in [
        (CodeTable::Branch, "B1", "Central"),
        (CodeTable::Branch, "B2", "Norte"),
        (CodeTable::ItemType, "P1", "Livros"),
    ] {
        submit(
            &store,
            WriteCommand::Catalog(CatalogCommand::NameCodes(vec![NamedCode {
                table,
                code: code.to_owned(),
                name: name.to_owned(),
            }])),
        )
        .unwrap();
    }
    let codes = store.codes().unwrap();
    let branch = |name: &str| codes.branches.iter().find(|b| b.name == name).unwrap().id;
    let Ok(WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category)))) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Adulto".to_owned(),
            enrolment: Enrolment::Until(date(2026, 12, 31)),
        })),
    ) else {
        panic!("no category");
    };
    let Ok(WriteOutput::Catalog(CatalogOutput::Record { instance, .. })) = submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(NewRecord {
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
        }))),
    ) else {
        panic!("no record");
    };
    let library = Library {
        central: branch("Central"),
        north: branch("Norte"),
        store,
        category,
        instance,
    };
    let values = [
        ("reservesallowed", "5"),
        // Items on the shelf may be held, as at the oracle's MAIN (holds.md, item 4.8).
        ("onshelfholds", "1"),
        ("maxissueqty", "5"),
        ("renewalsallowed", "2"),
        ("renewalperiod", "7"),
        ("issuelength", "14"),
    ]
    .iter()
    .map(|(rule, value)| ((*rule).to_owned(), Some((*value).to_owned())))
    .collect();
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values,
        })),
    )
    .unwrap();
    library
}

impl Library {
    fn item(&self, barcode: &str, branch: &str) {
        submit(
            &self.store,
            WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(NewItem {
                instance: self.instance,
                item: ItemData {
                    issue_statement: None,
                    enumeration: None,
                    chronology: None,
                    barcode: Some(barcode.to_owned()),
                    inventory_number: None,
                    home_branch: branch.to_owned(),
                    holding_branch: branch.to_owned(),
                    item_type: "P1".to_owned(),
                    call_number: Some("869.3 A474d".to_owned()),
                    location: None,
                    collection: None,
                    price: None,
                    replacement_price: None,
                    copy_number: None,
                    status: ItemStatus::default(),
                    acquired_on: None,
                    notes: ItemNotes::default(),
                    origin: elzevir_app::catalog::ItemOrigin::default(),
                },
            }))),
        )
        .unwrap();
    }

    fn patron(&self, cardnumber: &str, surname: &str) -> PatronId {
        let Ok(WriteOutput::Patrons(PatronOutput::Added(patron))) = submit(
            &self.store,
            WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
                cardnumber: cardnumber.to_owned(),
                surname: surname.to_owned(),
                first_name: Some("Ana".to_owned()),
                preferred_name: None,
                second_email: None,
                external_id: None,
                cpf: None,
                date_of_birth: None,
                email: None,
                phone: None,
                mobile_number: None,
                address: None,
                branch: self.central,
                category: self.category,
                enrolled: date(2026, 1, 31),
                expires: None,
                staff_note: None,
                reading_history: ReadingHistory::NotKept,
                extra: Vec::new(),
            }))),
        ) else {
            panic!("no patron");
        };
        patron
    }

    fn lend(&self, patron: PatronId, barcode: &str) {
        let done = submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::Checkout(CheckoutRequest {
                patron,
                barcode: barcode.to_owned(),
                desk: self.central,
                on_site: false,
                confirmed: true,
                exception: None,
                keep_loan_period: false,
                later_in_list: false,
                chosen_due: None,
                automatic_renewal: false,
                at: AT.parse().unwrap(),
            })),
        );
        assert!(matches!(
            done,
            Ok(WriteOutput::Circulation(CirculationOutput::CheckedOut(_)))
        ));
    }

    fn hold(&self, patron: PatronId, barcode: &str, pickup: BranchId) {
        let done = self.place_hold(patron, barcode, pickup);
        assert!(matches!(
            done,
            Ok(WriteOutput::Circulation(CirculationOutput::HoldPlaced(_)))
        ));
    }

    fn place_hold(
        &self,
        patron: PatronId,
        barcode: &str,
        pickup: BranchId,
    ) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
        submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::PlaceHold(HoldRequest {
                exception: None,
                patron,
                barcode: barcode.to_owned(),
                level: HoldLevel::Record,
                pickup,
                from: None,
                until: None,
                note: None,
                at: AT.parse().unwrap(),
                send: None,
                by_patron: false,
            })),
        )
    }

    fn rule(&self, name: &str, value: Option<&str>) {
        let values = [(name.to_owned(), value.map(str::to_owned))].into();
        let change = RuleChange {
            scope: RuleScopeKey::default(),
            values,
        };
        submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::SetRules(change)),
        )
        .unwrap();
    }

    fn group(&self, change: BranchGroupChange) -> Result<BranchGroupId, BranchGroupRefusal> {
        match submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::ChangeBranchGroup(change)),
        ) {
            Ok(WriteOutput::Circulation(CirculationOutput::BranchGroupChanged(group))) => Ok(group),
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(
                CirculationRefusal::BranchGroup(refusal),
            ))) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }

    fn limit(&self, blocked: Vec<(BranchId, BranchId)>) {
        let policy = self.store.codes().unwrap().policies.first().unwrap().id;
        submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::SetTransferLimits(
                TransferLimitsChange {
                    policy,
                    blocked,
                    read: None,
                },
            )),
        )
        .unwrap();
    }

    /// The hold a check-in at `desk` finds.
    fn checkin_hold(&self, barcode: &str, desk: BranchId) -> Option<CheckinHold> {
        match submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::Checkin(CheckinRequest {
                barcode: barcode.to_owned(),
                desk,
                at: AT.parse().unwrap(),
                returned: None,
                at_desk: false,
                parts_checked: false,
                fill_hold: false,
                branch_desk: None,
            })),
        ) {
            Ok(WriteOutput::Circulation(CirculationOutput::CheckedIn(done))) => done.hold,
            other => panic!("{other:?}"),
        }
    }

    fn send(
        &self,
        barcode: &str,
        (from, to): (BranchId, BranchId),
        ignore_hold: bool,
    ) -> Result<Transferred, TransferRefusal> {
        match submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::Transfer(TransferRequest {
                barcode: barcode.to_owned(),
                from,
                to,
                ignore_hold,
                at: "2026-11-20T15:00:00-03:00[America/Sao_Paulo]"
                    .parse()
                    .unwrap(),
            })),
        ) {
            Ok(WriteOutput::Circulation(CirculationOutput::Transferred(done))) => Ok(done),
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(
                CirculationRefusal::Transfer(refusal),
            ))) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }

    fn cancel(&self, transfer: TransferId) -> Result<(), TransferRefusal> {
        match submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::CancelTransfer(transfer)),
        ) {
            Ok(WriteOutput::Circulation(CirculationOutput::TransferCancelled { .. })) => Ok(()),
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(
                CirculationRefusal::Transfer(refusal),
            ))) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }

    /// The barcodes and reasons on their way to `branch`.
    fn incoming(&self, branch: BranchId) -> Vec<(String, String, String)> {
        self.store
            .transfers_to_receive(branch)
            .unwrap()
            .into_iter()
            .map(|t| (t.barcode.unwrap_or_default(), t.from, t.reason))
            .collect()
    }
}

fn row(barcode: &str, from: &str, reason: &str) -> (String, String, String) {
    (barcode.to_owned(), from.to_owned(), reason.to_owned())
}

#[test]
fn a_transfer_refuses_unknown_barcodes_and_branches_and_the_same_branch() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.item("0001", "B1");
    let (central, north) = (library.central, library.north);
    assert_eq!(
        library.send("9999", (central, north), false),
        Err(TransferRefusal::UnknownBarcode)
    );
    assert_eq!(
        library.send("0001", (central, BranchId(999)), false),
        Err(TransferRefusal::UnknownBranch)
    );
    assert_eq!(
        library.send("0001", (central, central), false),
        Err(TransferRefusal::SameBranch)
    );
    assert!(library.incoming(central).is_empty());
    assert!(library.incoming(north).is_empty());
    assert_eq!(
        library.cancel(TransferId(1)),
        Err(TransferRefusal::NoTransfer)
    );
}

#[test]
fn an_item_leaves_from_the_desk_replaces_an_open_transfer_and_can_be_cancelled() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.item("0001", "B1");
    let (central, north) = (library.central, library.north);
    // Checked in at the north desk, the Item goes back home to the central branch.
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::Checkin(CheckinRequest {
            barcode: "0001".to_owned(),
            desk: north,
            at: AT.parse().unwrap(),
            returned: None,
            at_desk: false,
            parts_checked: false,
            fill_hold: false,
            branch_desk: None,
        })),
    )
    .unwrap();
    assert_eq!(
        library.incoming(central),
        [row("0001", "Norte", "ReturnToHome")]
    );
    // Sent by hand from the central desk: it leaves from there and replaces the other.
    let done = library.send("0001", (central, north), false).unwrap();
    assert_eq!(done.outcome, TransferOutcome::Sent { ignored: None });
    assert_eq!(done.returned_from, None);
    assert!(library.incoming(central).is_empty());
    assert_eq!(library.incoming(north), [row("0001", "Central", "Manual")]);
    let item = ItemId(done.item.0);
    assert_eq!(library.store.holding_branch(item).unwrap(), Some(central));
    let open = library.store.transfers_to_receive(north).unwrap();
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].sent_at.date(), date(2026, 11, 20));
    library.cancel(open[0].id).unwrap();
    assert!(library.incoming(north).is_empty());
    assert_eq!(library.store.holding_branch(item).unwrap(), Some(central));
    // Cancelled twice, as by two desks.
    assert_eq!(library.cancel(open[0].id), Err(TransferRefusal::NoTransfer));
}

#[test]
fn a_loan_ends_first_and_a_hold_holds_the_item_back_unless_ignored() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.item("0001", "B1");
    let (central, north) = (library.central, library.north);
    let reader = library.patron("000123", "Silva");
    let waiting = library.patron("000124", "Souza");
    library.lend(reader, "0001");
    library.hold(waiting, "0001", north);
    let done = library.send("0001", (central, north), false).unwrap();
    assert_eq!(done.returned_from, Some(reader));
    let TransferOutcome::HoldFound(hold) = done.outcome else {
        panic!("{done:?}");
    };
    assert_eq!(hold.pickup, north);
    assert!(matches!(hold.found, HoldMatch::Reserved(_)));
    // Nothing travels, and the loan stays ended.
    assert!(library.incoming(north).is_empty());
    assert!(
        library
            .store
            .loans(reader, None, date(2026, 11, 20))
            .unwrap()
            .is_empty()
    );
    let anyway = library.send("0001", (central, north), true).unwrap();
    assert_eq!(
        anyway.outcome,
        TransferOutcome::Sent {
            ignored: Some(hold)
        }
    );
    assert_eq!(anyway.returned_from, None);
    assert_eq!(library.incoming(north), [row("0001", "Central", "Manual")]);
}

#[test]
fn a_transfer_limit_refuses_the_transfer_and_the_return_from_that_branch() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.item("0001", "B1");
    library.item("0002", "B1");
    let (central, north) = (library.central, library.north);
    let policy = library.store.codes().unwrap().policies[0].id;
    let limit = |blocked: Vec<(BranchId, BranchId)>| {
        submit(
            &library.store,
            WriteCommand::Circulation(CirculationCommand::SetTransferLimits(
                TransferLimitsChange {
                    policy,
                    blocked,
                    read: None,
                },
            )),
        )
    };
    // The pair of one branch with itself is left out: an Item may always stay.
    limit(vec![(north, central), (central, central), (north, central)]).unwrap();
    assert_eq!(
        library.store.transfer_limits(policy).unwrap(),
        [(north, central)]
    );
    assert_eq!(
        library.send("0001", (north, central), false),
        Err(TransferRefusal::NotAllowed)
    );
    // The other way is open.
    library.send("0001", (central, north), false).unwrap();
    // Checked in at the north desk, the Item could not go back home to the central branch.
    let checkin = |barcode: &str| {
        submit(
            &library.store,
            WriteCommand::Circulation(CirculationCommand::Checkin(CheckinRequest {
                barcode: barcode.to_owned(),
                desk: north,
                at: AT.parse().unwrap(),
                returned: None,
                at_desk: false,
                parts_checked: false,
                fill_hold: false,
                branch_desk: None,
            })),
        )
    };
    let Err(CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Checkin(
        refusal,
    )))) = checkin("0002")
    else {
        panic!("the return went through");
    };
    assert_eq!(refusal, CheckinRefusal::TransferLimit(central));
    // Nothing moved; without the limit it goes home.
    assert!(library.incoming(central).is_empty());
    limit(Vec::new()).unwrap();
    assert!(library.store.transfer_limits(policy).unwrap().is_empty());
    checkin("0002").unwrap();
    assert_eq!(
        library.incoming(central),
        [row("0002", "Norte", "ReturnToHome")]
    );
    let unknown = limit(vec![(north, BranchId(999))]);
    assert!(matches!(
        unknown,
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(
            CirculationRefusal::Transfer(TransferRefusal::UnknownBranch)
        )))
    ));
}

#[test]
fn a_transfer_limit_refuses_a_hold_and_passes_it_over_at_checkin() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.item("0001", "B1");
    let (central, north) = (library.central, library.north);
    let first = library.patron("000123", "Silva");
    let second = library.patron("000124", "Souza");
    // Placed before the limit: picked up at the north branch.
    library.hold(first, "0001", north);
    library.limit(vec![(central, north)]);
    let refused = library.place_hold(second, "0001", north);
    assert!(
        matches!(
            refused,
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(
                CirculationRefusal::Hold(HoldRefused::Rules(HoldRefusal::CannotBeTransferred))
            )))
        ),
        "{refused:?}"
    );
    library.hold(second, "0001", central);
    // The check-in at the central branch passes over the hold the Item cannot reach.
    let found = library.checkin_hold("0001", central).unwrap();
    assert_eq!(found.pickup, central);
    // At the north desk, the first hold is picked up where the Item is.
    let found = library.checkin_hold("0001", north);
    assert_eq!(found.map(|hold| hold.pickup), Some(north));
    // Without the limit, the central check-in finds the first hold again.
    library.limit(Vec::new());
    let found = library.checkin_hold("0001", central).unwrap();
    assert_eq!(found.pickup, north);
}

fn content(name: &str, (holds, returns): (bool, bool), branches: &[BranchId]) -> GroupContent {
    GroupContent {
        name: name.to_owned(),
        holds,
        returns,
        public_search: false,
        staff_search: false,
        patrons_seen: false,
        items_changed: false,
        branches: branches.to_vec(),
    }
}

/// Koha: `Koha::Library::validate_float_sibling`, in `C4::Circulation::AddReturn`.
#[test]
fn an_item_stays_in_a_branch_that_shares_returns_with_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let (central, north) = (library.central, library.north);
    for barcode in ["0001", "0002", "0003"] {
        library.item(barcode, "B1");
    }
    library.rule("returnbranch", Some("returnbylibrarygroup"));
    // With no group the Item goes home, and with one that shares only holds too.
    library.checkin_hold("0001", north);
    let both = [central, north];
    let group = library
        .group(BranchGroupChange::Create(content(
            "Town",
            (true, false),
            &both,
        )))
        .unwrap();
    library.checkin_hold("0002", north);
    let sent = [
        row("0001", "Norte", "ReturnToHome"),
        row("0002", "Norte", "ReturnToHome"),
    ];
    assert_eq!(library.incoming(central), sent);
    let content = content("Town", (true, true), &both);
    library
        .group(BranchGroupChange::Update { group, content })
        .unwrap();
    library.checkin_hold("0003", north);
    assert_eq!(library.incoming(central), sent);
}

/// Koha: `C4::Reserves::CanItemBeReserved` and `CheckReserves` (`from_local_hold_group`,
/// `holdgroup`).
#[test]
fn a_group_lets_its_branches_hold_and_pick_up() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let (central, north) = (library.central, library.north);
    library.item("0001", "B2");
    let patron = library.patron("000123", "Silva");
    let refused = |refusal: HoldRefusal| {
        let done = library.place_hold(patron, "0001", central);
        assert!(
            matches!(
                &done,
                Err(CommandFailed::Rejected(WriteRefusal::Circulation(
                    CirculationRefusal::Hold(HoldRefused::Rules(why))
                ))) if *why == refusal
            ),
            "{done:?}"
        );
    };
    library.rule("hold_fulfillment_policy", Some("holdgroup"));
    refused(HoldRefusal::PickupNotInHoldGroup);
    library.rule("holdallowed", Some("from_local_hold_group"));
    let both = [central, north];
    let group = library
        .group(BranchGroupChange::Create(content(
            "Town",
            (true, false),
            &both,
        )))
        .unwrap();
    library.hold(patron, "0001", central);
    // The Item fills the hold while the two branches are together, and not after.
    assert!(library.checkin_hold("0001", north).is_some());
    library.group(BranchGroupChange::Delete(group)).unwrap();
    assert!(library.checkin_hold("0001", north).is_none());
}

#[test]
fn a_group_is_named_once_and_has_known_branches() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let (central, north) = (library.central, library.north);
    let create = |name: &str, branches: &[BranchId]| {
        library.group(BranchGroupChange::Create(content(
            name,
            (true, false),
            branches,
        )))
    };
    let town = create(" Town ", &[north, central, north]).unwrap();
    let coast = create("Coast", &[north]).unwrap();
    let stored = library.store.branch_groups().unwrap();
    let names: Vec<&str> = stored
        .iter()
        .map(|group| group.content.name.as_str())
        .collect();
    assert_eq!(names, ["Coast", "Town"]);
    assert_eq!(stored[1].content.branches, [central, north]);
    let taken = BranchGroupRefusal::NameTaken("Town".to_owned());
    assert_eq!(create("Town", &[north]), Err(taken.clone()));
    let renamed = |group, name: &str| {
        let content = content(name, (false, false), &[north]);
        library.group(BranchGroupChange::Update { group, content })
    };
    assert_eq!(renamed(coast, "Town"), Err(taken));
    assert_eq!(renamed(town, "Town"), Ok(town));
    assert_eq!(create("Hills", &[]), Err(BranchGroupRefusal::NoBranch));
    assert_eq!(
        create("Hills", &[BranchId(999)]),
        Err(BranchGroupRefusal::UnknownBranch)
    );
    library.group(BranchGroupChange::Delete(coast)).unwrap();
    for gone in [
        renamed(coast, "Coast"),
        library.group(BranchGroupChange::Delete(coast)),
    ] {
        assert_eq!(gone, Err(BranchGroupRefusal::UnknownGroup));
    }
}
