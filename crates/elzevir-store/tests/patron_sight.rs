// SPDX-License-Identifier: GPL-3.0-or-later
//! Whom a staff account limited to some branches sees, through the real command handler
//! (docs/specs/operations/staff-profiles.md, item 42b; evolution roadmap item R-02), with
//! three fictitious branches and one patron of each.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::card_batches::{CardBatchCommand, CardBatches};
use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationRefusal};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::discharges::Discharges;
use elzevir_app::donors::{DonorCommand, DonorName, DonorQuery, Donors};
use elzevir_app::notices::{NoticeId, NoticeQueue};
use elzevir_app::patron_batches::{
    BatchId, Choice, PatronBatchCommand, PatronBatches, PatronChange, PatronFilter,
};
use elzevir_app::patron_details::{DetailRequests, DetailsCommand};
use elzevir_app::patron_enrolment::{EnrolmentCommand, EnrolmentOutput, LinksLeft};
use elzevir_app::patron_erasure::ErasureRequests;
use elzevir_app::patron_sheet::{
    ExpiryUpdate, LineOutcome, LineRefusal, Matchpoint, SheetImport, SheetOptions, SheetReport,
    read,
};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronDesk, PatronDeskError, PatronFields, PatronOutput,
    PatronQuery, PatronRefusal, PatronUpdate, ReadingHistory, TypedPerson,
};
use elzevir_app::pending::PatronsPending;
use elzevir_app::purchase_suggestions::PurchaseSuggestions;
use elzevir_app::self_registration::SelfRegistrations;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::staff_profiles::{ProfileCommand, Reach, StaffProfiles};
use elzevir_app::transfers::{TransferRefusal, TransferRequest};
use elzevir_domain::acquisitions::donor::{Donor, DonorIdentity};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::guarantor::{GuaranteeRule, Guarantor};
use elzevir_domain::mobile_number::NumberDefaults;
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronId};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;

struct Network {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    manager: StaffId,
    desk: StaffId,
    category: PatronCategoryId,
    branches: [BranchId; 3],
    patrons: [PatronId; 3],
}

fn sent(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

fn account(store: &ElzevirStore, login: &str, permissions: &[Permission]) -> StaffId {
    let created = sent(
        store,
        WriteCommand::Staff(StaffCommand::Create {
            login: login.to_owned(),
            password_hash: String::new(),
            permissions: permissions.iter().copied().collect(),
        }),
    );
    let WriteOutput::StaffCreated(id) = created else {
        panic!("expected an account, got {created:?}")
    };
    id
}

/// A patron called "Modelo", so that one word finds all of them.
fn fields(card: &str, branch: BranchId, category: PatronCategoryId) -> PatronFields {
    PatronFields {
        cardnumber: card.to_owned(),
        surname: "Modelo".to_owned(),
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
        enrolled: date(2026, 1, 31),
        expires: None,
        staff_note: None,
        reading_history: ReadingHistory::NotKept,
        extra: Vec::new(),
    }
}

fn network() -> Network {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let manager = account(
        &store,
        "gestora",
        &[Permission::StaffInterface, Permission::StaffAccounts],
    );
    let desk = account(
        &store,
        "balcao",
        &[
            Permission::StaffInterface,
            Permission::OperateDesk,
            Permission::SeePatrons,
            Permission::EditPatrons,
            Permission::MergePatrons,
        ],
    );
    let created = sent(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Estudante".to_owned(),
            enrolment: Enrolment::Months(12),
        })),
    );
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = created else {
        panic!("expected a category, got {created:?}")
    };
    sent(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(
            CategoryChange::SetGuarantee {
                category,
                rule: GuaranteeRule::Allowed,
                may_guarantee: true,
                limits: elzevir_domain::guarantor::GuaranteeLimits::default(),
            },
        )),
    );
    let branches = ["Norte", "Sul", "Leste"].map(|name| {
        let created = sent(
            &store,
            WriteCommand::Catalog(CatalogCommand::CreateBranch {
                name: name.to_owned(),
            }),
        );
        let WriteOutput::Catalog(CatalogOutput::Branch(id)) = created else {
            panic!("expected a branch, got {created:?}")
        };
        id
    });
    let mut card = 0;
    let patrons = branches.map(|branch| {
        card += 1;
        let added = sent(
            &store,
            WriteCommand::Patrons(PatronCommand::Add(Box::new(fields(
                &format!("C{card}"),
                branch,
                category,
            )))),
        );
        let WriteOutput::Patrons(PatronOutput::Added(id)) = added else {
            panic!("expected a patron, got {added:?}")
        };
        id
    });
    let network = Network {
        dir,
        store,
        manager,
        desk,
        category,
        branches,
        patrons,
    };
    network.limit(Reach::Only([branches[0]].into()));
    network
}

