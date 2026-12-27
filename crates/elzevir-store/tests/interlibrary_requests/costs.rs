// SPDX-License-Identifier: GPL-3.0-or-later
//! The terms to accept, what a request costs, and what its patron is charged
//! (docs/specs/circulation/interlibrary-loan.md, section 9).

use elzevir_app::accounts::{ManualEntry, ManualEntryRefusal, RequestCharge, SendId};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput, CirculationRefusal};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::interlibrary::own::{OwnCommand, OwnRequests as _};
use elzevir_app::interlibrary::requests::{ChargeMade, TermsKept};
use elzevir_domain::account::ManualKind;
use elzevir_domain::catalog::Money;
use elzevir_domain::interlibrary_terms::Accepted;
use elzevir_store::CommandFailed;

use super::*;

impl Library {
    /// The terms of a loan and of a copy, each with its answers.
    fn library_asks(&self, loan: [&str; 2], copy: [&str; 2]) {
        self.sql(&format!(
            "INSERT INTO opac_account_settings (id) VALUES (1) ON CONFLICT (id) DO NOTHING;
             UPDATE opac_account_settings
             SET loan_terms = '{}', loan_terms_answers = '{}',
                 copy_terms = '{}', copy_terms_answers = '{}';",
            loan[0], loan[1], copy[0], copy[1]
        ));
    }

    fn with_terms(
        &self,
        asker: Asker,
        kind: RequestKind,
        terms: Option<Accepted>,
    ) -> Result<RequestId, RequestRefusal> {
        self.send(RequestCommand::Create {
            asker,
            kind,
            details: details("Rare Book", self.central),
            on: TODAY,
            past_limit: false,
            terms,
        })
    }

    fn rows(&self, table: &str) -> i64 {
        rusqlite::Connection::open(self.dir.path().join("elzevir.db"))
            .unwrap()
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .unwrap()
    }

    fn charge(
        &self,
        (patron, request): (PatronId, Option<RequestId>),
        amount: i64,
        form: u8,
    ) -> Result<(), ManualEntryRefusal> {
        let charge = RequestCharge {
            entry: ManualEntry {
                patron,
                kind: ManualKind::Charge,
                amount: Money(amount),
                reason: "Request to another library".to_owned(),
                barcode: None,
                desk: self.central,
                at: arrivals::at(0),
                send: SendId::parse(&format!("{form:064x}")).unwrap(),
            },
            request,
        };
        let command = WriteCommand::Circulation(CirculationCommand::ChargeRequest(charge));
        match self.store.submit(command).unwrap().wait() {
            Ok(WriteOutput::Circulation(CirculationOutput::ManualPosted(_))) => Ok(()),
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(
                CirculationRefusal::Manual(refusal),
            ))) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }
}

fn accepts(text: &str, answer: &str) -> Accepted {
    Accepted {
        text: text.to_owned(),
        answer: answer.to_owned(),
    }
}

#[test]
fn the_terms_of_the_kind_are_accepted_as_they_are_now_and_kept_once() {
    let library = library();
    let ana = Asker::Patron(Some(library.ana));
    library.library_asks(["You pay the postage", ""], ["The law", "Yes\nAsk me"]);
    let asked = |done: Result<RequestId, RequestRefusal>| match done {
        Err(RequestRefusal::TermsToAccept(terms)) => {
            (terms.text().to_owned(), terms.answers().len())
        }
        other => panic!("{other:?}"),
    };
    let postage = ("You pay the postage".to_owned(), 0);
    // Without an answer, with that of another kind, and with that of an older text.
    let (loan, copy) = (RequestKind::Loan, RequestKind::Copy);
    assert_eq!(asked(library.with_terms(ana, loan, None)), postage);
    assert_eq!(
        asked(library.with_terms(ana, loan, Some(accepts("The law", "Yes")))),
        postage
    );
    assert_eq!(
        asked(library.with_terms(ana, copy, Some(accepts("The law", "Perhaps")))),
        ("The law".to_owned(), 2)
    );
    assert_eq!(library.rows("interlibrary_requests"), 0);
    // What else is wrong is said first.
    assert!(matches!(
        library.create(ana, loan, details(" ", library.central)),
        Err(RequestRefusal::Missing(RequestField::Title))
    ));

    let first = library
        .with_terms(ana, loan, Some(accepts("You pay the postage", "1")))
        .unwrap();
    library
        .with_terms(ana, loan, Some(accepts("You pay the postage\r\n", "1")))
        .unwrap();
    let third = library
        .with_terms(ana, copy, Some(accepts("The law", "Ask me")))
        .unwrap();
    assert_eq!(library.rows("interlibrary_terms"), 2);
    let kept = |text: &str, answer: &str| {
        Some(TermsKept {
            on: TODAY,
            text: text.to_owned(),
            answer: answer.to_owned(),
        })
    };
    assert_eq!(library.read(first).terms, kept("You pay the postage", ""));
    assert_eq!(library.read(third).terms, kept("The law", "Ask me"));
    // A partner accepts none, and what was accepted stays as it was read.
    let partner = library
        .with_terms(Asker::Partner(library.first), loan, None)
        .unwrap();
    assert_eq!(library.read(partner).terms, None);
    library.library_asks(["Free", ""], ["", "Yes"]);
    assert_eq!(library.read(first).terms, kept("You pay the postage", ""));
    let free = library.with_terms(ana, copy, None).unwrap();
    assert_eq!(library.read(free).terms, None);
}

