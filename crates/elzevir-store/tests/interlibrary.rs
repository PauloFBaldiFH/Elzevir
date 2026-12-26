// SPDX-License-Identifier: GPL-3.0-or-later
//! The partner libraries through the real store
//! (docs/specs/circulation/interlibrary-loan.md, section 2). Every library is fictional.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::interlibrary::partners::{
    PARTNERS_PAGE_SIZE, PartnerCommand, PartnerDetails, PartnerError, PartnerId, PartnerRefusal,
    Partners as _,
};
use elzevir_app::modules::{ModuleCommand, ModuleSettings as _, ModuleUse};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::trail::TrailReader as _;
use elzevir_data::module::Module;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

struct Library {
    _dir: tempfile::TempDir,
    store: ElzevirStore,
    keeper: StaffId,
}

fn account(store: &ElzevirStore, login: &str, permission: Permission) -> StaffId {
    let command = WriteCommand::Staff(StaffCommand::Create {
        login: login.to_owned(),
        password_hash: String::new(),
        permissions: [Permission::StaffInterface, permission].into(),
    });
    match store.submit(command).unwrap().wait() {
        Ok(WriteOutput::StaffCreated(id)) => id,
        other => panic!("expected an account, got {other:?}"),
    }
}

fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let keeper = account(&store, "parceiras", Permission::InterlibraryPartners);
    let library = Library {
        _dir: dir,
        store,
        keeper,
    };
    library.switch(true);
    library
}

fn named(name: &str) -> PartnerDetails {
    PartnerDetails {
        name: name.to_owned(),
        lends_books: true,
        in_use: true,
        ..PartnerDetails::default()
    }
}

impl Library {
    fn switch(&self, on: bool) {
        let kept = self.store.modules().unwrap().into_iter();
        let row_version = kept
            .into_iter()
            .find(|state| state.module == Module::InterlibraryLoan)
            .unwrap()
            .row_version;
        let command = ModuleCommand::Switch {
            module: Module::InterlibraryLoan,
            on,
            row_version,
        };
        self.store.change_module(StaffId(0), command).unwrap();
    }

    fn send(&self, command: PartnerCommand) -> Result<PartnerId, PartnerRefusal> {
        match self.store.change_partner(self.keeper, command) {
            Ok(done) => Ok(done),
            Err(PartnerError::Refused(refusal)) => Err(refusal),
            Err(failed) => panic!("the store failed: {failed:?}"),
        }
    }

    fn add(&self, details: PartnerDetails) -> PartnerId {
        self.send(PartnerCommand::Add(details)).unwrap()
    }
}

#[test]
fn a_partner_is_kept_as_it_was_said() {
    let library = library();
    let details = PartnerDetails {
        code: "BR-Fic".to_owned(),
        contact: "Ana Fictícia".to_owned(),
        email: "ill@example.org".to_owned(),
        phone: "11 5555-0100".to_owned(),
        address: "Rua Fictícia, 1\nCidade".to_owned(),
        sends_copies: true,
        loan_days: Some(30),
        note: "Manda pelo correio".to_owned(),
        ..named("Biblioteca Fictícia")
    };
    let partner = library.add(details.clone());
    let kept = library.store.partner(partner).unwrap().unwrap();
    assert_eq!((kept.details, kept.row_version), (details, 1));
    assert_eq!(library.store.partner(PartnerId(99)), Ok(None));
}

#[test]
fn a_repeated_name_or_an_older_version_is_refused_and_writes_nothing() {
    let library = library();
    let first = library.add(PartnerDetails {
        code: "BR-Fic".to_owned(),
        ..named("Biblioteca Fictícia")
    });
    let second = library.add(named("Outra"));
    let change = |row_version, details| {
        library.send(PartnerCommand::Change {
            partner: second,
            row_version,
            details,
        })
    };
    let first_has_it = || PartnerRefusal::Repeated("Biblioteca Fictícia".to_owned());
    let add = PartnerCommand::Add(named("biblioteca ficticia"));
    assert_eq!(library.send(add), Err(first_has_it()));
    let same_code = PartnerDetails {
        code: "br-fic".to_owned(),
        ..named("Outra")
    };
    assert_eq!(change(1, same_code), Err(first_has_it()));
    // Its own name is no repetition.
    assert_eq!(change(1, named("OUTRA")), Ok(second));
    assert_eq!(change(1, named("Terceira")), Err(PartnerRefusal::Stale));
    let kept = library.store.partner(second).unwrap().unwrap();
    assert_eq!((kept.details, kept.row_version), (named("OUTRA"), 2));
    // Out of use, a partner still has its name.
    let out = PartnerCommand::Change {
        partner: first,
        row_version: 1,
        details: PartnerDetails {
            in_use: false,
            ..named("Biblioteca Fictícia")
        },
    };
    library.send(out).unwrap();
    let add = PartnerCommand::Add(named("Biblioteca Fictícia"));
    assert_eq!(library.send(add), Err(first_has_it()));
}

#[test]
fn a_deleted_partner_leaves_its_history_and_its_number_to_nobody() {
    let library = library();
    let partner = library.add(named("Por engano"));
    let delete = |row_version| {
        library.send(PartnerCommand::Delete {
            partner,
            row_version,
        })
    };
    assert_eq!(delete(2), Err(PartnerRefusal::Stale));
    assert_eq!(delete(1), Ok(partner));
    assert_eq!(delete(1), Err(PartnerRefusal::Unknown));
    assert_ne!(library.add(named("Outra")), partner);
    let trail = library
        .store
        .trail(AuditEntity::PartnerLibrary, partner.0, 0, 10)
        .unwrap();
    assert_eq!(trail.total, 2);
}

#[test]
fn the_list_has_fifty_to_a_page_and_says_how_many_there_are() {
    let library = library();
    for number in 0..=PARTNERS_PAGE_SIZE {
        library.add(named(&format!("Biblioteca {number:03}")));
    }
    let page = library.store.partners("biblioteca", 0).unwrap();
    assert_eq!((page.total, page.partners.len()), (51, 50));
    let page = library.store.partners("", PARTNERS_PAGE_SIZE).unwrap();
    let names = page.partners.iter().map(|one| one.details.name.as_str());
    assert_eq!(names.collect::<Vec<_>>(), ["Biblioteca 050"]);
}

#[test]
fn only_who_may_keeps_them_and_only_while_the_module_is_on() {
    let library = library();
    let other = account(&library.store, "balcao", Permission::OperateDesk);
    let add = |who, name: &str| {
        let command = PartnerCommand::Add(named(name));
        library.store.change_partner(who, command)
    };
    assert_eq!(add(other, "Outra"), Err(PartnerError::Denied));
    assert!(add(library.keeper, "Uma").is_ok());
    let kept = library
        .store
        .use_of(Module::InterlibraryLoan, jiff::civil::date(2026, 12, 26));
    let Ok(ModuleUse::Interlibrary(kept)) = kept else {
        panic!("{kept:?}")
    };
    assert_eq!(kept.partners, 1);
    library.switch(false);
    assert!(add(library.keeper, "Outra").is_err());
    library.switch(true);
    assert_eq!(library.store.partners("", 0).unwrap().total, 1);
}
