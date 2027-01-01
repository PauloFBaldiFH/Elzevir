// SPDX-License-Identifier: GPL-3.0-or-later
//! The delivery of the results of a schedule, through the store, as the screens and the server
//! use it (docs/specs/operations/reports.md, "Delivery of a report").

use elzevir_app::patrons::PatronCommand;
use elzevir_app::read_mark::ReadMark;
use elzevir_app::reports::delivery::{
    Destination, DestinationChange, DestinationFields, DestinationId, NoteDelivery, Outcome,
    Pending, Recipient, Recipients, ReportDeliveries, Undelivered,
};
use elzevir_app::reports::institution::ReportRefusal;
use elzevir_app::reports::kept::{Keep, KeptReports, Origin, ResultId};
use elzevir_app::reports::schedule::{Plan, ScheduleChange, ScheduleId};
use elzevir_app::reports::studio::PreviewError;
use elzevir_app::staff::StaffId;
use jiff::Timestamp;

use super::kept_tests::{Library, RUI, TODAY, answered, branches, library, patrons};
use super::schedules_tests::plan;
use crate::reports::patron_tests::{DESK, EAST};

const NOW: Timestamp = Timestamp::constant(1_710_500_000, 0);

fn fields(name: &str, personal: bool) -> DestinationFields {
    DestinationFields::typed(name, "office@example.org", personal).unwrap()
}

fn to(accounts: &[i64], destinations: &[DestinationId]) -> Recipients {
    Recipients {
        accounts: accounts.iter().copied().map(StaffId).collect(),
        destinations: destinations.to_vec(),
        empty: false,
    }
}

impl Library {
    /// Makes this account an administrator.
    fn administrator(&self, who: i64) {
        (self.db)
            .execute(
                "INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
                 VALUES (?1, 'system')",
                [who],
            )
            .unwrap();
    }

    fn destination(&self, change: DestinationChange) -> Result<(), PreviewError> {
        self.store.change_destination(StaffId(EAST), change)
    }

    fn destinations(&self) -> Vec<Destination> {
        self.store.destinations().unwrap()
    }

    fn makes(&self, name: &str, personal: bool) -> DestinationId {
        self.administrator(EAST);
        self.destination(DestinationChange::Make(fields(name, personal)))
            .unwrap();
        let mut listed = self.destinations().into_iter();
        listed.find(|it| it.fields.name == name).unwrap().id
    }

    fn sends(&self, report: i64, to: Recipients) -> Result<ScheduleId, PreviewError> {
        let plan = Plan {
            to,
            ..plan("Every week")
        };
        self.change(EAST, report, ScheduleChange::Make(plan))?;
        Ok(self.schedules(EAST, report)[0].id)
    }

    fn pending(&self) -> Vec<Pending> {
        self.store.pending_deliveries().unwrap()
    }

    fn ends(&self, pending: &Pending, outcome: Outcome) -> bool {
        let note = NoteDelivery {
            id: pending.id,
            report_id: pending.report_id,
            to: "somebody".to_owned(),
            outcome,
            at: NOW,
            personal: Vec::new(),
        };
        self.store.note_delivery(note).unwrap()
    }

    fn sent_to(&self, who: i64) -> Vec<ResultId> {
        let sent = self.store.sent_to(StaffId(who), TODAY).unwrap();
        sent.into_iter().map(|sent| sent.result.id).collect()
    }
}

#[test]
fn only_an_administrator_keeps_the_destinations() {
    let library = library();
    let made = library.destination(DestinationChange::Make(fields("School", true)));
    assert!(matches!(made, Err(PreviewError::Refused)));

    let school = library.makes("School", false);
    let taken = library.destination(DestinationChange::Make(fields("school", false)));
    assert!(matches!(
        taken,
        Err(PreviewError::Told(ReportRefusal::TakenDestination))
    ));
    assert_eq!(library.destinations()[0].marked_by, None);

    // Who marks it answers for the mark, and so does whoever gives it another address.
    let set = |who: i64, fields: DestinationFields| {
        let change = DestinationChange::Set(school, fields, None);
        library
            .store
            .change_destination(StaffId(who), change)
            .unwrap();
        library.destinations()[0].marked_by.clone()
    };
    library.administrator(DESK);
    let east = set(EAST, fields("School", true));
    assert!(east.is_some());
    assert_eq!(set(DESK, fields("The school", true)), east);
    let elsewhere = DestinationFields::typed("The school", "other@example.org", true).unwrap();
    let desk = set(DESK, elsewhere.clone());
    assert!(desk.is_some() && desk != east);
    let unmarked = DestinationFields {
        personal: false,
        ..elsewhere
    };
    assert_eq!(set(EAST, unmarked), None);

    // Two people had the form open: the second does not undo what the first saved.
    let opened = library.destinations()[0].fields.mark();
    let rename = |name: &str, read: ReadMark| {
        let fields = fields(name, false);
        library.destination(DestinationChange::Set(school, fields, Some(read)))
    };
    rename("The school", opened.clone()).unwrap();
    assert!(matches!(
        rename("Another school", opened),
        Err(PreviewError::Told(ReportRefusal::Stale))
    ));
    let seen = library.destinations()[0].fields.clone();
    assert_eq!(seen, fields("The school", false));
    rename("The school", seen.mark()).unwrap();

    // One that has another name by now is not the one the person saw.
    let old = DestinationChange::Delete(school, "School".to_owned());
    assert!(matches!(
        library.destination(old),
        Err(PreviewError::Refused)
    ));
    let delete = DestinationChange::Delete(school, "The school".to_owned());
    library.destination(delete).unwrap();
    assert_eq!(library.destinations(), []);
}

