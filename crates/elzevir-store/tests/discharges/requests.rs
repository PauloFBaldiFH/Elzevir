// SPDX-License-Identifier: GPL-3.0-or-later
//! The request, its answer, and what a code confirms (docs/specs/circulation/discharge.md,
//! items 20 to 23b).

use elzevir_app::circulation_rules::CirculationDeskError;
use elzevir_app::discharges::{
    ConfirmedDischarge, DeclineDischarge, PatronRequests, REQUESTS_PER_PAGE, Recorded,
    WithdrawDischarge,
};
use elzevir_app::pending::PatronsPending;
use elzevir_domain::discharge::DischargeCode;

use super::*;

impl Library {
    fn withdraw(
        &self,
        patron: PatronId,
        request: DischargeId,
    ) -> Result<DischargeId, DischargeRefusal> {
        self.send(DischargeCommand::Withdraw(WithdrawDischarge {
            patron,
            request,
            at: at(12),
        }))
    }

    fn decline(
        &self,
        patron: PatronId,
        request: DischargeId,
        reason: &str,
    ) -> Result<DischargeId, DischargeRefusal> {
        self.send(DischargeCommand::Decline(DeclineDischarge {
            patron,
            request,
            reason: reason.to_owned(),
            desk: self.branch,
            at: at(12),
        }))
    }

    fn waits(&self, patron: PatronId) -> Option<DischargeId> {
        let requests = self.store.requests(patron).unwrap();
        requests.waiting.map(|waiting| waiting.id)
    }

    fn confirmed(&self, code: &DischargeCode) -> Option<ConfirmedDischarge> {
        self.store.confirm(code).unwrap()
    }
}

#[test]
fn one_request_waits_at_a_time_and_the_patron_may_withdraw_it() {
    let library = library();
    let ana = library.person("FICT0001");
    let asked = library.ask(ana, DischargeKind::OnDate, 10).unwrap();
    let waiting = library.store.requests(ana).unwrap().waiting.unwrap();
    assert_eq!(
        (waiting.id, waiting.kind, waiting.asked, waiting.recorded),
        (asked, DischargeKind::OnDate, at(10), Recorded::ByPatron)
    );
    assert_eq!(
        library.ask(ana, DischargeKind::Closing, 11),
        Err(DischargeRefusal::AskedAlready { on: at(10).date() })
    );
    assert!(library.issued(ana).is_empty());
    // Nobody else's.
    let other = library.person("FICT0002");
    assert_eq!(
        library.withdraw(other, asked),
        Err(DischargeRefusal::NotWaiting)
    );
    library.withdraw(ana, asked).unwrap();
    assert_eq!(
        library.withdraw(ana, asked),
        Err(DischargeRefusal::NotWaiting)
    );
    assert_eq!(
        library.store.requests(ana).unwrap(),
        PatronRequests::default()
    );
    library.ask(ana, DischargeKind::Closing, 13).unwrap();
}

#[test]
fn a_request_that_cannot_be_met_is_refused_and_one_made_before_a_debt_goes_on_waiting() {
    let library = library();
    let ana = library.person("FICT0001");
    let asked = library.ask(ana, DischargeKind::OnDate, 10).unwrap();
    library.owes(ana, 1, ManualKind::Charge);
    let owing = vec![DischargeObstacle::Debt(Money(1))];
    assert_eq!(
        library.issue(ana, 11),
        Err(DischargeRefusal::Obstacles(owing.clone()))
    );
    let list = library
        .store
        .waiting(elzevir_app::staff::StaffId(0), 1)
        .unwrap();
    assert_eq!((list.total, list.rows.len()), (1, 1));
    assert_eq!(
        (list.rows[0].cardnumber.as_str(), &list.rows[0].obstacles),
        ("FICT0001", &owing)
    );
    library.withdraw(ana, asked).unwrap();
    assert_eq!(
        library.ask(ana, DischargeKind::OnDate, 12),
        Err(DischargeRefusal::Obstacles(owing))
    );
    library.sql("UPDATE circulation_settings SET use_discharge = NULL");
    assert_eq!(
        library.ask(ana, DischargeKind::OnDate, 12),
        Err(DischargeRefusal::NotOffered)
    );
}

