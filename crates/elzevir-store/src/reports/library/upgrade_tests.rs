// SPDX-License-Identifier: GPL-3.0-or-later
//! The library of reports through an upgrade and a restored backup
//! (docs/specs/operations/reports.md, "Report definition", items 10 to 13): what was saved by
//! the program of before the report engine opens and runs, and what came later is as it was.

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::patrons::{PatronCommand, PatronOutput, Retention};
use elzevir_app::reports::ReportReader;
use elzevir_app::reports::catalog::{
    Aggregation, BlockSource, BranchSource, ColumnAggregate, InventorySource,
};
use elzevir_app::reports::compiler::{Filled, Given};
use elzevir_app::reports::definition::open;
use elzevir_app::reports::delivery::{Recipients, ReportDeliveries};
use elzevir_app::reports::kept::{Keep, KeptReports, OpenError, Origin, ResultId};
use elzevir_app::reports::run::{Asked, ReportPage};
use elzevir_app::reports::schedule::{
    Days, MonthDay, NoteSchedule, Plan, ReportSchedules, Schedule, ScheduleChange, ScheduleId,
    ScheduleRun, Weekdays, When,
};
use elzevir_app::reports::studio::{Cell, Definition, Draft, LibraryChange, Predicate};
use elzevir_app::staff::StaffId;
use elzevir_domain::acquisitions::totals::FundValues;
use jiff::ToSpan;
use jiff::civil::{Date, Weekday, date, time};
use rusqlite::{Connection, params};
use std::path::Path;

use super::kept_tests::{answered, branches, patrons};
use crate::{ElzevirHandler, ElzevirStore, StoreConfig};

/// The last migration of the program of before the report engine.
const BEFORE_THE_ENGINE: i64 = 236;

/// Whose reports they are, and an account that receives one.
const EAST: StaffId = StaffId(7);
const DESK: StaffId = StaffId(8);

/// A Friday.
const TODAY: Date = date(2024, 3, 15);

const LIBRARY: &str = "INSERT INTO branches (id, name) VALUES (1, 'East'), (2, 'West');
     INSERT INTO staff_accounts (id, login, password_hash) VALUES (7, 'east', 'x'),
        (8, 'desk', 'x');
     INSERT INTO staff_permissions (staff_id, permission)
        SELECT id, permission FROM staff_accounts,
            (SELECT 'staff_interface' AS permission UNION SELECT 'report_studio'
             UNION SELECT 'operate_desk');
     INSERT INTO staff_permissions (staff_id, permission) VALUES (7, 'see_patrons'),
        (7, 'report_sql'), (7, 'report_export'), (7, 'funds'), (7, 'orders');
     INSERT INTO report_branch_grants (staff_id, branch_id) VALUES (7, 1), (8, 1);
     INSERT INTO circulation_policies (id, name) VALUES (1, 'Regular');
     INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Adult', 12);
     INSERT INTO patrons (id, cardnumber, surname, first_name, branch_id, category_id,
                          enrolled, expires) VALUES
        (1, 'P1', 'Fictional', 'Ada', 1, 1, '2024-01-10', '2030-01-01'),
        (2, 'P2', 'Imaginary', 'Eva', 2, 1, '2024-02-10', '2030-01-01');
     INSERT INTO terms (id, vocabulary, code, label) VALUES
        (901, 1, 'qaa', 'One'), (911, 2, 'xaa', 'First role');
     INSERT INTO hubs (id, title) VALUES (1, 'Tides');
     INSERT INTO works (id, title, hub_id) VALUES (1, 'Tides', 1), (2, 'Reefs', NULL);
     INSERT INTO instances (id, work_id, title) VALUES (1, 1, 'Tides'), (2, 2, 'Reefs');
     INSERT INTO instance_identifiers (instance_id, position, kind, value) VALUES (1, 1, 1, 'x');
     INSERT INTO agents (id, kind, heading) VALUES (1, 1, 'Fictional, Ada');
     INSERT INTO contributions (work_id, position, agent_id, role, is_primary)
        VALUES (1, 1, 1, 911, 1);
     INSERT INTO subjects (id, kind, heading) VALUES (1, 1, 'Sea');
     INSERT INTO work_subjects (work_id, position, subject_id) VALUES (1, 1, 1);
     INSERT INTO work_languages (work_id, position, language) VALUES (1, 1, 901);
     INSERT INTO work_relations (work_id, position, kind, related_work_id) VALUES (2, 1, 1, 1);
     INSERT INTO items (id, instance_id, barcode, home_branch, holding_branch, policy_id)
        VALUES (1, 1, 'A1', 1, 1, 1), (2, 1, 'A2', 2, 1, 1);
     INSERT INTO loans (id, item_id, patron_id, branch_id, issued_at, due, on_site) VALUES
        (20, 1, 1, 1, '2024-03-10T09:00:00-04:00', '2024-03-24T23:59:00-04:00', 0);
     INSERT INTO budgets (id, description, first_day, last_day, total, active, locked) VALUES
        (1, 'Year 2024', '2024-01-01', '2024-12-31', 900000000, 1, 0);
     INSERT INTO funds (id, budget_id, parent_id, code, code_key, name, allocated, owner_id,
                        access) VALUES
        (1, 1, NULL, 'BOOKS', 'books', 'Books', 500000000, NULL, 'anyone');";