#[test]
fn a_schedule_names_only_who_runs_the_report() {
    let library = library();
    let report = library.save("Branches", &branches());
    let accounts = |who| {
        let accounts = library.store.delivery_accounts(StaffId(who), report);
        let accounts = accounts.unwrap().into_iter();
        accounts.map(|(account, _)| account.0).collect::<Vec<_>>()
    };
    // A report of one's own has only its author.
    assert_eq!(accounts(EAST), [EAST]);
    let refused = library.sends(report, to(&[DESK], &[]));
    assert!(matches!(refused, Err(PreviewError::Refused)));
    let gone = library.sends(report, to(&[], &[DestinationId(99)]));
    assert!(matches!(gone, Err(PreviewError::Refused)));
    // Nothing is left of a schedule that was refused.
    assert_eq!(library.schedules(EAST, report), []);

    library.give(report, "Branches of the library");
    assert!(accounts(EAST).contains(&DESK));
    let school = library.makes("School", false);
    let named = Recipients {
        empty: true,
        ..to(&[EAST, DESK], &[school])
    };
    library.sends(report, named.clone()).unwrap();
    assert_eq!(library.schedules(EAST, report)[0].plan.to, named);

    // A destination that is deleted leaves the schedule.
    let delete = DestinationChange::Delete(school, "School".to_owned());
    library.destination(delete).unwrap();
    let left = Recipients {
        destinations: Vec::new(),
        ..named
    };
    assert_eq!(library.schedules(EAST, report)[0].plan.to, left);
}

#[test]
fn a_result_waits_for_each_until_it_is_delivered() {
    let library = library();
    let report = library.save("Branches", &branches());
    library.give(report, "Branches of the library");
    let school = library.makes("School", false);
    (library.store)
        .set_report_address(StaffId(DESK), Some("desk@example.org".to_owned()))
        .unwrap();
    let schedule = library.sends(report, to(&[DESK], &[school])).unwrap();
    assert_eq!(library.pending(), []);
    let kept = library.gives(report, schedule).unwrap();

    let waits = library.pending();
    assert_eq!(waits.len(), 2);
    assert!(waits.iter().all(|it| it.result == kept
        && it.tried.is_none()
        && it.from == StaffId(EAST)
        && it.report_id == report));
    let Recipient::Account { id, email, .. } = &waits[0].to else {
        panic!("{waits:?}");
    };
    assert_eq!(
        (*id, email.as_deref()),
        (StaffId(DESK), Some("desk@example.org"))
    );
    assert_eq!(waits[1].to, Recipient::Destination(fields("School", false)));
    // The account does not find it before its permission is asked.
    assert_eq!(library.sent_to(DESK), []);

    // It waits again after a message that did not go, and the account finds the result.
    assert!(library.ends(&waits[0], Outcome::Waiting));
    assert_eq!(library.pending()[0].tried, Some(NOW));
    assert_eq!(library.sent_to(DESK), [kept]);
    assert!(library.ends(&waits[0], Outcome::Told));
    let refused = Outcome::Not(Undelivered::Export);
    assert!(library.ends(&waits[1], refused));
    assert_eq!(library.pending(), []);
    assert!(!library.ends(&waits[1], Outcome::Sent));

    let ended = library.store.deliveries(StaffId(EAST), report).unwrap();
    let ended: Vec<_> = ended.iter().map(|it| (&*it.to, it.outcome)).collect();
    assert_eq!(ended.len(), 2);
    assert_eq!(ended[0].1, Outcome::Told);
    assert_eq!(ended[1], ("School", refused));
    // Whoever only gets it does not see to whom else it went.
    (library.db)
        .execute(
            "UPDATE staff_permissions SET permission = 'run_reports'
             WHERE staff_id = ?1 AND permission = 'report_studio'",
            [DESK],
        )
        .unwrap();
    assert_eq!(library.store.deliveries(StaffId(DESK), report).unwrap(), []);
    assert_eq!(library.sent_to(DESK), [kept]);
    // Who no longer runs reports finds none.
    (library.db)
        .execute("DELETE FROM staff_permissions WHERE staff_id = ?1", [DESK])
        .unwrap();
    assert_eq!(library.sent_to(DESK), []);
}