impl Network {
    fn limit(&self, reach: Reach) {
        let staff = self.desk;
        self.store
            .change(self.manager, ProfileCommand::SetReach { staff, reach })
            .unwrap();
    }

    fn cards(&self, typed: &str) -> (Vec<String>, u64) {
        let query = PatronQuery::parse(typed).unwrap();
        let page = self.store.search_page(self.desk, &query, 0).unwrap();
        let cards = page.rows.into_iter().map(|row| row.cardnumber).collect();
        (cards, page.total)
    }

    /// The branch whose patrons the account does not see, when the writer refused for it.
    fn unseen(&self, command: PatronCommand) -> Option<BranchId> {
        let done = self
            .store
            .submit_as(self.desk.0, WriteCommand::Patrons(command))
            .unwrap()
            .wait();
        match done {
            Err(CommandFailed::Rejected(WriteRefusal::PatronOutOfSight(branch))) => Some(branch),
            _ => None,
        }
    }

    fn update(&self, patron: usize, to: usize) -> PatronCommand {
        let patron = *self.patrons.get(patron).unwrap();
        let stored = self.store.patron(patron).unwrap().unwrap();
        PatronCommand::Update(Box::new(PatronUpdate {
            sensitive: elzevir_app::patron_fields::SensitiveFields::default(),
            patron,
            row_version: stored.row_version,
            category_notices: false,
            checked_on: None,
            erase: Vec::new(),
            fields: PatronFields {
                branch: *self.branches.get(to).unwrap(),
                ..stored.fields
            },
        }))
    }
}

#[test]
fn a_limited_account_finds_and_counts_only_the_patrons_of_its_branches() {
    let network = network();
    // By a name, by a piece inside a name, by a card, by a card of another branch.
    assert_eq!(network.cards("modelo"), (vec!["C1".to_owned()], 1));
    assert_eq!(network.cards("odelo"), (vec!["C1".to_owned()], 1));
    assert_eq!(network.cards("C1"), (vec!["C1".to_owned()], 1));
    assert_eq!(network.cards("C2"), (Vec::new(), 0));
    let typed = TypedPerson {
        surname: "Modelo".to_owned(),
        first_name: None,
        date_of_birth: None,
    };
    let alike = |actor| {
        let found = network.store.possible_duplicates(actor, &typed).unwrap();
        found.total
    };
    assert_eq!(alike(network.desk), 1);
    assert_eq!(alike(network.manager), 3);
    // Two branches, then none of its own, then every one.
    let [north, south, _] = network.branches;
    network.limit(Reach::Only([north, south].into()));
    assert_eq!(network.cards("modelo").1, 2);
    network.limit(Reach::Everywhere);
    assert_eq!(network.cards("modelo").1, 3);
}

