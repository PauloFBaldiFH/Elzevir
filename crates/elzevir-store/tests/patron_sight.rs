// SPDX-License-Identifier: GPL-3.0-or-later
//! Whom a staff account limited to some branches sees, through the real command handler
//! (docs/specs/operations/staff-profiles.md, item 42b; evolution roadmap item R-02), with
//! three fictitious branches and one patron of each.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::patron_enrolment::EnrolmentCommand;
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronDesk, PatronDeskError, PatronFields, PatronOutput,
    PatronQuery, PatronRefusal, PatronUpdate, ReadingHistory, TypedPerson,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::staff_profiles::{ProfileCommand, Reach, StaffProfiles};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::guarantor::{GuaranteeRule, Guarantor};
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronId};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;

struct Network {
    _dir: tempfile::TempDir,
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
        _dir: dir,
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
            patron,
            row_version: stored.row_version,
            category_notices: false,
            checked_on: None,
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
    };
    sent(&network.store, WriteCommand::Patrons(links(&[theirs])));
    assert_eq!(network.unseen(links(&[theirs])), None);
    assert_eq!(
        network.unseen(links(&[theirs, others])),
        Some(network.branches[2])
    );
}

#[test]
fn the_permission_shows_every_branch_and_the_reach_alone_does_not() {
    let network = network();
    let seer = account(
        &network.store,
        "rede",
        &[
            Permission::StaffInterface,
            Permission::OperateDesk,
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
