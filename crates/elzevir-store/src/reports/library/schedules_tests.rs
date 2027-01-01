// SPDX-License-Identifier: GPL-3.0-or-later
//! The reports on a schedule, through the store, as the screens and the server use them
//! (docs/specs/operations/reports.md, "Reports on a schedule").

use elzevir_app::patrons::PatronCommand;
use elzevir_app::read_mark::ReadMark;
use elzevir_app::reports::ReportReader;
use elzevir_app::reports::delivery::Recipients;
use elzevir_app::reports::institution::ReportRefusal;
use elzevir_app::reports::kept::{Keep, KeptFrom, KeptReports, Origin, ResultId};
use elzevir_app::reports::schedule::{
    Days, Ended, MOST_RESULTS, MOST_SCHEDULES, MonthDay, NoteSchedule, Plan, ReportSchedules,
    Schedule, ScheduleChange, ScheduleId, ScheduleRun, Stopped, Weekdays, When,
};
use elzevir_app::reports::studio::{LibraryChange, PreviewError};
use elzevir_app::staff::StaffId;
use jiff::civil::{Date, Weekday, date, time};
use jiff::{Timestamp, ToSpan};
use serde_json::Value;

use super::kept_tests::{Library, RUI, TODAY, answered, branches, library, patrons};
use crate::reports::patron_tests::{DESK, EAST};

const MADE: Timestamp = Timestamp::constant(1_710_000_000, 0);

pub(super) fn plan(name: &str) -> Plan {
    Plan {
        name: name.to_owned(),
        when: When {
            days: Days::OfWeek(Weekdays::of(&[Weekday::Monday, Weekday::Friday]).unwrap()),
            at: time(6, 30, 0, 0),
        },
        typed: vec![("q.from".to_owned(), "last_month_start".to_owned())],
        to: Recipients::default(),
    }
}

impl Library {
    pub(super) fn schedules(&self, who: i64, report: i64) -> Vec<Schedule> {
        self.store.schedules(StaffId(who), report).unwrap()
    }

    pub(super) fn change(
        &self,
        who: i64,
        report: i64,
        change: ScheduleChange,
    ) -> Result<(), PreviewError> {
        (self.store).change_schedule(StaffId(who), report, change, MADE)
    }

    fn make(&self, report: i64, name: &str) -> ScheduleId {
        (self.change(EAST, report, ScheduleChange::Make(plan(name)))).unwrap();
        let mut listed = self.schedules(EAST, report).into_iter();
        listed.find(|it| it.plan.name == name).unwrap().id
    }

    fn note(&self, schedule: ScheduleId, day: Date, run: ScheduleRun) -> bool {
        let at = MADE + 1.hour();
        let note = NoteSchedule {
            schedule,
            day,
            at,
            run,
        };
        self.store.note_schedule(note).unwrap()
    }

    fn stop(&self, schedule: ScheduleId, day: Date, why: Stopped) {
        assert!(self.note(schedule, day, ScheduleRun::Claim));
        assert!(self.note(schedule, day, ScheduleRun::Stopped(why)));
    }

    pub(super) fn gives(
        &self,
        report_id: i64,
        schedule: ScheduleId,
    ) -> Result<ResultId, PreviewError> {
        self.gives_of(report_id, schedule, &branches())
    }

    pub(super) fn gives_of(
        &self,
        report_id: i64,
        schedule: ScheduleId,
        body: &Value,
    ) -> Result<ResultId, PreviewError> {
        let whole = self.whole(body).unwrap();
        let keep = Keep {
            report_id,
            revision: 1,
            name: "Branches".to_owned(),
            body: body.to_string(),
            ran_on: TODAY,
            answered: answered(),
            whole,
            origin: Origin::Schedule(schedule),
        };
        self.store.keep_result(StaffId(EAST), keep)
    }
}