#[test]
fn the_count_past_the_first_page_is_of_the_branches_in_sight() {
    let network = network();
    let [north, south, _] = network.branches;
    for number in 0..60 {
        let branch = if number % 2 == 0 { north } else { south };
        sent(
            &network.store,
            WriteCommand::Patrons(PatronCommand::Add(Box::new(fields(
                &format!("P{number:02}"),
                branch,
                network.category,
            )))),
        );
    }
    let total = |typed: &str, offset| {
        let query = PatronQuery::parse(typed).unwrap();
        let page = network.store.search_page(network.desk, &query, offset);
        page.map(|page| (page.rows.len(), page.total)).unwrap()
    };
    assert_eq!(total("modelo", 0), (31, 31));
    assert_eq!(total("modelo", 30), (1, 31));
    assert_eq!(total("odelo", 30), (1, 31));
}

#[test]
fn a_command_that_names_a_patron_of_another_branch_is_refused_with_the_branch() {
    let network = network();
    let [_, south, _] = network.branches;
    let [ours, theirs, _] = network.patrons;
    assert_eq!(network.unseen(PatronCommand::View(ours)), None);
    assert_eq!(network.unseen(PatronCommand::View(theirs)), Some(south));
    assert_eq!(
        network.unseen(PatronCommand::RevealCpf(theirs)),
        Some(south)
    );
    // Nobody is moved in from a branch out of sight, nor out to one.
    assert_eq!(network.unseen(network.update(0, 0)), None);
    assert_eq!(network.unseen(network.update(1, 0)), Some(south));
    assert_eq!(network.unseen(network.update(0, 1)), Some(south));
    let new = fields("N1", south, network.category);
    assert_eq!(
        network.unseen(PatronCommand::Add(Box::new(new))),
        Some(south)
    );
    // The desk's own port says it, and the question the pages ask agrees.
    let refused = network
        .store
        .apply(network.desk, PatronCommand::View(theirs));
    assert_eq!(
        refused.unwrap_err(),
        PatronDeskError::Refused(PatronRefusal::OtherBranch(south))
    );
    let asked = |patron| network.store.out_of_sight(network.desk, patron).unwrap();
    assert_eq!(asked(theirs), Some(south));
    assert_eq!(asked(ours), None);
    assert_eq!(asked(PatronId(999)), None);
}

#[test]
fn merging_by_the_card_of_another_branch_answers_as_a_number_nobody_has() {
    let network = network();
    let merge = |card: &str| {
        let command = PatronCommand::Enrolment(EnrolmentCommand::Merge {
            keeper: network.patrons[0],
            cardnumber: card.to_owned(),
            today: date(2026, 12, 25),
        });
        network.store.apply(network.desk, command).unwrap_err()
    };
    assert_eq!(merge("C2"), merge("nobody"));
    assert_eq!(
        merge("C2"),
        PatronDeskError::Refused(PatronRefusal::NoCardholder)
    );
}

/// Who loses a guarantor in a merge and belongs to a branch the account does not see is
/// counted, never named (patrons.md, item 34).
#[test]
fn a_merge_counts_the_guarantees_of_another_branch_without_their_names() {
    let network = network();
    let [ours, theirs, others] = network.patrons;
    let added = sent(
        &network.store,
        WriteCommand::Patrons(PatronCommand::Add(Box::new(fields(
            "C1B",
            network.branches[0],
            network.category,
        )))),
    );
    let WriteOutput::Patrons(PatronOutput::Added(duplicate)) = added else {
        panic!("expected a patron, got {added:?}")
    };
    // `ours` has a guarantor, so it cannot be one of `theirs`.
    for (guarantee, guarantor) in [(ours, others), (theirs, duplicate)] {
        let guarantors = vec![Guarantor::Patron {
            patron: guarantor,
            relationship: String::new(),
        }];
        let links = PatronCommand::SetGuarantors {
            patron: guarantee,
            guarantors,
            read: None,
        };
        sent(&network.store, WriteCommand::Patrons(links));
    }
    let merge = PatronCommand::Enrolment(EnrolmentCommand::Merge {
        keeper: ours,
        cardnumber: "C1B".to_owned(),
        today: date(2026, 12, 28),
    });
    let done = network.store.apply(network.desk, merge).unwrap();
    let PatronOutput::Enrolment(EnrolmentOutput::Merged(merged)) = done else {
        panic!("expected a merge, got {done:?}")
    };
    let left = LinksLeft {
        names: Vec::new(),
        elsewhere: 1,
    };
    assert_eq!(merged.changed.guarantees_left, left);
}

