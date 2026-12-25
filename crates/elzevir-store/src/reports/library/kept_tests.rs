// SPDX-License-Identifier: GPL-3.0-or-later
//! The results that are kept of a report, through the store, as the screens and the daily run
//! use them (docs/specs/operations/reports.md, "Kept results").

use elzevir_app::circulation_settings::{
    ChoiceKey, ChoiceValue, CirculationSettingsStore, Impact, OptionName,
};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::patron_enrolment::EnrolmentCommand;
use elzevir_app::patrons::{PatronCommand, PatronOutput, Retention};
use elzevir_app::reports::ReportReader;
use elzevir_app::reports::compiler::{CompileError, Filled};
use elzevir_app::reports::definition::open;
use elzevir_app::reports::institution::ReportRefusal;
use elzevir_app::reports::kept::{
    Answered, Keep, KeepError, KeptPage, KeptReports, KeptResult, MOST_KEPT, OpenError, Origin,
    ResultId, Whole,
};
use elzevir_app::reports::studio::{Cell, Draft, LibraryChange, PreviewError};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::acquisitions::totals::FundValues;
use elzevir_domain::patron::PatronId;
use jiff::civil::{Date, date};
use rusqlite::Connection;
use serde_json::{Value, json};

use crate::reports::patron_tests::{self, DESK, EAST};
use crate::{ElzevirHandler, ElzevirStore, StoreConfig};

pub(super) const TODAY: Date = date(2024, 3, 15);
const ADA: PatronId = PatronId(1);
pub(super) const RUI: PatronId = PatronId(3);

pub(super) struct Library {
    _dir: tempfile::TempDir,
    pub(super) db: Connection,
    pub(super) store: ElzevirStore,
}

pub(super) fn library() -> Library {
    let (dir, db) = patron_tests::library();
    let path = dir.path().join("elzevir.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    Library {
        _dir: dir,
        db,
        store,
    }
}

pub(super) fn patrons() -> Value {
    json!({"version": 2, "entity": "patron",
           "show": {"rows": {"columns": [{"field": "id"}, {"field": "surname"}]}}})
}

pub(super) fn branches() -> Value {
    json!({"version": 2, "entity": "branch",
           "show": {"rows": {"columns": [{"field": "name"}]}}})
}

pub(super) fn answered() -> Answered {
    Answered {
        shown: vec![("Surname".to_owned(), vec!["Fictional".to_owned()])],
        typed: vec![("q.surname".to_owned(), "Fictional".to_owned())],
    }
}

impl Library {
    pub(super) fn save(&self, name: &str, body: &Value) -> i64 {
        let draft = Draft {
            id: 0,
            revision: 0,
            name: name.to_owned(),
            mode: "blocks".to_owned(),
            body: body.to_string(),
        };
        self.store.save_draft(StaffId(EAST), draft).unwrap()
    }

    pub(super) fn give(&self, report: i64, name: &str) {
        let give = LibraryChange::Give {
            revision: 1,
            name: name.to_owned(),
            shelf: None,
        };
        (self.store)
            .change_library(StaffId(EAST), report, give)
            .unwrap();
    }

    pub(super) fn whole(&self, body: &Value) -> Result<Whole, KeepError> {
        let report = open(&body.to_string()).unwrap();
        let filled = Filled {
            report: &report,
            answers: &[],
            today: TODAY,
            funds: FundValues::default(),
        };
        self.store.read_whole(StaffId(EAST), filled)
    }

    fn keep_on(&self, ran_on: Date, report: i64, body: &Value) -> Result<ResultId, PreviewError> {
        let whole = self.whole(body).unwrap();
        self.keep_this(ran_on, report, body, whole)
    }

    fn keep_this(
        &self,
        ran_on: Date,
        report_id: i64,
        body: &Value,
        whole: Whole,
    ) -> Result<ResultId, PreviewError> {
        let keep = Keep {
            report_id,
            revision: 1,
            name: "As it was".to_owned(),
            body: body.to_string(),
            ran_on,
            answered: answered(),
            whole,
            origin: Origin::Person,
        };
        self.store.keep_result(StaffId(EAST), keep)
    }

    fn keep(&self, report: i64, body: &Value) -> ResultId {
        self.keep_on(TODAY, report, body).unwrap()
    }

    fn open_as(&self, who: i64, report: i64, id: ResultId) -> Result<KeptPage, OpenError> {
        (self.store).kept_page(StaffId(who), (report, id), TODAY, (0, 50))
    }