/// The blocks a person could save of a source: every column of the rows that pass a test, and
/// a count by group.
fn blocks(version: u8, source: BlockSource) -> Vec<Definition> {
    let fields = source.fields();
    let rows = Definition {
        version,
        count: None,
        group_by: Vec::new(),
        columns: fields.to_vec(),
        filter: None,
    };
    if !matches!(source, BlockSource::Inventory(_)) {
        return vec![rows];
    }
    let first = fields[0];
    let counted = Definition {
        count: Some(Aggregation::Uniform(ColumnAggregate::Present)),
        group_by: fields.last().copied().into_iter().collect(),
        columns: vec![first],
        ..rows.clone()
    };
    let filter = Some(Predicate::GreaterOrEqual(first));
    vec![Definition { filter, ..rows }, counted]
}

/// Every report a person could have saved: the blocks of each source, and in SQL those that SQL
/// had.
fn saved() -> Vec<(String, &'static str, String)> {
    let inventory = (1..=15).map(|version| {
        let source = InventorySource::for_version(version).unwrap();
        (version, source.into())
    });
    let assigned = [101, 102].map(|version| {
        let source = BranchSource::for_version(version).unwrap();
        (version, BlockSource::Assigned(source))
    });
    let funds = [(BlockSource::FUND_VERSION, BlockSource::FundOrders)];
    let mut reports = Vec::new();
    for (version, source) in inventory.chain(assigned).chain(funds) {
        for (place, old) in blocks(version, source).into_iter().enumerate() {
            let name = format!("{version}, {place}");
            let body = serde_json::to_string(&old).unwrap();
            reports.push((name.clone(), "blocks", body));
            if let Some(sql) = old.sql() {
                reports.push((format!("SQL {name}"), "sql", sql));
            }
        }
    }
    reports
}

/// The database that program left, with every report in it and two revisions of the first.
fn before_the_engine(path: &Path) {
    let db = crate::schema::open_as_of(path, BEFORE_THE_ENGINE).unwrap();
    db.execute_batch(LIBRARY).unwrap();
    for (id, (name, mode, body)) in (1_i64..).zip(saved()) {
        let revisions = if id == 1 { 2 } else { 1 };
        db.execute(
            "INSERT INTO report_definitions (id, owner, revision, name) VALUES (?1, 7, ?2, ?3)",
            params![id, revisions, name],
        )
        .unwrap();
        for revision in 1..=revisions {
            db.execute(
                "INSERT INTO report_revisions (report_id, revision, mode, body, saved_at)
                 VALUES (?1, ?2, ?3, ?4, '2024-01-02 10:00:00')",
                params![id, revision, mode, body],
            )
            .unwrap();
        }
    }
    db.execute_batch(
        "INSERT INTO report_favorites (report_id) VALUES (1);
         INSERT INTO report_categories (report_id, name) VALUES (1, 'Mine');
         INSERT INTO report_shares (report_id, revision, recipient) VALUES (1, 2, 8);",
    )
    .unwrap();
}