#[test]
fn a_guarantor_of_another_branch_stays_and_a_new_one_is_refused() {
    let network = network();
    let [ours, theirs, others] = network.patrons;
    let links = |guarantors: &[PatronId]| PatronCommand::SetGuarantors {
        patron: ours,
        guarantors: guarantors
            .iter()
            .map(|patron| Guarantor::Patron {
                patron: *patron,
                relationship: String::new(),
            })
            .collect(),
        read: None,
    };
    sent(&network.store, WriteCommand::Patrons(links(&[theirs])));
    assert_eq!(network.unseen(links(&[theirs])), None);
    assert_eq!(
        network.unseen(links(&[theirs, others])),
        Some(network.branches[2])
    );
}

/// An account of the first branch only that may see the patrons of every branch.
fn seer(network: &Network) -> StaffId {
    let seer = account(
        &network.store,
        "rede",
        &[
            Permission::StaffInterface,
            Permission::OperateDesk,
            Permission::SeePatrons,
            Permission::EditPatrons,
            Permission::SeeOtherBranchPatrons,
        ],
    );
    let reach = Reach::Only([network.branches[0]].into());
    network
        .store
        .change(
            network.manager,
            ProfileCommand::SetReach { staff: seer, reach },
        )
        .unwrap();
    seer
}

#[test]
fn the_permission_shows_every_branch_and_the_reach_alone_does_not() {
    let network = network();
    let seer = seer(&network);
    let query = PatronQuery::parse("modelo").unwrap();
    let found = network.store.search_page(seer, &query, 0).unwrap();
    assert_eq!(found.total, 3);
    let theirs = network.patrons[1];
    assert_eq!(network.store.out_of_sight(seer, theirs).unwrap(), None);
    network
        .store
        .apply(seer, PatronCommand::View(theirs))
        .unwrap();
}

/// What the desk's lists answer about the patrons of the three branches.
fn cards() -> Vec<String> {
    ["C1", "C2", "C3", "C9"].map(str::to_owned).to_vec()
}

#[test]
fn a_batch_takes_only_the_patrons_in_sight_and_is_undone_whole_or_not_at_all() {
    let network = network();
    let [here, there, _] = network.patrons;
    let change = PatronChange::Expires(date(2028, 1, 31));
    let preview = |choice| {
        network
            .store
            .preview(network.desk, &choice, &change, date(2026, 6, 15))
            .unwrap()
            .unwrap()
    };
    let by_card = preview(Choice::Cards(cards()));
    assert_eq!(by_card.changing, [here]);
    assert_eq!(by_card.not_found, ["C2", "C3", "C9"]);
    let by_filter = preview(Choice::Filter(PatronFilter {
        category: Some(network.category),
        ..PatronFilter::default()
    }));
    assert_eq!(by_filter.changing, [here]);
    let ticked = preview(Choice::Patrons(vec![here, there]));
    assert_eq!((ticked.changing, ticked.gone), (vec![here], 1));

    // The manager's batch over two branches; the desk neither adds to it nor undoes it.
    let at = jiff::Timestamp::UNIX_EPOCH;
    let answer = sent(
        &network.store,
        WriteCommand::Patrons(PatronCommand::Batch(PatronBatchCommand::Open {
            asked: 2,
            change: change.clone(),
            at,
        })),
    );
    let WriteOutput::Patrons(PatronOutput::Batch(opened)) = answer else {
        panic!("expected a batch, got {answer:?}")
    };
    let batch = opened.batch;
    let slice = |batch: BatchId, patrons| {
        PatronCommand::Batch(PatronBatchCommand::Change {
            batch,
            patrons,
            last: true,
            at,
        })
    };
    let [_, sul, _] = network.branches;
    assert_eq!(network.unseen(slice(batch, vec![here, there])), Some(sul));
    sent(
        &network.store,
        WriteCommand::Patrons(slice(batch, vec![here, there])),
    );
    let undo = PatronCommand::Batch(PatronBatchCommand::Undo { batch, at });
    assert_eq!(network.unseen(undo), Some(sul));
    // Nor does it send its patrons to a branch it does not see.
    let away = PatronCommand::Batch(PatronBatchCommand::Open {
        asked: 1,
        change: PatronChange::Branch(sul),
        at,
    });
    assert_eq!(network.unseen(away), Some(sul));
}