    pub(super) fn listed(&self, report: i64, today: Date) -> Vec<KeptResult> {
        (self.store)
            .kept_results(StaffId(EAST), report, today)
            .unwrap()
    }

    pub(super) fn patrons(&self, command: PatronCommand) -> PatronOutput {
        let command = WriteCommand::Patrons(command);
        match self.store.submit(command).unwrap().wait().unwrap() {
            WriteOutput::Patrons(output) => output,
            other => panic!("{other:?}"),
        }
    }

    /// Whether nothing is left of a result but its place.
    fn is_empty(&self, report: i64, id: ResultId) -> bool {
        let page = self.open_as(EAST, report, id).unwrap();
        let left: i64 = (self.db)
            .query_row(
                "SELECT (SELECT count(*) FROM report_result_lines WHERE result_id = ?1)
                      + (SELECT count(*) FROM report_result_patrons WHERE result_id = ?1)
                      + (SELECT count(*) FROM report_results WHERE id = ?1
                         AND (content IS NOT NULL OR branches IS NOT NULL OR funds IS NOT NULL))",
                [id.0],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(
            (page.content.is_none(), page.result.emptied),
            (left == 0, left == 0)
        );
        left == 0
    }
}

fn text(text: &str) -> Cell {
    Cell::Text(text.to_owned())
}

#[test]
fn a_kept_result_opens_as_it_was_after_the_library_changed() {
    let library = library();
    let mut body = patrons();
    body["totals"] = json!(true);
    body["show"] = json!({"summary": {"groups": [{"field": "surname"}],
                                      "measures": [{"of": {"count": "id"}}], "totals": true}});
    body.as_object_mut().unwrap().remove("totals");
    let report = library.save("Now", &body);
    let id = library.keep(report, &body);
    library
        .db
        .execute_batch(
            "UPDATE patrons SET surname = 'Renamed' WHERE id = 1;
             UPDATE branches SET name = 'North' WHERE id = 1;
             INSERT INTO patrons (id, cardnumber, surname, branch_id, category_id, enrolled, expires)
             VALUES (9, 'P9', 'Later', 1, 1, '2024-03-15', '2030-01-01');",
        )
        .unwrap();
    let page = library.open_as(EAST, report, id).unwrap();
    assert_eq!((&*page.report, page.may_delete), ("Now", true));
    let result = &page.result;
    assert_eq!(result.ran_by.as_deref(), Some("east"));
    assert_eq!(
        (result.lines, result.revision, result.personal),
        (Some(2), 1, true)
    );
    assert_eq!(result.until, Some(date(2024, 4, 14)));
    let content = page.content.unwrap();
    assert_eq!(
        (&*content.name, content.answered),
        ("As it was", answered())
    );
    assert_eq!(content.personal, ["surname"]);
    assert_eq!(content.branches, Some(vec!["East".to_owned()]));
    // Nobody anonymized before is by name, and they still count.
    let number = |number| Some(Cell::Integer(number));
    let mut lines = content.lines;
    lines.sort_by_key(|line| line[0] == Some(text("Fictional")));
    assert_eq!(
        lines,
        [
            vec![None, number(1)],
            vec![Some(text("Fictional")), number(2)]
        ]
    );
    assert_eq!(content.totals, Some(vec![None, number(3)]));
    // One page of it.
    let which = (report, id);
    let page = (library.store).kept_page(StaffId(EAST), which, TODAY, (1, 1));
    assert_eq!(page.unwrap().content.unwrap().lines.len(), 1);
}

#[test]
fn a_kept_result_asks_for_what_the_run_asked_and_for_the_same_branches() {
    let library = library();
    let body = patrons();
    let report = library.save("Patrons", &body);
    let id = library.keep(report, &body);
    // One's own is not there for another.
    assert_eq!(library.open_as(DESK, report, id), Err(OpenError::Unknown));
    library.give(report, "Patrons");
    let refused = library.open_as(DESK, report, id).unwrap_err();
    assert!(
        matches!(
            &refused,
            OpenError::Refused(
                CompileError::Closed {
                    permission: Permission::SeePatrons,
                    ..
                } | CompileError::Forbidden {
                    permission: Permission::SeePatrons,
                    ..
                }
            )
        ),
        "{refused:?}"
    );
    // The list does not say how many lines it has, for how many patrons there are is theirs.
    let lines_for_desk = || {
        let listed = (library.store).kept_results(StaffId(DESK), report, TODAY);
        listed.unwrap()[0].lines
    };
    assert_eq!(lines_for_desk(), None);
    let grant = |sql: &str| library.db.execute_batch(sql).unwrap();
    grant("INSERT INTO staff_permissions (staff_id, permission) VALUES (8, 'see_patrons')");
    assert!(library.open_as(DESK, report, id).is_ok());
    assert_eq!(lines_for_desk(), Some(3));
    grant("UPDATE report_branch_grants SET branch_id = 2 WHERE staff_id = 8");
    let east = vec!["East".to_owned()];
    assert_eq!(
        library.open_as(DESK, report, id),
        Err(OpenError::Branches(east))
    );
    assert_eq!(lines_for_desk(), None);
    grant("INSERT INTO report_branch_grants (staff_id, branch_id) VALUES (8, 1)");
    assert!(
        library.open_as(DESK, report, id).is_ok(),
        "more branches are enough"
    );
    // It is of its report only, and an account without the reports has none.
    let other = library.save("Other", &body);
    assert_eq!(library.open_as(EAST, other, id), Err(OpenError::Unknown));
    grant("DELETE FROM staff_permissions WHERE staff_id = 8 AND permission = 'report_studio'");
    assert_eq!(library.open_as(DESK, report, id), Err(OpenError::Unknown));
}

#[test]
fn whoever_leaves_takes_the_results_they_are_in() {
    let whole = patrons();
    let mut child = patrons();
    child["filter"] = json!({"where": {"field": "id", "is": {"equal": {"number": 3}}}});
    let merge = PatronCommand::Enrolment(EnrolmentCommand::Merge {
        keeper: RUI,
        cardnumber: "P1".to_owned(),
        today: TODAY,
    });
    for leaves in [
        PatronCommand::Anonymize(ADA),
        merge,
        PatronCommand::Delete(ADA),
    ] {
        let library = library();
        (library.db)
            .execute_batch("DELETE FROM loans WHERE patron_id = 1;")
            .unwrap();
        let report = library.save("Patrons", &whole);
        let id = library.keep(report, &whole);
        let of_another = library.save("Child", &child);
        let another = library.keep(of_another, &child);
        assert!(!library.is_empty(report, id));
        library.patrons(leaves);
        assert!(library.is_empty(report, id));
        assert!(!library.is_empty(of_another, another), "they are not in it");
        assert!(library.listed(report, TODAY)[0].emptied);
    }
}

#[test]
fn a_result_that_cannot_tell_whom_it_read_goes_with_the_first_who_leaves() {
    let library = library();
    // Branches where somebody has this surname: no line says who.
    let body = json!({
        "version": 2, "entity": "loan",
        "show": {"rows": {"columns": [{"field": "id"}]}},
        "filter": {"where": {"field": "patron.surname", "is": {"equal": {"text": "Fictional"}}}}
    });
    let whole = library.whole(&body).unwrap();
    assert_eq!(
        whole.patrons.named.iter().copied().collect::<Vec<_>>(),
        [ADA]
    );
    let listed = json!({
        "version": 2, "entity": "item",
        "show": {"rows": {"columns": [{"field": "id"}]}},
        "filter": {"some": {"of": "loans", "where":
            {"where": {"field": "patron.surname", "is": {"equal": {"text": "Imaginary"}}}}}}
    });
    let whole = library.whole(&listed).unwrap();
    assert!(whole.patrons.anyone.is_some());
    let report = library.save("Items", &listed);
    let id = library
        .keep_this(TODAY, report, &listed, whole.clone())
        .unwrap();
    library.patrons(PatronCommand::Anonymize(RUI));
    assert!(library.is_empty(report, id));
    // What was read before somebody left is not kept after.
    assert_eq!(
        library.keep_this(TODAY, report, &listed, whole),
        Err(PreviewError::Refused)
    );
    assert_eq!(
        library.listed(report, TODAY).len(),
        1,
        "and nothing of it stays"
    );
}

#[test]
fn a_patron_who_left_during_the_run_is_not_kept() {
    let library = library();
    let body = patrons();
    let report = library.save("Patrons", &body);
    let whole = library.whole(&body).unwrap();
    library.patrons(PatronCommand::Anonymize(RUI));
    let kept = library.keep_this(TODAY, report, &body, whole);
    assert_eq!(kept, Err(PreviewError::Refused));
    assert!(library.listed(report, TODAY).is_empty());
}

#[test]
fn the_validity_ends_a_result_and_the_daily_run_deletes_it() {
    let library = library();
    let (personal, plain) = (patrons(), branches());
    let with = library.save("Patrons", &personal);
    let without = library.save("Branches", &plain);
    let old = library.keep_on(date(2024, 1, 1), with, &personal).unwrap();
    let new = library.keep_on(date(2024, 3, 1), with, &personal).unwrap();
    library.keep_on(date(2014, 1, 1), without, &plain).unwrap();
    // The page and the list stop on the day, before the daily run comes.
    let numbers = |today| -> Vec<_> {
        let listed = library.listed(with, today);
        listed.into_iter().map(|kept| kept.id).collect()
    };
    assert_eq!(numbers(date(2024, 1, 30)), [new, old]);
    assert_eq!(numbers(date(2024, 1, 31)), [new]);
    assert_eq!(library.open_as(EAST, with, old), Err(OpenError::Unknown));
    let preview = |choice, chosen: &'static str| {
        let now = TODAY.to_zoned(jiff::tz::TimeZone::UTC).unwrap();
        let value = ChoiceValue::Option(OptionName(chosen));
        library.store.impact(choice, value, &now).unwrap()
    };
    // The older one is over already: this choice does not end it.
    assert_eq!(
        preview(ChoiceKey::KeptPatronReports, "days_7"),
        Some(Impact::KeptReports { now: 1, over: 1 })
    );
    assert_eq!(
        preview(ChoiceKey::KeptPatronReports, "days_365"),
        Some(Impact::KeptReports { now: 1, over: 0 })
    );
    assert_eq!(
        preview(ChoiceKey::KeptReports, "years_5"),
        Some(Impact::KeptReports { now: 1, over: 1 })
    );
    let applied = library.patrons(PatronCommand::ApplyRetention {
        today: TODAY,
        retention: Retention::default(),
    });
    let PatronOutput::RetentionApplied(applied) = applied else {
        panic!("{applied:?}");
    };
    assert_eq!(applied.report_results, 1);
    let left: i64 = (library.db)
        .query_row("SELECT count(*) FROM report_results", [], |row| row.get(0))
        .unwrap();
    assert_eq!(left, 2, "one without patrons has no end to start with");
}

