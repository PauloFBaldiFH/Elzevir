// SPDX-License-Identifier: GPL-3.0-or-later
//! The systems of the partners as the store keeps them, and the requests asked by them
//! (docs/specs/circulation/interlibrary-loan.md, section 15).

use std::sync::Mutex;

use elzevir_app::interlibrary::partner_system::{
    AskedOne, CodeState, PartnerSystem, PartnerSystems, SecurityCode, Symbol, SymbolList,
    SystemAnswer, SystemAsk, SystemField, SystemProblem, ask_by_system,
};
use elzevir_app::interlibrary::partner_told::ToTell;
use elzevir_app::interlibrary::partners::{PartnerError, PartnerRefusal};

use super::*;

fn system(file: &str) -> PartnerSystem {
    let symbol = |list, value: &str| Symbol {
        list,
        value: value.to_owned(),
    };
    PartnerSystem {
        address: "https://ill.example.org/iso18626".to_owned(),
        ours: symbol(SymbolList::Isil, "XX-REQ"),
        theirs: symbol(SymbolList::Dnucni, "SUP"),
        account: "conta".to_owned(),
        own_network: true,
        code: CodeState::Kept(file.to_owned()),
    }
}

impl Library {
    fn version(&self, partner: PartnerId) -> i64 {
        self.store.partner(partner).unwrap().unwrap().row_version
    }

    fn change(&self, command: PartnerCommand) -> Result<PartnerId, PartnerRefusal> {
        match self.store.change_partner(self.desk, command) {
            Ok(partner) => Ok(partner),
            Err(PartnerError::Refused(refusal)) => Err(refusal),
            Err(failed) => panic!("the store failed: {failed:?}"),
        }
    }

    fn set(&self, partner: PartnerId, system: PartnerSystem) -> Result<PartnerId, PartnerRefusal> {
        self.change(PartnerCommand::SetSystem {
            partner,
            row_version: self.version(partner),
            system: Box::new(system),
            new_code: true,
        })
    }
}

#[test]
fn a_system_is_kept_changed_and_taken_off() {
    let library = library();
    let partner = library.first;
    let before = library.version(partner);
    library.set(partner, system("one")).unwrap();
    assert_eq!(library.store.systems().unwrap(), [(partner, system("one"))]);
    assert_eq!(library.version(partner), before + 1);
    library.set(partner, system("two")).unwrap();
    assert_eq!(library.store.systems().unwrap(), [(partner, system("two"))]);

    // Read before it changed, a page changes nothing.
    let old = PartnerCommand::RemoveSystem {
        partner,
        row_version: before,
    };
    assert_eq!(library.change(old), Err(PartnerRefusal::Stale));
    let no_file = PartnerSystem {
        code: CodeState::Needed,
        ..system("")
    };
    let missing = SystemProblem::Missing(SystemField::Code);
    assert_eq!(library.set(partner, no_file), Err(missing.into()));

    let remove = || PartnerCommand::RemoveSystem {
        partner,
        row_version: library.version(partner),
    };
    library.change(remove()).unwrap();
    assert!(library.store.systems().unwrap().is_empty());
    assert_eq!(library.change(remove()), Err(PartnerRefusal::NoSystem));

    // It goes with its partner.
    library.set(partner, system("three")).unwrap();
    let delete = PartnerCommand::Delete {
        partner,
        row_version: library.version(partner),
    };
    library.change(delete).unwrap();
    assert!(library.store.systems().unwrap().is_empty());
}

/// The systems of partners that answer what the test says, and do what it says before.
struct Systems<'a> {
    answers: Mutex<Vec<SystemAnswer>>,
    first: Box<dyn Fn() + Send + Sync + 'a>,
}

impl PartnerSystems for Systems<'_> {
    fn save_system(
        &self,
        _: StaffId,
        _: (PartnerId, i64),
        _: PartnerSystem,
        _: Option<&SecurityCode>,
    ) -> Result<(), PartnerError> {
        panic!("nothing is saved here")
    }

    fn remove_system(&self, _: StaffId, _: (PartnerId, i64)) -> Result<(), PartnerError> {
        panic!("nothing is taken off here")
    }

    fn ask_system(&self, _: PartnerId, _: RequestId, _: &SystemAsk) -> SystemAnswer {
        (self.first)();
        self.answers.lock().unwrap().remove(0)
    }

    fn tell_system(&self, _: &ToTell) -> SystemAnswer {
        panic!("nothing is told here")
    }
}

fn confirmed(number: &str) -> SystemAnswer {
    SystemAnswer::Confirmed {
        number: number.to_owned(),
    }
}

fn asks(
    library: &Library,
    request: RequestId,
    answers: Vec<SystemAnswer>,
    first: impl Fn() + Send + Sync,
) -> Vec<AskedOne> {
    let systems = Systems {
        answers: Mutex::new(answers),
        first: Box::new(first),
    };
    let ask = SystemAsk {
        kind: RequestKind::Loan,
        work: WorkAsked::default(),
        needed_before: None,
        branch: String::new(),
        note: String::new(),
    };
    let partners = [library.first, library.second].map(|partner| (partner, String::new()));
    let who = (library.desk, request, TODAY);
    ask_by_system((&library.store, &systems), who, &ask, partners.to_vec())
        .into_iter()
        .map(|(_, became)| became)
        .collect()
}

#[test]
fn only_a_partner_that_confirmed_is_kept_with_its_number() {
    let library = library();
    let request = library.loan("O livro que falta");
    let answers = vec![SystemAnswer::Unconfirmed, confirmed("1-abc")];
    let done = asks(&library, request, answers, || ());
    assert_eq!(
        done,
        [AskedOne::Not(SystemAnswer::Unconfirmed), AskedOne::Asked]
    );
    let kept = library.read(request);
    let asked: Vec<_> = (kept.asks.iter())
        .map(|ask| (ask.id, ask.system_number.as_str(), ask.mailed_to.as_str()))
        .collect();
    assert_eq!(asked, [(library.second, "1-abc", "")]);
    assert!(library.log().contains("1-abc"));
}

#[test]
fn one_that_confirmed_a_request_given_up_meanwhile_stops_the_others() {
    let library = library();
    let request = library.loan("O livro que falta");
    let answers = vec![confirmed("1-abc"), confirmed("1-def")];
    let done = asks(&library, request, answers, || {
        let reason = why("Desistiu");
        library.act(request, Act::Cancel { reason }).unwrap();
    });
    assert_eq!(done, [AskedOne::NotKept, AskedOne::NotTried]);
    assert!(library.read(request).asks.is_empty());
}