#[test]
fn a_schedule_is_read_as_it_was_set() {
    let library = library();
    let report = library.save("Branches", &branches());
    let id = library.make(report, "Every week");
    let made = library.schedules(EAST, report);
    assert_eq!(made.len(), 1);
    assert_eq!((made[0].id, &made[0].plan), (id, &plan("Every week")));
    assert_eq!((made[0].since, made[0].paused), (MADE, false));
    assert_eq!((made[0].account, &made[0].last), (StaffId(EAST), &None));

    let monthly = Plan {
        name: "Every month".to_owned(),
        when: When {
            days: Days::OfMonth(MonthDay::new(31).unwrap()),
            at: time(0, 0, 0, 0),
        },
        typed: Vec::new(),
        to: Recipients::default(),
    };
    let set = ScheduleChange::Set(id, monthly.clone(), None);
    library.change(EAST, report, set).unwrap();
    assert_eq!(library.schedules(EAST, report)[0].plan, monthly);

    // Open in two windows: the second does not undo what the first saved.
    let rename = |name: &str, read: ReadMark| {
        let mut plan = monthly.clone();
        name.clone_into(&mut plan.name);
        library.change(EAST, report, ScheduleChange::Set(id, plan, Some(read)))
    };
    rename("Monthly", monthly.mark()).unwrap();
    assert!(matches!(
        rename("Another", monthly.mark()),
        Err(PreviewError::Told(ReportRefusal::Stale))
    ));
    let seen = library.schedules(EAST, report)[0].plan.clone();
    assert_eq!(seen.name, "Monthly");
    rename("Every month", seen.mark()).unwrap();

    (library.change(EAST, report, ScheduleChange::Pause(id))).unwrap();
    assert!(library.schedules(EAST, report)[0].paused);
    assert_eq!(library.store.running_schedules().unwrap(), []);
    let again = library.change(EAST, report, ScheduleChange::Pause(id));
    assert!(matches!(again, Err(PreviewError::Refused)));
    (library.change(EAST, report, ScheduleChange::Resume(id))).unwrap();
    assert_eq!(library.store.running_schedules().unwrap().len(), 1);
    (library.change(EAST, report, ScheduleChange::Delete(id))).unwrap();
    assert_eq!(library.schedules(EAST, report), []);
}

#[test]
fn a_report_has_no_more_schedules_than_the_limit() {
    let library = library();
    let report = library.save("Branches", &branches());
    for number in 0..MOST_SCHEDULES {
        library.make(report, &format!("Number {number}"));
    }
    let more = library.change(EAST, report, ScheduleChange::Make(plan("One more")));
    let most = MOST_SCHEDULES;
    assert!(matches!(
        more,
        Err(PreviewError::Told(ReportRefusal::ManySchedules { most: told })) if told == most
    ));
    assert_eq!(library.schedules(EAST, report).len(), MOST_SCHEDULES);
}

#[test]
fn a_schedule_is_of_the_account_that_made_it() {
    let library = library();
    let report = library.save("Branches", &branches());
    let id = library.make(report, "Mine");
    // A report of one's own is nobody else's.
    assert_eq!(library.schedules(DESK, report), []);
    for change in [
        ScheduleChange::Make(plan("Theirs")),
        ScheduleChange::Set(id, plan("Theirs"), None),
        ScheduleChange::Pause(id),
        ScheduleChange::Delete(id),
    ] {
        let refused = library.change(DESK, report, change);
        assert!(matches!(refused, Err(PreviewError::Refused)));
    }
    // Nor does it answer for another report.
    let other = library.save("Another", &branches());
    let refused = library.change(EAST, other, ScheduleChange::Delete(id));
    assert!(matches!(refused, Err(PreviewError::Refused)));
    assert_eq!(library.schedules(EAST, report)[0].plan, plan("Mine"));
}

