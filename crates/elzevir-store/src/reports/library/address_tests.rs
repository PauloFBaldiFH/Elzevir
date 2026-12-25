// SPDX-License-Identifier: GPL-3.0-or-later
//! The reports that answer by address and their keys, through the store
//! (docs/specs/operations/reports.md, "Reports by address").

use elzevir_app::password_recovery::key_hash;
use elzevir_app::patrons::PatronCommand;
use elzevir_app::reports::address::{
    AddressChange, Addressed, ByAddress, KeyId, MOST_ANSWERS, MOST_KEYS, NewKey, NotPublic,
    ReportAddresses, Validity,
};
use elzevir_app::reports::institution::ReportRefusal;
use elzevir_app::reports::kept::{Keep, KeptFrom, KeptReports, Origin};
use elzevir_app::reports::studio::PreviewError;
use elzevir_app::staff::{Permission, StaffId};
use jiff::civil::date;
use jiff::{Timestamp, ToSpan};
use serde_json::{Value, json};

use super::kept_tests::{Library, RUI, TODAY, answered, branches, library, patrons};
use crate::reports::patron_tests::{DESK, EAST};

fn counted() -> Value {
    json!({"version": 2, "entity": "patron",
           "show": {"summary": {"measures": [{"of": {"count": "id"}}]}}})
}

fn key(name: &str) -> NewKey {
    NewKey::asked(name, 30, TODAY, key_hash(name)).unwrap()
}

impl Library {
    fn change_address(&self, who: i64, change: AddressChange) -> Result<(), PreviewError> {
        self.store.change_address(StaffId(who), change)
    }

    fn mark(&self, report_id: i64, validity: Option<Validity>) -> Result<(), PreviewError> {
        let change = AddressChange::Mark {
            report_id,
            validity,
        };
        self.change_address(EAST, change)
    }

    fn publish(&self, report_id: i64, public: bool) -> Result<(), PreviewError> {
        self.change_address(EAST, AddressChange::Publish { report_id, public })
    }

    fn permit(&self, who: i64, permission: Permission, granted: bool) {
        let sql = if granted {
            "INSERT OR IGNORE INTO staff_permissions (staff_id, permission) VALUES (?1, ?2)"
        } else {
            "DELETE FROM staff_permissions WHERE staff_id = ?1 AND permission = ?2"
        };
        (self.db)
            .execute(sql, rusqlite::params![who, permission.as_str()])
            .unwrap();
    }

    /// A report of the institution that answers for an hour.
    fn marked_report(&self, name: &str, body: &Value) -> i64 {
        let report = self.save(name, body);
        self.give(report, name);
        self.mark(report, Some(Validity::Hour1)).unwrap();
        report
    }

    fn addressed(&self, report: i64, caller: Option<i64>) -> Option<Addressed> {
        (self.store).addressed(report, caller.map(StaffId)).unwrap()
    }

    /// Runs a report and keeps the result for whoever asks `asked` again.
    fn answer(&self, report: i64, body: &Value, asked: &str, key: Option<KeyId>) {
        let keep = Keep {
            report_id: report,
            revision: 1,
            name: "Site".to_owned(),
            body: body.to_string(),
            ran_on: TODAY,
            answered: answered(),
            whole: self.whole(body).unwrap(),
            origin: Origin::Address(ByAddress {
                asked: key_hash(asked),
                key,
            }),
        };
        self.store.keep_result(StaffId(EAST), keep).unwrap();
    }

    /// How many lines the kept answer has, when there is one no older than an hour.
    fn kept_answer(&self, report: i64, asked: &str, later: i64) -> Option<usize> {
        let addressed = self.addressed(report, Some(EAST)).unwrap();
        let now = Timestamp::now().checked_add(later.minutes()).unwrap();
        let since = addressed.validity.since(now);
        let kept = self
            .store
            .kept_answer(&addressed, &key_hash(asked), since, TODAY);
        kept.unwrap().map(|page| page.content.unwrap().lines.len())
    }
}

#[test]
fn only_a_marked_report_of_the_institution_answers() {
    let library = library();
    let own = library.save("Mine", &branches());
    assert!(matches!(
        library.mark(own, Some(Validity::Hour1)),
        Err(PreviewError::Refused)
    ));
    let report = library.save("Branches", &branches());
    library.give(report, "Branches");
    assert!(library.addressed(report, Some(EAST)).is_none());
    library.mark(report, Some(Validity::Hour1)).unwrap();
    library.mark(report, Some(Validity::Day1)).unwrap();
    let addressed = library.addressed(report, Some(EAST)).unwrap();
    assert_eq!(
        (addressed.operator, addressed.validity, addressed.draft.id),
        (StaffId(EAST), Validity::Day1, report)
    );
    // Marked is not public, and there is nothing there without the mark.
    assert!(library.addressed(report, None).is_none());
    library.mark(report, None).unwrap();
    assert!(library.addressed(report, Some(EAST)).is_none());
    assert!(library.store.marked(report).unwrap().is_none());
    assert!(matches!(
        library.publish(report, true),
        Err(PreviewError::Refused)
    ));
}

