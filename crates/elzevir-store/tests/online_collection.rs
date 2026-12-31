// SPDX-License-Identifier: GPL-3.0-or-later
//! Agreements, platforms, and packages of electronic resources through the writer
//! (docs/specs/acquisitions/electronic-resources.md, sections 2 to 5), with invented names.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::modules::{Module, ModuleCommand, ModuleSettings as _};
use elzevir_app::online_collection::agreements::{
    AgreementCommand, AgreementDetails, AgreementId, AgreementQuery, AgreementRefusal, Period,
    PersonRole, RelationKind, Terms, TermsRole,
};
use elzevir_app::online_collection::packages::{
    PackageCommand, PackageDetails, PackageQuery, PackageRefusal,
};
use elzevir_app::online_collection::platforms::{
    PlatformCommand, PlatformDetails, PlatformId, PlatformRefusal,
};
use elzevir_app::online_collection::{
    OnlineCollection, OnlineCommand, OnlineError, OnlineOutput, OnlineRefusal,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::vendors::{
    ContractId, VendorChangeRefusal, VendorCommand, VendorId, VendorOutput, Vendors, VendorsError,
};
use elzevir_domain::acquisitions::agreement::{
    AgreementState, AgreementWarning, PeriodDays, RenewalIntent,
};
use elzevir_domain::acquisitions::contract::ContractDraft;
use elzevir_domain::acquisitions::purchasing::Purchasing;
use elzevir_domain::acquisitions::vendor::Vendor;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;

struct Library {
    _dir: tempfile::TempDir,
    store: ElzevirStore,
    /// May do everything here and keep the vendors.
    keeper: StaffId,
    /// Changes platforms and packages, and does not see agreements.
    packer: StaffId,
}

fn account(store: &ElzevirStore, login: &str, permissions: &[Permission]) -> StaffId {
    let created = store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: login.to_owned(),
            password_hash: String::new(),
            permissions: permissions.iter().copied().collect(),
        }))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::StaffCreated(staff) = created else {
        panic!("expected an account, got {created:?}")
    };
    staff
}

impl Library {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = ElzevirStore::open(
            &dir.path().join("elzevir.db"),
            &StoreConfig::default(),
            ElzevirHandler,
        )
        .unwrap();
        let keeper = account(&store, "recursos", &Permission::ALL);
        let packer = account(
            &store,
            "pacotes",
            &[Permission::StaffInterface, Permission::OnlinePackages],
        );
        let library = Self {
            _dir: dir,
            store,
            keeper,
            packer,
        };
        library.switch(true);
        library
    }

    fn switch(&self, on: bool) {
        let kept = self.store.modules().unwrap();
        let module = Module::ElectronicResources;
        let state = kept.iter().find(|state| state.module == module).unwrap();
        let command = ModuleCommand::Switch {
            module,
            on,
            row_version: state.row_version,
        };
        self.store.change_module(self.keeper, command).unwrap();
    }

    fn vendor(&self, name: &str) -> VendorId {
        let vendor = Vendor {
            name: name.to_owned(),
            active: true,
            notes: String::new(),
            contacts: Vec::new(),
            purchasing: Purchasing::new_vendor(),
        };
        match self.store.change(self.keeper, VendorCommand::Add(vendor)) {
            Ok(VendorOutput::Saved { id, .. }) => id,
            other => panic!("expected a vendor, got {other:?}"),
        }
    }

    fn contract(&self, vendor: VendorId) -> ContractId {
        let contract = ContractDraft {
            name: "Anual".to_owned(),
            description: String::new(),
            start: Some(date(2027, 1, 1)),
            end: Some(date(2027, 12, 31)),
        };
        match self
            .store
            .change(self.keeper, VendorCommand::AddContract { vendor, contract })
        {
            Ok(VendorOutput::ContractSaved(id)) => id,
            other => panic!("expected a contract, got {other:?}"),
        }
    }

    fn change(&self, actor: StaffId, command: OnlineCommand) -> Result<OnlineOutput, OnlineError> {
        self.store.change_online(actor, command)
    }

    fn agreement(&self, details: AgreementDetails) -> Result<AgreementId, OnlineError> {
        let command = OnlineCommand::Agreement(AgreementCommand::Add(Box::new(details)));
        self.change(self.keeper, command).map(|done| match done {
            OnlineOutput::Agreement(id) => id,
            other => panic!("expected an agreement, got {other:?}"),
        })
    }

    fn platform(&self, name: &str, in_use: bool) -> Result<PlatformId, OnlineError> {
        let details = PlatformDetails {
            name: name.to_owned(),
            address: "https://plataforma.example".to_owned(),
            in_use,
            ..PlatformDetails::default()
        };
        let command = OnlineCommand::Platform(PlatformCommand::Add(details));
        self.change(self.packer, command).map(|done| match done {
            OnlineOutput::Platform(id) => id,
            other => panic!("expected a platform, got {other:?}"),
        })
    }

    fn package(
        &self,
        actor: StaffId,
        details: PackageDetails,
    ) -> Result<OnlineOutput, OnlineError> {
        self.change(actor, OnlineCommand::Package(PackageCommand::Add(details)))
    }
}