#[test]
fn a_result_without_lines_goes_only_when_it_is_asked() {
    let library = library();
    let mut body = patrons();
    body["filter"] = serde_json::json!(
        {"where": {"field": "surname", "is": {"equal": {"text": "Nobody"}}}}
    );
    let report = library.save("Nobody", &body);
    let schedule = library.sends(report, to(&[EAST], &[])).unwrap();
    let keep = |schedule| {
        let whole = library.whole(&body).unwrap();
        assert!(whole.lines.is_empty());
        let keep = Keep {
            report_id: report,
            revision: 1,
            name: "Nobody".to_owned(),
            body: body.to_string(),
            ran_on: TODAY,
            answered: answered(),
            whole,
            origin: Origin::Schedule(schedule),
        };
        library.store.keep_result(StaffId(EAST), keep).unwrap()
    };
    keep(schedule);
    assert_eq!(library.pending(), []);
    let also = Plan {
        to: Recipients {
            empty: true,
            ..to(&[EAST], &[])
        },
        ..plan("Every week")
    };
    (library.change(EAST, report, ScheduleChange::Set(schedule, also, None))).unwrap();
    let kept = keep(schedule);
    assert_eq!(library.pending()[0].result, kept);
}

#[test]
fn what_waits_goes_with_its_schedule_and_its_result() {
    let library = library();
    let report = library.save("Branches", &branches());
    let schedule = library.sends(report, to(&[EAST], &[])).unwrap();
    let first = library.gives(report, schedule).unwrap();
    library.gives(report, schedule).unwrap();
    assert_eq!(library.pending().len(), 2);
    (library.store)
        .delete_result(StaffId(EAST), report, first)
        .unwrap();
    assert_eq!(library.pending().len(), 1);
    // Another account neither deletes the schedule nor stops what waits.
    let refused = library.change(DESK, report, ScheduleChange::Delete(schedule));
    assert!(matches!(refused, Err(PreviewError::Refused)));
    assert_eq!(library.pending().len(), 1);
    (library.change(EAST, report, ScheduleChange::Delete(schedule))).unwrap();
    assert_eq!(library.pending(), []);
}

#[test]
fn an_account_gives_its_own_address() {
    let library = library();
    let address = || library.store.report_address(StaffId(DESK)).unwrap();
    let set = |address: Option<&str>| {
        let address = address.map(ToOwned::to_owned);
        library.store.set_report_address(StaffId(DESK), address)
    };
    assert_eq!(address(), None);
    set(Some("desk@example.org")).unwrap();
    set(Some("other@example.org")).unwrap();
    assert_eq!(address().as_deref(), Some("other@example.org"));
    let wrong = set(Some("other@example.org\r\nBcc: x@example.org"));
    assert!(matches!(wrong, Err(PreviewError::Refused)));
    set(None).unwrap();
    assert_eq!(address(), None);
}

#[test]
fn a_patron_who_leaves_empties_what_was_sent() {
    let library = library();
    let body = patrons();
    let report = library.save("Patrons", &body);
    let schedule = library.sends(report, to(&[EAST], &[])).unwrap();
    let whole = library.whole(&body).unwrap();
    let keep = Keep {
        report_id: report,
        revision: 1,
        name: "Patrons".to_owned(),
        body: body.to_string(),
        ran_on: TODAY,
        answered: answered(),
        whole,
        origin: Origin::Schedule(schedule),
    };
    library.store.keep_result(StaffId(EAST), keep).unwrap();
    let waits = library.pending();
    assert!(library.ends(&waits[0], Outcome::Shown));
    library.patrons(PatronCommand::Anonymize(RUI));
    let sent = library.store.sent_to(StaffId(EAST), TODAY).unwrap();
    assert!(sent[0].result.emptied);
}

#[test]
fn a_result_sent_says_whether_it_still_opens() {
    let library = library();
    let report = library.save("Patrons", &patrons());
    library.give(report, "Patrons of the library");
    let grant = |sql: &str| library.db.execute_batch(sql).unwrap();
    grant("INSERT INTO staff_permissions (staff_id, permission) VALUES (8, 'see_patrons')");
    let schedule = library.sends(report, to(&[DESK], &[])).unwrap();
    let kept = library.gives_of(report, schedule, &patrons()).unwrap();
    assert!(library.ends(&library.pending()[0], Outcome::Shown));
    let opens = || {
        let sent = library.store.sent_to(StaffId(DESK), TODAY).unwrap();
        assert_eq!((sent.len(), sent[0].result.id), (1, kept));
        sent[0].result.lines.is_some()
    };
    assert!(opens());
    // One that lost a branch, or the permission, is not told how many lines there are.
    grant("UPDATE report_branch_grants SET branch_id = 2 WHERE staff_id = 8");
    assert!(!opens());
    grant("INSERT INTO report_branch_grants (staff_id, branch_id) VALUES (8, 1)");
    assert!(opens());
    grant("DELETE FROM staff_permissions WHERE staff_id = 8 AND permission = 'see_patrons'");
    assert!(!opens());
}