#[test]
fn a_card_number_of_another_branch_is_nobodys_on_every_list() {
    let network = network();
    let (store, desk) = (&network.store, network.desk);
    let [here, there, _] = network.patrons;
    assert_eq!(
        store.patrons_by_card(desk, &cards()).unwrap(),
        [Some(here), None, None, None]
    );
    assert_eq!(
        store.patrons_by_card(network.manager, &cards()).unwrap()[..3],
        network.patrons.map(Some)
    );
    let printed = store.card_data(desk, &[here, there]).unwrap();
    let shown: Vec<bool> = printed.iter().map(Option::is_some).collect();
    assert_eq!(shown, [true, false]);
    let add = WriteCommand::CardBatches(CardBatchCommand::Create {
        description: None,
        patrons: vec![here, there],
    });
    let refused = store.submit_as(desk.0, add).unwrap().wait();
    assert!(matches!(
        refused,
        Err(CommandFailed::Rejected(WriteRefusal::PatronOutOfSight(_)))
    ));

    assert!(store.card_holder(desk, "C1").unwrap().is_some());
    assert_eq!(store.card_holder(desk, "C2").unwrap(), None);
    let class = store.class_preview(desk, &cards()).unwrap();
    assert_eq!(class.can.len() + class.cannot.len(), 1);
    assert_eq!(class.not_found, ["C2", "C3", "C9"]);
}

#[test]
fn a_donor_who_is_a_patron_is_named_only_in_sight() {
    let network = network();
    let store = &network.store;
    for card in ["C1", "C2"] {
        sent(
            store,
            WriteCommand::Donors(DonorCommand::Add {
                donor: Donor {
                    identity: DonorIdentity::Cardholder(card.to_owned()),
                    notes: String::new(),
                },
                same_name: false,
                today: date(2026, 6, 15),
            }),
        );
    }
    let named = |names_for| {
        let page = store
            .donors(&DonorQuery {
                names_for,
                ..DonorQuery::default()
            })
            .unwrap();
        let known = |line: &elzevir_app::donors::DonorLine| line.name != DonorName::Patron;
        page.lines.iter().filter(|line| known(line)).count()
    };
    assert_eq!(named(Some(network.manager)), 2);
    assert_eq!(named(Some(network.desk)), 1);
    assert_eq!(named(None), 0);
}

#[test]
fn a_sheet_line_of_another_branch_is_refused_and_the_others_go_on() {
    let network = network();
    let sheet = "cardnumber,surname,branchcode,categorycode\n\
                 C1,Modelo,Norte,Estudante\n\
                 C2,Modelo,Norte,Estudante\n\
                 C8,Nova,Sul,Estudante\n\
                 C9,Nova,Norte,Estudante\n";
    let read = read(
        sheet.as_bytes(),
        &std::collections::BTreeMap::new(),
        &NumberDefaults::default(),
    )
    .unwrap();
    let import = SheetImport {
        options: SheetOptions {
            matchpoint: Matchpoint::Cardnumber,
            overwrite: true,
            overwrite_passwords: false,
            preserve: Vec::new(),
            preserve_fields: false,
            expiry: ExpiryUpdate::Kept,
        },
        lines: read.lines,
        refused: read.refused,
        at: date(2026, 6, 15).to_zoned(jiff::tz::TimeZone::UTC).unwrap(),
        confirm: true,
    };
    let done = network
        .store
        .submit_as(
            network.desk.0,
            WriteCommand::Patrons(PatronCommand::ImportSheet(Box::new(import))),
        )
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::Patrons(PatronOutput::SheetImported(SheetReport { lines, .. })) = done else {
        panic!("expected a report, got {done:?}")
    };
    let outcomes: Vec<LineOutcome> = lines.into_iter().map(|(_, outcome)| outcome).collect();
    let elsewhere = LineOutcome::Refused(LineRefusal::OtherBranch);
    assert_eq!(
        outcomes,
        [
            LineOutcome::Overwritten,
            elsewhere.clone(),
            elsewhere,
            LineOutcome::Imported
        ]
    );
}