#[test]
fn a_day_is_claimed_once() {
    let library = library();
    let report = library.save("Branches", &branches());
    let id = library.make(report, "Every week");
    let day = date(2024, 3, 15);
    assert!(library.note(id, day, ScheduleRun::Claim));
    let last = library.schedules(EAST, report)[0].last.clone().unwrap();
    assert_eq!((last.day, last.ended), (day, Ended::Unfinished));
    assert!(!library.note(id, day, ScheduleRun::Claim));

    let kept = library.gives(report, id).unwrap();
    let last = library.schedules(EAST, report)[0].last.clone().unwrap();
    let lines = library.whole(&branches()).unwrap().lines.len() as u64;
    let (result, lines) = (Some(kept), Some(lines));
    assert_eq!(last.ended, Ended::Kept { result, lines });
    let listed = library.listed(report, TODAY);
    let from = KeptFrom::Schedule("Every week".to_owned());
    assert_eq!((listed[0].id, &listed[0].from), (kept, &from));

    // One that is paused or gone begins nothing and keeps nothing.
    (library.change(EAST, report, ScheduleChange::Pause(id))).unwrap();
    assert!(!library.note(id, date(2024, 3, 18), ScheduleRun::Claim));
    (library.change(EAST, report, ScheduleChange::Delete(id))).unwrap();
    assert!(matches!(
        library.gives(report, id),
        Err(PreviewError::Refused)
    ));
    // What it gave stays, of its account.
    assert_eq!(library.listed(report, TODAY)[0].from, KeptFrom::Person);
}

#[test]
fn it_pauses_after_three_days_that_only_a_person_can_help() {
    let library = library();
    let report = library.save("Branches", &branches());
    let id = library.make(report, "Every week");
    let paused = || library.schedules(EAST, report)[0].paused;
    let day = |day| date(2024, 4, day);
    library.stop(id, day(1), Stopped::Slow);
    library.stop(id, day(2), Stopped::Large);
    // A day that works starts the count over.
    assert!(library.note(id, day(3), ScheduleRun::Claim));
    library.gives(report, id).unwrap();
    library.stop(id, day(4), Stopped::Permission);
    // The server's own trouble does not count.
    library.stop(id, day(5), Stopped::Failed);
    library.stop(id, day(6), Stopped::Permission);
    assert!(!paused());
    library.stop(id, day(7), Stopped::Permission);
    assert!(paused());
    let last = library.schedules(EAST, report)[0].last.clone().unwrap();
    assert_eq!(last.ended, Ended::Stopped(Stopped::Permission));

    (library.change(EAST, report, ScheduleChange::Resume(id))).unwrap();
    library.stop(id, day(8), Stopped::Permission);
    assert!(!paused());
    // Paused while it ran, it stays so.
    assert!(library.note(id, day(9), ScheduleRun::Claim));
    (library.change(EAST, report, ScheduleChange::Pause(id))).unwrap();
    assert!(library.note(id, day(9), ScheduleRun::Stopped(Stopped::Failed)));
    assert!(paused());
}

#[test]
fn a_schedule_keeps_its_last_results_apart_from_those_of_people() {
    let library = library();
    let report = library.save("Branches", &branches());
    let id = library.make(report, "Every week");
    let first = library.gives(report, id).unwrap();
    for _ in 0..MOST_RESULTS {
        library.gives(report, id).unwrap();
    }
    let listed = library.listed(report, TODAY);
    assert_eq!(listed.len(), MOST_RESULTS);
    assert!(listed.iter().all(|kept| kept.id != first));
}

#[test]
fn a_result_of_a_schedule_is_emptied_when_a_patron_in_it_leaves() {
    let library = library();
    let body = patrons();
    let report = library.save("Patrons", &body);
    let id = library.make(report, "Every week");
    let whole = library.whole(&body).unwrap();
    let keep = Keep {
        report_id: report,
        revision: 1,
        name: "Patrons".to_owned(),
        body: body.to_string(),
        ran_on: TODAY,
        answered: answered(),
        whole,
        origin: Origin::Schedule(id),
    };
    library.store.keep_result(StaffId(EAST), keep).unwrap();
    library.patrons(PatronCommand::Anonymize(RUI));
    assert!(library.listed(report, TODAY)[0].emptied);
}