fn store(path: &Path) -> ElzevirStore {
    ElzevirStore::open(path, &StoreConfig::default(), ElzevirHandler).unwrap()
}

/// Runs blocks as the page of the report does, each question answered by its name.
fn run(store: &ElzevirStore, account: StaffId, body: &str) -> ReportPage {
    let report = open(body).unwrap();
    let answers: Vec<_> = (report.questions())
        .map(|(question, _)| {
            vec![match &*question.name {
                "from" | "since" => Given::Day(date(2024, 1, 1)),
                "to" => Given::Day(TODAY),
                _ => Given::Number(1),
            }]
        })
        .collect();
    let asked = Asked {
        filled: Filled {
            report: &report,
            answers: &answers,
            today: TODAY,
            funds: FundValues::default(),
        },
        skip: 0,
        most: 100,
    };
    (store.run_report(account, asked)).unwrap_or_else(|error| panic!("{error:?} {body}"))
}

/// Opens and runs every report of before the engine: blocks give the lines that their own
/// statement gave, and a statement still runs as it did.
/// `others` is how many more the person has by now.
fn every_old_report_runs(store: &ElzevirStore, others: usize) {
    let mut opened = 0;
    for (id, (name, mode, body)) in (1_i64..).zip(saved()) {
        let draft = store.draft(EAST, id, true).unwrap().unwrap();
        assert_eq!(
            (&draft.name, &*draft.mode, &draft.body),
            (&name, mode, &body)
        );
        let lines = if mode == "sql" {
            assert!(store.accepts_inventory_sql(&body), "{body}");
            store.inventory_preview(&body, 1).unwrap().rows
        } else {
            let lines = run(store, EAST, &body).lines;
            let old: Definition = serde_json::from_str(&body).unwrap();
            if let Some(sql) = old.sql() {
                let before = store.inventory_preview(&sql, 1).unwrap().rows;
                assert_eq!(lines.len(), before.len(), "{body}");
                // A coded value was a number or a name of the ontology. Now a term of the library
                // comes by its name, and one of a fixed list by its number, for the page to name.
                for (now, then) in lines.iter().flatten().zip(before.iter().flatten()) {
                    let coded = matches!(
                        (now, then),
                        (Some(Cell::Text(_)), Some(Cell::Integer(_)))
                            | (Some(Cell::Integer(_)), Some(Cell::Text(_)))
                    );
                    assert!(coded || now == then, "{now:?} {then:?} {body}");
                }
            }
            lines
        };
        assert!(!lines.is_empty(), "{name}");
        opened += 1;
    }
    // Whoever only works at the desk still counts its movements. Patrons ask to see them
    // now ("Report definition", item 12).
    let (.., body) = saved()
        .into_iter()
        .find(|(name, ..)| name == "101, 0")
        .unwrap();
    assert!(!run(store, DESK, &body).lines.is_empty());
    // Two of blocks and two of SQL for each source of the catalog, and one for each other.
    assert_eq!(opened, 15 * 4 + 3);

    let library = store.library(EAST, true).unwrap();
    let first = library.iter().find(|report| report.0 == 1).unwrap();
    assert_eq!(library.len(), opened + others);
    assert!(first.5 && first.6 == "Mine", "{first:?}");
    let history = store.history(EAST, 1, None, true).unwrap().unwrap();
    assert_eq!(history.revisions.len(), 2);
    let received = store.received(DESK).unwrap();
    assert_eq!((received.len(), received[0].0), (1, 1));
}

#[test]
fn every_report_of_before_the_engine_opens_and_runs() {
    let dir = tempfile::tempdir().unwrap();
    let [live, backup] = ["live.db", "backup.db"].map(|name| dir.path().join(name));
    before_the_engine(&live);
    let copied = crate::snapshot_offline(&live, &backup).unwrap();
    assert_eq!(copied.schema_version, BEFORE_THE_ENGINE);
    // One upgraded where it is, and one from a backup that the older program made.
    for path in [live, backup] {
        let store = store(&path);
        every_old_report_runs(&store, 0);
        store.shutdown().unwrap();
        // Opened again, there is nothing left to upgrade.
        every_old_report_runs(&self::store(&path), 0);
    }
}