fn named(name: &str) -> AgreementDetails {
    AgreementDetails {
        name: name.to_owned(),
        ..AgreementDetails::default()
    }
}

fn year(contract: Option<ContractId>) -> Period {
    Period {
        days: PeriodDays {
            start: date(2027, 1, 1),
            end: Some(date(2027, 12, 31)),
            notice_by: Some(date(2027, 10, 1)),
        },
        contract,
        note: "primeiro ano".to_owned(),
    }
}

fn agreement_refusal<T: std::fmt::Debug>(result: Result<T, OnlineError>) -> AgreementRefusal {
    match result.unwrap_err() {
        OnlineError::Refused(OnlineRefusal::Agreement(refusal)) => refusal,
        other => panic!("expected a refusal of the agreement, got {other:?}"),
    }
}

#[test]
fn an_agreement_is_kept_whole_and_the_last_change_wins_only_once() {
    let library = Library::new();
    let vendor = library.vendor("Editora Fictícia");
    let contract = library.contract(vendor);
    let old = library.agreement(named("Base antiga")).unwrap();
    let details = AgreementDetails {
        vendor: Some(vendor),
        description: "Periódicos".to_owned(),
        state: AgreementState::Active,
        intent: RenewalIntent::Review,
        is_perpetual: true,
        periods: vec![year(Some(contract))],
        terms: vec![Terms {
            name: "Licença".to_owned(),
            role: TermsRole::Controlling,
            at_once: Some(3),
            address: "https://editora.example/licenca".to_owned(),
            ..Terms::default()
        }],
        people: vec![(library.packer, PersonRole::TakesPart)],
        related: vec![(old, RelationKind::Replaces)],
        ..named("Base nova")
    };
    let id = library.agreement(details.clone()).unwrap();
    let read = library.store.agreement(id).unwrap().unwrap();
    assert_eq!(read.details, details);
    assert_eq!(read.vendor_name.as_deref(), Some("Editora Fictícia"));
    // The older one says who replaced it.
    let named_by = library.store.related_to(old).unwrap();
    assert_eq!(named_by.len(), 1);
    assert_eq!(
        (named_by[0].id, named_by[0].kind),
        (id, RelationKind::Replaces)
    );

    let change = |row_version| {
        library.change(
            library.keeper,
            OnlineCommand::Agreement(AgreementCommand::Change {
                id,
                row_version,
                details: Box::new(AgreementDetails {
                    periods: Vec::new(),
                    ..details.clone()
                }),
            }),
        )
    };
    assert!(change(read.row_version).is_ok());
    assert_eq!(
        agreement_refusal(change(read.row_version)),
        AgreementRefusal::Stale
    );
    let after = library.store.agreement(id).unwrap().unwrap();
    assert!(after.details.periods.is_empty());
    assert_eq!(after.details.terms, details.terms);

    let found = library
        .store
        .agreements(&AgreementQuery {
            words: "FICTICIA periodicos".to_owned(),
            state: Some(AgreementState::Active),
            offset: 0,
        })
        .unwrap();
    assert_eq!((found.total, found.lines[0].id), (1, id));
}

#[test]
fn what_an_agreement_names_has_to_be_there_and_is_not_deleted_under_it() {
    let library = Library::new();
    let vendor = library.vendor("Editora Fictícia");
    let contract = library.contract(vendor);
    let other = library.vendor("Outra");
    let with = |vendor| AgreementDetails {
        vendor,
        periods: vec![year(Some(contract))],
        ..named("Base")
    };
    for (details, expected) in [
        (with(Some(other)), AgreementRefusal::ContractOfAnother),
        (with(None), AgreementRefusal::ContractOfAnother),
        (
            AgreementDetails {
                vendor: Some(VendorId(999)),
                ..named("Base")
            },
            AgreementRefusal::UnknownVendor,
        ),
        (
            AgreementDetails {
                people: vec![(StaffId(999), PersonRole::Responsible)],
                ..named("Base")
            },
            AgreementRefusal::UnknownPerson,
        ),
        (
            AgreementDetails {
                related: vec![(AgreementId(999), RelationKind::Related)],
                ..named("Base")
            },
            AgreementRefusal::UnknownRelated,
        ),
    ] {
        assert_eq!(agreement_refusal(library.agreement(details)), expected);
    }
    assert_eq!(library.store.counts().unwrap().agreements, 0);

    let id = library.agreement(with(Some(vendor))).unwrap();
    assert_eq!(
        library
            .store
            .change(library.keeper, VendorCommand::DeleteContract(contract)),
        Err(VendorsError::Refused(
            VendorChangeRefusal::ContractOfAgreement { periods: 1 }
        ))
    );
    assert_eq!(
        library.store.change(
            library.keeper,
            VendorCommand::Delete {
                id: vendor,
                row_version: 1
            }
        ),
        Err(VendorsError::Refused(VendorChangeRefusal::HasOnline {
            count: 1
        }))
    );
    let package = PackageDetails {
        name: "Pacote".to_owned(),
        agreements: Some(vec![id]),
        in_use: true,
        ..PackageDetails::default()
    };
    library.package(library.keeper, package).unwrap();
    let delete = OnlineCommand::Agreement(AgreementCommand::Delete { id, row_version: 1 });
    assert_eq!(
        agreement_refusal(library.change(library.keeper, delete)),
        AgreementRefusal::HasPackages(1)
    );
}