#[test]
fn a_statement_answers_the_request_it_covers_and_a_closing_answers_either() {
    let library = library();
    let (ana, rui) = (library.person("FICT0001"), library.person("FICT0002"));
    let asked = library.ask(ana, DischargeKind::OnDate, 10).unwrap();
    assert_eq!(library.issue(ana, 11), Ok(asked));
    assert_eq!(library.issued(ana)[0].issued, at(11));
    assert_eq!(library.waits(ana), None);
    // Asked to close: a statement on the date does not answer it.
    let leaving = library.ask(ana, DischargeKind::Closing, 12).unwrap();
    let on_date = library.issue(ana, 13).unwrap();
    assert_ne!(on_date, leaving);
    assert_eq!(library.waits(ana), Some(leaving));
    assert_eq!(library.close(ana, 14), Ok(leaving));
    let order: Vec<DischargeId> = library.issued(ana).iter().map(|one| one.id).collect();
    assert_eq!(order, [leaving, on_date, asked]);
    // The second desk finds it closed.
    assert!(matches!(
        library.close(ana, 14),
        Err(DischargeRefusal::ClosedAlready { .. })
    ));
    // A closing says all that "on the date" does.
    let asked = library.ask(rui, DischargeKind::OnDate, 10).unwrap();
    assert_eq!(library.close(rui, 11), Ok(asked));
    assert_eq!(library.issued(rui)[0].kind, DischargeKind::Closing);
    assert_eq!(library.waits(rui), None);
}

#[test]
fn a_request_is_declined_with_a_reason_the_patron_reads_until_something_comes_after_it() {
    let library = library();
    let ana = library.person("FICT0001");
    let asked = library.ask(ana, DischargeKind::Closing, 10).unwrap();
    assert_eq!(
        library.decline(ana, asked, "  "),
        Err(DischargeRefusal::ReasonRequired)
    );
    library.decline(ana, asked, " Falta um documento ").unwrap();
    assert_eq!(
        library.decline(ana, asked, "De novo"),
        Err(DischargeRefusal::NotWaiting)
    );
    let requests = library.store.requests(ana).unwrap();
    assert_eq!(requests.waiting, None);
    let declined = requests.declined.unwrap();
    assert_eq!(
        (declined.kind, declined.at, declined.reason.as_str()),
        (DischargeKind::Closing, at(12), "Falta um documento")
    );
    library.issue(ana, 13).unwrap();
    assert_eq!(
        library.store.requests(ana).unwrap(),
        PatronRequests::default()
    );
    // Its reason leaves the audit log with the person.
    let reason = "SELECT count(*) FROM audit_log WHERE command LIKE '%Falta um documento%'";
    assert_eq!(library.count(reason), 1);
    library.submit(WriteCommand::Patrons(PatronCommand::Anonymize(ana)));
    assert_eq!(library.count(reason), 0);
}

#[test]
fn a_library_may_issue_the_one_on_the_date_at_once_and_never_a_closing() {
    let library = library();
    let (ana, rui) = (library.person("FICT0001"), library.person("FICT0002"));
    library.sql("UPDATE circulation_settings SET discharge_on_date_at_once = 1");
    library.ask(ana, DischargeKind::OnDate, 10).unwrap();
    let issued = &library.issued(ana)[0];
    assert_eq!(
        (&issued.issued, &issued.by, issued.branch.as_deref()),
        (&at(10), &None, Some("Central"))
    );
    assert_eq!(library.waits(ana), None);
    let leaving = library.ask(rui, DischargeKind::Closing, 10).unwrap();
    assert!(library.issued(rui).is_empty());
    assert_eq!(library.waits(rui), Some(leaving));
}