#[test]
fn whoever_kept_it_or_changes_the_report_deletes_a_result() {
    let library = library();
    let body = branches();
    let report = library.save("Branches", &body);
    library.give(report, "Branches");
    let id = library.keep(report, &body);
    (library.db)
        .execute_batch(
            "INSERT INTO staff_accounts (id, login, password_hash) VALUES (9, 'runs', 'x');
             INSERT INTO staff_permissions (staff_id, permission) VALUES
                (9, 'staff_interface'), (9, 'run_reports');",
        )
        .unwrap();
    let runs = library.open_as(9, report, id).unwrap();
    assert!(!runs.may_delete);
    let delete = |who, id| library.store.delete_result(StaffId(who), report, id);
    assert_eq!(delete(9, id), Err(PreviewError::Refused));
    // One of their own they delete, and so does an account of the Studio.
    let own = library.keep(report, &body);
    library
        .db
        .execute(
            "UPDATE report_results SET ran_by = 9 WHERE id = ?1",
            [own.0],
        )
        .unwrap();
    delete(9, own).unwrap();
    delete(DESK, id).unwrap();
    assert_eq!(delete(DESK, id), Err(PreviewError::Refused));
    // The History says both without a line of them.
    let said: Vec<(String, String)> = (library.db)
        .prepare("SELECT kind, command FROM audit_log WHERE kind LIKE 'reports.%result' OR kind = 'reports.keep'")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(said.len(), 4, "{said:?}");
    assert!(said.iter().all(|(_, command)| !command.contains("East")));
}

#[test]
fn a_report_has_a_limit_of_results_and_takes_them_with_it() {
    let library = library();
    let body = branches();
    let report = library.save("Branches", &body);
    library.give(report, "Branches");
    for _ in 0..MOST_KEPT {
        library.keep(report, &body);
    }
    assert_eq!(
        library.keep_on(TODAY, report, &body),
        Err(PreviewError::Told(ReportRefusal::ManyKept {
            most: MOST_KEPT
        }))
    );
    let remove = LibraryChange::Remove {
        revision: 1,
        name: "Branches".to_owned(),
    };
    (library.store)
        .change_library(StaffId(EAST), report, remove)
        .unwrap();
    let left: i64 = (library.db)
        .query_row(
            "SELECT (SELECT count(*) FROM report_results) + (SELECT count(*) FROM report_result_lines)",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(left, 0);
}