/// A library that was upgraded and then used: a report of the institution, schedules, and
/// results that are kept.
struct Used {
    store: ElzevirStore,
    /// The report of the institution, and one of a person that has something of patrons.
    institution: i64,
    patrons: i64,
}

impl Used {
    fn save(&self, name: &str, body: &serde_json::Value) -> i64 {
        let draft = Draft {
            id: 0,
            revision: 0,
            name: name.to_owned(),
            mode: "blocks".to_owned(),
            body: body.to_string(),
        };
        self.store.save_draft(EAST, draft).unwrap()
    }

    fn keep(&self, report_id: i64, ran_on: Date, origin: Origin) -> ResultId {
        let draft = self.store.draft(EAST, report_id, false).unwrap().unwrap();
        let report = open(&draft.body).unwrap();
        let filled = Filled {
            report: &report,
            answers: &[],
            today: ran_on,
            funds: FundValues::default(),
        };
        let keep = Keep {
            report_id,
            revision: 1,
            name: draft.name,
            whole: self.store.read_whole(EAST, filled).unwrap(),
            body: draft.body,
            ran_on,
            answered: answered(),
            origin,
        };
        self.store.keep_result(EAST, keep).unwrap()
    }

    fn change(&self, report: i64, change: ScheduleChange) {
        let made = at(date(2024, 3, 1)).timestamp();
        (self.store.change_schedule(EAST, report, change, made)).unwrap();
    }

    fn make(&self, report: i64, name: &str, days: Days) -> ScheduleId {
        let plan = Plan {
            name: name.to_owned(),
            when: When {
                days,
                at: time(6, 30, 0, 0),
            },
            typed: Vec::new(),
            to: Recipients {
                accounts: vec![EAST],
                ..Recipients::default()
            },
        };
        self.change(report, ScheduleChange::Make(plan));
        let mut listed = self.store.schedules(EAST, report).unwrap().into_iter();
        listed.find(|it| it.plan.name == name).unwrap().id
    }

    fn numbers(&self, report: i64, today: Date) -> Vec<ResultId> {
        let kept = self.store.kept_results(EAST, report, today).unwrap();
        kept.into_iter().map(|kept| kept.id).collect()
    }

    fn page(&self, report: i64, id: ResultId, today: Date) -> Result<usize, OpenError> {
        let page = (self.store).kept_page(EAST, (report, id), today, (0, 100))?;
        Ok(page.content.unwrap().lines.len())
    }

    /// Every schedule, whoever has it.
    fn schedules(&self) -> Vec<Schedule> {
        let every = self.store.every_schedule(EAST).unwrap();
        every.into_iter().map(|listed| listed.schedule).collect()
    }
}

/// Ten in the morning of a day, in the library.
fn at(day: Date) -> jiff::Zoned {
    day.at(10, 0, 0, 0).in_tz("America/Cuiaba").unwrap()
}

fn upgraded(path: &Path) -> Used {
    before_the_engine(path);
    let mut used = Used {
        store: store(path),
        institution: 0,
        patrons: 0,
    };
    used.institution = used.save("Branches", &branches());
    let give = LibraryChange::Give {
        revision: 1,
        name: "Branches of the library".to_owned(),
        shelf: None,
    };
    (used.store.change_library(EAST, used.institution, give)).unwrap();
    used.patrons = used.save("Patrons", &patrons());
    used
}

fn restored(used: &Used, path: &Path) -> Used {
    used.store.readers().snapshot(path).unwrap();
    Used {
        store: store(path),
        ..*used
    }
}