#[test]
fn a_code_confirms_the_statement_in_force_and_says_nothing_else() {
    let library = library();
    let ana = library.person("FICT0001");
    library.sql("UPDATE patrons SET first_name = 'Ana Maria', surname = 'da Silva Souza'");
    let id = library.issue(ana, 10).unwrap();
    let code = library.issued(ana)[0].code.clone().unwrap();
    assert_eq!(
        library.confirmed(&code),
        Some(ConfirmedDischarge {
            kind: DischargeKind::OnDate,
            issued: at(10),
            branch: Some("Central".to_owned()),
            initials: "A. M. S. S.".to_owned(),
        })
    );
    assert_eq!(
        library.confirmed(&DischargeCode::parse("0000-0000-0000-0000").unwrap()),
        None
    );
    // Still confirmed while the library issues no more.
    library.sql("UPDATE circulation_settings SET use_discharge = NULL");
    assert!(library.confirmed(&code).is_some());
    library.reverse(ana, id, (11, "Engano")).unwrap();
    assert_eq!(library.confirmed(&code), None);
    library.sql("UPDATE circulation_settings SET use_discharge = 1");
    library.issue(ana, 12).unwrap();
    let code = library.issued(ana)[0].code.clone().unwrap();
    library.submit(WriteCommand::Patrons(PatronCommand::Anonymize(ana)));
    assert_eq!(library.confirmed(&code), None);
}

#[test]
fn a_merge_keeps_one_request_waiting_and_a_patron_only_asks_and_withdraws() {
    let library = library();
    let (kept, gone) = (library.person("FICT0001"), library.person("FICT0002"));
    let stays = library.ask(kept, DischargeKind::OnDate, 10).unwrap();
    library.ask(gone, DischargeKind::Closing, 10).unwrap();
    library.submit(WriteCommand::Patrons(PatronCommand::Enrolment(
        EnrolmentCommand::Merge {
            keeper: kept,
            cardnumber: "FICT0002".to_owned(),
            today: date(2026, 12, 20),
        },
    )));
    assert_eq!(library.waits(kept), Some(stays));
    assert_eq!(
        library
            .store
            .waiting(elzevir_app::staff::StaffId(0), 1)
            .unwrap()
            .total,
        1
    );
    // What the patron sends goes with no staff member, and is never an issue.
    let sent = library
        .store
        .send_own(DischargeCommand::IssueOnDate(library.asked(kept, 11)));
    assert!(matches!(sent, Err(CirculationDeskError::Unavailable(_))));
    let withdrawn = DischargeCommand::Withdraw(WithdrawDischarge {
        patron: kept,
        request: stays,
        at: at(12),
    });
    assert_eq!(library.store.send_own(withdrawn).unwrap(), stays);
}

#[test]
fn the_list_goes_page_by_page_from_the_oldest_and_the_hub_counts_it_all() {
    let library = library();
    let people: Vec<PatronId> = (0..=REQUESTS_PER_PAGE)
        .map(|number| library.person(&format!("FICT{number:04}")))
        .collect();
    for patron in &people {
        library.ask(*patron, DischargeKind::OnDate, 10).unwrap();
    }
    let (first, second) = (
        library
            .store
            .waiting(elzevir_app::staff::StaffId(0), 1)
            .unwrap(),
        library
            .store
            .waiting(elzevir_app::staff::StaffId(0), 2)
            .unwrap(),
    );
    assert_eq!(first.total, people.len());
    assert_eq!(
        (first.rows.len(), second.rows.len()),
        (REQUESTS_PER_PAGE, 1)
    );
    assert_eq!(
        (first.rows[0].patron, second.rows[0].patron),
        (people[0], people[REQUESTS_PER_PAGE])
    );
    let counted = library
        .store
        .patrons_work(elzevir_app::staff::StaffId(0))
        .unwrap()
        .discharge_requests;
    assert_eq!(usize::try_from(counted).unwrap(), people.len());
}