#[test]
fn the_patron_accepts_on_the_opac_and_reads_it_in_the_list() {
    let library = library();
    library.library_asks(["You pay the postage", "Yes\nUp to 20"], ["", ""]);
    let ask = |terms| {
        library.store.write_own(OwnCommand::Ask {
            patron: Some(library.ana),
            kind: RequestKind::Loan,
            details: Box::new(details("Rare Book", library.central)),
            on: TODAY,
            terms,
        })
    };
    assert!(matches!(
        ask(None),
        Err(RequestError::Refused(RequestRefusal::TermsToAccept(_)))
    ));
    let request = ask(Some(accepts("You pay the postage", "Up to 20"))).unwrap();
    library
        .charge((library.ana, Some(request)), 1_250, 1)
        .unwrap();
    library
        .charge((library.ana, Some(request)), 250, 2)
        .unwrap();
    let own = library.store.own_requests(library.ana).unwrap();
    assert_eq!(own[0].terms, Some((TODAY, "Up to 20".to_owned())));
    assert_eq!(own[0].charged, Some((Money(1_500), Money(1_500))));
}

#[test]
fn the_amounts_are_written_in_any_state_and_never_below_nothing() {
    let library = library();
    let request = library.loan("Rare Book");
    let price = |cost: Option<i64>, paid: Option<i64>| {
        library.send(RequestCommand::Price {
            request,
            row_version: library.read(request).row_version,
            cost: cost.map(Money),
            paid: paid.map(Money),
        })
    };
    assert_eq!(library.read(request).cost, None);
    price(Some(1_250), None).unwrap();
    assert_eq!(price(Some(1), Some(-1)), Err(RequestRefusal::BadAmount));
    let reason = why("No library has it");
    library.act(request, Act::Cancel { reason }).unwrap();
    price(Some(1_250), Some(0)).unwrap();
    let read = library.read(request);
    assert_eq!((read.cost, read.paid), (Some(Money(1_250)), Some(Money(0))));
    let stale = library.send(RequestCommand::Price {
        request,
        row_version: 1,
        cost: None,
        paid: None,
    });
    assert_eq!(stale, Err(RequestRefusal::Stale));
    price(None, None).unwrap();
    assert_eq!(library.read(request).cost, None);
}

#[test]
fn a_charge_is_tied_to_the_request_of_its_patron_alone() {
    let library = library();
    let request = library.loan("Rare Book");
    let theirs = library
        .create(
            Asker::Partner(library.first),
            RequestKind::Loan,
            details("Ours", library.central),
        )
        .unwrap();
    let not_theirs = Err(ManualEntryRefusal::NotTheirRequest);
    assert_eq!(
        library.charge((library.bia, Some(request)), 500, 1),
        not_theirs
    );
    assert_eq!(
        library.charge((library.ana, Some(theirs)), 500, 2),
        not_theirs
    );
    assert_eq!(library.charge((library.ana, None), 500, 3), not_theirs);
    assert_eq!(
        library.charge((library.ana, Some(request)), 0, 4),
        Err(ManualEntryRefusal::NotPositive)
    );
    assert_eq!(library.rows("account_lines"), 0);

    library
        .charge((library.ana, Some(request)), 500, 5)
        .unwrap();
    // The same form again posts nothing.
    assert!(matches!(
        library.charge((library.ana, Some(request)), 500, 5),
        Err(ManualEntryRefusal::AlreadyRecorded(_))
    ));
    library.sql("UPDATE account_lines SET outstanding = 200");
    let read = library.read(request);
    let [
        ChargeMade {
            amount: Money(500),
            owed: Money(200),
            ..
        },
    ] = read.charges[..]
    else {
        panic!("{:?}", read.charges);
    };
    let trail = &library.store;
    let of = |entity, id| trail.trail(entity, id, 0, 50).unwrap().total;
    assert_eq!(of(AuditEntity::InterlibraryRequest, request.0), 2);
}

#[test]
fn forgetting_the_patron_unties_the_charges_and_the_log() {
    let library = library();
    let request = library.loan("Rare Book");
    library
        .charge((library.ana, Some(request)), 500, 1)
        .unwrap();
    let reason = why("No library has it");
    library.act(request, Act::Cancel { reason }).unwrap();
    let command = PatronCommand::ApplyRetention {
        today: date(2027, 2, 20),
        retention: Retention {
            reading_history_days: Some(30),
            ..Retention::default()
        },
    };
    submit(&library.store, WriteCommand::Patrons(command));
    let read = library.read(request);
    assert_eq!(read.row.asker, AskerSeen::Forgotten);
    assert!(read.charges.is_empty());
    assert_eq!(library.rows("interlibrary_charges"), 0);
    assert_eq!(library.rows("account_lines"), 1);
    // No line of the log says of which request the charge was.
    assert_eq!(
        library.rows(
            "audit_log WHERE kind = 'circ.charge_request'
             AND json_extract(command, '$.Circulation.ChargeRequest.request') IS NOT NULL"
        ),
        0
    );
    assert_eq!(
        library.rows(&format!(
            "audit_entities e JOIN audit_log l ON l.seq = e.audit_seq
             WHERE l.kind = 'circ.charge_request' AND e.entity_kind = {}",
            AuditEntity::InterlibraryRequest.number()
        )),
        0
    );
}