#[test]
fn a_restored_library_keeps_its_reports_and_the_next_run_of_each_schedule() {
    let dir = tempfile::tempdir().unwrap();
    let used = upgraded(&dir.path().join("live.db"));
    let weekly = Days::OfWeek(Weekdays::of(&[Weekday::Monday, Weekday::Friday]).unwrap());
    let monthly = Days::OfMonth(MonthDay::new(31).unwrap());
    let ran = used.make(used.institution, "Ran today", weekly);
    // The rows of the first source, which that program saved and ask nothing.
    let old = saved()
        .iter()
        .position(|(name, ..)| name == "1, 1")
        .unwrap();
    used.make(i64::try_from(old).unwrap() + 1, "Of an old report", monthly);
    let paused = used.make(used.patrons, "Stopped", weekly);
    used.change(used.patrons, ScheduleChange::Pause(paused));
    let claim = NoteSchedule {
        schedule: ran,
        day: TODAY,
        at: at(TODAY).timestamp(),
        run: ScheduleRun::Claim,
    };
    assert!(used.store.note_schedule(claim).unwrap());
    let given = used.keep(used.institution, TODAY, Origin::Schedule(ran));

    let restored = restored(&used, &dir.path().join("restored.db"));
    every_old_report_runs(&restored.store, 1);
    let body = restored.store.institution_reports(DESK, false).unwrap();
    assert_eq!(body.len(), 1);
    assert_eq!(
        run(&restored.store, DESK, &branches().to_string())
            .lines
            .len(),
        2
    );
    assert_eq!(
        run(&restored.store, EAST, &patrons().to_string())
            .lines
            .len(),
        1
    );

    assert_eq!(restored.schedules(), used.schedules());
    let now = at(TODAY);
    let next: Vec<_> = (restored.schedules().iter())
        .map(|it| {
            // What ran on the day of the backup does not run again.
            assert_eq!(it.due(&now), None, "{it:?}");
            let next = it.next(&now).map(|next| next.datetime().to_string());
            (it.plan.name.clone(), next)
        })
        .collect();
    let next: Vec<_> = (next.iter())
        .map(|(name, next)| (&**name, next.as_deref()))
        .collect();
    assert_eq!(
        next,
        [
            ("Of an old report", Some("2024-03-31T06:30:00")),
            ("Ran today", Some("2024-03-18T06:30:00")),
            ("Stopped", None),
        ]
    );
    // Its result, and what waits to be told of it, are there too.
    assert_eq!(restored.page(used.institution, given, TODAY), Ok(2));
    let waits = |used: &Used| used.store.pending_deliveries().unwrap();
    assert_eq!(waits(&restored).len(), 1);
    assert_eq!(waits(&restored), waits(&used));
}

#[test]
fn a_kept_result_past_its_validity_does_not_come_back_with_a_backup() {
    let dir = tempfile::tempdir().unwrap();
    let used = upgraded(&dir.path().join("live.db"));
    // Those of patrons are kept for 30 days, and the others have no end.
    let over = used.keep(used.patrons, TODAY - 60.days(), Origin::Person);
    let ending = used.keep(used.patrons, TODAY - 10.days(), Origin::Person);
    let recent = used.keep(used.patrons, TODAY, Origin::Person);
    let plain = used.keep(used.institution, TODAY - 60.days(), Origin::Person);
    assert_eq!(used.numbers(used.patrons, TODAY), [recent, ending]);

    // The backup is of a day before the daily run, and is restored twenty days later.
    let restored = restored(&used, &dir.path().join("restored.db"));
    let later = TODAY + 20.days();
    assert_eq!(restored.numbers(used.patrons, later), [recent]);
    for gone in [over, ending] {
        let page = restored.page(used.patrons, gone, later);
        assert_eq!(page, Err(OpenError::Unknown));
    }
    assert_eq!(restored.page(used.patrons, recent, later), Ok(1));
    assert_eq!(restored.page(used.institution, plain, later), Ok(2));

    // And the first daily run deletes them from the restored library.
    let retention = PatronCommand::ApplyRetention {
        today: later,
        retention: Retention::default(),
    };
    let command = WriteCommand::Patrons(retention);
    let applied = restored.store.submit(command).unwrap().wait().unwrap();
    let WriteOutput::Patrons(PatronOutput::RetentionApplied(applied)) = applied else {
        panic!("{applied:?}");
    };
    assert_eq!(applied.report_results, 2);
    let left: Vec<i64> = Connection::open(dir.path().join("restored.db"))
        .unwrap()
        .prepare("SELECT id FROM report_results ORDER BY id")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(left, [recent.0, plain.0]);
}