#[test]
fn whoever_changes_the_reports_of_the_institution_pauses_and_deletes_any_of_theirs() {
    let library = library();
    let report = library.save("Branches", &branches());
    library.give(report, "Branches of the library");
    // The desk only runs reports.
    (library.db)
        .execute(
            "UPDATE staff_permissions SET permission = 'run_reports'
             WHERE staff_id = ?1 AND permission = 'report_studio'",
            [DESK],
        )
        .unwrap();
    (library.change(DESK, report, ScheduleChange::Make(plan("Of the desk")))).unwrap();
    let id = library.schedules(DESK, report)[0].id;
    library.make(report, "Mine");
    // The desk sees its own; who changes the report sees both.
    assert_eq!(library.schedules(DESK, report).len(), 1);
    assert_eq!(library.schedules(EAST, report).len(), 2);
    let set = library.change(EAST, report, ScheduleChange::Set(id, plan("Taken"), None));
    assert!(matches!(set, Err(PreviewError::Refused)));
    (library.change(EAST, report, ScheduleChange::Pause(id))).unwrap();
    let resumed = library.change(EAST, report, ScheduleChange::Resume(id));
    assert!(matches!(resumed, Err(PreviewError::Refused)));
    (library.change(EAST, report, ScheduleChange::Delete(id))).unwrap();
    assert_eq!(library.schedules(DESK, report), []);
}

#[test]
fn the_schedules_go_with_their_report() {
    let library = library();
    let report = library.save("Branches", &branches());
    let id = library.make(report, "Every week");
    library.gives(report, id).unwrap();
    library.give(report, "Branches of the library");
    let remove = LibraryChange::Remove {
        revision: 1,
        name: "Branches of the library".to_owned(),
    };
    (library.store)
        .change_library(StaffId(EAST), report, remove)
        .unwrap();
    assert_eq!(library.store.running_schedules().unwrap(), []);
}

#[test]
fn the_list_of_every_schedule_names_only_the_reports_the_account_opens() {
    let library = library();
    let report = library.save("Branches", &branches());
    let id = library.make(report, "Every week");
    let listed = |who| {
        let every = library.store.every_schedule(StaffId(who)).unwrap();
        (every.into_iter())
            .map(|it| (it.schedule.id, it.schedule.login, it.report))
            .collect::<Vec<_>>()
    };
    let login = library.schedules(EAST, report)[0].login.clone();
    // Another account learns that the schedule exists and whose it is, and not of what.
    assert_eq!(
        listed(EAST),
        [(id, login.clone(), Some("Branches".to_owned()))]
    );
    assert_eq!(listed(DESK), [(id, login, None)]);
}

#[test]
fn how_many_lines_a_run_gave_is_told_only_to_whom_the_result_opens_for() {
    let library = library();
    let report = library.save("Patrons", &patrons());
    library.give(report, "Patrons of the library");
    let id = library.make(report, "Every week");
    assert!(library.note(id, TODAY, ScheduleRun::Claim));
    let kept = library.gives_of(report, id, &patrons()).unwrap();
    let told = |who| {
        let on_its_page = library.schedules(who, report)[0]
            .last
            .clone()
            .unwrap()
            .ended;
        let every = library.store.every_schedule(StaffId(who)).unwrap();
        assert_eq!(every[0].schedule.last.as_ref().unwrap().ended, on_its_page);
        let Ended::Kept { result, lines } = on_its_page else {
            panic!("{on_its_page:?}")
        };
        assert_eq!(result, Some(kept));
        lines
    };
    let lines = Some(library.whole(&patrons()).unwrap().lines.len() as u64);
    assert_eq!(told(EAST), lines);
    // The desk minds the schedules of the institution, and does not see patrons.
    assert_eq!(told(DESK), None);
    let grant = |sql: &str| library.db.execute_batch(sql).unwrap();
    grant("INSERT INTO staff_permissions (staff_id, permission) VALUES (8, 'see_patrons')");
    assert_eq!(told(DESK), lines);
    // Nor what a run read with a branch it lacks.
    grant("UPDATE report_branch_grants SET branch_id = 2 WHERE staff_id = 8");
    assert_eq!(told(DESK), None);
    grant("INSERT INTO report_branch_grants (staff_id, branch_id) VALUES (8, 1)");
    assert_eq!(told(DESK), lines);
}
