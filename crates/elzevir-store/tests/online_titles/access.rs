// SPDX-License-Identifier: GPL-3.0-or-later
//! Who reads a subscribed title, and what the search hears of it (section 8).

use elzevir_app::catalog::{CatalogCommand, CatalogReader as _};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::online_collection::access::{
    Audience, AudienceList, NoAccess, Reader, Way, lines,
};
use elzevir_app::online_collection::agreements::{
    AgreementCommand, AgreementDetails, AgreementId, Period,
};
use elzevir_app::repository::DiscoveryReader as _;
use elzevir_app::search::{Effect, EffectLog as _};
use elzevir_domain::acquisitions::agreement::{AgreementState, PeriodDays};
use elzevir_domain::catalog::BranchId;

use super::*;

const END: Date = date(2027, 12, 31);
const AFTER: Date = date(2028, 1, 1);

impl Library {
    fn agreement(&self) -> AgreementId {
        let details = AgreementDetails {
            name: "Acordo fictício".to_owned(),
            state: AgreementState::Active,
            periods: vec![Period {
                days: PeriodDays {
                    start: date(2027, 1, 1),
                    end: Some(END),
                    notice_by: None,
                },
                contract: None,
                note: String::new(),
            }],
            ..AgreementDetails::default()
        };
        let add = OnlineCommand::Agreement(AgreementCommand::Add(Box::new(details)));
        match self.store.change_online(self.staff, add) {
            Ok(OnlineOutput::Agreement(id)) => id,
            other => panic!("expected an agreement, got {other:?}"),
        }
    }

    pub(super) fn change_package(
        &self,
        change: impl FnOnce(&mut PackageDetails),
    ) -> Result<OnlineOutput, OnlineError> {
        let mut kept = self.store.package(self.package).unwrap().unwrap();
        change(&mut kept.details);
        let command = PackageCommand::Change {
            id: self.package,
            row_version: kept.row_version,
            details: kept.details,
        };
        self.store
            .change_online(self.staff, OnlineCommand::Package(command))
    }

    /// The records the search hears of while `what` is done.
    fn heard(&self, what: impl FnOnce()) -> Vec<InstanceId> {
        let all = |after| self.store.after(after, 10_000).unwrap();
        let before = all(0).last().map_or(0, |logged| logged.id);
        what();
        let heard = all(before).into_iter();
        heard
            .filter_map(|logged| match logged.effect {
                Effect::ReindexInstance(instance) => Some(instance),
                _ => None,
            })
            .collect()
    }

    fn is_told(&self, instance: InstanceId) -> bool {
        let told = self.store.read_online(&[instance]).unwrap();
        told.contains(&instance)
    }

    fn switch(&self, on: bool) {
        let module = Module::ElectronicResources;
        let kept = self.store.modules().unwrap();
        let row_version = (kept.iter())
            .find(|state| state.module == module)
            .unwrap()
            .row_version;
        let command = ModuleCommand::Switch {
            module,
            on,
            row_version,
        };
        self.store.change_module(self.staff, command).unwrap();
    }
}

/// A library with one title tied to a record, under an agreement of 2027.
fn tied() -> (Library, InstanceId) {
    let library = Library::new();
    library.record("1", "Revista Alfa", "2345-6789");
    let list = library.read(
        "lista.txt",
        "Revista Alfa\t\t2345-6789\t1998\t\thttps://a.example/alfa\tA\n",
    );
    library.apply(list, TODAY, false).unwrap();
    library.look();
    let agreement = library.agreement();
    library
        .change_package(|details| details.agreements = Some(vec![agreement]))
        .unwrap();
    let instance = library.titles(TitleFilter::Tied, "").remove(0).instance;
    (library, instance.unwrap().0)
}

#[test]
fn the_search_hears_once_of_what_opens_and_the_day_after_the_end_it_is_gone() {
    let (library, instance) = tied();
    let follow = |day| library.store.follow_access(day).unwrap();
    assert!(!library.is_told(instance));
    assert_eq!(library.heard(|| assert_eq!(follow(TODAY), 1)), [instance]);
    assert!(library.is_told(instance));
    // Nothing turned, so nothing is written.
    assert!(library.heard(|| assert_eq!(follow(END), 0)).is_empty());

    let held = library.store.held_titles(instance).unwrap();
    assert_eq!(lines(&held, Reader::default(), END).len(), 1);
    assert!(lines(&held, Reader::default(), AFTER).is_empty());
    assert_eq!(held[0].read_on(AFTER), Err(NoAccess::NoAgreement));
    assert_eq!(library.heard(|| assert_eq!(follow(AFTER), 1)), [instance]);
    assert!(!library.is_told(instance));
}

#[test]
fn the_module_off_leaves_nothing_available_and_on_again_brings_it_back() {
    let (library, instance) = tied();
    library.store.follow_access(TODAY).unwrap();
    assert_eq!(library.heard(|| library.switch(false)), [instance]);
    assert!(!library.is_told(instance));
    assert_eq!(library.heard(|| library.switch(true)), [instance]);
    assert!(library.is_told(instance));
}

#[test]
fn a_package_for_some_says_for_whom_and_never_opens_by_itself() {
    let (library, instance) = tied();
    let branch = NamedCode {
        table: CodeTable::Branch,
        code: "B1".to_owned(),
        name: "Central".to_owned(),
    };
    let named = WriteCommand::Catalog(CatalogCommand::NameCodes(vec![branch]));
    library.store.submit(named).unwrap().wait().unwrap();
    let branch = library.store.codes().unwrap().branches[0].id;
    let only = |list: AudienceList| {
        move |details: &mut PackageDetails| {
            details.audience = Audience::Some(list);
        }
    };
    assert_eq!(
        library.change_package(only(AudienceList::default())),
        Err(OnlineRefusal::from(PackageRefusal::ForNobody).into())
    );
    let unknown = AudienceList {
        branches: vec![BranchId(999)],
        ..AudienceList::default()
    };
    assert_eq!(
        library.change_package(only(unknown)),
        Err(OnlineRefusal::from(PackageRefusal::UnknownAudience).into())
    );
    let list = AudienceList {
        branches: vec![branch],
        in_library: true,
        ..AudienceList::default()
    };
    library.change_package(only(list.clone())).unwrap();
    let kept = library.store.package(library.package).unwrap().unwrap();
    assert_eq!(kept.details.audience, Audience::Some(list.clone()));

    let held = library.store.held_titles(instance).unwrap();
    let seen = lines(&held, Reader::default(), TODAY);
    assert_eq!(seen[0].way, Way::For(list));
    assert!(!format!("{seen:?}").contains("a.example"));
    let inside = Reader {
        in_library: true,
        ..Reader::default()
    };
    assert!(matches!(
        lines(&held, inside, TODAY)[0].way,
        Way::Open { .. }
    ));
}