#[test]
fn a_notice_to_a_patron_of_another_branch_is_neither_listed_nor_marked() {
    let network = network();
    let database = rusqlite::Connection::open(network.dir.path().join("elzevir.db")).unwrap();
    for (patron, branch) in network.patrons.iter().zip(network.branches) {
        database
            .execute(
                "INSERT INTO notices
                     (patron_id, kind, branch_id, transport, day, created_at)
                 VALUES (?1, 'CHECKIN', ?2, 'print', '2026-06-15', '2026-06-15T09:00:00')",
                [patron.0, branch.0],
            )
            .unwrap();
    }
    let queue = |actor| network.store.pending_prints(actor, 10).unwrap().len();
    assert_eq!((queue(network.manager), queue(network.desk)), (3, 1));
    let first: i64 = database
        .query_row("SELECT min(id) FROM notices", [], |row| row.get(0))
        .unwrap();
    let resend = |notice| {
        network
            .store
            .submit_as(
                network.desk.0,
                WriteCommand::Circulation(CirculationCommand::ResendNotice {
                    notice: NoticeId(notice),
                }),
            )
            .unwrap()
            .wait()
    };
    assert!(matches!(
        resend(first + 1),
        Err(CommandFailed::Rejected(WriteRefusal::PatronOutOfSight(_)))
    ));
    assert!(!matches!(
        resend(first),
        Err(CommandFailed::Rejected(WriteRefusal::PatronOutOfSight(_)))
    ));
}

#[test]
fn what_patrons_of_another_branch_asked_for_is_neither_listed_nor_counted() {
    let network = network();
    let database = rusqlite::Connection::open(network.dir.path().join("elzevir.db")).unwrap();
    for patron in network.patrons {
        database
            .execute_batch(&format!(
                "INSERT INTO patron_detail_requests (patron_id, changes, asked_at)
                     VALUES ({id}, '{{\"phone\":\"5555\"}}', 1764590400);
                 INSERT INTO patron_erasure_requests (patron_id, asked_at)
                     VALUES ({id}, 1764590400);
                 INSERT INTO patron_discharges (patron_id, kind, requested_at)
                     VALUES ({id}, 'on_date', '2026-06-01T10:00:00-03:00[America/Sao_Paulo]');",
                id = patron.0,
            ))
            .unwrap();
    }
    let store = &network.store;
    for (actor, seen) in [(network.manager, 3), (network.desk, 1)] {
        let listed = [
            DetailRequests::waiting(store, actor).unwrap().len(),
            ErasureRequests::waiting(store, actor).unwrap().len(),
            Discharges::waiting(store, actor, 1).unwrap().rows.len(),
        ];
        assert_eq!(listed, [seen; 3]);
        let counted = store.patrons_work(actor).unwrap();
        assert_eq!(
            (
                counted.detail_requests,
                counted.erasure_requests,
                counted.discharge_requests
            ),
            (seen as u64, seen as u64, seen as u64)
        );
        // Those who registered themselves wait in a category of their own.
        let waiting = store.waiting_patrons(actor, network.category, 0).unwrap();
        assert_eq!((waiting.rows.len(), waiting.total), (seen, seen as u64));
        assert_eq!(
            store.waiting_count(actor, network.category).unwrap(),
            seen as u64
        );
    }
}