#[test]
fn only_an_administrator_makes_public_what_has_nothing_of_a_person() {
    let library = library();
    let report = library.marked_report("Branches", &branches());
    library.permit(EAST, Permission::System, false);
    assert!(matches!(
        library.publish(report, true),
        Err(PreviewError::Refused)
    ));
    library.permit(EAST, Permission::System, true);
    library.publish(report, true).unwrap();
    let addressed = library.addressed(report, None).unwrap();
    assert_eq!(addressed.operator, StaffId(EAST));
    // It answers while the administrator is one.
    library.permit(EAST, Permission::System, false);
    assert!(library.addressed(report, None).is_none());
    library.permit(EAST, Permission::System, true);

    let named = library.marked_report("Named", &patrons());
    let told = library.publish(named, true);
    let Err(PreviewError::Told(ReportRefusal::NotPublic(NotPublic::Lines(_)))) = told else {
        panic!("{told:?}");
    };
    let totals = library.marked_report("Totals", &counted());
    library.publish(totals, true).unwrap();
    assert!(library.addressed(totals, None).is_some());
    // The next revision lists the patrons.
    (library.db)
        .execute(
            "UPDATE report_revisions SET body = ?2 WHERE report_id = ?1",
            rusqlite::params![totals, patrons().to_string()],
        )
        .unwrap();
    assert!(library.addressed(totals, None).is_none());
    assert!(library.addressed(totals, Some(EAST)).is_some());

    library.publish(report, false).unwrap();
    assert!(library.addressed(report, None).is_none());
    let marked = library.store.marked(report).unwrap().unwrap();
    assert_eq!((marked.validity, marked.public_by), (Validity::Hour1, None));
}

#[test]
fn a_key_is_of_its_account_and_ends_with_it() {
    let library = library();
    let new = |name: &str| library.change_address(EAST, AddressChange::NewKey(key(name)));
    let find = |name: &str, today| library.store.key_of(&key_hash(name), today).unwrap();
    for number in 0..MOST_KEYS {
        new(&format!("Key {number}")).unwrap();
    }
    let told = new("One more");
    let Err(PreviewError::Told(ReportRefusal::ManyKeys { most })) = told else {
        panic!("{told:?}");
    };
    assert_eq!(most, MOST_KEYS);

    let (id, account) = find("Key 3", TODAY).unwrap();
    assert_eq!(account, StaffId(EAST));
    assert!(find("Key 3", date(2024, 4, 13)).is_some());
    assert!(find("Key 3", date(2024, 4, 14)).is_none());
    assert!(find("Unknown", TODAY).is_none());

    // Of another account it is not there to delete.
    let delete = |who| {
        let name = "Key 3".to_owned();
        library.change_address(who, AddressChange::DeleteKey { key: id, name })
    };
    assert!(matches!(delete(DESK), Err(PreviewError::Refused)));
    delete(EAST).unwrap();
    assert!(find("Key 3", TODAY).is_none());
    assert!(matches!(delete(EAST), Err(PreviewError::Refused)));

    library.permit(EAST, Permission::ReportStudio, false);
    library.permit(EAST, Permission::RunReports, false);
    assert!(find("Key 4", TODAY).is_none());
    assert!(matches!(new("Another"), Err(PreviewError::Refused)));
    // What the History keeps never has the hash.
    let logged: i64 = (library.db)
        .query_row(
            "SELECT count(*) FROM audit_log WHERE instr(command, ?1)",
            [key_hash("Key 4")],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(logged, 0);
}

#[test]
fn an_answer_is_given_again_only_to_the_same_question_while_it_is_valid() {
    let library = library();
    let body = branches();
    let report = library.marked_report("Branches", &body);
    library
        .change_address(EAST, AddressChange::NewKey(key("Site")))
        .unwrap();
    let (id, _) = library
        .store
        .key_of(&key_hash("Site"), TODAY)
        .unwrap()
        .unwrap();
    assert_eq!(library.kept_answer(report, "a", 0), None);
    library.answer(report, &body, "a", Some(id));
    let lines = library.kept_answer(report, "a", 59).unwrap();
    assert!(lines > 0);
    assert_eq!(library.kept_answer(report, "a", 61), None);
    assert_eq!(library.kept_answer(report, "b", 0), None);
    let keys = library.store.report_keys(StaffId(EAST), TODAY).unwrap();
    assert_eq!(keys[0].last_run_on, Some(TODAY));

    // Another one takes the place of the last of the same question, and people see it.
    library.answer(report, &body, "a", None);
    let listed = library.listed(report, TODAY);
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].from, KeptFrom::Address);
    for asked in 0..MOST_ANSWERS {
        library.answer(report, &body, &asked.to_string(), None);
    }
    assert_eq!(library.listed(report, TODAY).len(), MOST_ANSWERS);
    assert_eq!(library.kept_answer(report, "a", 0), None, "the oldest went");
    assert_eq!(library.kept_answer(report, "0", 0), Some(lines));

    // Not after the account reads other branches than those it was read with.
    let loans = json!({"version": 2, "entity": "loan",
        "show": {"summary": {"measures": [{"of": {"count": "id"}}]}}});
    let report = library.marked_report("Loans", &loans);
    library.answer(report, &loans, "a", None);
    assert_eq!(library.kept_answer(report, "a", 0), Some(1));
    (library.db)
        .execute(
            "INSERT INTO report_branch_grants (staff_id, branch_id) VALUES (?1, 2)",
            [EAST],
        )
        .unwrap();
    assert_eq!(library.kept_answer(report, "a", 0), None);
}

#[test]
fn an_answer_with_a_patron_goes_when_the_patron_leaves() {
    let library = library();
    let report = library.marked_report("Patrons", &patrons());
    library.answer(report, &patrons(), "a", None);
    assert!(library.kept_answer(report, "a", 0).is_some());
    library.patrons(PatronCommand::Anonymize(RUI));
    // One that a person kept stays empty, with its place; nobody waits for this one.
    assert_eq!(library.listed(report, TODAY), []);
}