#[test]
fn a_date_close_by_warns_and_a_distant_one_does_not() {
    let library = Library::new();
    let active = |name: &str| AgreementDetails {
        state: AgreementState::Active,
        periods: vec![year(None)],
        ..named(name)
    };
    let id = library.agreement(active("Base")).unwrap();
    library
        .agreement(AgreementDetails {
            state: AgreementState::Negotiating,
            ..active("Em conversa")
        })
        .unwrap();
    let on = |day, days| library.store.warned(day, days).unwrap();
    assert!(on(date(2027, 6, 1), 60).is_empty());
    let warned = on(date(2027, 9, 1), 60);
    assert_eq!(warned.len(), 1);
    assert_eq!(warned[0].id, id);
    assert!(matches!(warned[0].warning, AgreementWarning::Notice { .. }));
    assert!(on(date(2027, 9, 1), 10).is_empty());
    assert!(matches!(
        on(date(2028, 1, 5), 60)[0].warning,
        AgreementWarning::Ended { .. }
    ));
}

#[test]
fn a_package_stands_on_a_platform_in_use_and_names_do_not_repeat() {
    let library = Library::new();
    let platform = library.platform("Plataforma Fictícia", true).unwrap();
    let closed = library.platform("Fechada", false).unwrap();
    assert!(matches!(
        library.platform("plataforma ficticia", true),
        Err(OnlineError::Refused(OnlineRefusal::Platform(
            PlatformRefusal::Repeated(_)
        )))
    ));
    let on = |platform| PackageDetails {
        name: "Periódicos".to_owned(),
        platform: Some(platform),
        in_use: true,
        ..PackageDetails::default()
    };
    assert!(library.package(library.packer, on(platform)).is_ok());
    assert!(matches!(
        library.package(library.packer, on(platform)),
        Err(OnlineError::Refused(OnlineRefusal::Package(
            PackageRefusal::Repeated(_)
        )))
    ));
    assert!(matches!(
        library.package(library.packer, on(closed)),
        Err(OnlineError::Refused(OnlineRefusal::Package(
            PackageRefusal::PlatformOutOfUse(_)
        )))
    ));
    let delete = OnlineCommand::Platform(PlatformCommand::Delete {
        id: platform,
        row_version: 1,
    });
    assert!(matches!(
        library.change(library.packer, delete),
        Err(OnlineError::Refused(OnlineRefusal::Platform(
            PlatformRefusal::HasPackages(1)
        )))
    ));
}

#[test]
fn who_does_not_see_agreements_neither_changes_them_nor_ties_a_package_to_one() {
    let library = Library::new();
    let agreement = library.agreement(named("Reservado")).unwrap();
    let add = OnlineCommand::Agreement(AgreementCommand::Add(Box::new(named("Outro"))));
    assert_eq!(
        library.change(library.packer, add),
        Err(OnlineError::Denied)
    );
    let tied = |agreements| PackageDetails {
        name: "Pacote".to_owned(),
        agreements,
        in_use: true,
        ..PackageDetails::default()
    };
    assert!(matches!(
        library.package(library.packer, tied(Some(vec![agreement]))),
        Err(OnlineError::Refused(OnlineRefusal::Package(
            PackageRefusal::AgreementsDenied
        )))
    ));
    let Ok(OnlineOutput::Package(id)) =
        library.package(library.keeper, tied(Some(vec![agreement])))
    else {
        panic!("expected a package")
    };
    // A change by who does not see them keeps the ties.
    let change = OnlineCommand::Package(PackageCommand::Change {
        id,
        row_version: 1,
        details: PackageDetails {
            note: "visto".to_owned(),
            ..tied(None)
        },
    });
    library.change(library.packer, change).unwrap();
    let kept = library
        .store
        .packages(&PackageQuery {
            agreement: Some(agreement),
            ..PackageQuery::default()
        })
        .unwrap();
    assert_eq!(kept.total, 1);
    assert_eq!(kept.packages[0].details.note, "visto");
}

#[test]
fn a_module_put_off_refuses_every_change_and_deletes_nothing() {
    let library = Library::new();
    library.agreement(named("Base")).unwrap();
    library.switch(false);
    assert!(matches!(
        library.agreement(named("Outra")),
        Err(OnlineError::Unavailable(_))
    ));
    library.switch(true);
    assert_eq!(library.store.counts().unwrap().agreements, 1);
}