/// Item 42d: with the library's choice, seeing a patron of another branch is not deciding
/// what they asked for (Koha: `IndependentBranchesPatronModifications`).
#[test]
fn the_changes_asked_for_at_another_branch_wait_for_an_account_of_that_branch() {
    let mut network = network();
    network.desk = seer(&network);
    let database = rusqlite::Connection::open(network.dir.path().join("elzevir.db")).unwrap();
    for patron in network.patrons {
        database
            .execute(
                "INSERT INTO patron_detail_requests (patron_id, changes, asked_at)
                 VALUES (?1, '{\"phone\":\"5555\"}', 1764590400)",
                [patron.0],
            )
            .unwrap();
    }
    let seen = |actor| {
        let listed = DetailRequests::waiting(&network.store, actor).unwrap();
        let counted = network.store.patrons_work(actor).unwrap().detail_requests;
        assert_eq!(listed.len() as u64, counted);
        counted
    };
    assert_eq!((seen(network.manager), seen(network.desk)), (3, 3));

    database
        .execute("UPDATE staff_settings SET requests_of_own_branches = 1", [])
        .unwrap();
    // An account of every branch loses nothing; the record of the other patron still opens.
    assert_eq!((seen(network.manager), seen(network.desk)), (3, 1));
    let [own, south, east] = network.patrons;
    let sul = network.branches.get(1).copied();
    let deny = |patron| PatronCommand::Details(DetailsCommand::Deny(patron));
    let approve = PatronCommand::Details(DetailsCommand::Approve(south));
    assert_eq!(network.unseen(approve), sul);
    assert_eq!(network.unseen(deny(south)), sul);
    assert_eq!(network.unseen(network.update(1, 1)), None);
    assert_eq!(network.unseen(deny(own)), None);
    assert_eq!((seen(network.manager), seen(network.desk)), (2, 0));
    let everywhere = account(
        &network.store,
        "cadastro",
        &[Permission::StaffInterface, Permission::EditPatrons],
    );
    network
        .store
        .submit_as(everywhere.0, WriteCommand::Patrons(deny(east)))
        .unwrap()
        .wait()
        .unwrap();
}

/// Item 42d (Koha: `IndependentBranchesTransfers`): the refusal comes before anything is
/// looked up, so an unknown barcode tells the two apart.
#[test]
fn only_an_account_of_every_branch_sends_items_when_the_library_chooses() {
    let network = network();
    let [from, to, _] = network.branches;
    let send = |actor: StaffId| {
        let request = TransferRequest {
            barcode: "no such item".to_owned(),
            from,
            to,
            ignore_hold: false,
            at: "2026-11-20T15:00:00-03:00[America/Sao_Paulo]"
                .parse()
                .unwrap(),
        };
        let done = network
            .store
            .submit_as(
                actor.0,
                WriteCommand::Circulation(CirculationCommand::Transfer(request)),
            )
            .unwrap()
            .wait();
        match done {
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(
                CirculationRefusal::Transfer(refusal),
            ))) => refusal,
            other => panic!("expected a refused transfer, got {other:?}"),
        }
    };
    let logistics = [
        Permission::StaffInterface,
        Permission::OperateDesk,
        Permission::CirculationBackOffice,
    ];
    let everywhere = account(&network.store, "logistica", &logistics);
    let limited = account(&network.store, "malote", &logistics);
    network
        .store
        .change(
            network.manager,
            ProfileCommand::SetReach {
                staff: limited,
                reach: Reach::Only([from].into()),
            },
        )
        .unwrap();
    assert_eq!(send(limited), TransferRefusal::UnknownBarcode);
    rusqlite::Connection::open(network.dir.path().join("elzevir.db"))
        .unwrap()
        .execute(
            "UPDATE staff_settings SET transfers_need_every_branch = 1",
            [],
        )
        .unwrap();
    assert_eq!(send(limited), TransferRefusal::OnlyEveryBranch);
    assert_eq!(send(everywhere), TransferRefusal::UnknownBarcode);
}
